#pragma once

#include "analog_host_client.h"
#include "halljoy_hid_session.h"
#include "halljoy_native_hid_claim.h"
#include "native_hid_route_set.h"
#include "realtime_loop.h"
#include "rust_hid_stream.h"
#include "support_log.h"
#include "worker_exception_barrier.h"

#include <algorithm>
#include <atomic>
#include <memory>
#include <process.h>

namespace halljoy::rust_hid_stream {
enum class Packet : std::uint32_t {
    Ignore = HALLJOY_HID_IGNORE, Invalid = HALLJOY_HID_INVALID,
    Travel = HALLJOY_HID_TRAVEL, Control = HALLJOY_HID_CONTROL
};

struct ProvenRouteTransport {
    static HANDLE Open(const Target& source) { return rust_hid_stream::Open(source); }
    static DWORD Read(const Target& source, HANDLE device, HANDLE event, HANDLE cancelled,
        Report& report, DWORD timeout, DWORD& transferred) {
        return ReadPacket(device, event, cancelled, report, source.reportSize, timeout, transferred);
    }
};

// Passive streams share exact-path proof and cancellable lifetime. The policy
// supplies framing and publication for each snapshot or key delta.
template<typename Stream, typename Transport = ProvenRouteTransport>
class ProvenRoute {
public:
    bool Prepare(Target candidate) {
        return ProbeCandidate(std::move(candidate));
    }

    bool Start() { return StartPrepared(); }
    void RequestStop() { if (worker_) SetEvent(cancel_); }

private:
    using Sample = typename Stream::Sample;
    enum class Stage : unsigned {
        Ready, Prerequisite = 2, Open, Read, Worker, Claim
    };

    bool ProbeCandidate(Target candidate) {
        auto source = std::make_shared<Target>(std::move(candidate));
        if constexpr (Stream::prerequisitePeriodMs != 0) {
            if (!Stream::Prerequisite()) {
                SupportLog_Event(Stream::prepareLog, static_cast<unsigned>(Stage::Prerequisite));
                target_.store(std::move(source));
                return true;
            }
        }
        Handle device(Transport::Open(*source));
        DWORD error = device.Valid() ? ERROR_SUCCESS : GetLastError();
        Handle event(device.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr);
        Stage stage = Stage::Ready;
        if (!device.Valid()) stage = Stage::Open;
        else if (!event.Valid()) { error = GetLastError(); stage = Stage::Open; }
        else if ((error = ReadNext(*source, device.value, event.value, nullptr,
            GetTickCount64() + Stream::proofWindowMs, false, initial_)) != ERROR_SUCCESS) stage = Stage::Read;
        SupportLog_Event(Stream::prepareLog, static_cast<unsigned>(stage), SupportLog_Win32(error));
        if (stage != Stage::Ready && (stage != Stage::Read || error != ERROR_TIMEOUT))
            return false;
        // A quiet stream holds its exact reader without publishing a source.
        // On a real read failure, the worker closes it before freeing the path.
        hasInitial_ = stage == Stage::Ready;
        target_.store(std::move(source));
        prepared_ = device.Release();
        return true;
    }

    bool StartPrepared() {
        const auto source = target_.load();
        cancel_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        go_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (cancel_ && go_)
            worker_ = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, Thread, this, 0, nullptr));
        if (!worker_) {
            SupportLog_Event(Stream::prepareLog, static_cast<unsigned>(Stage::Worker));
            CloseEvents();
            ResetTarget();
            return false;
        }
        if (!NativeAnalogRouting_Claim(source->vid, source->pid, source->path.c_str(), Stream::protocol)) {
            SupportLog_Event(Stream::prepareLog, static_cast<unsigned>(Stage::Claim));
            SetEvent(cancel_);
            ResetTarget();
            return false;
        }
        present_.store(true);
        SetEvent(go_);
        return true;
    }

public:
    halljoy::lifecycle::StopResult Stop(halljoy::lifecycle::GenerationId generation, DWORD timeout) {
        RequestStop();
        if (worker_) {
            const auto wait = WaitForSingleObject(worker_, timeout);
            if (wait != WAIT_OBJECT_0) return NativeAnalogBackendStopFailed(generation,
                wait == WAIT_TIMEOUT ? halljoy::lifecycle::LifecycleErrorCode::StopTimedOut
                    : halljoy::lifecycle::LifecycleErrorCode::PrimitiveFailed,
                wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError());
            CloseHandle(worker_);
            worker_ = nullptr;
            CloseEvents();
        }
        ResetTarget();
        return NativeAnalogBackendStopJoined(generation);
    }

    bool Present() const { return present_.load(); }
    bool Connected() const { return connected_.load(); }
    bool Owns(std::uint16_t code) const { return Connected() && values_.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const {
        return Connected() ? values_.Read(code, GetTickCount64(), 500, true).milli : 0;
    }
    float GetDepth(std::uint16_t code) const {
        return Connected() ? values_.ReadDepth(code, GetTickCount64(), 500, true).value : 0.0f;
    }
    void Observe(halljoy::observation::Sink sink) const {
        if (Connected()) values_.Observations(sink);
    }
    std::uint16_t ProductWithTravel() const {
        const auto source = target_.load();
        return source && Connected() && sawTravel_.load() ? source->pid : 0;
    }

    void Telemetry(NativeAnalogBackendTelemetry* out) const {
        if (!out) return;
        *out = {};
        const auto source = target_.load();
        if (!source) return;
        out->present = Present();
        out->connected = Connected();
        out->accessBusy = accessBusy_.load();
        out->vendorId = source->vid;
        out->productId = source->pid;
        out->usagePage = source->page;
        out->usage = source->usage;
        out->inputReportBytes = source->reportSize;
        out->mappedKeys = mapped_.load();
        out->activeKeys = active_.load();
        out->successfulUpdates = updates_.load();
        out->failedUpdates = failures_.load();
        const auto now = GetTickCount64(), last = lastFrame_.load();
        if (last && last <= now) out->lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
        Stream::Describe(*source, *out);
    }

private:

    static DWORD ReadNext(const Target& source, HANDLE device, HANDLE event, HANDLE cancel,
        std::uint64_t deadline, bool allowControl, Sample& sample) {
        static_assert(noexcept(Stream::Parse(source, std::declval<const Report&>(), DWORD{}, sample)));
        Report report{};
        struct Context {
            const Target& source;
            HANDLE device, event, cancel;
            Report& report;
            Sample& sample;
        } context{source, device, event, cancel, report, sample};
        const HallJoyHidPortV1 port{
            &context,
            +[](void*) noexcept -> std::uint64_t { return GetTickCount64(); },
            +[](void* opaque) noexcept -> std::uint32_t {
                const auto stop = static_cast<Context*>(opaque)->cancel;
                return stop && WaitForSingleObject(stop, 0) != WAIT_TIMEOUT;
            },
            +[](void* opaque, std::uint32_t timeout, std::uint32_t* nativeError) noexcept -> std::uint32_t {
                auto& io = *static_cast<Context*>(opaque);
                DWORD bytes = 0;
                const auto error = Transport::Read(io.source, io.device, io.event, io.cancel,
                    io.report, timeout, bytes);
                if (error == ERROR_TIMEOUT) return HALLJOY_HID_IO_TIMEOUT;
                if (error) {
                    *nativeError = error;
                    return HALLJOY_HID_IO_ERROR;
                }
                return static_cast<std::uint32_t>(Stream::Parse(io.source, io.report, bytes, io.sample));
            }
        };
        std::uint32_t error = 0;
        switch (halljoy_hid_read_sample_v1(&port, deadline, allowControl, &error)) {
        case HALLJOY_HID_SAMPLE: return ERROR_SUCCESS;
        case HALLJOY_HID_DEADLINE: return ERROR_TIMEOUT;
        case HALLJOY_HID_STOPPED: return ERROR_OPERATION_ABORTED;
        case HALLJOY_HID_TRANSPORT_ERROR: return error ? error : ERROR_GEN_FAILURE;
        default: return ERROR_INVALID_DATA;
        }
    }

    void Clear() noexcept {
        const bool wasConnected = connected_.exchange(false);
        mapped_.store(0);
        active_.store(0);
        lastFrame_.store(0);
        sawTravel_.store(false);
        if (values_.Clear() || wasConnected) RealtimeLoop_NotifyInputChanged();
    }

    void PublishSample(const Target& source, typename Stream::Session& session, const Sample& sample) {
        const auto now = GetTickCount64();
        confirmed_ = true;
        const auto result = Stream::Update(values_, session, sample, now);
        active_.store(result.active);
        if (result.active) sawTravel_.store(true);
        lastFrame_.store(now);
        updates_.fetch_add(1);
        const bool first = !connected_.exchange(true);
        if (first) Stream::FirstSample(source);
        if (first || result.changed) RealtimeLoop_NotifyInputChanged();
    }

    DWORD ReadSession(const Target& source) {
        if constexpr (Stream::prerequisitePeriodMs != 0) {
            if (!Stream::Prerequisite()) {
                if (prepared_) CloseHandle(std::exchange(prepared_, nullptr));
                return ERROR_SERVICE_NOT_ACTIVE;
            }
        }
        const HANDLE first = std::exchange(prepared_, nullptr);
        Handle device(first ? first : Transport::Open(source));
        if (!device.Valid()) {
            const auto error = GetLastError();
            const bool busy = NativeAnalog_IsAccessBusyError(error);
            present_.store(busy || error == ERROR_ACCESS_DENIED);
            accessBusy_.store(busy);
            return error;
        }
        present_.store(true);
        accessBusy_.store(false);
        Handle event(CreateEventW(nullptr, TRUE, FALSE, nullptr));
        if (!event.Valid()) return GetLastError();
        auto session = Stream::Bind(values_, source);
        if (!session.size) return ERROR_INVALID_DATA;
        mapped_.store(session.size);
        if (first && hasInitial_ && WaitForSingleObject(cancel_, 0) == WAIT_TIMEOUT)
            PublishSample(source, session, initial_);

        Sample sample{};
        std::uint64_t nextCheck = 0;
        if constexpr (Stream::prerequisitePeriodMs != 0)
            nextCheck = GetTickCount64() + Stream::prerequisitePeriodMs;
        while (WaitForSingleObject(cancel_, 0) == WAIT_TIMEOUT) {
            const auto error = ReadNext(source, device.value, event.value, cancel_, nextCheck, Connected(), sample);
            if (error != ERROR_SUCCESS && error != ERROR_TIMEOUT) return error;
            if (WaitForSingleObject(cancel_, 0) != WAIT_TIMEOUT) break;
            if constexpr (Stream::prerequisitePeriodMs != 0) {
                const auto now = GetTickCount64();
                if (now >= nextCheck) {
                    if (!Stream::Prerequisite()) return ERROR_SERVICE_NOT_ACTIVE;
                    nextCheck = now + Stream::prerequisitePeriodMs;
                }
            }
            if (!error) PublishSample(source, session, sample);
        }
        return ERROR_OPERATION_ABORTED;
    }

    static unsigned __stdcall Thread(void* context) noexcept {
        auto& self = *static_cast<ProvenRoute*>(context);
        return halljoy::worker::RunWorkerEntryBarrier([&] {
            const HANDLE waits[] = {self.cancel_, self.go_};
            if (WaitForMultipleObjects(2, waits, FALSE, INFINITE) != WAIT_OBJECT_0 + 1) return 0u;
            const auto source = self.target_.load();
            DWORD previousError = ERROR_SUCCESS;
            while (WaitForSingleObject(self.cancel_, 0) == WAIT_TIMEOUT) {
                const auto priorUpdates = self.updates_.load();
                const DWORD error = self.ReadSession(*source);
                self.Clear();
                // The driver can report ERROR_OPERATION_ABORTED on unplug.
                // Only the route's own stop event ends a proven worker.
                const auto flags = (WaitForSingleObject(self.cancel_, 0) != WAIT_TIMEOUT ? 1u : 0u) |
                    (!self.confirmed_ ? 2u : 0u) | (self.updates_.load() != priorUpdates ? 4u : 0u);
                const auto decision = halljoy_hid_recovery_v1(flags, error, previousError, Stream::prerequisitePeriodMs);
                if (!decision.retry && !decision.release) break;
                self.failures_.fetch_add(1);
                if (decision.log)
                    SupportLog_Event(Stream::streamLog, source->pid, SupportLog_Win32(error));
                const auto retryMs = decision.delay_ms;
                if (decision.release) {
                    self.ReleaseUnproven(*source);
                    break;
                }
                previousError = error;
                if (WaitForSingleObject(self.cancel_, retryMs) != WAIT_TIMEOUT) break;
            }
            return 0u;
        }, [&](const halljoy::worker::WorkerExceptionRecord&) noexcept {
            self.failures_.fetch_add(1);
            SupportLog_Event(Stream::faultLog, 1);
        }, [&](const halljoy::worker::WorkerExceptionRecord&) noexcept { self.Clear(); }, 1);
    }

    void ReleaseUnproven(const Target& source) {
        if (prepared_) CloseHandle(std::exchange(prepared_, nullptr));
        present_.store(false);
        if (NativeAnalogRouting_ReleaseClaim(source.path.c_str(), Stream::protocol))
            (void)AnalogHostClient_RequestDeviceRefresh();
    }

    void CloseEvents() {
        if (go_) CloseHandle(go_);
        if (cancel_) CloseHandle(cancel_);
        go_ = cancel_ = nullptr;
    }

    void ResetTarget() {
        if (prepared_) CloseHandle(std::exchange(prepared_, nullptr));
        target_.store(nullptr);
        present_.store(false);
        accessBusy_.store(false);
    }

    std::atomic<std::shared_ptr<const Target>> target_;
    HANDLE worker_ = nullptr, cancel_ = nullptr, go_ = nullptr, prepared_ = nullptr;
    Sample initial_{};
    bool hasInitial_ = false, confirmed_ = false;
    physical_analog::Publication values_;
    std::atomic<bool> present_{false}, connected_{false}, accessBusy_{false}, sawTravel_{false};
    std::atomic<unsigned> mapped_{0}, active_{0};
    std::atomic<std::uint64_t> updates_{0}, failures_{0}, lastFrame_{0};
};

template<typename Stream, typename Transport = ProvenRouteTransport>
using ProvenStreams = HidRouteSet<Stream, ProvenRoute<Stream, Transport>>;

template<typename Stream>
inline ProvenStreams<Stream> route;

template<typename Stream>
const NativeAnalogBackendDescriptor& DescribeRoute() {
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        Stream::id, Stream::name, Stream::protocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_StreamTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route<Stream>.Prepare(); },
        +[] { return route<Stream>.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return route<Stream>.Stop(generation); },
        nullptr,
        +[] { return route<Stream>.Present(); },
        +[] { return route<Stream>.Connected(); },
        +[](std::uint16_t code) { return route<Stream>.Owns(code); },
        +[](std::uint16_t code) { return route<Stream>.Get(code); },
        +[](NativeAnalogBackendTelemetry* out) { route<Stream>.Telemetry(out); },
        nullptr,
        +[](halljoy::observation::Sink sink) { route<Stream>.Observe(sink); },
        +[](std::span<const std::string> paths) { route<Stream>.ReprobeBeforeUapRestart(paths); },
        +[](std::uint16_t code) { return route<Stream>.GetDepth(code); }
    };
    return descriptor;
}
}
