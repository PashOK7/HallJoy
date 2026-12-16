#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <cstdio>

#include <objidl.h>
#include <gdiplus.h>

#include "custom_page_surface.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_ui_compositor.h"
#include "halljoy_page_scroll.h"
#include "halljoy_page_cache.h"
#include "display_pacer.h"
#include "perf_trace.h"
#include <commctrl.h>
#include "test_thread_desktop.h"
#endif
#include "ui_language.h"
#include "debug_log.h"
#include "ui_theme.h"
#include "win_util.h"

using namespace Gdiplus;

static int CpScale(HWND hwnd, int px)
{
    return WinUtil_ScalePx(hwnd, px);
}

#if defined(HALLJOY_RUST_MAPPING)
static bool g_rustScrollEnabled = false;
static bool g_rustCacheEnabled = false;

void CustomPageSurface_EnableRustCache(bool enabled)
{
    g_rustCacheEnabled = enabled;
}
static bool g_wheelAnimationEnabled = false;

void CustomPageSurface_EnableRustScroll(bool enabled)
{
    g_rustScrollEnabled = enabled;
    g_wheelAnimationEnabled = enabled;
}

static HallJoyScrollViewport RustScrollViewport(HWND window, const CustomPageSurface* surface)
{
    HallJoyScrollViewport viewport{};
    GetClientRect(window, &viewport.client);
    viewport.content_height = surface ? surface->contentHeight : 0;
    viewport.offset = surface ? surface->scrollY : 0;
    viewport.dpi = WinUtil_GetDpiForWindowCompat(window);
    return viewport;
}

static HallJoyScrollGeometry RustScrollGeometry(HWND window, const CustomPageSurface* surface)
{
    const auto viewport = RustScrollViewport(window, surface);
    HallJoyScrollGeometry geometry{};
    halljoy_page_scroll_geometry_v1(&viewport, &geometry);
    return geometry;
}
#endif

static Color CpColor(COLORREF c, BYTE a = 255)
{
    return Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

static void CpAddRoundRectPath(GraphicsPath& path, const RectF& r, float rad)
{
    float d = rad * 2.0f;
    if (d <= 0.0f)
    {
        path.AddRectangle(r);
        return;
    }
    path.AddArc(r.X, r.Y, d, d, 180.0f, 90.0f);
    path.AddArc(r.X + r.Width - d, r.Y, d, d, 270.0f, 90.0f);
    path.AddArc(r.X + r.Width - d, r.Y + r.Height - d, d, d, 0.0f, 90.0f);
    path.AddArc(r.X, r.Y + r.Height - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

static void CpDrawRoundRect(Graphics& g, const RECT& rc, COLORREF fill, COLORREF border, float radius, BYTE alpha)
{
    RectF r((REAL)rc.left, (REAL)rc.top, (REAL)(rc.right - rc.left), (REAL)(rc.bottom - rc.top));
    r.Inflate(-0.5f, -0.5f);
    GraphicsPath p;
    CpAddRoundRectPath(p, r, radius);
    SolidBrush br(CpColor(fill, alpha));
    g.FillPath(&br, &p);
    Pen pen(CpColor(border, alpha), 1.0f);
    g.DrawPath(&pen, &p);
}

static void ReleaseLegacyPageCache(CustomPageSurface* surface)
{
    if (surface->contentCache)
    {
        DeleteObject(surface->contentCache);
        surface->contentCache = nullptr;
    }
    surface->cacheWidth = 0;
    surface->cacheHeight = 0;
}

void CustomPageSurface_Destroy(CustomPageSurface* surface)
{
    if (!surface) return;
    ReleaseLegacyPageCache(surface);
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_page_cache_destroy_v1(surface->rustPageCache);
    surface->rustPageCache = nullptr;
#endif
    surface->cacheDirty = true;
}

void CustomPageSurface_MarkDirty(HWND hWnd, CustomPageSurface* surface)
{
    if (!surface) return;
    surface->cacheDirty = true;
    InvalidateRect(hWnd, nullptr, FALSE);
}

void CustomPageSurface_SetContentHeight(HWND hWnd, CustomPageSurface* surface, int contentHeight)
{
    if (!surface) return;
    surface->contentHeight = std::max(0, contentHeight);
    surface->scrollY = std::clamp(surface->scrollY, 0, CustomPageSurface_GetMaxScroll(hWnd, surface));
    surface->cacheDirty = true;
}

void CustomPageSurface_SetState(CustomPageSurface* surface, int scrollY, int contentHeight)
{
    if (!surface) return;
    surface->scrollY = std::max(0, scrollY);
    surface->contentHeight = std::max(0, contentHeight);
}

void CustomPageSurface_CopyState(const CustomPageSurface* surface, int* scrollY, int* contentHeight)
{
    if (!surface) return;
    if (scrollY) *scrollY = surface->scrollY;
    if (contentHeight) *contentHeight = surface->contentHeight;
}

int CustomPageSurface_GetMaxScroll(HWND hWnd, const CustomPageSurface* surface)
{
    if (!surface) return 0;
    RECT rc{};
    GetClientRect(hWnd, &rc);
    return std::max(0, surface->contentHeight - std::max(0, (int)(rc.bottom - rc.top)));
}

static void CpNoteScrollInput(CustomPageSurface* surface)
{
    if (!surface) return;
    ULONGLONG now = GetTickCount64();
    if (surface->scrollSampleStartMs == 0 || now - surface->lastScrollInputMs > 750 || now - surface->scrollSampleStartMs > 5000)
    {
        surface->scrollSampleStartMs = now;
        surface->lastScrollLogMs = now;
        surface->scrollPaints = 0;
        surface->cacheRebuilds = 0;
        surface->paintUsTotal = 0;
        surface->paintUsMax = 0;
        surface->cacheUsTotal = 0;
        surface->cacheUsMax = 0;
    }
    surface->lastScrollInputMs = now;
}

static void ApplyScrollOffset(HWND window, CustomPageSurface* surface, int offset, bool sampleInput = true)
{
    if (offset == surface->scrollY) return;
    surface->scrollY = offset;
    if (sampleInput) CpNoteScrollInput(surface);
    InvalidateRect(window, nullptr, FALSE);
}

#if defined(HALLJOY_RUST_MAPPING)
namespace
{
const UINT kWheelFrame = RegisterWindowMessageW(L"HallJoy.PageScroll.Frame.v1");
constexpr UINT_PTR kWheelSubclass = 1;

struct WheelAnimation
{
    HWND window = nullptr;
    CustomPageSurface* surface = nullptr;
    CustomPageScrollSync sync{};
    HallJoyWheelMotion motion{};
    halljoy::display_pacer::Pacer pacer;
};

thread_local WheelAnimation g_wheel;

LRESULT CALLBACK WheelSubclass(HWND window, UINT msg, WPARAM wParam, LPARAM lParam, UINT_PTR, DWORD_PTR);

void StopWheelAnimation()
{
    g_wheel.pacer.Stop();
    if (g_wheel.window) RemoveWindowSubclass(g_wheel.window, WheelSubclass, kWheelSubclass);
    g_wheel.window = nullptr;
    g_wheel.surface = nullptr;
    g_wheel.sync = {};
}

void PresentWheelOffset(HWND window, CustomPageSurface* surface, CustomPageScrollSync sync, int offset)
{
    if (surface->scrollY == offset) return;
    if (sync.offset) *sync.offset = offset;
    if (sync.windowProperty) SetPropW(window, sync.windowProperty, reinterpret_cast<HANDLE>(static_cast<INT_PTR>(offset)));
    ApplyScrollOffset(window, surface, offset);
}

LRESULT CALLBACK WheelSubclass(HWND window, UINT msg, WPARAM wParam, LPARAM lParam, UINT_PTR, DWORD_PTR)
{
    if (g_wheel.window != window) return DefSubclassProc(window, msg, wParam, lParam);
    if (msg == kWheelFrame)
    {
        if (!g_wheel.pacer.FrameConsumed(wParam)) return 0;
        const int maxOffset = CustomPageSurface_GetMaxScroll(window, g_wheel.surface);
        const int target = std::clamp(g_wheel.motion.target, 0, maxOffset);
        const bool visible = IsWindowVisible(window) && !IsIconic(GetAncestor(window, GA_ROOT));
        const int offset = visible ? halljoy_page_scroll_wheel_sample_v1(
            &g_wheel.motion, maxOffset, halljoy::display_pacer::NowSeconds()) : target;
        PresentWheelOffset(window, g_wheel.surface, g_wheel.sync, offset);
        if (!visible || offset == target)
            StopWheelAnimation();
        else
            g_wheel.pacer.SetMonitor(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
        return 0;
    }

    if (msg == WM_SHOWWINDOW && !wParam)
    {
        // Keep the queued distance when switching tabs, with no background frames.
        const int target = std::clamp(g_wheel.motion.target, 0, CustomPageSurface_GetMaxScroll(window, g_wheel.surface));
        PresentWheelOffset(window, g_wheel.surface, g_wheel.sync, target);
        StopWheelAnimation();
    }
    else if (msg == WM_DESTROY || msg == WM_NCDESTROY || msg == WM_CANCELMODE ||
        msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN ||
        msg == WM_CONTEXTMENU || msg == WM_VSCROLL || msg == WM_KEYDOWN)
    {
        // Hit testing and direct input use the current on-screen offset.
        StopWheelAnimation();
    }
    return DefSubclassProc(window, msg, wParam, lParam);
}

CustomPageScrollResult QueueWheelAnimation(HWND window, CustomPageSurface* surface, CustomPageScrollSync sync,
    int64_t distance)
{
    if (distance == 0) return CustomPageScrollResult::Handled;
    if (g_wheel.window && g_wheel.window != window) StopWheelAnimation();

    const bool running = g_wheel.window == window;
    if (!running)
        g_wheel.motion = {0, surface->scrollY, surface->scrollY};
    const int maxOffset = CustomPageSurface_GetMaxScroll(window, surface);
    halljoy_page_scroll_wheel_retarget_v1(&g_wheel.motion, surface->scrollY, maxOffset,
        distance, halljoy::display_pacer::NowSeconds());
    if (g_wheel.motion.target == surface->scrollY)
    {
        if (running) StopWheelAnimation();
        return CustomPageScrollResult::Handled;
    }
    if (running) return CustomPageScrollResult::Handled;

    g_wheel.window = window;
    g_wheel.surface = surface;
    g_wheel.sync = sync;
    if (kWheelFrame && SetWindowSubclass(window, WheelSubclass, kWheelSubclass, 0) &&
        g_wheel.pacer.Start(window, kWheelFrame, MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)))
        return CustomPageScrollResult::Handled;

    const int target = g_wheel.motion.target;
    StopWheelAnimation();
    PresentWheelOffset(window, surface, sync, target);
    return CustomPageScrollResult::OffsetChanged;
}

bool WheelAnimationAllowed(HWND window)
{
    if (!g_wheelAnimationEnabled || !IsWindowVisible(window) || IsIconic(GetAncestor(window, GA_ROOT))) return false;
    BOOL enabled = TRUE;
    return !SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &enabled, 0) || enabled != FALSE;
}
}
#endif

void CustomPageSurface_SetScrollY(HWND hWnd, CustomPageSurface* surface, int scrollY, bool sampleInput)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_wheel.window == hWnd && g_wheel.surface == surface && surface && surface->scrollY != scrollY)
        StopWheelAnimation();
#endif
    if (surface)
        ApplyScrollOffset(hWnd, surface, std::clamp(scrollY, 0, CustomPageSurface_GetMaxScroll(hWnd, surface)), sampleInput);
}

RECT CustomPageSurface_GetScrollTrackRect(HWND hWnd)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustScrollEnabled) return RustScrollGeometry(hWnd, nullptr).track;
#endif
    RECT rc{};
    GetClientRect(hWnd, &rc);
    int w = CpScale(hWnd, 8);
    int m = CpScale(hWnd, 7);
    return RECT{ rc.right - m - w, rc.top + m, rc.right - m, rc.bottom - m };
}

RECT CustomPageSurface_GetScrollThumbRect(HWND hWnd, const CustomPageSurface* surface)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustScrollEnabled) return RustScrollGeometry(hWnd, surface).thumb;
#endif
    RECT tr = CustomPageSurface_GetScrollTrackRect(hWnd);
    int trackH = std::max(0, (int)(tr.bottom - tr.top));
    int maxScroll = CustomPageSurface_GetMaxScroll(hWnd, surface);
    if (!surface || maxScroll <= 0 || trackH == 0)
        return tr;

    RECT rc{};
    GetClientRect(hWnd, &rc);
    int viewH = std::max(1, (int)(rc.bottom - rc.top));
    int thumbH = std::clamp((viewH * trackH) / std::max(viewH, surface->contentHeight), std::min(CpScale(hWnd, 36), trackH), trackH);
    int travel = std::max(0, trackH - thumbH);
    int top = tr.top;
    if (travel > 0)
    {
        double t = (double)std::clamp(surface->scrollY, 0, maxScroll) / (double)maxScroll;
        top += (int)std::lround(t * (double)travel);
    }
    return RECT{ tr.left, top, tr.right, top + thumbH };
}

void CustomPageSurface_DrawScrollbar(HWND hWnd, HDC hdc, const CustomPageSurface* surface, bool dragging)
{
    if (!surface) return;
    RECT tr{}, th{};
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustScrollEnabled)
    {
        const auto geometry = RustScrollGeometry(hWnd, surface);
        if (geometry.max_offset <= 0) return;
        tr = geometry.track;
        th = geometry.thumb;
    }
    else
#endif
    {
        if (CustomPageSurface_GetMaxScroll(hWnd, surface) <= 0) return;
        tr = CustomPageSurface_GetScrollTrackRect(hWnd);
        th = CustomPageSurface_GetScrollThumbRect(hWnd, surface);
    }
    if (IsRectEmpty(&tr) || IsRectEmpty(&th)) return;
    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    float rr = (float)(tr.right - tr.left) * 0.5f;
    CpDrawRoundRect(g, tr, RGB(44, 44, 48), RGB(44, 44, 48), rr, 180);
    CpDrawRoundRect(g, th, UiTheme::Color_Accent(), UiTheme::Color_Accent(), rr, dragging ? 240 : 205);
}

POINT CustomPageSurface_ClientToContent(const CustomPageSurface* surface, POINT clientPoint)
{
    if (surface)
        clientPoint.y += surface->scrollY;
    return clientPoint;
}

RECT CustomPageSurface_ContentToClient(const CustomPageSurface* surface, const RECT& contentRect)
{
    RECT result = contentRect;
    if (surface)
        OffsetRect(&result, 0, -surface->scrollY);
    return result;
}

#if defined(HALLJOY_RUST_MAPPING)
static CustomPageScrollResult HandleRustScroll(HWND window, CustomPageSurface* surface,
    CustomPageScrollController* controller, UINT msg, WPARAM wParam, LPARAM lParam, int wheelStep)
{
    HallJoyScrollInput input{};
    switch (msg)
    {
    case WM_MOUSEWHEEL:
        input.event = HallJoyScrollWheel;
        input.wheel_delta = GET_WHEEL_DELTA_WPARAM(wParam);
        input.wheel_step = wheelStep;
        break;
    case WM_LBUTTONDOWN:
    case WM_MOUSEMOVE:
        if (msg == WM_MOUSEMOVE && !controller->draggingThumb) return CustomPageScrollResult::NotHandled;
        input.event = msg == WM_LBUTTONDOWN ? HallJoyScrollPress : HallJoyScrollMove;
        input.x = static_cast<short>(LOWORD(lParam));
        input.y = static_cast<short>(HIWORD(lParam));
        break;
    case WM_LBUTTONUP:
    case WM_CANCELMODE:
        input.event = HallJoyScrollRelease;
        break;
    case WM_CAPTURECHANGED:
        input.event = HallJoyScrollCaptureLost;
        break;
    default:
        return CustomPageScrollResult::NotHandled;
    }

    auto viewport = RustScrollViewport(window, surface);
    HallJoyScrollState state{controller->draggingThumb ? 1u : 0u, controller->thumbGrabOffsetY,
        controller->thumbHeight, controller->maxScrollAtDragStart, controller->wheelRemainder};
    const auto effect = halljoy_page_scroll_input_v1(&viewport, &state, &input);
    controller->draggingThumb = state.dragging != 0;
    controller->thumbGrabOffsetY = state.grab_y;
    controller->thumbHeight = state.thumb_height;
    controller->maxScrollAtDragStart = state.start_max_offset;
    controller->wheelRemainder = state.wheel_remainder;
    switch (effect)
    {
    case HallJoyScrollIgnore:
        return CustomPageScrollResult::NotHandled;
    case HallJoyScrollOffset:
        ApplyScrollOffset(window, surface, viewport.offset);
        return CustomPageScrollResult::OffsetChanged;
    case HallJoyScrollCapture:
    {
        SetCapture(window);
        const RECT track = CustomPageSurface_GetScrollTrackRect(window);
        InvalidateRect(window, &track, FALSE);
        break;
    }
    case HallJoyScrollReleaseCapture:
        if (GetCapture() == window) ReleaseCapture();
        InvalidateRect(window, nullptr, FALSE);
        break;
    case HallJoyScrollRepaint:
        InvalidateRect(window, nullptr, FALSE);
        break;
    }
    return CustomPageScrollResult::Handled;
}
#endif

CustomPageScrollResult CustomPageSurface_HandleScrollMessage(
    HWND hWnd,
    CustomPageSurface* surface,
    CustomPageScrollController* controller,
    UINT msg,
    WPARAM wParam,
    LPARAM lParam,
    int wheelStepPx, CustomPageScrollSync sync)
{
    if (!hWnd || !surface || !controller)
        return CustomPageScrollResult::NotHandled;

#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustScrollEnabled)
    {
        if (msg == WM_MOUSEWHEEL && !controller->draggingThumb && WheelAnimationAllowed(hWnd))
        {
            const auto distance = halljoy_page_scroll_wheel_distance_v1(
                GET_WHEEL_DELTA_WPARAM(wParam), wheelStepPx, &controller->wheelRemainder);
            return QueueWheelAnimation(hWnd, surface, sync, distance);
        }
        if (msg == WM_MOUSEWHEEL && g_wheel.window == hWnd) StopWheelAnimation();
        return HandleRustScroll(hWnd, surface, controller, msg, wParam, lParam, wheelStepPx);
    }
#else
    (void)sync;
#endif
    const int before = surface->scrollY;
    switch (msg)
    {
    case WM_MOUSEWHEEL:
    {
        const int delta = GET_WHEEL_DELTA_WPARAM(wParam);
        if (delta == 0)
            return CustomPageScrollResult::Handled;
        controller->wheelRemainder += delta;
        const int detents = controller->wheelRemainder / WHEEL_DELTA;
        controller->wheelRemainder %= WHEEL_DELTA;
        if (detents != 0)
            CustomPageSurface_SetScrollY(hWnd, surface,
                surface->scrollY - detents * std::max(1, wheelStepPx));
        break;
    }
    case WM_LBUTTONDOWN:
    {
        POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
        const int maxScroll = CustomPageSurface_GetMaxScroll(hWnd, surface);
        if (maxScroll <= 0)
            return CustomPageScrollResult::NotHandled;
        const RECT thumb = CustomPageSurface_GetScrollThumbRect(hWnd, surface);
        const RECT track = CustomPageSurface_GetScrollTrackRect(hWnd);
        if (PtInRect(&thumb, pt))
        {
            controller->draggingThumb = true;
            controller->thumbGrabOffsetY = pt.y - thumb.top;
            controller->thumbHeight = std::max(1L, thumb.bottom - thumb.top);
            controller->maxScrollAtDragStart = maxScroll;
            SetCapture(hWnd);
            InvalidateRect(hWnd, &track, FALSE);
            return CustomPageScrollResult::Handled;
        }
        if (!PtInRect(&track, pt))
            return CustomPageScrollResult::NotHandled;

        RECT client{};
        GetClientRect(hWnd, &client);
        const int page = std::max(1, (int)(client.bottom - client.top) - CpScale(hWnd, 48));
        CustomPageSurface_SetScrollY(hWnd, surface,
            pt.y < thumb.top ? surface->scrollY - page : surface->scrollY + page);
        break;
    }
    case WM_MOUSEMOVE:
    {
        if (!controller->draggingThumb)
            return CustomPageScrollResult::NotHandled;
        POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
        const RECT track = CustomPageSurface_GetScrollTrackRect(hWnd);
        const int thumbH = std::max(1, controller->thumbHeight);
        const int travel = (int)(track.bottom - track.top) - thumbH;
        if (travel <= 0) return CustomPageScrollResult::Handled;
        const int top = std::clamp((int)pt.y - controller->thumbGrabOffsetY,
            (int)track.top, (int)track.bottom - thumbH);
        const double position = (double)(top - track.top) / (double)travel;
        CustomPageSurface_SetScrollY(hWnd, surface,
            (int)std::lround(position * (double)controller->maxScrollAtDragStart));
        break;
    }
    case WM_LBUTTONUP:
    case WM_CANCELMODE:
        if (!controller->draggingThumb)
            return CustomPageScrollResult::NotHandled;
        controller->draggingThumb = false;
        if (GetCapture() == hWnd)
            ReleaseCapture();
        InvalidateRect(hWnd, nullptr, FALSE);
        break;
    case WM_CAPTURECHANGED:
        if (!controller->draggingThumb)
            return CustomPageScrollResult::NotHandled;
        controller->draggingThumb = false;
        InvalidateRect(hWnd, nullptr, FALSE);
        break;
    default:
        return CustomPageScrollResult::NotHandled;
    }

    return surface->scrollY != before
        ? CustomPageScrollResult::OffsetChanged
        : CustomPageScrollResult::Handled;
}

#if defined(HALLJOY_RUST_MAPPING)
bool CustomPageSurface_TestRustScroll()
{
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyPageScroll", [] {
        const HWND window = CreateWindowW(L"STATIC", L"", WS_POPUP,
            0, 0, 500, 300, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!window) return false;
        const HWND other = CreateWindowW(L"STATIC", L"", WS_POPUP,
            520, 0, 50, 50, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!other) { DestroyWindow(window); return false; }
        ShowWindow(window, SW_SHOWNOACTIVATE);
        ShowWindow(other, SW_SHOWNOACTIVATE);
        const bool previous = g_rustScrollEnabled;
        bool ok = true;
        for (const bool rust : {false, true})
        {
            g_rustScrollEnabled = rust;
            CustomPageSurface surface;
            surface.contentHeight = 1500;
            surface.cacheDirty = false;
            CustomPageScrollController controller;
            using Result = CustomPageScrollResult;
            const auto send = [&](UINT msg, WPARAM wp = 0, LPARAM lp = 0) {
                return CustomPageSurface_HandleScrollMessage(window, &surface, &controller, msg, wp, lp);
            };
            const auto wheel = [&](int delta) { return send(WM_MOUSEWHEEL, MAKEWPARAM(0, delta)); };
            for (int i = 0; i < 7; ++i) ok &= wheel(-15) == Result::Handled && surface.scrollY == 0;
            ok &= wheel(-15) == Result::OffsetChanged && surface.scrollY == 44;
            ok &= wheel(120) == Result::OffsetChanged && surface.scrollY == 0;
            const RECT track = CustomPageSurface_GetScrollTrackRect(window);
            const int x = track.left + 1;
            ok &= send(WM_LBUTTONDOWN, 0, MAKELPARAM(x, track.bottom - 1)) == Result::OffsetChanged &&
                surface.scrollY == 300 - CpScale(window, 48);
            const RECT thumb = CustomPageSurface_GetScrollThumbRect(window, &surface);
            ok &= send(WM_LBUTTONDOWN, 0, MAKELPARAM(x, thumb.top + 2)) == Result::Handled &&
                controller.draggingThumb && GetCapture() == window;
            ok &= send(WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(x, track.bottom + 5)) == Result::OffsetChanged &&
                surface.scrollY == CustomPageSurface_GetMaxScroll(window, &surface);
            ok &= send(WM_CANCELMODE) == Result::Handled && !controller.draggingThumb && GetCapture() != window;
            const RECT endThumb = CustomPageSurface_GetScrollThumbRect(window, &surface);
            ok &= send(WM_LBUTTONDOWN, 0, MAKELPARAM(x, endThumb.top + 2)) == Result::Handled &&
                controller.draggingThumb;
            SetCapture(other);
            ok &= send(WM_CAPTURECHANGED, 0, reinterpret_cast<LPARAM>(other)) == Result::Handled &&
                !controller.draggingThumb && GetCapture() == other;
            ReleaseCapture();
            ok &= send(WM_MOUSEMOVE, 0, MAKELPARAM(x, track.top)) == Result::NotHandled &&
                surface.scrollY == CustomPageSurface_GetMaxScroll(window, &surface) && !surface.cacheDirty;
        }
        CustomPageSurface animated;
        animated.contentHeight = 1500;
        animated.cacheDirty = false;
        int mirroredOffset = 0;
        constexpr const wchar_t* offsetProperty = L"HallJoyPageScrollTestOffset";
        const CustomPageScrollSync sync{&mirroredOffset, offsetProperty};
        const auto queued = QueueWheelAnimation(window, &animated, sync, 54);
        ok &= queued == CustomPageScrollResult::Handled && animated.scrollY == 0;
        ok &= QueueWheelAnimation(window, &animated, sync, 54) == CustomPageScrollResult::Handled;
        const auto dispatchFrames = [&] {
            MSG message{};
            while (PeekMessageW(&message, window, kWheelFrame, kWheelFrame, PM_REMOVE))
                DispatchMessageW(&message);
        };
        const auto finishAnimation = [&] {
            const double deadline = halljoy::display_pacer::NowSeconds() + 1.0;
            while (g_wheel.window && halljoy::display_pacer::NowSeconds() < deadline)
            {
                dispatchFrames();
                if (g_wheel.window) MsgWaitForMultipleObjectsEx(0, nullptr, 30, QS_POSTMESSAGE, 0);
            }
        };
        finishAnimation();
        ok &= !g_wheel.window && animated.scrollY == 108 && mirroredOffset == animated.scrollY &&
            reinterpret_cast<INT_PTR>(GetPropW(window, offsetProperty)) == animated.scrollY &&
            !animated.cacheDirty;
        QueueWheelAnimation(window, &animated, sync, 54);
        SendMessageW(window, WM_LBUTTONDOWN, MK_LBUTTON, 0);
        ok &= !g_wheel.window && animated.scrollY == 108;

        // Leave an earlier frame in the queue, cancel, then restart on the same window.
        dispatchFrames();
        QueueWheelAnimation(window, &animated, sync, 54);
        MSG queuedFrame{};
        const double queueDeadline = halljoy::display_pacer::NowSeconds() + 1.0;
        while (!PeekMessageW(&queuedFrame, window, kWheelFrame, kWheelFrame, PM_NOREMOVE) &&
            halljoy::display_pacer::NowSeconds() < queueDeadline)
            MsgWaitForMultipleObjectsEx(0, nullptr, 30, QS_POSTMESSAGE, 0);
        Sleep(40); // Allow more display intervals while this frame is unconsumed.
        MSG previousFrame{};
        ok &= PeekMessageW(&previousFrame, window, kWheelFrame, kWheelFrame, PM_REMOVE) &&
            previousFrame.wParam == queuedFrame.wParam && previousFrame.wParam != 0;
        ok &= !PeekMessageW(&queuedFrame, window, kWheelFrame, kWheelFrame, PM_NOREMOVE);
        SendMessageW(window, WM_CANCELMODE, 0, 0);
        QueueWheelAnimation(window, &animated, sync, 54);
        ok &= !g_wheel.pacer.FrameConsumed(previousFrame.wParam);
        if (previousFrame.message == kWheelFrame) DispatchMessageW(&previousFrame);
        ok &= g_wheel.window == window && animated.scrollY == 108;
        finishAnimation();
        ok &= !g_wheel.window && animated.scrollY == 162 && mirroredOffset == animated.scrollY;
        dispatchFrames();
        Sleep(40);
        ok &= !PeekMessageW(&queuedFrame, window, kWheelFrame, kWheelFrame, PM_NOREMOVE);
        StopWheelAnimation();
        g_rustScrollEnabled = previous;
        RemovePropW(window, offsetProperty);
        DestroyWindow(other);
        DestroyWindow(window);
        return ok;
    });
}
#endif

uint64_t CustomPageSurface_QpcNow()
{
    LARGE_INTEGER q{};
    QueryPerformanceCounter(&q);
    return (uint64_t)q.QuadPart;
}

uint64_t CustomPageSurface_QpcToUs(uint64_t ticks)
{
    static LARGE_INTEGER freq = []()
    {
        LARGE_INTEGER f{};
        QueryPerformanceFrequency(&f);
        return f;
    }();
    return (ticks * 1000000ull) / (uint64_t)std::max<LONGLONG>(1, freq.QuadPart);
}

void CustomPageSurface_BeginPaintSample(CustomPageSurface* surface, uint64_t paintStartQpc)
{
    if (!surface || surface->scrollSampleStartMs == 0)
        return;
    uint64_t paintUs = CustomPageSurface_QpcToUs(CustomPageSurface_QpcNow() - paintStartQpc);
    surface->scrollPaints++;
    surface->paintUsTotal += paintUs;
    surface->paintUsMax = std::max(surface->paintUsMax, paintUs);
}

void CustomPageSurface_MaybeLogScrollPerf(CustomPageSurface* surface, const wchar_t* tag)
{
    if (!surface || surface->scrollSampleStartMs == 0)
        return;

    ULONGLONG now = GetTickCount64();
    if (now - surface->lastScrollLogMs < 1000 && now - surface->lastScrollInputMs <= 250)
        return;

    ULONGLONG elapsed = std::max<ULONGLONG>(1, now - surface->scrollSampleStartMs);
    double fps = (double)surface->scrollPaints * 1000.0 / (double)elapsed;
    double paintAvg = surface->scrollPaints ? (double)surface->paintUsTotal / (double)surface->scrollPaints : 0.0;
    double cacheAvg = surface->cacheRebuilds ? (double)surface->cacheUsTotal / (double)surface->cacheRebuilds : 0.0;
    DebugLog_Write(
        L"[%s] paints=%u approx_fps=%.1f paint_us_avg=%.1f paint_us_max=%llu cache_rebuilds=%u cache_us_avg=%.1f cache_us_max=%llu scroll_y=%d content_h=%d cache_dirty=%d",
        tag ? tag : L"ui.custom.scroll",
        surface->scrollPaints,
        fps,
        paintAvg,
        (unsigned long long)surface->paintUsMax,
        surface->cacheRebuilds,
        cacheAvg,
        (unsigned long long)surface->cacheUsMax,
        surface->scrollY,
        surface->contentHeight,
        surface->cacheDirty ? 1 : 0);

    surface->lastScrollLogMs = now;
    if (now - surface->lastScrollInputMs > 250)
    {
        surface->scrollSampleStartMs = 0;
        surface->scrollPaints = 0;
        surface->cacheRebuilds = 0;
        surface->paintUsTotal = 0;
        surface->paintUsMax = 0;
        surface->cacheUsTotal = 0;
        surface->cacheUsMax = 0;
    }
}

static uint64_t RenderRetainedContent(HWND window, HDC dc, const RECT& content,
    CustomPageRenderContentFn render, void* user)
{
    const uint64_t started = CustomPageSurface_QpcNow();
    FillRect(dc, &content, UiTheme::Brush_PanelBg());
    render(window, dc, content, user);
    return CustomPageSurface_QpcToUs(CustomPageSurface_QpcNow() - started);
}

static void RecordCacheRebuild(CustomPageSurface* surface, uint64_t elapsedUs)
{
    surface->cacheDirty = false;
    surface->cacheRebuilds++;
    surface->cacheUsTotal += elapsedUs;
    surface->cacheUsMax = std::max(surface->cacheUsMax, elapsedUs);
}

bool CustomPageSurface_RenderCache(
    HWND hWnd,
    HDC targetDC,
    CustomPageSurface* surface,
    CustomPageRenderContentFn renderContent,
    void* user)
{
    if (!surface || !renderContent) return false;

    RECT client{};
    GetClientRect(hWnd, &client);
    int width = std::max(1, (int)(client.right - client.left));
    const int height = std::max(1, surface->retainedContentHeight > 0
        ? surface->retainedContentHeight : surface->contentHeight);

    const auto languageRevision = halljoy::ui_language::revision.load();
    if (surface->languageRevision != languageRevision) {
        surface->languageRevision = languageRevision;
        surface->cacheDirty = true;
    }
    const RECT content{0, 0, width, height};
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCacheEnabled)
    {
        HDC cacheDC = nullptr;
        RECT drawBounds = content;
        const auto dirty = surface->cacheDirty ? 1u : 0u;
        uint32_t prepare;
        if (surface->cacheViewportBands)
        {
            const HallJoyPageCacheViewport viewport{
                surface->scrollY, client.bottom - client.top, CpScale(hWnd, 64)};
            prepare = halljoy_page_cache_prepare_viewport_v1(&surface->rustPageCache, targetDC,
                width, height, dirty, &viewport, &cacheDC, &drawBounds);
        }
        else
            prepare = halljoy_page_cache_prepare_v1(&surface->rustPageCache, targetDC,
                width, height, dirty, &cacheDC);
        if (prepare == HallJoyPageCacheReady) return true;
        if (prepare == HallJoyPageCacheBusy) return false;
        if (prepare == HallJoyPageCacheDraw)
        {
            const uint64_t elapsedUs = RenderRetainedContent(hWnd, cacheDC, drawBounds, renderContent, user);
            if (halljoy_page_cache_finish_v1(surface->rustPageCache))
            {
                ReleaseLegacyPageCache(surface);
                RecordCacheRebuild(surface, elapsedUs);
                return true;
            }
        }
        // Allocation or DC failure: render the current content on the original path.
        CustomPageSurface_Destroy(surface);
    }
#endif
    if (surface->contentCache && surface->cacheWidth == width && surface->cacheHeight == height && !surface->cacheDirty)
        return true;

    if (!surface->contentCache || surface->cacheWidth != width || surface->cacheHeight != height)
    {
        CustomPageSurface_Destroy(surface);
        surface->contentCache = CreateCompatibleBitmap(targetDC, width, height);
        if (!surface->contentCache)
            return false;
        surface->cacheWidth = width;
        surface->cacheHeight = height;
    }

    HDC cacheDC = CreateCompatibleDC(targetDC);
    if (!cacheDC)
        return false;

    HGDIOBJ oldBmp = SelectObject(cacheDC, surface->contentCache);
    const uint64_t elapsedUs = RenderRetainedContent(hWnd, cacheDC, content, renderContent, user);
    SelectObject(cacheDC, oldBmp);
    DeleteDC(cacheDC);
    RecordCacheRebuild(surface, elapsedUs);
    return true;
}

bool CustomPageSurface_Present(
    HWND hWnd,
    HDC targetDC,
    CustomPageSurface* surface,
    CustomPageRenderContentFn renderContent,
    void* user,
    bool draggingScrollbar,
    bool drawScrollbar)
{
    if (!hWnd || !targetDC || !surface || !renderContent)
        return false;

    RECT client{};
    GetClientRect(hWnd, &client);
    FillRect(targetDC, &client, UiTheme::Brush_PanelBg());

    if (!CustomPageSurface_RenderCache(hWnd, targetDC, surface, renderContent, user))
        return false;

#if defined(HALLJOY_RUST_MAPPING)
    if (surface->rustPageCache)
    {
        if (!halljoy_page_cache_blit_v1(surface->rustPageCache, targetDC,
            client.right - client.left, client.bottom - client.top, surface->scrollY))
            return false;
    }
    else
#endif
    {
        HDC cacheDC = CreateCompatibleDC(targetDC);
        if (!cacheDC)
            return false;

        HGDIOBJ old = SelectObject(cacheDC, surface->contentCache);
        const int copyW = std::min((int)(client.right - client.left), surface->cacheWidth);
        const int copyH = std::min((int)(client.bottom - client.top),
            std::max(0, surface->cacheHeight - surface->scrollY));
        if (copyW > 0 && copyH > 0)
            BitBlt(targetDC, 0, 0, copyW, copyH, cacheDC, 0, surface->scrollY, SRCCOPY);
        SelectObject(cacheDC, old);
        DeleteDC(cacheDC);
    }

    if (drawScrollbar) CustomPageSurface_DrawScrollbar(hWnd, targetDC, surface, draggingScrollbar);
    return true;
}

#if defined(HALLJOY_RUST_MAPPING)
bool CustomPageSurface_TestRetainedCache()
{
    GdiplusStartupInput input;
    ULONG_PTR token = 0;
    if (GdiplusStartup(&token, &input, nullptr) != Ok) return false;
    const bool success = halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyRetainedCache", [] {
        constexpr int minWidth = 704, maxWidth = 800, contentHeight = 1200, oldScroll = 321;
        constexpr int frames = 2 * (maxWidth - minWidth) + 1;
        const HWND window = CreateWindowW(L"STATIC", L"", WS_POPUP,
            0, 0, minWidth, 240, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!window) return false;

        BITMAPINFO info{};
        info.bmiHeader = {sizeof(BITMAPINFOHEADER), maxWidth + 8, -320, 1, 32, BI_RGB};
        HDC output = CreateCompatibleDC(nullptr);
        void* bits = nullptr;
        HBITMAP bitmap = output ? CreateDIBSection(output, &info, DIB_RGB_COLORS, &bits, nullptr, 0) : nullptr;
        HGDIOBJ selected = bitmap ? SelectObject(output, bitmap) : nullptr;
        bool ok = selected != nullptr && selected != HGDI_ERROR;
        const auto previous = g_rustCacheEnabled;
        unsigned allocations[2]{}, rebuilds[2]{};
        uint64_t elapsedUs[2]{};
        struct Scene { int renders; COLORREF marker; };
        const auto render = +[](HWND, HDC dc, const RECT& content, void* user) {
            auto& scene = *static_cast<Scene*>(user);
            ++scene.renders;
            SetPixelV(dc, content.right - 1, oldScroll + 4, scene.marker);
            SetPixelV(dc, 16, oldScroll + 4, scene.marker);
        };
        if (ok) for (int mode = 0; mode < 2; ++mode)
        {
            g_rustCacheEnabled = mode != 0;
            CustomPageSurface surface;
            surface.contentHeight = contentHeight;
            surface.scrollY = oldScroll;
            Scene scene{0, RGB(97, 152, 213)};
            const auto start = CustomPageSurface_QpcNow();
            for (int i = 0; i < frames; ++i)
            {
                const int width = i <= maxWidth - minWidth ? minWidth + i : maxWidth - (i - (maxWidth - minWidth));
                SetWindowPos(window, nullptr, 0, 0, width, 240, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                const bool legacyAllocates = mode == 0 &&
                    (!surface.contentCache || surface.cacheWidth != width || surface.cacheHeight != contentHeight);
                ok &= CustomPageSurface_RenderCache(window, output, &surface, render, &scene);
                if (legacyAllocates && surface.contentCache) ++allocations[mode];
                GdiFlush();
            }
            elapsedUs[mode] = CustomPageSurface_QpcToUs(CustomPageSurface_QpcNow() - start);
            rebuilds[mode] = surface.cacheRebuilds;
            if (mode)
            {
                ok &= surface.rustPageCache != nullptr && surface.contentCache == nullptr;
                if (surface.rustPageCache) allocations[mode] = halljoy_page_cache_allocations_v1(surface.rustPageCache);
            }
            ok &= scene.renders == frames && surface.scrollY == oldScroll;
            ok &= CustomPageSurface_Present(window, output, &surface, render, &scene, false) &&
                GetPixel(output, minWidth - 1, 4) == scene.marker &&
                GetPixel(output, 16, 4) == scene.marker &&
                GetPixel(output, minWidth - 2, 4) == UiTheme::Color_PanelBg();

            // Height-only viewport changes and scrolling can use the same rendered content.
            SetWindowPos(window, nullptr, 0, 0, minWidth, 272, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            CustomPageSurface_SetScrollY(window, &surface, oldScroll + 2);
            ok &= CustomPageSurface_Present(window, output, &surface, render, &scene, false) &&
                GetPixel(output, 16, 2) == scene.marker && scene.renders == frames;

            scene.marker = RGB(221, 78, 42);
            CustomPageSurface_MarkDirty(window, &surface);
            ok &= CustomPageSurface_Present(window, output, &surface, render, &scene, false) &&
                GetPixel(output, 16, 2) == scene.marker && scene.renders == frames + 1;
            CustomPageSurface_Destroy(&surface);
        }
        g_rustCacheEnabled = previous;
        if (selected && selected != HGDI_ERROR) SelectObject(output, selected);
        if (bitmap) DeleteObject(bitmap);
        if (output) DeleteDC(output);
        DestroyWindow(window);
        ok &= rebuilds[0] == frames && rebuilds[1] == frames &&
            allocations[0] == frames && allocations[1] == 2;
        std::printf("PAGE_CACHE_RESIZE=%s frames=%d legacy_allocations=%u rust_allocations=%u "
            "legacy_redraws=%u rust_redraws=%u legacy_us=%llu rust_us=%llu\n",
            ok ? "PASS" : "FAIL", frames, allocations[0], allocations[1], rebuilds[0], rebuilds[1],
            static_cast<unsigned long long>(elapsedUs[0]), static_cast<unsigned long long>(elapsedUs[1]));
        return ok;
    });
    GdiplusShutdown(token);
    return success;
}
#endif

namespace
{
struct PaintBuffer
{
    HBITMAP bitmap = nullptr;
    int width = 0;
    int height = 0;
    bool inUse = false;
};
// UI thread only. Pages paint one at a time, so one buffer is normally
// enough; a nested paint (a handler forcing another window to paint) takes
// a second one.
PaintBuffer g_paintBuffers[4];

int AcquirePaintBuffer(HDC reference, int width, int height)
{
    for (int i = 0; i < 4; ++i)
    {
        PaintBuffer& b = g_paintBuffers[i];
        if (b.inUse) continue;
        if (!b.bitmap || b.width < width || b.height < height)
        {
            const int w = std::max(width, b.width), h = std::max(height, b.height);
            BITMAPINFO bi{};
            bi.bmiHeader.biSize = sizeof(bi.bmiHeader);
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            void* bits = nullptr;
            HBITMAP next = CreateDIBSection(reference, &bi, DIB_RGB_COLORS, &bits, nullptr, 0);
            if (!next) return -1;
            if (b.bitmap) DeleteObject(b.bitmap);
            b.bitmap = next; b.width = w; b.height = h;
        }
        b.inUse = true;
        return i;
    }
    return -1;
}
}

CustomPagePaintScope::CustomPagePaintScope(HWND hWnd, UINT message, WPARAM wParam)
    : hwnd_(hWnd), printing_(message == WM_PRINTCLIENT)
{
    if (printing_)
    {
        dc_ = reinterpret_cast<HDC>(wParam);
        GetClientRect(hWnd, &ps_.rcPaint);
        ps_.hdc = dc_;
        if (dc_)
        {
            savedDc_ = SaveDC(dc_);
            FillRect(dc_, &ps_.rcPaint, UiTheme::Brush_PanelBg());
        }
        return;
    }
    target_ = BeginPaint(hWnd, &ps_);
    RECT client{};
    GetClientRect(hWnd, &client);
#if defined(HALLJOY_RUST_MAPPING)
    rustBuffer_ = halljoy_ui_compositor_acquire_v1(target_, client.right, client.bottom, &ps_.rcPaint, &dc_);
    if (rustBuffer_) {
        if (halljoy::perf::Enabled()) {
            static thread_local bool traced = false;
            if (!traced) {
                halljoy::perf::Mark("ui.compositor.rust.first_paint");
                traced = true;
            }
        }
        FillRect(dc_, &ps_.rcPaint, UiTheme::Brush_PanelBg());
        return;
    }
#endif
    buffer_ = AcquirePaintBuffer(target_, std::max(1, (int)client.right), std::max(1, (int)client.bottom));
    dc_ = CreateCompatibleDC(target_);
    if (!dc_ || buffer_ < 0)
    {
        // Out of GDI resources: paint directly rather than not at all.
        if (dc_) DeleteDC(dc_);
        if (buffer_ >= 0) g_paintBuffers[buffer_].inUse = false;
        buffer_ = -1;
        dc_ = target_;
        savedDc_ = SaveDC(dc_);
    }
    else
    {
        oldBmp_ = SelectObject(dc_, g_paintBuffers[buffer_].bitmap);
    }
    IntersectClipRect(dc_, ps_.rcPaint.left, ps_.rcPaint.top, ps_.rcPaint.right, ps_.rcPaint.bottom);
    FillRect(dc_, &ps_.rcPaint, UiTheme::Brush_PanelBg());
}

CustomPagePaintScope::~CustomPagePaintScope()
{
    if (printing_)
    {
        if (dc_ && savedDc_) RestoreDC(dc_, savedDc_);
        return;
    }
#if defined(HALLJOY_RUST_MAPPING)
    if (rustBuffer_)
        halljoy_ui_compositor_present_v1(rustBuffer_, target_, &ps_.rcPaint);
    else
#endif
    if (buffer_ >= 0)
    {
        const RECT& dirty = ps_.rcPaint;
        if (dirty.right > dirty.left && dirty.bottom > dirty.top)
            BitBlt(target_, dirty.left, dirty.top, dirty.right - dirty.left, dirty.bottom - dirty.top,
                dc_, dirty.left, dirty.top, SRCCOPY);
        SelectObject(dc_, oldBmp_);
        DeleteDC(dc_);
        g_paintBuffers[buffer_].inUse = false;
    }
    else if (savedDc_)
    {
        RestoreDC(dc_, savedDc_);
    }
    EndPaint(hwnd_, &ps_);
}

void CustomPageSurface_Paint(HWND hWnd, UINT message, WPARAM wParam, CustomPageSurface* surface,
    CustomPageRenderContentFn renderContent, void* user, bool draggingScrollbar,
    CustomPagePaintOverlayFn overlay, void* overlayUser)
{
    CustomPagePaintScope paint(hWnd, message, wParam);
    if (paint.Dc() && surface && renderContent)
    {
        CustomPageSurface_Present(hWnd, paint.Dc(), surface, renderContent, user, draggingScrollbar);
        if (overlay) overlay(hWnd, paint.Dc(), overlayUser);
    }
}

void CustomPage_PrintTree(HWND root, HDC dc)
{
    if (!root || !dc) return;
    const int saved = SaveDC(dc);
    SendMessageW(root, WM_PRINTCLIENT, reinterpret_cast<WPARAM>(dc), PRF_CLIENT | PRF_ERASEBKGND);
    RestoreDC(dc, saved);
    // GW_CHILD is the top of the z-order: draw bottom-up.
    HWND children[256]{};
    int count = 0;
    for (HWND child = GetWindow(root, GW_CHILD); child && count < 256; child = GetWindow(child, GW_HWNDNEXT))
        children[count++] = child;
    for (int i = count - 1; i >= 0; --i)
    {
        HWND child = children[i];
        if (!(GetWindowLongW(child, GWL_STYLE) & WS_VISIBLE)) continue;
        RECT rc{};
        GetWindowRect(child, &rc);
        MapWindowPoints(nullptr, root, reinterpret_cast<POINT*>(&rc), 2);
        RECT client{};
        GetClientRect(child, &client);
        POINT origin{ 0, 0 };
        ClientToScreen(child, &origin);
        ScreenToClient(root, &origin);
        const int childSaved = SaveDC(dc);
        IntersectClipRect(dc, rc.left, rc.top, rc.right, rc.bottom);
        OffsetViewportOrgEx(dc, origin.x, origin.y, nullptr);
        CustomPage_PrintTree(child, dc);
        RestoreDC(dc, childSaved);
        (void)client;
    }
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "test_thread_desktop.h"
namespace
{
COLORREF g_printTestFill[4] = { RGB(0, 0, 255), RGB(0, 255, 0), RGB(255, 0, 0), RGB(255, 255, 0) };
LRESULT CALLBACK PrintTestProc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_PAINT || m == WM_PRINTCLIENT)
    {
        CustomPagePaintScope paint(h, m, w);
        const int kind = (int)GetWindowLongPtrW(h, GWLP_USERDATA);
        RECT rc{}; GetClientRect(h, &rc);
        if (kind == 0) rc = RECT{ 10, 10, 50, 50 }; // the root fills only a square
        HBRUSH brush = CreateSolidBrush(g_printTestFill[kind]);
        FillRect(paint.Dc(), &rc, brush);
        DeleteObject(brush);
        return 0;
    }
    if (m == WM_ERASEBKGND) return 1;
    return DefWindowProcW(h, m, w, l);
}
}
// Snapshots of hidden pages: offsets of nested children, z-order, hidden
// children skipped, and the paint scope's WM_PRINTCLIENT path.
bool CustomPage_TestPrintTree()
{
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyPrintTreeTest", []() -> bool {
        WNDCLASSW wc{}; wc.lpfnWndProc = PrintTestProc; wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"HallJoyPrintTreeTest"; RegisterClassW(&wc);
        auto make = [&](HWND parent, int kind, int x, int y, int w, int h, bool visible) {
            HWND hwnd = CreateWindowW(wc.lpszClassName, L"", (parent ? WS_CHILD : WS_POPUP) | (visible ? WS_VISIBLE : 0),
                x, y, w, h, parent, nullptr, wc.hInstance, nullptr);
            if (hwnd) SetWindowLongPtrW(hwnd, GWLP_USERDATA, kind);
            return hwnd;
        };
        HWND root = make(nullptr, 0, 0, 0, 200, 100, false);       // a hidden page
        HWND child = make(root, 1, 100, 20, 40, 40, true);
        HWND grandchild = make(child, 3, 5, 5, 10, 10, true);
        HWND hidden = make(root, 2, 150, 20, 30, 30, false);
        bool ok = root && child && grandchild && hidden;
        HDC screen = GetDC(nullptr);
        HDC dc = CreateCompatibleDC(screen);
        BITMAPINFO bi{}; bi.bmiHeader.biSize = sizeof(bi.bmiHeader); bi.bmiHeader.biWidth = 200;
        bi.bmiHeader.biHeight = -100; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
        void* bits = nullptr;
        HBITMAP dib = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &bits, nullptr, 0);
        ok &= dc && dib;
        if (ok)
        {
            HGDIOBJ old = SelectObject(dc, dib);
            CustomPage_PrintTree(root, dc);
            GdiFlush();
            auto at = [&](int x, int y) { const auto p = static_cast<const std::uint32_t*>(bits)[y * 200 + x];
                return RGB((p >> 16) & 255, (p >> 8) & 255, p & 255); };
            const COLORREF bg = UiTheme::Color_PanelBg();
            ok &= at(20, 20) == RGB(0, 0, 255);      // root content
            ok &= at(2, 2) == bg;                     // root background from the scope
            ok &= at(120, 50) == RGB(0, 255, 0);     // child at its offset
            ok &= at(108, 28) == RGB(255, 255, 0);   // grandchild inside the child
            ok &= at(160, 30) == bg;                  // hidden child skipped
            ok &= at(145, 30) == bg;                  // nothing outside the children
            SelectObject(dc, old);
        }
        if (dib) DeleteObject(dib);
        if (dc) DeleteDC(dc);
        ReleaseDC(nullptr, screen);
        if (root) DestroyWindow(root);
        return ok;
    });
}
#endif
