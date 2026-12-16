#pragma once
#include <windows.h>
#include <cstdint>
#include "../../HallJoyRust/include/halljoy_configuration_layout.h"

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
int KeySettingsPanel_EditorControlsExtraHeightPx(HWND parent);
HallJoyConfigEditorLayout KeySettingsPanel_GetEditorLayout(HWND parent);

inline RECT ConfigNativeRect(const HallJoyConfigLayoutRect& rect)
{
    return {rect.left, rect.top, rect.right, rect.bottom};
}
int KeySettingsPanel_ButtonThresholdSectionHeightPx(HWND parent);
float KeySettingsPanel_ButtonThreshold();
void KeySettingsPanel_CancelButtonThresholdDrag();
bool KeySettingsPanel_ButtonThresholdDragging();
void KeySettingsPanel_DrawControls(HWND parent, HDC hdc);
void KeySettingsPanel_DrawCurveFeedback(HWND parent, HDC hdc, const RECT& paint);
const wchar_t* KeySettingsPanel_HelpAt(HWND parent, POINT contentPoint);
bool KeySettingsPanel_HandleCustomControlsMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);
// Discards unsaved curve edits by reloading the selected preset from disk.
bool KeySettingsPanel_RevertPresetEdits(HWND parent);

// WM_COMMAND (Override / Invert / combo changes)
bool KeySettingsPanel_HandleCommand(HWND parent, WPARAM wParam, LPARAM lParam);

namespace KeyboardProfiles { struct ProfileInfo; }
const KeyboardProfiles::ProfileInfo* KeySettingsPanel_DisplayedPreset(int row);
bool KeySettingsPanel_IsPresetCreateRow(int row);
void KeySettingsPanel_RefreshPresetCatalog(bool preferActive);

// Handle timer ticks for morphing
void KeySettingsPanel_HandleTimer(HWND parent, UINT_PTR timerId);

bool KeySettingsPanel_CurveDragging();
void KeySettingsPanel_CancelCurveDrag(HWND parent);

// Mouse on graph (WM_LBUTTONDOWN/UP/WM_MOUSEMOVE/WM_MOUSEWHEEL)
bool KeySettingsPanel_HandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);

// Mouse-only edit history menu on the curve graph.
bool KeySettingsPanel_HandleCurveContextMenu(HWND parent, LPARAM lParam);

inline constexpr unsigned kCurveMorphDurationMs = 250;

// Compose the graph into the visible paint region, using its own plot cache.
void KeySettingsPanel_DrawGraph(HDC hdc, const RECT& paint);

#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_curve_graph.h"
struct KeyDeadzone;
namespace Gdiplus { class Graphics; }
inline constexpr COLORREF kMouseCurveAccent = RGB(88, 166, 255);
HallJoyCurveGraphBounds CurveEditor_PlotBounds(const RECT& frame);
void CurveEditor_DrawMouseGraph(HDC hdc, const RECT& frame, const KeyDeadzone& curve,
    float input, float target);
void CurveEditor_ReleaseMouseCache();
void CurveEditor_DrawResetButton(HWND parent, Gdiplus::Graphics& g, const RECT& rc,
    bool hot, bool pressed, bool enabled, COLORREF accent = RGB(255, 170, 0));
void CurveEditor_DrawSwitch(HWND parent, HDC hdc, Gdiplus::Graphics& g, const RECT& rc,
    const wchar_t* label, bool checked);
#endif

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

struct KeySettingsPanel_MarkerSample
{
    uint16_t selectedHid{};
    float raw{}, output{};
    bool Visible() const { return selectedHid != 0 || raw > 0.0f; }
    bool operator==(const KeySettingsPanel_MarkerSample&) const = default;
};

KeySettingsPanel_MarkerSample KeySettingsPanel_GetMarkerSample();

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
void KeySettingsPanel_GetGraphSizePx(HWND parent, int* width, int* extraHeight);
int KeySettingsPanel_GraphExtraHeightPx(HWND parent);
bool KeySettingsPanel_ShowButtonThreshold();
float KeySettingsPanel_ApplySelectedCurve(float raw);

int KeySettingsPanel_SeparateCurveSectionHeightPx(HWND parent);
