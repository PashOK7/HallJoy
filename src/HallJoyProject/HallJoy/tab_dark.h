#pragma once
#ifndef _WIN32_IE
#define _WIN32_IE 0x0600
#endif

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commctrl.h>
#include <windowsx.h>
#include <algorithm>
#include <array>

#include "ui_theme.h"
#include "ui_paint_audit.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_profile_strip.h"
#include "halljoy_tab_strip.h"
#include "win_util.h"
#include "halljoy_ui_compositor.h"
#include "ui_font.h"
#endif

// Dark painter for WC_TABCONTROL on Win10.
// Key properties:
//  - NEVER paints inside the page rect (TabCtrl_AdjustRect(FALSE)) -> prevents wiping pages.
//  - Posts a custom "selection changed" message to parent as a reliable fallback.

namespace TabDark
{
#if defined(HALLJOY_RUST_MAPPING)
    // The native control still stores labels and selection. Its multiline
    // style omits the native scrolling arrows.
    inline constexpr DWORD LayoutStyle = TCS_MULTILINE | TCS_RAGGEDRIGHT;

    struct Layout
    {
        static constexpr int Capacity = 16;
        std::array<int, Capacity> widths{};
        std::array<RECT, Capacity> tabs{};
        int count = 0;
        int rows = 0;
        int rowHeight = 0;
        UINT dpi = 96;
        int width = -1;
        bool metricsDirty = true;
        bool reserveProfile = false;

        int Px(int units) const { return MulDiv(units, dpi, 96); }

        void Measure(HWND tab)
        {
            dpi = WinUtil_GetDpiForWindowCompat(tab);
            count = std::clamp(static_cast<int>(TabCtrl_GetItemCount(tab)), 0, Capacity);
            HDC dc = GetDC(tab);
            HFONT font = reinterpret_cast<HFONT>(SendMessageW(tab, WM_GETFONT, 0, 0));
            if (!font) font = static_cast<HFONT>(GetStockObject(SYSTEM_FONT));
            HGDIOBJ original = dc ? SelectObject(dc, font) : nullptr;
            TEXTMETRICW metrics{};
            if (dc) GetTextMetricsW(dc, &metrics);
            rowHeight = std::max(Px(24), static_cast<int>(metrics.tmHeight) + Px(8));
            for (int i = 0; i < count; ++i)
            {
                wchar_t title[128]{};
                TCITEMW item{TCIF_TEXT};
                item.pszText = title;
                item.cchTextMax = static_cast<int>(_countof(title));
                TabCtrl_GetItem(tab, i, &item);
                const int length = lstrlenW(title);
                SIZE text{length * Px(8), 0};
                if (dc) GetTextExtentPoint32W(dc, title, length, &text);
                widths[i] = text.cx + Px(12);
            }
            if (original) SelectObject(dc, original);
            if (dc) ReleaseDC(tab, dc);
        }

        void Update(HWND tab)
        {
            if (width >= 0 && !metricsDirty) return;
            if (metricsDirty)
            {
                Measure(tab);
                metricsDirty = false;
            }
            RECT client{};
            GetClientRect(tab, &client);
            width = client.right;
            rows = halljoy_tabs_layout_v1(
                width, rowHeight, dpi, reserveProfile, widths.data(), tabs.data(), count);
        }

        int Hit(POINT point) const
        {
            for (int i = 0; i < count; ++i)
                if (PtInRect(&tabs[i], point)) return i;
            return -1;
        }

        void Adjust(RECT& rect, bool larger) const
        {
            const LONG sign = larger ? -1 : 1;
            const LONG frame = Px(4) * sign;
            const LONG header = (rows ? tabs[count - 1].bottom : Px(4)) * sign;
            rect.left += frame;
            rect.top += header;
            rect.right -= frame;
            rect.bottom -= frame;
        }
    };
#else
    inline constexpr DWORD LayoutStyle = 0;
#endif
    inline UINT MsgSelChanged()
    {
        static UINT msg = RegisterWindowMessageW(L"TabDark_SelChanged");
        return msg;
    }

    // Tab transition camera position in tab units (2.5 = halfway between tabs
    // 2 and 3), or negative when no transition runs. The selection highlight
    // and underline follow it; at rest they sit on the selected tab.
    inline float (*IndicatorSource)() = nullptr;

    inline COLORREF Blend(COLORREF a, COLORREF b, float t)
    {
        t = t < 0.f ? 0.f : (t > 1.f ? 1.f : t);
        auto mix = [t](int x, int y) { return (int)(x + (y - x) * t + 0.5f); };
        return RGB(mix(GetRValue(a), GetRValue(b)), mix(GetGValue(a), GetGValue(b)), mix(GetBValue(a), GetBValue(b)));
    }

    static HPEN PenBorder()
    {
        static HPEN p = CreatePen(PS_SOLID, 1, UiTheme::Color_Border());
        return p;
    }

    static HPEN PenAccent()
    {
        static HPEN p = CreatePen(PS_SOLID, 2, UiTheme::Color_Accent());
        return p;
    }

    static void FillSafe(HDC hdc, const RECT& rc, HBRUSH br)
    {
        if (rc.right <= rc.left || rc.bottom <= rc.top) return;
        FillRect(hdc, &rc, br);
    }

    static void PaintTabControl(HWND hTab, HDC hdc)
    {
        RECT rcClient{};
        GetClientRect(hTab, &rcClient);

        // Page area (where child pages are located)
        RECT rcPage = rcClient;
        TabCtrl_AdjustRect(hTab, FALSE, &rcPage);

        // Paint ONLY around the page rect, never inside it (prevents wiping pages)
        RECT rcHeader = rcClient;
        rcHeader.bottom = rcPage.top;
        FillSafe(hdc, rcHeader, UiTheme::Brush_PanelBg());

        RECT rcLeft = { rcClient.left, rcPage.top, rcPage.left, rcPage.bottom };
        RECT rcRight = { rcPage.right, rcPage.top, rcClient.right, rcPage.bottom };
        RECT rcBottom = { rcClient.left, rcPage.bottom, rcClient.right, rcClient.bottom };

        FillSafe(hdc, rcLeft, UiTheme::Brush_PanelBg());
        FillSafe(hdc, rcRight, UiTheme::Brush_PanelBg());
        FillSafe(hdc, rcBottom, UiTheme::Brush_PanelBg());

        HFONT f = (HFONT)SendMessageW(hTab, WM_GETFONT, 0, 0);
        if (!f) f = (HFONT)GetStockObject(SYSTEM_FONT);
        HGDIOBJ oldFont = SelectObject(hdc, f);

        SetBkMode(hdc, TRANSPARENT);

        int curSel = TabCtrl_GetCurSel(hTab);
        int count = TabCtrl_GetItemCount(hTab);

        // Highlight position: the camera while a transition runs, else the selection.
        float pos = IndicatorSource ? IndicatorSource() : -1.f;
        if (pos < 0.f) pos = (float)(curSel < 0 ? 0 : curSel);
        if (count > 0 && pos > (float)(count - 1)) pos = (float)(count - 1);
        const int a = count > 0 ? (int)pos : 0;
        const int b = a + 1 < count ? a + 1 : a;
        const float frac = pos - (float)a;
        RECT ra{}, rb{}, pill{};
        const bool havePill = count > 0 && curSel >= 0 &&
            TabCtrl_GetItemRect(hTab, a, &ra) && TabCtrl_GetItemRect(hTab, b, &rb);
        if (havePill)
        {
            auto lerp = [frac](LONG x, LONG y) { return (LONG)(x + (y - x) * frac + (x <= y ? 0.5f : -0.5f)); };
            pill = ra.top != rb.top ? (frac < 0.5f ? ra : rb) : RECT{
                lerp(ra.left, rb.left), lerp(ra.top, rb.top), lerp(ra.right, rb.right), lerp(ra.bottom, rb.bottom)
            };
        }

        for (int i = 0; i < count; ++i)
        {
            RECT rci{};
            if (TabCtrl_GetItemRect(hTab, i, &rci)) FillRect(hdc, &rci, UiTheme::Brush_PanelBg());
        }
        if (havePill) FillRect(hdc, &pill, UiTheme::Brush_ControlBg());

        for (int i = 0; i < count; ++i)
        {
            RECT rci{};
            if (!TabCtrl_GetItemRect(hTab, i, &rci))
                continue;

            // border
            HGDIOBJ oldPen = SelectObject(hdc, PenBorder());
            HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            Rectangle(hdc, rci.left, rci.top, rci.right, rci.bottom);
            SelectObject(hdc, oldBrush);
            SelectObject(hdc, oldPen);

            // text: full colour under the highlight, muted elsewhere
            wchar_t text[128]{};
            TCITEMW it{};
            it.mask = TCIF_TEXT;
            it.pszText = text;
            it.cchTextMax = (int)(sizeof(text) / sizeof(text[0]));
            TabCtrl_GetItem(hTab, i, &it);

            const float distance = (float)i > pos ? (float)i - pos : pos - (float)i;
            SetTextColor(hdc, Blend(UiTheme::Color_TextMuted(), UiTheme::Color_Text(), 1.f - distance));
            DrawTextW(hdc, text, -1, &rci, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        }

        // accent underline
        if (havePill)
        {
            HGDIOBJ oldPen2 = SelectObject(hdc, PenAccent());
            MoveToEx(hdc, pill.left + 2, pill.bottom - 2, nullptr);
            LineTo(hdc, pill.right - 2, pill.bottom - 2);
            SelectObject(hdc, oldPen2);
        }

        // border around page
        {
            HGDIOBJ oldPen = SelectObject(hdc, PenBorder());
            HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            Rectangle(hdc, rcPage.left, rcPage.top, rcPage.right, rcPage.bottom);
            SelectObject(hdc, oldBrush);
            SelectObject(hdc, oldPen);
        }

        SelectObject(hdc, oldFont);
    }

    static void PaintTabControlBuffered(HWND hTab, HDC target)
    {
        RECT rc{};
        GetClientRect(hTab, &rc);
        const int width = rc.right - rc.left;
        const int height = rc.bottom - rc.top;
        if (width <= 0 || height <= 0)
            return;

        HDC memDC = CreateCompatibleDC(target);
        HBITMAP bitmap = memDC ? CreateCompatibleBitmap(target, width, height) : nullptr;
        if (!memDC || !bitmap)
        {
            if (bitmap) DeleteObject(bitmap);
            if (memDC) DeleteDC(memDC);
            PaintTabControl(hTab, target);
            return;
        }

        HGDIOBJ oldBitmap = SelectObject(memDC, bitmap);
        PaintTabControl(hTab, memDC);
        BitBlt(target, 0, 0, width, height, memDC, 0, 0, SRCCOPY);
        SelectObject(memDC, oldBitmap);
        DeleteObject(bitmap);
        DeleteDC(memDC);
    }

#if defined(HALLJOY_RUST_MAPPING)
    static bool PaintTabControlRust(HWND tab, HDC target, const RECT& damage)
    {
        if (IsRectEmpty(&damage)) return true;
        HallJoyTabStripFrame frame{};
        HallJoyTabStripItem items[16]{};
        const int count = TabCtrl_GetItemCount(tab);
        if (count < 0 || count > static_cast<int>(_countof(items))) return false;
        GetClientRect(tab, &frame.client);
        const int targetState = SaveDC(target);
        if (!targetState) return false;
        HDC buffer = nullptr;
        const auto token = halljoy_ui_compositor_acquire_v1(
            target, frame.client.right, frame.client.bottom, &damage, &buffer);
        if (!token)
        {
            RestoreDC(target, targetState);
            return false;
        }

        frame.page = frame.client;
        TabCtrl_AdjustRect(tab, FALSE, &frame.page);
        frame.selected = TabCtrl_GetCurSel(tab);
        frame.camera = IndicatorSource ? IndicatorSource() : -1.f;
        frame.font = reinterpret_cast<HFONT>(SendMessageW(tab, WM_GETFONT, 0, 0));
        if (!frame.font) frame.font = static_cast<HFONT>(GetStockObject(SYSTEM_FONT));
        const auto previousFont = SelectObject(buffer, frame.font);
        if (previousFont && previousFont != HGDI_ERROR) {
            const auto caption = UiRustCaptionFont(buffer);
            frame.caption_em = caption.em;
            frame.caption_weight = caption.weight;
            SelectObject(buffer, previousFont);
        }
        frame.background = UiTheme::Color_PanelBg();
        frame.highlight = UiTheme::Color_ControlBg();
        frame.border = UiTheme::Color_Border();
        frame.accent = UiTheme::Color_Accent();
        frame.text = UiTheme::Color_Text();
        frame.muted = UiTheme::Color_TextMuted();
        for (int i = 0; i < count; ++i)
        {
            if (!TabCtrl_GetItemRect(tab, i, &items[i].bounds)) continue;
            TCITEMW item{};
            item.mask = TCIF_TEXT;
            item.pszText = items[i].title;
            item.cchTextMax = static_cast<int>(_countof(items[i].title));
            TabCtrl_GetItem(tab, i, &item);
        }
        if (!halljoy_tab_strip_draw_v2(token, &damage, &frame, items, count))
        {
            halljoy_ui_compositor_present_v1(token, nullptr, &damage);
            RestoreDC(target, targetState);
            return false;
        }
        // The tab painter owns the border but not the page interior. The
        // reusable buffer can contain a previous page, so exclude it from the copy.
        if (frame.page.right - frame.page.left > 2 && frame.page.bottom - frame.page.top > 2)
            ExcludeClipRect(target, frame.page.left + 1, frame.page.top + 1, frame.page.right - 1, frame.page.bottom - 1);
        halljoy_ui_compositor_present_v1(token, target, &damage);
        RestoreDC(target, targetState);
        return true;
    }
#endif

    static void PostSelChangedIfNeeded(HWND hTab, int oldSel)
    {
        int newSel = TabCtrl_GetCurSel(hTab);
        if (newSel != oldSel)
        {
            HWND parent = GetParent(hTab);
            if (parent)
                PostMessageW(parent, MsgSelChanged(), (WPARAM)hTab, 0);
        }
    }

    static LRESULT CALLBACK TabSubclassProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam,
        UINT_PTR, DWORD_PTR data)
    {
#if defined(HALLJOY_RUST_MAPPING)
        auto* layout = reinterpret_cast<Layout*>(data);
        switch (msg)
        {
        case WM_SIZE:
            if (layout->width != LOWORD(lParam))
            {
                layout->width = -1;
                const RECT header{0, 0, LOWORD(lParam), layout->rowHeight * 2 + layout->Px(4)};
                InvalidateRect(hWnd, &header, FALSE);
            }
            break;
        case TCM_INSERTITEMW:
        case TCM_INSERTITEMA:
        case TCM_SETITEMW:
        case TCM_SETITEMA:
        case TCM_DELETEITEM:
        case TCM_DELETEALLITEMS:
        case WM_SETFONT:
        case WM_DPICHANGED_AFTERPARENT:
        {
            const auto result = DefSubclassProc(hWnd, msg, wParam, lParam);
            layout->metricsDirty = true;
            InvalidateRect(hWnd, nullptr, FALSE);
            return result;
        }
        case TCM_GETROWCOUNT:
            layout->Update(hWnd);
            return layout->rows;
        case TCM_GETITEMRECT:
            layout->Update(hWnd);
            if (!lParam || wParam >= static_cast<WPARAM>(layout->count)) return FALSE;
            *reinterpret_cast<RECT*>(lParam) = layout->tabs[wParam];
            return TRUE;
        case TCM_ADJUSTRECT:
            layout->Update(hWnd);
            if (lParam) layout->Adjust(*reinterpret_cast<RECT*>(lParam), wParam != FALSE);
            return 0;
        case TCM_HITTEST:
            if (auto* hit = reinterpret_cast<TCHITTESTINFO*>(lParam))
            {
                layout->Update(hWnd);
                const int index = layout->Hit(hit->pt);
                hit->flags = index >= 0 ? TCHT_ONITEMLABEL : TCHT_NOWHERE;
                return index;
            }
            return -1;
        case WM_NCHITTEST:
        {
            POINT point{GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)};
            ScreenToClient(hWnd, &point);
            layout->Update(hWnd);
            // The native control may treat the custom tab rectangles as transparent.
            if (layout->Hit(point) >= 0) return HTCLIENT;
            break;
        }
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK:
        {
            layout->Update(hWnd);
            const int index = layout->Hit({GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)});
            if (index >= 0)
            {
                SetFocus(hWnd);
                const int oldSel = TabCtrl_GetCurSel(hWnd);
                if (index != oldSel)
                {
                    TabCtrl_SetCurSel(hWnd, index);
                    PostSelChangedIfNeeded(hWnd, oldSel);
                }
                InvalidateRect(hWnd, nullptr, FALSE);
            }
            return 0;
        }
        case WM_LBUTTONUP:
            return 0;
        case WM_NCDESTROY:
            delete layout;
            break;
        }
#else
        (void)data;
#endif
        static UiPaintAuditCounter paintAudit(L"tab_row");
        switch (msg)
        {
        case WM_ERASEBKGND:
            paintAudit.Event(WM_ERASEBKGND);
            return 1;

        case WM_PRINTCLIENT:
        {
            HDC hdc = (HDC)wParam;
            if (hdc)
            {
#if defined(HALLJOY_RUST_MAPPING)
                RECT client{}; GetClientRect(hWnd, &client);
                if (!PaintTabControlRust(hWnd, hdc, client))
#endif
                    PaintTabControlBuffered(hWnd, hdc);
                return 0;
            }
            break;
        }

        case WM_PAINT:
        {
            PAINTSTRUCT ps;
            HDC hdc = BeginPaint(hWnd, &ps);
            paintAudit.Event(WM_PAINT, &ps.rcPaint);
#if defined(HALLJOY_RUST_MAPPING)
            if (!PaintTabControlRust(hWnd, hdc, ps.rcPaint))
#endif
                PaintTabControlBuffered(hWnd, hdc);
            EndPaint(hWnd, &ps);
            return 0;
        }

        // Reliable selection-change notification fallback:
        case WM_LBUTTONDOWN:
        case WM_LBUTTONUP:
        case WM_KEYDOWN:
        case WM_KEYUP:
        {
            int oldSel = TabCtrl_GetCurSel(hWnd);
            LRESULT r = DefSubclassProc(hWnd, msg, wParam, lParam);
            PostSelChangedIfNeeded(hWnd, oldSel);

            // Arbitrary keyboard input is delivered to the focused tab even
            // when it does not navigate. Repaint only for pointer feedback or
            // an actual selection change, otherwise typing drives the whole
            // tab row at the input repeat rate.
            const bool selectionChanged = TabCtrl_GetCurSel(hWnd) != oldSel;
            if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP || selectionChanged)
            {
                UiAuditTraceInvalidation(L"tab_row", L"tab_interaction");
                InvalidateRect(hWnd, nullptr, FALSE);
            }
            return r;
        }

        case WM_NCDESTROY:
            RemoveWindowSubclass(hWnd, TabSubclassProc, 1);
            break;
        }
        return DefSubclassProc(hWnd, msg, wParam, lParam);
    }

    inline void Apply(HWND hTab, bool reserveProfile)
    {
        if (!hTab) return;

        // Ensure clipping helps too
        LONG_PTR style = GetWindowLongPtrW(hTab, GWL_STYLE);
        style |= WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
        SetWindowLongPtrW(hTab, GWL_STYLE, style);
        SetWindowPos(hTab, nullptr, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);

#if defined(HALLJOY_RUST_MAPPING)
        // The single-row control supplies the system font by default.
        // Multiline controls need it explicitly to preserve the same labels.
        if (!SendMessageW(hTab, WM_GETFONT, 0, 0))
            SendMessageW(hTab, WM_SETFONT, reinterpret_cast<WPARAM>(GetStockObject(SYSTEM_FONT)), FALSE);
        auto* layout = new Layout{};
        layout->reserveProfile = reserveProfile;
        if (!SetWindowSubclass(hTab, TabSubclassProc, 1, reinterpret_cast<DWORD_PTR>(layout)))
            delete layout;
#else
        (void)reserveProfile;
        SetWindowSubclass(hTab, TabSubclassProc, 1, 0);
#endif

        InvalidateRect(hTab, nullptr, TRUE);
    }
}
