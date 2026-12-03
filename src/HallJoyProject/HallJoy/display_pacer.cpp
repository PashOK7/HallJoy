#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include "display_pacer.h"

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
