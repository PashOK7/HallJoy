// settings.cpp
#define NOMINMAX
#include "settings.h"
#include "input_shortcuts.h"
#include "backend_curve.h"
#include "button_threshold.h"
#include "stability_trace.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <limits>

static uint32_t PackDz(int lowM, int highM)
{
    lowM = std::clamp(lowM, 0, 1000);
    highM = std::clamp(highM, 0, 1000);
    return (uint32_t)(lowM & 0xFFFF) | ((uint32_t)(highM & 0xFFFF) << 16);
}

static void UnpackDz(uint32_t p, int& lowM, int& highM)
{
    lowM = (int)(p & 0xFFFFu);
    highM = (int)((p >> 16) & 0xFFFFu);
}

static int ClampM01(int m) { return std::clamp(m, 0, 1000); }

// Input deadzones X (packed low/high to read consistently)
static std::atomic<uint32_t> g_inDzPacked{ PackDz(80, 900) };

// Polling/UI
static std::atomic<unsigned> g_pauseShortcuts[3]{};
static std::atomic<bool> g_pauseSeparate{false};
unsigned Settings_GetPauseShortcut(unsigned slot) { return slot < 3 ? g_pauseShortcuts[slot].load() : 0u; }
void Settings_SetPauseShortcut(unsigned slot, unsigned shortcut)
{
    if (slot < 3) g_pauseShortcuts[slot].store(halljoy::shortcuts::Valid(shortcut) ? shortcut : 0u);
}
bool Settings_GetPauseSeparate() { return g_pauseSeparate.load(); }
void Settings_SetPauseSeparate(bool separate) { g_pauseSeparate.store(separate); }
static std::atomic<int> g_k4OnboardPreference{-1};
int Settings_GetK4OnboardPreference() noexcept { return g_k4OnboardPreference.load(); }
void Settings_SetK4OnboardPreference(int value) noexcept
{
    g_k4OnboardPreference.store(value == 0 || value == 1 ? value : -1);
}

static std::atomic<bool> g_minimizeToTray{ false }, g_closeToTray{ false };
bool Settings_GetMinimizeToTray() { return g_minimizeToTray.load(); }
void Settings_SetMinimizeToTray(bool enabled) { g_minimizeToTray.store(enabled); }
bool Settings_GetCloseToTray() { return g_closeToTray.load(); }
void Settings_SetCloseToTray(bool enabled) { g_closeToTray.store(enabled); }
static std::atomic<bool> g_diagnosticLogging{ false };
bool Settings_GetDiagnosticLogging() { return g_diagnosticLogging.load(std::memory_order_relaxed); }
void Settings_SetDiagnosticLogging(bool enabled) { g_diagnosticLogging.store(enabled, std::memory_order_relaxed); }
static std::atomic<int> g_virtualGamepadCount{ 1 };
static std::atomic<bool> g_virtualGamepadsEnabled{ true };
static std::atomic<int> g_mainWinW{ 821 };
static std::atomic<int> g_mainWinH{ 832 };
static std::atomic<int> g_mainWinX{ std::numeric_limits<int>::min() };
static std::atomic<int> g_mainWinY{ std::numeric_limits<int>::min() };
static std::atomic<int> g_mainWinVersion{0}, g_mainWinDpi{0};
static std::atomic<bool> g_mainWinMaximized{false};
void Settings_SetMainWindowPlacementMeta(int version, int dpi, bool maximized) {
    g_mainWinVersion.store(version == 2 ? 2 : 0);
    g_mainWinDpi.store(dpi >= 48 && dpi <= 768 ? dpi : 0);
    g_mainWinMaximized.store(maximized);
}
int Settings_GetMainWindowPlacementVersion() { return g_mainWinVersion.load(); }
int Settings_GetMainWindowDpi() { return g_mainWinDpi.load(); }
bool Settings_GetMainWindowMaximized() { return g_mainWinMaximized.load(); }

// Global curve endpoints (Y)
static std::atomic<int> g_globalAntiDzM{ 0 };
static std::atomic<int> g_globalOutCapM{ 1000 };

// Global Bezier CPs
// Keep defaults consistent with KeyDeadzone{} (key_settings.h):
// cp1_x=0.38, cp1_y=0.33, cp2_x=0.68, cp2_y=0.66
static std::atomic<int> g_globalC1xM{ 380 };
static std::atomic<int> g_globalC1yM{ 330 };
static std::atomic<int> g_globalC2xM{ 680 };
static std::atomic<int> g_globalC2yM{ 660 };

// Global Bezier CP weights (0..1000)
static std::atomic<int> g_globalC1wM{ 1000 };
static std::atomic<int> g_globalC2wM{ 1000 };

// Global curve mode (default: Linear)
static std::atomic<UINT> g_globalCurveMode{ 1 };

// Global invert
static std::atomic<bool> g_globalInvert{ false };

// ---------------- NEW: Snappy Joystick ----------------
static std::atomic<bool> g_snappyJoystick{ false };
static std::atomic<bool> g_lastKeyPriority{ false };
static std::atomic<int> g_lastKeyPrioritySensitivityM{ 120 }; // 0.120 default
static std::atomic<bool> g_blockBoundKeys{ false };
static std::atomic<bool> g_blockKeysAllowAltTab{ true };
static std::atomic<UINT> g_blockKeysHotkey{ 0 };
static std::atomic<bool> g_blockMouseInput{ false };
static std::atomic<bool> g_blockBoundMouseButtons{false};
static std::atomic<bool> g_mouseKeepLeftButton{true};
static std::atomic<unsigned> g_mouseBlockShortcut{0};
static std::atomic<UINT> g_sparkPollMode{ SettingsSparkPollMode_MaxBurst };
static std::atomic<UINT> g_sparkRowLimit{ 0 };
static std::atomic<bool> g_mouseBindingsPreview{ false };
static std::atomic<int> g_mouseWheelPressMs{ kMouseWheelDefaultPressMs };
static std::atomic<int> g_mouseWheelStepPercent{ kMouseWheelDefaultStepPercent };
static std::atomic<int> g_mouseWheelDecay{ kMouseWheelDefaultDecay };
static std::atomic<bool> g_mouseToStickEnabled{ false };
static std::atomic<int> g_mouseSpeedSmoothingMs{ 0 };
static std::atomic<int> g_mouseSpeedReturnMs{ 0 };
static std::atomic<bool> g_mouseStickHold{false};
static std::atomic<MouseSpeedCurve> g_mouseSpeedCurve{ MouseSpeedCurve{} };
static std::atomic<int> g_mouseToStickTarget{ 1 }; // default: right stick
static std::atomic<int> g_mouseToStickSensitivityM{ 1000 }; // 1.0x

// UI sizes (fixed)
static constexpr UINT kRemapButtonSizePx = 43;
static constexpr UINT kDragIconSizePx = 46;
static constexpr UINT kBoundKeyIconPx = 37;
static constexpr bool kBoundIconBacking = false;

// ---------------- Deadzone X ----------------
void Settings_SetInputDeadzoneLow(float v01)
{
    int lowM = (int)lroundf(std::clamp(v01, 0.0f, 0.99f) * 1000.0f);

    uint32_t old = g_inDzPacked.load(std::memory_order_relaxed);
    for (;;)
    {
        int curLowM, curHighM;
        UnpackDz(old, curLowM, curHighM);

        int newLowM = std::clamp(lowM, 0, 990);
        int newHighM = curHighM;
        if (newHighM < newLowM + 10) newHighM = std::clamp(newLowM + 10, 10, 1000);

        uint32_t nw = PackDz(newLowM, newHighM);
        if (g_inDzPacked.compare_exchange_weak(old, nw, std::memory_order_release, std::memory_order_relaxed))
        {
            BackendCurve_Invalidate();
            return;
        }
    }
}

float Settings_GetInputDeadzoneLow()
{
    uint32_t p = g_inDzPacked.load(std::memory_order_acquire);
    int lowM, highM;
    UnpackDz(p, lowM, highM);
    (void)highM;
    return (float)lowM / 1000.0f;
}

void Settings_SetInputDeadzoneHigh(float v01)
{
    int highM = (int)lroundf(std::clamp(v01, 0.01f, 1.0f) * 1000.0f);

    uint32_t old = g_inDzPacked.load(std::memory_order_relaxed);
    for (;;)
    {
        int curLowM, curHighM;
        UnpackDz(old, curLowM, curHighM);

        int newHighM = std::clamp(highM, 10, 1000);
        int newLowM = curLowM;
        if (newHighM < newLowM + 10) newLowM = std::clamp(newHighM - 10, 0, 990);

        uint32_t nw = PackDz(newLowM, newHighM);
        if (g_inDzPacked.compare_exchange_weak(old, nw, std::memory_order_release, std::memory_order_relaxed))
        {
            BackendCurve_Invalidate();
            return;
        }
    }
}

float Settings_GetInputDeadzoneHigh()
{
    uint32_t p = g_inDzPacked.load(std::memory_order_acquire);
    int lowM, highM;
    UnpackDz(p, lowM, highM);
    (void)lowM;
    return (float)highM / 1000.0f;
}

float Settings_ApplyInputDeadzones(float v01)
{
    v01 = std::clamp(v01, 0.0f, 1.0f);

    uint32_t p = g_inDzPacked.load(std::memory_order_acquire);
    int lowM, highM;
    UnpackDz(p, lowM, highM);

    float low = std::clamp((float)lowM / 1000.0f, 0.0f, 0.99f);
    float high = std::clamp((float)highM / 1000.0f, 0.01f, 1.0f);
    if (high <= low + 0.0001f) high = low + 0.0001f;

    if (v01 <= low)  return 0.0f;
    if (v01 >= high) return 1.0f;

    return (v01 - low) / (high - low);
}

// ---------------- Global curve endpoints (Y) ----------------
void Settings_SetInputAntiDeadzone(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 0.99f) * 1000.0f);

    int cap = g_globalOutCapM.load(std::memory_order_relaxed);
    if (m > cap - 10) m = std::max(0, cap - 10);

    g_globalAntiDzM.store(std::clamp(m, 0, 990), std::memory_order_release);
    BackendCurve_Invalidate();
}

void Settings_SetInputEndpoints(float antiDeadzone01, float outputCap01)
{
    const int cap = std::clamp(
        (int)lroundf(std::clamp(outputCap01, 0.01f, 1.0f) * 1000.0f), 10, 1000);
    int adz = (int)lroundf(std::clamp(antiDeadzone01, 0.0f, 0.99f) * 1000.0f);
    if (adz > cap - 10) adz = std::max(0, cap - 10);
    g_globalAntiDzM.store(std::clamp(adz, 0, 990), std::memory_order_release);
    g_globalOutCapM.store(cap, std::memory_order_release);
    BackendCurve_Invalidate();
}

float Settings_GetInputAntiDeadzone()
{
    int m = g_globalAntiDzM.load(std::memory_order_acquire);
    m = std::clamp(m, 0, 990);
    return (float)m / 1000.0f;
}

void Settings_SetInputOutputCap(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.01f, 1.0f) * 1000.0f);

    int adz = g_globalAntiDzM.load(std::memory_order_relaxed);
    if (m < adz + 10) m = std::min(1000, adz + 10);

    g_globalOutCapM.store(std::clamp(m, 10, 1000), std::memory_order_release);
    BackendCurve_Invalidate();
}

float Settings_GetInputOutputCap()
{
    int m = g_globalOutCapM.load(std::memory_order_acquire);
    m = std::clamp(m, 10, 1000);
    return (float)m / 1000.0f;
}

// ---------------- Global Bezier CPs ----------------
void Settings_SetInputBezierCp1X(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC1xM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp1X()
{
    return (float)ClampM01(g_globalC1xM.load(std::memory_order_acquire)) / 1000.0f;
}

void Settings_SetInputBezierCp1Y(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC1yM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp1Y()
{
    return (float)ClampM01(g_globalC1yM.load(std::memory_order_acquire)) / 1000.0f;
}

void Settings_SetInputBezierCp2X(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC2xM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp2X()
{
    return (float)ClampM01(g_globalC2xM.load(std::memory_order_acquire)) / 1000.0f;
}

void Settings_SetInputBezierCp2Y(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC2yM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp2Y()
{
    return (float)ClampM01(g_globalC2yM.load(std::memory_order_acquire)) / 1000.0f;
}

// ---------------- Global Bezier CP weights ----------------
void Settings_SetInputBezierCp1W(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC1wM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp1W()
{
    return (float)ClampM01(g_globalC1wM.load(std::memory_order_acquire)) / 1000.0f;
}

void Settings_SetInputBezierCp2W(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.0f, 1.0f) * 1000.0f);
    g_globalC2wM.store(ClampM01(m), std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetInputBezierCp2W()
{
    return (float)ClampM01(g_globalC2wM.load(std::memory_order_acquire)) / 1000.0f;
}

// ---------------- Global curve mode ----------------
void Settings_SetInputCurveMode(UINT mode)
{
    mode = std::clamp(mode, 0u, 1u);
    g_globalCurveMode.store(mode, std::memory_order_release);
    BackendCurve_Invalidate();
}

UINT Settings_GetInputCurveMode()
{
    return g_globalCurveMode.load(std::memory_order_acquire);
}

static std::atomic<int> g_buttonPressThresholdM{100};
void Settings_SetButtonPressThreshold(float value) {
    g_buttonPressThresholdM.store(static_cast<int>(std::lround(halljoy::buttons::NormalizeThreshold(value)*1000.0f)),std::memory_order_release);
    BackendCurve_Invalidate();
}
float Settings_GetButtonPressThreshold() {return g_buttonPressThresholdM.load(std::memory_order_acquire)/1000.0f;}

// ---------------- Global invert ----------------
void Settings_SetInputInvert(bool on)
{
    g_globalInvert.store(on, std::memory_order_release);
    BackendCurve_Invalidate();
}

bool Settings_GetInputInvert()
{
    return g_globalInvert.load(std::memory_order_acquire);
}

// ---------------- NEW: Snappy Joystick ----------------
void Settings_SetSnappyJoystick(bool on)
{
    g_snappyJoystick.store(on, std::memory_order_release);
}

bool Settings_GetSnappyJoystick()
{
    return g_snappyJoystick.load(std::memory_order_acquire);
}

void Settings_SetLastKeyPriority(bool on)
{
    g_lastKeyPriority.store(on, std::memory_order_release);
}

bool Settings_GetLastKeyPriority()
{
    return g_lastKeyPriority.load(std::memory_order_acquire);
}

void Settings_SetLastKeyPrioritySensitivity(float v01)
{
    int m = (int)lroundf(std::clamp(v01, 0.02f, 0.95f) * 1000.0f);
    g_lastKeyPrioritySensitivityM.store(std::clamp(m, 20, 950), std::memory_order_release);
}

float Settings_GetLastKeyPrioritySensitivity()
{
    int m = g_lastKeyPrioritySensitivityM.load(std::memory_order_acquire);
    m = std::clamp(m, 20, 950);
    return (float)m / 1000.0f;
}

void Settings_SetBlockBoundKeys(bool on)
{
    g_blockBoundKeys.store(on, std::memory_order_release);
}

bool Settings_GetBlockKeysAllowAltTab() { return g_blockKeysAllowAltTab.load(std::memory_order_acquire); }
void Settings_SetBlockKeysAllowAltTab(bool on) { g_blockKeysAllowAltTab.store(on, std::memory_order_release); }
UINT Settings_GetBlockKeysHotkey() { return g_blockKeysHotkey.load(std::memory_order_acquire); }
void Settings_SetBlockKeysHotkey(UINT shortcut)
{
    g_blockKeysHotkey.store(halljoy::shortcuts::Valid(shortcut) ? shortcut : 0u, std::memory_order_release);
}

bool Settings_GetBlockBoundKeys()
{
    return g_blockBoundKeys.load(std::memory_order_acquire);
}

void Settings_SetBlockBoundMouseButtons(bool on)
{
    g_blockBoundMouseButtons.store(on, std::memory_order_release);
}
bool Settings_GetBlockBoundMouseButtons()
{
    return g_blockBoundMouseButtons.load(std::memory_order_acquire);
}
void Settings_SetMouseKeepLeftButton(bool on)
{
    g_mouseKeepLeftButton.store(on, std::memory_order_release);
}
bool Settings_GetMouseKeepLeftButton()
{
    return g_mouseKeepLeftButton.load(std::memory_order_acquire);
}
void Settings_SetMouseBlockShortcut(unsigned shortcut)
{
    g_mouseBlockShortcut.store(shortcut, std::memory_order_release);
}
unsigned Settings_GetMouseBlockShortcut()
{
    return g_mouseBlockShortcut.load(std::memory_order_acquire);
}

void Settings_SetBlockMouseInput(bool on)
{
    g_blockMouseInput.store(on, std::memory_order_release);
}

bool Settings_GetBlockMouseInput()
{
    return g_blockMouseInput.load(std::memory_order_acquire);
}


void Settings_SetSparkPollMode(UINT mode)
{
    mode = std::clamp(mode, (UINT)SettingsSparkPollMode_Safe, (UINT)SettingsSparkPollMode_MaxBurst);
    const UINT previous = g_sparkPollMode.load(std::memory_order_acquire);
    g_sparkPollMode.store(mode, std::memory_order_release);
    if (previous != mode)
        StabilityTrace_Write(L"INFO", L"spark.settings", L"poll_mode", L"old=%u new=%u", previous, mode);
}

UINT Settings_GetSparkPollMode()
{
    UINT mode = g_sparkPollMode.load(std::memory_order_acquire);
    return std::clamp(mode, (UINT)SettingsSparkPollMode_Safe, (UINT)SettingsSparkPollMode_MaxBurst);
}

void Settings_SetSparkRowLimit(UINT rows)
{
    rows = std::clamp<UINT>(rows, 0u, 8u);
    const UINT previous = g_sparkRowLimit.load(std::memory_order_acquire);
    g_sparkRowLimit.store(rows, std::memory_order_release);
    if (previous != rows)
        StabilityTrace_Write(L"INFO", L"spark.settings", L"row_limit", L"old=%u new=%u", previous, rows);
}

UINT Settings_GetSparkRowLimit()
{
    return std::clamp<UINT>(g_sparkRowLimit.load(std::memory_order_acquire), 0u, 8u);
}

void Settings_SetMouseBindingsPreview(bool visible)
{
    g_mouseBindingsPreview.store(visible, std::memory_order_release);
}

bool Settings_GetMouseBindingsPreview()
{
    return g_mouseBindingsPreview.load(std::memory_order_acquire);
}

void Settings_SetMouseWheelPressMs(int ms)
{
    g_mouseWheelPressMs.store(std::clamp(ms, 1, kMouseWheelMaxPressMs), std::memory_order_relaxed);
}

int Settings_GetMouseWheelPressMs()
{
    return g_mouseWheelPressMs.load(std::memory_order_relaxed);
}

void Settings_SetMouseWheelStepPercent(int percent)
{
    g_mouseWheelStepPercent.store(std::clamp(percent, 1, 100), std::memory_order_relaxed);
}

int Settings_GetMouseWheelStepPercent()
{
    return g_mouseWheelStepPercent.load(std::memory_order_relaxed);
}

void Settings_SetMouseWheelDecay(int percentPerSecond)
{
    g_mouseWheelDecay.store(std::clamp(percentPerSecond, 0, kMouseWheelMaxDecay), std::memory_order_relaxed);
}

int Settings_GetMouseWheelDecay()
{
    return g_mouseWheelDecay.load(std::memory_order_relaxed);
}

void Settings_SetMouseToStickEnabled(bool on)
{
    g_mouseToStickEnabled.store(on, std::memory_order_release);
}

bool Settings_GetMouseToStickEnabled()
{
    return g_mouseToStickEnabled.load(std::memory_order_acquire);
}

void Settings_SetMouseSpeedSmoothingMs(int ms)
{
    g_mouseSpeedSmoothingMs.store(std::clamp(ms, 0, kMouseSpeedMaxSmoothingMs), std::memory_order_release);
}

int Settings_GetMouseSpeedSmoothingMs()
{
    return g_mouseSpeedSmoothingMs.load(std::memory_order_acquire);
}

void Settings_SetMouseSpeedReturnMs(int ms)
{
    g_mouseSpeedReturnMs.store(std::clamp(ms, 0, kMouseSpeedMaxReturnMs), std::memory_order_release);
}

int Settings_GetMouseSpeedReturnMs()
{
    return g_mouseSpeedReturnMs.load(std::memory_order_acquire);
}

void Settings_SetMouseStickHold(bool on)
{
    g_mouseStickHold.store(on, std::memory_order_release);
}
bool Settings_GetMouseStickHold()
{
    return g_mouseStickHold.load(std::memory_order_acquire);
}

void Settings_SetMouseToStickTarget(int target)
{
    target = std::clamp(target, 0, 1);
    g_mouseToStickTarget.store(target, std::memory_order_release);
}

int Settings_GetMouseToStickTarget()
{
    return std::clamp(g_mouseToStickTarget.load(std::memory_order_acquire), 0, 1);
}

void Settings_SetMouseToStickSensitivity(float v)
{
    int m = (int)lroundf(std::clamp(v, 0.1f, 8.0f) * 1000.0f);
    g_mouseToStickSensitivityM.store(std::clamp(m, 100, 8000), std::memory_order_release);
}

float Settings_GetMouseToStickSensitivity()
{
    int m = g_mouseToStickSensitivityM.load(std::memory_order_acquire);
    m = std::clamp(m, 100, 8000);
    return (float)m / 1000.0f;
}

void Settings_SetMouseSpeedCurve(MouseSpeedCurve curve)
{
    g_mouseSpeedCurve.store(curve, std::memory_order_release);
}

MouseSpeedCurve Settings_GetMouseSpeedCurve()
{
    return g_mouseSpeedCurve.load(std::memory_order_acquire);
}

// Fixed scheduling policy. Legacy setters intentionally cannot alter runtime
// cadence, including callers restoring old profiles.
void Settings_SetPollingMs(UINT) {}
UINT Settings_GetPollingMs() { return 1; }
void Settings_SetUIRefreshMs(UINT) {}
UINT Settings_GetUIRefreshMs() { return 1; }

void Settings_SetVirtualGamepadCount(int count)
{
    count = std::clamp(count, 1, 4);
    g_virtualGamepadCount.store(count, std::memory_order_release);
}

int Settings_GetVirtualGamepadCount()
{
    return g_virtualGamepadCount.load(std::memory_order_acquire);
}

void Settings_SetVirtualGamepadsEnabled(bool on)
{
    g_virtualGamepadsEnabled.store(on, std::memory_order_release);
}

bool Settings_GetVirtualGamepadsEnabled()
{
    return g_virtualGamepadsEnabled.load(std::memory_order_acquire);
}

// ---------------- Fixed UI sizes ----------------
void Settings_SetRemapButtonSizePx(UINT) {}
UINT Settings_GetRemapButtonSizePx() { return kRemapButtonSizePx; }

void Settings_SetDragIconSizePx(UINT) {}
UINT Settings_GetDragIconSizePx() { return kDragIconSizePx; }

void Settings_SetBoundKeyIconSizePx(UINT) {}
UINT Settings_GetBoundKeyIconSizePx() { return kBoundKeyIconPx; }

void Settings_SetBoundKeyIconBacking(bool) {}
bool Settings_GetBoundKeyIconBacking() { return kBoundIconBacking; }

void Settings_SetMainWindowWidthPx(int px)
{
    px = std::clamp(px, 0, 10000);
    g_mainWinW.store(px, std::memory_order_release);
}

int Settings_GetMainWindowWidthPx()
{
    return g_mainWinW.load(std::memory_order_acquire);
}

void Settings_SetMainWindowHeightPx(int px)
{
    px = std::clamp(px, 0, 10000);
    g_mainWinH.store(px, std::memory_order_release);
}

int Settings_GetMainWindowHeightPx()
{
    return g_mainWinH.load(std::memory_order_acquire);
}

void Settings_SetMainWindowPosXPx(int px)
{
    if (px != std::numeric_limits<int>::min())
        px = std::clamp(px, -100000, 100000);
    g_mainWinX.store(px, std::memory_order_release);
}

int Settings_GetMainWindowPosXPx()
{
    return g_mainWinX.load(std::memory_order_acquire);
}

void Settings_SetMainWindowPosYPx(int px)
{
    if (px != std::numeric_limits<int>::min())
        px = std::clamp(px, -100000, 100000);
    g_mainWinY.store(px, std::memory_order_release);
}

int Settings_GetMainWindowPosYPx()
{
    return g_mainWinY.load(std::memory_order_acquire);
}
