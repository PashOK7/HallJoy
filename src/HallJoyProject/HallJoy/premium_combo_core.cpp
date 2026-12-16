#include "ui_language_win32.h"
// premium_combo_core.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "premium_combo.h"
#include "premium_combo_internal.h"
#if defined(HALLJOY_RUST_MAPPING)
#include <array>
#include <cstdio>
#include <cstring>
#include "test_thread_desktop.h"
#endif

using namespace PremiumComboInternal;

PremiumCombo::FaceAction PremiumCombo::HandleRetainedFacePress(int& pending, int hit, bool down, bool dropped)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled())
        return static_cast<FaceAction>(halljoy_combo_face_click_v1(&pending, hit, down, dropped));
#endif
    const int pressed = pending;
    pending = 0;
    if (!hit) return FaceAction::None;
    if (down)
    {
        if (dropped) return FaceAction::Close;
        pending = hit;
    }
    else if (pressed == hit && !dropped)
        return FaceAction::Activate;
    return FaceAction::None;
}

// ============================================================================
// Internal: GWLP_USERDATA helpers
// ============================================================================
State* PremiumComboInternal::Get(HWND hWnd)
{
    return (State*)GetWindowLongPtrW(hWnd, GWLP_USERDATA);
}

void PremiumComboInternal::Set(HWND hWnd, State* st)
{
    SetWindowLongPtrW(hWnd, GWLP_USERDATA, (LONG_PTR)st);
}

HFONT PremiumComboInternal::GetFont(State* st)
{
    if (st && st->font) return st->font;
    return (HFONT)GetStockObject(SYSTEM_FONT);
}

void PremiumComboInternal::NotifySelChange(State* st)
{
    if (!st || !st->parent) return;
    SendMessageW(st->parent, WM_COMMAND,
        MAKEWPARAM((UINT)st->controlId, CBN_SELCHANGE),
        (LPARAM)st->hwnd);
}

// ============================================================================
// RegisterOnce
// ============================================================================
void PremiumComboInternal::RegisterOnce(HINSTANCE hInst)
{
    static bool done = false;
    if (done) return;
    done = true;

    {
        WNDCLASSW wc{};
        wc.lpfnWndProc = PremiumComboInternal::ComboProc;
        wc.hInstance = hInst;
        wc.lpszClassName = PC_COMBO_CLASS;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = nullptr;
        RegisterClassW(&wc);
    }

    {
        WNDCLASSW wc{};
        wc.lpfnWndProc = PremiumComboInternal::PopupProc;
        wc.hInstance = hInst;
        wc.lpszClassName = PC_POPUP_CLASS;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = nullptr;
        RegisterClassW(&wc);
    }
}

// ============================================================================
// Extra icon animation (local helpers)
// ============================================================================
static void StartExtraIconAnim(State* st, float to, DWORD durMs)
{
    if (!st || !st->hwnd) return;

    to = Clamp01(to);
    durMs = std::max<DWORD>(1, durMs);

    st->extraIconAnimRunning = true;
    st->extraIconAnimStartTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    st->extraIconAnimDurationMs = durMs;

    st->extraIconFrom = Clamp01(st->extraIconT);
    st->extraIconTo = to;
    st->extraIconT = st->extraIconFrom;

    PremiumComboInternal::EnsureAnimTimer(st);

    InvalidateRect(st->hwnd, nullptr, FALSE);
}

static bool TickExtraIconAnim(State* st, DWORD now)
{
    if (!st->extraIconAnimRunning) return false;

    const auto frame = SampleScalar(st->extraIconAnimStartTick, now, st->extraIconAnimDurationMs,
        st->extraIconFrom, st->extraIconTo);
    st->extraIconT = frame.value;
    if (frame.finished)
    {
        st->extraIconAnimRunning = false;

        // if fully hidden, stop drawing icon
        if (st->extraIconT <= 0.001f)
            st->extraIconDraw = PremiumCombo::ExtraIconKind::None;
        else
            st->extraIconDraw = st->extraIcon;
    }

    return true;
}

// ============================================================================
// Selection change animation (closed combo scroll)
// ============================================================================
static void StartSelAnim(State* st, int fromSel, int toSel)
{
    if (!st || !st->hwnd) return;

    // First ever selection set: snap, no animation (prevents "boot animation")
    if (!st->selAnimInitialized)
    {
        st->selAnimInitialized = true;
        st->selAnimRunning = false;
        st->selAnimFromSel = toSel;
        st->selAnimToSel = toSel;
        st->selAnimDir = 1;
        st->selAnimDistPx = 0.0f;
        return;
    }

    if (fromSel == toSel)
        return;

    st->selAnimRunning = true;
    st->selAnimStartTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    st->selAnimDurationMs = 160; // Slightly longer than toggles for a more premium feel.

    st->selAnimFromSel = fromSel;
    st->selAnimToSel = toSel;

    // Direction: up/down by index (placeholder -1 considered)
    int dir = 1;
    if (fromSel < 0 && toSel >= 0) dir = +1;
    else if (fromSel >= 0 && toSel < 0) dir = -1;
    else if (toSel > fromSel) dir = +1;
    else if (toSel < fromSel) dir = -1;
    st->selAnimDir = dir;

    // Distance in pixels: based on control height (feels like vertical scroll)
    RECT rc{};
    GetClientRect(st->hwnd, &rc);
    int h = rc.bottom - rc.top;
    float dist = (float)std::clamp((int)std::lroundf(h * 0.78f), 12, 40);
    st->selAnimDistPx = dist;

    PremiumComboInternal::EnsureAnimTimer(st);
    InvalidateRect(st->hwnd, nullptr, FALSE);
}

static bool TickSelAnim(State* st, DWORD now)
{
    if (!st->selAnimRunning) return false;
    if (now - st->selAnimStartTick >= std::max<DWORD>(1, st->selAnimDurationMs))
        st->selAnimRunning = false;
    return true;
}

LRESULT CALLBACK PremiumComboInternal::PopupProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    State* st = (State*)GetWindowLongPtrW(hWnd, GWLP_USERDATA);

    switch (msg)
    {
    case WM_NCCREATE:
        return TRUE;

    case WM_CREATE:
    {
        auto* cs = (CREATESTRUCTW*)lParam;
        st = (State*)cs->lpCreateParams;
        SetWindowLongPtrW(hWnd, GWLP_USERDATA, (LONG_PTR)st);
        return 0;
    }

    case WM_ERASEBKGND:
        return 1;

    case WM_PAINT:
    {
        PAINTSTRUCT ps{};
        HDC hdc = BeginPaint(hWnd, &ps);
        PremiumComboInternal::PaintPopup(hWnd, st, hdc);
        EndPaint(hWnd, &ps);
        return 0;
    }

    case WM_LBUTTONUP:
        if (st && st->hwnd && st->dropped)
            return SendMessageW(st->hwnd, msg, wParam, lParam);
        return 0;

    case WM_MOUSEWHEEL:
        // The popup is a separate top-level window, so wheel input under the
        // pointer is delivered here rather than to the combo controller. Keep
        // one scrolling implementation by routing the original message to the
        // controller, which owns hotIndex/scrollTop and invalidation.
        if (st && st->hwnd && st->dropped)
            return SendMessageW(st->hwnd, WM_MOUSEWHEEL, wParam, lParam);
        return 0;

    case WM_NCDESTROY:
        SetWindowLongPtrW(hWnd, GWLP_USERDATA, 0);
        return 0;
    }

    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

// ============================================================================
// Combo window proc
// ============================================================================
LRESULT CALLBACK PremiumComboInternal::ComboProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    State* st = PremiumComboInternal::Get(hWnd);
    if (msg == UiLanguageChangedMessage()) {
        if (st) { PremiumCombo::ShowDropDown(hWnd, false); PremiumCombo::ResetVisualState(hWnd); }
        return 0;
    }


    if (msg == PC_MSG_QUERY_SCROLL_STATE)
    {
        if (!st) return 0;
        const UINT top = (UINT)std::clamp(st->scrollTop, 0, 255);
        const UINT maxTop = (UINT)std::clamp(GetMaxScrollTop(st), 0, 255);
        const UINT selection = (UINT)std::clamp(st->curSel + 1, 0, 65535);
        return (LRESULT)(top | (maxTop << 8) | (selection << 16));
    }

    auto forwardKeyToParent = [&](UINT m, WPARAM wp, LPARAM lp) -> bool
        {
            if (!st || !st->parent) return false;
            PostMessageW(st->parent, m, wp, lp);
            return true;
        };

    switch (msg)
    {
    case WM_NCCREATE:
        return TRUE;

    case WM_CREATE:
    {
        auto* cs = (CREATESTRUCTW*)lParam;
        State* init = (State*)cs->lpCreateParams;

        st = new State();
        st->hwnd = hWnd;
        st->parent = cs->hwndParent;
        st->enabled = (IsWindowEnabled(hWnd) != FALSE);

        // initial arrow: down
        st->arrowT = 0.0f;

        // placeholder default empty
        st->placeholderText.clear();

        // extra icon initial
        st->extraIcon = PremiumCombo::ExtraIconKind::None;
        st->extraIconDraw = PremiumCombo::ExtraIconKind::None;
        st->extraIconAnimRunning = false;
        st->extraIconT = 0.0f;

        if (init)
        {
            st->controlId = init->controlId;
            st->dropMaxVisible = init->dropMaxVisible;
            st->itemHeightPx = init->itemHeightPx;
        }

        PremiumComboInternal::Set(hWnd, st);
        return 0;
    }

    case WM_TIMER:
        if (st && wParam == PC_TIMER_ANIM)
        {
            const DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
            const bool redrawArrow = TickPopupAndArrowAnim(st, now);
            const bool redrawIcon = TickExtraIconAnim(st, now);
            const bool redrawSelection = TickSelAnim(st, now);
            if (redrawArrow || redrawIcon || redrawSelection)
                InvalidateRect(hWnd, nullptr, FALSE);
            StopAnimTimerIfIdle(st);
            return 0;
        }
        break;

    case WM_ENABLE:
        if (st)
        {
            st->enabled = (wParam != 0);

            if (!st->enabled && PremiumComboInternal::IsInlineEditing(st))
                PremiumComboInternal::EndInlineEdit(st, false);

            if (!st->enabled && (st->dropped || st->hwndPopup))
                PremiumComboInternal::CloseDropDown(st, false);

            InvalidateRect(hWnd, nullptr, FALSE);
        }
        return 0;

    case WM_SETFONT:
        if (st)
        {
            st->font = (HFONT)wParam;
            if (lParam) InvalidateRect(hWnd, nullptr, TRUE);
            if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, TRUE);

            if (st->hwndEdit && IsWindow(st->hwndEdit))
                SendMessageW(st->hwndEdit, WM_SETFONT, (WPARAM)PremiumComboInternal::GetFont(st), TRUE);
        }
        return 0;

    case WM_GETFONT:
        return (LRESULT)PremiumComboInternal::GetFont(st);

    case WM_ERASEBKGND:
        return 1;

    case WM_PRINTCLIENT:
        PremiumComboInternal::PaintCombo(hWnd, st, reinterpret_cast<HDC>(wParam));
        return 0;

    case WM_PAINT:
    {
        PAINTSTRUCT ps{};
        HDC hdc = BeginPaint(hWnd, &ps);
        PremiumComboInternal::PaintCombo(hWnd, st, hdc);
        EndPaint(hWnd, &ps);
        return 0;
    }

    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        if (st) PremiumComboInternal::ResetTypeSearch(st);
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;

    case WM_GETDLGCODE:
        return DLGC_WANTARROWS | DLGC_WANTCHARS;

    case WM_MOUSEMOVE:
        if (st)
        {
            PremiumComboInternal::UpdateHoverState(hWnd, st, lParam);
            if (st->dropped)
                PremiumComboInternal::DropdownMouseMove(st);
        }
        return 0;

    case WM_MOUSELEAVE:
        if (st)
        {
            st->hovered = false;
            st->arrowHot = false;
            st->extraIconHot = false;
            st->revertIconHot = false;
            InvalidateRect(hWnd, nullptr, FALSE);
        }
        return 0;

    case WM_LBUTTONDOWN:
        if (!st) break;

        SetFocus(hWnd);
        PremiumComboInternal::ResetTypeSearch(st);

        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            const auto clicked = st->extraIconDraw != PremiumCombo::ExtraIconKind::None &&
                st->extraIconT > 0.001f
                ? PremiumComboInternal::HitTestExtraIconKind(st, pt)
                : PremiumCombo::ExtraIconKind::None;
            if (clicked != PremiumCombo::ExtraIconKind::None)
            {
                if (st->parent)
                {
                    WPARAM wp = MAKEWPARAM((UINT)clicked, (UINT)st->controlId);
                    PostMessageW(st->parent, PremiumCombo::MsgExtraIcon(), wp, (LPARAM)hWnd);
                }
                return 0;
            }
        }

        if (st->dropped)
        {
            POINT point{(short)LOWORD(lParam), (short)HIWORD(lParam)};
            RECT face{};
            GetClientRect(hWnd, &face);
            if (PtInRect(&face, point) && !PremiumComboInternal::IsInlineEditing(st))
                PremiumComboInternal::CloseDropDown(st, true);
            else if (ClientToScreen(hWnd, &point))
                PremiumComboInternal::DropdownClick(st, point);
            return 0;
        }

        PremiumComboInternal::OpenDropDown(st);
        return 0;

    case WM_LBUTTONUP:
        if (st && st->scrollDragging) {
            st->scrollDragging = false;
            PremiumComboInternal::DropdownMouseMove(st);
        }
        return 0;

    case WM_MOUSEWHEEL:
        if (st)
        {
            int delta = GET_WHEEL_DELTA_WPARAM(wParam);
            if (delta == 0) return 0;

            if (!st->dropped)
            {
                forwardKeyToParent(WM_MOUSEWHEEL, wParam, lParam);
                return 0;
            }

            if (st->scrollDragging || PremiumComboInternal::IsInlineEditing(st))
                return 0;

            PremiumComboInternal::ResetTypeSearch(st);
            PremiumComboInternal::ScrollPopupWheel(st, delta);
            return 0;
        }
        return 0;

    case WM_CHAR:
        if (!st) break;

        if (!st->dropped)
        {
            forwardKeyToParent(WM_CHAR, wParam, lParam);
            return 0;
        }

        PremiumComboInternal::TypeSearchApply(st, (wchar_t)wParam, st->dropped);
        return 0;

    case WM_SYSKEYDOWN:
    case WM_KEYDOWN:
        if (!st) break;

        if (PremiumComboInternal::IsInlineEditing(st))
            return 0;

        if (!st->dropped)
        {
            const bool altDown = (msg == WM_SYSKEYDOWN) &&
                (GetKeyState(VK_MENU) & 0x8000) != 0 && wParam == VK_DOWN;
            if (wParam == VK_F4 || altDown || wParam == VK_SPACE || wParam == VK_RETURN)
            {
                PremiumComboInternal::ResetTypeSearch(st);
                PremiumComboInternal::OpenDropDown(st);
                return 0;
            }

            if (wParam == VK_UP || wParam == VK_DOWN)
            {
                const int count = static_cast<int>(st->items.size());
                if (count > 0)
                {
                    int next = st->curSel;
                    if (next < 0)
                        next = (wParam == VK_UP) ? count - 1 : 0;
                    else
                        next = std::clamp(next + (wParam == VK_UP ? -1 : 1), 0, count - 1);
                    if (next != st->curSel)
                    {
                        st->curSel = next;
                        PremiumComboInternal::NotifySelChange(st);
                        InvalidateRect(hWnd, nullptr, FALSE);
                    }
                }
                return 0;
            }

            forwardKeyToParent(msg, wParam, lParam);
            return 0;
        }

        if (wParam == VK_ESCAPE)
        {
            PremiumComboInternal::CloseDropDown(st, true);
            return 0;
        }

        if (wParam == VK_RETURN)
        {
            int n = (int)st->items.size();
            if (st->hotIndex >= 0 && st->hotIndex < n && st->hotIndex != st->curSel)
            {
                st->curSel = st->hotIndex;
                PremiumComboInternal::NotifySelChange(st);
            }
            PremiumComboInternal::CloseDropDown(st, true);
            return 0;
        }

        {
            int n = (int)st->items.size();
            if (n > 0)
            {
                switch (wParam)
                {
                case VK_UP:    PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::MoveHot(st, -1); return 0;
                case VK_DOWN:  PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::MoveHot(st, +1); return 0;
                case VK_PRIOR: PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::PageHot(st, -1); return 0;
                case VK_NEXT:  PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::PageHot(st, +1); return 0;
                case VK_HOME:  PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::HotToEdge(st, false); return 0;
                case VK_END:   PremiumComboInternal::ResetTypeSearch(st); PremiumComboInternal::HotToEdge(st, true);  return 0;
                }
            }
        }

        return 0;

    case WM_CAPTURECHANGED:
        if (st && st->dropped)
        {
            if (PremiumComboInternal::IsInlineEditing(st))
                return 0;

            PremiumComboInternal::CloseDropDown(st, false);
            return 0;
        }
        return 0;

    case WM_CANCELMODE:
        if (st && st->dropped)
        {
            if (PremiumComboInternal::IsInlineEditing(st))
                return 0;

            PremiumComboInternal::CloseDropDown(st, false);
            return 0;
        }
        return 0;

    case WM_NCDESTROY:
        if (st)
        {
            if (PremiumComboInternal::IsInlineEditing(st))
                PremiumComboInternal::EndInlineEdit(st, false);

            if (st->hwndPopup)
            {
                DestroyWindow(st->hwndPopup);
                st->hwndPopup = nullptr;
            }

            st->animationTimer.Stop();

            delete st;
            PremiumComboInternal::Set(hWnd, nullptr);
        }
        return 0;
    }

    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

// ============================================================================
// Public API implementation
// ============================================================================
namespace PremiumCombo
{
    HWND Create(HWND parent, HINSTANCE hInst, int x, int y, int w, int h, int controlId, DWORD style)
    {
        PremiumComboInternal::RegisterOnce(hInst);

        if (style == 0)
            style = WS_CHILD | WS_VISIBLE | WS_TABSTOP;

        PremiumComboInternal::State init{};
        init.controlId = controlId;

        return CreateWindowW(
            PremiumComboInternal::PC_COMBO_CLASS,
            L"",
            style,
            x, y, w, h,
            parent, (HMENU)(INT_PTR)controlId, hInst, &init);
    }

    void SetFont(HWND hCombo, HFONT hFont, bool redraw)
    {
        if (!hCombo) return;
        SendMessageW(hCombo, WM_SETFONT, (WPARAM)hFont, (LPARAM)(redraw ? TRUE : FALSE));
    }

    void Clear(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (PremiumComboInternal::IsInlineEditing(st))
            PremiumComboInternal::EndInlineEdit(st, false);

        st->items.clear();
        st->uiItems.clear();
        st->deleteConfirmation = -1;
        st->itemBtnMask.clear();
        st->curSel = -1;
        st->hotIndex = -1;
        st->scrollTop = 0;

        st->committedText.clear();
        st->committedIndex = -1;
        st->committedKind = ItemButtonKind::None;

        PremiumComboInternal::ResetTypeSearch(st);

        if (st->dropped)
            PremiumComboInternal::CloseDropDown(st, false);

        st->selAnimInitialized = false;
        st->selAnimRunning = false;
        st->selAnimStartTick = 0;
        st->selAnimDurationMs = 160;
        st->selAnimFromSel = -1;
        st->selAnimToSel = -1;
        st->selAnimDir = 1;
        st->selAnimDistPx = 0.0f;

        InvalidateRect(hCombo, nullptr, FALSE);
    }

    int AddString(HWND hCombo, const wchar_t* text)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return -1;

        st->items.emplace_back(text ? text : L"");
        st->uiItems.push_back(false);
        st->itemBtnMask.push_back(PremiumComboInternal::BTN_NONE);

        int idx = (int)st->items.size() - 1;

        // Keep legacy behavior: first added item auto-selects if there was none.
        if (st->curSel < 0)
            st->curSel = 0;

        InvalidateRect(hCombo, nullptr, FALSE);
        if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, FALSE);
        return idx;
    }

    int AddUiString(HWND hCombo, const wchar_t* english)
    {
        const int index = AddString(hCombo, english);
        if (index >= 0) PremiumComboInternal::Get(hCombo)->uiItems[index] = true;
        return index;
    }

    int GetCount(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return 0;
        return (int)st->items.size();
    }

    int GetCurSel(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return -1;
        return st->curSel;
    }

    void SetCurSel(HWND hCombo, int idx, bool notify)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (PremiumComboInternal::IsInlineEditing(st))
            PremiumComboInternal::EndInlineEdit(st, true);

        int oldSel = st->curSel;

        if (st->items.empty())
        {
            st->curSel = -1;
        }
        else
        {
            // allow idx == -1 as "no selection"
            if (idx < 0)
            {
                st->curSel = -1;
            }
            else
            {
                idx = std::clamp(idx, 0, (int)st->items.size() - 1);
                st->curSel = idx;
            }
        }

        // Start closed-state scroll animation (only makes sense when combo is closed)
        if (!st->dropped)
            StartSelAnim(st, oldSel, st->curSel);

        if (notify)
            PremiumComboInternal::NotifySelChange(st);

        InvalidateRect(hCombo, nullptr, FALSE);
        if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, FALSE);
    }

    void SetPlaceholderText(HWND hCombo, const wchar_t* text)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        st->placeholderText = (text ? text : L"");

        // only affects closed rendering
        InvalidateRect(hCombo, nullptr, FALSE);
    }

    int GetLBText(HWND hCombo, int idx, wchar_t* out, int outCch)
    {
        if (!out || outCch <= 0) return 0;
        out[0] = 0;

        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return 0;

        if (idx < 0 || idx >= (int)st->items.size()) return 0;

        const std::wstring& s = st->items[idx];
        wcsncpy_s(out, outCch, s.c_str(), _TRUNCATE);
        return (int)wcslen(out);
    }

    int GetLBTextLen(HWND hCombo, int idx)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return -1;

        if (idx < 0 || idx >= (int)st->items.size()) return -1;
        return (int)st->items[idx].size();
    }

    void SetDropMaxVisible(HWND hCombo, int count)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;
        st->dropMaxVisible = std::clamp(count, 1, 40);
    }

    void SetItemHeightPx(HWND hCombo, int itemHeightPx)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;
        st->itemHeightPx = std::max(0, itemHeightPx);
    }

    void ShowDropDown(HWND hCombo, bool show)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (show)
        {
            if (!st->dropped) PremiumComboInternal::OpenDropDown(st);
        }
        else
        {
            if (st->dropped) PremiumComboInternal::CloseDropDown(st, true);
        }
    }

    bool GetDroppedState(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return false;
        return st->dropped;
    }

    void SetEnabled(HWND hCombo, bool enabled)
    {
        if (!hCombo) return;
        EnableWindow(hCombo, enabled ? TRUE : FALSE);
    }

    void Invalidate(HWND hCombo)
    {
        if (!hCombo) return;
        InvalidateRect(hCombo, nullptr, FALSE);
    }

    void SetExtraIcon(HWND hCombo, ExtraIconKind kind)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (st->extraIcon == kind && !st->extraIconAnimRunning)
            return;

        PremiumCombo::ExtraIconKind old = st->extraIcon;
        st->extraIcon = kind;

        if (kind == ExtraIconKind::None)
        {
            // hide (keep drawing old icon during fade-out)
            st->extraIconDraw = old;
            StartExtraIconAnim(st, 0.0f, PC_EXTRAICON_HIDE_MS);
        }
        else
        {
            // show (switch draw icon immediately)
            st->extraIconDraw = kind;
            StartExtraIconAnim(st, 1.0f, PC_EXTRAICON_SHOW_MS);
        }

        InvalidateRect(hCombo, nullptr, FALSE);
    }

    void SetDeleteConfirmation(HWND hCombo, int idx)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;
        st->deleteConfirmation = idx >= 0 && idx < (int)st->itemBtnMask.size() &&
            PremiumComboInternal::MaskHas(st->itemBtnMask[idx], ItemButtonKind::Delete) ? idx : -1;
        st->hotBtnIndex = -1; st->hotBtnKind = ItemButtonKind::None;
        if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, FALSE);
    }

    int GetDeleteConfirmation(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        return st ? st->deleteConfirmation : -1;
    }

    void SetItemButtonKind(HWND hCombo, int idx, ItemButtonKind kind)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (kind == ItemButtonKind::None) return;
        if (idx < 0 || idx >= (int)st->items.size()) return;

        if ((int)st->itemBtnMask.size() != (int)st->items.size())
            st->itemBtnMask.resize(st->items.size(), PremiumComboInternal::BTN_NONE);

        st->itemBtnMask[idx] |= PremiumComboInternal::KindToMask(kind);

        if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, FALSE);
    }

    void ResetVisualState(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return;

        if (PremiumComboInternal::IsInlineEditing(st))
            PremiumComboInternal::EndInlineEdit(st, false);

        st->hotIndex = -1;
        st->scrollTop = 0;
        st->hovered = false;
        st->arrowHot = false;
        st->extraIconHot = false;
        st->revertIconHot = false;
        st->hotBtnIndex = -1;
        st->hotBtnKind = ItemButtonKind::None;

        st->committedText.clear();
        st->committedIndex = -1;
        st->committedKind = ItemButtonKind::None;

        PremiumComboInternal::ResetTypeSearch(st);

        st->arrowAnimRunning = false;
        st->arrowT = 0.0f;

        // reset extra icon animation state
        st->extraIconAnimRunning = false;
        st->extraIconT = (st->extraIcon != ExtraIconKind::None) ? 1.0f : 0.0f;
        st->extraIconDraw = st->extraIcon;

        InvalidateRect(hCombo, nullptr, FALSE);
        if (st->hwndPopup) InvalidateRect(st->hwndPopup, nullptr, FALSE);
    }

    bool IsEditingItem(HWND hCombo)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        return PremiumComboInternal::IsInlineEditing(st);
    }

    bool BeginInlineEdit(HWND hCombo, int idx, bool openDropDownIfNeeded)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return false;
        if (!st->enabled) return false;

        if (idx < 0 || idx >= (int)st->items.size())
            return false;

        if (!st->dropped || !st->hwndPopup)
        {
            if (!openDropDownIfNeeded) return false;
            PremiumComboInternal::OpenDropDown(st);
        }

        if (!st->dropped || !st->hwndPopup)
            return false;

        PremiumComboInternal::BeginInlineEdit(st, idx);
        return PremiumComboInternal::IsInlineEditing(st);
    }

    bool BeginInlineEditSelected(HWND hCombo, bool openDropDownIfNeeded)
    {
        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return false;

        int idx = st->curSel;
        if (idx < 0) idx = 0;
        if (idx < 0 || idx >= (int)st->items.size())
            return false;

        return BeginInlineEdit(hCombo, idx, openDropDownIfNeeded);
    }

    int ConsumeCommittedText(HWND hCombo, wchar_t* out, int outCch)
    {
        if (!out || outCch <= 0) return 0;
        out[0] = 0;

        auto* st = PremiumComboInternal::Get(hCombo);
        if (!st) return 0;

        if (st->committedText.empty())
            return 0;

        wcsncpy_s(out, outCch, st->committedText.c_str(), _TRUNCATE);
        int n = (int)wcslen(out);

        st->committedText.clear();
        st->committedIndex = -1;
        st->committedKind = ItemButtonKind::None;

        return n;
    }
}

#if defined(HALLJOY_RUST_MAPPING)
bool PremiumCombo_TestRustPopup()
{
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyCombo", [] {
        struct RestoreMode {
            bool previous = RustPopupEnabled();
            ~RestoreMode() { PremiumCombo_EnableRustPopup(previous); }
        } restoreMode;
        constexpr int width = 228, height = 98;
        HINSTANCE module = GetModuleHandleW(nullptr);
        const HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE,
            0, 0, 300, 240, nullptr, nullptr, module, nullptr);
        if (!parent) return false;
        const HWND combo = PremiumCombo::Create(parent, module, 10, 10, width, 24, 132);
        if (!combo) { DestroyWindow(parent); return false; }
        auto* st = Get(combo);
        if (!st) { DestroyWindow(parent); return false; }

        HDC dc = CreateCompatibleDC(nullptr);
        BITMAPINFO dib{};
        dib.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB};
        void* bits = nullptr;
        HBITMAP image = CreateDIBSection(dc, &dib, DIB_RGB_COLORS, &bits, nullptr, 0);
        const HGDIOBJ original = image && dc ? SelectObject(dc, image) : nullptr;
        std::array<uint32_t, width * height> reference{};
        bool ok = dc && bits && original && original != HGDI_ERROR;

        PremiumCombo::SetDropMaxVisible(combo, 4);
        PremiumCombo::SetItemHeightPx(combo, 24);
        for (int i = 0; i < 17; ++i)
        {
            const auto name = L"Test option " + std::to_wstring(i);
            PremiumCombo::AddString(combo, name.c_str());
        }
        PremiumCombo::SetItemButtonKind(combo, 0, PremiumCombo::ItemButtonKind::Rename);
        PremiumCombo::SetItemButtonKind(combo, 0, PremiumCombo::ItemButtonKind::Delete);
        PremiumCombo::SetItemButtonKind(combo, 1, PremiumCombo::ItemButtonKind::Delete);

        int legacyWheelTop = 0;
        RECT legacyEdit{};
        for (const bool rust : {false, true})
        {
            if (!ok) break;
            PremiumCombo_EnableRustPopup(rust);
            PremiumCombo::SetCurSel(combo, 1, false);
            SendMessageW(combo, WM_KEYDOWN, VK_F4, 0);
            if (!st->dropped || !st->hwndPopup) { ok = false; break; }
            SetWindowPos(st->hwndPopup, nullptr, 0, 0, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            PremiumCombo::SetDeleteConfirmation(combo, 1);
            // A stable popup frame with ordinary actions, a confirmation row and a scrollbar.
            PaintPopup(st->hwndPopup, st, dc);
            GdiFlush();
            if (rust) {
                // GDI's two-pixel diagonal pen overhangs its nominal square.
                // Keep exact comparisons everywhere else, including confirmation controls.
                RECT actions[] = { GetPopupItemButtonRect(st, 0, PremiumCombo::ItemButtonKind::Rename),
                                   GetPopupItemButtonRect(st, 0, PremiumCombo::ItemButtonKind::Delete) };
                for (auto& action : actions) InflateRect(&action, 2, 2);
                const auto* actual = static_cast<const uint32_t*>(bits);
                int ink[2]{}, baseline[2]{}, error[2]{};
                for (int y = 0; y < height; ++y) for (int x = 0; x < width; ++x) {
                    const int i = y * width + x;
                    const int slot = PtInRect(&actions[0], {x, y}) ? 0 : PtInRect(&actions[1], {x, y}) ? 1 : -1;
                    if (slot < 0) { ok &= actual[i] == reference[i]; continue; }
                    const int a = GetRValue(actual[i]), b = GetRValue(reference[i]);
                    ink[slot] += a > 80;
                    baseline[slot] += b > 80;
                    error[slot] += std::abs(a - b);
                }
                for (int slot : {0, 1}) {
                    ok &= baseline[slot] > 0 && ink[slot] * 2 >= baseline[slot] &&
                        ink[slot] <= baseline[slot] * 2 && error[slot] < baseline[slot] * 160;
                }
            }
            else std::memcpy(reference.data(), bits, sizeof(reference));
            ok &= static_cast<const uint32_t*>(bits)[0] != static_cast<const uint32_t*>(bits)[20 * width + 15];
            const RECT edit = GetPopupItemTextRect(st, 0);
            ok &= !IsRectEmpty(&edit);
            if (rust) ok &= EqualRect(&edit, &legacyEdit) != FALSE;
            else legacyEdit = edit;
            if (!ok) std::printf("COMBO_POPUP_FRAME=FAIL rust=%d\n", rust);

            const auto screen = [&](POINT p) { ClientToScreen(st->hwndPopup, &p); return p; };
            for (const auto kind : {PremiumCombo::ItemButtonKind::Rename, PremiumCombo::ItemButtonKind::Delete,
                PremiumCombo::ItemButtonKind::ConfirmDelete, PremiumCombo::ItemButtonKind::CancelDelete})
            {
                const int index = (kind == PremiumCombo::ItemButtonKind::Delete ||
                    kind == PremiumCombo::ItemButtonKind::Rename) ? 0 : 1;
                const RECT rect = GetPopupItemButtonRect(st, index, kind);
                const POINT center = screen({(rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2});
                int hitIndex = -1;
                PremiumCombo::ItemButtonKind hitKind{};
                bool inside = false;
                ok &= rect.right > rect.left && rect.bottom > rect.top &&
                    HitTestPopupItemButtonFromScreen(st, center, hitIndex, hitKind, inside) &&
                    inside && hitKind == kind && hitIndex == index;
            }
            if (rust)
            {
                bool inside = false;
                ok &= HitTestPopupIndexFromScreen(st, screen({20, height - 1}), inside) == -1 && inside;
            }

            // Input must travel through the actual top-level popup message route.
            for (const int delta : {-26, -45, -49, -240})
                SendMessageW(st->hwndPopup, WM_MOUSEWHEEL, MAKEWPARAM(0, delta), 0);
            ok &= st->curSel == 1 && st->hotIndex == 1 && st->wheelRemainder == 0;
            if (rust) ok &= st->scrollTop == legacyWheelTop;
            else legacyWheelTop = st->scrollTop;

            ScrollGeometry scroll{};
            ok &= GetScrollGeometry(st, scroll);
            ok &= ScrollMouseDown(st, screen({scroll.thumb.left, scroll.thumb.top + 1})) && st->scrollDragging;
            ScrollMouseMove(st, screen({0, height + 200}));
            ok &= st->scrollTop == GetMaxScrollTop(st) && st->curSel == 1;
            ScrollMouseMove(st, screen({0, -200}));
            ok &= st->scrollTop == 0;
            SendMessageW(st->hwndPopup, WM_LBUTTONUP, 0, 0);
            ok &= !st->scrollDragging && st->dropped;
            ok &= ScrollMouseDown(st, screen({scroll.track.left, height - 2})) && st->scrollTop == 4;

            SendMessageW(combo, WM_KEYDOWN, VK_END, 0);
            ok &= st->curSel == 1 && st->hotIndex == 16 && st->scrollTop == 13;
            SendMessageW(combo, WM_KEYDOWN, VK_HOME, 0);
            SendMessageW(combo, WM_KEYDOWN, VK_NEXT, 0);
            ok &= st->curSel == 1 && st->hotIndex == 4 && st->scrollTop == 1;
            SendMessageW(combo, WM_KEYDOWN, VK_ESCAPE, 0);
            ok &= !st->dropped && st->curSel == 1;

            SendMessageW(combo, WM_KEYDOWN, VK_F4, 0);
            SendMessageW(combo, WM_KEYDOWN, VK_DOWN, 0);
            SendMessageW(combo, WM_KEYDOWN, VK_RETURN, 0);
            ok &= !st->dropped && PremiumCombo::GetCurSel(combo) == 2;
            PremiumCombo::SetDropMaxVisible(combo, 40);
            SendMessageW(combo, WM_KEYDOWN, VK_F4, 0);
            if (!st->dropped || !st->hwndPopup) { ok = false; break; }
            SendMessageW(st->hwndPopup, WM_MOUSEWHEEL, MAKEWPARAM(0, -240), 0);
            ok &= st->scrollTop == 0 && st->curSel == 2 && st->hotIndex == 2;
            SendMessageW(combo, WM_CANCELMODE, 0, 0);
            ok &= !st->dropped && GetCapture() != combo;
            PremiumCombo::SetDropMaxVisible(combo, 4);
        }

        if (ok)
        {
            SendMessageW(combo, WM_KEYDOWN, VK_F4, 0);
            const HWND popup = st->hwndPopup;
            RECT shown{}, afterClose{};
            BYTE shownAlpha = 0, afterAlpha = 0;
            DWORD flags = 0;
            if (popup)
            {
                TickPopupAndArrowAnim(st, st->popupAnimStartTick + 26);
                ok &= GetWindowRect(popup, &shown) != FALSE;
                ok &= GetLayeredWindowAttributes(popup, nullptr, &shownAlpha, &flags) != FALSE &&
                    (flags & LWA_ALPHA) && shownAlpha > 0 && shownAlpha < 255;
                const float arrow = st->arrowT;
                SendMessageW(combo, WM_KEYDOWN, VK_ESCAPE, 0);
                ok &= !st->dropped && st->popupAnim == PopupAnimMode::Closing && st->hwndPopup == popup;
                ok &= GetWindowRect(popup, &afterClose) != FALSE && afterClose.top == shown.top;
                ok &= GetLayeredWindowAttributes(popup, nullptr, &afterAlpha, &flags) != FALSE &&
                    afterAlpha == shownAlpha && st->arrowT == arrow;
                TickPopupAndArrowAnim(st, st->popupAnimStartTick + PC_POPUP_CLOSE_MS);
                ok &= !st->hwndPopup && !IsWindow(popup) && st->popupAnim == PopupAnimMode::None;
            }
            else ok = false;

            // When the popup is stable, no animation timer should remain.
            SendMessageW(combo, WM_KEYDOWN, VK_F4, 0);
            if (st->hwndPopup)
            {
                st->popupAnimStartTick -= PC_POPUP_OPEN_MS;
                st->arrowAnimStartTick -= PC_POPUP_OPEN_MS;
                st->selAnimStartTick -= st->selAnimDurationMs;
                SendMessageW(combo, WM_TIMER, PC_TIMER_ANIM, 0);
                ok &= st->dropped && st->popupAnim == PopupAnimMode::None && !st->animationTimer.Running();
            }
            else ok = false;
            SendMessageW(combo, WM_CANCELMODE, 0, 0);
        }

        if (original && original != HGDI_ERROR) SelectObject(dc, original);
        if (image) DeleteObject(image);
        if (dc) DeleteDC(dc);
        DestroyWindow(parent);
        std::printf("COMBO_POPUP=%s\n", ok ? "PASS" : "FAIL");
        return ok;
    });
}
#endif
