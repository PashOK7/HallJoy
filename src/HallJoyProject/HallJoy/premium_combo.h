#pragma once

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdint>

// PremiumCombo: custom combo box without WC_COMBOBOX / LISTBOX.
// Draws itself and hosts its own popup list.
//
// Notifications:
//
// 1) Selection changed:
//    Sends WM_COMMAND to parent:
//      HIWORD(wParam) = CBN_SELCHANGE
//      LOWORD(wParam) = controlId
//      lParam         = (LPARAM)hWndCombo
//
// 2) Item buttons inside dropdown rows:
//    Sends MsgItemButton():
//      LOWORD(wParam) = item index
//      HIWORD(wParam) = (int)ItemButtonKind
//      lParam         = (LPARAM)hWndCombo
//
//    PREMIUM behavior:
//      - ItemButtonKind::Rename does NOT send MsgItemButton().
//        It starts inline rename editor.
//      - When rename/inline edit is committed (Enter / focus loss), sends MsgItemTextCommit().
//        The text is retrieved via ConsumeCommittedText().
//
// 3) Extra icon click in closed state (left of arrow):
//    Sends MsgExtraIcon():
//      LOWORD(wParam) = (int)ExtraIconKind
//      HIWORD(wParam) = controlId
//      lParam         = (LPARAM)hWndCombo
//
// 4) Placeholder (NEW):
//    If current selection == -1, closed state shows placeholder text
//    (e.g. "Custom"). This is NOT a list item.

namespace PremiumCombo
{
    enum class FaceAction : uint32_t { None, Activate, Close };
    FaceAction HandleRetainedFacePress(int& pending, int hit, bool down, bool dropped = false);

    enum class ItemButtonKind : int
    {
        None = 0,
        Delete = 1,
        Rename = 2,
        ConfirmDelete = 3,
        CancelDelete = 4,
    };

    enum class ExtraIconKind : int
    {
        None = 0,
        Save = 1,
        // Shows Save and, to its left, Revert. Clicks report Save or Revert.
        SaveAndRevert = 2,
        Revert = 3, // notification only
    };

    inline UINT MsgItemButton()
    {
        static UINT msg = RegisterWindowMessageW(L"PremiumCombo_ItemButton");
        return msg;
    }

    inline UINT MsgExtraIcon()
    {
        static UINT msg = RegisterWindowMessageW(L"PremiumCombo_ExtraIcon");
        return msg;
    }

    inline UINT MsgItemTextCommit()
    {
        static UINT msg = RegisterWindowMessageW(L"PremiumCombo_ItemTextCommit");
        return msg;
    }

    inline UINT MsgDropStateChanged()
    {
        static UINT msg = RegisterWindowMessageW(L"PremiumCombo_DropStateChanged");
        return msg;
    }

    // Create control.
    // style: typically WS_CHILD|WS_VISIBLE|WS_TABSTOP etc. (0 => default)
    HWND Create(HWND parent, HINSTANCE hInst,
        int x, int y, int w, int h,
        int controlId,
        DWORD style = 0);

    void SetFont(HWND hCombo, HFONT hFont, bool redraw = true);

    void Clear(HWND hCombo);

    int  AddString(HWND hCombo, const wchar_t* text);
    int  AddUiString(HWND hCombo, const wchar_t* english);

    int  GetCount(HWND hCombo);

    // Current selection:
    //  -1 => no selection (placeholder may be shown)
    int  GetCurSel(HWND hCombo);

    // Set selection index:
    //  -1 => no selection (NEW)
    //  0..count-1 => selected item
    void SetCurSel(HWND hCombo, int idx, bool notify = false);

    // Placeholder shown when GetCurSel()==-1 (NEW).
    void SetPlaceholderText(HWND hCombo, const wchar_t* text);

    int  GetLBText(HWND hCombo, int idx, wchar_t* out, int outCch);
    int  GetLBTextLen(HWND hCombo, int idx);

    void SetDropMaxVisible(HWND hCombo, int count);
    void SetItemHeightPx(HWND hCombo, int itemHeightPx);

    void ShowDropDown(HWND hCombo, bool show);
    bool GetDroppedState(HWND hCombo);

    void SetEnabled(HWND hCombo, bool enabled);
    void Invalidate(HWND hCombo);

    void SetExtraIcon(HWND hCombo, ExtraIconKind kind);

    void SetItemButtonKind(HWND hCombo, int idx, ItemButtonKind kind);
    // Opt-in inline confirmation; closed popups and rebuilt lists reset it.
    void SetDeleteConfirmation(HWND hCombo, int idx);
    int GetDeleteConfirmation(HWND hCombo);

    void ResetVisualState(HWND hCombo);

    // Draws the exact stable closed-face appearance into a retained page.
    // The popup remains owned by hCombo; this API prevents scroll pages from
    // maintaining a second, visually divergent combo renderer.
    void PaintRetainedFace(HWND hCombo, HDC hdc, const RECT& rect, bool hovered = false,
        ExtraIconKind hotIcon = ExtraIconKind::None);
    bool GetRetainedExtraIconRect(HWND hCombo, const RECT& comboRect, RECT* outRect);
    // Which extra icon (Save/Revert) of a retained face is under pt, or None.
    ExtraIconKind HitTestRetainedExtraIcon(HWND hCombo, const RECT& comboRect, POINT pt);

    // Inline edit API
    bool IsEditingItem(HWND hCombo);
    bool BeginInlineEdit(HWND hCombo, int idx, bool openDropDownIfNeeded = true);
    bool BeginInlineEditSelected(HWND hCombo, bool openDropDownIfNeeded = true);

    int ConsumeCommittedText(HWND hCombo, wchar_t* out, int outCch);
}
