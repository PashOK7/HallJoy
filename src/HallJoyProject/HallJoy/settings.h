// settings.h
#pragma once
#include <windows.h>
#include "../../HallJoyRust/include/halljoy_mouse_speed.h"
// Application-wide preferences, independent of game/input profiles.
// Pause/Resume shortcuts in the packed halljoy::shortcuts format.
// Slot 0: Pause/Resume toggle; slot 1: Pause; slot 2: Resume (separate mode).
unsigned Settings_GetPauseShortcut(unsigned slot);
void Settings_SetPauseShortcut(unsigned slot, unsigned shortcut);
bool Settings_GetPauseSeparate();
void Settings_SetPauseSeparate(bool separate);
// -1 keeps the install's default, 0 selects host mapping, 1 selects onboard.
int Settings_GetK4OnboardPreference() noexcept;
void Settings_SetK4OnboardPreference(int value) noexcept;
bool Settings_GetMinimizeToTray();
void Settings_SetMinimizeToTray(bool enabled);
bool Settings_GetCloseToTray();
void Settings_SetCloseToTray(bool enabled);
bool Settings_GetDiagnosticLogging();
void Settings_SetDiagnosticLogging(bool enabled);

// Input deadzones for analog key readings (0..1):
// - Low: everything below becomes 0, remaining range is rescaled
// - High: everything above becomes 1
void Settings_SetInputDeadzoneLow(float v01);   // 0..0.99 typically
float Settings_GetInputDeadzoneLow();

void Settings_SetInputDeadzoneHigh(float v01);  // 0.01..1.0 typically
float Settings_GetInputDeadzoneHigh();

// Global curve vertical endpoints (for graph / backend curve):
// - AntiDeadzone: output floor at Start point (Y0)
// - OutputCap: output ceiling at End point (Y3)
void Settings_SetInputAntiDeadzone(float v01);  // 0..0.99
float Settings_GetInputAntiDeadzone();

void Settings_SetInputOutputCap(float v01);     // 0.01..1.0
// Sets both endpoints as one pair. Loading a profile through the individual
// setters would clamp the new anti-deadzone against the previous output cap.
void Settings_SetInputEndpoints(float antiDeadzone01, float outputCap01);
float Settings_GetInputOutputCap();

// Global Bezier control points (CP1/CP2) in normalized [0..1] graph space.
void Settings_SetInputBezierCp1X(float v01); // 0..1
float Settings_GetInputBezierCp1X();

void Settings_SetInputBezierCp1Y(float v01); // 0..1
float Settings_GetInputBezierCp1Y();

void Settings_SetInputBezierCp2X(float v01); // 0..1
float Settings_GetInputBezierCp2X();

void Settings_SetInputBezierCp2Y(float v01); // 0..1
float Settings_GetInputBezierCp2Y();

// Global Bezier control point weights (0..1)
void Settings_SetInputBezierCp1W(float v01); // 0..1
float Settings_GetInputBezierCp1W();

void Settings_SetInputBezierCp2W(float v01); // 0..1
float Settings_GetInputBezierCp2W();

// Global curve mode (must match UI modes)
// 0 = Smooth (Bezier)
// 1 = Linear (Segments)
void Settings_SetInputCurveMode(UINT mode);
UINT Settings_GetInputCurveMode();

// Global invert (x = 1 - x) before curve evaluation.
void Settings_SetInputInvert(bool on);
bool Settings_GetInputInvert();

// Apply current input deadzones to value in [0..1]
float Settings_ApplyInputDeadzones(float v01);

// Digital buttons use output AFTER the curve. Range0.1..100%, default10%.
void Settings_SetButtonPressThreshold(float value);
float Settings_GetButtonPressThreshold();

// Fixed 1ms input scheduling request; legacy setters are compatibility no-ops.
void Settings_SetPollingMs(UINT ms);
UINT Settings_GetPollingMs();

// Fixed foreground refresh request. Windows timer minimum still applies;
// event-driven preview hints are coalesced independently. Not a saved setting.
void Settings_SetUIRefreshMs(UINT ms);
UINT Settings_GetUIRefreshMs();

// Number of virtual X360 gamepads to expose through ViGEm (1..4).
void Settings_SetVirtualGamepadCount(int count);
int Settings_GetVirtualGamepadCount();
void Settings_SetVirtualGamepadsEnabled(bool on);
bool Settings_GetVirtualGamepadsEnabled();

// ---------------- NEW: Snappy Joystick ----------------
//
// Behavior (per axis):
// - If both directions are pressed, use the larger value (no cancellation).
// - If values are equal, use the direction that was pressed last.
void Settings_SetSnappyJoystick(bool on);
bool Settings_GetSnappyJoystick();

// Last Key Priority for opposite directions on the same axis.
// When both directions are pressed, the most recently pressed direction wins.
void Settings_SetLastKeyPriority(bool on);
bool Settings_GetLastKeyPriority();
void Settings_SetLastKeyPrioritySensitivity(float v01); // 0.02..0.95
float Settings_GetLastKeyPrioritySensitivity();

// Block physical keyboard events for keys that are currently bound to gamepad inputs.
void Settings_SetBlockBoundKeys(bool on);
bool Settings_GetBlockBoundKeys();
bool Settings_GetBlockKeysAllowAltTab();
void Settings_SetBlockKeysAllowAltTab(bool on);
// Block Bound Keys toggle shortcut, packed halljoy::shortcuts format.
UINT Settings_GetBlockKeysHotkey();
void Settings_SetBlockKeysHotkey(UINT shortcut);

// Allow digital compatibility fallback when analog SDK stream is unavailable.

enum SettingsSparkPollMode : UINT
{
    SettingsSparkPollMode_Safe = 0,       // sleep after each successful route row
    SettingsSparkPollMode_FastYield = 1,  // yield after each successful route row
    SettingsSparkPollMode_MaxBurst = 2,   // keep polling, only yield every few rows
};
void Settings_SetSparkPollMode(UINT mode);
UINT Settings_GetSparkPollMode();
void Settings_SetSparkRowLimit(UINT rows); // 0 = auto/discovered rows, 1..8 = experimental cap
UINT Settings_GetSparkRowLimit();

// Block physical mouse events when mouse->stick mode is active.
void Settings_SetBlockMouseInput(bool on);
bool Settings_GetBlockMouseInput();
void Settings_SetBlockBoundMouseButtons(bool on);
bool Settings_GetBlockBoundMouseButtons();
void Settings_SetMouseKeepLeftButton(bool on);
bool Settings_GetMouseKeepLeftButton();
void Settings_SetMouseBlockShortcut(unsigned shortcut);
unsigned Settings_GetMouseBlockShortcut();

// Mouse -> gamepad stick emulation
// When enabled, mouse delta is mapped to selected stick axes.
void Settings_SetMouseBindingsPreview(bool visible);
bool Settings_GetMouseBindingsPreview();
constexpr int kMouseWheelDefaultPressMs = 42;
constexpr int kMouseWheelMaxPressMs = 500;
constexpr int kMouseWheelDefaultStepPercent = 25;
constexpr int kMouseWheelDefaultDecay = 250;
constexpr int kMouseWheelMaxDecay = 1000;
void Settings_SetMouseWheelPressMs(int ms);
int Settings_GetMouseWheelPressMs();
void Settings_SetMouseWheelStepPercent(int percent);
int Settings_GetMouseWheelStepPercent();
void Settings_SetMouseWheelDecay(int percentPerSecond);
int Settings_GetMouseWheelDecay();
void Settings_SetMouseToStickEnabled(bool on);
bool Settings_GetMouseToStickEnabled();
constexpr int kMouseSpeedMaxSmoothingMs = 100;
constexpr int kMouseSpeedMaxReturnMs = 2000;
void Settings_SetMouseSpeedSmoothingMs(int ms);
int Settings_GetMouseSpeedSmoothingMs();
void Settings_SetMouseSpeedReturnMs(int ms);
int Settings_GetMouseSpeedReturnMs();
void Settings_SetMouseStickHold(bool on);
bool Settings_GetMouseStickHold();

using MouseSpeedCurve = HallJoyMouseCurveV1;
constexpr int kMouseCurveScale = HallJoyMouseCurveScale;
void Settings_SetMouseSpeedCurve(MouseSpeedCurve curve);
MouseSpeedCurve Settings_GetMouseSpeedCurve();

// 0 = Left stick, 1 = Right stick
void Settings_SetMouseToStickTarget(int target);
int Settings_GetMouseToStickTarget();

// Sensitivity multiplier in range [0.1 .. 8.0]
void Settings_SetMouseToStickSensitivity(float v);
float Settings_GetMouseToStickSensitivity();

// ---------------- DEBUG / TUNING (temporary) ----------------
// All sizes are in "96-DPI pixels" (unscaled). UI scales them via WinUtil_ScalePx().

void Settings_SetRemapButtonSizePx(UINT px);    // size of icon buttons on Remap page
UINT Settings_GetRemapButtonSizePx();

void Settings_SetDragIconSizePx(UINT px);       // size of ghost icon while dragging
UINT Settings_GetDragIconSizePx();

void Settings_SetBoundKeyIconSizePx(UINT px);   // size of icon drawn on keyboard key when bound (square)
UINT Settings_GetBoundKeyIconSizePx();

void Settings_SetBoundKeyIconBacking(bool on);  // extra opaque backing plate under icon (bound keys)
bool Settings_GetBoundKeyIconBacking();

// Main window size (pixels in current process DPI context).
void Settings_SetMainWindowWidthPx(int px);
int Settings_GetMainWindowWidthPx();

void Settings_SetMainWindowHeightPx(int px);
int Settings_GetMainWindowHeightPx();

// Main window top-left position in virtual-screen coordinates.
// INT_MIN means "not set yet".
void Settings_SetMainWindowPosXPx(int px);
int Settings_GetMainWindowPosXPx();

void Settings_SetMainWindowPosYPx(int px);
int Settings_GetMainWindowPosYPx();
void Settings_SetMainWindowPlacementMeta(int version, int dpi, bool maximized);
int Settings_GetMainWindowPlacementVersion();
int Settings_GetMainWindowDpi();
bool Settings_GetMainWindowMaximized();
