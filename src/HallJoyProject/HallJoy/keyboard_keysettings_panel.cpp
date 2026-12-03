#include "ui_language_win32.h"
// keyboard_keysettings_panel.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <commctrl.h>
#include <cstdint>
#include <algorithm>
#include <cmath>
#include <vector>
#include <string>
#include <functional>

#include "keyboard_keysettings_panel.h"
#include "keyboard_keysettings_panel_internal.h"
#include "win_util.h"
#include "ui_theme.h"
#include "settings.h"
#include "key_settings.h"
#include "keyboard_profiles.h"
#include "custom_page_controls.h"
#include "binding_actions.h"
#include "bindings.h"
#include "remap_icons.h"
#include "backend_curve.h"
#include "profile_runtime_gate.h"
#include "keychron_onboard_backend.h"
#include "keychron_onboard_client.h"

#include "premium_combo.h"

static int S(HWND hwnd, int px) { return WinUtil_ScalePx(hwnd, px); }

HWND     g_kspParent = nullptr;
uint16_t g_kspSelectedHid = 0;

HWND g_kspChkUnique = nullptr;
HWND g_kspChkInvert = nullptr;
HWND g_kspTxtInfo = nullptr;

HWND g_kspLblMode = nullptr;
HWND g_kspComboMode = nullptr;

HWND g_kspLblProfile = nullptr;
HWND g_kspComboProfile = nullptr;

static std::vector<KeyboardProfiles::ProfileInfo> g_profileList;
static bool g_kspCustomControls = false;
static int g_kspFacePress = 0;
static constexpr UINT WM_APP_CONFIG_MARK_SURFACE_DIRTY = WM_APP + 123;

KspCurveMorphState g_kspMorph;
static constexpr UINT_PTR MORPH_TIMER_ID = 7777;

bool Ksp_Undo();
bool Ksp_Redo();

static RECT Ksp_UniqueToggleRect(HWND parent);
static RECT Ksp_InvertToggleRect(HWND parent);
static RECT Ksp_InfoRect(HWND parent);
static RECT Ksp_ModeLabelRect(HWND parent);
static RECT Ksp_ProfileLabelRect(HWND parent);
static RECT Ksp_ModeComboRect(HWND parent);
static RECT Ksp_ProfileComboRect(HWND parent);
static RECT Ksp_ResetCurveRect(HWND parent);
static RECT Ksp_ToggleSwitchRect(HWND parent, const RECT& row);
static RECT Ksp_ToViewRect(HWND parent, RECT rc);
static bool Ksp_PointInRect(const RECT& rc, POINT pt);
static void Ksp_InvalidateCustomControls();
static void Ksp_DrawToggleRow(HWND parent, HDC hdc, Gdiplus::Graphics& g, const RECT& rc, HWND hBtn, const wchar_t* label, bool checked, bool enabled);
static void Ksp_DrawResetCurveButton(HWND parent, Gdiplus::Graphics& g, const RECT& rc, bool hot, bool pressed, bool enabled);

// "Reset curve" button: mouse-only custom control next to the Preset combo.
static bool g_kspResetHot = false;
static bool g_kspResetPressed = false;
// Hovered Save/Revert icon of the retained Preset combo face.
static PremiumCombo::ExtraIconKind g_kspProfileIconHot = PremiumCombo::ExtraIconKind::None;

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeySettingsPanel_TestButtonThreshold(HWND page);
#endif
namespace {
struct CurveActionTarget { unsigned pad,action; };
unsigned g_curvePad=0,g_curveAction=255;
std::vector<CurveActionTarget> BoundCurveActions() {
    std::vector<CurveActionTarget> result;
    if(!g_kspSelectedHid)return result;
    for(int pad=0;pad<Settings_GetVirtualGamepadCount();++pad) {
        BindAction actions[25]{};
        const int count=std::min(25,BindingActions_CollectByHidForPad(pad,g_kspSelectedHid,actions,25));
        for(int i=0;i<count;++i)if((unsigned)actions[i]<25)result.push_back({(unsigned)pad,(unsigned)actions[i]});
    }
    return result;
}
bool BindingFirmwareNotice() {
    return g_kspSelectedHid && KeySettings_Get(g_kspSelectedHid).useUnique &&
        KeySettings_Get(g_kspSelectedHid).separateBindingCurves && KeychronOnboard_OwnsOutput() &&
        (halljoy::k4_onboard::K4FirmwareBindingCurves().load()==0 || *KeychronOnboard_ProfileNotice());
}
bool ShowSeparateCurveToggle() {
    if(!g_kspSelectedHid)return false;
    const auto key=KeySettings_Get(g_kspSelectedHid);
    return key.useUnique && (key.separateBindingCurves || BoundCurveActions().size()>1);
}
void RefreshCurveLayout(HWND parent) {
    RECT client{};GetClientRect(parent,&client);
    SendMessageW(parent,WM_SIZE,0,MAKELPARAM(client.right,client.bottom));
    Ksp_InvalidateCustomControls();
}
}
bool KeySettingsPanel_ActiveBinding(unsigned* pad,unsigned* action) {
    if(!g_kspSelectedHid)return false;
    const auto key=KeySettings_Get(g_kspSelectedHid);
    if(!key.useUnique || !key.separateBindingCurves)return false;
    const auto actions=BoundCurveActions();if(actions.empty())return false;
    const auto found=std::find_if(actions.begin(),actions.end(),[](const auto& a){return a.pad==g_curvePad && a.action==g_curveAction;});
    if(found==actions.end()){g_curvePad=actions.front().pad;g_curveAction=actions.front().action;}
    if(pad)*pad=g_curvePad;if(action)*action=g_curveAction;return true;
}
void Ksp_CollectBackgroundCurves(std::vector<KeyDeadzone>& out) {
    out.clear();
    unsigned pad=0,action=0;
    if(!KeySettingsPanel_ActiveBinding(&pad,&action))return;
    const auto shared=KeySettings_Get(g_kspSelectedHid);
    const auto curves=KeySettings_CaptureBindingCurves();
    for(const auto& target:BoundCurveActions()) {
        if(target.pad==pad && target.action==action)continue;
        KeyDeadzone curve=shared;
        KeySettings_FindBindingCurve(*curves,g_kspSelectedHid,target.pad,target.action,curve);
        // Match the editor's inherited-key fallback for newly added assignments.
        curve.useUnique=true;
        out.push_back(curve);
    }
}
bool StoredSeparateMode() {
    return g_kspSelectedHid && KeySettings_Get(g_kspSelectedHid).separateBindingCurves && !BoundCurveActions().empty();
}
int KeySettingsPanel_GraphWidthPx(HWND parent) {
    if(!StoredSeparateMode())return S(parent,520);
    RECT client{};GetClientRect(parent,&client);
    return std::max(S(parent,200),std::min(S(parent,520),(int)client.right-S(parent,96)));
}
int KeySettingsPanel_GraphExtraHeightPx(HWND parent) {
    return StoredSeparateMode()?std::max(0,(int)BoundCurveActions().size()*S(parent,36)-S(parent,160)):0;
}
int KeySettingsPanel_SeparateCurveSectionHeightPx(HWND parent) {
    return ShowSeparateCurveToggle()?S(parent,BindingFirmwareNotice()?56:28):0;
}
bool KeySettingsPanel_ShowButtonThreshold() {
    unsigned action=0;return !KeySettingsPanel_ActiveBinding(nullptr,&action) || action>=10;
}
float KeySettingsPanel_ApplySelectedCurve(float raw) {
    unsigned pad=0,action=0;
    return KeySettingsPanel_ActiveBinding(&pad,&action)
        ? BackendCurve_ApplyForBinding(g_kspSelectedHid,pad,action,raw)
        : BackendCurve_ApplyByHid(g_kspSelectedHid,raw);
}

// ---------- Helpers ----------
static bool NearlyEq(float a, float b, float eps = 1e-4f)
{
    return std::fabs(a - b) <= eps;
}

static bool IsSameCurve(const KeyDeadzone& a, const KeyDeadzone& b)
{
    if (a.invert != b.invert) return false;
    if (a.curveMode != b.curveMode) return false;

    if (!NearlyEq(a.low, b.low)) return false;
    if (!NearlyEq(a.high, b.high)) return false;
    if (!NearlyEq(a.antiDeadzone, b.antiDeadzone)) return false;
    if (!NearlyEq(a.outputCap, b.outputCap)) return false;

    if (!NearlyEq(a.cp1_x, b.cp1_x)) return false;
    if (!NearlyEq(a.cp1_y, b.cp1_y)) return false;
    if (!NearlyEq(a.cp2_x, b.cp2_x)) return false;
    if (!NearlyEq(a.cp2_y, b.cp2_y)) return false;

    if (!NearlyEq(a.cp1_w, b.cp1_w)) return false;
    if (!NearlyEq(a.cp2_w, b.cp2_w)) return false;

    return true;
}

// Straight, evenly distributed curve between the current endpoints. Deadzones,
// anti-deadzone, output cap, invert and curve mode are preserved; only the
// control points move onto the P0->P3 line at 1/3 and 2/3. Collinear control
// points give an exact straight line in both Smooth and Linear modes.
static KeyDeadzone UniformCurveFor(const KeyDeadzone& ks)
{
    KeyDeadzone out = ks;
    const float dx = ks.high - ks.low;
    const float dy = ks.outputCap - ks.antiDeadzone;
    out.cp1_x = ks.low + dx / 3.0f;
    out.cp1_y = ks.antiDeadzone + dy / 3.0f;
    out.cp2_x = ks.low + dx * 2.0f / 3.0f;
    out.cp2_y = ks.antiDeadzone + dy * 2.0f / 3.0f;
    // Neutral weights for the active mode (Smooth uses 0.5 on mode switch).
    out.cp1_w = out.cp2_w = (ks.curveMode == 0) ? 0.5f : 1.0f;
    return out;
}

static bool IsUniformCurve(const KeyDeadzone& ks)
{
    const KeyDeadzone u = UniformCurveFor(ks);
    constexpr float eps = 1e-3f;
    return NearlyEq(ks.cp1_x, u.cp1_x, eps) && NearlyEq(ks.cp1_y, u.cp1_y, eps) &&
        NearlyEq(ks.cp2_x, u.cp2_x, eps) && NearlyEq(ks.cp2_y, u.cp2_y, eps) &&
        NearlyEq(ks.cp1_w, u.cp1_w, eps) && NearlyEq(ks.cp2_w, u.cp2_w, eps);
}

// Returns preset index in g_profileList, or -1 if none.
static int FindFirstMatchingPresetIndex(const KeyDeadzone& currentKs)
{
    for (int i = 0; i < (int)g_profileList.size(); ++i)
    {
        KeyDeadzone pKs{};
        if (KeyboardProfiles::LoadPreset(g_profileList[i].path, pKs))
        {
            if (IsSameCurve(currentKs, pKs))
                return i; // first match
        }
    }
    return -1;
}

static void RefreshProfileCombo()
{
    if (!g_kspComboProfile) return;

    KeyboardProfiles::RefreshList(g_profileList);

    PremiumCombo::Clear(g_kspComboProfile);

    // Add presets
    for (int i = 0; i < (int)g_profileList.size(); ++i)
    {
        int idx = PremiumCombo::AddString(g_kspComboProfile, g_profileList[i].name.c_str());
        PremiumCombo::SetItemButtonKind(g_kspComboProfile, idx, PremiumCombo::ItemButtonKind::Rename);
        PremiumCombo::SetItemButtonKind(g_kspComboProfile, idx, PremiumCombo::ItemButtonKind::Delete);
    }

    // Add create new row (last, starts with '+', PremiumCombo logic uses that)
    PremiumCombo::AddUiString(g_kspComboProfile, L"+ Create New Preset...");
}

// This is the exact behavior you requested:
// - On key selection change:
//    * auto-select first matching preset
//    * else show placeholder "Custom" (curSel=-1)
//    * never show Save icon in Custom state
static void ApplyAutoPresetOrCustom_OnKeySelection(const KeyDeadzone& ks)
{
    if (!g_kspComboProfile) return;

    int matchIdx = FindFirstMatchingPresetIndex(ks);

    if (matchIdx >= 0)
    {
        PremiumCombo::SetCurSel(g_kspComboProfile, matchIdx, false);

        KeyboardProfiles::SetActiveProfileName(g_profileList[matchIdx].name);
        KeyboardProfiles::SetDirty(false);

        PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
        return;
    }

    // Custom (no matching preset)
    PremiumCombo::SetCurSel(g_kspComboProfile, -1, false);
    KeyboardProfiles::SetActiveProfileName(L"");
    KeyboardProfiles::SetDirty(false);

    // NO save icon in Custom state (user must create new preset)
    PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
}

// During editing (not selection): keep current selection as-is.
// If a preset is selected, we can show Save icon when curve differs.
// If Custom (curSel==-1), we never show Save icon.
static void UpdateDirtyIcon_ForCurrentSelection(const KeyDeadzone& ks)
{
    if (!g_kspComboProfile) return;

    int sel = PremiumCombo::GetCurSel(g_kspComboProfile);
    int count = PremiumCombo::GetCount(g_kspComboProfile);
    bool isCreateRow = (count > 0 && sel == count - 1);

    if (sel < 0 || isCreateRow)
    {
        // Custom (no selection) or create row: no save icon
        KeyboardProfiles::SetDirty(false);
        PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
        return;
    }

    if (sel >= 0 && sel < (int)g_profileList.size())
    {
        KeyDeadzone pKs{};
        if (!KeyboardProfiles::LoadPreset(g_profileList[sel].path, pKs))
        {
            KeyboardProfiles::SetDirty(false);
            PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
            return;
        }

        bool dirty = !IsSameCurve(ks, pKs);
        KeyboardProfiles::SetActiveProfileName(g_profileList[sel].name);
        KeyboardProfiles::SetDirty(dirty);

        // Unsaved edits of a saved preset: Save, and Revert to discard them.
        PremiumCombo::SetExtraIcon(g_kspComboProfile,
            dirty ? PremiumCombo::ExtraIconKind::SaveAndRevert : PremiumCombo::ExtraIconKind::None);
        return;
    }

    KeyboardProfiles::SetDirty(false);
    PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
}

static bool ToggleHitTest_SwitchOnly(HWND hBtn, POINT ptClient)
{
    RECT rc{};
    GetClientRect(hBtn, &rc);
    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 0 || h <= 0) return false;

    float sw = std::clamp((float)h * 1.55f, 36.0f, 54.0f);
    float sh = std::clamp((float)h * 0.78f, 18.0f, 28.0f);
    float sy = ((float)h - sh) * 0.5f;

    RECT r{};
    r.left = 0;
    r.right = (int)std::lround(sw);
    r.top = (int)std::lround(sy);
    r.bottom = (int)std::lround(sy + sh);

    return (ptClient.x >= r.left && ptClient.x < r.right && ptClient.y >= r.top && ptClient.y < r.bottom);
}

// ---------- Toggle animation helpers ----------
static KspToggleAnimState* ToggleAnim_Get(HWND hBtn)
{
    return (KspToggleAnimState*)GetPropW(hBtn, KSP_TOGGLE_ANIM_PROP);
}

static void ToggleAnim_Set(HWND hBtn, KspToggleAnimState* st)
{
    if (st) SetPropW(hBtn, KSP_TOGGLE_ANIM_PROP, (HANDLE)st);
    else RemovePropW(hBtn, KSP_TOGGLE_ANIM_PROP);
}

static float Clamp01(float v) { return std::clamp(v, 0.0f, 1.0f); }

static void ToggleAnim_Start(HWND hBtn, bool checked, bool animate)
{
    KspToggleAnimState* st = ToggleAnim_Get(hBtn);
    if (!st)
    {
        st = new KspToggleAnimState();
        ToggleAnim_Set(hBtn, st);
    }

    float target = checked ? 1.0f : 0.0f;

    if (!st->initialized || !animate)
    {
        st->initialized = true;
        st->checked = checked;
        st->t = target;
        st->from = target;
        st->to = target;
        st->running = false;
        st->startTick = GetTickCount();
        InvalidateRect(hBtn, nullptr, FALSE);
        Ksp_InvalidateCustomControls();
        return;
    }

    st->checked = checked;
    st->from = st->t;
    st->to = target;
    st->startTick = GetTickCount();
    st->durationMs = 140;
    st->running = true;

    SetTimer(hBtn, 1, 15, nullptr);
    InvalidateRect(hBtn, nullptr, FALSE);
    Ksp_InvalidateCustomControls();
}

static void ToggleAnim_Tick(HWND hBtn)
{
    KspToggleAnimState* st = ToggleAnim_Get(hBtn);
    if (!st || !st->running) { KillTimer(hBtn, 1); return; }

    DWORD now = GetTickCount();
    DWORD dt = now - st->startTick;
    float x = (st->durationMs > 0) ? (float)dt / (float)st->durationMs : 1.0f;
    x = Clamp01(x);

    float s = x * x * (3.0f - 2.0f * x);
    st->t = st->from + (st->to - st->from) * s;

    if (x >= 1.0f - 1e-4f)
    {
        st->t = st->to;
        st->running = false;
        KillTimer(hBtn, 1);
    }
    InvalidateRect(hBtn, nullptr, FALSE);
    Ksp_InvalidateCustomControls();
}

static LRESULT CALLBACK ToggleSwitchOnly_SubclassProc(HWND hBtn, UINT msg, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR)
{
    switch (msg)
    {
    case WM_TIMER:
        if (wParam == 1) { ToggleAnim_Tick(hBtn); return 0; }
        break;

    case WM_LBUTTONDOWN:
    case WM_LBUTTONDBLCLK:
    {
        POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
        if (!ToggleHitTest_SwitchOnly(hBtn, pt)) { SetFocus(hBtn); return 0; }
        break;
    }

    case WM_SETCURSOR:
    {
        POINT pt{};
        GetCursorPos(&pt);
        ScreenToClient(hBtn, &pt);
        if (ToggleHitTest_SwitchOnly(hBtn, pt)) { SetCursor(LoadCursorW(nullptr, IDC_HAND)); return TRUE; }
        break;
    }

    case WM_NCDESTROY:
    {
        KillTimer(hBtn, 1);
        if (auto* st = ToggleAnim_Get(hBtn)) { ToggleAnim_Set(hBtn, nullptr); delete st; }
        RemoveWindowSubclass(hBtn, ToggleSwitchOnly_SubclassProc, 2);
        break;
    }
    }
    return DefSubclassProc(hBtn, msg, wParam, lParam);
}

// ---------- Morphing Implementation ----------
static float Lerp(float a, float b, float t) { return a + (b - a) * t; }

static float EaseInOut(float t)
{
    t = Clamp01(t);
    return t < 0.5f ? 4.0f * t * t * t : 1.0f - powf(-2.0f * t + 2.0f, 3.0f) / 2.0f;
}

static void StopMorphTimer()
{
    if (g_kspParent) KillTimer(g_kspParent, MORPH_TIMER_ID);
}

void Ksp_StartCurveMorph(const KeyDeadzone& newKs, bool animate, bool keepSelectionFade)
{
    if(!keepSelectionFade)Ksp_GraphCancelSelectionFade();
    KeyDeadzone visualNow = Ksp_GetVisualCurve();

    g_kspMorph.fromKs = visualNow;
    g_kspMorph.toKs = newKs;

    if (!animate)
    {
        g_kspMorph.running = false;
        g_kspMorph.fromKs = newKs;
        StopMorphTimer();
    }
    else
    {
        g_kspMorph.running = true;
        g_kspMorph.startTick = GetTickCount();
        g_kspMorph.durationMs = 250;
        if (g_kspParent) SetTimer(g_kspParent, MORPH_TIMER_ID, 15, nullptr);
    }

    if (g_kspParent)
    {
        RECT gr{};
        if (KeySettingsPanel_GetGraphRect(g_kspParent, &gr))
            InvalidateRect(g_kspParent, &gr, FALSE);
    }
}

KeyDeadzone Ksp_GetVisualCurve()
{
    if (!g_kspMorph.running)
        return Ksp_GetActiveSettings();

    DWORD now = GetTickCount();
    DWORD dt = now - g_kspMorph.startTick;
    float t = (g_kspMorph.durationMs > 0) ? (float)dt / (float)g_kspMorph.durationMs : 1.0f;
    t = Clamp01(t);

    if (t >= 1.0f)
    {
        g_kspMorph.running = false;
        StopMorphTimer();
        return g_kspMorph.toKs;
    }

    float e = EaseInOut(t);

    const KeyDeadzone& a = g_kspMorph.fromKs;
    const KeyDeadzone& b = g_kspMorph.toKs;

    KeyDeadzone out = b;
    out.low = Lerp(a.low, b.low, e);
    out.high = Lerp(a.high, b.high, e);
    out.antiDeadzone = Lerp(a.antiDeadzone, b.antiDeadzone, e);
    out.outputCap = Lerp(a.outputCap, b.outputCap, e);
    out.cp1_x = Lerp(a.cp1_x, b.cp1_x, e);
    out.cp1_y = Lerp(a.cp1_y, b.cp1_y, e);
    out.cp2_x = Lerp(a.cp2_x, b.cp2_x, e);
    out.cp2_y = Lerp(a.cp2_y, b.cp2_y, e);
    out.cp1_w = Lerp(a.cp1_w, b.cp1_w, e);
    out.cp2_w = Lerp(a.cp2_w, b.cp2_w, e);

    return out;
}

// ---------- Logic ----------
static void EnsureOverrideOnForSelectedKey(HWND parent)
{
    if (!Ksp_IsKeySelected()) return;
    if (Ksp_IsOverrideOnForKey()) return;

    SendMessageW(g_kspChkUnique, BM_SETCHECK, BST_CHECKED, 0);
    ToggleAnim_Start(g_kspChkUnique, true, true);

    KeySettings_SetUseUnique(g_kspSelectedHid, true);
    RefreshCurveLayout(parent);
    Ksp_SyncUI();
    InvalidateRect(parent, nullptr, FALSE);
}

static void PromptNewPresetName(HWND owner, std::wstring& outName) { (void)owner; outName = L"New Preset"; }

void KeySettingsPanel_SetSelectedHid(uint16_t hid)
{
    KeySettingsPanel_CancelButtonThresholdDrag();
    Ksp_GraphCancelSelectionFade();
    KeyDeadzone visualNow = Ksp_GetVisualCurve();
    g_kspSelectedHid = hid;
    g_curvePad=0;g_curveAction=255;

    KeyDeadzone newTarget = Ksp_GetActiveSettings();

    ApplyAutoPresetOrCustom_OnKeySelection(newTarget);

    g_kspMorph.fromKs = visualNow;
    g_kspMorph.toKs = newTarget;
    g_kspMorph.running = true;
    g_kspMorph.startTick = GetTickCount();
    g_kspMorph.durationMs = 250;

    if (g_kspParent) SetTimer(g_kspParent, MORPH_TIMER_ID, 15, nullptr);

    Ksp_SyncUI();
    if (g_kspParent) InvalidateRect(g_kspParent, nullptr, FALSE);
}

void KeySettingsPanel_Create(HWND parent, HINSTANCE hInst)
{
    g_kspParent = parent;
    HFONT hFont = (HFONT)GetStockObject(DEFAULT_GUI_FONT);

    int x = S(parent, 12);
    int w = S(parent, 520);
    int toggleH = S(parent, 26);

    g_kspChkUnique = UiCreateWindow(L"BUTTON", L"Override curve settings for this key",
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX | BS_OWNERDRAW,
        x, S(parent, 12), w, toggleH, parent, (HMENU)(INT_PTR)KSP_ID_UNIQUE, hInst, nullptr);
    SendMessageW(g_kspChkUnique, WM_SETFONT, (WPARAM)hFont, TRUE);

    g_kspChkInvert = UiCreateWindow(L"BUTTON", L"Invert axis (press to release)",
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX | BS_OWNERDRAW,
        x, S(parent, 40), w, toggleH, parent, (HMENU)(INT_PTR)KSP_ID_INVERT, hInst, nullptr);
    SendMessageW(g_kspChkInvert, WM_SETFONT, (WPARAM)hFont, TRUE);

    SetWindowSubclass(g_kspChkUnique, ToggleSwitchOnly_SubclassProc, 2, 0);
    SetWindowSubclass(g_kspChkInvert, ToggleSwitchOnly_SubclassProc, 2, 0);

    ToggleAnim_Start(g_kspChkUnique, false, false);
    ToggleAnim_Start(g_kspChkInvert, false, false);

    SetWindowPos(g_kspChkUnique, nullptr, x, S(parent, 12), w, toggleH, SWP_NOZORDER);
    SetWindowPos(g_kspChkInvert, nullptr, x, S(parent, 40), w, toggleH, SWP_NOZORDER);

    g_kspTxtInfo = CreateWindowW(L"STATIC", L"",
        WS_CHILD | WS_VISIBLE, x, S(parent, 70), w, S(parent, 20), parent, nullptr, hInst, nullptr);
    SendMessageW(g_kspTxtInfo, WM_SETFONT, (WPARAM)hFont, TRUE);

    int yControls = S(parent, 252);
    const int labelGap = S(parent, 8);
    const int comboH = S(parent, 28);
    const int comboLeftNudge = S(parent, 8);
    const int modeLabelW = S(parent, 45);
    const int modeComboW = S(parent, 160);
    const int profileLabelW = S(parent, 64);
    const int profileComboW = S(parent, 200);

    int cx = x;
    g_kspLblMode = UiCreateWindow(L"STATIC", L"Mode:", WS_CHILD | WS_VISIBLE,
        cx, yControls + S(parent, 6), modeLabelW, S(parent, 20), parent, nullptr, hInst, nullptr);
    SendMessageW(g_kspLblMode, WM_SETFONT, (WPARAM)hFont, TRUE);
    cx += modeLabelW + labelGap - comboLeftNudge;

    g_kspComboMode = PremiumCombo::Create(parent, hInst,
        cx, yControls, modeComboW, comboH, KSP_ID_MODE, WS_CHILD | WS_VISIBLE | WS_TABSTOP);
    PremiumCombo::SetFont(g_kspComboMode, hFont, true);
    PremiumCombo::AddUiString(g_kspComboMode, L"Smooth (Bezier)");
    PremiumCombo::AddUiString(g_kspComboMode, L"Linear (Segments)");
    PremiumCombo::SetCurSel(g_kspComboMode, 1, false);
    PremiumCombo::SetDropMaxVisible(g_kspComboMode, 8);
    cx += modeComboW + S(parent, 20);

    g_kspLblProfile = UiCreateWindow(L"STATIC", L"Preset:", WS_CHILD | WS_VISIBLE,
        cx, yControls + S(parent, 6), profileLabelW, S(parent, 20), parent, nullptr, hInst, nullptr);
    SendMessageW(g_kspLblProfile, WM_SETFONT, (WPARAM)hFont, TRUE);
    cx += profileLabelW + labelGap - comboLeftNudge;

    g_kspComboProfile = PremiumCombo::Create(parent, hInst,
        cx, yControls, profileComboW, comboH, KSP_ID_PROFILE, WS_CHILD | WS_VISIBLE | WS_TABSTOP);
    PremiumCombo::SetFont(g_kspComboProfile, hFont, true);
    PremiumCombo::SetDropMaxVisible(g_kspComboProfile, 10);

    // NEW: placeholder text shown when curSel == -1
    PremiumCombo::SetPlaceholderText(g_kspComboProfile, L"Custom");

    RefreshProfileCombo();

    // initial: no key selected => use global curve, attempt to auto-match or show Custom
    ApplyAutoPresetOrCustom_OnKeySelection(Ksp_GetActiveSettings());

    KeySettingsPanel_SetSelectedHid(0);
}

void KeySettingsPanel_EnableCustomControls(bool enabled)
{
    g_kspCustomControls = enabled;

    // The retained page owns every closed-face pixel. PremiumCombo instances
    // remain alive only as popup/keyboard controllers and are normally hidden.
    HWND paintedByParent[] = {
        g_kspChkUnique, g_kspChkInvert, g_kspTxtInfo,
        g_kspLblMode, g_kspLblProfile
    };

    for (HWND h : paintedByParent)
    {
        if (!h || !IsWindow(h))
            continue;

        EnableWindow(h, enabled ? FALSE : TRUE);
        ShowWindow(h, enabled ? SW_HIDE : SW_SHOWNA);
        if (enabled)
        {
            SetWindowPos(h, nullptr, -32000, -32000, 1, 1,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }

    HWND nativeCombos[] = { g_kspComboMode, g_kspComboProfile };
    for (HWND h : nativeCombos)
    {
        if (!h || !IsWindow(h))
            continue;
        PremiumCombo::SetEnabled(h, true);
        EnableWindow(h, TRUE);
        ShowWindow(h, enabled ? SW_HIDE : SW_SHOWNA);
    }

    KeySettingsPanel_UpdateCustomControlsLayout(g_kspParent);
    Ksp_InvalidateCustomControls();
}

bool KeySettingsPanel_CustomControlsEnabled()
{
    return g_kspCustomControls;
}

void KeySettingsPanel_UpdateCustomControlsLayout(HWND parent)
{
    (void)parent;
}

void KeySettingsPanel_CancelComboFacePress()
{
    if (!g_kspFacePress) return;
    g_kspFacePress = 0;
    if (GetCapture() == g_kspParent) ReleaseCapture();
}

void KeySettingsPanel_CloseCustomPopups()
{
    KeySettingsPanel_CancelComboFacePress();
    KeySettingsPanel_CancelButtonThresholdDrag();
    HWND combos[] = { g_kspComboMode, g_kspComboProfile };
    for (HWND combo : combos)
    {
        if (!combo || !IsWindow(combo)) continue;
        PremiumCombo::ShowDropDown(combo, false);
        if (g_kspCustomControls)
            ShowWindow(combo, SW_HIDE);
    }
}


// A drag edits only its threshold. Never restore an old draft into a new profile.
namespace {
struct ButtonThresholdDrag {
    bool active = false;
    uint16_t hid = 0;
    float original = .1f;
    bool originalOverride = false;
    uint64_t revision = 0;
} g_buttonDrag;
RECT ButtonRow(HWND parent, int y, int height) {
    RECT rc{ S(parent,12), S(parent,y)-KeySettingsPanel_HeaderOffsetPx(parent)+KeySettingsPanel_GraphExtraHeightPx(parent),
        S(parent,532), S(parent,y+height)-KeySettingsPanel_HeaderOffsetPx(parent)+KeySettingsPanel_GraphExtraHeightPx(parent) };
    return rc;
}
bool ButtonOverride() {
    return !g_kspSelectedHid || KeySettings_Get(g_kspSelectedHid).useUniqueButtonThreshold;
}
void SetButtonThreshold(uint16_t hid, float value) {
    if (!hid) Settings_SetButtonPressThreshold(value);
    else {
        auto settings = KeySettings_Get(hid);
        settings.buttonPressThreshold = value;
        settings.useUniqueButtonThreshold = true;
        KeySettings_Set(hid, settings);
    }
}
void CancelButtonDrag() {
    if (!g_buttonDrag.active) return;
    const auto drag = g_buttonDrag;
    g_buttonDrag.active = false;
    if (drag.revision == halljoy::profile_runtime::revision.load(std::memory_order_acquire)) {
        if (!drag.hid) Settings_SetButtonPressThreshold(drag.original);
        else {
            auto settings=KeySettings_Get(drag.hid);
            settings.buttonPressThreshold=drag.original;
            settings.useUniqueButtonThreshold=drag.originalOverride;
            KeySettings_Set(drag.hid,settings);
        }
        if (g_kspParent) Ksp_RequestSave(g_kspParent);
    }
    if (g_kspParent && GetCapture() == g_kspParent) ReleaseCapture();
    Ksp_InvalidateCustomControls();
}
}
int KeySettingsPanel_ButtonThresholdSectionHeightPx(HWND parent) { return KeySettingsPanel_ShowButtonThreshold()?S(parent,140):0; }
float KeySettingsPanel_ButtonThreshold() {
    if (g_kspSelectedHid) {
        const auto ks = KeySettings_Get(g_kspSelectedHid);
        if (ks.useUniqueButtonThreshold) return ks.buttonPressThreshold;
    }
    return Settings_GetButtonPressThreshold();
}
void KeySettingsPanel_CancelButtonThresholdDrag() { CancelButtonDrag(); }
bool KeySettingsPanel_ButtonThresholdDragging() { return g_buttonDrag.active; }
static void DrawButtonThreshold(HWND parent, HDC hdc, Gdiplus::Graphics& g) {
    if(!KeySettingsPanel_ShowButtonThreshold())return;
    wchar_t label[180]{};
    const bool enabled = ButtonOverride();
    swprintf_s(label, UiText(enabled ? L"Gamepad button threshold: %.1f%%" : L"Global gamepad button threshold: %.1f%%"),
        KeySettingsPanel_ButtonThreshold()*100.0f);
    RECT text = ButtonRow(parent,310,22); text.right -= S(parent,90);
    CustomPage_DrawText(hdc,label,Ksp_ToViewRect(parent,text),UiTheme::Color_Text(),DT_SINGLELINE|DT_VCENTER);
    RECT reset = ButtonRow(parent,310,24); reset.left = reset.right-S(parent,82);
    CustomPage_DrawButton(g,hdc,Ksp_ToViewRect(parent,reset),UiCompose(L"Reset {0}", {L"10%"}),false,false,true);
    const RECT slider = Ksp_ToViewRect(parent,ButtonRow(parent,340,24));
    CustomPage_DrawSlider(g,parent,slider,1,1000,
        (int)std::lround(KeySettingsPanel_ButtonThreshold()*1000.0f));
    if (g_kspSelectedHid)
        Ksp_DrawToggleRow(parent,hdc,g,Ksp_ToViewRect(parent,ButtonRow(parent,374,24)),nullptr,
            UiText(L"Override button threshold for this key"),enabled,true);
    const bool oldK4 = KeychronOnboard_OwnsOutput() &&
        halljoy::k4_onboard::K4FirmwareButtonThresholds().load() == 0;
    const auto curve = Ksp_GetActiveSettings();
    const float maxOutput = std::max({curve.antiDeadzone,curve.outputCap,curve.cp1_y,curve.cp2_y});
    const auto hint = oldK4 ? UiCompose(L"K4 firmware update required for thresholds other than {0}.", {L"10%"}) :
        std::wstring(UiText(KeySettingsPanel_ButtonThreshold() > maxOutput
            ? L"This threshold is above the curve output: buttons cannot activate."
            : g_kspSelectedHid && !enabled ? L"Drag to set this key's threshold. Curve Override is independent."
            : L"After the curve. Digital buttons and D-pad only; sticks and triggers stay analog."));
    CustomPage_DrawText(hdc,hint,Ksp_ToViewRect(parent,ButtonRow(parent,410,25)),
        UiTheme::Color_TextMuted(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
}
static bool HandleButtonThresholdMouse(HWND parent, UINT msg, LPARAM lp) {
    if(!KeySettingsPanel_ShowButtonThreshold())return false;
    if (g_buttonDrag.active && (g_buttonDrag.hid != g_kspSelectedHid ||
        g_buttonDrag.revision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))) CancelButtonDrag();
    POINT pt{(short)LOWORD(lp),(short)HIWORD(lp)};
    const RECT slider = ButtonRow(parent,340,24);
    RECT reset = ButtonRow(parent,310,24); reset.left = reset.right-S(parent,82);
    const RECT toggle = Ksp_ToggleSwitchRect(parent,ButtonRow(parent,374,24));
    if (msg == WM_LBUTTONDOWN && g_kspSelectedHid && PtInRect(&toggle,pt)) {
        CancelButtonDrag();
        auto ks = KeySettings_Get(g_kspSelectedHid);
        ks.useUniqueButtonThreshold = !ks.useUniqueButtonThreshold;
        if (ks.useUniqueButtonThreshold) ks.buttonPressThreshold = Settings_GetButtonPressThreshold();
        KeySettings_Set(g_kspSelectedHid,ks);
        Ksp_RequestSave(parent); Ksp_InvalidateCustomControls(); return true;
    }
    if (msg == WM_LBUTTONDOWN && PtInRect(&reset,pt)) {
        CancelButtonDrag(); SetButtonThreshold(g_kspSelectedHid,.1f);
        Ksp_RequestSave(parent); Ksp_InvalidateCustomControls(); return true;
    }
    if (msg == WM_LBUTTONDOWN && PtInRect(&slider,pt)) {
        // Focus/capture setup can synchronously send cancel/focus messages.
        // Begin the draft only after those messages and successful capture.
        SetFocus(parent); SetCapture(parent);
        if (GetCapture()!=parent) return true;
        const auto stored=KeySettings_Get(g_kspSelectedHid);
        g_buttonDrag = {true,g_kspSelectedHid,
            g_kspSelectedHid?stored.buttonPressThreshold:Settings_GetButtonPressThreshold(),
            stored.useUniqueButtonThreshold,halljoy::profile_runtime::revision.load(std::memory_order_acquire)};
    } else if (!g_buttonDrag.active) return false;
    if (msg == WM_LBUTTONDOWN || msg == WM_MOUSEMOVE || msg == WM_LBUTTONUP) {
        SetButtonThreshold(g_buttonDrag.hid,
            CustomPage_SliderValueFromPoint(parent,slider,1,1000,pt.x)/1000.0f);
        Ksp_InvalidateCustomControls();
        if (msg == WM_LBUTTONUP) {
            g_buttonDrag.active=false;
            if (GetCapture()==parent) ReleaseCapture();
            Ksp_RequestSave(parent);
        }
        return true;
    }
    return false;
}

static RECT SeparateCurveToggleRect(HWND parent) {
    const int y=S(parent,40);
    return RECT{S(parent,12),y,S(parent,532),y+S(parent,26)};
}
static RECT CurveActionRect(HWND parent,unsigned row) {
    RECT graph{};KeySettingsPanel_GetGraphRect(parent,&graph);
    // GetGraphRect is viewport geometry; sidebar hit tests use content geometry.
    const int scroll=(int)(INT_PTR)GetPropW(parent,L"DD_ConfigScrollY");
    return RECT{graph.right+S(parent,8),graph.top+scroll+(int)row*S(parent,36),
        graph.right+S(parent,72),graph.top+scroll+(int)row*S(parent,36)+S(parent,32)};
}
static void DrawCurveActions(HWND parent,HDC hdc,Gdiplus::Graphics& g) {
    if(ShowSeparateCurveToggle())
        Ksp_DrawToggleRow(parent,hdc,g,Ksp_ToViewRect(parent,SeparateCurveToggleRect(parent)),nullptr,
            UiText(L"Separate curve for each gamepad action"),KeySettings_Get(g_kspSelectedHid).separateBindingCurves,true);
    if(BindingFirmwareNotice()) {
        const auto toggle=SeparateCurveToggleRect(parent);
        RECT notice{S(parent,12),toggle.top+S(parent,30),S(parent,532),toggle.top+S(parent,56)};
        const auto status=KeychronOnboard_ProfileNotice();
        CustomPage_DrawText(hdc,*status?status:UiText(L"Update K4 firmware to use distinct action curves."),Ksp_ToViewRect(parent,notice),
            UiTheme::Color_TextMuted(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
    }
    unsigned pad=0,action=0;if(!KeySettingsPanel_ActiveBinding(&pad,&action))return;
    const auto targets=BoundCurveActions();
    for(unsigned row=0;row<targets.size();++row) {
        const auto& target=targets[row];
        RECT rc=Ksp_ToViewRect(parent,CurveActionRect(parent,row));
        const bool selected=pad==target.pad && action==target.action;
        CustomPage_DrawRoundRect(g,rc,UiTheme::Color_ControlBg(),selected?UiTheme::Color_Accent():UiTheme::Color_Border(),4.f);
        RECT number=rc;number.right=number.left+S(parent,21);
        const auto caption=std::to_wstring(row+1)+(Settings_GetVirtualGamepadCount()>1?L"\nP"+std::to_wstring(target.pad+1):L"");
        CustomPage_DrawText(hdc,caption,number,UiTheme::Color_Text(),
            Settings_GetVirtualGamepadCount()>1?DT_CENTER|DT_WORDBREAK:DT_CENTER|DT_VCENTER|DT_SINGLELINE);
        RECT glyph=rc;glyph.left+=S(parent,23);glyph.right-=S(parent,3);glyph.top+=S(parent,2);glyph.bottom-=S(parent,2);
        for(int icon=0;icon<RemapIcons_Count();++icon)if((unsigned)RemapIcons_Get(icon).action==target.action) {
            RemapIcons_DrawGlyphAA(hdc,glyph,icon,selected,.08f,
                Settings_GetVirtualGamepadCount()>1?Bindings_GetPadStyleVariant(target.pad):0);break;
        }
    }
}
static bool HandleCurveActionsMouse(HWND parent,UINT msg,LPARAM lp) {
    // A graph/other slider drag keeps ownership even when crossing the selector.
    if(GetCapture()==parent)return false;
    POINT pt{(short)LOWORD(lp),(short)HIWORD(lp)};
    const RECT toggleSwitch=Ksp_ToggleSwitchRect(parent,SeparateCurveToggleRect(parent));
    const bool toggle=ShowSeparateCurveToggle() && PtInRect(&toggleSwitch,pt);
    int row=-1;
    if(KeySettingsPanel_ActiveBinding(nullptr,nullptr)) {
        const auto targets=BoundCurveActions();
        for(unsigned i=0;i<targets.size();++i){const auto rc=CurveActionRect(parent,i);if(PtInRect(&rc,pt)){row=(int)i;break;}}
    }
    if((msg==WM_MOUSEMOVE || msg==WM_SETCURSOR) && (toggle || row>=0)) {
        g_kspResetHot=false;g_kspResetPressed=false;
        SetCursor(LoadCursorW(nullptr,IDC_HAND));return true;
    }
    if(msg!=WM_LBUTTONDOWN || (!toggle && row<0))return false;
    KeySettingsPanel_CancelButtonThresholdDrag();KeySettingsPanel_CloseCustomPopups();
    bool selectionFade=false;
    if(toggle) {
        auto key=KeySettings_Get(g_kspSelectedHid);
        if(!key.separateBindingCurves)
            for(const auto& target:BoundCurveActions()) {
                KeyDeadzone existing{};
                if(!KeySettings_GetBindingCurve(g_kspSelectedHid,target.pad,target.action,existing))
                    KeySettings_SetBindingCurve(g_kspSelectedHid,target.pad,target.action,key);
            }
        key.separateBindingCurves=!key.separateBindingCurves;
        KeySettings_Set(g_kspSelectedHid,key);Ksp_RequestSave(parent);
    } else {
        const auto targets=BoundCurveActions();
        if(g_curvePad==targets[row].pad && g_curveAction==targets[row].action)return true;
        selectionFade=Ksp_GraphBeginSelectionFade();
        g_curvePad=targets[row].pad;g_curveAction=targets[row].action;
    }
    Ksp_StartCurveMorph(Ksp_GetActiveSettings(),false,selectionFade);
    if(selectionFade)SetTimer(parent,MORPH_TIMER_ID,15,nullptr);
    ApplyAutoPresetOrCustom_OnKeySelection(Ksp_GetActiveSettings());
    Ksp_SyncUI();RefreshCurveLayout(parent);return true;
}

const wchar_t* KeySettingsPanel_HelpAt(HWND parent, POINT point)
{
    RECT invert = Ksp_InvertToggleRect(parent);
    if (PtInRect(&invert, point)) return L"Help.Invert";
    RECT graph{};
    if (KeySettingsPanel_GetGraphRect(parent, &graph) && PtInRect(&graph, point)) return L"Help.Curve";
    return nullptr;
}

void KeySettingsPanel_DrawControls(HWND parent, HDC hdc)
{
    if (!g_kspCustomControls || !parent || !hdc)
        return;

    Gdiplus::Graphics g(hdc);
    g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHighQuality);

    if (Ksp_IsKeySelected())
    {
        Ksp_DrawToggleRow(parent, hdc, g, Ksp_ToViewRect(parent, Ksp_UniqueToggleRect(parent)), g_kspChkUnique,
            UiText(L"Override curve settings for this key"),
            Ksp_IsOverrideOnForKey(),
            true);
    }

    Ksp_DrawToggleRow(parent, hdc, g, Ksp_ToViewRect(parent, Ksp_InvertToggleRect(parent)), g_kspChkInvert,
        UiText(L"Invert axis (press to release)"),
        Ksp_GetActiveSettings().invert,
        true);

    wchar_t info[256]{};
    if (g_kspTxtInfo && IsWindow(g_kspTxtInfo))
        GetWindowTextW(g_kspTxtInfo, info, (int)_countof(info));
    CustomPage_DrawText(hdc, info, Ksp_ToViewRect(parent, Ksp_InfoRect(parent)), UiTheme::Color_Text(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    CustomPage_DrawText(hdc, UiText(L"Mode:"), Ksp_ToViewRect(parent, Ksp_ModeLabelRect(parent)), UiTheme::Color_Text(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    CustomPage_DrawText(hdc, UiText(L"Preset:"), Ksp_ToViewRect(parent, Ksp_ProfileLabelRect(parent)), UiTheme::Color_Text(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    auto drawCombo = [&](HWND combo, RECT rc, const wchar_t* placeholder)
    {
        rc = Ksp_ToViewRect(parent, rc);
        if (combo)
            PremiumCombo::PaintRetainedFace(combo, hdc, rc, false,
                combo == g_kspComboProfile ? g_kspProfileIconHot : PremiumCombo::ExtraIconKind::None);
        else
            CustomPage_DrawText(hdc, placeholder ? placeholder : L"", rc,
                UiTheme::Color_TextMuted(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    };
    drawCombo(g_kspComboMode, Ksp_ModeComboRect(parent), L"Linear (Segments)");
    drawCombo(g_kspComboProfile, Ksp_ProfileComboRect(parent), L"Custom");

    DrawCurveActions(parent,hdc,g);
    DrawButtonThreshold(parent,hdc,g);
    const bool resetEnabled = !IsUniformCurve(Ksp_GetActiveSettings());
    Ksp_DrawResetCurveButton(parent, g, Ksp_ToViewRect(parent, Ksp_ResetCurveRect(parent)),
        g_kspResetHot && resetEnabled, g_kspResetPressed && resetEnabled, resetEnabled);

}

#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "app_paths.h"
#include <fstream>
bool KeySettingsPanel_TestButtonThreshold(HWND page) {
    const float savedGlobal=Settings_GetButtonPressThreshold();
    const auto savedKey=KeySettings_Get(4);
    const auto savedHid=g_kspSelectedHid;
    bool ok=true;
    std::ofstream trace(AppPaths_DataRoot()+L"/button-threshold-ui-test.txt");
    auto check=[&](bool pass,unsigned step){ok &= pass;trace<<step<<"="<<pass<<" global="<<Settings_GetButtonPressThreshold()<<" key="<<KeySettings_Get(4).buttonPressThreshold<<" override="<<KeySettings_Get(4).useUniqueButtonThreshold<<" hid="<<g_kspSelectedHid<<" custom="<<g_kspCustomControls<<"\n";};
    auto mouse=[&](UINT msg,int x,int y) {
        const int scroll=(int)(INT_PTR)GetPropW(page,L"DD_ConfigScrollY");
        const int extra=KeySettingsPanel_GraphExtraHeightPx(page);
        SendMessageW(page,msg,0,MAKELPARAM(S(page,x),S(page,y)-KeySettingsPanel_HeaderOffsetPx(page)-scroll+extra));
    };
    KeySettingsPanel_SetSelectedHid(0);
    Settings_SetButtonPressThreshold(.1f);
    mouse(WM_LBUTTONDOWN,270,352);check(KeySettingsPanel_ButtonThresholdDragging(),1);
    check(Settings_GetButtonPressThreshold()>.45f && Settings_GetButtonPressThreshold()<.55f,2);
    KeySettingsPanel_CancelButtonThresholdDrag();
    check(Settings_GetButtonPressThreshold()==.1f,3);
    mouse(WM_LBUTTONDOWN,270,352);mouse(WM_LBUTTONUP,400,352);
    check(Settings_GetButtonPressThreshold()>.7f,4);
    KeySettingsPanel_SetSelectedHid(4);
    auto key=KeySettings_Get(4);key.useUnique=false;key.separateBindingCurves=false;key.useUniqueButtonThreshold=false;key.buttonPressThreshold=.37f;KeySettings_Set(4,key);
    const float globalBefore=Settings_GetButtonPressThreshold();
    mouse(WM_LBUTTONDOWN,270,352);
    check(KeySettingsPanel_ButtonThresholdDragging() && KeySettings_Get(4).useUniqueButtonThreshold &&
        !KeySettings_Get(4).useUnique && Settings_GetButtonPressThreshold()==globalBefore,5);
    KeySettingsPanel_CancelButtonThresholdDrag();
    check(!KeySettings_Get(4).useUniqueButtonThreshold && KeySettings_Get(4).buttonPressThreshold==.37f,12);
    mouse(WM_LBUTTONDOWN,500,322);mouse(WM_LBUTTONUP,500,322);
    check(KeySettings_Get(4).useUniqueButtonThreshold && KeySettings_Get(4).buttonPressThreshold==.1f &&
        !KeySettings_Get(4).useUnique && Settings_GetButtonPressThreshold()==globalBefore,13);
    mouse(WM_LBUTTONDOWN,24,386);mouse(WM_LBUTTONUP,24,386);
    check(!KeySettings_Get(4).useUniqueButtonThreshold,14);
    mouse(WM_LBUTTONDOWN,270,352);mouse(WM_LBUTTONUP,270,352);check(KeySettings_Get(4).useUniqueButtonThreshold,6);
    check(KeySettings_Get(4).useUniqueButtonThreshold && !KeySettings_Get(4).useUnique,7);
    mouse(WM_LBUTTONDOWN,270,352);mouse(WM_LBUTTONUP,270,352);
    const float keyValue=KeySettings_Get(4).buttonPressThreshold;
    check(keyValue>.45f && keyValue<.55f,8);
    KeySettings_SetUseUnique(4,true);
    KeyDeadzone preset{};preset.useUnique=true;preset.low=.2f;
    Ksp_SaveActiveSettings(preset);
    check(KeySettings_Get(4).useUniqueButtonThreshold && KeySettings_Get(4).buttonPressThreshold==keyValue,9);
    mouse(WM_LBUTTONDOWN,300,352);
    KeySettingsPanel_SetSelectedHid(0); // switching target cancels, never writes into global
    check(KeySettings_Get(4).buttonPressThreshold==keyValue,10);
    mouse(WM_LBUTTONDOWN,300,352);
    halljoy::profile_runtime::Changed();Settings_SetButtonPressThreshold(.25f);
    KeySettingsPanel_CancelButtonThresholdDrag();
    check(Settings_GetButtonPressThreshold()==.25f,11); // new profile is not rolled back
    Settings_SetButtonPressThreshold(savedGlobal);KeySettings_Set(4,savedKey);
    KeySettingsPanel_SetSelectedHid(savedHid);
    return ok;
}

bool KeySettingsPanel_TestBindingCurves(HWND page) {
    std::vector<std::pair<uint16_t,KeyDeadzone>> savedKeys;KeySettings_Enumerate(savedKeys);
    auto saved=KeySettings_Prepare(savedKeys);saved.bindings=KeySettings_CaptureBindingCurves();
    BindingsSnapshot before;Bindings_Capture(before);
    const auto savedHid=g_kspSelectedHid;const auto pads=Settings_GetVirtualGamepadCount();
    bool ok=true;std::ofstream trace(AppPaths_DataRoot()+L"/binding-curves-ui-test.txt");
    auto check=[&](bool pass,const char* name){ok &= pass;trace<<name<<"="<<pass<<"\n";};
    auto click=[&](RECT rc) {
        const int scroll=(int)(INT_PTR)GetPropW(page,L"DD_ConfigScrollY");
        const auto lp=MAKELPARAM((rc.left+rc.right)/2,(rc.top+rc.bottom)/2-scroll);
        SendMessageW(page,WM_LBUTTONDOWN,0,lp);SendMessageW(page,WM_LBUTTONUP,0,lp);
    };
    BindingsSnapshot test{};test.axes[0][1].plusHids[0]=4;
    test.buttons[0][0][0]=test.buttons[0][1][0]=test.buttons[1][0][0]=uint64_t{1}<<4;
    Bindings_Apply(test);Settings_SetVirtualGamepadCount(2);
    auto key=KeyDeadzone{};key.useUnique=true;key.low=0;key.high=1;key.outputCap=1;
    KeySettings_Set(4,key);KeySettingsPanel_SetSelectedHid(4);
    check(ShowSeparateCurveToggle() && !KeySettingsPanel_ActiveBinding(nullptr,nullptr),"eligible_off");
    std::vector<KeyDeadzone> backgrounds;
    Ksp_CollectBackgroundCurves(backgrounds);
    check(backgrounds.empty(),"shared_mode_has_no_background_curves");
    const auto unique=Ksp_UniqueToggleRect(page),separate=SeparateCurveToggleRect(page),invert=Ksp_InvertToggleRect(page);
    check(unique.bottom<=separate.top && separate.bottom<=invert.top &&
        invert.bottom<=Ksp_InfoRect(page).top,"separate_between_override_and_invert");
    click(Ksp_ToggleSwitchRect(page,SeparateCurveToggleRect(page)));
    check(KeySettings_Get(4).separateBindingCurves && BoundCurveActions().size()==4,"enabled_four_actions");
    Ksp_CollectBackgroundCurves(backgrounds);
    check(backgrounds.size()==3,"four_actions_show_three_background_curves");
    auto select=[&](unsigned pad,unsigned action) {
        const auto list=BoundCurveActions();
        for(unsigned i=0;i<list.size();++i)if(list[i].pad==pad && list[i].action==action){click(CurveActionRect(page,i));return true;}
        return false;
    };
    unsigned pad=99,action=99;
    check(select(0,3) && KeySettingsPanel_ActiveBinding(&pad,&action) && pad==0 && action==3,"select_axis_identity");
    auto curve=Ksp_GetActiveSettings();curve.outputCap=.35f;Ksp_SaveActiveSettings(curve);
    check(KeySettings_Get(4).outputCap==1 && !KeySettingsPanel_ShowButtonThreshold(),"axis_isolated_shared_curve_and_threshold_hidden");
    check(select(0,10) && KeySettingsPanel_ShowButtonThreshold(),"select_button_and_threshold");
    curve=Ksp_GetActiveSettings();curve.outputCap=.85f;curve.curveMode=0;Ksp_SaveActiveSettings(curve);
    KeyDeadzone other{};
    check(KeySettings_GetBindingCurve(4,0,3,other) && other.outputCap==.35f,"button_edit_preserves_axis");
    check(KeySettings_GetBindingCurve(4,1,10,other) && other.outputCap==1,"same_action_other_pad_isolated");
    check(Ksp_GetActiveMode()==KspGraphMode::SmoothBezier,"selected_action_mode");
    check(Ksp_Undo() && Ksp_GetActiveSettings().outputCap==1,"action_undo");
    check(KeySettings_GetBindingCurve(4,0,3,other) && other.outputCap==.35f,"undo_preserves_sibling");
    check(Ksp_Redo() && Ksp_GetActiveSettings().outputCap==.85f,"action_redo");
    const auto presetPath=AppPaths_DataRoot()+L"/binding-curve-test.ini";
    auto preset=Ksp_GetActiveSettings();preset.outputCap=.65f;
    KeyDeadzone loaded{};
    check(KeyboardProfiles::SavePreset(presetPath,preset) && KeyboardProfiles::LoadPreset(presetPath,loaded),"action_preset_file_roundtrip");
    Ksp_SaveActiveSettings(loaded);
    check(Ksp_GetActiveSettings().outputCap==.65f && KeySettings_GetBindingCurve(4,0,3,other) && other.outputCap==.35f,"preset_applies_selected_action_only");
    Ksp_Undo();
    BindingActions_RemoveFromPad(0,BindAction::Axis_LY_Plus,4);
    check(KeySettingsPanel_ActiveBinding(&pad,&action) && pad==0 && action==10 && Ksp_GetActiveSettings().outputCap==.85f,"binding_reorder_stable_identity");
    BindingActions_AppendForPad(0,BindAction::Btn_X,4);BindingActions_AppendForPad(0,BindAction::Btn_Y,4);
    check(BoundCurveActions().size()==5 && KeySettingsPanel_GraphExtraHeightPx(page)>0,"fifth_action_shared_page_scroll");
    Ksp_CollectBackgroundCurves(backgrounds);
    check(backgrounds.size()==4 && std::count_if(backgrounds.begin(),backgrounds.end(),
        [](const auto& c){return c.outputCap==1;})==4,"backgrounds_follow_bound_actions_and_shared_fallback");
    KeySettingsPanel_HandleCommand(page,MAKEWPARAM(KSP_ID_UNIQUE,BN_CLICKED),0);
    check(!KeySettingsPanel_ActiveBinding(nullptr,nullptr) && !ShowSeparateCurveToggle(),"global_inheritance_disables_separate");
    Ksp_CollectBackgroundCurves(backgrounds);
    check(backgrounds.empty(),"global_inheritance_hides_background_curves");
    KeySettingsPanel_HandleCommand(page,MAKEWPARAM(KSP_ID_UNIQUE,BN_CLICKED),0);
    check(KeySettingsPanel_ActiveBinding(&pad,&action) && Ksp_GetActiveSettings().outputCap==.85f,"override_reenable_keeps_action_curves");
    click(Ksp_ToggleSwitchRect(page,SeparateCurveToggleRect(page)));
    check(!KeySettingsPanel_ActiveBinding(nullptr,nullptr) && Ksp_GetActiveSettings().outputCap==1,"disable_returns_shared_curve");
    click(Ksp_ToggleSwitchRect(page,SeparateCurveToggleRect(page)));
    check(KeySettingsPanel_ActiveBinding(nullptr,nullptr) && Ksp_GetActiveSettings().outputCap==.85f,"reenable_retains_custom_curve");
    extern bool KeySettingsPanel_TestBackgroundCurveCache(unsigned,unsigned);
    check(KeySettingsPanel_TestBackgroundCurveCache(1,10),"background_curve_edit_invalidates_graph_cache");
    extern bool KeySettingsPanel_TestSelectionFade(const std::function<bool(unsigned,unsigned)>&);
    check(KeySettingsPanel_TestSelectionFade(select),"selection_fade_continuity_interrupt_scope");
    extern bool KeySettingsPanel_TestCurveDragProfileGuard(HWND);
    check(KeySettingsPanel_TestCurveDragProfileGuard(page),"drag_profile_change_guard");
    {halljoy::profile_runtime::CommitLease lease;check((bool)lease,"restore_lease");
     if(lease){KeySettings_ApplyPrepared(saved);Bindings_Apply(before);}}
    Settings_SetVirtualGamepadCount(pads);KeySettingsPanel_SetSelectedHid(savedHid);RefreshCurveLayout(page);
    return ok;
}

#endif

bool KeySettingsPanel_RevertPresetEdits(HWND parent)
{
    if (!g_kspComboProfile) return false;
    const int sel = PremiumCombo::GetCurSel(g_kspComboProfile);
    if (sel < 0 || sel >= (int)g_profileList.size()) return false;
    KeyDeadzone preset{};
    if (!KeyboardProfiles::LoadPreset(g_profileList[sel].path, preset)) return false;
    // Same path as choosing the preset: undo history, morph, clean state.
    Ksp_StartCurveMorph(preset, true);
    Ksp_SaveActiveSettings(preset);
    KeyboardProfiles::SetActiveProfileName(g_profileList[sel].name);
    KeyboardProfiles::SetDirty(false);
    PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
    g_kspProfileIconHot = PremiumCombo::ExtraIconKind::None;
    Ksp_SyncUI();
    InvalidateRect(parent, nullptr, FALSE);
    Ksp_InvalidateCustomControls();
    Ksp_RequestSave(parent);
    return true;
}

bool KeySettingsPanel_HandleCustomControlsMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (!g_kspCustomControls || !parent)
        return false;

    if (!KeySettingsPanel_ButtonThresholdDragging() && HandleCurveActionsMouse(parent,msg,lParam))return true;
    if (HandleButtonThresholdMouse(parent,msg,lParam)) return true;
    POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
    RECT unique = Ksp_ToggleSwitchRect(parent, Ksp_UniqueToggleRect(parent));
    RECT invert = Ksp_ToggleSwitchRect(parent, Ksp_InvertToggleRect(parent));

    bool overUnique = Ksp_IsKeySelected() && Ksp_PointInRect(unique, pt);
    bool overInvert = Ksp_PointInRect(invert, pt);
    bool overMode = Ksp_PointInRect(Ksp_ModeComboRect(parent), pt);
    bool overProfile = Ksp_PointInRect(Ksp_ProfileComboRect(parent), pt);
    const bool overReset = msg != WM_MOUSELEAVE && Ksp_PointInRect(Ksp_ResetCurveRect(parent), pt);
    const bool resetEnabled = !IsUniformCurve(Ksp_GetActiveSettings());
    // Save/Revert icons inside the retained Preset face act as their own buttons.
    const PremiumCombo::ExtraIconKind profileIcon = msg != WM_MOUSELEAVE && overProfile && g_kspComboProfile
        ? PremiumCombo::HitTestRetainedExtraIcon(g_kspComboProfile, Ksp_ProfileComboRect(parent), pt)
        : PremiumCombo::ExtraIconKind::None;

    enum Face { NoFace, ModeFace, PresetFace, SaveIcon, RevertIcon };
    const Face face = overMode ? ModeFace : profileIcon == PremiumCombo::ExtraIconKind::Save ? SaveIcon
        : profileIcon == PremiumCombo::ExtraIconKind::Revert ? RevertIcon : overProfile ? PresetFace : NoFace;
    const HWND combo = overMode ? g_kspComboMode : overProfile ? g_kspComboProfile : nullptr;
    if (msg == WM_LBUTTONDOWN && combo)
    {
        const auto action = PremiumCombo::HandleRetainedFacePress(g_kspFacePress, face, true,
            PremiumCombo::GetDroppedState(combo));
        if (action == PremiumCombo::FaceAction::Close)
            KeySettingsPanel_CloseCustomPopups();
        else
        {
            SetFocus(parent);
            SetCapture(parent);
        }
        return true;
    }
    if (msg == WM_LBUTTONUP && (combo || g_kspFacePress))
    {
        const bool armed = g_kspFacePress != 0;
        const auto action = PremiumCombo::HandleRetainedFacePress(g_kspFacePress, face, false,
            combo && PremiumCombo::GetDroppedState(combo));
        if (armed && GetCapture() == parent) ReleaseCapture();
        if (action != PremiumCombo::FaceAction::Activate) return true;

        if (profileIcon != PremiumCombo::ExtraIconKind::None)
        {
            PostMessageW(parent, PremiumCombo::MsgExtraIcon(),
                MAKEWPARAM((UINT)profileIcon, (UINT)KSP_ID_PROFILE), (LPARAM)g_kspComboProfile);
            return true;
        }

        KeySettingsPanel_CloseCustomPopups();
        const RECT view = Ksp_ToViewRect(parent, overMode ? Ksp_ModeComboRect(parent) : Ksp_ProfileComboRect(parent));
        SetWindowPos(combo, HWND_TOP, view.left, view.top,
            std::max(1L, view.right - view.left), std::max(1L, view.bottom - view.top),
            SWP_NOACTIVATE | SWP_SHOWWINDOW);
        SetFocus(combo);
        PremiumCombo::ShowDropDown(combo, true);
        return true;
    }

    if (msg == WM_MOUSELEAVE || msg == WM_MOUSEMOVE)
    {
        if (profileIcon != g_kspProfileIconHot)
        {
            g_kspProfileIconHot = profileIcon;
            if (profileIcon != PremiumCombo::ExtraIconKind::None)
            {
                TRACKMOUSEEVENT track{ sizeof(track), TME_LEAVE, parent, 0 };
                TrackMouseEvent(&track);
            }
            Ksp_InvalidateCustomControls();
        }
        if (overReset != g_kspResetHot)
        {
            g_kspResetHot = overReset;
            if (!overReset) g_kspResetPressed = false;
            if (overReset)
            {
                TRACKMOUSEEVENT track{ sizeof(track), TME_LEAVE, parent, 0 };
                TrackMouseEvent(&track);
            }
            Ksp_InvalidateCustomControls();
        }
        if (msg == WM_MOUSELEAVE)
            return false;
    }

    if ((msg == WM_SETCURSOR || msg == WM_MOUSEMOVE) && overReset)
    {
        SetCursor(LoadCursorW(nullptr, resetEnabled ? IDC_HAND : IDC_ARROW));
        return msg == WM_SETCURSOR;
    }

    if (msg == WM_LBUTTONDOWN && overReset)
    {
        KeySettingsPanel_CloseCustomPopups();
        SetFocus(parent);
        g_kspResetPressed = resetEnabled;
        Ksp_InvalidateCustomControls();
        return true;
    }

    if (msg == WM_LBUTTONUP && (overReset || g_kspResetPressed))
    {
        const bool activate = overReset && g_kspResetPressed && resetEnabled;
        g_kspResetPressed = false;
        if (activate)
        {
            // Same path as a graph edit: active target, undo history, morph.
            const KeyDeadzone target = UniformCurveFor(Ksp_GetActiveSettings());
            Ksp_StartCurveMorph(target, true);
            Ksp_SaveActiveSettings(target);
            UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());
            Ksp_SyncUI();
            InvalidateRect(parent, nullptr, FALSE);
            Ksp_RequestSave(parent);
        }
        Ksp_InvalidateCustomControls();
        return true;
    }

    // Native PremiumCombo child windows receive their own mouse input.
    if (msg == WM_SETCURSOR || msg == WM_MOUSEMOVE)
    {
        if (overUnique || overInvert || overMode || overProfile)
        {
            SetCursor(LoadCursorW(nullptr, IDC_HAND));
            return msg == WM_SETCURSOR;
        }
        return false;
    }

    if (msg == WM_LBUTTONDOWN)
    {
        if (overUnique || overInvert)
        {
            KeySettingsPanel_CloseCustomPopups();
            SetFocus(parent);
            return true;
        }
        return false;
    }

    if (msg == WM_LBUTTONUP)
    {
        if (overUnique)
            return KeySettingsPanel_HandleCommand(parent, MAKEWPARAM(KSP_ID_UNIQUE, BN_CLICKED), 0);
        if (overInvert)
            return KeySettingsPanel_HandleCommand(parent, MAKEWPARAM(KSP_ID_INVERT, BN_CLICKED), 0);
        return false;
    }

    (void)wParam;
    return false;
}

void KeySettingsPanel_HandleTimer(HWND parent, UINT_PTR timerId)
{
    if (timerId == MORPH_TIMER_ID)
    {
        RECT gr{};
        if (KeySettingsPanel_GetGraphRect(parent, &gr))
            InvalidateRect(parent, &gr, FALSE);

        if (!g_kspMorph.running && !Ksp_GraphSelectionFadeRunning()) StopMorphTimer();
    }
}

bool KeySettingsPanel_HandleCommand(HWND parent, WPARAM wParam, LPARAM lParam)
{
    int id = LOWORD(wParam);
    int code = HIWORD(wParam);

    if (id == KSP_ID_UNIQUE)
    {
        if (!Ksp_IsKeySelected()) return true;

        bool currentlyOn = Ksp_IsOverrideOnForKey();
        bool on = !currentlyOn;

        SendMessageW(g_kspChkUnique, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
        ToggleAnim_Start(g_kspChkUnique, on, true);

        KeySettings_SetUseUnique(g_kspSelectedHid, on);
        RefreshCurveLayout(parent);

        UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());

        Ksp_SyncUI();
        InvalidateRect(parent, nullptr, FALSE);
        Ksp_RequestSave(parent);
        return true;
    }

    if (id == KSP_ID_INVERT)
    {
        bool currentlyOn = Ksp_GetActiveSettings().invert;
        bool on = !currentlyOn;

        SendMessageW(g_kspChkInvert, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
        ToggleAnim_Start(g_kspChkInvert, on, true);

        KeyDeadzone ks = Ksp_GetActiveSettings();
        ks.invert = on;

        Ksp_StartCurveMorph(ks, true);
        Ksp_SaveActiveSettings(ks);

        UpdateDirtyIcon_ForCurrentSelection(ks);

        Ksp_SyncUI();
        Ksp_RequestSave(parent);
        return true;
    }

    if (id == KSP_ID_MODE && code == CBN_SELCHANGE)
    {
        int sel = PremiumCombo::GetCurSel(g_kspComboMode);
        if (sel < 0) sel = 0;
        if (sel > 1) sel = 1;

        // BUG #3 FIX: morph must start BEFORE storage changes, otherwise from==to and it snaps.
        KeyDeadzone target = Ksp_GetActiveSettings();
        uint8_t newMode = (uint8_t)((sel == 0) ? 0 : 1);
        bool modeChanged = (target.curveMode != newMode);
        target.curveMode = newMode;
        if (modeChanged && newMode == 0)
        {
            // Smooth starts from neutral CP influence by default.
            target.cp1_w = 0.5f;
            target.cp2_w = 0.5f;
        }

        Ksp_StartCurveMorph(target, true);
        Ksp_SaveActiveSettings(target);

        UpdateDirtyIcon_ForCurrentSelection(target);

        InvalidateRect(parent, nullptr, FALSE);
        Ksp_SyncUI();
        Ksp_RequestSave(parent);
        return true;
    }

    if (id == KSP_ID_PROFILE && code == CBN_SELCHANGE)
    {
        int sel = PremiumCombo::GetCurSel(g_kspComboProfile);
        int count = PremiumCombo::GetCount(g_kspComboProfile);

        // last row is "+ Create New Preset..."
        if (count > 0 && sel == count - 1)
        {
            // Config page normally intercepts this and starts inline create.
            // Here we just ensure no Save icon.
            PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
            KeyboardProfiles::SetDirty(false);
            return true;
        }

        if (sel >= 0 && sel < (int)g_profileList.size())
        {
            KeyDeadzone preset{};
            if (KeyboardProfiles::LoadPreset(g_profileList[sel].path, preset))
            {
                EnsureOverrideOnForSelectedKey(parent);

                Ksp_StartCurveMorph(preset, true);
                Ksp_SaveActiveSettings(preset);

                KeyboardProfiles::SetActiveProfileName(g_profileList[sel].name);
                KeyboardProfiles::SetDirty(false);
                PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);

                Ksp_SyncUI();
                InvalidateRect(parent, nullptr, FALSE);
                Ksp_RequestSave(parent);
            }
            return true;
        }

        // sel == -1 => Custom placeholder, no Save icon
        PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
        KeyboardProfiles::SetDirty(false);
        KeyboardProfiles::SetActiveProfileName(L"");
        return true;
    }

    if (id == 9999)
    {
        RefreshProfileCombo();

        // After list change, re-auto-select on current curve (as per your spec)
        ApplyAutoPresetOrCustom_OnKeySelection(Ksp_GetActiveSettings());
        return true;
    }

    (void)lParam;
    return false;
}

bool KeySettingsPanel_HandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    bool res = Ksp_GraphHandleMouse(parent, msg, wParam, lParam);

    // BUG #2 will be fixed in the next file: we will ensure hint updates immediately.
    // For now, we at least ensure the page repaints on wheel events.
    if (res && msg == WM_MOUSEWHEEL)
        InvalidateRect(parent, nullptr, FALSE);

    if (res && (msg == WM_LBUTTONUP || msg == WM_MOUSEWHEEL))
    {
        Ksp_StartCurveMorph(Ksp_GetActiveSettings(), false);
        UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());
    }

    return res;
}

bool KeySettingsPanel_HandleKey(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    (void)lParam;
    if (msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN) return false;

    bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
    bool shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;

    if (!ctrl) return false;

    if (wParam == 'Z' || wParam == 'Y')
    {
        bool redo = (wParam == 'Y') || (wParam == 'Z' && shift);
        bool ok = redo ? Ksp_Redo() : Ksp_Undo();

        if (ok)
        {
            KeyDeadzone ks = Ksp_GetActiveSettings();
            Ksp_StartCurveMorph(ks, true);

            UpdateDirtyIcon_ForCurrentSelection(ks);

            Ksp_SyncUI();
            InvalidateRect(parent, nullptr, FALSE);
            Ksp_RequestSave(parent);
        }
        return true;
    }
    return false;
}

void KeySettingsPanel_DrawGraph(HDC hdc, const RECT& rc)
{
    Ksp_GraphDraw(hdc, rc);
}

void KeySettingsPanel_DrawGraphRetainedContent(HDC hdc, const RECT& rc)
{
    Ksp_GraphDrawRetainedContent(hdc, rc);
}

void KeySettingsPanel_DrawGraphViewportOverlay(HDC hdc, const RECT& rc)
{
    Ksp_GraphDrawViewportOverlay(hdc, rc);
}

bool KeySettingsPanel_HandleDrawItem(const DRAWITEMSTRUCT* dis)
{
    return Ksp_StyleHandleDrawItem(dis);
}

bool KeySettingsPanel_HandleMeasureItem(MEASUREITEMSTRUCT* mis)
{
    if (mis->CtlID == KSP_ID_PROFILE || mis->CtlID == KSP_ID_MODE)
    {
        HWND ref = g_kspParent ? g_kspParent : GetActiveWindow();
        mis->itemHeight = (UINT)std::clamp(S(ref, 28), 20, 44);
        return true;
    }
    return Ksp_StyleHandleMeasureItem(mis);
}

static RECT Ksp_Rect(int x, int y, int w, int h)
{
    return RECT{ x, y, x + w, y + h };
}

static RECT Ksp_UniqueToggleRect(HWND parent)
{
    return Ksp_Rect(S(parent, 12), S(parent, 12), S(parent, 520), S(parent, 26));
}

int KeySettingsPanel_HeaderOffsetPx(HWND parent)
{
    const int globalOffset=g_kspCustomControls && !Ksp_IsKeySelected()?S(parent,28):0;
    return globalOffset-KeySettingsPanel_SeparateCurveSectionHeightPx(parent);
}

static RECT Ksp_InvertToggleRect(HWND parent)
{
    return Ksp_Rect(S(parent, 12), (S(parent, 40) - KeySettingsPanel_HeaderOffsetPx(parent)), S(parent, 520), S(parent, 26));
}

static RECT Ksp_InfoRect(HWND parent)
{
    return Ksp_Rect(S(parent, 12), (S(parent, 70) - KeySettingsPanel_HeaderOffsetPx(parent)), S(parent, 520), S(parent, 20));
}

static RECT Ksp_ModeLabelRect(HWND parent)
{
    return Ksp_Rect(S(parent, 12), (S(parent, 252) - KeySettingsPanel_HeaderOffsetPx(parent) + KeySettingsPanel_GraphExtraHeightPx(parent)) + S(parent, 6), S(parent, 45), S(parent, 20));
}

static RECT Ksp_ProfileLabelRect(HWND parent)
{
    int x = S(parent, 12) + S(parent, 45) + S(parent, 8) - S(parent, 8) + S(parent, 160) + S(parent, 20);
    return Ksp_Rect(x, (S(parent, 252) - KeySettingsPanel_HeaderOffsetPx(parent) + KeySettingsPanel_GraphExtraHeightPx(parent)) + S(parent, 6), S(parent, 64), S(parent, 20));
}

static RECT Ksp_ModeComboRect(HWND parent)
{
    int x = S(parent, 12) + S(parent, 45);
    return Ksp_Rect(x, (S(parent, 252) - KeySettingsPanel_HeaderOffsetPx(parent) + KeySettingsPanel_GraphExtraHeightPx(parent)), S(parent, 160), S(parent, 28));
}

static RECT Ksp_ProfileComboRect(HWND parent)
{
    RECT label = Ksp_ProfileLabelRect(parent);
    int x = label.right;
    // Leave room for the reset button, right-aligned with the graph edge.
    const RECT reset = Ksp_ResetCurveRect(parent);
    const int w = std::max(S(parent, 120), (int)reset.left - S(parent, 8) - x);
    return Ksp_Rect(x, (S(parent, 252) - KeySettingsPanel_HeaderOffsetPx(parent) + KeySettingsPanel_GraphExtraHeightPx(parent)), w, S(parent, 28));
}

#if defined(HALLJOY_RUST_MAPPING)
RECT KeySettingsPanel_TestComboFaceRect(HWND parent, bool preset)
{
    return preset ? Ksp_ProfileComboRect(parent) : Ksp_ModeComboRect(parent);
}
#endif

static RECT Ksp_ResetCurveRect(HWND parent)
{
    const int size = S(parent, 28);
    const int right = S(parent, 12) + S(parent, 520); // graph right edge
    return Ksp_Rect(right - size, (S(parent, 252) - KeySettingsPanel_HeaderOffsetPx(parent) + KeySettingsPanel_GraphExtraHeightPx(parent)), size, size);
}

static void Ksp_DrawResetCurveButton(HWND parent, Gdiplus::Graphics& g, const RECT& rc, bool hot, bool pressed, bool enabled)
{
    auto brighten = [](COLORREF c, int d) {
        return RGB(std::min(255, GetRValue(c) + d), std::min(255, GetGValue(c) + d), std::min(255, GetBValue(c) + d));
    };
    // Same face as the PremiumCombo boxes in this row.
    const COLORREF fill = pressed ? brighten(UiTheme::Color_ControlBg(), 6)
        : (hot ? brighten(UiTheme::Color_ControlBg(), 10) : UiTheme::Color_ControlBg());
    const COLORREF border = hot ? brighten(UiTheme::Color_Border(), 18) : UiTheme::Color_Border();
    CustomPage_DrawRoundRect(g, rc, fill, border, (float)std::clamp(S(parent, 4), 2, 6));

    // Miniature of the result: a straight linear graph, drawn with the same
    // orange line and vertical fill gradient as the curve graph itself.
    const float w = (float)(rc.right - rc.left), h = (float)(rc.bottom - rc.top);
    const float inset = std::min(w, h) * 0.24f;
    const float nudge = pressed ? 0.5f : 0.0f;
    const Gdiplus::RectF plot(rc.left + inset, rc.top + inset + nudge,
        std::max(1.0f, w - inset * 2.0f), std::max(1.0f, h - inset * 2.0f));
    const BYTE lineAlpha = enabled ? (hot ? 255 : 200) : 70;
    const BYTE topAlpha = enabled ? 200 : 60, bottomAlpha = enabled ? 25 : 10;
    const Gdiplus::Color topC(topAlpha, 255, 170, 0), bottomC(bottomAlpha, 255, 170, 0);

    const Gdiplus::PointF triangle[3] = {
        Gdiplus::PointF(plot.X, plot.GetBottom()),          // start: bottom-left
        Gdiplus::PointF(plot.GetRight(), plot.Y),           // end: top-right
        Gdiplus::PointF(plot.GetRight(), plot.GetBottom()), // area under the line
    };
    Gdiplus::RectF gradientRect = plot;
    gradientRect.Inflate(0.0f, 0.5f); // avoid GDI+ edge wrap on the exact bounds
    Gdiplus::LinearGradientBrush fillBrush(gradientRect, topC, bottomC, Gdiplus::LinearGradientModeVertical);
    g.FillPolygon(&fillBrush, triangle, 3);

    Gdiplus::Pen line(Gdiplus::Color(lineAlpha, 255, 170, 0), std::max(1.5f, (float)S(parent, 2)));
    line.SetStartCap(Gdiplus::LineCapRound);
    line.SetEndCap(Gdiplus::LineCapRound);
    g.DrawLine(&line, triangle[0], triangle[1]);
}

static float KspToggleAnimT(HWND hBtn, bool checkedFallback)
{
    if(!hBtn)return checkedFallback?1.f:0.f;
    auto* st = (KspToggleAnimState*)GetPropW(hBtn, KSP_TOGGLE_ANIM_PROP);
    if (!st || !st->initialized)
        return checkedFallback ? 1.0f : 0.0f;
    return std::clamp(st->t, 0.0f, 1.0f);
}

static RECT Ksp_ToggleSwitchRect(HWND parent, const RECT& row)
{
    int h = row.bottom - row.top;
    int sw = (int)std::lround(std::clamp((float)h * 1.55f, 36.0f, 54.0f));
    int sh = (int)std::lround(std::clamp((float)h * 0.78f, 18.0f, 28.0f));
    int sy = row.top + (h - sh) / 2;
    return RECT{ row.left, sy, row.left + sw, sy + sh };
}

static bool Ksp_PointInRect(const RECT& rc, POINT pt)
{
    return pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom;
}

static RECT Ksp_ToViewRect(HWND parent, RECT rc)
{
    int scrollY = 0;
    if (parent)
        scrollY = (int)(INT_PTR)GetPropW(parent, L"DD_ConfigScrollY");
    if (scrollY != 0)
        OffsetRect(&rc, 0, -scrollY);
    return rc;
}

static void Ksp_InvalidateCustomControls()
{
    if (g_kspCustomControls && g_kspParent)
    {
        PostMessageW(g_kspParent, WM_APP_CONFIG_MARK_SURFACE_DIRTY, 0, 0);
        InvalidateRect(g_kspParent, nullptr, FALSE);
    }
}

static void Ksp_DrawToggleRow(HWND parent, HDC hdc, Gdiplus::Graphics& g, const RECT& rc, HWND hBtn, const wchar_t* label, bool checked, bool enabled)
{
    RECT sw = Ksp_ToggleSwitchRect(parent, rc);
    float t = KspToggleAnimT(hBtn, checked);

    auto lerpByte = [](BYTE a, BYTE b, float v) -> BYTE {
        return (BYTE)std::clamp((int)std::lround((float)a + ((float)b - (float)a) * v), 0, 255);
    };
    COLORREF off = RGB(70, 70, 70);
    COLORREF on = enabled ? UiTheme::Color_Accent() : UiTheme::Color_Border();
    COLORREF track = RGB(
        lerpByte(GetRValue(off), GetRValue(on), t),
        lerpByte(GetGValue(off), GetGValue(on), t),
        lerpByte(GetBValue(off), GetBValue(on), t));

    CustomPage_DrawRoundRect(g, sw, track, track, (float)(sw.bottom - sw.top) * 0.5f);

    int sh = sw.bottom - sw.top;
    int thumbD = std::max(1, sh - S(parent, 4));
    int x0 = sw.left + S(parent, 2);
    int x1 = sw.right - S(parent, 2) - thumbD;
    int tx = x0 + (int)std::lround((double)(x1 - x0) * (double)t);

    Gdiplus::SolidBrush br(enabled ? Gdiplus::Color(255, 240, 240, 240) : Gdiplus::Color(255, 135, 135, 135));
    g.FillEllipse(&br, (Gdiplus::REAL)tx, (Gdiplus::REAL)(sw.top + S(parent, 2)), (Gdiplus::REAL)thumbD, (Gdiplus::REAL)thumbD);

    RECT trc{ sw.right + S(parent, 10), rc.top, rc.right, rc.bottom };
    CustomPage_DrawText(hdc, label ? label : L"", trc,
        enabled ? UiTheme::Color_Text() : UiTheme::Color_TextMuted(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

