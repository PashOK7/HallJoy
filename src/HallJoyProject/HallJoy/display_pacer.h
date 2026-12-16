#pragma once
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#if !defined(HALLJOY_RUST_MAPPING)
#include <atomic>
#include <memory>
#endif

// Frame pacing for UI animations at the real refresh rate of the monitor the
// animation is on (mixed-refresh multi-monitor setups included). A worker
// thread waits for that monitor's vertical blank (DXGI WaitForVBlank) and
// posts one frame message to the target window; at most one message is queued
// at a time. SetTimer cannot do this: in practice it ticks at ~64-100 Hz.
namespace halljoy::display_pacer {

// Seconds from a high-resolution clock (QueryPerformanceCounter).
double NowSeconds();

class Pacer {
public:
    Pacer() = default;
    ~Pacer();
    Pacer(const Pacer&) = delete;
    Pacer& operator=(const Pacer&) = delete;

    // Starts posting `message` to `target` once per refresh (no-op if running).
    bool Start(HWND target, UINT message, HMONITOR monitor);
    // Stops delivery without waiting for the current display refresh.
    void Stop();
#if defined(HALLJOY_RUST_MAPPING)
    bool Running() const { return running_; }
    void SetMonitor(HMONITOR monitor);
    bool FrameConsumed(WPARAM ticket);
    double FrameTime() const { return frameTime_; }

private:
    void* handle_ = nullptr;
    bool running_ = false;
    double frameTime_ = 0.0;
#else
    bool Running() const { return shared_ != nullptr; }
    // The monitor whose refresh drives the frames; follow the animated object.
    void SetMonitor(HMONITOR monitor) { if (shared_) shared_->monitor.store(monitor); }
    // Call when handling the frame message: allows the next one to be posted.
    bool FrameConsumed(WPARAM) {
        if (!shared_) return false;
        shared_->posted.store(false);
        return true;
    }
    // Time (NowSeconds) of the refresh that produced the latest frame message;
    // evenly spaced, unlike the time the message happens to be handled.
    double FrameTime() const { return shared_ ? shared_->frameTime.load() : 0.0; }

private:
    struct Shared {
        HWND target = nullptr;
        UINT message = 0;
        std::atomic<bool> stop{ false };
        std::atomic<bool> posted{ false };
        std::atomic<HMONITOR> monitor{ nullptr };
        std::atomic<double> frameTime{ 0.0 };
    };
    static unsigned __stdcall Run(void* parameter);
    std::shared_ptr<Shared> shared_;
#endif
};


// Win32 adapter for existing animation handlers. Each activity reuses its
// Rust pacer and falls back to the original timer if startup fails.
void EnableFrameTimers(bool enabled);
bool FrameTimersEnabled();
ULONGLONG AnimationMilliseconds();
#if defined(HALLJOY_RUST_MAPPING)
bool TestFrameTimers();
#endif

class FrameTimer {
public:
    FrameTimer() = default;
    ~FrameTimer() { Stop(); }
    FrameTimer(const FrameTimer&) = delete;
    FrameTimer& operator=(const FrameTimer&) = delete;

    bool Start(HWND window, UINT_PTR id, UINT interval);
    void Stop();
    bool Running() const { return window_ != nullptr; }

private:
#if defined(HALLJOY_RUST_MAPPING)
    static LRESULT CALLBACK WindowProc(HWND, UINT, WPARAM, LPARAM, UINT_PTR, DWORD_PTR);
    Pacer pacer_;
#endif
    HWND window_ = nullptr;
    UINT_PTR id_ = 0;
};

} // namespace halljoy::display_pacer
