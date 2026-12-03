#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "halljoy_madlions.h"
#include "halljoy_uap_poll_pacing.h"
#include "madlions_rust_backend.h"
#include "native_analog_backend.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "rust_hid_stream.h"
#include "support_log.h"

#include <atomic>
#include <bit>
#include <chrono>
#include <memory>
#include <thread>

namespace halljoy::madlions_rust {
namespace {
using namespace rust_hid_stream;
constexpr auto kProtocol = NativeAnalogProtocol::MadlionsTravel;
constexpr DWORD kTimeoutMs = 100;
using Request = std::array<std::uint8_t, HALLJOY_MADLIONS_REQUEST_BYTES>;
using Depths = std::array<std::uint16_t, HALLJOY_MADLIONS_PER_CHUNK>;
static_assert(sizeof(HallJoyMadlionsPollV1) == 170);

std::vector<Target> Discover() {
    return rust_hid_stream::Discover([](const std::wstring& path) {
        return path.find(L"vid_373b&pid_") != std::wstring::npos;
    }, [](const HIDD_ATTRIBUTES& attributes, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
        return caps.UsagePage == 0xff60 && caps.Usage == 0x61 &&
            caps.OutputReportByteLength == Request{}.size() && caps.InputReportByteLength >= 27 &&
            halljoy_madlions_slot_count_v1(attributes.VendorID, attributes.ProductID);
    });
}

bool Cancelled(HANDLE cancel) {
    return cancel && WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT;
}

class CommandLock {
public:
    CommandLock(HANDLE mutex, HANDLE cancel) : mutex_(mutex) {
        const HANDLE waits[] = {mutex, cancel};
        const auto status = WaitForMultipleObjects(cancel ? 2 : 1, waits, FALSE, kTimeoutMs);
        if (status == WAIT_OBJECT_0 || status == WAIT_ABANDONED_0) error = ERROR_SUCCESS;
        else if (status == WAIT_OBJECT_0 + 1) error = ERROR_OPERATION_ABORTED;
        else error = status == WAIT_TIMEOUT ? ERROR_TIMEOUT : GetLastError();
    }
    ~CommandLock() { if (!error) ReleaseMutex(mutex_); }
    CommandLock(const CommandLock&) = delete;
    CommandLock& operator=(const CommandLock&) = delete;
    DWORD error;
private:
    HANDLE mutex_;
};

class Channel {
public:
    explicit Channel(const Target& source)
        : source_(source), device_(Open(source, GENERIC_READ | GENERIC_WRITE)),
          error_(device_.Valid() ? ERROR_SUCCESS : GetLastError()),
          event_(device_.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr),
          mutex_(event_.Valid() ? CreateMutexW(nullptr, FALSE, L"MadlionsMtx") : nullptr) {
        if (!mutex_.Valid() && !error_) error_ = GetLastError();
    }

    DWORD OpenError() const { return error_; }
    HANDLE Mutex() const { return mutex_.value; }

    DWORD ReadChunk(std::uint8_t offset, HANDLE cancel, Report& reply, DWORD& bytes) {
        if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
        Request request{};
        if (!halljoy_madlions_request_v1(source_.pid, offset, request.data())) return ERROR_INVALID_PARAMETER;
        // The shared collection may still contain a late reply from an older poll.
        if (!HidD_FlushQueue(device_.value)) return GetLastError();
        DWORD written = 0;
        const auto error = TransferPacket(device_.value, event_.value, cancel, request.data(),
            static_cast<DWORD>(request.size()), kTimeoutMs, written, true);
        if (error) return error;
        if (written != request.size()) return ERROR_WRITE_FAULT;
        if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
        return ReadPacket(device_.value, event_.value, cancel, reply, source_.reportSize, kTimeoutMs, bytes);
    }

private:
    const Target& source_;
    Handle device_;
    DWORD error_;
    Handle event_, mutex_;
};

struct Poll {
    HallJoyMadlionsPollV1 state{};
    std::array<std::uint16_t, HALLJOY_MADLIONS_SLOTS> hids{};
    unsigned size = 0, mapped = 0, active = 0;

    Poll(physical_analog::Publication& publication, const Target& source) {
        size = halljoy_madlions_slot_count_v1(source.vid, source.pid);
        for (unsigned slot = 0; slot < size; ++slot) {
            hids[slot] = halljoy_madlions_hid_v1(source.pid, static_cast<std::uint8_t>(slot));
            if (hids[slot] && publication.Bind(static_cast<std::uint8_t>(slot + 1), hids[slot])) ++mapped;
        }
    }

    bool PublishChunk(physical_analog::Publication& publication, std::uint8_t offset,
        const Depths& depths, std::uint64_t now) {
        bool changed = false;
        for (unsigned i = 0; i < depths.size() && offset + i < size; ++i) {
            if (!hids[offset + i]) continue;
            const auto slot = static_cast<std::uint8_t>(offset + i + 1);
            active = active - unsigned(publication.PhysicalMilli(slot) != 0) + unsigned(depths[i] != 0);
            changed |= publication.Publish(slot, depths[i], now, true);
        }
        return changed;
    }
};

struct RoundResult {
    DWORD error = ERROR_SUCCESS;
    std::uint8_t offset = 0;
    bool changed = false;
    bool reconnect = false;
};

template<typename ReadChunk>
RoundResult PollRound(physical_analog::Publication& publication, Poll& poll, std::uint16_t pid,
    std::uint64_t now, ReadChunk read) {
    RoundResult result{};
    Report reply{};
    auto plan = halljoy_madlions_plan_v1(pid, &poll.state);
    for (; plan; plan &= plan - 1) {
        const auto offset = static_cast<std::uint8_t>(std::countr_zero(plan) * HALLJOY_MADLIONS_PER_CHUNK);
        DWORD bytes = 0;
        const auto error = read(offset, reply, bytes);
        Depths depths{};
        const auto status = halljoy_madlions_apply_v1(pid, &poll.state, offset,
            error ? nullptr : reply.data(), error ? 0 : bytes, depths.data());
        result.changed |= poll.PublishChunk(publication, offset, depths, now);
        if (status == HALLJOY_MADLIONS_SAMPLE) continue;
        result.error = error ? error : ERROR_INVALID_DATA;
        result.offset = offset;
        result.reconnect = status == HALLJOY_MADLIONS_RECONNECT ||
            status == HALLJOY_MADLIONS_INVALID || error == ERROR_DEVICE_NOT_CONNECTED ||
            error == ERROR_INVALID_HANDLE || error == ERROR_OPERATION_ABORTED;
        break;
    }
    return result;
}

struct PreparedPoll {
    std::shared_ptr<const Target> source;
    std::unique_ptr<Channel> channel;
    HallJoyMadlionsPollV1 state{};
    Depths initial{};
};

bool DecodeProof(PreparedPoll& proof, const Report& reply, DWORD bytes) {
    return halljoy_madlions_apply_v1(proof.source->pid, &proof.state,
        0, reply.data(), bytes, proof.initial.data()) == HALLJOY_MADLIONS_SAMPLE;
}

enum class Stage : unsigned { Ready, Open = 2, Lock, Read };
std::unique_ptr<PreparedPoll> Probe(Target candidate) {
    auto proof = std::make_unique<PreparedPoll>();
    proof->source = std::make_shared<Target>(std::move(candidate));
    proof->channel = std::make_unique<Channel>(*proof->source);
    auto error = proof->channel->OpenError();
    Stage stage = error ? Stage::Open : Stage::Ready;
    if (!error) {
        const CommandLock command(proof->channel->Mutex(), nullptr);
        if (command.error) {
            stage = Stage::Lock;
            error = command.error;
        } else {
            Report reply{};
            DWORD bytes = 0;
            error = proof->channel->ReadChunk(0, nullptr, reply, bytes);
            if (!error && !DecodeProof(*proof, reply, bytes)) error = ERROR_INVALID_DATA;
            if (error) stage = Stage::Read;
        }
    }
    SupportLog_Event("madlions.rust.prepare", static_cast<unsigned>(stage), SupportLog_Win32(error));
    if (error) return {};
    return proof;
}

struct RouteDriver {
    using Target = rust_hid_stream::Target;
    using Proof = PreparedPoll;
    static constexpr auto protocol = kProtocol;
    static constexpr auto routeLog = "madlions.rust.prepare";
    static std::vector<Target> Discover() { return madlions_rust::Discover(); }
    static std::unique_ptr<Proof> Probe(Target candidate) { return madlions_rust::Probe(std::move(candidate)); }

    void SetPresence(bool found, bool busy) { present.store(found); accessBusy.store(busy); }
    void Recovering(const Target& source, DWORD error, bool changed) {
        if (changed) SupportLog_Event("madlions.rust.session", source.pid, SupportLog_Win32(error));
    }
    void WorkerFault() noexcept {
        failures.fetch_add(1);
        SupportLog_Event("madlions.rust.worker_fault", 1);
    }
    bool Present() const { return present.load(); }
    bool Connected() const { return connected.load(); }
    bool Owns(std::uint16_t code) const { return values.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return values.Read(code, GetTickCount64(), 500, true).milli; }
    void Observe(halljoy::observation::Sink sink) const { values.Observations(sink); }

    void Clear() noexcept {
        const bool wasConnected = connected.exchange(false);
        mapped.store(0);
        active.store(0);
        lastFrame.store(0);
        if (values.Clear() || wasConnected) RealtimeLoop_NotifyInputChanged();
    }

    void PublishProgress(const Target& source, const Poll& poll, bool changed) {
        active.store(poll.active);
        lastFrame.store(GetTickCount64());
        updates.fetch_add(1);
        const bool first = !connected.exchange(true);
        if (first) SupportLog_Event("madlions.rust.first_round", source.pid);
        if (first || changed) RealtimeLoop_NotifyInputChanged();
    }

    static std::uint64_t NowUs() {
        using namespace std::chrono;
        return static_cast<std::uint64_t>(duration_cast<microseconds>(steady_clock::now().time_since_epoch()).count());
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<PreparedPoll> proof, HANDLE cancel) {
        auto channel = proof ? std::move(proof->channel) : std::make_unique<Channel>(source);
        if (const auto error = channel->OpenError()) {
            const bool busy = NativeAnalog_IsAccessBusyError(error);
            present.store(busy || error == ERROR_ACCESS_DENIED);
            accessBusy.store(busy);
            return error;
        }
        present.store(true);
        accessBusy.store(false);
        Poll poll(values, source);
        mapped.store(poll.mapped);
        if (proof && !Cancelled(cancel)) {
            poll.state = proof->state;
            PublishProgress(source, poll, poll.PublishChunk(values, 0, proof->initial, GetTickCount64()));
        }
        halljoy::uap::PollPacingPolicy pacing;
        while (!Cancelled(cancel)) {
            pacing.BeginCycle(NowUs());
            RoundResult result{};
            {
                const CommandLock command(channel->Mutex(), cancel);
                if (command.error) return command.error;
                result = PollRound(values, poll, source.pid, GetTickCount64(),
                    [&](std::uint8_t offset, Report& reply, DWORD& bytes) {
                        return channel->ReadChunk(offset, cancel, reply, bytes);
                    });
            }
            if (Cancelled(cancel)) break;
            if (!result.error) {
                PublishProgress(source, poll, result.changed);
            } else {
                active.store(poll.active);
                failures.fetch_add(1);
                const auto count = poll.state.failures[result.offset / HALLJOY_MADLIONS_PER_CHUNK];
                if (count == 1 || result.reconnect)
                    SupportLog_Event("madlions.rust.chunk_failure", result.offset, SupportLog_Win32(result.error));
                if (result.changed) RealtimeLoop_NotifyInputChanged();
                if (result.reconnect) return result.error;
            }
            const auto delay = pacing.CompleteCycle(NowUs(), !result.error);
            if (result.error) {
                if (WaitForSingleObject(cancel, (delay + 999) / 1000) != WAIT_TIMEOUT) break;
            } else if (delay) {
                std::this_thread::sleep_for(std::chrono::microseconds(delay));
            }
        }
        return ERROR_OPERATION_ABORTED;
    }

    void Telemetry(const Target& source, NativeAnalogBackendTelemetry& result) const {
        auto* out = &result;
        out->present = Present();
        out->connected = Connected();
        out->accessBusy = accessBusy.load();
        out->vendorId = source.vid;
        out->productId = source.pid;
        out->usagePage = source.page;
        out->usage = source.usage;
        out->nominalRawLevels = 351;
        out->inputReportBytes = source.reportSize;
        out->outputReportBytes = static_cast<std::uint32_t>(Request{}.size());
        out->mappedKeys = mapped.load();
        out->activeKeys = active.load();
        out->successfulUpdates = updates.load();
        out->failedUpdates = failures.load();
        const auto now = GetTickCount64(), last = lastFrame.load();
        if (last && last <= now) out->lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
        const wchar_t* name = source.pid == 0x10a7 ? L"MADLIONS MAD68R" :
            halljoy_madlions_slot_count_v1(source.vid, source.pid) == 70 ?
                L"MADLIONS MAD60HE" : L"MADLIONS MAD68HE";
        wcsncpy_s(out->deviceName, name, _TRUNCATE);
    }

private:
    physical_analog::Publication values;
    std::atomic<bool> present{false}, connected{false}, accessBusy{false};
    std::atomic<unsigned> mapped{0}, active{0};
    std::atomic<std::uint64_t> updates{0}, failures{0}, lastFrame{0};
};

PolledHidRoutes<RouteDriver> route;



// Script the transport for the existing EXE self-test. Use a reconstructed
// MADLIONS reply and the same Rust proof and publication as the live poller.
constexpr wchar_t kFirstReplayPath[] = LR"(\\?\hid#vid_373b&pid_1053#poll-first)";
constexpr wchar_t kSecondReplayPath[] = LR"(\\?\hid#vid_373b&pid_1053#poll-second)";

struct ReplayDriver {
    using Target = rust_hid_stream::Target;
    using Proof = PreparedPoll;
    static constexpr auto protocol = NativeAnalogProtocol::Simulator;
    static constexpr auto routeLog = "madlions.rust.replay";
    static inline HANDLE disconnect = nullptr;
    static inline bool malformed = false;
    static inline std::vector<Target> devices;
    static std::vector<Target> Discover() { return devices; }
    static std::unique_ptr<Proof> Probe(Target candidate) {
        auto proof = std::make_unique<Proof>();
        proof->source = std::make_shared<Target>(std::move(candidate));
        Report reply{};
        reply[12] = proof->source->path == kFirstReplayPath ? 175 : 70;
        if (!DecodeProof(*proof, reply, malformed ? 1 : 28)) return {};
        return proof;
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<Proof> proof, HANDLE cancel) {
        const bool first = source.path == kFirstReplayPath;
        if (first && WaitForSingleObject(disconnect, 0) == WAIT_OBJECT_0)
            return ERROR_DEVICE_NOT_CONNECTED;
        Poll poll(publication, source);
        const auto depths = proof ? proof->initial : Depths{500};
        poll.PublishChunk(publication, 0, depths, GetTickCount64());
        live.store(true);
        const HANDLE waits[] = {cancel, disconnect};
        WaitForMultipleObjects(first ? 2 : 1, waits, FALSE, INFINITE);
        return ERROR_OPERATION_ABORTED;
    }

    bool Present() const { return Connected(); }
    bool Connected() const { return live.load(); }
    bool Owns(std::uint16_t code) const { return publication.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return publication.Read(code, GetTickCount64(), 500, true).milli; }
    void Clear() noexcept { publication.Clear(); live.store(false); }
    void SetPresence(bool, bool) {}
    void Recovering(const Target&, DWORD, bool) {}
    void WorkerFault() noexcept {}

private:
    physical_analog::Publication publication;
    std::atomic<bool> live{false};
};

bool TestPolledHotplug() {
    using native_hid::MakeInterfaceClaimToken;
    Handle disconnect(CreateEventW(nullptr, TRUE, FALSE, nullptr));
    if (!disconnect.Valid()) return false;
    ReplayDriver::disconnect = disconnect.value;
    ReplayDriver::devices.clear();
    PolledHidRoutes<ReplayDriver> test;
    const auto owns = [](const wchar_t* path) {
        return NativeAnalogRouting_IsClaimedBy(path, ReplayDriver::protocol);
    };
    const auto waitFor = [](auto condition) {
        const auto deadline = GetTickCount64() + 2000;
        while (!condition() && GetTickCount64() < deadline) Sleep(1);
        return condition();
    };
    const std::array firstPaths{MakeInterfaceClaimToken(kFirstReplayPath)};
    const std::array secondPaths{MakeInterfaceClaimToken(kSecondReplayPath)};
    std::array bothPaths{firstPaths.front(), secondPaths.front()};
    std::sort(bothPaths.begin(), bothPaths.end());
    const Target first{kFirstReplayPath, {}, 0x373b, 0x1053};
    const Target second{kSecondReplayPath, {}, 0x373b, 0x1053};
    const auto run = [&] {
        if (test.Prepare() || !test.Start() || test.Connected()) return false;
        ReplayDriver::devices = {first};
        ReplayDriver::malformed = true;
        test.ReprobeBeforeUapRestart(firstPaths);
        if (test.Connected() || owns(kFirstReplayPath)) return false;
        ReplayDriver::malformed = false;
        test.ReprobeBeforeUapRestart(firstPaths);
        if (!waitFor([&] { return test.Get(0x29) == 500; }) || !owns(kFirstReplayPath)) return false;

        ReplayDriver::devices = {first, second};
        test.ReprobeBeforeUapRestart(bothPaths);
        if (test.Get(0x29) != 500 || !owns(kSecondReplayPath)) return false;
        SetEvent(disconnect.value);
        if (!waitFor([&] { return test.Connected() && test.Get(0x29) == 200; })) return false;

        ReplayDriver::devices = {second};
        test.ReprobeBeforeUapRestart(secondPaths);
        return !owns(kFirstReplayPath) && owns(kSecondReplayPath) && test.Get(0x29) == 200;
    };
    const bool passed = run();
    const auto stopped = test.Stop(lifecycle::GenerationId{1});
    test.ReprobeBeforeUapRestart(secondPaths);
    const bool released = !owns(kFirstReplayPath) && !owns(kSecondReplayPath);
    NativeAnalogRouting_Reset();
    return passed && stopped.Completed() && released && !test.Connected() && !test.Get(0x29);
}
}

int SelfTest() {
    constexpr std::array<std::uint16_t, 10> products{0x1053, 0x1054, 0x1055, 0x1056, 0x105d,
        0x1058, 0x1059, 0x105a, 0x105c, 0x10a7};
    if (halljoy_madlions_slot_count_v1(0x372e, 0x105c) ||
        halljoy_madlions_slot_count_v1(0x373b, 0x1109) ||
        halljoy_madlions_slot_count_v1(0x373b, 0x1125) ||
        halljoy_madlions_slot_count_v1(0x373b, 0x106d)) return 1;
    for (unsigned i = 0; i < products.size(); ++i) {
        const auto pid = products[i];
        const Target source{{}, {}, 0x373b, pid};
        physical_analog::Publication publication;
        Poll poll(publication, source);
        const bool is60 = i < 5;
        if (poll.size != (is60 ? 70u : 75u) || poll.mapped != (is60 ? 61u : 68u) ||
            !publication.Owns(0x409)) return 2;
        const std::uint8_t tail = is60 ? 68 : 72;
        Request request{};
        if (!halljoy_madlions_request_v1(pid, tail, request.data()) ||
            request != Request{0, 0x02, 0x96, 0x1c, 0, 0, 0, tail, 4} ||
            halljoy_madlions_request_v1(pid, static_cast<std::uint8_t>(tail + 4), request.data())) return 3;
        bool release = false, fault = false;
        unsigned seen = 0;
        auto read = [&](std::uint8_t offset, Report& reply, DWORD& count) -> DWORD {
            seen |= 1u << (offset / 4);
            reply = {};
            count = 28;
            if (offset == 0) reply[12] = release ? 0 : 175;
            if (offset == tail) {
                if (fault) return ERROR_TIMEOUT;
                reply[12] = 100;
                reply[17] = 175;
                reply[22] = 75;
                reply[27] = 125;
            }
            return ERROR_SUCCESS;
        };
        for (unsigned cycle = 0; cycle < 5; ++cycle)
            if (PollRound(publication, poll, pid, 100 + cycle, read).error) return 4;
        const auto chunks = (poll.size + 3) / 4;
        if (seen != (1u << chunks) - 1 || poll.active != (is60 ? 3u : 4u) ||
            publication.Read(0x29, 1000, 500, true).milli != 500) return 5;
        release = true;
        fault = true;
        const auto failed = PollRound(publication, poll, pid, 1100, read);
        if (failed.error != ERROR_TIMEOUT || failed.offset != tail || failed.reconnect ||
            !failed.changed || poll.active || publication.Read(0x29, 1100).milli) return 6;
        bool restart = false;
        for (unsigned cycle = 0; cycle < 35 && !restart; ++cycle)
            restart = PollRound(publication, poll, pid, 1200 + cycle, read).reconnect;
        if (!restart || poll.state.failures[tail / 4] != 8) return 7;
        publication.Clear();
        if (publication.Owns(0x409)) return 8;
    }
    return TestPolledHotplug() ? 0 : 9;
}
}

const NativeAnalogBackendDescriptor& MadlionsRust_GetNativeBackendDescriptor() {
    using namespace halljoy::madlions_rust;
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "madlions-travel-rust", L"MADLIONS", kProtocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route.Prepare(); },
        +[] { return route.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return route.Stop(generation); },
        nullptr, +[] { return route.Present(); }, +[] { return route.Connected(); },
        +[](std::uint16_t code) { return route.Owns(code); },
        +[](std::uint16_t code) { return route.Get(code); },
        +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
        nullptr, +[](halljoy::observation::Sink sink) { route.Observe(sink); },
        +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); }
    };
    return descriptor;
}
