#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mmsystem.h>
#pragma comment(lib, "winmm.lib")
#include "midi_output.h"
#include "ui_language.h"
#include "midi_event_queue.h"
#include "midi_velocity_trace.h"
#include "midi_observation_engine.h"
#include "midi_performance.h"
#include "analog_observation_snapshot.h"
#include "support_log.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_midi_delivery.h"
#endif
#include <atomic>
#include <mutex>
#include <utility>
#include <process.h>

namespace {
using namespace halljoy::midi;
struct Event {
    std::shared_ptr<const Profile> config;
    std::uint64_t epoch = 0;
    std::uint32_t message = 0;
    std::uint64_t queuedMs = 0;
};
#if !defined(HALLJOY_RUST_MAPPING)
// Bound how much old performance data can reach the driver after a stall.
constexpr std::uint64_t kMaxQueueAgeMs = 50;
constexpr unsigned kMaxPressureBatch = 32;
#endif
// Digital events share the acquisition journal with analog notes, in receipt
// order. For these event kinds source is the output epoch, connection is the
// OS input tick, and physical is the binding at capture time.
using halljoy::observation::Kind;
struct DigitalControls {
    ControlState state;
    std::uint8_t modifiers = 0;
    template<class Emit> bool Apply(const halljoy::observation::Event& e, const Profile& config,
                                    std::uint64_t epoch, Emit&& emit) {
        if (e.kind != Kind::DigitalControl && e.kind != Kind::ReleaseControls) return false;
        if (e.source != epoch) return true;
        if (e.kind == Kind::ReleaseControls) {
            const auto channels = state.Release(e.connection);
            modifiers = 0;
            for (unsigned channel = 0; channel < kChannelCount; ++channel)
                if (channels & (1u << channel)) emit(SustainMessage(channel, false));
            return true;
        }
        if (halljoy::keycode::IsSupported(e.hid) && config.keys[e.hid] == e.physical) {
            const auto update = state.Apply(e.hid, e.physical, e.milli != 0, e.connection);
            modifiers = update.modifiers;
            if (update.message) emit(update.message);
        }
        return true;
    }
};

struct SessionState {
    EventQueue<Event, 8192> queue;
    Engine engine;
    ObservationEngine observed;
    DigitalControls controls;
    std::shared_ptr<VelocityTrace> velocityTrace;
    std::shared_ptr<halljoy::observation::Journal> history=std::make_shared<halljoy::observation::Journal>();
    std::shared_ptr<halljoy::observation::SnapshotTracker> snapshots=std::make_shared<halljoy::observation::SnapshotTracker>();
    std::array<halljoy::observation::Event,4096> observations{};
    std::uint64_t seenLoss=0;
    std::shared_ptr<const Profile> producerConfig;
    std::uint64_t producerEpoch = 0;
};
std::unique_ptr<SessionState> session;
// Kept after MIDI stop so Open log can include the completed playing session.
std::atomic<std::shared_ptr<VelocityTrace>> velocityTrace;
struct AttackCaptureContext {
    VelocityTrace* trace;
    std::uint64_t epoch, consumerUs;
};
void CaptureAttack(void* raw,const AttackState& key,const MotionTrace& motion,const Profile& config,const AttackContext& input) noexcept {
    auto& context=*static_cast<AttackCaptureContext*>(raw);
    VelocityTraceRecord record;
    record.epoch=context.epoch;record.consumerUs=context.consumerUs;record.context=input;
    record.motion=motion;record.touch=key.last;record.velocity=key.velocity;
    record.reference=FullVelocitySpeed(config);
    record.attack=config.attackMilli;record.release=config.releaseMilli;record.noise=config.noiseMilli;
    record.curve=config.velocityCurve;
    record.curveVersion=config.touchVersion;
    record.curveX=config.velocitySpeed;
    context.trace->Record(record);
    (void)SupportLog_RequestSnapshot(); // Explicit MIDI investigation persists without Open log.
}
void CaptureMessage(VelocityTrace& trace,std::uint64_t epoch,std::uint32_t message,
                    VelocityTraceKind kind,unsigned result) noexcept {
    const unsigned status=message&0xf0;
    if(status!=0x90 && status!=0x80)return;
    VelocityTraceRecord record;
    record.kind=kind;record.epoch=epoch;record.consumerUs=halljoy::observation::NowUs();
    record.context.code=static_cast<std::uint16_t>(Address(message)+1);
    record.velocity=(message>>16)&127;record.status=status;record.result=result;
    trace.Record(record);
    (void)SupportLog_RequestSnapshot();
}

std::atomic<bool> stopping{false}, running{false}, armed{false}, hasOwner{false}, allocated{false}, faulted{false};
std::atomic<void (*)() noexcept> lifecycleWake{nullptr};
std::atomic<std::uint64_t> stopRequestedMs{0};
std::atomic<std::uint64_t> epoch{1}, generation{1}, sentMessages{0}, errors{0}, overflows{0}, sparse{0};
std::atomic<std::uint64_t> queueExpirations{0}, pressureCoalesced{0}, maximumQueueAgeMs{0};
std::atomic<unsigned> errorCode{0}, lastGenerated{0}, lastSent{0};
std::atomic<std::uint64_t> touchAttacks{0}, touchIntervalUs{0}, touchSequence{0};
std::atomic<unsigned> touchSpeed{0}, touchTravel{0}, touchQuality{0}, touchVelocity{0};
std::atomic<std::uint64_t> historyLosses{0},invalidObservations{0},snapshotObservations{0},historySamples{0},maximumHistoryAgeUs{0};
std::atomic<MidiOutputState> state{MidiOutputState::Paused};
std::atomic<std::shared_ptr<const Profile>> connectedProfile;
// Keep physical ownership across port/reset epochs so typematic cannot rearm a pedal.
std::array<std::atomic<std::uint64_t>, halljoy::keycode::kCount> digitalEdges{};
std::array<std::atomic<std::uint32_t>, kAddressCount> generated{}, delivered{};
void FlushVelocityTrace() noexcept {
    const auto trace=velocityTrace.load(std::memory_order_acquire);
    if(!trace || !trace->Pending())return;
    try {
        auto batch=std::make_unique<VelocityTrace::Batch>();
        trace->Drain(*batch);
        static bool explained=false;
        if(!explained){
            SupportLog_Evidence("evidence.midi.velocity_trace revision=2 autosave=1 scope=midi_bound_input depth_units=permille speed_units=permille_per_second quality=1:publication,2:snapshot,3:sparse,4:unresolved motion_flags=1:snapshot,2:timestamp_known",false);
            explained=true;
        }
        char line[480]{};
        std::snprintf(line,sizeof line,"evidence.midi.trace_batch records=%u overwritten=%llu contention_total=%llu capacity=%u",
            batch->count,static_cast<unsigned long long>(batch->overwritten),
            static_cast<unsigned long long>(batch->contention),VelocityTrace::kCapacity);
        SupportLog_Evidence(line,false);
        std::snprintf(line,sizeof line,"evidence.midi.trace_health history_samples=%llu history_losses=%llu invalid=%llu snapshot_samples=%llu maximum_age_us=%llu queue_overflows=%llu send_errors=%llu queue_expirations=%llu pressure_coalesced=%llu maximum_queue_age_ms=%llu",
            static_cast<unsigned long long>(historySamples.load()),static_cast<unsigned long long>(historyLosses.load()),
            static_cast<unsigned long long>(invalidObservations.load()),static_cast<unsigned long long>(snapshotObservations.load()),
            static_cast<unsigned long long>(maximumHistoryAgeUs.load()),static_cast<unsigned long long>(overflows.load()),
            static_cast<unsigned long long>(errors.load()),static_cast<unsigned long long>(queueExpirations.load()),
            static_cast<unsigned long long>(pressureCoalesced.load()),static_cast<unsigned long long>(maximumQueueAgeMs.load()));
        SupportLog_Evidence(line,false);
        for(unsigned i=0;i<batch->count;++i)
            WriteVelocityTrace(batch->records[i],[](const char* text){SupportLog_Evidence(text,false);});
    } catch (...) {
        SupportLog_Event("midi.trace_export_failed",1);
    }
}
HANDLE thread = nullptr;
volatile LONG wakeSequence = 0;
void Signal() noexcept {
    InterlockedIncrement(&wakeSequence);
    WakeByAddressSingle(const_cast<LONG*>(&wakeSequence));
}
std::mutex lifecycle, producer;
void WakeLifecycle() noexcept { if (auto wake = lifecycleWake.load(std::memory_order_acquire)) wake(); }
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
MidiTestApi testApi{};
std::atomic<std::uint64_t> testStarts{0}, testScans{0}, testTicks{0}, testEnumerations{0};
#endif
std::uint64_t QueueClockMs() noexcept {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    if (testApi.queueClockMs) return testApi.queueClockMs();
#endif
    return GetTickCount64();
}
unsigned Open(const std::wstring& name, std::uintptr_t& result) {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    if (testApi.open) return testApi.open(name, result);
#endif
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy::rust_midi_delivery::halljoy_winmm_open_v1(name.data(), name.size(), &result);
#else
    unsigned matches = 0; UINT id = 0;
    for (UINT i = 0, count = midiOutGetNumDevs(); i < count; ++i) {
        MIDIOUTCAPSW caps{};
        if (midiOutGetDevCapsW(i, &caps, sizeof(caps)) == MMSYSERR_NOERROR && name == caps.szPname) {
            id = i; ++matches;
        }
    }
    if (matches != 1) return MMSYSERR_BADDEVICEID;
    HMIDIOUT port = nullptr;
    const auto error = midiOutOpen(&port, id, 0, 0, CALLBACK_NULL);
    result = reinterpret_cast<std::uintptr_t>(port);
    return error;
#endif
}
unsigned Send(std::uintptr_t port, std::uint32_t message) {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    if (testApi.send) return testApi.send(port, message);
#endif
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy::rust_midi_delivery::halljoy_winmm_send_v1(port, message);
#else
    return midiOutShortMsg(reinterpret_cast<HMIDIOUT>(port), message);
#endif
}
void Close(std::uintptr_t port) {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    if (testApi.close) { testApi.close(port); return; }
#endif
#if defined(HALLJOY_RUST_MAPPING)
    halljoy::rust_midi_delivery::halljoy_winmm_close_v1(port);
#else
    (void)midiOutClose(reinterpret_cast<HMIDIOUT>(port));
#endif
}
// Port ownership depends only on the destination. A velocity edit affects
// future attacks and must not interrupt a sounding chord or reopen WinMM.
bool SameDestination(const Profile& a, const Profile& b) noexcept {
    return &a == &b || (a.enabled == b.enabled && a.port == b.port);
}
bool RetainsVoices(const Profile& a, const Profile& b) noexcept {
    return SameDestination(a, b) && a.attackMilli == b.attackMilli &&
        a.releaseMilli == b.releaseMilli && a.noiseMilli == b.noiseMilli &&
        a.depthPressure == b.depthPressure && a.keys == b.keys && a.qwerty == b.qwerty;
}

void SetState(MidiOutputState next, unsigned error = 0) noexcept {
    if (state.exchange(next) != next || errorCode.load() != error) {
        errorCode.store(error);
        generation.fetch_add(1, std::memory_order_release);
        SupportLog_Event("midi.output_state", static_cast<unsigned>(next), SupportLog_Data(error));
    }
}
void ClearGenerated() noexcept {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    ++testScans;
#endif
    bool changed = false;
    for (auto& value : generated) changed = value.exchange(0, std::memory_order_relaxed) != 0 || changed;
    if (changed) generation.fetch_add(1, std::memory_order_release);
}
void ReportSend(SessionState& work, std::uint64_t seenEpoch, std::uint32_t message, unsigned error) noexcept {
    CaptureMessage(*work.velocityTrace,seenEpoch,message,VelocityTraceKind::Sent,error);
    if (error) { errorCode.store(error); errors.fetch_add(1); return; }
    sentMessages.fetch_add(1, std::memory_order_relaxed);
    const unsigned address = Address(message), type = message & 0xF0, value = (message >> 16) & 127;
    if (type == 0x90) {
        lastSent.store((address + 1) | (value << 12), std::memory_order_relaxed);
        delivered[address].store(value, std::memory_order_relaxed);
    } else if (type == 0x80) {
        delivered[address].store(0, std::memory_order_relaxed);
    } else if (type == 0xA0) {
        const auto old = delivered[address].load(std::memory_order_relaxed);
        delivered[address].store((old & 255) | (value << 8), std::memory_order_relaxed);
    }
    generation.fetch_add(1, std::memory_order_release);
}
void ClearDelivered() noexcept {
    for (auto& value : delivered) value.store(0, std::memory_order_relaxed);
    generation.fetch_add(1, std::memory_order_release);
}
void ReportExpired(std::uint64_t expected, std::uint64_t age) noexcept {
    if (epoch.compare_exchange_strong(expected,expected+1,std::memory_order_acq_rel)) {
        queueExpirations.fetch_add(1, std::memory_order_relaxed);
        SupportLog_Event("midi.queue_expired",age);
    }
}
void ReportWorkerFailure() noexcept {
    errors.fetch_add(1); SetState(MidiOutputState::Error, ERROR_UNHANDLED_EXCEPTION);
    faulted.store(true, std::memory_order_release);
    SupportLog_Event("midi.worker_failed", 1);
}

#if defined(HALLJOY_RUST_MAPPING)
using namespace halljoy::rust_midi_delivery;

struct WinmmWorkerContext {
    SessionState& work;
    Event event, pending;
    std::shared_ptr<const Profile> current;
};

static_assert(sizeof(wchar_t) == sizeof(std::uint16_t) && PortNameCapacity == MAXPNAMELEN);
static_assert(static_cast<unsigned>(MidiOutputState::Monitor) == 1 &&
    static_cast<unsigned>(MidiOutputState::Connected) == 2 &&
    static_cast<unsigned>(MidiOutputState::MissingPort) == 3 &&
    static_cast<unsigned>(MidiOutputState::Error) == 4 &&
    static_cast<unsigned>(MidiOutputState::Disabled) == 5);

const WorkerApi kWorkerApi{
    [](void*, WorkerStatus* status) {
        status->stopping = stopping.load(std::memory_order_acquire);
        status->wake = InterlockedCompareExchange(&wakeSequence, 0, 0);
        status->epoch = epoch.load(std::memory_order_acquire);
    },
    [](bool queue) -> std::uint64_t { return queue ? QueueClockMs() : GetTickCount64(); },
    [](void* raw, std::uint32_t operation, QueueEvent* out) {
        auto& host = *static_cast<WinmmWorkerContext*>(raw);
        const Event* event = nullptr;
        switch (static_cast<QueueOp>(operation)) {
        case QueueOp::Next:
            if (host.pending.config) host.event = std::exchange(host.pending, {});
            else if (!host.work.queue.Pop(host.event)) { host.event = {}; return false; }
            event = &host.event;
            break;
        case QueueOp::Prefetch:
            if (!host.work.queue.Pop(host.pending)) return false;
            event = &host.pending;
            break;
        case QueueOp::DiscardPrefetched:
            host.pending = {};
            return true;
        }
        if (!event) return false;
        *out = {event->epoch, event->queuedMs, event->config.get(), event->message};
        return true;
    },
    [](void* raw) {
        const auto& host = *static_cast<WinmmWorkerContext*>(raw);
        return host.current != host.event.config &&
            (!host.current || !SameDestination(*host.current, *host.event.config));
    },
    [](void* raw) {
        auto& host = *static_cast<WinmmWorkerContext*>(raw);
        host.current = host.event.config;
        const auto mode = !host.current->enabled ? Mode::Disabled :
            (host.current->port.empty() ? Mode::Monitor : Mode::Port);
        return static_cast<std::uint32_t>(mode);
    },
    [](void* raw, bool connected) {
        const auto& host = *static_cast<WinmmWorkerContext*>(raw);
        connectedProfile.store(connected ? host.current : nullptr, std::memory_order_release);
    },
    [] { epoch.fetch_add(1, std::memory_order_acq_rel); },
    [](std::uint64_t expected, std::uint64_t age) { ReportExpired(expected, age); },
    [](std::uint32_t value, std::uint32_t error) { SetState(static_cast<MidiOutputState>(value), error); },
    [](void* raw, std::uintptr_t* port) {
        const auto& host = *static_cast<WinmmWorkerContext*>(raw);
        return Open(host.current->port, *port);
    },
    &Send,
    &Close,
    [](void* raw, std::uint64_t seenEpoch, std::uint32_t message, std::uint32_t error) {
        ReportSend(static_cast<WinmmWorkerContext*>(raw)->work, seenEpoch, message, error);
    },
    [] { ClearDelivered(); },
    [](std::uint32_t metric, std::uint64_t value) {
        if (static_cast<Metric>(metric) == Metric::MergedPressure) {
            pressureCoalesced.fetch_add(value, std::memory_order_relaxed);
        } else if (value > maximumQueueAgeMs.load(std::memory_order_relaxed)) {
            // Only the output owner updates this maximum.
            maximumQueueAgeMs.store(value, std::memory_order_relaxed);
        }
    },
    [](std::int32_t observed) {
        LONG expected = observed;
        return WaitOnAddress(&wakeSequence, &expected, sizeof(expected), 1000) ||
            GetLastError() == ERROR_TIMEOUT;
    },
    [] { ReportWorkerFailure(); },
};
#endif

unsigned __stdcall Worker(void* context) noexcept {
    auto& work = *static_cast<SessionState*>(context);
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    ++testStarts;
#endif
#if defined(HALLJOY_RUST_MAPPING)
    WinmmWorkerContext host{work, {}, {}, {}};
    halljoy_midi_run_worker_v1(&host, &kWorkerApi);
#else
    std::uintptr_t port = 0;
    std::shared_ptr<const Profile> current;
    OutputLedger ledger;
    CleanupMessages cleanup{};
    auto seenEpoch = epoch.load(std::memory_order_acquire);
    std::uint64_t nextRetry = 0;
    auto send = [&](std::uint32_t message) {
        const auto error = Send(port, message);
        ReportSend(work, seenEpoch, message, error);
        if (!error) ledger.Complete(message);
        return !error;
    };
    auto release = [&] {
        bool ok = true;
        const auto count = ledger.Clear(cleanup);
        if (port) {
            for (std::size_t i = 0; i < count; ++i) ok = send(cleanup[i]) && ok;
        }
        ClearDelivered();
        return ok;
    };
    auto close = [&] {
        if (port) connectedProfile.store(nullptr, std::memory_order_release);
        release();
        if (port) { Close(port); port = 0; }
    };
    const auto connected = [&] {
        // A fresh endpoint must not replay a held key or old queued attacks.
        epoch.fetch_add(1, std::memory_order_acq_rel);
        connectedProfile.store(current, std::memory_order_release);
        SetState(MidiOutputState::Connected);
    };
    auto recoverPort = [&] {
        const auto error = errorCode.load();
        close();
        SetState(MidiOutputState::Error, error);
        nextRetry = GetTickCount64() + 1000;
    };
    Event pending;
    try {
        while (!stopping.load(std::memory_order_acquire)) {
            LONG observedWake = InterlockedCompareExchange(&wakeSequence, 0, 0);
            const auto nextEpoch = epoch.load(std::memory_order_acquire);
            if (nextEpoch != seenEpoch) {
                if (!release()) recoverPort();
                seenEpoch = nextEpoch;
            }
            Event event;
            if (pending.config || work.queue.Pop(event)) {
                if (pending.config) event = std::exchange(pending, {});
                // Recheck immediately before I/O; Panic invalidates every queued old attack.
                if (event.epoch != epoch.load(std::memory_order_acquire)) continue;
                if (!current || !SameDestination(*current, *event.config)) {
                    close(); current = event.config; nextRetry = 0;
                }
                if (!current->enabled) { SetState(MidiOutputState::Disabled); continue; }
                if (current->port.empty()) { SetState(MidiOutputState::Monitor); continue; }
                if (!port && GetTickCount64() >= nextRetry) {
                    const auto error = Open(current->port, port);
                    if (error) {
                        port = 0; nextRetry = GetTickCount64() + 1000;
                        SetState(error == MMSYSERR_BADDEVICEID ? MidiOutputState::MissingPort : MidiOutputState::Error, error);
                    } else {
                        connected();
                        continue;
                    }
                }
                if (!port || !event.message) continue;
                if ((event.message & 0xF0) == 0xA0) {
                    for (unsigned i = 1; i < kMaxPressureBatch && work.queue.Pop(pending); ++i) {
                        // Only adjacent pressure for the same note may be collapsed.
                        if (pending.epoch != event.epoch || pending.config != event.config ||
                            (pending.message & 0xFFFF) != (event.message & 0xFFFF)) break;
                        event.message = pending.message;
                        pending = {};
                        pressureCoalesced.fetch_add(1, std::memory_order_relaxed);
                    }
                }
                if (stopping.load(std::memory_order_acquire) ||
                    event.epoch != epoch.load(std::memory_order_acquire)) continue;
                const auto now = QueueClockMs();
                const auto age = now >= event.queuedMs ? now - event.queuedMs : 0;
                // Only this worker updates the maximum.
                if (age > maximumQueueAgeMs.load(std::memory_order_relaxed))
                    maximumQueueAgeMs.store(age, std::memory_order_relaxed);
                if (age >= kMaxQueueAgeMs) {
                    ReportExpired(event.epoch, age);
                    // The next pass releases previously delivered notes and drops the stale epoch.
                    continue;
                }
                if (!ledger.Prepare(event.message)) continue;
                if (!send(event.message)) {
                    recoverPort();
                    epoch.fetch_add(1, std::memory_order_acq_rel);
                }
            } else {
                // Recovery continues while keys are idle; never reopen from the realtime owner.
                if (current && current->enabled && !current->port.empty() && !port && GetTickCount64() >= nextRetry) {
                    const auto error = Open(current->port, port);
                    nextRetry = GetTickCount64() + 1000;
                    if (!error) connected();
                    else { port = 0; SetState(error == MMSYSERR_BADDEVICEID ? MidiOutputState::MissingPort : MidiOutputState::Error, error); }
                }
                const BOOL woke = WaitOnAddress(&wakeSequence, &observedWake, sizeof(observedWake), 1000);
                if (!woke && GetLastError() != ERROR_TIMEOUT) throw 1;
            }
        }
    } catch (...) {
        ReportWorkerFailure();
    }
    close();
#endif
    running.store(false, std::memory_order_release);
    WakeLifecycle();
    return 0;
}
bool Push(SessionState& work, const std::shared_ptr<const Profile>& config, std::uint64_t value, std::uint32_t message) noexcept {
    if (work.queue.Push({config, value, message, message ? QueueClockMs() : 0})) {
        CaptureMessage(*work.velocityTrace,value,message,VelocityTraceKind::Queued,0);
        Signal(); return true;
    }
    overflows.fetch_add(1, std::memory_order_relaxed);
    epoch.fetch_add(1, std::memory_order_acq_rel);
    Signal();
    SupportLog_Event("midi.queue_overflow", overflows.load());
    return false;
}
}

// Only control owners hold lifecycle. Realtime tries producer without waiting.
namespace {
void ReleaseSession() noexcept {
    CloseHandle(thread); thread = nullptr;
    halljoy::observation::SetCapture(false);
    halljoy::observation::current.store(nullptr,std::memory_order_release);
    halljoy::observation::uap.store(nullptr);
    session.reset(); allocated.store(false, std::memory_order_release);
    hasOwner.store(false, std::memory_order_release);
    ClearGenerated();
}
bool StartSession() noexcept {
    if (!armed.load() || !Get()->enabled || faulted.load()) return !faulted.load();
    try {
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
        if (testApi.rejectStart && testApi.rejectStart()) throw 1;
#endif
        session = std::make_unique<SessionState>();
        auto trace=velocityTrace.load(std::memory_order_acquire);
        if(!trace){
            trace=std::make_shared<VelocityTrace>();
            velocityTrace.store(trace,std::memory_order_release);
        }
        session->velocityTrace=std::move(trace);
        session->engine.EnableDiagnostics();
        session->observed.EnableDiagnostics();
        SupportLog_SetMidiEvidenceProvider(&FlushVelocityTrace);
        halljoy::observation::uap.store(session->snapshots);
        allocated.store(true, std::memory_order_release);
        session->queue.Push({Get(), epoch.load(), 0}); // Connect without requiring an input tick.
        stopping.store(false); stopRequestedMs.store(0); running.store(true);
        thread = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, Worker, session.get(), 0, nullptr));
        if (!thread) throw 1;
        hasOwner.store(true, std::memory_order_release);
        halljoy::observation::current.store(session->history,std::memory_order_release);
        halljoy::observation::SetCapture(true);
        return true;
    } catch (...) {
        running.store(false); session.reset(); allocated.store(false);
        halljoy::observation::uap.store(nullptr);
        faulted.store(true); SetState(MidiOutputState::Error, ERROR_NOT_ENOUGH_MEMORY);
        SupportLog_Event("midi.start_failed", ERROR_NOT_ENOUGH_MEMORY);
        return false;
    }
}
void RequestStop() noexcept {
    halljoy::observation::SetCapture(false);
    halljoy::observation::current.store(nullptr,std::memory_order_release);
    halljoy::observation::uap.store(nullptr,std::memory_order_release);
    // Publish the deadline before the stopping flag so concurrent supervision
    // cannot mistake an uninitialized deadline for a five-second timeout.
    std::uint64_t unset = 0;
    stopRequestedMs.compare_exchange_strong(unset, GetTickCount64(), std::memory_order_acq_rel);
    running.store(false, std::memory_order_release);
    if (!stopping.exchange(true, std::memory_order_acq_rel)) {
        epoch.fetch_add(1, std::memory_order_acq_rel);
        Signal();
    }
}
void ProfileEnabledChanged() noexcept {
    if (!Get()->enabled && hasOwner.load(std::memory_order_acquire)) RequestStop();
    if (armed.load(std::memory_order_acquire)) WakeLifecycle();
}
}
void MidiOutput_SetLifecycleWake(void (*wake)() noexcept) noexcept { lifecycleWake.store(wake); }
bool MidiOutput_Start() noexcept {
    std::lock_guard<std::mutex> lock(lifecycle);
    std::lock_guard<std::mutex> source(producer);
    if (thread) return running.load() && !stopping.load();
    armed.store(true, std::memory_order_release);
    onEnabledChanged.store(&ProfileEnabledChanged, std::memory_order_release);
    faulted.store(false);
    if (!Get()->enabled) { SetState(MidiOutputState::Disabled); return true; }
    return StartSession();
}
bool MidiOutput_Reconcile() noexcept {
    if (!armed.load(std::memory_order_acquire)) return true;
    const bool wanted = Get()->enabled;
    if (wanted && running.load(std::memory_order_acquire) && !stopping.load()) return true;
    if (!wanted && !hasOwner.load(std::memory_order_acquire) && !faulted.load()) return true;
    std::lock_guard<std::mutex> lock(lifecycle);
    std::lock_guard<std::mutex> source(producer);
    if (!armed.load()) return true;
    if (thread) {
        RequestStop();
        const auto wait = WaitForSingleObject(thread, 0); // Never wait on an external driver here.
        if (wait == WAIT_TIMEOUT) {
            if (GetTickCount64() - stopRequestedMs.load() >= 5000 && !faulted.exchange(true)) {
                SetState(MidiOutputState::Error, ERROR_TIMEOUT);
                SupportLog_Event("midi.stop_failed", WAIT_TIMEOUT, SupportLog_Win32(ERROR_TIMEOUT));
            }
            return !faulted.load();
        }
        if (wait != WAIT_OBJECT_0) { SetState(MidiOutputState::Error, GetLastError()); return false; }
        // A preempted HID/bridge publication may still have a short-lived lease.
        // Reap only here, so its last release never frees the large ring on HID.
        if(session->history.use_count()!=1 || session->snapshots.use_count()!=1) {
            if(GetTickCount64()-stopRequestedMs.load()>=5000 && !faulted.exchange(true)) {
                SetState(MidiOutputState::Error,ERROR_TIMEOUT);
                SupportLog_Event("midi.history_stop_failed",1,SupportLog_Win32(ERROR_TIMEOUT));
            }
            return !faulted.load();
        }
        ReleaseSession();
    }
    if (!Get()->enabled) {
        faulted.store(false); SetState(MidiOutputState::Disabled); return true;
    }
    return StartSession();
}
bool MidiOutput_Stop() noexcept {
    std::lock_guard<std::mutex> lock(lifecycle);
    std::lock_guard<std::mutex> source(producer);
    armed.store(false, std::memory_order_release);
    if (!thread) { SetState(MidiOutputState::Paused); return true; }
    RequestStop();
    const auto stopDeadline=GetTickCount64()+5000;
    const DWORD wait = WaitForSingleObject(thread, 5000);
    if (wait != WAIT_OBJECT_0) {
        SupportLog_Event("midi.stop_failed", wait, SupportLog_Win32(wait == WAIT_TIMEOUT ? ERROR_TIMEOUT : GetLastError()));
        return false; // Retain private state and handle until the owner really exits.
    }
    const auto leaseDeadline=stopDeadline;
    while(session->history.use_count()!=1 || session->snapshots.use_count()!=1) {
        if(GetTickCount64()>=leaseDeadline) {
            SupportLog_Event("midi.history_stop_failed",1,SupportLog_Win32(ERROR_TIMEOUT));
            return false; // Retain state until all acquisition references have returned.
        }
        Sleep(1);
    }
    ReleaseSession(); faulted.store(false);
    SetState(MidiOutputState::Paused);
    return true;
}
void MidiOutput_Panic() noexcept {
    if (!hasOwner.load(std::memory_order_acquire)) return;
    epoch.fetch_add(1, std::memory_order_acq_rel);
    ClearGenerated();
    Signal(); // Immediate wake, without borrowed-handle races or external I/O.
}
void MidiOutput_Retry() noexcept {
    // Port recovery is bounded; an explicitly retried start can recover allocation failure.
    if (!hasOwner.load()) faulted.store(false);
    MidiOutput_Panic();
    if (armed.load()) WakeLifecycle();
}
void MidiOutput_ObserveDigitalKey(std::uint16_t hid, bool down, std::uint64_t tick) noexcept {
    if (!halljoy::keycode::IsSupported(hid)) return;
    const auto capturedEpoch = epoch.load(std::memory_order_acquire);
    // Track physical release even with MIDI off so switching profiles cannot
    // turn a repeated make into a newly pressed control.
    auto& physicalEdge = digitalEdges[hid];
    auto previous = physicalEdge.load(std::memory_order_relaxed);
    const auto update = (tick << 1) | std::uint64_t(down);
    do {
        if ((previous >> 1) > tick || previous == update) return;
    } while (!physicalEdge.compare_exchange_weak(previous, update, std::memory_order_relaxed));
    if (bool(previous & 1) == down || !running.load(std::memory_order_acquire)) return;
    const auto config = Get();
    const auto code = config->keys[hid];
    if (!config->enabled || !IsControlBinding(code)) return;
    halljoy::observation::Event event{};
    event.kind = Kind::DigitalControl; event.source = capturedEpoch; event.connection = tick;
    event.hid = hid; event.physical = code; event.milli = down ? 1000 : 0;
    halljoy::observation::Record(event);
}

void MidiOutput_ReleaseDigitalControls(std::uint64_t tick) noexcept {
    for (auto& physicalEdge : digitalEdges) {
        auto previous = physicalEdge.load(std::memory_order_relaxed);
        while ((previous >> 1) <= tick &&
               !physicalEdge.compare_exchange_weak(previous, tick << 1, std::memory_order_relaxed)) {}
    }
    halljoy::observation::Event event{};
    event.kind = Kind::ReleaseControls; event.source = epoch.load(std::memory_order_acquire);
    event.connection = tick;
    halljoy::observation::Record(event);
}

void MidiOutput_Tick(Input (*read)(void*, std::uint16_t), void* context,
                     void (*visit)(void*,halljoy::observation::Sink)) {
    if (!running.load(std::memory_order_acquire)) return;
    std::unique_lock<std::mutex> source(producer, std::try_to_lock);
    if (!source.owns_lock() || !running.load(std::memory_order_acquire)) return;
    const auto config = Get();
    if (!config->enabled) return;
    auto& work = *session;
    auto& engine = work.engine;
    auto& producerConfig = work.producerConfig;
    auto& producerEpoch = work.producerEpoch;
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    ++testTicks;
#endif
    // Published profiles are immutable. Compare key maps only on replacement.
    const bool profileChanged = producerConfig != config;
    const bool reset = profileChanged && producerConfig && !RetainsVoices(*config, *producerConfig);
    if (reset) MidiOutput_Panic();
    const auto value = epoch.load(std::memory_order_acquire);
    if (!producerConfig || reset || producerEpoch != value) {
        engine.Reset([&](std::uint32_t message) { (void)Push(work, config, value, message); });
        work.observed.Reset([&](std::uint32_t message) { (void)Push(work, config, value, message); });
        work.controls = {};
        work.history->Discard();
        if (!Push(work, config, value, 0)) return;
        producerEpoch = value;
    }
    if (profileChanged) producerConfig = config;
    const auto nowUs=halljoy::observation::NowUs();
    AttackCaptureContext capture{work.velocityTrace.get(),value,nowUs};
    const AttackSink diagnostics{&capture,&CaptureAttack};
    bool queueOk = true;
    auto emit=[&](std::uint32_t message) {
        if ((message & 0xF0) == 0x90)
            lastGenerated.store((Address(message) + 1) | (((message >> 16) & 127) << 12), std::memory_order_relaxed);
        if (queueOk) queueOk = Push(work, config, value, message);
    };
    const auto losses=work.history->lost.load()+work.history->malformed.load();
    if(losses!=work.seenLoss) {
        work.seenLoss=losses;historyLosses.fetch_add(1);
        work.observed.Reset(emit);work.history->Discard();
        SupportLog_Event("midi.history_loss",losses);
        MidiOutput_Panic();return; // Never replay an incomplete old attack backlog.
    }
    if (!visit) {
        // Compatibility/test callers explicitly have latest-value timing only.
        const auto count=work.history->Drain(work.observations.data(),work.observations.size());
        for (std::size_t i=0; i<count; ++i) work.controls.Apply(work.observations[i],*config,value,emit);
        engine.Tick(*config,nowUs,[&](std::uint16_t hid) {return read(context,hid);},emit,diagnostics,
            work.controls.modifiers);
    } else {
        // Preserve existing per-key transport demand, but never use the legacy
        // cross-provider maximum as an observed MIDI sample.
        if(read) for(unsigned hid=1;hid<config->keys.size();++hid)
            if(IsNoteBinding(config->keys[hid])) (void)read(context,static_cast<std::uint16_t>(hid));
        work.observed.BeginFrame(*config);
        const auto capacityBefore=work.observed.CapacityLoss();
        struct Routes { ObservationEngine* engine;const Profile* config;decltype(emit)* output; } routes{&work.observed,config.get(),&emit};
        visit(context,{&routes,+[](void* opaque,const halljoy::observation::Event& event) {
            auto& route=*static_cast<Routes*>(opaque);route.engine->Route(event,*route.config,*route.output);
        }});
        const auto count=work.history->Drain(work.observations.data(),work.observations.size());
        for(std::size_t i=0;i<count;++i) {
            const auto& event=work.observations[i];
            if(event.timing==halljoy::observation::Timing::HostSnapshot) ++snapshotObservations;
            if (work.controls.Apply(event,*config,value,emit)) continue;
            work.observed.Replay(event,*config,emit,diagnostics,work.controls.modifiers);
            const auto age=nowUs>=event.timeUs?nowUs-event.timeUs:0;
            maximumHistoryAgeUs.store(std::max(maximumHistoryAgeUs.load(),age));
        }
        if(work.observed.CapacityLoss()!=capacityBefore) {
            historyLosses.fetch_add(1);work.observed.Reset(emit);work.history->Discard();
            const auto lossCount=historyLosses.load();
            if((lossCount&(lossCount-1))==0) SupportLog_Event("midi.history_capacity",2048);
            MidiOutput_Panic();return;
        }
        historySamples.fetch_add(count);
        work.observed.EndFrame(*config,emit);
        invalidObservations.store(work.observed.Invalid()+work.observed.CapacityLoss());
    }
    bool changed = false;
    const auto& notes = visit ? work.observed.Notes() : engine.Notes();
    for (unsigned a = 0; a < kAddressCount; ++a) {
        const unsigned packed = notes[a].velocity | (unsigned(notes[a].pressure) << 8);
        changed = generated[a].exchange(packed, std::memory_order_relaxed) != packed || changed;
    }
    sparse.store(visit ? work.observed.SparseAttacks() : engine.SparseAttacks(), std::memory_order_relaxed);
    const auto& touch = visit ? work.observed.Touch() : engine.Touch();
    if (touchAttacks.load(std::memory_order_relaxed) != touch.attacks) {
        touchSequence.fetch_add(1, std::memory_order_acq_rel);
        touchSpeed.store(touch.speedMilli, std::memory_order_relaxed);
        touchTravel.store(touch.travelMilli, std::memory_order_relaxed);
        touchIntervalUs.store(touch.intervalUs, std::memory_order_relaxed);
        touchQuality.store(static_cast<unsigned>(touch.quality), std::memory_order_relaxed);
        touchVelocity.store(touch.velocity,std::memory_order_relaxed);
        touchAttacks.store(touch.attacks, std::memory_order_relaxed);
        touchSequence.fetch_add(1, std::memory_order_release);
        changed = true;
    }
    if (changed) generation.fetch_add(1, std::memory_order_release);
}
std::shared_ptr<const Profile> MidiOutput_BlockingProfile() noexcept {
    if (state.load(std::memory_order_acquire) != MidiOutputState::Connected ||
        stopping.load(std::memory_order_acquire)) return {};
    const auto config = Get();
    if (!config->enabled || !config->blockBoundKeys) return {};
    const auto active = connectedProfile.load(std::memory_order_acquire);
    return active && config->port == active->port ? config : nullptr;
}

std::vector<MidiPort> MidiOutput_Ports() {
    std::vector<MidiPort> ports;
    if (!NeedsAnalog()) return ports;
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
    ++testEnumerations;
#endif
#if defined(HALLJOY_RUST_MAPPING)
    using namespace halljoy::rust_midi_delivery;
    for (std::uint32_t i = 0, count = halljoy_winmm_count_v1(); i < count; ++i) {
        wchar_t name[PortNameCapacity]{};
        if (halljoy_winmm_name_v1(i, &name)) ports.push_back({name, false});
    }
#else
    for (UINT i = 0, count = midiOutGetNumDevs(); i < count; ++i) {
        MIDIOUTCAPSW caps{};
        if (midiOutGetDevCapsW(i, &caps, sizeof(caps)) == MMSYSERR_NOERROR) ports.push_back({caps.szPname, false});
    }
#endif
    for (auto& port : ports) {
        unsigned count = 0;
        for (const auto& other : ports) if (port.name == other.name) ++count;
        port.ambiguous = count != 1;
    }
    return ports;
}
void MidiOutput_GetTelemetry(MidiTelemetry& out) noexcept {
    out = {};
    out.state = state.load(); out.error = errorCode.load();
    out.lastGenerated = lastGenerated.load(); out.lastSent = lastSent.load();
    out.sentMessages = sentMessages.load(); out.sendErrors = errors.load();
    out.overflows = overflows.load(); out.sparseAttacks = sparse.load();
    out.queueExpirations = queueExpirations.load();
    out.coalescedPressure = pressureCoalesced.load();
    out.maximumQueueAgeMs = maximumQueueAgeMs.load();
    for (unsigned attempt = 0; attempt < 4; ++attempt) {
        const auto before = touchSequence.load(std::memory_order_acquire);
        if (before & 1) continue;
        TouchReport touch{};
        touch.attacks = touchAttacks.load(std::memory_order_relaxed);
        touch.sparse = out.sparseAttacks;
        touch.speedMilli = touchSpeed.load(std::memory_order_relaxed);
        touch.travelMilli = touchTravel.load(std::memory_order_relaxed);
        touch.intervalUs = touchIntervalUs.load(std::memory_order_relaxed);
        touch.quality = static_cast<TouchQuality>(touchQuality.load(std::memory_order_relaxed));
        touch.velocity = touchVelocity.load(std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_acquire);
        if (touchSequence.load(std::memory_order_relaxed) == before) { out.touch = touch; break; }
    }
    out.historyLosses=historyLosses.load();out.invalidObservations=invalidObservations.load();
    out.snapshotObservations=snapshotObservations.load();out.historySamples=historySamples.load();
    out.maximumHistoryAgeUs=maximumHistoryAgeUs.load();
    if(const auto tracker=halljoy::observation::uap.load()) {out.snapshotGaps=tracker->gaps.load();out.uapHistoryMode=tracker->streamMode.load();}
    for (unsigned a = 0; a < kAddressCount; ++a) {
        const auto g = generated[a].load(std::memory_order_relaxed), d = delivered[a].load(std::memory_order_relaxed);
        out.generated[a] = {static_cast<std::uint8_t>(g & 255), static_cast<std::uint8_t>((g >> 8) & 255)};
        out.sent[a] = {static_cast<std::uint8_t>(d & 255), static_cast<std::uint8_t>((d >> 8) & 255)};
        out.generatedActive += (g & 255) != 0; out.sentActive += (d & 255) != 0;
    }
}
std::uint64_t MidiOutput_Generation() noexcept { return generation.load(std::memory_order_acquire); }
std::uint64_t MidiOutput_StatusToken() noexcept { return static_cast<std::uint64_t>(errorCode.load()) << 32 | static_cast<unsigned>(state.load()); }
std::wstring MidiOutput_Status() {
    switch (state.load()) {
    case MidiOutputState::Connected: return UiText(L"MIDI output connected");
    case MidiOutputState::Monitor: return UiText(L"Monitor only. Select a MIDI output.");
    case MidiOutputState::MissingPort: return UiText(L"Port missing or ambiguous. Reconnect it or select another.");
    case MidiOutputState::Error: return UiCompose(faulted.load()
        ? L"MIDI error {0}. Toggle MIDI or restart HallJoy."
        : L"MIDI error {0}. Retrying.", {std::to_wstring(errorCode.load())});
    case MidiOutputState::Disabled: return UiText(L"MIDI device disabled");
    default: return UiText(L"MIDI output paused");
    }
}
#if defined(HALLJOY_MIDI_OUTPUT_TEST)
void MidiOutput_TestApi(MidiTestApi api) { testApi = api; }
MidiTestStats MidiOutput_TestStats() noexcept {
    return {hasOwner.load(), allocated.load(), testStarts.load(), testScans.load(), testTicks.load(), testEnumerations.load()};
}
#endif
