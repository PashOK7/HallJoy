#include "keyboard_canvas.h"

#include <dwmapi.h>
#include <algorithm>
#include <atomic>
#include <process.h>

#include "keyboard_render.h"
#include "perf_trace.h"
#include <dwrite.h>
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_frame_pacer.h"
#include "test_thread_desktop.h"
#include <cstdio>
#endif

#ifndef CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
#define CREATE_WAITABLE_TIMER_HIGH_RESOLUTION 0x00000002
#endif

#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwmapi.lib")
#pragma comment(lib, "dwrite.lib")

namespace halljoy::keyboard_canvas {

ID2D1Factory* Factory()
{
    static ID2D1Factory* factory = [] {
        ID2D1Factory* created = nullptr;
        D2D1_FACTORY_OPTIONS options{};
        // Multi-threaded: the startup warm-up creates the first device on a
        // worker; drawing itself stays on the UI thread.
        if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, __uuidof(ID2D1Factory), &options,
                reinterpret_cast<void**>(&created))))
            created = nullptr;
        return created;
    }();
    return factory;
}

void PaintVisibleWindow(HWND root)
{
    if (!root || !IsWindowVisible(root) || IsIconic(root)) return;
    // Update only outstanding damage. No invalidation, background erase,
    // message pumping or re-layout of controls that have already painted.
    RedrawWindow(root, nullptr, nullptr, RDW_UPDATENOW | RDW_ALLCHILDREN);
}

namespace {

HANDLE g_warmUpThread = nullptr;

// The first HWND render target of a factory creates its D3D device: ~250 ms of
// driver initialisation. Do that once on a worker at process start (hidden
// message-only window, 1x1 target); the factory keeps the device, so the
// canvas target on the UI thread is then created in under a millisecond.
// DirectWrite's shared factory and system font collection are warmed the same
// way. Nothing here touches the renderer's caches.
unsigned __stdcall WarmUpThread(void*)
{
    halljoy::perf::Scope scope("ui.canvas.warmup");
    if (ID2D1Factory* factory = Factory()) {
        WNDCLASSW wc{};
        wc.lpfnWndProc = DefWindowProcW;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"HallJoyCanvasWarmUp";
        RegisterClassW(&wc);
        HWND window = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 1, 1, HWND_MESSAGE, nullptr, wc.hInstance, nullptr);
        if (window) {
            const auto props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
                D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), 96.0f, 96.0f);
            ID2D1HwndRenderTarget* target = nullptr;
            if (SUCCEEDED(factory->CreateHwndRenderTarget(props, D2D1::HwndRenderTargetProperties(window,
                    D2D1::SizeU(1, 1), D2D1_PRESENT_OPTIONS_IMMEDIATELY), &target))) {
                target->BeginDraw();
                target->Clear(D2D1::ColorF(0, 0, 0));
                target->EndDraw();
                target->Release();
            }
            DestroyWindow(window);
        }
    }
    IDWriteFactory* write = nullptr;
    if (SUCCEEDED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
            reinterpret_cast<IUnknown**>(&write)))) {
        IDWriteTextFormat* format = nullptr;
        if (SUCCEEDED(write->CreateTextFormat(L"Segoe UI", nullptr, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 12.0f, L"", &format))) {
            IDWriteTextLayout* layout = nullptr;
            if (SUCCEEDED(write->CreateTextLayout(L"Ag", 2, format, 64.0f, 32.0f, &layout))) {
                DWRITE_TEXT_METRICS metrics{};
                layout->GetMetrics(&metrics);
                layout->Release();
            }
            format->Release();
        }
        write->Release();
    }
    return 0;
}

constexpr wchar_t kClassName[] = L"HallJoyKeyboardCanvas";
const UINT kFrameMessage = RegisterWindowMessageW(L"HallJoy.KeyboardCanvas.Frame.v1");

std::int64_t Qpc()
{
    LARGE_INTEGER value{};
    QueryPerformanceCounter(&value);
    return value.QuadPart;
}

// The compositor's vblank grid in QPC ticks: one vblank time and the refresh
// period (re-read every 250 ms; extrapolated in between).
struct VBlankGrid {
    std::int64_t vblank = 0;
    std::int64_t period = 0;
    // Start of the refresh interval containing t.
    std::int64_t SlotStart(std::int64_t t) const
    {
        std::int64_t k = (t - vblank) / period;
        if (t < vblank && (t - vblank) % period) --k;
        return vblank + k * period;
    }
};

std::int64_t QpcFrequency()
{
    static const std::int64_t frequency = [] {
        LARGE_INTEGER value{};
        QueryPerformanceFrequency(&value);
        return value.QuadPart;
    }();
    return frequency;
}

VBlankGrid CompositorGrid(std::int64_t now)
{
    static VBlankGrid grid{};
    static std::int64_t checkedAt = 0;
    const auto frequency = QpcFrequency();
    if (!grid.period || now - checkedAt > frequency / 4) {
        checkedAt = now;
        DWM_TIMING_INFO timing{};
        timing.cbSize = sizeof(timing);
        if (SUCCEEDED(DwmGetCompositionTimingInfo(nullptr, &timing)) && timing.qpcRefreshPeriod > 0) {
            grid.period = static_cast<std::int64_t>(timing.qpcRefreshPeriod);
            grid.vblank = static_cast<std::int64_t>(timing.qpcVBlank);
        } else {
            grid.period = frequency / 60;
            grid.vblank = now;
        }
    }
    return grid;
}

#if defined(HALLJOY_RUST_MAPPING)
bool g_rustFramePacing = true;
#endif

struct State {
    HWND hwnd = nullptr;
    PaintCallback paint = nullptr;
    PresentCallback presented = nullptr;
    void* context = nullptr;
    ID2D1HwndRenderTarget* target = nullptr;
    bool mergeResizePaint = false;
    bool resizeFrameOwed = false;
    bool externalDisplayFrames = false;
#if defined(HALLJOY_RUST_MAPPING)
    void* rustPacer = nullptr;
#endif
    std::atomic<std::int64_t> lastRender{ 0 };
    std::atomic<std::int64_t> dueQpc{ 0 };   // when the owed frame may be posted
    std::atomic<bool> posted{ false };   // a frame message is queued
    std::atomic<bool> pending{ false };  // the pacing thread owes one frame
    std::atomic<bool> stop{ false };
    HANDLE kick = nullptr;
    HANDLE timer = nullptr;
    HANDLE thread = nullptr;
};

State* Get(HWND hwnd)
{
    return hwnd ? reinterpret_cast<State*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA)) : nullptr;
}

bool HasFrame(const State& st)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (st.rustPacer) return frame_pacer::halljoy_frame_pacer_pending_v1(st.rustPacer);
#endif
    return st.posted.load() || st.pending.load();
}

void Post(State& st)
{
    if (!st.posted.exchange(true) && !PostMessageW(st.hwnd, kFrameMessage, 0, 0))
        st.posted.store(false);
}

// Delivers an owed frame at the start of the next refresh interval.
// Pacing is time-based on purpose: DwmFlush waits for the next composition,
// and a static screen composes nothing, so it can block for seconds while the
// canvas itself is the thing that should change (frames were starved).
unsigned __stdcall PacingThread(void* argument)
{
    auto* st = static_cast<State*>(argument);
    LARGE_INTEGER frequency{};
    QueryPerformanceFrequency(&frequency);
    while (WaitForSingleObject(st->kick, INFINITE) == WAIT_OBJECT_0 && !st->stop.load()) {
        const std::int64_t remaining = st->dueQpc.load() - Qpc();
        if (remaining > 0) {
            // Relative due time in 100 ns units (negative = relative).
            LARGE_INTEGER due{};
            due.QuadPart = -std::max<std::int64_t>(1, remaining * 10000000 / frequency.QuadPart);
            if (st->timer && SetWaitableTimer(st->timer, &due, 0, nullptr, nullptr, FALSE))
                WaitForSingleObject(st->timer, INFINITE);
            else
                Sleep(static_cast<DWORD>(std::max<std::int64_t>(1, remaining * 1000 / frequency.QuadPart)));
        }
        if (st->stop.load()) break;
        if (st->pending.exchange(false)) Post(*st);
    }
    return 0;
}

void ReleaseTarget(State& st)
{
    if (!st.target) return;
    KeyboardRender_ReleaseTargetResources(st.target);
    st.target->Release();
    st.target = nullptr;
}

// Posted work outranks hardware input and synthesized WM_TIMER messages.
// A slow present can always have another frame ready. Give the main pump
// a bounded turn for both queues, including after a synchronous WM_PAINT.
// No dispatch inside Render, and no wait or artificial frame interval.
struct FrameYield {
    unsigned input = 0;
    unsigned timers = 0;

    bool active = false;

    void Presented()
    {
        if (active) return; // A timer callback can itself present.
        active = true;
        input = 64;
        timers = 4;
    }

    bool Take(MSG& msg)
    {
        if (input) {
            --input;
            if (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE | PM_QS_INPUT)) return true;
            input = 0;
        }
        if (timers) {
            --timers;
            if (PeekMessageW(&msg, nullptr, WM_TIMER, WM_TIMER, PM_REMOVE)) return true;
            timers = 0;
        }
        active = false;
        return false;
    }
};
thread_local FrameYield g_frameYield;

void Render(State& st)
{
    RECT client{};
    GetClientRect(st.hwnd, &client);
    const UINT32 width = static_cast<UINT32>(std::max<LONG>(1, client.right));
    const UINT32 height = static_cast<UINT32>(std::max<LONG>(1, client.bottom));
    if (!st.target) {
        ID2D1Factory* factory = Factory();
        if (!factory) return;
        // 96 DPI: one DIP is one device pixel; the page already scales layout.
        // Perf A/B only: --halljoy-perf-canvas-software presents through GDI.
        static const bool perfSoftware = halljoy::perf::Enabled() && wcsstr(GetCommandLineW(), L"--halljoy-perf-canvas-software");
        const auto props = D2D1::RenderTargetProperties(perfSoftware ? D2D1_RENDER_TARGET_TYPE_SOFTWARE : D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), 96.0f, 96.0f);
        const auto hwndProps = D2D1::HwndRenderTargetProperties(st.hwnd, D2D1::SizeU(width, height),
            D2D1_PRESENT_OPTIONS_IMMEDIATELY);
        if (FAILED(factory->CreateHwndRenderTarget(props, hwndProps, &st.target))) {
            st.target = nullptr;
            return;
        }
    } else {
        const auto size = st.target->GetPixelSize();
        if (size.width != width || size.height != height) {
            halljoy::perf::Scope resize("ui.canvas.target_resize");
            st.target->Resize(D2D1::SizeU(width, height));
        }
    }
    const auto now = Qpc();
#if defined(HALLJOY_RUST_MAPPING)
    if (st.rustPacer) frame_pacer::halljoy_frame_pacer_begin_render_v1(st.rustPacer, now);
    else
#endif
        st.lastRender.store(now);
    halljoy::perf::Scope frameScope("ui.canvas.frame");
    st.target->BeginDraw();
    const bool animating = st.paint ? st.paint(st.hwnd, st.target, st.context) : false;
    const auto endDrawStart = halljoy::perf::Now();
    const HRESULT hr = st.target->EndDraw();
    g_frameYield.Presented();
    halljoy::perf::Span("ui.canvas.enddraw", 0, endDrawStart);
    if (hr == D2DERR_RECREATE_TARGET) {
        ReleaseTarget(st);
        RequestFrame(st.hwnd);
        return;
    }
    if (SUCCEEDED(hr) && st.presented) st.presented();
    if (animating) RequestFrame(st.hwnd);
}

// A posted frame outranks WM_PAINT. A continuous run of immediate frames
// must give tabs, pages and input-only child windows a chance to paint.
// A synchronous canvas paint may consume the queued ticket itself, so
// drain first, outside the Rust clock lock, then check the ticket as usual.
void ServicePendingPaint(HWND canvas, LPARAM immediate)
{
    if (immediate && (HIWORD(GetQueueStatus(QS_PAINT)) & QS_PAINT))
        PaintVisibleWindow(GetAncestor(canvas, GA_ROOT));
}

LRESULT CALLBACK CanvasProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    State* st = Get(hwnd);
    if (msg == kFrameMessage && st) {
#if defined(HALLJOY_RUST_MAPPING)
        if (st->rustPacer) {
            if (lParam) {
                ServicePendingPaint(hwnd, lParam);
                if (Get(hwnd) != st) return 0; // A synchronous paint may destroy the window.
            }
            if (!frame_pacer::halljoy_frame_pacer_consume_v1(st->rustPacer, wParam)) {
                halljoy::perf::Mark("canvas.request.satisfied_by_paint");
                return 0;
            }
        }
        else
#endif
            st->posted.store(false);
        if (st->externalDisplayFrames) return 0;
        if (st->resizeFrameOwed) {
            // The scheduled draw paints the complete canvas in the new size.
            // Satisfy the native resize invalidation with that same frame.
            ValidateRect(hwnd, nullptr);
            st->resizeFrameOwed = false;
        }
        Render(*st);
        return 0;
    }
    switch (msg) {
    case WM_NCHITTEST:
        return HTTRANSPARENT; // input goes to the key windows below
    case WM_ERASEBKGND:
        return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps{};
        BeginPaint(hwnd, &ps);
        EndPaint(hwnd, &ps);
        if (st && !st->externalDisplayFrames) {
            if (st->resizeFrameOwed && HasFrame(*st)) {
                halljoy::perf::Mark("canvas.resize.paint_merged");
                return 0;
            }
            st->resizeFrameOwed = false;
            Render(*st);
        }
        return 0;
    }
    case WM_SIZE:
        if (st) {
            st->resizeFrameOwed = st->mergeResizePaint && st->target;
            RequestFrame(hwnd);
        }
        return 0;
    case WM_DISPLAYCHANGE:
        if (st) ReleaseTarget(*st), RequestFrame(hwnd);
        return 0;
    case WM_NCDESTROY:
        if (st) {
#if defined(HALLJOY_RUST_MAPPING)
            if (st->rustPacer)
                frame_pacer::halljoy_frame_pacer_destroy_v1(st->rustPacer);
            else
#endif
            {
                st->stop.store(true);
                if (st->kick) SetEvent(st->kick);
                if (st->thread) {
                    WaitForSingleObject(st->thread, 2000);
                    CloseHandle(st->thread);
                }
                if (st->kick) CloseHandle(st->kick);
                if (st->timer) CloseHandle(st->timer);
            }
            ReleaseTarget(*st);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            delete st;
        }
        break;
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

bool RegisterClassOnce(HINSTANCE instance)
{
    static const bool registered = [instance] {
        WNDCLASSW wc{};
        wc.lpfnWndProc = CanvasProc;
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.lpszClassName = kClassName;
        return RegisterClassW(&wc) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
    }();
    return registered;
}

} // namespace

BOOL NextUiMessage(MSG& msg)
{
    if (g_frameYield.Take(msg)) return msg.message == WM_QUIT ? FALSE : TRUE;
    return GetMessageW(&msg, nullptr, 0, 0);
}

void WarmUpAsync()
{
    if (g_warmUpThread) return;
    g_warmUpThread = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, WarmUpThread, nullptr, 0, nullptr));
}

bool WaitForWarmUp(DWORD timeoutMs, HWND serveWindow, UINT serveMessage)
{
    if (!g_warmUpThread) return true;
    const ULONGLONG deadline = GetTickCount64() + timeoutMs;
    const DWORD wakeMask = QS_SENDMESSAGE | (serveWindow ? QS_POSTMESSAGE : 0);
    for (;;) {
        const ULONGLONG now = GetTickCount64();
        const DWORD remaining = now >= deadline ? 0 : static_cast<DWORD>(deadline - now);
        // Wake for the worker's exit, for messages sent from other threads and
        // for the one posted message the caller must keep serving (the engine
        // UI bridge). Everything else stays queued for the normal loop.
        const DWORD wait = MsgWaitForMultipleObjectsEx(1, &g_warmUpThread, remaining, wakeMask, 0);
        if (wait == WAIT_OBJECT_0) return true;
        if (wait != WAIT_OBJECT_0 + 1) return false; // timeout or failure: show anyway
        MSG message{};
        PeekMessageW(&message, nullptr, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE); // dispatches sent messages
        while (serveWindow && PeekMessageW(&message, serveWindow, serveMessage, serveMessage, PM_REMOVE))
            DispatchMessageW(&message);
    }
}

void JoinWarmUp()
{
    if (!g_warmUpThread) return;
    WaitForSingleObject(g_warmUpThread, 5000);
    CloseHandle(g_warmUpThread);
    g_warmUpThread = nullptr;
}

HWND Create(HWND parent, PaintCallback paint, void* context, PresentCallback presented, bool mergeResizePaint)
{
    if (!parent || !Factory()) return nullptr;
    auto instance = reinterpret_cast<HINSTANCE>(GetWindowLongPtrW(parent, GWLP_HINSTANCE));
    if (!RegisterClassOnce(instance)) return nullptr;
    HWND hwnd = CreateWindowExW(WS_EX_NOPARENTNOTIFY, kClassName, L"",
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, 1, 1, parent, nullptr, instance, nullptr);
    if (!hwnd) return nullptr;
    auto* st = new State{};
    st->hwnd = hwnd;
    st->paint = paint;
    st->presented = presented;
    st->context = context;
    st->mergeResizePaint = mergeResizePaint;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustFramePacing) st->rustPacer = frame_pacer::halljoy_frame_pacer_create_v1(hwnd, kFrameMessage);
    else
#endif
    {
        st->kick = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        st->timer = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        if (!st->timer) st->timer = CreateWaitableTimerW(nullptr, FALSE, nullptr);
        if (st->kick)
            st->thread = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, PacingThread, st, 0, nullptr));
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(st));
    SendToBottom(hwnd);
    return hwnd;
}

void Destroy(HWND canvas)
{
    if (canvas && IsWindow(canvas)) DestroyWindow(canvas);
}

bool UsesRustPacing(HWND canvas)
{
#if defined(HALLJOY_RUST_MAPPING)
    const State* st = Get(canvas);
    return st && st->rustPacer;
#else
    (void)canvas;
    return false;
#endif
}

void SetExternalDisplayFrames(HWND canvas, bool enabled)
{
    if (State* st = Get(canvas)) st->externalDisplayFrames = enabled;
}

void PaintDisplayFrame(HWND canvas)
{
    if (State* st = Get(canvas)) {
        ValidateRect(canvas, nullptr);
        st->resizeFrameOwed = false;
        Render(*st);
    }
}

void RequestFrame(HWND canvas)
{
    State* st = Get(canvas);
    if (!st || st->externalDisplayFrames) return;
#if defined(HALLJOY_RUST_MAPPING)
    if (st->rustPacer) {
        const auto now = Qpc();
        const auto grid = CompositorGrid(now);
        const auto scheduled = frame_pacer::halljoy_frame_pacer_request_v1(st->rustPacer, now, grid.vblank, grid.period, QpcFrequency());
        if (scheduled == 1) halljoy::perf::Mark("canvas.request.immediate");
        if (scheduled == 2) halljoy::perf::Mark("canvas.request.paced");
        return;
    }
#endif
    if (HasFrame(*st)) return;
    // One frame per refresh interval, locked to the compositor's vblank grid:
    // render at once when this interval has no frame yet, otherwise just after
    // the next vblank. Scheduling "previous frame + period" instead let every
    // frame start slightly late, so the frame rate settled below the refresh
    // rate and some refreshes showed no new frame (visible as stutter).
    const auto now = Qpc();
    const auto grid = CompositorGrid(now);
    const std::int64_t last = st->lastRender.load();
    const std::int64_t slot = grid.SlotStart(now);
    if (!st->thread || !last || grid.SlotStart(last) < slot) {
        halljoy::perf::Mark("canvas.request.immediate");
        Post(*st);
        return;
    }
    halljoy::perf::Mark("canvas.request.paced");
    st->dueQpc.store(slot + grid.period + grid.period / 16);
    st->pending.store(true);
    SetEvent(st->kick);
}

#if defined(HALLJOY_RUST_MAPPING)
void EnableRustPacing(bool enabled) { g_rustFramePacing = enabled; }

bool TestFramePacer()
{
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyFramePacer", [] {
        const auto instance = GetModuleHandleW(nullptr);
        const HWND root = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_CLIPCHILDREN,
            0, 0, 160, 120, nullptr, nullptr, instance, nullptr);
        if (!root) return false;
        const HWND window = CreateWindowW(L"STATIC", L"", WS_CHILD | WS_VISIBLE,
            0, 0, 160, 40, root, nullptr, instance, nullptr);
        const HWND panel = CreateWindowW(L"STATIC", L"", WS_CHILD | WS_VISIBLE,
            0, 40, 160, 80, root, nullptr, instance, nullptr);
        if (!window || !panel) { DestroyWindow(root); return false; }
        ShowWindow(root, SW_SHOWNOACTIVATE);

        bool ok = true;
        void* pacer = frame_pacer::halljoy_frame_pacer_create_v1(window, kFrameMessage);
        const auto frequency = QpcFrequency();
        const auto period = frequency / 50;
        const auto origin = Qpc();
        const auto request = [&](std::int64_t now) {
            return frame_pacer::halljoy_frame_pacer_request_v1(pacer, now, origin, period, frequency);
        };
        const auto take = [&](DWORD timeout, MSG& message) {
            const ULONGLONG deadline = GetTickCount64() + timeout;
            do {
                if (PeekMessageW(&message, window, kFrameMessage, kFrameMessage, PM_REMOVE)) return true;
                if (GetTickCount64() >= deadline) break;
                MsgWaitForMultipleObjectsEx(0, nullptr, 5, QS_POSTMESSAGE, MWMO_INPUTAVAILABLE);
            } while (true);
            return false;
        };

        MSG message{};
        ok &= request(origin) == 1u && request(origin) == 0u && take(0, message) && message.lParam == 1;
        InvalidateRect(panel, nullptr, FALSE);
        ok &= GetUpdateRect(panel, nullptr, FALSE) != FALSE;
        PaintVisibleWindow(root);
        ok &= !GetUpdateRect(root, nullptr, FALSE) && !GetUpdateRect(panel, nullptr, FALSE);
        // Model the synchronous paint while the first post still awaits dispatch.
        frame_pacer::halljoy_frame_pacer_begin_render_v1(pacer, origin);
        ok &= !frame_pacer::halljoy_frame_pacer_consume_v1(pacer, message.wParam);
        ok &= request(origin) == 2u && request(origin) == 0u;
        ok &= take(500, message) && message.lParam == 0 &&
            frame_pacer::halljoy_frame_pacer_consume_v1(pacer, message.wParam);
        ok &= !frame_pacer::halljoy_frame_pacer_pending_v1(pacer);
        // A real low-priority timer must make progress even when a posted
        // frame is already queued. Never dispatch it inside a render callback.
        constexpr UINT_PTR timerId = 71;
        ok &= SetTimer(panel, timerId, USER_TIMER_MINIMUM, nullptr) != 0;
        ok &= PostMessageW(window, kFrameMessage, 0, 0) != FALSE;
        const auto limit = GetTickCount64() + 500;
        bool timerDelivered = false;
        while (!timerDelivered && GetTickCount64() < limit) {
            g_frameYield.Presented();
            while (g_frameYield.Take(message)) {
                if (message.message == WM_TIMER && message.hwnd == panel && message.wParam == timerId) {
                    timerDelivered = true;
                    break;
                }
            }
            if (!timerDelivered) Sleep(1);
        }
        KillTimer(panel, timerId);
        ok &= timerDelivered && take(0, message) && message.wParam == 0;
        g_frameYield = {};

        // A simulated present takes four display intervals. A posted frame
        // is always available, so the normal low-priority paint never wins.
        auto now = origin + period;
        for (int i = 0; i < 16; ++i) {
            frame_pacer::halljoy_frame_pacer_begin_render_v1(pacer, now);
            now += 4 * period;
            InvalidateRect(panel, nullptr, FALSE);
            ok &= request(now) == 1u && take(0, message) && message.lParam == 1;
            ok &= GetUpdateRect(panel, nullptr, FALSE) != FALSE;
            ServicePendingPaint(window, message.lParam);
            ok &= !GetUpdateRect(panel, nullptr, FALSE);
            ok &= frame_pacer::halljoy_frame_pacer_consume_v1(pacer, message.wParam);
        }
        frame_pacer::halljoy_frame_pacer_begin_render_v1(pacer, now);
        ok &= frame_pacer::halljoy_frame_pacer_request_v1(pacer, now, now, frequency / 8, frequency) == 2u;
        frame_pacer::halljoy_frame_pacer_destroy_v1(pacer);
        // The outstanding wait was cancelled and its callback was joined.
        ok &= !take(180, message);
        DestroyWindow(root);
        std::printf("CANVAS_FRAME_PACER=%s\n", ok ? "PASS" : "FAIL");
        return ok;
    });
}
#endif

void Place(HWND canvas, const RECT& bounds)
{
    if (!canvas) return;
    SetWindowPos(canvas, nullptr, bounds.left, bounds.top, std::max<LONG>(1, bounds.right - bounds.left),
        std::max<LONG>(1, bounds.bottom - bounds.top), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    RequestFrame(canvas);
}

void SendToBottom(HWND canvas)
{
    if (canvas) SetWindowPos(canvas, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

void KeepAbove(HWND canvas, HWND inputWindow)
{
    if (canvas && inputWindow)
        SetWindowPos(inputWindow, canvas, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

} // namespace halljoy::keyboard_canvas
