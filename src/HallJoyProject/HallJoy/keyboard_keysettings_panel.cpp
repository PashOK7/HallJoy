#include "display_pacer.h"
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
#include "ui_activity.h"
#include "ui_popup_menu.h"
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
#include "../../HallJoyRust/include/halljoy_button_threshold_ui.h"

#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_configuration_bindings.h"
#include "halljoy_curve_presets.h"
#endif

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
static halljoy::display_pacer::FrameTimer g_morphFrames;

static RECT Ksp_UniqueToggleRect(HWND parent);
static RECT Ksp_InvertToggleRect(HWND parent);
static RECT Ksp_InfoRect(HWND parent);
static RECT Ksp_ToggleSwitchRect(HWND parent, const RECT& row);
static RECT Ksp_ToViewRect(HWND parent, RECT rc);
static bool Ksp_PointInRect(const RECT& rc, POINT pt);
static void Ksp_InvalidateCustomControls();
static void Ksp_DrawToggleRow(HWND parent, HDC hdc, Gdiplus::Graphics& g, const RECT& rc, HWND hBtn, const wchar_t* label, bool checked, bool enabled);
#if !defined(HALLJOY_RUST_MAPPING)
void CurveEditor_DrawResetButton(HWND parent, Gdiplus::Graphics& g, const RECT& rc,
    bool hot, bool pressed, bool enabled, COLORREF accent = RGB(255, 170, 0));
#endif

// "Reset curve" button: mouse-only custom control next to the Preset combo.
static bool g_kspResetHot = false;
static bool g_kspResetPressed = false;
// Hovered Save/Revert icon of the retained Preset combo face.
static PremiumCombo::ExtraIconKind g_kspProfileIconHot = PremiumCombo::ExtraIconKind::None;

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeySettingsPanel_TestButtonThreshold(HWND page);
#endif
namespace {
#if defined(HALLJOY_RUST_MAPPING)
using CurveActionTarget = HallJoyConfigCurveAction;
using CurveSelection = HallJoyConfigCurveSelection;
constexpr auto kShowSeparateToggle = HallJoyConfigCurveShowToggle;
constexpr auto kShowThreshold = HallJoyConfigCurveShowThreshold;
#else
struct CurveActionTarget { unsigned pad, action; };
struct CurveSelection { int row; unsigned flags; };
constexpr unsigned kShowSeparateToggle = 1;
constexpr unsigned kShowThreshold = 2;
#endif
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
CurveSelection ResolveCurveActions(const KeyDeadzone& key, const std::vector<CurveActionTarget>& actions)
{
    const bool overrideEnabled = g_kspSelectedHid && key.useUnique;
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_curve_selection(overrideEnabled, key.separateBindingCurves,
        actions.data(), static_cast<uint32_t>(actions.size()), {g_curvePad, g_curveAction});
#else
    int row = -1;
    if (overrideEnabled && key.separateBindingCurves && !actions.empty()) {
        const auto found = std::find_if(actions.begin(), actions.end(), [](const auto& action) {
            return action.pad == g_curvePad && action.action == g_curveAction;
        });
        row = found == actions.end() ? 0 : static_cast<int>(found - actions.begin());
    }
    const bool showToggle = overrideEnabled && (key.separateBindingCurves || actions.size() > 1);
    const bool showThreshold = row < 0 || actions[row].action >= static_cast<unsigned>(BindAction::Btn_A);
    return {row, (showToggle ? kShowSeparateToggle : 0u) | (showThreshold ? kShowThreshold : 0u)};
#endif
}

void RememberCurveAction(const CurveActionTarget& target)
{
    g_curvePad = target.pad;
    g_curveAction = target.action;
}

bool BindingFirmwareNotice(const KeyDeadzone& key)
{
    return g_kspSelectedHid && key.useUnique && key.separateBindingCurves && KeychronOnboard_OwnsOutput() &&
        (halljoy::k4_onboard::K4FirmwareBindingCurves().load() == 0 || *KeychronOnboard_ProfileNotice());
}

bool ShowSeparateCurveToggle(const KeyDeadzone& key)
{
    const auto actions = key.useUnique && !key.separateBindingCurves ? BoundCurveActions()
        : std::vector<CurveActionTarget>{};
    return (ResolveCurveActions(key, actions).flags & kShowSeparateToggle) != 0;
}
void RefreshCurveLayout(HWND parent) {
    RECT client{};GetClientRect(parent,&client);
    SendMessageW(parent,WM_SIZE,0,MAKELPARAM(client.right,client.bottom));
    Ksp_InvalidateCustomControls();
}
}
bool KeySettingsPanel_ActiveBinding(unsigned* pad,unsigned* action)
{
    if (!g_kspSelectedHid) return false;
    const auto key = KeySettings_Get(g_kspSelectedHid);
    if (!key.useUnique || !key.separateBindingCurves) return false;
    const auto actions = BoundCurveActions();
    const int row = ResolveCurveActions(key, actions).row;
    if (row < 0) return false;
    RememberCurveAction(actions[row]);
    if (pad) *pad = g_curvePad;
    if (action) *action = g_curveAction;
    return true;
}

void Ksp_CollectBackgroundCurves(std::vector<KeyDeadzone>& out)
{
    out.clear();
    if (!g_kspSelectedHid) return;
    const auto shared = KeySettings_Get(g_kspSelectedHid);
    if (!shared.useUnique || !shared.separateBindingCurves) return;
    const auto actions = BoundCurveActions();
    const int row = ResolveCurveActions(shared, actions).row;
    if (row < 0) return;
    RememberCurveAction(actions[row]);
    const auto curves = KeySettings_CaptureBindingCurves();
    for (size_t i = 0; i < actions.size(); ++i) {
        if (i == static_cast<size_t>(row)) continue;
        KeyDeadzone curve = shared;
        KeySettings_FindBindingCurve(*curves, g_kspSelectedHid, actions[i].pad, actions[i].action, curve);
        // Match the editor's inherited-key fallback for newly added assignments.
        curve.useUnique = true;
        out.push_back(curve);
    }
}

void KeySettingsPanel_GetGraphSizePx(HWND parent, int* width, int* extraHeight)
{
    const unsigned sidebarCount = g_kspSelectedHid && KeySettings_Get(g_kspSelectedHid).separateBindingCurves
        ? static_cast<unsigned>(BoundCurveActions().size()) : 0;
    RECT client{};
    if (width && sidebarCount) GetClientRect(parent, &client);
#if defined(HALLJOY_RUST_MAPPING)
    const auto size = halljoy_config_curve_graph_size(WinUtil_GetDpiForWindowCompat(parent), client.right, sidebarCount);
    if (width) *width = size.width;
    if (extraHeight) *extraHeight = size.extra_height;
#else
    if (width) *width = sidebarCount
        ? std::clamp(static_cast<int>(client.right) - S(parent,96), S(parent,200), S(parent,520)) : S(parent,520);
    if (extraHeight) *extraHeight = std::max(0, static_cast<int>(sidebarCount) * S(parent,36) - S(parent,160));
#endif
}

int KeySettingsPanel_GraphExtraHeightPx(HWND parent)
{
    int extra{};
    KeySettingsPanel_GetGraphSizePx(parent, nullptr, &extra);
    return extra;
}

int KeySettingsPanel_SeparateCurveSectionHeightPx(HWND parent)
{
    if (!g_kspSelectedHid) return 0;
    const auto key = KeySettings_Get(g_kspSelectedHid);
    return ShowSeparateCurveToggle(key) ? S(parent, BindingFirmwareNotice(key) ? 56 : 28) : 0;
}

bool KeySettingsPanel_ShowButtonThreshold()
{
    if (!g_kspSelectedHid) return true;
    const auto key = KeySettings_Get(g_kspSelectedHid);
    if (!key.useUnique || !key.separateBindingCurves) return true;
    const auto actions = BoundCurveActions();
    const auto selection = ResolveCurveActions(key, actions);
    if (selection.row >= 0) RememberCurveAction(actions[selection.row]);
    return (selection.flags & kShowThreshold) != 0;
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

#if !defined(HALLJOY_RUST_MAPPING)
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
#endif

// Straight, evenly distributed curve between the current endpoints. Deadzones,
// anti-deadzone, output cap, invert and curve mode are preserved; only the
// control points move onto the P0->P3 line at 1/3 and 2/3. Collinear control
// points give an exact straight line in both Smooth and Linear modes.
static KeyDeadzone UniformCurveFor(const KeyDeadzone& ks)
{
    KeyDeadzone out = ks;
#if defined(HALLJOY_RUST_MAPPING)
    auto definition = GraphDefinition(ks);
    halljoy_curve_editor_reset(&definition);
    ApplyGraphDefinition(out, definition);
#else
    const float dx = ks.high - ks.low;
    const float dy = ks.outputCap - ks.antiDeadzone;
    out.cp1_x = ks.low + dx / 3.0f;
    out.cp1_y = ks.antiDeadzone + dy / 3.0f;
    out.cp2_x = ks.low + dx * 2.0f / 3.0f;
    out.cp2_y = ks.antiDeadzone + dy * 2.0f / 3.0f;
    // Neutral weights for the active mode (Smooth uses 0.5 on mode switch).
    out.cp1_w = out.cp2_w = (ks.curveMode == 0) ? 0.5f : 1.0f;
#endif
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

const KeyboardProfiles::ProfileInfo* KeySettingsPanel_DisplayedPreset(int row)
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_curve_preset_row_kind(row, static_cast<uint32_t>(g_profileList.size())) == HallJoyCurvePresetRowPreset
        ? &g_profileList[row] : nullptr;
#else
    return row >= 0 && static_cast<size_t>(row) < g_profileList.size() ? &g_profileList[row] : nullptr;
#endif
}

bool KeySettingsPanel_IsPresetCreateRow(int row)
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_curve_preset_row_kind(row, static_cast<uint32_t>(g_profileList.size())) == HallJoyCurvePresetRowCreate;
#else
    return row >= 0 && static_cast<size_t>(row) == g_profileList.size();
#endif
}

#if defined(HALLJOY_RUST_MAPPING)
static uint32_t ReadPresetCurve(uint32_t row, const HallJoyCurvePresetStamp* previous,
    HallJoyCurvePresetEntry* output)
{
    const auto& path = g_profileList[row].path;
    WIN32_FILE_ATTRIBUTE_DATA info{};
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &info) ||
        (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
        return HallJoyCurvePresetReadMissing;

    const HallJoyCurvePresetStamp stamp{
        (uint64_t{info.ftLastWriteTime.dwHighDateTime} << 32) | info.ftLastWriteTime.dwLowDateTime,
        (uint64_t{info.nFileSizeHigh} << 32) | info.nFileSizeLow
    };
    if (previous && previous->modified == stamp.modified && previous->bytes == stamp.bytes)
        return HallJoyCurvePresetReadUnchanged;

    KeyDeadzone preset{};
    if (!KeyboardProfiles::LoadPreset(path, preset))
        return HallJoyCurvePresetReadMissing;
    *output = {stamp, GraphDefinition(preset)};
    return HallJoyCurvePresetReadLoaded;
}

static HallJoyCurvePresetDecision ResolvePresetCurve(const KeyDeadzone& ks, int row)
{
    const auto current = GraphDefinition(ks);
    return halljoy_curve_preset_resolve(&current, row, static_cast<uint32_t>(g_profileList.size()), ReadPresetCurve);
}
#endif

static int RefreshProfileCombo()
{
    if (!g_kspComboProfile) return -1;

    const int activeRow = KeyboardProfiles::RefreshList(g_profileList);
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_curve_preset_catalog_reset();
#endif
    PremiumCombo::Clear(g_kspComboProfile);
    for (const auto& preset : g_profileList)
    {
        const int row = PremiumCombo::AddString(g_kspComboProfile, preset.name.c_str());
        PremiumCombo::SetItemButtonKind(g_kspComboProfile, row, PremiumCombo::ItemButtonKind::Rename);
        PremiumCombo::SetItemButtonKind(g_kspComboProfile, row, PremiumCombo::ItemButtonKind::Delete);
    }
    PremiumCombo::AddUiString(g_kspComboProfile, L"+ Create New Preset...");
    return activeRow;
}

static void SetPresetComboRow(int row)
{
    PremiumCombo::SetCurSel(g_kspComboProfile, row, false);
    const auto* preset = KeySettingsPanel_DisplayedPreset(row);
    KeyboardProfiles::SetActiveProfileName(preset ? preset->name : L"");
    KeyboardProfiles::SetDirty(false);
    PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
}

static void ApplyAutoPresetOrCustom_OnKeySelection(const KeyDeadzone& ks)
{
    if (!g_kspComboProfile) return;

#if defined(HALLJOY_RUST_MAPPING)
    SetPresetComboRow(ResolvePresetCurve(ks, INT32_MIN).row);
#else
    for (int row = 0; row < static_cast<int>(g_profileList.size()); ++row)
    {
        KeyDeadzone preset{};
        if (KeyboardProfiles::LoadPreset(g_profileList[row].path, preset) && IsSameCurve(ks, preset))
        {
            SetPresetComboRow(row);
            return;
        }
    }
    SetPresetComboRow(-1);
#endif
}

void KeySettingsPanel_RefreshPresetCatalog(bool preferActive)
{
    if (!g_kspComboProfile) return;
    const int activeRow = RefreshProfileCombo();
    if (preferActive && KeySettingsPanel_DisplayedPreset(activeRow))
        SetPresetComboRow(activeRow);
    else
        ApplyAutoPresetOrCustom_OnKeySelection(Ksp_GetActiveSettings());
    g_kspProfileIconHot = PremiumCombo::ExtraIconKind::None;
    Ksp_InvalidateCustomControls();
}

static void UpdateDirtyIcon_ForCurrentSelection(const KeyDeadzone& ks)
{
    if (!g_kspComboProfile) return;
    const int row = PremiumCombo::GetCurSel(g_kspComboProfile);

#if defined(HALLJOY_RUST_MAPPING)
    const auto decision = ResolvePresetCurve(ks, row);
    const bool dirty = decision.dirty != 0;
    const auto* comparable = KeySettingsPanel_DisplayedPreset(decision.row);
#else
    KeyDeadzone disk{};
    const auto* comparable = KeySettingsPanel_DisplayedPreset(row);
    if (comparable && !KeyboardProfiles::LoadPreset(comparable->path, disk))
        comparable = nullptr;
    const bool dirty = comparable && !IsSameCurve(ks, disk);
#endif
    if (comparable)
        KeyboardProfiles::SetActiveProfileName(comparable->name);
    KeyboardProfiles::SetDirty(dirty);
    PremiumCombo::SetExtraIcon(g_kspComboProfile,
        dirty ? PremiumCombo::ExtraIconKind::SaveAndRevert : PremiumCombo::ExtraIconKind::None);
}

#if defined(HALLJOY_RUST_MAPPING)
bool KeySettingsPanel_TestRustPresetCatalog()
{
    wchar_t directory[MAX_PATH]{}, path[MAX_PATH]{};
    const DWORD count = GetTempPathW(MAX_PATH, directory);
    if (!count || count >= MAX_PATH || !GetTempFileNameW(directory, L"hjc", 0, path)) return false;

    auto saved = std::move(g_profileList);
    g_profileList = {{L"Missing", std::wstring(path) + L".missing"}, {L"Probe", path}, {L"Duplicate", path}};
    halljoy_curve_preset_catalog_reset();

    bool ok = WritePrivateProfileStringW(L"Curve", L"OutputCap", L"400", path) != FALSE;
    KeyDeadzone first{};
    ok &= KeyboardProfiles::LoadPreset(path, first);
    auto decision = ResolvePresetCurve(first, INT32_MIN);
    ok &= decision.row == 1 && decision.dirty == 0;
    decision = ResolvePresetCurve(first, 2);
    ok &= decision.row == 2 && decision.dirty == 0;
    ok &= KeySettingsPanel_DisplayedPreset(2) &&
        KeySettingsPanel_DisplayedPreset(2)->name == L"Duplicate" &&
        KeySettingsPanel_IsPresetCreateRow(3) && !KeySettingsPanel_DisplayedPreset(3);

    ok &= WritePrivateProfileStringW(L"Curve", L"OutputCap", L"700", path) != FALSE &&
        WritePrivateProfileStringW(L"Probe", L"FileChanged", L"1", path) != FALSE;
    decision = ResolvePresetCurve(first, 1);
    ok &= decision.row == 1 && decision.dirty == 1;
    KeyDeadzone second{};
    ok &= KeyboardProfiles::LoadPreset(path, second);
    ok &= ResolvePresetCurve(second, INT32_MIN).row == 1;

    ok &= DeleteFileW(path) != FALSE;
    ok &= ResolvePresetCurve(second, INT32_MIN).row == -1;
    g_profileList = std::move(saved);
    halljoy_curve_preset_catalog_reset();
    return ok;
}
#endif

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
        st->startTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
        InvalidateRect(hBtn, nullptr, FALSE);
        Ksp_InvalidateCustomControls();
        return;
    }

    st->checked = checked;
    st->from = st->t;
    st->to = target;
    st->startTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    st->durationMs = 140;
    st->running = true;

    st->frames.Start(hBtn, 1, 15);
    InvalidateRect(hBtn, nullptr, FALSE);
    Ksp_InvalidateCustomControls();
}

static void ToggleAnim_Tick(HWND hBtn)
{
    KspToggleAnimState* st = ToggleAnim_Get(hBtn);
    if (!st) return;
    if (!st->running) { st->frames.Stop(); return; }

    DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    DWORD dt = now - st->startTick;
    float x = (st->durationMs > 0) ? (float)dt / (float)st->durationMs : 1.0f;
    x = Clamp01(x);

    float s = x * x * (3.0f - 2.0f * x);
    st->t = st->from + (st->to - st->from) * s;

    if (x >= 1.0f - 1e-4f)
    {
        st->t = st->to;
        st->running = false;
        st->frames.Stop();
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
    g_morphFrames.Stop();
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
        g_kspMorph.startTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
        g_kspMorph.durationMs = kCurveMorphDurationMs;
        if (g_kspParent) g_morphFrames.Start(g_kspParent, MORPH_TIMER_ID, 15);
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

    const DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    const DWORD dt = now - g_kspMorph.startTick;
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
    g_kspMorph.startTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    g_kspMorph.durationMs = 250;

    if (g_kspParent) g_morphFrames.Start(g_kspParent, MORPH_TIMER_ID, 15);

    Ksp_SyncUI();
    if (g_kspParent) InvalidateRect(g_kspParent, nullptr, FALSE);
}

void KeySettingsPanel_Create(HWND parent, HINSTANCE hInst)
{
    g_kspParent = parent;
    HFONT hFont = (HFONT)GetStockObject(SYSTEM_FONT);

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
    PremiumCombo::AddUiString(g_kspComboMode, L"Smooth");
    PremiumCombo::AddUiString(g_kspComboMode, L"Linear");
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

    KeySettingsPanel_RefreshPresetCatalog(false);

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
    if (!parent || g_kspCustomControls) return;
    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    const auto place = [](HWND control, const HallJoyConfigLayoutRect& rc) {
        if (control) SetWindowPos(control, nullptr, rc.left, rc.top,
            rc.right - rc.left, rc.bottom - rc.top, SWP_NOZORDER | SWP_NOACTIVATE);
    };
    place(g_kspLblMode, layout.mode_label);
    place(g_kspComboMode, layout.mode);
    place(g_kspLblProfile, layout.preset_label);
    place(g_kspComboProfile, layout.preset);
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


namespace {
constexpr int kThresholdMin = 1;
constexpr int kThresholdMax = 1000;
HallJoyThresholdDrag g_buttonDrag{};

RECT ThresholdRect(const HallJoyThresholdRect& rect)
{
    return {rect.left, rect.top, rect.right, rect.bottom};
}

HallJoyThresholdLayout ButtonThresholdLayout(HWND parent, int* extraHeight = nullptr)
{
    const int offset = KeySettingsPanel_GraphExtraHeightPx(parent) - KeySettingsPanel_HeaderOffsetPx(parent)
        + KeySettingsPanel_EditorControlsExtraHeightPx(parent);
#if defined(HALLJOY_RUST_MAPPING)
    auto layout = halljoy_config_threshold_layout(WinUtil_GetDpiForWindowCompat(parent), offset, g_kspSelectedHid != 0);
#else
    const auto row = [&](int top, int height) {
        return HallJoyThresholdRect{ S(parent,12), S(parent,top) + offset,
            S(parent,532), S(parent,top + height) + offset };
    };
    HallJoyThresholdLayout layout{row(310, 22), row(340, 24), row(374, 24),
        g_kspSelectedHid ? row(402, 20) : row(368, 18)};
#endif
    RECT client{};
    GetClientRect(parent, &client);
    const int left = layout.label.left;
    const int maxRight = std::max(left + 1, static_cast<int>(client.right) - S(parent, 21));
    const auto language = halljoy::ui_language::Get();
    const auto dpi = WinUtil_GetDpiForWindowCompat(parent);
    static int cachedRight = -1;
    static UINT cachedDpi{};
    static auto cachedLanguage = halljoy::ui_language::Language::Count;
    static int labelHeight{}, right{}, hintHeight{};
    if (maxRight != cachedRight || language != cachedLanguage || dpi != cachedDpi) {
        const CustomPageTextMetrics text(parent);
        wchar_t selected[180]{}, global[180]{};
        swprintf_s(selected, UiText(L"Gamepad button threshold: %.1f%%"), 100.0);
        swprintf_s(global, UiText(L"Global gamepad button threshold: %.1f%%"), 100.0);
        const int labelWidth = std::max(text.Width(selected), text.Width(global));
        right = std::min(maxRight, std::max(layout.slider.right, left + labelWidth));
        labelHeight = std::max(text.WrappedHeight(selected, right - left), text.WrappedHeight(global, right - left));
        hintHeight = std::max({text.WrappedHeight(UiCompose(L"K4 firmware update required for thresholds other than {0}.", {L"10%"}), right - left),
            text.WrappedHeight(UiText(L"This threshold is above the curve output: buttons cannot activate."), right - left),
            text.WrappedHeight(UiText(L"Drag to set this key's threshold. Curve Override is independent."), right - left)});
        cachedRight = maxRight;
        cachedDpi = dpi;
        cachedLanguage = language;
    }
#if defined(HALLJOY_RUST_MAPPING)
    const int extra = halljoy_config_threshold_fit_v1(&layout, right, labelHeight, hintHeight);
    if (extraHeight) *extraHeight = extra;
#else
    const int labelExtra = std::max(0, labelHeight - (layout.label.bottom - layout.label.top));
    layout.label.right = right;
    layout.label.bottom += labelExtra;
    for (auto* rect : {&layout.slider, &layout.toggle_row, &layout.hint}) {
        rect->top += labelExtra;
        rect->bottom += labelExtra;
        rect->right = right;
    }
    const int hintExtra = std::max(0, hintHeight - (layout.hint.bottom - layout.hint.top));
    layout.hint.bottom += hintExtra;
    if (extraHeight) *extraHeight = labelExtra + hintExtra;
#endif
    return layout;
}

uint32_t ButtonPointerAction(const HallJoyThresholdLayout& layout, const HallJoyThresholdRect& toggle,
    const HallJoyThresholdPointer& input)
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_threshold_pointer(&layout, &toggle, &g_buttonDrag, &input);
#else
    const bool visible = (input.flags & HallJoyThresholdVisible) != 0;
    if (g_buttonDrag.active) {
        if (g_buttonDrag.revision != input.revision || g_buttonDrag.hid != input.hid ||
            !(input.flags & HallJoyThresholdCaptured) || !visible)
            return HallJoyThresholdCancel;
        if (input.event == HallJoyThresholdMove) return HallJoyThresholdUpdate;
        if (input.event == HallJoyThresholdUp) return HallJoyThresholdCommit;
        return HallJoyThresholdIgnore;
    }
    if (!visible || input.event != HallJoyThresholdDown) return HallJoyThresholdIgnore;
    const POINT point{input.x, input.y};
    if (input.hid && Ksp_PointInRect(ThresholdRect(toggle), point)) return HallJoyThresholdToggle;
    if (Ksp_PointInRect(ThresholdRect(layout.slider), point)) return HallJoyThresholdBegin;
    return HallJoyThresholdIgnore;
#endif
}

RECT ButtonThresholdBounds(HWND parent, const HallJoyThresholdLayout& layout)
{
    return Ksp_ToViewRect(parent, {layout.label.left, layout.label.top, layout.hint.right, layout.hint.bottom});
}

void InvalidateButtonThreshold(HWND parent, const HallJoyThresholdLayout& layout)
{
    if (!parent) return;
    const auto controls = ButtonThresholdBounds(parent, layout);
    InvalidateRect(parent, &controls, FALSE);
    RECT graph{};
    if (KeySettingsPanel_GetGraphRect(parent, &graph))
        InvalidateRect(parent, &graph, FALSE);
}

void SetButtonThreshold(uint16_t hid, float value)
{
    if (!hid) Settings_SetButtonPressThreshold(value);
    else {
        auto settings = KeySettings_Get(hid);
        settings.buttonPressThreshold = value;
        settings.useUniqueButtonThreshold = true;
        KeySettings_Set(hid, settings);
    }
}

void FinishButtonDrag(HWND parent, bool commit)
{
    if (!g_buttonDrag.active) return;
    const auto drag = g_buttonDrag;
    const auto revision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
#if defined(HALLJOY_RUST_MAPPING)
    const auto finish = halljoy_config_threshold_finish(&g_buttonDrag, revision, commit);
#else
    g_buttonDrag.active = false;
    const auto finish = drag.revision != revision ? HallJoyThresholdFinishDiscard
        : commit ? HallJoyThresholdFinishCommit : HallJoyThresholdFinishRestore;
#endif
    // State is already idle when ReleaseCapture synchronously calls back.
    if (finish == HallJoyThresholdFinishRestore) {
        if (!drag.hid) Settings_SetButtonPressThreshold(drag.original);
        else {
            auto settings = KeySettings_Get(drag.hid);
            settings.buttonPressThreshold = drag.original;
            settings.useUniqueButtonThreshold = drag.original_override != 0;
            KeySettings_Set(drag.hid, settings);
        }
    }
    if (parent) {
        if (finish == HallJoyThresholdFinishRestore || finish == HallJoyThresholdFinishCommit)
            Ksp_RequestSave(parent);
        if (GetCapture() == parent) ReleaseCapture();
        InvalidateButtonThreshold(parent, ButtonThresholdLayout(parent));
    }
}
}

int KeySettingsPanel_ButtonThresholdSectionHeightPx(HWND parent)
{
    if (!KeySettingsPanel_ShowButtonThreshold()) return 0;
    int extra{};
    ButtonThresholdLayout(parent, &extra);
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_threshold_section_height(WinUtil_GetDpiForWindowCompat(parent), g_kspSelectedHid != 0) + extra;
#else
    return S(parent, g_kspSelectedHid ? 116 : 80) + extra;
#endif
}

float KeySettingsPanel_ButtonThreshold()
{
    if (g_kspSelectedHid) {
        const auto ks = KeySettings_Get(g_kspSelectedHid);
        if (ks.useUniqueButtonThreshold) return ks.buttonPressThreshold;
    }
    return Settings_GetButtonPressThreshold();
}

void KeySettingsPanel_CancelButtonThresholdDrag() { FinishButtonDrag(g_kspParent, false); }
bool KeySettingsPanel_ButtonThresholdDragging() { return g_buttonDrag.active != 0; }

static std::wstring ButtonThresholdCaption(bool enabled, float threshold)
{
    wchar_t caption[180]{};
    swprintf_s(caption, UiText(enabled ? L"Gamepad button threshold: %.1f%%" : L"Global gamepad button threshold: %.1f%%"),
        threshold * 100.0f);
    return caption;
}

static void DrawButtonThreshold(HWND parent, HDC hdc, const RECT& paint)
{
    if (!KeySettingsPanel_ShowButtonThreshold()) return;
    const auto layout = ButtonThresholdLayout(parent);
    const auto bounds = ButtonThresholdBounds(parent, layout);
    RECT visible{};
    if (!IntersectRect(&visible, &bounds, &paint)) return;

    Gdiplus::Graphics g(hdc);
    g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHighQuality);

    const auto key = KeySettings_Get(g_kspSelectedHid);
    const bool selected = g_kspSelectedHid != 0;
    const bool enabled = !selected || key.useUniqueButtonThreshold;
    const float threshold = enabled && selected ? key.buttonPressThreshold : Settings_GetButtonPressThreshold();
    const auto view = [&](const HallJoyThresholdRect& row) { return Ksp_ToViewRect(parent, ThresholdRect(row)); };
    const auto label = ButtonThresholdCaption(enabled, threshold);
    const UINT labelFlags = layout.label.bottom - layout.label.top > S(parent, 22) ?
        DT_LEFT | DT_WORDBREAK : DT_LEFT | DT_SINGLELINE | DT_VCENTER;
    CustomPage_DrawText(hdc, label, view(layout.label), UiTheme::Color_Text(), labelFlags);
    CustomPage_DrawSlider(g, parent, view(layout.slider), kThresholdMin, kThresholdMax,
        static_cast<int>(std::lround(threshold * kThresholdMax)));
    if (selected)
        Ksp_DrawToggleRow(parent, hdc, g, view(layout.toggle_row), nullptr,
            UiText(L"Override button threshold for this key"), enabled, true);
    const bool oldK4 = KeychronOnboard_OwnsOutput() &&
        halljoy::k4_onboard::K4FirmwareButtonThresholds().load() == 0;
    const auto curve = Ksp_GetActiveSettings();
    const float maxOutput = std::max({curve.antiDeadzone, curve.outputCap, curve.cp1_y, curve.cp2_y});
    std::wstring hint;
    if (oldK4)
        hint = UiCompose(L"K4 firmware update required for thresholds other than {0}.", {L"10%"});
    else if (threshold > maxOutput)
        hint = UiText(L"This threshold is above the curve output: buttons cannot activate.");
    else if (selected && !enabled)
        hint = UiText(L"Drag to set this key's threshold. Curve Override is independent.");
    if (!hint.empty())
        CustomPage_DrawText(hdc, hint, view(layout.hint), UiTheme::Color_TextMuted(),
            DT_WORDBREAK);
}

static bool HandleButtonThresholdMouse(HWND parent, UINT msg, LPARAM lp)
{
    if (msg != WM_LBUTTONDOWN && msg != WM_SETCURSOR &&
        (!g_buttonDrag.active || (msg != WM_MOUSEMOVE && msg != WM_LBUTTONUP)))
        return false;
    const bool visible = KeySettingsPanel_ShowButtonThreshold();
    if (!visible && !g_buttonDrag.active) return false;

    const auto layout = ButtonThresholdLayout(parent);
    if (msg == WM_LBUTTONDOWN || msg == WM_SETCURSOR) {
        const POINT point{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
        const auto label = ThresholdRect(layout.label);
        if (visible && !g_buttonDrag.active && PtInRect(&label, point)) {
            const auto hid = g_kspSelectedHid;
            const auto key = KeySettings_Get(hid);
            const bool enabled = !hid || key.useUniqueButtonThreshold;
            const float threshold = enabled && hid ? key.buttonPressThreshold : Settings_GetButtonPressThreshold();
            const auto caption = ButtonThresholdCaption(enabled, threshold);
            wchar_t number[24]{};
            swprintf_s(number, L"%.1f%%", threshold * 100.0f);
            const auto value = CustomPage_SliderCaptionValueBounds(parent, label, caption,
                caption.rfind(number), wcslen(number), label.bottom - label.top > S(parent, 22));
            if (PtInRect(&value, point)) {
                if (msg == WM_SETCURSOR) {
                    SetCursor(LoadCursorW(nullptr, IDC_IBEAM));
                    return true;
                }
                CustomPage_BeginSliderEdit(parent, Ksp_ToViewRect(parent, value),
                    static_cast<int>(std::lround(threshold * kThresholdMax)), kThresholdMin, kThresholdMax, 1,
                    [parent, hid](int ticks) {
                        if (hid != g_kspSelectedHid) return;
                        SetButtonThreshold(hid, static_cast<float>(ticks) / kThresholdMax);
                        Ksp_RequestSave(parent);
                        InvalidateButtonThreshold(parent, ButtonThresholdLayout(parent));
                    });
                return true;
            }
        }
        if (msg == WM_SETCURSOR) return false;
    }
    const auto switchRect = Ksp_ToggleSwitchRect(parent, ThresholdRect(layout.toggle_row));
    const HallJoyThresholdRect toggle{switchRect.left, switchRect.top, switchRect.right, switchRect.bottom};
    const auto event = static_cast<uint8_t>(msg == WM_LBUTTONDOWN ? HallJoyThresholdDown
        : msg == WM_MOUSEMOVE ? HallJoyThresholdMove : HallJoyThresholdUp);
    const uint8_t flags = (visible ? HallJoyThresholdVisible : 0) |
        (GetCapture() == parent ? HallJoyThresholdCaptured : 0);
    const HallJoyThresholdPointer input{halljoy::profile_runtime::revision.load(std::memory_order_acquire),
        static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp)), g_kspSelectedHid, event, flags};

    const auto action = ButtonPointerAction(layout, toggle, input);
    switch (action)
    {
    case HallJoyThresholdCancel:
        FinishButtonDrag(parent, false);
        return true;
    case HallJoyThresholdToggle:
    {
        auto ks = KeySettings_Get(input.hid);
        ks.useUniqueButtonThreshold = !ks.useUniqueButtonThreshold;
        if (ks.useUniqueButtonThreshold) ks.buttonPressThreshold = Settings_GetButtonPressThreshold();
        KeySettings_Set(input.hid, ks);
        Ksp_RequestSave(parent);
        InvalidateButtonThreshold(parent, layout);
        return true;
    }
    case HallJoyThresholdBegin:
    {
        // Focus/capture setup may synchronously cancel a gesture or change the target.
        SetFocus(parent);
        SetCapture(parent);
        if (GetCapture() != parent) return true;
        if (input.hid != g_kspSelectedHid ||
            input.revision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))
        {
            ReleaseCapture();
            return true;
        }
        const auto key = KeySettings_Get(input.hid);
        g_buttonDrag = {input.revision, input.hid ? key.buttonPressThreshold : Settings_GetButtonPressThreshold(),
            input.hid, static_cast<uint8_t>(key.useUniqueButtonThreshold), 1};
    }
        [[fallthrough]];
    case HallJoyThresholdUpdate:
    case HallJoyThresholdCommit:
    {
        const int milli = CustomPage_SliderValueFromPoint(parent, ThresholdRect(layout.slider),
            kThresholdMin, kThresholdMax, input.x);
        SetButtonThreshold(g_buttonDrag.hid, static_cast<float>(milli) / kThresholdMax);
        if (action == HallJoyThresholdCommit) FinishButtonDrag(parent, true);
        else InvalidateButtonThreshold(parent, layout);
        return true;
    }
    default:
        return false;
    }
}

static RECT SeparateCurveToggleRect(HWND parent)
{
    return ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).separate);
}
// Paint and pointer input share content-space rectangles.
static POINT CurveActionAnchor(HWND parent)
{
    RECT graph{};
    KeySettingsPanel_GetGraphRect(parent, &graph);
    const int scroll = static_cast<int>(reinterpret_cast<INT_PTR>(GetPropW(parent, L"DD_ConfigScrollY")));
    return {graph.right, graph.top + scroll};
}

static RECT CurveActionRect(HWND parent, POINT anchor, unsigned row)
{
#if defined(HALLJOY_RUST_MAPPING)
    const auto rect = halljoy_config_curve_row_rect(WinUtil_GetDpiForWindowCompat(parent), anchor.x, anchor.y, row);
    return {rect.left, rect.top, rect.right, rect.bottom};
#else
    const auto top = anchor.y + static_cast<int>(row) * S(parent,36);
    return {anchor.x + S(parent,8), top, anchor.x + S(parent,72), top + S(parent,32)};
#endif
}

static int CurveActionRowAt(HWND parent, POINT anchor, unsigned count, POINT point)
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_curve_row_at(WinUtil_GetDpiForWindowCompat(parent), anchor.x, anchor.y, count, point.x, point.y);
#else
    for (unsigned row = 0; row < count; ++row) {
        const auto rect = CurveActionRect(parent, anchor, row);
        if (PtInRect(&rect, point)) return static_cast<int>(row);
    }
    return -1;
#endif
}

static void DrawCurveActions(HWND parent,HDC hdc,Gdiplus::Graphics& g) {
    if (!g_kspSelectedHid) return;
    const auto key = KeySettings_Get(g_kspSelectedHid);
    if (!key.useUnique) return;
    const auto targets = BoundCurveActions();
    const auto selection = ResolveCurveActions(key, targets);
    if (selection.flags & kShowSeparateToggle)
        Ksp_DrawToggleRow(parent,hdc,g,Ksp_ToViewRect(parent,SeparateCurveToggleRect(parent)),nullptr,
            UiText(L"Separate curve for each gamepad action"),key.separateBindingCurves,true);
    if (BindingFirmwareNotice(key)) {
        const RECT notice = ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).separate_notice);
        const auto status=KeychronOnboard_ProfileNotice();
        CustomPage_DrawText(hdc,*status?status:UiText(L"Update K4 firmware to use distinct action curves."),Ksp_ToViewRect(parent,notice),
            UiTheme::Color_TextMuted(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
    }
    if (selection.row < 0) return;
    RememberCurveAction(targets[selection.row]);
    const auto anchor = CurveActionAnchor(parent);
    const bool multiplePads = Settings_GetVirtualGamepadCount() > 1;
    for (unsigned row = 0; row < targets.size(); ++row) {
        const auto& target = targets[row];
        RECT rc = Ksp_ToViewRect(parent, CurveActionRect(parent, anchor, row));
        const bool selected = row == static_cast<unsigned>(selection.row);
        CustomPage_DrawRoundRect(g,rc,UiTheme::Color_ControlBg(),selected?UiTheme::Color_Accent():UiTheme::Color_Border(),4.f);
        RECT number=rc;number.right=number.left+S(parent,21);
        const auto caption=std::to_wstring(row+1)+(multiplePads?L"\nP"+std::to_wstring(target.pad+1):L"");
        CustomPage_DrawText(hdc,caption,number,UiTheme::Color_Text(),
            multiplePads?DT_CENTER|DT_WORDBREAK:DT_CENTER|DT_VCENTER|DT_SINGLELINE);
        RECT glyph=rc;glyph.left+=S(parent,23);glyph.right-=S(parent,3);glyph.top+=S(parent,2);glyph.bottom-=S(parent,2);
        for(int icon=0;icon<RemapIcons_Count();++icon)if((unsigned)RemapIcons_Get(icon).action==target.action) {
            RemapIcons_DrawGlyphAA(hdc,glyph,icon,selected,.08f,
                multiplePads?Bindings_GetPadStyleVariant(target.pad):0);break;
        }
    }
}
static bool HandleCurveActionsMouse(HWND parent,UINT msg,LPARAM lp) {
    // A graph/other slider drag keeps ownership even when crossing the selector.
    if (GetCapture() == parent || !g_kspSelectedHid) return false;
    auto key = KeySettings_Get(g_kspSelectedHid);
    if (!key.useUnique) return false;
    if (msg != WM_MOUSEMOVE && msg != WM_SETCURSOR && msg != WM_LBUTTONDOWN) return false;
    const auto targets = BoundCurveActions();
    const auto selection = ResolveCurveActions(key, targets);
    POINT pt{(short)LOWORD(lp),(short)HIWORD(lp)};
    const RECT toggleSwitch = Ksp_ToggleSwitchRect(parent, SeparateCurveToggleRect(parent));
    const bool toggle = (selection.flags & kShowSeparateToggle) && PtInRect(&toggleSwitch, pt);
    int row = -1;
    if (selection.row >= 0) {
        RememberCurveAction(targets[selection.row]);
        row = CurveActionRowAt(parent, CurveActionAnchor(parent), static_cast<unsigned>(targets.size()), pt);
    }
    if((msg==WM_MOUSEMOVE || msg==WM_SETCURSOR) && (toggle || row>=0)) {
        g_kspResetHot=false;g_kspResetPressed=false;
        SetCursor(LoadCursorW(nullptr,IDC_HAND));return true;
    }
    if(msg!=WM_LBUTTONDOWN || (!toggle && row<0))return false;
    KeySettingsPanel_CancelButtonThresholdDrag();KeySettingsPanel_CloseCustomPopups();
    bool selectionFade=false;
    if(toggle) {
        if(!key.separateBindingCurves)
            for(const auto& target:targets) {
                KeyDeadzone existing{};
                if(!KeySettings_GetBindingCurve(g_kspSelectedHid,target.pad,target.action,existing))
                    KeySettings_SetBindingCurve(g_kspSelectedHid,target.pad,target.action,key);
            }
        key.separateBindingCurves=!key.separateBindingCurves;
        KeySettings_Set(g_kspSelectedHid,key);Ksp_RequestSave(parent);
    } else {
        if (row == selection.row) return true;
        selectionFade = Ksp_GraphBeginSelectionFade();
        RememberCurveAction(targets[row]);
    }
    Ksp_StartCurveMorph(Ksp_GetActiveSettings(),false,selectionFade);
    if(selectionFade)g_morphFrames.Start(parent, MORPH_TIMER_ID, 15);
    ApplyAutoPresetOrCustom_OnKeySelection(Ksp_GetActiveSettings());
    Ksp_SyncUI();RefreshCurveLayout(parent);return true;
}

#if defined(HALLJOY_RUST_MAPPING)
bool KeySettingsPanel_TestRustCurveActions()
{
    constexpr uint16_t hid = 4;
    HWND page = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 460, 420, nullptr, nullptr, nullptr, nullptr);
    if (!page) return false;
    const auto savedHid = g_kspSelectedHid;
    const CurveActionTarget savedAction{g_curvePad, g_curveAction};
    const auto savedKey = KeySettings_Get(hid);
    const auto savedPadCount = Settings_GetVirtualGamepadCount();
    auto savedCurves = KeySettings_CaptureBindingCurves();
    halljoy::profile_runtime::Changed();
    BindingsSnapshot savedBindings{};
    Bindings_Capture(savedBindings);

    BindingsSnapshot bindings{};
    bindings.axes[0][1].plusHids[0] = hid;
    bindings.buttons[0][0][0] = bindings.buttons[0][1][0] = bindings.buttons[0][2][0] =
        bindings.buttons[1][0][0] = uint64_t{1} << hid;
    Bindings_Apply(bindings);
    Settings_SetVirtualGamepadCount(2);
    g_kspSelectedHid = hid;
    RememberCurveAction({0, 255});
    KeyDeadzone key = savedKey;
    key.useUnique = true;
    key.separateBindingCurves = false;
    KeySettings_Set(hid, key);
    bool ok = ShowSeparateCurveToggle(key) && !KeySettingsPanel_ActiveBinding(nullptr, nullptr) &&
        KeySettingsPanel_ShowButtonThreshold();
    key.separateBindingCurves = true;
    KeySettings_Set(hid, key);

    const POINT anchor = CurveActionAnchor(page);
    const auto last = CurveActionRect(page, anchor, 4);
    ok &= BoundCurveActions().size() == 5 && KeySettingsPanel_GraphExtraHeightPx(page) > 0;
    ok &= CurveActionRowAt(page, anchor, 5, {last.left, last.top}) == 4;
    ok &= CurveActionRowAt(page, anchor, 5, {last.left, last.top - 1}) == -1;
    const int scroll = S(page, 40);
    ok &= SetPropW(page, L"DD_ConfigScrollY", reinterpret_cast<HANDLE>(static_cast<INT_PTR>(scroll))) != FALSE;
    const POINT scrolledAnchor = CurveActionAnchor(page);
    const auto scrolledRow = CurveActionRect(page, scrolledAnchor, 4);
    const auto view = Ksp_ToViewRect(page, scrolledRow);
    ok &= view.top == last.top - scroll && scrolledAnchor.y == anchor.y;
    ok &= CurveActionRowAt(page, scrolledAnchor, 5, {view.left, view.top + scroll}) == 4;
    RemovePropW(page, L"DD_ConfigScrollY");
    const CurveActionTarget first{0, static_cast<unsigned>(BindAction::Axis_LY_Plus)};
    ok &= !KeySettingsPanel_ShowButtonThreshold();

    RememberCurveAction({1, 10});
    unsigned pad{}, action{};
    ok &= KeySettingsPanel_ActiveBinding(&pad, &action) && pad == 1 && action == 10;
    ok &= KeySettingsPanel_ShowButtonThreshold();

    auto sibling = key;
    sibling.outputCap = 0.75f;
    KeySettings_SetBindingCurve(hid, 0, 10, sibling);
    auto active = key;
    active.outputCap = 0.85f;
    KeySettings_SetBindingCurve(hid, 1, 10, active);
    auto edited = Ksp_GetActiveSettings();
    ok &= edited.outputCap == active.outputCap;
    edited.outputCap = 0.65f;
    Ksp_SaveActiveSettings(edited);
    KeyDeadzone stored{};
    ok &= Ksp_GetActiveSettings().outputCap == edited.outputCap;
    ok &= Ksp_Undo() && Ksp_GetActiveSettings().outputCap == active.outputCap;
    ok &= Ksp_Redo() && Ksp_GetActiveSettings().outputCap == edited.outputCap;
    ok &= KeySettings_GetBindingCurve(hid, 0, 10, stored) && stored.outputCap == sibling.outputCap;
    ok &= KeySettings_Get(hid).outputCap == key.outputCap;
    RememberCurveAction({0, 10});
    ok &= Ksp_GetActiveSettings().outputCap == sibling.outputCap && Ksp_CurveHistoryAvailable() == 0;
    RememberCurveAction({1, 10});

    key.useUnique = false;
    KeySettings_Set(hid, key);
    ok &= !ShowSeparateCurveToggle(key) && !KeySettingsPanel_ActiveBinding(nullptr, nullptr);
    key.useUnique = true;
    KeySettings_Set(hid, key);
    ok &= KeySettingsPanel_ActiveBinding(&pad, &action) && pad == 1 && action == 10;

    bindings.buttons[1][0][0] = 0;
    Bindings_Apply(bindings);
    ok &= KeySettingsPanel_ActiveBinding(&pad, &action) && pad == first.pad && action == first.action;

    halljoy::profile_runtime::Changed();
    KeySettings_ApplyBindingCurveSnapshot(savedCurves);
    Bindings_Apply(savedBindings);
    Settings_SetVirtualGamepadCount(savedPadCount);
    KeySettings_Set(hid, savedKey);
    g_kspSelectedHid = savedHid;
    RememberCurveAction(savedAction);
    DestroyWindow(page);
    return ok;
}
#endif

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
    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    const auto view = [parent](const HallJoyConfigLayoutRect& rect) { return Ksp_ToViewRect(parent, ConfigNativeRect(rect)); };

    if (Ksp_IsKeySelected())
    {
        Ksp_DrawToggleRow(parent, hdc, g, view(layout.unique), g_kspChkUnique,
            UiText(L"Override curve settings for this key"),
            Ksp_IsOverrideOnForKey(),
            true);
    }

    Ksp_DrawToggleRow(parent, hdc, g, view(layout.invert), g_kspChkInvert,
        UiText(L"Invert axis (press to release)"),
        Ksp_GetActiveSettings().invert,
        true);

    CustomPage_DrawText(hdc, UiText(L"Mode:"), view(layout.mode_label), UiTheme::Color_Text(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    CustomPage_DrawText(hdc, UiText(L"Preset:"), view(layout.preset_label), UiTheme::Color_Text(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    auto drawCombo = [&](HWND combo, RECT rc, const wchar_t* placeholder)
    {
        rc = Ksp_ToViewRect(parent, rc);
        if (combo)
            PremiumCombo::PaintRetainedFace(combo, hdc, rc, false,
                combo == g_kspComboProfile ? g_kspProfileIconHot : PremiumCombo::ExtraIconKind::None);
        else
            CustomPage_DrawText(hdc, UiText(placeholder), rc,
                UiTheme::Color_TextMuted(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    };
    drawCombo(g_kspComboMode, ConfigNativeRect(layout.mode), L"Linear");
    drawCombo(g_kspComboProfile, ConfigNativeRect(layout.preset), L"Custom");

    DrawCurveActions(parent,hdc,g);
}

void KeySettingsPanel_DrawCurveFeedback(HWND parent, HDC hdc, const RECT& paint)
{
    if (!g_kspCustomControls || !parent || !hdc) return;
    DrawButtonThreshold(parent, hdc, paint);

    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    const RECT infoRect = Ksp_ToViewRect(parent, ConfigNativeRect(layout.info));
    RECT visible{};
    if (IntersectRect(&visible, &infoRect, &paint))
    {
        wchar_t info[256]{};
        if (g_kspTxtInfo && IsWindow(g_kspTxtInfo))
            GetWindowTextW(g_kspTxtInfo, info, (int)_countof(info));
        CustomPage_DrawText(hdc, info, infoRect, UiTheme::Color_Text(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    const RECT reset = Ksp_ToViewRect(parent, ConfigNativeRect(layout.reset));
    if (IntersectRect(&visible, &reset, &paint))
    {
        const bool enabled = !IsUniformCurve(Ksp_GetActiveSettings());
#if defined(HALLJOY_RUST_MAPPING)
        if (halljoy_curve_reset_draw(hdc, &reset, WinUtil_GetDpiForWindowCompat(parent),
            RGB(255, 170, 0), g_kspResetHot, g_kspResetPressed, enabled)) return;
#endif
        Gdiplus::Graphics g(hdc);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        g.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHighQuality);
        CurveEditor_DrawResetButton(parent, g, reset, g_kspResetHot && enabled, g_kspResetPressed && enabled, enabled);
    }
}

void Ksp_InvalidateCurveFeedback(HWND parent)
{
    if (!g_kspCustomControls) return;

    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    const RECT info = Ksp_ToViewRect(parent, ConfigNativeRect(layout.info));
    const RECT reset = Ksp_ToViewRect(parent, ConfigNativeRect(layout.reset));
    InvalidateRect(parent, &info, FALSE);
    InvalidateRect(parent, &reset, FALSE);
}

#if defined(HALLJOY_RUST_MAPPING)
bool KeySettingsPanel_TestRustButtonThreshold(HWND page)
{
    constexpr uint16_t hid = 4;
    const auto savedGlobal = Settings_GetButtonPressThreshold();
    const auto savedKey = KeySettings_Get(hid);
    const auto savedHid = g_kspSelectedHid;
    const auto click = [&](UINT msg, const RECT& content, int x) {
        const auto view = Ksp_ToViewRect(page, content);
        SendMessageW(page, msg, msg == WM_LBUTTONUP ? 0 : MK_LBUTTON, MAKELPARAM(x, (view.top + view.bottom) / 2));
    };

    g_kspSelectedHid = 0;
    Settings_SetButtonPressThreshold(0.1f);
    auto layout = ButtonThresholdLayout(page);
    auto slider = ThresholdRect(layout.slider);
    click(WM_LBUTTONDOWN, slider, (slider.left + slider.right) / 2);
    bool ok = KeySettingsPanel_ButtonThresholdDragging() && Settings_GetButtonPressThreshold() > 0.45f;
    UpdateWindow(page);
    click(WM_MOUSEMOVE, slider, slider.left - 10);
    RECT dirty{};
    ok &= Settings_GetButtonPressThreshold() == 0.001f &&
        GetUpdateRect(page, &dirty, FALSE) != FALSE && dirty.top > 0;
    click(WM_LBUTTONUP, slider, slider.right + 10);
    ok &= !KeySettingsPanel_ButtonThresholdDragging() && Settings_GetButtonPressThreshold() == 1.0f;

    g_kspSelectedHid = hid;
    auto key = savedKey;
    key.useUnique = false;
    key.separateBindingCurves = false;
    key.useUniqueButtonThreshold = false;
    key.buttonPressThreshold = 0.37017f;
    KeySettings_Set(hid, key);
    const auto dormantThreshold = KeySettings_Get(hid).buttonPressThreshold;
    layout = ButtonThresholdLayout(page);
    slider = ThresholdRect(layout.slider);
    click(WM_LBUTTONDOWN, slider, (slider.left + slider.right) / 2);
    ok &= KeySettings_Get(hid).useUniqueButtonThreshold && !KeySettings_Get(hid).useUnique &&
        Settings_GetButtonPressThreshold() == 1.0f;
    SendMessageW(page, WM_CANCELMODE, 0, 0);
    ok &= !KeySettingsPanel_ButtonThresholdDragging() && !KeySettings_Get(hid).useUniqueButtonThreshold &&
        KeySettings_Get(hid).buttonPressThreshold == dormantThreshold;

    const auto label = ThresholdRect(layout.label);
    click(WM_LBUTTONDOWN, label, label.right - 2);
    click(WM_LBUTTONUP, label, label.right - 2);
    ok &= !KeySettings_Get(hid).useUniqueButtonThreshold &&
        KeySettings_Get(hid).buttonPressThreshold == dormantThreshold;
    const auto toggle = Ksp_ToggleSwitchRect(page, ThresholdRect(layout.toggle_row));
    click(WM_LBUTTONDOWN, toggle, toggle.left + 2);
    click(WM_LBUTTONUP, toggle, toggle.left + 2);
    ok &= KeySettings_Get(hid).useUniqueButtonThreshold;
    click(WM_LBUTTONDOWN, toggle, toggle.left + 2);
    click(WM_LBUTTONUP, toggle, toggle.left + 2);
    ok &= !KeySettings_Get(hid).useUniqueButtonThreshold && KeySettingsPanel_ButtonThreshold() == 1.0f;

    g_kspSelectedHid = 0;
    slider = ThresholdRect(ButtonThresholdLayout(page).slider);
    click(WM_LBUTTONDOWN, slider, (slider.left + slider.right) / 2);
    halljoy::profile_runtime::Changed();
    Settings_SetButtonPressThreshold(0.25f);
    click(WM_MOUSEMOVE, slider, slider.right - 5);
    ok &= Settings_GetButtonPressThreshold() == 0.25f && GetCapture() != page &&
        !KeySettingsPanel_ButtonThresholdDragging();

    Settings_SetButtonPressThreshold(savedGlobal);
    KeySettings_Set(hid, savedKey);
    g_kspSelectedHid = savedHid;
    return ok;
}
#endif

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
    constexpr int sliderY=352;
    auto mouse=[&](UINT msg,int x,int y) {
        const int scroll=(int)(INT_PTR)GetPropW(page,L"DD_ConfigScrollY");
        // The page has a fixed pixel size. High display scaling wraps the curve
        // selectors to a second row and makes the slider shorter than 12..532.
        const int extra=KeySettingsPanel_GraphExtraHeightPx(page)+KeySettingsPanel_EditorControlsExtraHeightPx(page);
        const auto slider=ButtonThresholdLayout(page).slider;
        const int px=y==sliderY ? slider.left+MulDiv(x-12,slider.right-slider.left,532-12) : S(page,x);
        SendMessageW(page,msg,0,MAKELPARAM(px,S(page,y)-KeySettingsPanel_HeaderOffsetPx(page)-scroll+extra));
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
    check(!KeySettings_Get(4).useUniqueButtonThreshold && KeySettings_Get(4).buttonPressThreshold==.37f &&
        !KeySettings_Get(4).useUnique && Settings_GetButtonPressThreshold()==globalBefore,13);
    mouse(WM_LBUTTONDOWN,24,386);mouse(WM_LBUTTONUP,24,386);
    check(KeySettings_Get(4).useUniqueButtonThreshold,14);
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
    check(ShowSeparateCurveToggle(KeySettings_Get(g_kspSelectedHid)) && !KeySettingsPanel_ActiveBinding(nullptr,nullptr),"eligible_off");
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
        for(unsigned i=0;i<list.size();++i)if(list[i].pad==pad && list[i].action==action){click(CurveActionRect(page,CurveActionAnchor(page),i));return true;}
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
    check(!KeySettingsPanel_ActiveBinding(nullptr,nullptr) && !ShowSeparateCurveToggle(KeySettings_Get(g_kspSelectedHid)),"global_inheritance_disables_separate");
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

static bool ApplySelectedPreset(HWND parent, int row, bool enableOverride)
{
    const auto* item = KeySettingsPanel_DisplayedPreset(row);
    if (!item) return false;

    KeyDeadzone preset{};
    // Explicit apply and revert always open the displayed file again.
    if (!KeyboardProfiles::LoadPreset(item->path, preset)) return false;
    if (enableOverride) EnsureOverrideOnForSelectedKey(parent);
    Ksp_StartCurveMorph(preset, true);
    Ksp_SaveActiveSettings(preset);
    SetPresetComboRow(row);
    g_kspProfileIconHot = PremiumCombo::ExtraIconKind::None;
    Ksp_SyncUI();
    Ksp_InvalidateCustomControls();
    Ksp_RequestSave(parent);
    return true;
}

bool KeySettingsPanel_RevertPresetEdits(HWND parent)
{
    return g_kspComboProfile &&
        ApplySelectedPreset(parent, PremiumCombo::GetCurSel(g_kspComboProfile), false);
}

bool KeySettingsPanel_HandleCustomControlsMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (!g_kspCustomControls || !parent)
        return false;

    if (!KeySettingsPanel_ButtonThresholdDragging() && HandleCurveActionsMouse(parent,msg,lParam))return true;
    if (HandleButtonThresholdMouse(parent,msg,lParam)) return true;
    POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    const RECT unique = Ksp_ToggleSwitchRect(parent, ConfigNativeRect(layout.unique));
    const RECT invert = Ksp_ToggleSwitchRect(parent, ConfigNativeRect(layout.invert));
    const RECT mode = ConfigNativeRect(layout.mode);
    const RECT profile = ConfigNativeRect(layout.preset);

    bool overUnique = Ksp_IsKeySelected() && Ksp_PointInRect(unique, pt);
    bool overInvert = Ksp_PointInRect(invert, pt);
    bool overMode = Ksp_PointInRect(mode, pt);
    bool overProfile = Ksp_PointInRect(profile, pt);
    const bool overReset = msg != WM_MOUSELEAVE && Ksp_PointInRect(ConfigNativeRect(layout.reset), pt);
    const bool resetEnabled = !IsUniformCurve(Ksp_GetActiveSettings());
    // Save/Revert icons inside the retained Preset face act as their own buttons.
    const PremiumCombo::ExtraIconKind profileIcon = msg != WM_MOUSELEAVE && overProfile && g_kspComboProfile
        ? PremiumCombo::HitTestRetainedExtraIcon(g_kspComboProfile, profile, pt)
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
            SendMessageW(parent, PremiumCombo::MsgExtraIcon(),
                MAKEWPARAM((UINT)profileIcon, (UINT)KSP_ID_PROFILE), (LPARAM)g_kspComboProfile);
            return true;
        }

        KeySettingsPanel_CloseCustomPopups();
        const RECT view = Ksp_ToViewRect(parent, overMode ? mode : profile);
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
        if (halljoy::display_pacer::FrameTimersEnabled() && !HallJoyUiVisible(parent)) {
            g_kspMorph.running = false;
            Ksp_GraphCancelSelectionFade();
            StopMorphTimer();
            return;
        }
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

        const auto target = Ksp_CurveWithMode(Ksp_GetActiveSettings(), static_cast<unsigned>(sel));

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
        const int row = PremiumCombo::GetCurSel(g_kspComboProfile);
        if (KeySettingsPanel_IsPresetCreateRow(row))
        {
            PremiumCombo::SetExtraIcon(g_kspComboProfile, PremiumCombo::ExtraIconKind::None);
            KeyboardProfiles::SetDirty(false);
            return true;
        }

        if (KeySettingsPanel_DisplayedPreset(row))
        {
            if (!ApplySelectedPreset(parent, row, true))
                UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());
        }
        else
            SetPresetComboRow(-1);
        return true;
    }

    if (id == 9999)
    {
        KeySettingsPanel_RefreshPresetCatalog(false);
        return true;
    }

    (void)lParam;
    return false;
}

bool KeySettingsPanel_HandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    bool res = Ksp_GraphHandleMouse(parent, msg, wParam, lParam);

    if (res && (msg == WM_LBUTTONUP || msg == WM_MOUSEWHEEL))
    {
        Ksp_StartCurveMorph(Ksp_GetActiveSettings(), false);
        UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());
    }

    return res;
}

bool KeySettingsPanel_HandleCurveContextMenu(HWND parent, LPARAM lParam)
{
    if (parent != g_kspParent || KeySettingsPanel_CurveDragging()) return false;
    const POINT screen{static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam))};
    if (screen.x == -1 && screen.y == -1) return false;

    POINT client = screen;
    RECT graph{}, viewport{};
    if (!ScreenToClient(parent, &client) || !GetClientRect(parent, &viewport) ||
        !KeySettingsPanel_GetGraphRect(parent, &graph) ||
        !PtInRect(&viewport, client) || !PtInRect(&graph, client))
        return false;

    KeySettingsPanel_CloseCustomPopups();
    const auto revision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
    const auto target = Ksp_CurveHistoryTarget();
    const auto available = Ksp_CurveHistoryAvailable();
    constexpr UINT undo = 1, redo = 2;
    const UINT selected = halljoy::ui_menu::Track(parent, {
        {undo, UiText(L"Undo"), {}, nullptr, (available & 1u) != 0},
        {redo, UiText(L"Redo"), {}, nullptr, (available & 2u) != 0},
    }, screen);
    if (!selected || parent != g_kspParent || !IsWindowVisible(parent) ||
        revision != halljoy::profile_runtime::revision.load(std::memory_order_acquire) ||
        target != Ksp_CurveHistoryTarget())
        return true;

    if (selected == redo ? Ksp_Redo() : Ksp_Undo())
    {
        UpdateDirtyIcon_ForCurrentSelection(Ksp_GetActiveSettings());
        Ksp_SyncUI();
        Ksp_InvalidateCustomControls();
        InvalidateRect(parent, nullptr, FALSE);
        Ksp_RequestSave(parent);
    }
    return true;
}

void KeySettingsPanel_DrawGraph(HDC hdc, const RECT& rc)
{
    Ksp_GraphDraw(hdc, rc);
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

int KeySettingsPanel_HeaderOffsetPx(HWND parent)
{
    const bool compact = g_kspCustomControls && !Ksp_IsKeySelected();
    const int separateHeight = KeySettingsPanel_SeparateCurveSectionHeightPx(parent);
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_header_offset(WinUtil_GetDpiForWindowCompat(parent), compact, separateHeight);
#else
    return (compact ? S(parent, 28) : 0) - separateHeight;
#endif
}

static HallJoyConfigEditorWidths Ksp_EditorWidths(HWND parent, UINT dpi)
{
    static UINT cachedDpi{};
    static auto cachedLanguage = halljoy::ui_language::Language::Count;
    static HallJoyConfigEditorWidths widths{};
    const auto language = halljoy::ui_language::Get();
    if (dpi != cachedDpi || language != cachedLanguage) {
        const CustomPageTextMetrics text(parent);
        widths = { text.Width(UiText(L"Mode:")), text.Width(UiText(L"Preset:")),
            std::max(text.Width(UiText(L"Smooth")), text.Width(UiText(L"Linear"))) + S(parent, 48),
            text.Width(UiText(L"Custom")) + S(parent, 64) };
        cachedDpi = dpi;
        cachedLanguage = language;
    }
    return widths;
}

int KeySettingsPanel_EditorControlsExtraHeightPx(HWND parent)
{
    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    return layout.preset.top - layout.mode.top;
}

HallJoyConfigEditorLayout KeySettingsPanel_GetEditorLayout(HWND parent)
{
    RECT client{};
    GetClientRect(parent, &client);
    const int offset = KeySettingsPanel_HeaderOffsetPx(parent);
    int graphWidth{}, extra{};
    KeySettingsPanel_GetGraphSizePx(parent, &graphWidth, &extra);
    const auto dpi = WinUtil_GetDpiForWindowCompat(parent);
    const auto widths = Ksp_EditorWidths(parent, dpi);
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_config_editor_layout(dpi, client.right, offset, graphWidth, extra, &widths);
#else
    const auto scale = [&](int px) { return S(parent, px); };
    const auto rect = [](int x, int y, int w, int h) -> HallJoyConfigLayoutRect { return {x, y, x + w, y + h}; };
    const int left = scale(12);
    const int y = scale(252) - offset + extra;
    const int size = scale(28);
    const int gap = scale(8), labelGap = scale(4), groupGap = scale(20);
    const int available = std::max(0, static_cast<int>(client.right) - left - scale(21));
    const int modeLabelW = std::max(scale(45), widths.mode_label + labelGap);
    const int presetLabelW = std::max(scale(64), widths.preset_label + labelGap);
    const int modeW = std::max(scale(160), widths.mode);
    const int preferred = modeLabelW + modeW + groupGap + presetLabelW +
        std::max(scale(120), widths.preset) + gap + size;
    const bool stacked = preferred > available;
    const int rows = stacked ? size + gap : 0;
    const int right = left + std::min(std::max(preferred, scale(520)), available);
    const int resetX = std::max(left, right - size);
    const int modeX = left + std::min(modeLabelW, std::max(0, available - size));
    const int modeRight = std::min(modeX + modeW, right);
    const int presetLabelX = stacked ? left : modeRight + groupGap;
    const int presetRight = std::max(presetLabelX, resetX - gap);
    const int presetX = std::min(presetLabelX + presetLabelW, std::max(presetLabelX, presetRight - size));
    return {
        rect(left, scale(12), scale(520), scale(26)),
        {left, scale(40), scale(532), scale(40) + scale(26)},
        {left, scale(40) + scale(30), scale(532), scale(40) + scale(56)},
        rect(left, scale(40) - offset, scale(520), scale(26)),
        rect(left, scale(70) - offset, scale(520), scale(20)),
        rect(left, scale(86) - offset, graphWidth, scale(160) + extra),
        rect(left, scale(286) - offset + extra + rows, std::max(static_cast<int>(client.right) - 2 * left, scale(60)), scale(20)),
        rect(left, y + scale(6), std::max(0, modeX - left - labelGap), scale(20)),
        rect(presetLabelX, y + scale(6) + rows, std::max(0, presetX - presetLabelX - labelGap), scale(20)),
        rect(modeX, y, modeRight - modeX, size),
        rect(presetX, y + rows, presetRight - presetX, size),
        rect(resetX, y + rows, right - resetX, size),
    };
#endif
}

static RECT Ksp_UniqueToggleRect(HWND parent)
{
    return ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).unique);
}

static RECT Ksp_InvertToggleRect(HWND parent)
{
    return ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).invert);
}

static RECT Ksp_InfoRect(HWND parent)
{
    return ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).info);
}

#if defined(HALLJOY_RUST_MAPPING)
RECT KeySettingsPanel_TestComboFaceRect(HWND parent, bool preset)
{
    const auto layout = KeySettingsPanel_GetEditorLayout(parent);
    return ConfigNativeRect(preset ? layout.preset : layout.mode);
}
#endif

void CurveEditor_DrawResetButton(HWND parent, Gdiplus::Graphics& g, const RECT& rc,
    bool hot, bool pressed, bool enabled, COLORREF accent)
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
    const auto color = [accent](BYTE alpha) {
        return Gdiplus::Color(alpha, GetRValue(accent), GetGValue(accent), GetBValue(accent));
    };
    const auto topC = color(topAlpha), bottomC = color(bottomAlpha);

    const Gdiplus::PointF triangle[3] = {
        Gdiplus::PointF(plot.X, plot.GetBottom()),          // start: bottom-left
        Gdiplus::PointF(plot.GetRight(), plot.Y),           // end: top-right
        Gdiplus::PointF(plot.GetRight(), plot.GetBottom()), // area under the line
    };
    Gdiplus::RectF gradientRect = plot;
    gradientRect.Inflate(0.0f, 0.5f); // avoid GDI+ edge wrap on the exact bounds
    Gdiplus::LinearGradientBrush fillBrush(gradientRect, topC, bottomC, Gdiplus::LinearGradientModeVertical);
    g.FillPolygon(&fillBrush, triangle, 3);

    Gdiplus::Pen line(color(lineAlpha), std::max(1.5f, (float)S(parent, 2)));
    line.SetStartCap(Gdiplus::LineCapRound);
    line.SetEndCap(Gdiplus::LineCapRound);
    g.DrawLine(&line, triangle[0], triangle[1]);
}

#if defined(HALLJOY_RUST_MAPPING)
void CurveEditor_DrawSwitch(HWND parent, HDC hdc, Gdiplus::Graphics& g, const RECT& rc,
    const wchar_t* label, bool checked)
{
    Ksp_DrawToggleRow(parent, hdc, g, rc, nullptr, label, checked, true);
}
#endif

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
#if defined(HALLJOY_RUST_MAPPING)
    const HallJoyConfigLayoutRect bounds{row.left, row.top, row.right, row.bottom};
    return ConfigNativeRect(halljoy_config_curve_switch(&bounds));
#else
    int h = row.bottom - row.top;
    int sw = (int)std::lround(std::clamp((float)h * 1.55f, 36.0f, 54.0f));
    int sh = (int)std::lround(std::clamp((float)h * 0.78f, 18.0f, 28.0f));
    int sy = row.top + (h - sh) / 2;
    return RECT{ row.left, sy, row.left + sw, sy + sh };
#endif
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

