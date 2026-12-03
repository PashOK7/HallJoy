#pragma once
#include <windows.h>
#include <cstdint>

void KeySettingsPanel_Create(HWND parent, HINSTANCE hInst);
void KeySettingsPanel_SetSelectedHid(uint16_t hid);

// Custom single-HWND Configuration renderer support.
// When enabled, header toggles/labels are drawn by the parent page instead of
// their child HWNDs, while existing storage/command logic remains unchanged.
void KeySettingsPanel_EnableCustomControls(bool enabled);
void KeySettingsPanel_UpdateCustomControlsLayout(HWND parent);
void KeySettingsPanel_CloseCustomPopups();
void KeySettingsPanel_CancelComboFacePress();
int KeySettingsPanel_HeaderOffsetPx(HWND parent);
int KeySettingsPanel_ButtonThresholdSectionHeightPx(HWND parent);
float KeySettingsPanel_ButtonThreshold();
void KeySettingsPanel_CancelButtonThresholdDrag();
bool KeySettingsPanel_ButtonThresholdDragging();
void KeySettingsPanel_DrawControls(HWND parent, HDC hdc);
const wchar_t* KeySettingsPanel_HelpAt(HWND parent, POINT contentPoint);
bool KeySettingsPanel_HandleCustomControlsMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);
// Discards unsaved curve edits by reloading the selected preset from disk.
bool KeySettingsPanel_RevertPresetEdits(HWND parent);

// WM_COMMAND (Override / Invert / combo changes)
bool KeySettingsPanel_HandleCommand(HWND parent, WPARAM wParam, LPARAM lParam);

// Handle timer ticks for morphing
void KeySettingsPanel_HandleTimer(HWND parent, UINT_PTR timerId);

// Mouse on graph (WM_LBUTTONDOWN/UP/WM_MOUSEMOVE/WM_MOUSEWHEEL)
bool KeySettingsPanel_HandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);

// Keyboard shortcuts (Config page should forward WM_KEYDOWN / WM_SYSKEYDOWN here)
bool KeySettingsPanel_HandleKey(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);

// Draw the complete graph (legacy/non-retained Configuration paint path).
void KeySettingsPanel_DrawGraph(HDC hdc, const RECT& rc);

// Retained Configuration paint is deliberately split into two phases:
// 1) cacheable graph background/curve; 2) viewport overlay containing the
// live analog marker and the handles that must remain above it.
// This keeps analog telemetry out of the page cache without changing z-order.
void KeySettingsPanel_DrawGraphRetainedContent(HDC hdc, const RECT& rc);
void KeySettingsPanel_DrawGraphViewportOverlay(HDC hdc, const RECT& rc);

// Owner-draw plumbing
bool KeySettingsPanel_HandleDrawItem(const DRAWITEMSTRUCT* dis);
bool KeySettingsPanel_HandleMeasureItem(MEASUREITEMSTRUCT* mis);

// -----------------------------------------------------------------------------
// Drag hint API
// -----------------------------------------------------------------------------
enum class KeySettingsPanel_DragHint : int
{
    None = 0,
    Cp1,
    Cp2
};

KeySettingsPanel_DragHint KeySettingsPanel_GetDragHint(float* outWeight01);

// -----------------------------------------------------------------------------
// Graph rect API
// -----------------------------------------------------------------------------
bool KeySettingsPanel_GetGraphRect(HWND parent, RECT* outRc);

// -----------------------------------------------------------------------------
// NEW: CP weight hint rect API (for precise invalidation)
// -----------------------------------------------------------------------------
// Returns the area where the "Use mouse wheel to change weight (xx%)" hint is drawn
// on the Config page (below the graph). Used to update it in real time.
bool KeySettingsPanel_GetCpWeightHintRect(HWND parent, RECT* outRc);

// -----------------------------------------------------------------------------
// Shutdown/cleanup (if you have it in your project)
// -----------------------------------------------------------------------------
// Frees internal cached GDI resources used by the graph renderer.
void KeySettingsPanel_Shutdown();

// Separate-curve selector shares the Configuration viewport and Remap icons.
bool KeySettingsPanel_ActiveBinding(unsigned* pad,unsigned* action);
int KeySettingsPanel_GraphWidthPx(HWND parent);
int KeySettingsPanel_GraphExtraHeightPx(HWND parent);
bool KeySettingsPanel_ShowButtonThreshold();
float KeySettingsPanel_ApplySelectedCurve(float raw);

int KeySettingsPanel_SeparateCurveSectionHeightPx(HWND parent);
