#pragma once

#include "halljoy_hid_session.h"
#include "native_hid_route_set.h"
#include "support_log.h"
#include "worker_exception_barrier.h"

#include <windows.h>
#include <process.h>

namespace halljoy::rust_hid_stream {

// One reader and one publication per proven HID path.
template<typename Driver>
class PolledHidSession {
    using Target = typename Driver::Target;
    using Proof = typename Driver::Proof;
    enum class Stage : unsigned { Worker = 5, Claim };

public:
    bool Prepare(Target candidate) {
        auto proof = Driver::Probe(std::move(candidate));
        if (!proof) return false;
        source_.store(proof->source);
        prepared_ = std::move(proof);
        return true;
    }

    bool Start() {
        const auto source = source_.load();
        cancel_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        ready_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (cancel_ && ready_)
            worker_ = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, Thread, this, 0, nullptr));
        if (!worker_) {
            Report(Stage::Worker);
            CloseWorker();
            ResetTarget();
            return false;
        }
        if (!NativeAnalogRouting_Claim(source->vid, source->pid, source->path.c_str(), Driver::protocol)) {
            Report(Stage::Claim);
            SetEvent(cancel_);
            ResetTarget();
            return false;
        }
        driver_.SetPresence(true, false);
        SetEvent(ready_);
        return true;
    }

    void RequestStop() { if (worker_) SetEvent(cancel_); }

    lifecycle::StopResult Stop(lifecycle::GenerationId generation, DWORD timeout) {
        RequestStop();
        if (worker_) {
            const auto wait = WaitForSingleObject(worker_, timeout);
            if (wait != WAIT_OBJECT_0) return NativeAnalogBackendStopFailed(generation,
                wait == WAIT_TIMEOUT ? lifecycle::LifecycleErrorCode::StopTimedOut
                    : lifecycle::LifecycleErrorCode::PrimitiveFailed,
                wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError());
            CloseWorker();
        }
        ResetTarget();
        return NativeAnalogBackendStopJoined(generation);
    }

    bool Present() const { return driver_.Present(); }
    bool Connected() const { return driver_.Connected(); }
    bool Owns(std::uint16_t code) const { return Connected() && driver_.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return Connected() ? driver_.Get(code) : 0; }
    float GetDepth(std::uint16_t code) const { return Connected() ? driver_.GetDepth(code) : 0.0f; }
    void Observe(observation::Sink sink) const { if (Connected()) driver_.Observe(sink); }

    void Telemetry(NativeAnalogBackendTelemetry* out) const {
        *out = {};
        if (const auto source = source_.load()) driver_.Telemetry(*source, *out);
    }

private:
    static void Report(Stage stage) noexcept {
        SupportLog_Event(Driver::routeLog, static_cast<unsigned>(stage));
    }

    bool Stopping() const { return WaitForSingleObject(cancel_, 0) != WAIT_TIMEOUT; }

    static unsigned __stdcall Thread(void* context) noexcept {
        auto& self = *static_cast<PolledHidSession*>(context);
        return worker::RunWorkerEntryBarrier([&] {
            const HANDLE start[] = {self.cancel_, self.ready_};
            if (WaitForMultipleObjects(2, start, FALSE, INFINITE) != WAIT_OBJECT_0 + 1) return 0u;
            const auto source = self.source_.load();
            DWORD previousError = ERROR_SUCCESS;
            while (!self.Stopping()) {
                const auto error = self.driver_.ReadSession(*source, std::move(self.prepared_), self.cancel_);
                self.driver_.Clear();
                // Only local cancellation stops the worker. A driver's own
                // cancellation on unplug is a recoverable session error.
                const auto decision = halljoy_hid_recovery_v1(self.Stopping() ? 1u : 0u, error, previousError, 500);
                if (!decision.retry) break;
                self.driver_.Recovering(*source, error, decision.log != 0);
                previousError = error;
                const auto retryMs = decision.delay_ms;
                if (WaitForSingleObject(self.cancel_, retryMs) != WAIT_TIMEOUT) break;
            }
            return 0u;
        }, [&](const worker::WorkerExceptionRecord&) noexcept { self.driver_.WorkerFault(); },
            [&](const worker::WorkerExceptionRecord&) noexcept { self.driver_.Clear(); }, 1);
    }

    void CloseWorker() {
        if (worker_) CloseHandle(worker_);
        if (ready_) CloseHandle(ready_);
        if (cancel_) CloseHandle(cancel_);
        worker_ = ready_ = cancel_ = nullptr;
    }

    void ResetTarget() {
        prepared_.reset();
        source_.store(nullptr);
        driver_.SetPresence(false, false);
    }

    Driver driver_;
    std::atomic<std::shared_ptr<const Target>> source_;
    std::unique_ptr<Proof> prepared_;
    HANDLE worker_ = nullptr, cancel_ = nullptr, ready_ = nullptr;
};

template<typename Driver>
using PolledHidRoutes = HidRouteSet<Driver, PolledHidSession<Driver>>;
}
