#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include "display_pacer.h"
#include <commctrl.h>
#if defined(HALLJOY_RUST_MAPPING)
#include <cstdio>
#include "test_thread_desktop.h"
#endif

#if defined(HALLJOY_RUST_MAPPING)
extern "C" {
double halljoy_display_pacer_now_v1();
void* halljoy_display_pacer_create_v1();
void halljoy_display_pacer_destroy_v1(void* handle);
void halljoy_display_pacer_start_v1(void* handle, HWND window, UINT message, HMONITOR monitor);
void halljoy_display_pacer_stop_v1(void* handle);
void halljoy_display_pacer_set_monitor_v1(void* handle, HMONITOR monitor);
double halljoy_display_pacer_consume_v1(void* handle, WPARAM ticket);
}

namespace halljoy::display_pacer {

double NowSeconds() { return halljoy_display_pacer_now_v1(); }

Pacer::~Pacer() {
    if (handle_) halljoy_display_pacer_destroy_v1(handle_);
}

bool Pacer::Start(HWND target, UINT message, HMONITOR monitor) {
    if (!handle_) handle_ = halljoy_display_pacer_create_v1();
    if (!handle_) return false;
    halljoy_display_pacer_start_v1(handle_, target, message, monitor);
    running_ = true;
    return true;
}

void Pacer::Stop() {
    if (!running_) return;
    halljoy_display_pacer_stop_v1(handle_);
    running_ = false;
    frameTime_ = 0.0;
}

void Pacer::SetMonitor(HMONITOR monitor) {
    if (running_) halljoy_display_pacer_set_monitor_v1(handle_, monitor);
}

bool Pacer::FrameConsumed(WPARAM ticket) {
    if (!running_) return false;
    const double frameTime = halljoy_display_pacer_consume_v1(handle_, ticket);
    if (frameTime <= 0.0) return false;
    frameTime_ = frameTime;
    return true;
}

} // namespace halljoy::display_pacer
#else
#include <process.h>
#include <dxgi.h>

#pragma comment(lib, "dxgi.lib")

namespace halljoy::display_pacer {

double NowSeconds() {
    static const double frequency = [] { LARGE_INTEGER f{}; QueryPerformanceFrequency(&f); return double(f.QuadPart); }();
    LARGE_INTEGER now{}; QueryPerformanceCounter(&now);
    return double(now.QuadPart) / frequency;
}

namespace {
// The DXGI output that drives `monitor`, or nullptr.
IDXGIOutput* OutputFor(IDXGIFactory1* factory, HMONITOR monitor) {
    if (!factory || !monitor) return nullptr;
    IDXGIAdapter1* adapter = nullptr;
    for (UINT a = 0; SUCCEEDED(factory->EnumAdapters1(a, &adapter)); ++a) {
        IDXGIOutput* output = nullptr;
        for (UINT o = 0; SUCCEEDED(adapter->EnumOutputs(o, &output)); ++o) {
            DXGI_OUTPUT_DESC desc{};
            if (SUCCEEDED(output->GetDesc(&desc)) && desc.Monitor == monitor) { adapter->Release(); return output; }
            output->Release();
        }
        adapter->Release();
    }
    return nullptr;
}
}

Pacer::~Pacer() { Stop(); }

bool Pacer::Start(HWND target, UINT message, HMONITOR monitor) {
    if (shared_) { shared_->monitor.store(monitor); return true; }
    auto shared = std::make_shared<Shared>();
    shared->target = target;
    shared->message = message;
    shared->monitor.store(monitor);
    auto* owned = new std::shared_ptr<Shared>(shared);
    const auto thread = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, Run, owned, 0, nullptr));
    if (!thread) { delete owned; return false; }
    CloseHandle(thread);
    shared_ = std::move(shared);
    return true;
}

void Pacer::Stop() {
    if (!shared_) return;
    shared_->stop.store(true);
    shared_.reset();
}

unsigned __stdcall Pacer::Run(void* parameter) {
    const std::shared_ptr<Shared> shared = std::move(*static_cast<std::shared_ptr<Shared>*>(parameter));
    delete static_cast<std::shared_ptr<Shared>*>(parameter);
    // A busy UI thread must not delay the frame signal itself.
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    IDXGIFactory1* factory = nullptr;
    CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory));
    IDXGIOutput* output = nullptr;
    HMONITOR current = nullptr;
    int instantReturns = 0;
    while (!shared->stop.load()) {
        const HMONITOR wanted = shared->monitor.load();
        if (wanted != current) {
            if (output) output->Release();
            output = OutputFor(factory, wanted);
            current = wanted;
            instantReturns = 0;
        }
        const double before = NowSeconds();
        bool waited = output && SUCCEEDED(output->WaitForVBlank());
        // Some drivers return at once (display asleep, remote sessions): never spin.
        if (waited && NowSeconds() - before < 0.0003) {
            if (++instantReturns > 3) waited = false;
        } else if (waited) {
            instantReturns = 0;
        }
        // A static or remote desktop may never flush a composition. Keep
        // fallback waits bounded so animations can supply the next frame.
        if (!waited) Sleep(8);
        if (shared->stop.load()) break;
        shared->frameTime.store(NowSeconds());
        if (!shared->posted.exchange(true) && !PostMessageW(shared->target, shared->message, 0, 0))
            shared->posted.store(false);
    }
    if (output) output->Release();
    if (factory) factory->Release();
    return 0;
}

} // namespace halljoy::display_pacer
#endif

namespace halljoy::display_pacer {

#if defined(HALLJOY_RUST_MAPPING)
namespace {
constexpr UINT kAnimationFrame = WM_APP + 664;
bool g_frameTimers = true;
}

LRESULT CALLBACK FrameTimer::WindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR reference)
{
    auto& timer = *reinterpret_cast<FrameTimer*>(reference);
    if (message == WM_NCDESTROY) {
        timer.Stop();
    } else if (message == kAnimationFrame && timer.pacer_.FrameConsumed(wParam)) {
        timer.pacer_.SetMonitor(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
        return SendMessageW(window, WM_TIMER, timer.id_, 0);
    }
    return DefSubclassProc(window, message, wParam, lParam);
}
#endif

void EnableFrameTimers(bool enabled)
{
#if defined(HALLJOY_RUST_MAPPING)
    g_frameTimers = enabled;
#else
    (void)enabled;
#endif
}

bool FrameTimersEnabled()
{
#if defined(HALLJOY_RUST_MAPPING)
    return g_frameTimers;
#else
    return false;
#endif
}

ULONGLONG AnimationMilliseconds()
{
    return FrameTimersEnabled() ? static_cast<ULONGLONG>(NowSeconds() * 1000.0) : GetTickCount64();
}

bool FrameTimer::Start(HWND window, UINT_PTR id, UINT interval)
{
    if (!window) return false;
    if (window_ == window && id_ == id) return true;
    Stop();
#if defined(HALLJOY_RUST_MAPPING)
    const auto instance = reinterpret_cast<UINT_PTR>(this);
    if (FrameTimersEnabled() && SetWindowSubclass(window, WindowProc, instance, instance)) {
        if (pacer_.Start(window, kAnimationFrame, MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST))) {
            window_ = window;
            id_ = id;
            return true;
        }
        RemoveWindowSubclass(window, WindowProc, instance);
    }
#endif
    if (!SetTimer(window, id, interval, nullptr)) return false;
    window_ = window;
    id_ = id;
    return true;
}

void FrameTimer::Stop()
{
    const HWND window = window_;
    window_ = nullptr;
    if (!window) return;
#if defined(HALLJOY_RUST_MAPPING)
    if (pacer_.Running()) {
        pacer_.Stop();
        RemoveWindowSubclass(window, WindowProc, reinterpret_cast<UINT_PTR>(this));
        return;
    }
#endif
    KillTimer(window, id_);
}

} // namespace halljoy::display_pacer


#if defined(HALLJOY_RUST_MAPPING)
bool halljoy::display_pacer::TestFrameTimers()
{
    const bool success = halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyFrameTimers", [] {
        HWND window = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 32, 32,
            nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!window) return false;

        struct Counters { unsigned first{}, second{}; } counts;
        const auto count = [](HWND hwnd, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR, DWORD_PTR data) -> LRESULT {
            auto& current = *reinterpret_cast<Counters*>(data);
            if (msg == WM_TIMER) {
                if (wp == 1) ++current.first;
                if (wp == 2) ++current.second;
                return 0;
            }
            return DefSubclassProc(hwnd, msg, wp, lp);
        };
        bool ok = SetWindowSubclass(window, count, 3, reinterpret_cast<DWORD_PTR>(&counts)) != FALSE;
        FrameTimer first, second;
        // A 3 second fallback timer cannot make this test pass.
        ok = ok && first.Start(window, 1, 3000) && second.Start(window, 2, 3000);
        const auto pump = [&](auto done) {
            const ULONGLONG end = GetTickCount64() + 1000;
            while (!done() && GetTickCount64() < end) {
                MSG message{};
                while (PeekMessageW(&message, window, 0, 0, PM_REMOVE)) {
                    DispatchMessageW(&message);
                    if (done() || GetTickCount64() >= end) break;
                }
                if (!done()) MsgWaitForMultipleObjectsEx(0, nullptr, 5, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            return done();
        };
        ok = ok && pump([&] { return counts.first && counts.second; });
        first.Stop();
        const auto before = counts;
        ok = ok && pump([&] { return counts.second >= before.second + 2; });
        ok &= counts.first == before.first;
        DestroyWindow(window);
        return ok && !first.Running() && !second.Running();
    });
    std::printf("UI_DISPLAY_FRAME_TIMERS=%s\n", success ? "PASS" : "FAIL");
    return success;
}
#endif
