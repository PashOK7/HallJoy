// keyboard_keysettings_panel_logic.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <vector>
#include <unordered_map>

#include "ui_language.h"
#include "keyboard_keysettings_panel_internal.h"
#include "keyboard_keysettings_panel.h"
#include "settings.h"
#include "key_settings.h"
#include "global_profiles.h"
#include "keyboard_ui_state.h"

// Shared curve math (single source of truth with UI graph + backend)
#include "curve_math.h"
#include "profile_runtime_gate.h"

// PremiumCombo replaces WC_COMBOBOXW, so CB_* messages no longer apply.
#include "premium_combo.h"

static constexpr UINT WM_APP_REQUEST_SAVE = WM_APP + 1;
static constexpr UINT WM_APP_GLOBAL_PROFILE_DIRTY = WM_APP + 122;

static void RedrawNoErase(HWND h)
{
    if (!h) return;
    RedrawWindow(h, nullptr, nullptr, RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW);
}

// -----------------------------------------------------------------------------
// FIX: keep toggle visual state in sync with selected HID (override/invert)
// -----------------------------------------------------------------------------
static KspToggleAnimState* KspToggle_GetState(HWND hBtn)
{
    if (!hBtn) return nullptr;
    return (KspToggleAnimState*)GetPropW(hBtn, KSP_TOGGLE_ANIM_PROP);
}

static void KspToggle_EnsureState(HWND hBtn)
{
    if (!hBtn) return;
    if (KspToggle_GetState(hBtn)) return;

    auto* st = new KspToggleAnimState();
    SetPropW(hBtn, KSP_TOGGLE_ANIM_PROP, (HANDLE)st);
}

static void KspToggle_Sync(HWND hBtn, bool checked, bool forceSnap)
{
    if (!hBtn) return;

    // Sync actual checkbox state (so accessibility / state is correct)
    SendMessageW(hBtn, BM_SETCHECK, checked ? BST_CHECKED : BST_UNCHECKED, 0);

    KspToggle_EnsureState(hBtn);
    auto* st = KspToggle_GetState(hBtn);
    if (!st) { InvalidateRect(hBtn, nullptr, FALSE); return; }

    float target = checked ? 1.0f : 0.0f;
    DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());

    // First time: snap (no animation), to avoid weird "boot animation"
    if (!st->initialized)
    {
        st->initialized = true;
        st->checked = checked;
        st->running = false;
        st->t = target;
        st->from = target;
        st->to = target;
        st->startTick = now;
        st->frames.Stop();
        InvalidateRect(hBtn, nullptr, FALSE);
        return;
    }

    // Force snap (used when hiding / hard reset)
    if (forceSnap)
    {
        st->checked = checked;
        st->running = false;
        st->t = target;
        st->from = target;
        st->to = target;
        st->startTick = now;
        st->frames.Stop();
        InvalidateRect(hBtn, nullptr, FALSE);
        return;
    }

    // Already going to the same target -> don't restart animation every sync tick
    if (st->running)
    {
        st->checked = checked;

        if (std::fabs(st->to - target) <= 1e-4f)
        {
            // keep running as-is
            return;
        }

        // retarget smoothly
        st->from = st->t;
        st->to = target;
        st->startTick = now;
        st->durationMs = 140;
        st->running = true;

        st->frames.Start(hBtn, 1, 15);
        InvalidateRect(hBtn, nullptr, FALSE);
        return;
    }

    // Not running: if already at target -> nothing to do
    if (std::fabs(st->t - target) <= 1e-4f && st->checked == checked)
        return;

    // Start animation from current visual t -> target
    st->checked = checked;
    st->from = st->t;
    st->to = target;
    st->startTick = now;
    st->durationMs = 140;
    st->running = true;

    st->frames.Start(hBtn, 1, 15);
    InvalidateRect(hBtn, nullptr, FALSE);
}

// -----------------------------------------------------------------------------
// Undo/Redo
// -----------------------------------------------------------------------------
#if !defined(HALLJOY_RUST_MAPPING)
static bool NearlyEq(float a, float b, float eps = 1e-5f) { return std::fabs(a - b) <= eps; }

static bool SameKs(const KeyDeadzone& a, const KeyDeadzone& b)
{
    return a.useUnique == b.useUnique &&
        a.invert == b.invert &&
        a.curveMode == b.curveMode &&
        NearlyEq(a.low, b.low) &&
        NearlyEq(a.high, b.high) &&
        NearlyEq(a.antiDeadzone, b.antiDeadzone) &&
        NearlyEq(a.outputCap, b.outputCap) &&
        NearlyEq(a.cp1_x, b.cp1_x) &&
        NearlyEq(a.cp1_y, b.cp1_y) &&
        NearlyEq(a.cp2_x, b.cp2_x) &&
        NearlyEq(a.cp2_y, b.cp2_y) &&
        NearlyEq(a.cp1_w, b.cp1_w) &&
        NearlyEq(a.cp2_w, b.cp2_w);
}

struct UndoHistory
{
    std::vector<KeyDeadzone> undo;
    std::vector<KeyDeadzone> redo;
    bool inContinuousCapture = false;
};

static UndoHistory g_histGlobal;
static std::unordered_map<uint16_t, UndoHistory> g_histKey;
static std::unordered_map<uint32_t, UndoHistory> g_histBinding;

#endif

bool Ksp_IsKeySelected()
{
    return g_kspSelectedHid != 0;
}

bool Ksp_IsOverrideOnForKey()
{
    if (!Ksp_IsKeySelected()) return false;
    return KeySettings_Get(g_kspSelectedHid).useUnique;
}

bool Ksp_EditingUniqueKey()
{
    return Ksp_IsKeySelected() && Ksp_IsOverrideOnForKey();
}

static uint64_t HistoryRevision()
{
    return halljoy::profile_runtime::revision.load(std::memory_order_acquire);
}

uint32_t Ksp_CurveHistoryTarget()
{
    unsigned pad = 0, action = 0;
    if (KeySettingsPanel_ActiveBinding(&pad, &action))
        return 0x40000000u | KeySettings_BindingCurveId(g_kspSelectedHid, pad, action);
    if (Ksp_EditingUniqueKey())
        return 0x80000000u | g_kspSelectedHid;
    return 0;
}

#if !defined(HALLJOY_RUST_MAPPING)
static UndoHistory& HistForActiveTarget()
{
    static uint64_t historyRevision=0;
    const auto current=HistoryRevision();
    if(historyRevision!=current){g_histGlobal={};g_histKey.clear();g_histBinding.clear();historyRevision=current;}
    unsigned pad=0,action=0;
    if(KeySettingsPanel_ActiveBinding(&pad,&action))
        return g_histBinding[KeySettings_BindingCurveId(g_kspSelectedHid,pad,action)];
    if (Ksp_EditingUniqueKey() && g_kspSelectedHid != 0)
        return g_histKey[g_kspSelectedHid];

    return g_histGlobal;
}

static void Hist_ClearRedo(UndoHistory& h)
{
    h.redo.clear();
}

static void Hist_Cap(std::vector<KeyDeadzone>& v)
{
    const size_t MAX = 50;
    if (v.size() > MAX)
        v.erase(v.begin(), v.begin() + (v.size() - MAX));
}

static void Hist_PushUndo(UndoHistory& h, const KeyDeadzone& snapshot)
{
    if (!h.undo.empty() && SameKs(h.undo.back(), snapshot)) return;
    h.undo.push_back(snapshot);
    Hist_Cap(h.undo);
}

static void Hist_PushRedo(UndoHistory& h, const KeyDeadzone& snapshot)
{
    if (!h.redo.empty() && SameKs(h.redo.back(), snapshot)) return;
    h.redo.push_back(snapshot);
    Hist_Cap(h.redo);
}

#endif

static bool GraphCaptureActive()
{
    return g_kspParent && KeySettingsPanel_CurveDragging() && GetCapture() == g_kspParent;
}

unsigned Ksp_CurveHistoryAvailable()
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_curve_history_available(HistoryRevision(), Ksp_CurveHistoryTarget());
#else
    const auto& history = HistForActiveTarget();
    return unsigned(!history.undo.empty()) | (unsigned(!history.redo.empty()) << 1);
#endif
}

void Ksp_EndCurveHistoryGesture()
{
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_curve_history_end_gesture(HistoryRevision());
#else
    HistForActiveTarget().inContinuousCapture = false;
#endif
}

static KeyDeadzone NormalizeForStorage(const KeyDeadzone& in)
{
    KeyDeadzone ks = in;
    ks.low = std::clamp(ks.low, 0.0f, 0.999f);
    ks.high = std::clamp(ks.high, 0.001f, 1.0f);
    if (ks.high < ks.low + 0.01f) ks.high = std::clamp(ks.low + 0.01f, 0.01f, 1.0f);

    ks.antiDeadzone = std::clamp(ks.antiDeadzone, 0.0f, 0.99f);
    ks.outputCap = std::clamp(ks.outputCap, 0.01f, 1.0f);
    if (ks.outputCap < ks.antiDeadzone + 0.01f)
        ks.outputCap = std::clamp(ks.antiDeadzone + 0.01f, 0.01f, 1.0f);

    ks.cp1_x = std::clamp(ks.cp1_x, 0.0f, 1.0f);
    ks.cp1_y = std::clamp(ks.cp1_y, 0.0f, 1.0f);
    ks.cp2_x = std::clamp(ks.cp2_x, 0.0f, 1.0f);
    ks.cp2_y = std::clamp(ks.cp2_y, 0.0f, 1.0f);

    ks.cp1_w = std::clamp(ks.cp1_w, 0.0f, 1.0f);
    ks.cp2_w = std::clamp(ks.cp2_w, 0.0f, 1.0f);

    Ksp_LimitControlPointXs(ks);

    ks.curveMode = (uint8_t)((ks.curveMode == 0) ? 0 : 1);
    return ks;
}

static void ApplyToStorage_NoUndo(const KeyDeadzone& in)
{
    KeyDeadzone ks = NormalizeForStorage(in);
    unsigned pad=0,action=0;
    if(KeySettingsPanel_ActiveBinding(&pad,&action)) {
        KeySettings_SetBindingCurve(g_kspSelectedHid,pad,action,ks);return;
    }
    if (!Ksp_EditingUniqueKey())
    {
        Settings_SetInputInvert(ks.invert);
        Settings_SetInputDeadzoneLow(ks.low);
        Settings_SetInputDeadzoneHigh(ks.high);
        Settings_SetInputEndpoints(ks.antiDeadzone, ks.outputCap);
        Settings_SetInputBezierCp1X(ks.cp1_x);
        Settings_SetInputBezierCp1Y(ks.cp1_y);
        Settings_SetInputBezierCp2X(ks.cp2_x);
        Settings_SetInputBezierCp2Y(ks.cp2_y);
        Settings_SetInputBezierCp1W(ks.cp1_w);
        Settings_SetInputBezierCp2W(ks.cp2_w);
        Settings_SetInputCurveMode((UINT)ks.curveMode);
    }
    else
    {
        // Curve presets/clipboard/undo own curve fields only.
        const auto current = KeySettings_Get(g_kspSelectedHid);
        ks.separateBindingCurves = current.separateBindingCurves;
        ks.useUniqueButtonThreshold = current.useUniqueButtonThreshold;
        ks.buttonPressThreshold = current.buttonPressThreshold;
        KeySettings_Set(g_kspSelectedHid, ks);
    }
}

// Perf profiling only (--halljoy-perf-log): reproduces dragging the global
// curve's start point (left edge, moved up and down) exactly like the graph
// drag path (capture: no undo entry per move), then restores the curve.
static bool g_perfCurveActive = false;
static KeyDeadzone g_perfCurveOriginal{};
void KeySettingsPanel_PerfCurveBegin()
{
    if (g_perfCurveActive) return;
    g_perfCurveOriginal = Ksp_GetActiveSettings();
    g_perfCurveActive = true;
}
void KeySettingsPanel_PerfCurveStep(float y)
{
    if (!g_perfCurveActive) return;
    KeyDeadzone ks = Ksp_GetActiveSettings();
    ks.low = 0.0f;
    ks.antiDeadzone = std::clamp(y, 0.0f, 1.0f);
    Ksp_LimitControlPointXs(ks);
    ApplyToStorage_NoUndo(ks);
}
void KeySettingsPanel_PerfCurveEnd()
{
    if (!g_perfCurveActive) return;
    ApplyToStorage_NoUndo(g_perfCurveOriginal);
    g_perfCurveActive = false;
}

static bool ApplyCurveHistory(bool redo)
{
    const auto current = Ksp_GetActiveSettings();
    auto next = current;
#if defined(HALLJOY_RUST_MAPPING)
    const auto definition = GraphDefinition(current);
    HallJoyCurveGraphDefinition restored;
    if (!halljoy_curve_history_step(HistoryRevision(), Ksp_CurveHistoryTarget(), redo,
        &definition, &restored))
        return false;
    ApplyGraphDefinition(next, restored);
#else
    auto& history = HistForActiveTarget();
    auto& source = redo ? history.redo : history.undo;
    if (source.empty()) return false;
    history.inContinuousCapture = false;
    next = source.back();
    source.pop_back();
    if (redo) Hist_PushUndo(history, current);
    else Hist_PushRedo(history, current);
#endif
    // Capture the current curve for the animation before applying history.
    if (g_kspParent) Ksp_StartCurveMorph(next, true);
    ApplyToStorage_NoUndo(next);
    return true;
}

bool Ksp_Undo() { return ApplyCurveHistory(false); }
bool Ksp_Redo() { return ApplyCurveHistory(true); }

KspGraphMode Ksp_GetActiveMode()
{
    if (Ksp_EditingUniqueKey())
    {
        uint8_t m = Ksp_GetActiveSettings().curveMode;
        return (m == 0) ? KspGraphMode::SmoothBezier : KspGraphMode::LinearSegments;
    }
    UINT m = Settings_GetInputCurveMode();
    return (m == 0) ? KspGraphMode::SmoothBezier : KspGraphMode::LinearSegments;
}

KeyDeadzone Ksp_CurveWithMode(KeyDeadzone curve, unsigned mode)
{
#if defined(HALLJOY_RUST_MAPPING)
    auto definition = GraphDefinition(curve);
    halljoy_curve_editor_set_mode(&definition, mode);
    ApplyGraphDefinition(curve, definition);
#else
    const auto newMode = static_cast<uint8_t>(mode != 0);
    if (curve.curveMode != newMode && newMode == 0)
        curve.cp1_w = curve.cp2_w = 0.5f;
    curve.curveMode = newMode;
#endif
    return curve;
}

// -----------------------------------------------------------------------------
// Active settings get/save
// -----------------------------------------------------------------------------
KeyDeadzone Ksp_GetActiveSettings()
{
    if (!Ksp_EditingUniqueKey())
    {
        KeyDeadzone ks{};
        ks.useUnique = true;
        ks.invert = Settings_GetInputInvert();
        ks.low = Settings_GetInputDeadzoneLow();
        ks.high = Settings_GetInputDeadzoneHigh();
        ks.antiDeadzone = Settings_GetInputAntiDeadzone();
        ks.outputCap = Settings_GetInputOutputCap();
        ks.cp1_x = Settings_GetInputBezierCp1X();
        ks.cp1_y = Settings_GetInputBezierCp1Y();
        ks.cp2_x = Settings_GetInputBezierCp2X();
        ks.cp2_y = Settings_GetInputBezierCp2Y();
        ks.cp1_w = Settings_GetInputBezierCp1W();
        ks.cp2_w = Settings_GetInputBezierCp2W();
        ks.curveMode = (uint8_t)Settings_GetInputCurveMode();
        return ks;
    }
    const auto key=KeySettings_Get(g_kspSelectedHid);
    unsigned pad=0,action=0;KeyDeadzone curve=key;
    if(KeySettingsPanel_ActiveBinding(&pad,&action) && KeySettings_GetBindingCurve(g_kspSelectedHid,pad,action,curve)) {
        curve.useUnique=true;curve.separateBindingCurves=key.separateBindingCurves;
        curve.useUniqueButtonThreshold=key.useUniqueButtonThreshold;curve.buttonPressThreshold=key.buttonPressThreshold;
    }
    return curve;
}

void Ksp_SaveActiveSettings(const KeyDeadzone& in)
{
    Ksp_GraphCancelSelectionFade();
    KeyDeadzone ks = NormalizeForStorage(in);

    const auto old = Ksp_GetActiveSettings();
#if defined(HALLJOY_RUST_MAPPING)
    const auto before = GraphDefinition(old), after = GraphDefinition(ks);
    halljoy_curve_history_record(HistoryRevision(), Ksp_CurveHistoryTarget(),
        GraphCaptureActive(), &before, &after);
#else
    if (!SameKs(old, ks))
    {
        UndoHistory& hist = HistForActiveTarget();
        bool cap = GraphCaptureActive();

        if (cap)
        {
            if (!hist.inContinuousCapture)
            {
                Hist_PushUndo(hist, old);
                Hist_ClearRedo(hist);
                hist.inContinuousCapture = true;
            }
        }
        else
        {
            hist.inContinuousCapture = false;
            Hist_PushUndo(hist, old);
            Hist_ClearRedo(hist);
        }
    }

#endif
    ApplyToStorage_NoUndo(ks);
}

#if defined(HALLJOY_RUST_MAPPING)
bool KeySettingsPanel_TestRustCurveHistory()
{
    // This entry point runs before the app loads profiles or creates its window.
    const auto selected = g_kspSelectedHid;
    const auto savedKey = KeySettings_Get(4);
    g_kspSelectedHid = 0;
    const auto savedGlobal = Ksp_GetActiveSettings();
    halljoy::profile_runtime::Changed();

    auto global = savedGlobal;
    global.low = 0.1f;
    global.high = 0.9f;
    global.antiDeadzone = 0.1f;
    global.outputCap = 0.8f;
    global.curveMode = 1;
    Ksp_SaveActiveSettings(global);

    auto key = global;
    key.useUnique = true;
    key.outputCap = 0.9f;
    KeySettings_Set(4, key);
    g_kspSelectedHid = 4;
    bool ok = Ksp_CurveHistoryAvailable() == 0;
    auto edit = Ksp_CurveWithMode(Ksp_GetActiveSettings(), 0);
    edit.outputCap = 0.7f;
    Ksp_SaveActiveSettings(edit);
    auto threshold = KeySettings_Get(4);
    threshold.useUniqueButtonThreshold = true;
    threshold.buttonPressThreshold = 0.25f;
    KeySettings_Set(4, threshold);
    ok &= Ksp_CurveHistoryAvailable() == 1 && Ksp_Undo();
    auto restored = Ksp_GetActiveSettings();
    ok &= std::fabs(restored.outputCap - 0.9f) < 1e-5f && restored.curveMode == 1 &&
        restored.useUniqueButtonThreshold && std::fabs(restored.buttonPressThreshold - 0.25f) < 1e-5f;
    ok &= Ksp_CurveHistoryAvailable() == 2 && Ksp_Redo();
    restored = Ksp_GetActiveSettings();
    ok &= std::fabs(restored.outputCap - 0.7f) < 1e-5f && restored.curveMode == 0;
    g_kspSelectedHid = 0;
    ok &= Ksp_CurveHistoryAvailable() == 1 && std::fabs(Ksp_GetActiveSettings().outputCap - 0.8f) < 1e-5f;
    halljoy::profile_runtime::Changed();
    ok &= Ksp_CurveHistoryAvailable() == 0 && !Ksp_Undo();
    ApplyToStorage_NoUndo(savedGlobal);
    KeySettings_Set(4, savedKey);
    g_kspSelectedHid = selected;
    return ok;
}
#endif

// -----------------------------------------------------------------------------
// Sync UI
// -----------------------------------------------------------------------------
static void ComputeYMinMaxFromPointsLocal(const KeyDeadzone& ks, float& outYMin, float& outYMax)
{
    outYMin = std::min({ ks.antiDeadzone, ks.outputCap, ks.cp1_y, ks.cp2_y });
    outYMax = std::max({ ks.antiDeadzone, ks.outputCap, ks.cp1_y, ks.cp2_y });
    outYMin = std::clamp(outYMin, 0.0f, 1.0f);
    outYMax = std::clamp(outYMax, 0.0f, 1.0f);
    if (outYMax < outYMin) std::swap(outYMin, outYMax);
}

// IMPORTANT FIX:
// Previously this file estimated Min/Max using a non-rational cubic Bezier derivative,
// which diverges from the real curve (rational Bezier with weights).
// Now we compute Min/Max by sampling the SAME rational curve math as graph/backend.
static void ComputeYMinMaxFromRationalBezierLocal(const KeyDeadzone& ks, float& outYMin, float& outYMax)
{
    CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(ks);

    float yMin = 1.0f;
    float yMax = 0.0f;

    constexpr int N = 140;
    for (int i = 0; i <= N; ++i)
    {
        float t = (float)i / (float)N;
        CurveMath::Vec2 p = CurveMath::EvalRationalBezier(c, t);
        yMin = std::min(yMin, p.y);
        yMax = std::max(yMax, p.y);
    }

    outYMin = std::clamp(yMin, 0.0f, 1.0f);
    outYMax = std::clamp(yMax, 0.0f, 1.0f);
    if (outYMax < outYMin) std::swap(outYMin, outYMax);
}

void Ksp_SyncUI()
{
    if (!g_kspParent) return;

    if (!GraphCaptureActive()) Ksp_EndCurveHistoryGesture();

    // Hidden child controls back the retained surface. WM_SETREDRAW(TRUE)
    // would add WS_VISIBLE and expose a second native face. These synchronous
    // updates already coalesce invalidation until the message loop paints.
    HWND controls[] = { g_kspChkUnique, g_kspChkInvert, g_kspTxtInfo, g_kspComboMode };

    if (Ksp_IsKeySelected())
    {
        if (!KeySettingsPanel_CustomControlsEnabled())
            ShowWindow(g_kspChkUnique, SW_SHOW);
        bool on = Ksp_IsOverrideOnForKey();
        KspToggle_Sync(g_kspChkUnique, on, false); // animate on selection change too
    }
    else
    {
        KspToggle_Sync(g_kspChkUnique, false, true);
        if (!KeySettingsPanel_CustomControlsEnabled())
            ShowWindow(g_kspChkUnique, SW_HIDE);
    }

    KeyDeadzone ks = Ksp_GetActiveSettings();
    KspToggle_Sync(g_kspChkInvert, ks.invert, false); // animate on selection change too

    if (g_kspComboMode)
        PremiumCombo::SetCurSel(g_kspComboMode, (int)Ksp_GetActiveMode(), false);

    float shownAnti = 0.0f, shownCap = 1.0f;
    if (Ksp_GetActiveMode() == KspGraphMode::LinearSegments)
        ComputeYMinMaxFromPointsLocal(ks, shownAnti, shownCap);
    else
        ComputeYMinMaxFromRationalBezierLocal(ks, shownAnti, shownCap);

    auto pct = [](float f) { return f * 100.0f; };

    wchar_t buf[256]{};
    if (!Ksp_IsKeySelected())
        swprintf_s(buf, UiText(L"Global | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%"),
            pct(ks.low), pct(ks.high), pct(shownAnti), pct(shownCap));
    else if (!Ksp_EditingUniqueKey())
        swprintf_s(buf, UiText(L"Editing Global via Key 0x%02X | Min: %.1f%% | Max: %.1f%%"),
            g_kspSelectedHid, pct(shownAnti), pct(shownCap));
    else
        swprintf_s(buf, UiText(L"Key 0x%02X | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%"),
            g_kspSelectedHid, pct(ks.low), pct(ks.high), pct(shownAnti), pct(shownCap));

    if (g_kspTxtInfo)
        SetWindowTextW(g_kspTxtInfo, buf);

    for (HWND h : controls)
        if (h && IsWindowVisible(h)) RedrawNoErase(h);
    if (KeySettingsPanel_CustomControlsEnabled() && g_kspParent)
        InvalidateRect(g_kspParent, nullptr, FALSE);
}

void Ksp_RequestSave(HWND parent)
{
    GlobalProfiles_SetDirty(true);
    if (g_hPageGlobal && IsWindow(g_hPageGlobal))
        PostMessageW(g_hPageGlobal, WM_APP_GLOBAL_PROFILE_DIRTY, 0, 0);

    HWND root = GetAncestor(parent, GA_ROOT);
    if (root) PostMessageW(root, WM_APP_REQUEST_SAVE, 0, 0);
}
