// premium_combo_anim.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>

#include "premium_combo_internal.h"
#include "ui_font.h"

using namespace PremiumComboInternal;

// ----------------------------------------------------------------------------
// Internal helpers (not in header)
// ----------------------------------------------------------------------------
static float AnimationFraction(DWORD start, DWORD now, DWORD duration)
{
    return Clamp01((float)(now - start) / std::max<DWORD>(1, duration));
}

ScalarFrame PremiumComboInternal::SampleScalar(DWORD start, DWORD now, DWORD duration, float from, float to)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled())
    {
        ScalarFrame frame{};
        halljoy_combo_scalar_frame_v1(start, now, duration, from, to, &frame);
        return frame;
    }
#endif
    const float t = AnimationFraction(start, now, duration);
    const bool finished = t >= 1.0f - 1e-4f;
    return {finished ? to : from + (to - from) * EaseOutCubic(t), finished};
}

static PopupFrame SamplePopup(State* st, DWORD now)
{
    const bool closing = st->popupAnim == PopupAnimMode::Closing;
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled())
    {
        PopupFrame frame{};
        halljoy_combo_popup_frame_v1(st->popupAnimStartTick, now, st->popupAnimDurationMs,
            st->popupStartRect.top, st->popupTargetRect.top, st->popupFromPosition,
            st->popupAlphaFrom, closing, &frame);
        return frame;
    }
#endif
    const float t = AnimationFraction(st->popupAnimStartTick, now, st->popupAnimDurationMs);
    const float eased = EaseOutCubic(t);
    const float position = closing ? 1.0f - eased : eased;
    const float y = (float)st->popupStartRect.top + ((float)st->popupTargetRect.top - (float)st->popupStartRect.top) * position;
    const float alpha = (float)st->popupAlphaFrom + ((float)st->popupAlphaTo - (float)st->popupAlphaFrom) * eased;
    return {(int)std::lroundf(y), (uint32_t)std::lroundf(alpha), position, t >= 1.0f - 1e-4f};
}

static void ApplyPopupFrame(State* st, const PopupFrame& frame)
{
    if (st->popupShownAlpha != (int)frame.alpha &&
        SetLayeredWindowAttributes(st->hwndPopup, 0, (BYTE)frame.alpha, LWA_ALPHA))
        st->popupShownAlpha = (int)frame.alpha;

    if (!st->popupHasShownY || st->popupShownY != frame.y)
    {
        const RECT& target = st->popupTargetRect;
        if (!SetWindowPos(st->hwndPopup, HWND_TOPMOST, target.left, frame.y,
            target.right - target.left, target.bottom - target.top,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING | SWP_SHOWWINDOW))
            return;
        st->popupHasShownY = true;
        st->popupShownY = frame.y;
    }
    st->popupShownPosition = frame.position;
}

static void StartArrowAnim(State* st, float to, DWORD durMs, DWORD now)
{
    st->arrowAnimRunning = true;
    st->arrowAnimStartTick = now;
    st->arrowAnimDurationMs = std::max<DWORD>(1, durMs);
    st->arrowFrom = Clamp01(st->arrowT);
    st->arrowTo = Clamp01(to);
    EnsureAnimTimer(st);
    if (st->hwnd) InvalidateRect(st->hwnd, nullptr, FALSE);
}

void PremiumComboInternal::EnsureAnimTimer(State* st)
{
    if (!st || !st->hwnd || st->animationTimer.Running()) return;
    st->animationTimer.Start(st->hwnd, PC_TIMER_ANIM, PC_ANIM_TICK_MS);
}

void PremiumComboInternal::StopAnimTimerIfIdle(State* st)
{
    if (!st->animationTimer.Running() || st->popupAnim != PopupAnimMode::None || st->arrowAnimRunning ||
        st->extraIconAnimRunning || st->selAnimRunning)
        return;
    st->animationTimer.Stop();
}

void PremiumComboInternal::PopupStartAnim(State* st, PopupAnimMode mode)
{
    if (!st || !st->hwndPopup || mode == PopupAnimMode::None) return;

    const bool opening = mode == PopupAnimMode::Opening;
    bool useShownFrame = false;
#if defined(HALLJOY_RUST_MAPPING)
    useShownFrame = RustPopupEnabled() && !opening && st->popupAnim != PopupAnimMode::None;
#endif
    if (opening)
    {
        st->popupShownAlpha = -1;
        st->popupHasShownY = false;
    }
    const DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    st->popupAnim = mode;
    st->popupAnimStartTick = now;
    st->popupAnimDurationMs = opening ? PC_POPUP_OPEN_MS : PC_POPUP_CLOSE_MS;
    st->popupAlphaTo = opening ? PC_POPUP_ALPHA_MAX : PC_POPUP_ALPHA_MIN;
    st->popupAlphaFrom = opening ? PC_POPUP_ALPHA_MIN : PC_POPUP_ALPHA_MAX;
    st->popupFromPosition = opening ? 0.0f : 1.0f;
    if (useShownFrame)
    {
        if (st->popupShownAlpha >= 0) st->popupAlphaFrom = (BYTE)st->popupShownAlpha;
        if (st->popupHasShownY) st->popupFromPosition = st->popupShownPosition;
    }
    ApplyPopupFrame(st, SamplePopup(st, now));
    StartArrowAnim(st, opening ? 1.0f : 0.0f, st->popupAnimDurationMs, now);
}

bool PremiumComboInternal::TickPopupAndArrowAnim(State* st, DWORD now)
{
    const bool redrawFace = st->arrowAnimRunning;
    if (redrawFace)
    {
        const auto frame = SampleScalar(st->arrowAnimStartTick, now, st->arrowAnimDurationMs, st->arrowFrom, st->arrowTo);
        st->arrowT = frame.value;
        st->arrowAnimRunning = !frame.finished;
    }
    if (st->popupAnim != PopupAnimMode::None && st->hwndPopup)
    {
        const auto frame = SamplePopup(st, now);
        ApplyPopupFrame(st, frame);
        if (frame.finished)
        {
            const bool closing = st->popupAnim == PopupAnimMode::Closing;
            st->popupAnim = PopupAnimMode::None;
            if (closing)
            {
                const HWND popup = st->hwndPopup;
                st->hwndPopup = nullptr;
                DestroyWindow(popup);
            }
        }
    }
    return redrawFace;
}

// ----------------------------------------------------------------------------
// Open / Close dropdown
// ----------------------------------------------------------------------------
void PremiumComboInternal::OpenDropDown(State* st)
{
    if (!st) return;
    if (st->dropped) return;
    if (!st->enabled) return;

    // If a previous popup is still closing, kill it immediately.
    if (st->hwndPopup && st->popupAnim == PopupAnimMode::Closing)
    {
        DestroyWindow(st->hwndPopup);
        st->hwndPopup = nullptr;
        st->popupAnim = PopupAnimMode::None;
    }

    st->dropped = true;
    st->hotIndex = st->curSel;
    st->wheelRemainder = 0;

    ResetTypeSearch(st);

    // initial scroll: center current selection if possible
    int rows = GetVisibleRows(st);
    int n = (int)st->items.size();
    if (n > 0 && st->curSel >= 0)
    {
        st->scrollTop = st->curSel - rows / 2;
        ClampScroll(st);
        EnsureIndexVisible(st, st->curSel);
    }
    else
    {
        st->scrollTop = 0;
    }

    if (!st->hwnd) return;

    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(st->hwnd, GWLP_HINSTANCE);

    RECT wr{};
    GetWindowRect(st->hwnd, &wr);

    int comboW = wr.right - wr.left;
    int itemH = GetItemHeightPx(st->hwnd, st);

    int popH = rows * itemH + 2; // border
    int popW = std::max(comboW, S(st->hwnd, 140));
    if (HDC dc = GetDC(st->hwnd)) {
        const auto font = SelectObject(dc, UiLocaleFont(GetFont(st), WinUtil_GetDpiForWindowCompat(st->hwnd)));
        const int rowPadding = S(st->hwnd, 22 + (n > rows ? 16 : 0));
        for (int i = 0; i < n; ++i) {
            const auto* caption = st->uiItems[i] ? UiText(st->items[i].c_str()) : st->items[i].c_str();
            RECT measured{};
            DrawTextW(dc, caption, -1, &measured, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            // Editable rows may switch from their action icons to the two confirmation buttons.
            const bool editable = i < static_cast<int>(st->itemBtnMask.size()) && st->itemBtnMask[i] != BTN_NONE;
            popW = std::max(popW, static_cast<int>(measured.right) + rowPadding +
                (editable ? S(st->hwnd, 138) : 0));
        }
        SelectObject(dc, font);
        ReleaseDC(st->hwnd, dc);
    }

    RECT pr{};
    pr.left = wr.left;
    pr.right = pr.left + popW;
    pr.top = wr.bottom;
    pr.bottom = pr.top + popH;

    // open above if needed
    st->popupOpensUp = false;
    HMONITOR mon = MonitorFromRect(&wr, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    if (GetMonitorInfoW(mon, &mi))
    {
        RECT wa = mi.rcWork;
        const int fittedWidth = std::min(popW, static_cast<int>(wa.right - wa.left));
        pr.left = std::clamp(pr.left, wa.left, wa.right - fittedWidth);
        pr.right = pr.left + fittedWidth;
        if (pr.bottom > wa.bottom && (wr.top - popH) >= wa.top)
        {
            st->popupOpensUp = true;
            pr.bottom = wr.top;
            pr.top = pr.bottom - popH;
        }
    }

    ClampPopupToMonitor(pr);

    st->popupTargetRect = pr;

    // start rect: slide by a few pixels
    st->popupStartRect = pr;
    int slide = std::clamp(S(st->hwnd, 8), 4, 14);
    if (st->popupOpensUp) st->popupStartRect.top += slide;
    else                  st->popupStartRect.top -= slide;
    st->popupStartRect.bottom = st->popupStartRect.top + (pr.bottom - pr.top);

    HWND ownerTop = GetAncestor(st->hwnd, GA_ROOT);

    // Create layered popup for alpha animation
    st->hwndPopup = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        PC_POPUP_CLASS,
        L"",
        WS_POPUP,
        pr.left, pr.top, pr.right - pr.left, pr.bottom - pr.top,
        ownerTop, nullptr, hInst, st);

    if (!st->hwndPopup)
    {
        st->dropped = false;
        st->hotIndex = -1;
        st->scrollTop = 0;
        return;
    }

    ShowWindow(st->hwndPopup, SW_SHOWNOACTIVATE);
    UpdateWindow(st->hwndPopup);

    // Capture on combo => robust close on outside click
    SetCapture(st->hwnd);
    st->captureActive = true;

    // Start opening animation (also rotates arrow)
    PopupStartAnim(st, PopupAnimMode::Opening);

    InvalidateRect(st->hwnd, nullptr, FALSE);
    if (st->parent)
        SendMessageW(st->parent, PremiumCombo::MsgDropStateChanged(), TRUE, (LPARAM)st->hwnd);
}

void PremiumComboInternal::CloseDropDown(State* st, bool keepFocusOnCombo)
{
    if (!st) return;

    // close logically immediately
    st->deleteConfirmation = -1;
    st->dropped = false;
    st->scrollDragging = false;
    st->hotIndex = -1;
    st->scrollTop = 0;
    st->wheelRemainder = 0;

    ResetTypeSearch(st);

    if (st->captureActive)
    {
        st->captureActive = false;
        if (st->hwnd && GetCapture() == st->hwnd)
            ReleaseCapture();
    }

    if (st->hwndPopup)
    {
        // Animate closing, destroy in TickPopupAndArrowAnim
        PopupStartAnim(st, PopupAnimMode::Closing);
    }
    else
    {
        // No popup window => ensure arrow ends down
        StartArrowAnim(st, 0.0f, PC_POPUP_CLOSE_MS, static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds()));
    }

    if (st->hwnd)
        InvalidateRect(st->hwnd, nullptr, FALSE);

    if (keepFocusOnCombo && st->hwnd)
        SetFocus(st->hwnd);

    if (st->parent)
        SendMessageW(st->parent, PremiumCombo::MsgDropStateChanged(), FALSE, (LPARAM)st->hwnd);
}
