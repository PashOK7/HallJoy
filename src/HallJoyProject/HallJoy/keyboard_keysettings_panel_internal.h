#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX

#include <windows.h>
#include <cstdint>
#include <vector>

#include <objidl.h>
#include <gdiplus.h>

#include "key_settings.h"
#include "display_pacer.h"

#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_curve_graph.h"

inline HallJoyCurveGraphDefinition GraphDefinition(const KeyDeadzone& curve)
{
    return {{{curve.low, curve.antiDeadzone}, {curve.cp1_x, curve.cp1_y},
        {curve.cp2_x, curve.cp2_y}, {curve.high, curve.outputCap}},
        {curve.cp1_w, curve.cp2_w}, curve.curveMode == 1 ? 1u : 0u, curve.invert ? 1u : 0u};
}

inline void ApplyGraphDefinition(KeyDeadzone& curve, const HallJoyCurveGraphDefinition& definition)
{
    curve.low = definition.points[0].x;
    curve.antiDeadzone = definition.points[0].y;
    curve.cp1_x = definition.points[1].x;
    curve.cp1_y = definition.points[1].y;
    curve.cp2_x = definition.points[2].x;
    curve.cp2_y = definition.points[2].y;
    curve.high = definition.points[3].x;
    curve.outputCap = definition.points[3].y;
    curve.cp1_w = definition.weights[0];
    curve.cp2_w = definition.weights[1];
    curve.curveMode = static_cast<uint8_t>(definition.linear);
    curve.invert = definition.invert != 0;
}
#endif

static constexpr int KSP_ID_UNIQUE = 6001;
static constexpr int KSP_ID_INVERT = 6002;
static constexpr int KSP_ID_CURVE = 6004;
static constexpr int KSP_ID_MODE = 6005;

// New profile/preset ID
static constexpr int KSP_ID_PROFILE = 6006;

extern HWND     g_kspParent;
extern uint16_t g_kspSelectedHid;

extern HWND g_kspChkUnique;
extern HWND g_kspChkInvert;
extern HWND g_kspTxtInfo;
extern HWND g_kspLblCurve;
extern HWND g_kspComboCurve;
extern HWND g_kspLblMode;
extern HWND g_kspComboMode;
extern HWND g_kspLblProfile;
extern HWND g_kspComboProfile;

bool KeySettingsPanel_CustomControlsEnabled();

// toggle animation shared state (stored as a window property on the BUTTON HWND)
static constexpr const wchar_t* KSP_TOGGLE_ANIM_PROP = L"KspToggleAnimPtr";

struct KspToggleAnimState
{
    halljoy::display_pacer::FrameTimer frames;
    float t = 0.0f;            // current [0..1]
    float from = 0.0f;         // anim start
    float to = 0.0f;           // anim target
    DWORD startTick = 0;
    DWORD durationMs = 140;
    bool running = false;

    bool initialized = false;  // first BM_SETCHECK sets without animation
    bool checked = false;      // last known target state
};

// NEW: Curve Morph Animation State
struct KspCurveMorphState
{
    bool running = false;
    DWORD startTick = 0;
    DWORD durationMs = 250; // morph duration

    // Snapshot of curve BEFORE change
    KeyDeadzone fromKs{};
    // Snapshot of curve AFTER change (target)
    KeyDeadzone toKs{};
};

extern KspCurveMorphState g_kspMorph;

// Triggers morph animation from current visual state to 'newKs'.
// If 'animate' is false, snaps immediately.
void Ksp_StartCurveMorph(const KeyDeadzone& newKs, bool animate = true, bool keepSelectionFade = false);
// Transient retained-graph crossfade, using the existing graph animation timer.
bool Ksp_GraphBeginSelectionFade();
bool Ksp_GraphSelectionFadeRunning();
void Ksp_GraphCancelSelectionFade();

// Returns currently interpolated curve for drawing.
// If not animating, returns target (active) settings.
KeyDeadzone Ksp_GetVisualCurve();

bool      Ksp_IsKeySelected();
bool      Ksp_IsOverrideOnForKey();
bool      Ksp_EditingUniqueKey();

enum class KspGraphMode : int { SmoothBezier = 0, LinearSegments = 1 };
KspGraphMode Ksp_GetActiveMode();
KeyDeadzone Ksp_CurveWithMode(KeyDeadzone curve, unsigned mode);
uint32_t Ksp_CurveHistoryTarget();
unsigned Ksp_CurveHistoryAvailable();
void Ksp_EndCurveHistoryGesture();
bool Ksp_Undo();
bool Ksp_Redo();

// Retained-only background curves for other currently bound gamepad actions.
void Ksp_CollectBackgroundCurves(std::vector<KeyDeadzone>& out);
KeyDeadzone Ksp_GetActiveSettings();
void        Ksp_SaveActiveSettings(const KeyDeadzone& ks);
void        Ksp_LimitControlPointXs(KeyDeadzone& ks);
void        Ksp_SyncUI();
void        Ksp_RequestSave(HWND parent);

bool Ksp_GraphHandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam);
void Ksp_GraphDraw(HDC hdc, const RECT& rc);
void Ksp_InvalidateCurveFeedback(HWND parent);

bool Ksp_StyleHandleDrawItem(const DRAWITEMSTRUCT* dis);
bool Ksp_StyleHandleMeasureItem(MEASUREITEMSTRUCT* mis);

void Ksp_StyleInstallCombo(HWND hCombo);
