// keyboard_render.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <unordered_map>
#include <array>
#include <string>
#include <vector>

#include <d2d1.h>
#include <dwrite.h>
#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwrite.lib")

#include "keyboard_render.h"
#include "mouse_bind_codes.h"
#include "keyboard_canvas.h"
#include "../../HallJoyRust/include/halljoy_remap_drop.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_keyboard_window_layout.h"
#endif
#if defined(HALLJOY_RUST_MAPPING)
#include "test_thread_desktop.h"
#endif
#include "key_shape_win.h"
#include "analog_key_codes.h"
#include "digital_keyboard_state.h"
#include "backend.h"
#include "settings.h"
#include "ui_theme.h"

#include "binding_actions.h"
#include "bindings.h"
#include "remap_icons.h"
#include "win_util.h"
#include "key_settings.h"

static constexpr COLORREF KEY_INNER_BG = RGB(28, 28, 28);

DWORD KeyboardRender_AnimationTick()
{
    const auto now = std::chrono::steady_clock::now().time_since_epoch();
    return static_cast<DWORD>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

// ---------------- anim helpers ----------------
static inline float Clamp01(float v) { return (v < 0.0f) ? 0.0f : (v > 1.0f ? 1.0f : v); }
static inline float EaseOutQuad(float t) { t = Clamp01(t); return t * (2.0f - t); }
static inline float EaseOutCubic(float t)
{
    t = Clamp01(t);
    float inv = 1.0f - t;
    return 1.0f - inv * inv * inv;
}

static inline COLORREF LerpColor(COLORREF a, COLORREF b, float t)
{
    t = Clamp01(t);
    int ar = (int)GetRValue(a), ag = (int)GetGValue(a), ab = (int)GetBValue(a);
    int br = (int)GetRValue(b), bg = (int)GetGValue(b), bb = (int)GetBValue(b);
    int rr = (int)lroundf((float)ar + ((float)br - (float)ar) * t);
    int rg = (int)lroundf((float)ag + ((float)bg - (float)ag) * t);
    int rb = (int)lroundf((float)ab + ((float)bb - (float)ab) * t);
    rr = std::clamp(rr, 0, 255);
    rg = std::clamp(rg, 0, 255);
    rb = std::clamp(rb, 0, 255);
    return RGB(rr, rg, rb);
}

// ---------------- selection glow anim (UI thread only) ----------------
enum SelAnimMode : uint8_t { SEL_NONE = 0, SEL_IN = 1, SEL_OUT = 2 };

static std::array<uint8_t, halljoy::keycode::kCount> g_selLast{};
static std::array<uint8_t, halljoy::keycode::kCount> g_selMode{};
static std::array<DWORD, halljoy::keycode::kCount>   g_selStartTick{};

static void SelAnim_Notify(uint16_t hid, bool selected, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return;

    uint8_t prev = g_selLast[hid];
    uint8_t cur = selected ? 1u : 0u;

    if (cur && !prev)
    {
        g_selMode[hid] = SEL_IN;
        g_selStartTick[hid] = now;
    }
    else if (!cur && prev)
    {
        g_selMode[hid] = SEL_OUT;
        g_selStartTick[hid] = now;
    }

    g_selLast[hid] = cur;
}

static float SelAnim_GetT(uint16_t hid, bool selected, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return selected ? 1.0f : 0.0f;

    constexpr DWORD IN_MS = 80;
    constexpr DWORD OUT_MS = 170;

    uint8_t mode = g_selMode[hid];

    if (selected && mode == SEL_NONE) return 1.0f;
    if (!selected && mode == SEL_NONE) return 0.0f;

    DWORD dt = now - g_selStartTick[hid];
#if defined(HALLJOY_RUST_MAPPING)
    if (dt >= (mode == SEL_IN ? IN_MS : OUT_MS)) g_selMode[hid] = SEL_NONE;
    return halljoy_key_selection_v1(mode == SEL_IN, dt);
#else
    if (mode == SEL_IN)
    {
        float t = EaseOutCubic((float)dt / (float)IN_MS);
        if (dt >= IN_MS) g_selMode[hid] = SEL_NONE;
        return Clamp01(t);
    }
    if (mode == SEL_OUT)
    {
        float t = 1.0f - EaseOutCubic((float)dt / (float)OUT_MS);
        if (dt >= OUT_MS) g_selMode[hid] = SEL_NONE;
        return Clamp01(t);
    }

    return selected ? 1.0f : 0.0f;
#endif
}

// ---------------- gear anim (UI thread only) ----------------
enum GearAnimMode : uint8_t { GEAR_NONE = 0, GEAR_APPEAR = 1, GEAR_DISAPPEAR = 2 };

static std::array<uint8_t, halljoy::keycode::kCount>  g_lastOverride{};
static std::array<uint8_t, halljoy::keycode::kCount>  g_gearMode{};
static std::array<DWORD, halljoy::keycode::kCount>    g_gearStartTick{};

// NEW: current selected HID (from UI) so renderer can run "gear wow spin" only while editing that key
static uint16_t g_renderSelectedHid = 0;

static void GearAnim_NotifyOverrideState(uint16_t hid, bool overrideOn, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return;

    uint8_t prev = g_lastOverride[hid];
    uint8_t cur = overrideOn ? 1u : 0u;

    if (cur && !prev)
    {
        g_gearMode[hid] = GEAR_APPEAR;
        g_gearStartTick[hid] = now;
    }
    else if (!cur && prev)
    {
        g_gearMode[hid] = GEAR_DISAPPEAR;
        g_gearStartTick[hid] = now;
    }

    g_lastOverride[hid] = cur;
}

// Preview frames can outpace WM_TIMER. Expire the one-shot on either
// clock so an already finished gear never asks for another frame.
static bool GearAnim_Active(uint16_t hid, DWORD now)
{
    const auto mode = g_gearMode[hid];
    if (mode == GEAR_NONE) return false;
    constexpr DWORD appearWithSpinMs = 1000, disappearMs = 160;
    if (now - g_gearStartTick[hid] < (mode == GEAR_APPEAR ? appearWithSpinMs : disappearMs))
        return true;
    g_gearMode[hid] = GEAR_NONE;
    return false;
}

// ---------------- IMPACT FLASH ANIM (NEW) ----------------
static std::array<bool, halljoy::keycode::kCount>  g_impactWasFull{};
static std::array<DWORD, halljoy::keycode::kCount> g_impactStartTick{};
static std::array<bool, halljoy::keycode::kCount>  g_impactActive{};

static void ImpactAnim_NotifyValue(uint16_t hid, float v01, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return;

    bool isFull = (v01 >= 0.999f);
    bool wasFull = g_impactWasFull[hid];

    if (isFull && !wasFull)
    {
        // Trigger flash
        g_impactActive[hid] = true;
        g_impactStartTick[hid] = now;
    }

    g_impactWasFull[hid] = isFull;
}

static float ImpactAnim_GetAlpha(uint16_t hid, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return 0.0f;
    if (!g_impactActive[hid]) return 0.0f;

    constexpr DWORD FLASH_MS = 250;
    DWORD dt = now - g_impactStartTick[hid];

    if (dt >= FLASH_MS)
    {
        g_impactActive[hid] = false;
        return 0.0f;
    }

#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_key_impact_v1(dt);
#else
    float t = (float)dt / (float)FLASH_MS;
    // Fast attack, slow decay
    // t=0 -> alpha=1.0, t=1 -> alpha=0.0
    return 1.0f - EaseOutQuad(t);
#endif
}

// ---------------- GEAR WOW SPIN (NEW) ----------------
#if defined(HALLJOY_RUST_MAPPING)
static constexpr uint16_t GSPIN_NONE = 0;
static HallJoyGearSpin g_gspin{};
static void GearSpin_Start(uint16_t hid, DWORD now) { halljoy_remap_spin_v1(g_gspin, 1, hid, now); }
static void GearSpin_BeginStop(DWORD now) { halljoy_remap_spin_v1(g_gspin, 2, 0, now); }
static void GearSpin_Tick(DWORD now) { halljoy_remap_spin_v1(g_gspin, 0, 0, now); }
#else
enum GearSpinPhase : uint8_t
{
    GSPIN_NONE = 0,
    GSPIN_ACCEL,
    GSPIN_DECEL,
    GSPIN_IDLE,
    GSPIN_STOP
};

struct GearSpinState
{
    uint16_t hid = 0;
    GearSpinPhase phase = GSPIN_NONE;

    DWORD lastTick = 0;
    DWORD phaseStartTick = 0;

    float angle = 0.0f;       // radians
    float vel = 0.0f;         // rad/s

    float stopFromVel = 0.0f; // rad/s at stop start
};

static GearSpinState g_gspin;

static constexpr float GEARSPIN_BURST_VEL = 16.0f; // rad/s (softer burst)
static constexpr float GEARSPIN_IDLE_VEL = 1.15f; // rad/s (slow idle while editing)
static constexpr DWORD GEARSPIN_ACCEL_MS = 80;    // quicker ramp-up
static constexpr DWORD GEARSPIN_DECEL_MS = 420;   // shorter decel to idle
static constexpr DWORD GEARSPIN_STOP_MS = 320;   // a bit quicker stop

static float WrapAngleRad(float a)
{
    constexpr float TWO_PI = 6.28318530718f;
    if (!std::isfinite(a)) return 0.0f;
    a = fmodf(a, TWO_PI);
    if (a < 0.0f) a += TWO_PI;
    return a;
}

static float PhaseT01(DWORD now, DWORD start, DWORD durMs)
{
    if (durMs == 0) return 1.0f;
    DWORD dt = now - start;
    float t = (float)dt / (float)durMs;
    return Clamp01(t);
}

static void GearSpin_Clear()
{
    g_gspin = GearSpinState{};
}

static void GearSpin_Start(uint16_t hid, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return;

    if (g_gspin.hid != hid)
    {
        // new key: reset angle for a clean premium burst
        g_gspin.angle = 0.0f;
    }

    g_gspin.hid = hid;
    g_gspin.phase = GSPIN_ACCEL;
    g_gspin.phaseStartTick = now;
    g_gspin.lastTick = now;
    g_gspin.vel = 0.0f;
    g_gspin.stopFromVel = 0.0f;
}

static void GearSpin_BeginStop(DWORD now)
{
    if (g_gspin.phase == GSPIN_NONE) return;
    if (g_gspin.phase == GSPIN_STOP) return;

    g_gspin.phase = GSPIN_STOP;
    g_gspin.phaseStartTick = now;
    g_gspin.lastTick = now;
    g_gspin.stopFromVel = g_gspin.vel;
}

static void GearSpin_Tick(DWORD now)
{
    if (g_gspin.phase == GSPIN_NONE || g_gspin.hid == 0) return;

    DWORD dtMs = (g_gspin.lastTick == 0) ? 0 : (now - g_gspin.lastTick);
    g_gspin.lastTick = now;

    float dt = (float)dtMs / 1000.0f;
    dt = std::clamp(dt, 0.0f, 0.050f);

    switch (g_gspin.phase)
    {
    case GSPIN_ACCEL:
    {
        float t = PhaseT01(now, g_gspin.phaseStartTick, GEARSPIN_ACCEL_MS);
        float e = EaseOutCubic(t);
        g_gspin.vel = GEARSPIN_BURST_VEL * e;

        if (t >= 1.0f - 1e-4f)
        {
            g_gspin.phase = GSPIN_DECEL;
            g_gspin.phaseStartTick = now;
        }
        break;
    }
    case GSPIN_DECEL:
    {
        float t = PhaseT01(now, g_gspin.phaseStartTick, GEARSPIN_DECEL_MS);
        float e = EaseOutCubic(t);
        g_gspin.vel = GEARSPIN_BURST_VEL + (GEARSPIN_IDLE_VEL - GEARSPIN_BURST_VEL) * e;

        if (t >= 1.0f - 1e-4f)
        {
            g_gspin.phase = GSPIN_IDLE;
            g_gspin.phaseStartTick = now;
            g_gspin.vel = GEARSPIN_IDLE_VEL;
        }
        break;
    }
    case GSPIN_IDLE:
        g_gspin.vel = GEARSPIN_IDLE_VEL;
        break;

    case GSPIN_STOP:
    {
        float t = PhaseT01(now, g_gspin.phaseStartTick, GEARSPIN_STOP_MS);
        float e = EaseOutCubic(t);
        g_gspin.vel = g_gspin.stopFromVel * (1.0f - e);

        if (t >= 1.0f - 1e-4f)
        {
            GearSpin_Clear();
            return;
        }
        break;
    }
    default: break;
    }

    g_gspin.angle = WrapAngleRad(g_gspin.angle + g_gspin.vel * dt);
}

#endif
static float GearSpin_GetAngle(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) return 0.0f;
    if (g_gspin.hid != hid) return 0.0f;
    if (g_gspin.phase == GSPIN_NONE) return 0.0f;
    return g_gspin.angle;
}

// ---------------- digital (Windows keydown) state ----------------
static std::array<uint8_t, halljoy::keycode::kCount> g_digLast{};

static bool IsDigitalDownByHid(uint16_t hid)
{
    return halljoy::digital_keyboard::state.IsDown(hid);
}

// ------------------------------------------------

struct DropHoverFade
{
    DWORD started = 0;
    float from = 0.0f;
    bool highlighted = false;
    bool active = false;
};

static std::array<DropHoverFade, halljoy::keycode::kCount> g_dropHover;

float KeyboardRender_DropHoverAlpha(uint16_t hid, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return 0.0f;
    const auto& fade = g_dropHover[hid];
    if (fade.active) return halljoy_remap_hover_alpha(fade.from, now - fade.started, fade.highlighted);
    return fade.highlighted ? 1.0f : 0.0f;
}

void KeyboardRender_RetargetDropHover(uint16_t hid, bool highlighted, DWORD now)
{
    if (!halljoy::keycode::IsSupported(hid)) return;
    auto& fade = g_dropHover[hid];
    if (fade.highlighted == highlighted) return;
    const float from = KeyboardRender_DropHoverAlpha(hid, now);
    fade = {now, from, highlighted, from != static_cast<float>(highlighted)};
}

int KeyboardRender_GetAnimatingHids(uint16_t* outHids, int cap)
{
    if (!outHids || cap <= 0) return 0;
    halljoy::digital_keyboard::state.Advance(GetTickCount64());

    const DWORD now = KeyboardRender_AnimationTick();

    // --- Gear wow spin: keep spinning only while the key remains selected and Override is enabled ---
    if (g_gspin.phase != GSPIN_NONE && g_gspin.hid != 0)
    {
        bool keep =
            (g_renderSelectedHid == g_gspin.hid) &&
            KeySettings_GetUseUnique(g_gspin.hid);

        if (!keep)
            GearSpin_BeginStop(now);
    }

    GearSpin_Tick(now);

    constexpr DWORD SEL_IN_MS = 80;
    constexpr DWORD SEL_OUT_MS = 170;

    int n = 0;

    auto pushUnique = [&](uint16_t hid)
        {
            for (int i = 0; i < n; ++i) if (outHids[i] == hid) return;
            if (n < cap) outHids[n++] = hid;
        };

    for (uint16_t hid = 1; hid < halljoy::keycode::kCount; ++hid)
    {
        // digital state changes
        {
            bool down = IsDigitalDownByHid(hid);
            uint8_t cur = down ? 1u : 0u;
            if (cur != g_digLast[hid])
            {
                g_digLast[hid] = cur;
                pushUnique(hid);
            }
        }

        // Every drawable code animates, including extended vendor keys such as
        // Keychron RGB (0x404) and Wooting Profile/Mode keys. A shorter allow
        // list left their impact flash frozen until an unrelated repaint.
        // gear state (fast-path)
        bool overrideOn = KeySettings_GetUseUnique(hid);
        GearAnim_NotifyOverrideState(hid, overrideOn, now);

        if (GearAnim_Active(hid, now)) pushUnique(hid);

        // selection anim check
        {
            uint8_t mode = g_selMode[hid];
            if (mode != SEL_NONE)
            {
                DWORD dt = now - g_selStartTick[hid];
                DWORD end = (mode == SEL_IN) ? SEL_IN_MS : SEL_OUT_MS;
                if (dt >= end) g_selMode[hid] = SEL_NONE;
                else pushUnique(hid);
            }
        }

        auto& hover = g_dropHover[hid];
        if (hover.active) {
            pushUnique(hid); // Also paint the final zero-opacity frame on the native controls.
            hover.active = KeyboardRender_DropHoverAlpha(hid, now) != static_cast<float>(hover.highlighted);
        }

        // impact flash check
        if (g_impactActive[hid])
        {
            // check if finished
            if (ImpactAnim_GetAlpha(hid, now) > 0.001f)
                pushUnique(hid);
        }
    }

    // Ensure wow-spin key is redrawn every tick while active (including idle + stop)
    if (g_gspin.phase != GSPIN_NONE && g_gspin.hid != 0)
        pushUnique(g_gspin.hid);

    return n;
}

// ------------------------------------------------

float KeyboardRender_ReadAnalog01(uint16_t hid)
{
    if (hid == 0) return 0.0f;
    if (halljoy::keycode::IsSupported(hid))
        return BackendUI_GetAnalogDepth(hid);
    return 0.0f;
}

static int FindIconIndexByAction(BindAction a)
{
    if (BindingAction_IsMidi(a)) return RemapIcons_Count() + BindingAction_MidiAddress(a);
    int n = RemapIcons_Count();
    for (int i = 0; i < n; ++i)
        if (RemapIcons_Get(i).action == a) return i;
    return -1;
}

static int GetStyleVariantForPad(int padIndex, int totalPads)
{
    totalPads = std::clamp(totalPads, 1, 4);
    padIndex = std::clamp(padIndex, 0, 3);
    if (totalPads <= 1) return 0;
    return std::clamp(Bindings_GetPadStyleVariant(padIndex), 1, 4);
}

struct BoundIconEntry
{
    int iconIdx = -1;
    int styleVariant = 0;
    bool landing = false;
};

struct SuppressedBindingState
{
    bool enabled = false;
    uint16_t hid = 0;
    int padIndex = 0;
    BindAction action{};
};

static SuppressedBindingState g_suppressedBinding;
static std::array<SuppressedBindingState, static_cast<size_t>(BindingLandingOwner::Count)> g_landingBindings;

void KeyboardRender_SetLandingBinding(BindingLandingOwner owner, uint16_t hid, int padIndex, BindAction action)
{
    g_landingBindings[static_cast<size_t>(owner)] = {hid != 0, hid, padIndex, action};
}

static bool BindingHasLandingGhost(uint16_t hid, int pad, BindAction action)
{
    return std::any_of(g_landingBindings.begin(), g_landingBindings.end(), [=](const auto& binding) {
        return binding.enabled && binding.hid == hid && binding.padIndex == pad && binding.action == action;
    });
}

void KeyboardRender_SetSuppressedBinding(uint16_t hid, int padIndex, BindAction action)
{
    g_suppressedBinding.enabled = (hid != 0);
    g_suppressedBinding.hid = hid;
    g_suppressedBinding.padIndex = std::clamp(padIndex, 0, 3);
    g_suppressedBinding.action = action;
}

void KeyboardRender_ClearSuppressedBinding()
{
    g_suppressedBinding = SuppressedBindingState{};
}

static int CollectDisplayedIconsByHid(uint16_t hid, BoundIconEntry out[4])
{
    if (out)
    {
        for (int i = 0; i < 4; ++i) out[i] = BoundIconEntry{};
    }
    if (!hid) return 0;

    int pads = Backend_GetVirtualGamepadsEnabled() ? std::clamp(Backend_GetVirtualGamepadCount(), 1, 4) : 0;
    DisplayedBinding visible[4]{};
    const int hiddenPad = g_suppressedBinding.enabled && g_suppressedBinding.hid == hid
        ? g_suppressedBinding.padIndex : -1;
    const int actions = BindingActions_Visible(hid, pads, hiddenPad, g_suppressedBinding.action, visible);
    int count = 0;
    for (int i = 0; i < actions; ++i) {
        const auto [pad, action] = visible[i];
        const int icon = FindIconIndexByAction(action);
        if (icon < 0) continue;
        if (out) out[count] = {icon, BindingAction_IsMidi(action) ? 0 : GetStyleVariantForPad(pad, pads),
            BindingHasLandingGhost(hid, pad, action)};
        ++count;
    }
    return count;
}

// ---------------- Bound icon cache ----------------
struct CachedGlyph
{
    int size = 0;
    HDC dc = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    void* bits = nullptr;
};

static std::unordered_map<uint64_t, CachedGlyph> g_glyphCache;
static constexpr size_t kGlyphCacheMaxEntries = 256;

static uint64_t MakeGlyphKey(int iconIdx, int size, int styleVariant)
{
    styleVariant = std::clamp(styleVariant, 0, 15);
    return (uint64_t)(uint32_t)iconIdx |
        ((uint64_t)(uint32_t)styleVariant << 16) |
        ((uint64_t)(uint32_t)size << 32);
}

static void Glyph_Free(CachedGlyph& g)
{
    if (g.dc)
    {
        if (g.oldBmp) SelectObject(g.dc, g.oldBmp);
        g.oldBmp = nullptr;
    }
    if (g.bmp)
    {
        DeleteObject(g.bmp);
        g.bmp = nullptr;
    }
    if (g.dc)
    {
        DeleteDC(g.dc);
        g.dc = nullptr;
    }
    g.bits = nullptr;
    g.size = 0;
}

static void GlyphCache_EvictOneIfFull()
{
    if (g_glyphCache.size() < kGlyphCacheMaxEntries)
        return;
    auto oldest = g_glyphCache.begin();
    Glyph_Free(oldest->second);
    g_glyphCache.erase(oldest);
}

static CachedGlyph* Glyph_GetOrCreate(int iconIdx, int size, int styleVariant)
{
    if (iconIdx < 0 || size <= 0) return nullptr;

    uint64_t key = MakeGlyphKey(iconIdx, size, styleVariant);
    auto it = g_glyphCache.find(key);
    if (it != g_glyphCache.end())
        return &it->second;

    CachedGlyph cg;
    cg.size = size;

    HDC screen = GetDC(nullptr);
    cg.dc = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    cg.bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &cg.bits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!cg.dc || !cg.bmp || !cg.bits)
    {
        Glyph_Free(cg);
        return nullptr;
    }

    cg.oldBmp = SelectObject(cg.dc, cg.bmp);

    std::memset(cg.bits, 0, (size_t)size * (size_t)size * 4);

    RECT rc{ 0, 0, size, size };
    RemapIcons_DrawGlyphAA(cg.dc, rc, iconIdx, false, kBoundGlyphPadding, styleVariant);

    GlyphCache_EvictOneIfFull();
    auto [insIt, ok] = g_glyphCache.emplace(key, cg);
    if (!ok)
    {
        Glyph_Free(cg);
        return nullptr;
    }

    return &insIt->second;
}

// =============================================================================
// Direct2D key renderer
// =============================================================================
// One drawing path for the keyboard canvas (ID2D1HwndRenderTarget) and for
// owner-draw users such as the layout editor (ID2D1DCRenderTarget). Fills on
// whole pixels are aliased (crisp, and pixels outside a key stay untouched);
// strokes, text, the gear and the fractional analog edge are anti-aliased.

struct KeyPaintPlan {
    RECT inner;
    RECT hover;
    int innerInset;
    int hoverInset;
    float wholeRows;
    float partialRow;
    int labelPx;
    int iconCount;
    RECT icons[4];
};
static_assert(sizeof(KeyPaintPlan) == 120);

#if defined(HALLJOY_RUST_MAPPING)
extern "C" int halljoy_key_icon_rects_v1(const RECT* key, LONG notchX, UINT dpi, int iconPx,
    int count, RECT (*out)[4]);
extern "C" void halljoy_key_paint_plan_v1(const RECT* key, LONG notchX, LONG notchY, UINT dpi,
    int iconPx, int count, float depth, KeyPaintPlan* plan);

static bool g_rustKeyPaint = true;

void KeyboardRender_EnableRustPaint(bool enabled) { g_rustKeyPaint = enabled; }
#endif

namespace {

D2D1_COLOR_F Rgb(COLORREF c, float alpha = 1.0f)
{
    return D2D1::ColorF(GetRValue(c) / 255.0f, GetGValue(c) / 255.0f, GetBValue(c) / 255.0f, alpha);
}

template <class T>
void SafeRelease(T*& p)
{
    if (p) { p->Release(); p = nullptr; }
}

IDWriteFactory* DWrite()
{
    static IDWriteFactory* factory = [] {
        IDWriteFactory* created = nullptr;
        if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                reinterpret_cast<IUnknown**>(&created))))
            created = nullptr;
        return created;
    }();
    return factory;
}

// Device-independent text resources, shared by every target.
IDWriteTextFormat* LabelFormat(float sizePx)
{
    static std::unordered_map<int, IDWriteTextFormat*> formats;
    const int key = (int)lroundf(sizePx * 4.0f);
    auto found = formats.find(key);
    if (found != formats.end()) return found->second;
    IDWriteTextFormat* format = nullptr;
    if (DWrite() && SUCCEEDED(DWrite()->CreateTextFormat(L"Segoe UI", nullptr, DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, sizePx, L"", &format))) {
        format->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        format->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    formats.emplace(key, format);
    return format;
}

IDWriteTextLayout* LabelLayout(const wchar_t* text, float sizePx, float w, float h, bool fit = false,
    DWRITE_OVERHANG_METRICS* ink = nullptr)
{
    // Called for every labelled key in every frame: look up by a hash of the
    // text and box without building a string; the stored text is compared in
    // full, so a hash collision only costs a miss, never a wrong label.
    struct Entry {
        std::wstring text;
        int size, width, height;
        bool fit;
        IDWriteTextLayout* layout;
        DWRITE_OVERHANG_METRICS ink{};
        bool measured = false;
        bool hasInk = false;
    };
    const auto getLayout = [ink](Entry& entry) {
        if (ink && entry.layout) {
            if (!entry.measured) {
                entry.hasInk = SUCCEEDED(entry.layout->GetOverhangMetrics(&entry.ink));
                entry.measured = true;
            }
            if (!entry.hasInk) return static_cast<IDWriteTextLayout*>(nullptr);
            *ink = entry.ink;
        }
        return entry.layout;
    };
    static std::unordered_multimap<std::uint64_t, Entry> layouts;
    const int size = (int)lroundf(sizePx * 4), width = (int)w, height = (int)h;
    std::uint64_t hash = 1469598103934665603ull;
    for (const wchar_t* c = text; *c; ++c) { hash ^= static_cast<std::uint16_t>(*c); hash *= 1099511628211ull; }
    for (int v : { size, width, height, int(fit) }) { hash ^= static_cast<std::uint32_t>(v); hash *= 1099511628211ull; }
    const auto range = layouts.equal_range(hash);
    for (auto it = range.first; it != range.second; ++it)
        if (it->second.size == size && it->second.width == width && it->second.height == height &&
            it->second.fit == fit && it->second.text == text)
            return getLayout(it->second);
    if (layouts.size() > 2048) {
        for (auto& entry : layouts) SafeRelease(entry.second.layout);
        layouts.clear();
    }
    IDWriteTextLayout* layout = nullptr;
    IDWriteTextFormat* format = LabelFormat(sizePx);
    const auto length = static_cast<UINT32>(wcslen(text));
    if (!format || FAILED(DWrite()->CreateTextLayout(text, length, format, w, h, &layout)))
        layout = nullptr;
    if (fit && layout) {
        DWRITE_TEXT_METRICS metrics{};
        if (SUCCEEDED(layout->GetMetrics(&metrics))) {
            const float ratio = std::min(w / std::max(1.0f, metrics.widthIncludingTrailingWhitespace),
                h / std::max(1.0f, metrics.height));
            if (ratio < 1.0f)
                layout->SetFontSize(std::max(1.0f, std::floor(sizePx * ratio * 4.0f) * 0.25f), {0, length});
        }
    }
    return getLayout(layouts.emplace(hash, Entry{ text, size, width, height, fit, layout })->second);
}

#if defined(HALLJOY_RUST_MAPPING)
IDWriteTextLayout* CenteredKeyLabel(const wchar_t* text, float size, const RECT& box, D2D1_POINT_2F& where)
{
    // One shaped single-line layout can follow any key width. Its ink bounds
    // determine whether the exact box-dependent clipping path is needed.
    constexpr float measureBox = 512.0f;
    DWRITE_OVERHANG_METRICS ink{};
    auto* layout = LabelLayout(text, size, measureBox, measureBox, false, &ink);
    if (!layout) return nullptr;

    const float w = static_cast<float>(box.right - box.left);
    const float h = static_cast<float>(box.bottom - box.top);
    const float dx = (w - measureBox) * 0.5f;
    const float dy = (h - measureBox) * 0.5f;
    // Leave room for antialias coverage before drawing without clipping.
    if (dx - ink.left < 1.0f || dx + measureBox + ink.right > w - 1.0f ||
        dy - ink.top < 1.0f || dy + measureBox + ink.bottom > h - 1.0f)
        return nullptr;
    where = D2D1::Point2F(box.left + dx, box.top + dy);
    return layout;
}
#endif

// Per-target resources. A target releases its entry before it is destroyed.
// Brushes are never mutated after creation: changing a brush that a pending
// Direct2D batch still references forces that batch to flush, and the old
// "one brush, SetColor per primitive" pattern flushed several times per key.
struct TargetResources {
    std::unordered_map<std::uint32_t, ID2D1SolidColorBrush*> solid;   // by RGBA8
    std::array<ID2D1LinearGradientBrush*, 64> flash{};                // by opacity level
    std::unordered_map<uint64_t, ID2D1Bitmap*> glyphs;
#if defined(HALLJOY_RUST_MAPPING)
    ID2D1Bitmap* mouseShell = nullptr;
    ID2D1Layer* mouseOpacity = nullptr;
    struct GlowTexture {
        ID2D1Bitmap* bitmap = nullptr;
        HallJoyPreviewGlowTexture info{};
    };
    GlowTexture keyboardGlow, mouseGlow;
#endif
};
std::unordered_map<ID2D1RenderTarget*, TargetResources> g_targets;

TargetResources& Res(ID2D1RenderTarget* rt)
{
    return g_targets[rt];
}

std::uint32_t PackRgba8(const D2D1_COLOR_F& c)
{
    const auto q = [](float v) { return static_cast<std::uint32_t>(std::lround(std::clamp(v, 0.0f, 1.0f) * 255.0f)); };
    return (q(c.r) << 24) | (q(c.g) << 16) | (q(c.b) << 8) | q(c.a);
}

ID2D1SolidColorBrush* Brush(ID2D1RenderTarget* rt, const D2D1_COLOR_F& color)
{
    auto& solid = Res(rt).solid;
    const std::uint32_t key = PackRgba8(color);
    const auto found = solid.find(key);
    if (found != solid.end()) return found->second;
    if (solid.size() > 1024) {   // e.g. many glow fade levels; rebuild lazily
        for (auto& entry : solid) SafeRelease(entry.second);
        solid.clear();
    }
    ID2D1SolidColorBrush* brush = nullptr;
    const auto quantized = D2D1::ColorF(((key >> 24) & 255) / 255.0f, ((key >> 16) & 255) / 255.0f,
        ((key >> 8) & 255) / 255.0f, (key & 255) / 255.0f);
    if (FAILED(rt->CreateSolidColorBrush(quantized, &brush))) brush = nullptr;
    solid.emplace(key, brush);
    return brush;
}

// Vertical white -> transparent gradient over the unit square, at a fixed
// opacity level; callers map it onto a rectangle with the target transform.
ID2D1LinearGradientBrush* FlashBrush(ID2D1RenderTarget* rt, float opacity)
{
    auto& flash = Res(rt).flash;
    const std::size_t level = static_cast<std::size_t>(std::lround(std::clamp(opacity, 0.0f, 1.0f) * (flash.size() - 1)));
    if (!flash[level]) {
        const D2D1_GRADIENT_STOP stops[2] = {
            { 0.0f, D2D1::ColorF(1, 1, 1, 1) }, { 1.0f, D2D1::ColorF(1, 1, 1, 0) } };
        ID2D1GradientStopCollection* collection = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(stops, 2, &collection))) {
            rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(D2D1::Point2F(), D2D1::Point2F(0, 1)),
                D2D1::BrushProperties(static_cast<float>(level) / (flash.size() - 1)), collection, &flash[level]);
            collection->Release();
        }
    }
    return flash[level];
}

ID2D1Bitmap* GlyphBitmap(ID2D1RenderTarget* rt, int iconIdx, int size, int styleVariant)
{
    auto& glyphs = Res(rt).glyphs;
    const uint64_t key = MakeGlyphKey(iconIdx, size, styleVariant);
    auto found = glyphs.find(key);
    if (found != glyphs.end()) return found->second;
    ID2D1Bitmap* bitmap = nullptr;
    // The GDI+ glyph is rendered once into a premultiplied 32-bit DIB.
    if (CachedGlyph* glyph = Glyph_GetOrCreate(iconIdx, size, styleVariant); glyph && glyph->bits) {
        const auto props = D2D1::BitmapProperties(
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
        if (FAILED(rt->CreateBitmap(D2D1::SizeU(size, size), glyph->bits, size * 4, props, &bitmap)))
            bitmap = nullptr;
    }
    if (glyphs.size() > 512) {
        for (auto& entry : glyphs) SafeRelease(entry.second);
        glyphs.clear();
    }
    glyphs.emplace(key, bitmap);
    return bitmap;
}

ID2D1PathGeometry* Polygon(const POINT* points, int count, float offset)
{
    ID2D1Factory* factory = halljoy::keyboard_canvas::Factory();
    ID2D1PathGeometry* path = nullptr;
    if (!factory || FAILED(factory->CreatePathGeometry(&path))) return nullptr;
    ID2D1GeometrySink* sink = nullptr;
    if (SUCCEEDED(path->Open(&sink))) {
        sink->BeginFigure(D2D1::Point2F(points[0].x + offset, points[0].y + offset), D2D1_FIGURE_BEGIN_FILLED);
        for (int i = 1; i < count; ++i) sink->AddLine(D2D1::Point2F(points[i].x + offset, points[i].y + offset));
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
        sink->Close();
        sink->Release();
    }
    return path;
}

ID2D1StrokeStyle* RoundJoin()
{
    static ID2D1StrokeStyle* style = [] {
        ID2D1StrokeStyle* created = nullptr;
        const auto props = D2D1::StrokeStyleProperties(D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_FLAT,
            D2D1_CAP_STYLE_FLAT, D2D1_LINE_JOIN_ROUND);
        if (ID2D1Factory* factory = halljoy::keyboard_canvas::Factory())
            if (FAILED(factory->CreateStrokeStyle(props, nullptr, 0, &created))) created = nullptr;
        return created;
    }();
    return style;
}

D2D1_RECT_F RectF(const RECT& r) { return D2D1::RectF((float)r.left, (float)r.top, (float)r.right, (float)r.bottom); }

// Pixel-aligned 1 px outline of a rectangle (GDI Rectangle equivalent).
// Four pixel-aligned fills cover exactly the pixels of a half-pixel 1 px
// stroke, without Direct2D's geometry stroking (a hot path for every key).
void Outline(ID2D1RenderTarget* rt, const RECT& r, const D2D1_COLOR_F& color)
{
    if (r.right - r.left < 2 || r.bottom - r.top < 2) {
        rt->FillRectangle(RectF(r), Brush(rt, color));
        return;
    }
    auto* brush = Brush(rt, color);
    const float l = (float)r.left, t = (float)r.top, rr = (float)r.right, b = (float)r.bottom;
    rt->FillRectangle(D2D1::RectF(l, t, rr, t + 1.0f), brush);
    rt->FillRectangle(D2D1::RectF(l, b - 1.0f, rr, b), brush);
    rt->FillRectangle(D2D1::RectF(l, t + 1.0f, l + 1.0f, b - 1.0f), brush);
    rt->FillRectangle(D2D1::RectF(rr - 1.0f, t + 1.0f, rr, b - 1.0f), brush);
}

int LegacyIconRects(const RECT& rc, POINT notch, UINT dpi, int count, RECT (&out)[4])
{
    if (count <= 0) return 0;
    RECT area = rc;
    area.left += notch.x;
    InflateRect(&area, -1, -1);
    const int width = area.right - area.left, height = area.bottom - area.top;
    if (width <= 10 || height <= 10) return 0;
    const int base = std::clamp(MulDiv((int)Settings_GetBoundKeyIconSizePx(), (int)dpi, 96), 8, std::min(width, height));
    const int gap = std::clamp(MulDiv(2, (int)dpi, 96), 1, 5);
    const auto put = [&](int slot, int x, int y, int size) { out[slot] = {x, y, x + size, y + size}; };
    if (count == 1) {
        put(0, (area.left + area.right - base) / 2, (area.top + area.bottom - base) / 2, base);
    } else if (count == 2) {
        const int cellW = (width - gap) / 2;
        const int size = std::min({base, cellW, height});
        const int y = area.top + (height - size) / 2;
        put(0, area.left + (cellW - size) / 2, y, size);
        put(1, area.left + cellW + gap + (cellW - size) / 2, y, size);
    } else if (count == 3) {
        const int rowH = (height - gap) / 2, cellW = (width - gap) / 2;
        const int size = std::min({base, cellW, rowH});
        const int y = area.top + (rowH - size) / 2;
        put(0, area.left + (cellW - size) / 2, y, size);
        put(1, area.left + cellW + gap + (cellW - size) / 2, y, size);
        put(2, area.left + (width - size) / 2, area.top + rowH + gap + (rowH - size) / 2, size);
    } else {
        const int cellW = (width - gap) / 2, cellH = (height - gap) / 2;
        const int size = std::min({base, cellW, cellH});
        for (int i = 0; i < 4; ++i) {
            const int x = area.left + (i % 2) * (cellW + gap) + (cellW - size) / 2;
            const int y = area.top + (i / 2) * (cellH + gap) + (cellH - size) / 2;
            put(i, x, y, size);
        }
    }
    return count;
}

KeyPaintPlan PrepareKeyPaint(const RECT& bounds, POINT notch, UINT dpi, int count, float depth)
{
    KeyPaintPlan plan{};
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustKeyPaint) {
        halljoy_key_paint_plan_v1(&bounds, notch.x, notch.y, dpi,
            (int)Settings_GetBoundKeyIconSizePx(), count, depth, &plan);
        return plan;
    }
#endif
    plan.innerInset = notch.x ? KeyShape_InnerInset(bounds, notch) : 3;
    plan.inner = bounds;
    InflateRect(&plan.inner, -plan.innerInset, -plan.innerInset);
    if (depth > 0.0f) {
        const float top = (float)plan.inner.top;
        const float bottom = top + (plan.inner.bottom - plan.inner.top) * depth;
        const float rows = bottom - top;
        plan.wholeRows = std::floor(rows);
        plan.partialRow = rows - plan.wholeRows;
    }
    plan.hoverInset = std::min(2, plan.innerInset);
    plan.hover = bounds;
    InflateRect(&plan.hover, -plan.hoverInset, -plan.hoverInset);
    plan.labelPx = std::clamp(MulDiv(12, (int)dpi, 96), 8, 40);
    plan.iconCount = LegacyIconRects(bounds, notch, dpi, count, plan.icons);
    return plan;
}

void DrawBoundIcons(ID2D1RenderTarget* rt, const KeyPaintPlan& plan, const BoundIconEntry* entries)
{
    for (int i = 0; i < plan.iconCount; ++i) {
        const RECT& rect = plan.icons[i];
        const auto& entry = entries[i];
        if (entry.landing) continue;
        if (ID2D1Bitmap* bitmap = GlyphBitmap(rt, entry.iconIdx, rect.right - rect.left, entry.styleVariant))
            rt->DrawBitmap(bitmap, RectF(rect));
    }
}

// Green dot: Windows sees this key as pressed (Raw Input keyboard state).
void DrawDigitalIndicatorAA(ID2D1RenderTarget* rt, UINT dpi, const RECT& inner)
{
    const int d = std::clamp(MulDiv(7, (int)dpi, 96), 5, 12);
    const int pad = std::clamp(MulDiv(3, (int)dpi, 96), 1, 8);
    const float x = (float)(inner.left + pad), y = (float)(inner.bottom - pad - d), r = d * 0.5f;
    const auto dot = D2D1::Ellipse(D2D1::Point2F(x + r, y + r), r, r);
    rt->FillEllipse(dot, Brush(rt, D2D1::ColorF(120 / 255.0f, 210 / 255.0f, 140 / 255.0f, 230 / 255.0f)));
    rt->DrawEllipse(dot, Brush(rt, D2D1::ColorF(10 / 255.0f, 10 / 255.0f, 10 / 255.0f, 220 / 255.0f)), 1.2f);
}

void DrawGear(ID2D1RenderTarget* rt, UINT dpi, const RECT& inner, bool selected, uint16_t hid, DWORD now)
{
#if defined(HALLJOY_RUST_MAPPING)
    const auto gearPlan = halljoy_remap_gear_v1(dpi, inner.left, inner.top, inner.right,
        g_gearMode[hid], now - g_gearStartTick[hid], GearSpin_GetAngle(hid));
    if (gearPlan.hole <= 0.0f) return;
    constexpr float outlineW = 1.2f;
    const float cx = gearPlan.center[0], cy = gearPlan.center[1], rHole = gearPlan.hole;
#else
    constexpr int teeth = 6;
    constexpr float toothWidth01 = 0.5f, innerRatio = 0.6f, holeRatio = 0.23f, outlineW = 1.2f;
    constexpr DWORD APPEAR_MS = 180, SPIN_MS = 1000, DISAPPEAR_MS = 160;
    const int d = std::clamp(MulDiv(11, (int)dpi, 96), 7, 24);
    float scale = 1.0f, ang = 0.0f;
    if (halljoy::keycode::IsSupported(hid) && g_gearMode[hid] != GEAR_NONE) {
        const DWORD dt = now - g_gearStartTick[hid];
        if (g_gearMode[hid] == GEAR_APPEAR) {
            scale = EaseOutCubic((float)dt / (float)APPEAR_MS);
            ang = 4.0f * 3.14159265f * EaseOutCubic((float)dt / (float)SPIN_MS);
        } else if (g_gearMode[hid] == GEAR_DISAPPEAR) {
            scale = 1.0f - EaseOutCubic((float)dt / (float)DISAPPEAR_MS);
        }
    }
    ang += GearSpin_GetAngle(hid);
    if (scale <= 0.001f) return;
    const int x = std::max<int>(inner.right - d, inner.left + 1), y = inner.top + 1;
    const float cx = x + d * 0.5f, cy = y + d * 0.5f;
    const float period = 3.14159265f * 2.0f / teeth, toothW = period * toothWidth01, gapW = (period - toothW) * 0.5f;
    const float rTooth = d * 0.5f * scale, rRoot = rTooth * innerRatio, rHole = rTooth * holeRatio;
#endif
    ID2D1PathGeometry* gear = nullptr;
    if (FAILED(halljoy::keyboard_canvas::Factory()->CreatePathGeometry(&gear))) return;
    ID2D1GeometrySink* sink = nullptr;
    if (SUCCEEDED(gear->Open(&sink))) {
#if defined(HALLJOY_RUST_MAPPING)
        auto point = [&](int i) { return D2D1::Point2F(gearPlan.points[i][0], gearPlan.points[i][1]); };
        sink->BeginFigure(point(0), D2D1_FIGURE_BEGIN_FILLED);
        for (int i = 1; i < 18; ++i) sink->AddLine(point(i));
#else
        auto at = [&](float a, float r) { return D2D1::Point2F(cx + r * cosf(a + ang), cy + r * sinf(a + ang)); };
        sink->BeginFigure(at(0, rRoot), D2D1_FIGURE_BEGIN_FILLED);
        for (int i = 0; i < teeth; ++i) {
            const float a0 = i * period;
            if (i) sink->AddLine(at(a0, rRoot));
            sink->AddLine(at(a0 + gapW, rTooth));
            sink->AddLine(at(a0 + gapW + toothW, rTooth));
        }
#endif
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
        sink->Close();
        sink->Release();
    }
    const auto outline = D2D1::ColorF(15 / 255.0f, 15 / 255.0f, 15 / 255.0f, 220 / 255.0f);
    rt->FillGeometry(gear, Brush(rt, Rgb(selected ? RGB(255, 190, 40) : RGB(255, 170, 0))));
    rt->DrawGeometry(gear, Brush(rt, outline), outlineW, RoundJoin());
    const auto hole = D2D1::Ellipse(D2D1::Point2F(cx, cy), rHole, rHole);
    rt->FillEllipse(hole, Brush(rt, Rgb(KEY_INNER_BG)));
    rt->DrawEllipse(hole, Brush(rt, outline), outlineW);
    gear->Release();
}

} // namespace

int KeyboardRender_BoundIconHitRects(const RECT& key, POINT notch, UINT dpi, int count, RECT (&out)[4])
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustKeyPaint)
        return halljoy_key_icon_rects_v1(&key, notch.x, dpi, (int)Settings_GetBoundKeyIconSizePx(), count, &out);
#else
    (void)notch;
#endif
    return LegacyIconRects(key, {}, dpi, std::clamp(count, 0, 4), out);
}

void KeyboardRender_ReleaseTargetResources(ID2D1RenderTarget* rt)
{
    auto found = g_targets.find(rt);
    if (found == g_targets.end()) return;
    for (auto& entry : found->second.solid) SafeRelease(entry.second);
    for (auto& brush : found->second.flash) SafeRelease(brush);
    for (auto& entry : found->second.glyphs) SafeRelease(entry.second);
#if defined(HALLJOY_RUST_MAPPING)
    SafeRelease(found->second.mouseShell);
    SafeRelease(found->second.mouseOpacity);
    SafeRelease(found->second.keyboardGlow.bitmap);
    SafeRelease(found->second.mouseGlow.bitmap);
#endif
    g_targets.erase(found);
}

void KeyboardRender_DrawTextD2D(ID2D1RenderTarget* rt, const wchar_t* text, const RECT& area, COLORREF color,
    float sizePx)
{
    if (!rt || !text || !*text) return;
    const float w = (float)(area.right - area.left), h = (float)(area.bottom - area.top);
    if (w <= 0 || h <= 0) return;
    if (IDWriteTextLayout* layout = LabelLayout(text, sizePx, w, h))
        rt->DrawTextLayout(D2D1::Point2F((float)area.left, (float)area.top), layout, Brush(rt, Rgb(color)),
            D2D1_DRAW_TEXT_OPTIONS_CLIP);
}

bool KeyboardRender_AnyAnimationActive(DWORD now)
{
    if (g_gspin.phase != GSPIN_NONE) return true;
    for (uint16_t hid = 1; hid < halljoy::keycode::kCount; ++hid) {
        if (GearAnim_Active(hid, now) || g_selMode[hid] != SEL_NONE) return true;
        const auto& hover = g_dropHover[hid];
        if (hover.active && KeyboardRender_DropHoverAlpha(hid, now) != static_cast<float>(hover.highlighted))
            return true;
        if (g_impactActive[hid] && ImpactAnim_GetAlpha(hid, now) > 0.001f) return true;
    }
    return false;
}

#if defined(HALLJOY_RUST_MAPPING)
static TargetResources::GlowTexture& GetPreviewGlow(ID2D1RenderTarget* rt, bool mouse)
{
    auto& resources = Res(rt);
    auto& texture = mouse ? resources.mouseGlow : resources.keyboardGlow;
    if (!texture.bitmap) {
        auto& info = texture.info;
        if (const auto* pixels = halljoy_preview_glow_bgra_v1(mouse, &info)) {
            const auto format = D2D1::BitmapProperties(
                D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96.0f, 96.0f);
            rt->CreateBitmap(D2D1::SizeU(info.width, info.height), pixels, info.width * 4, format, &texture.bitmap);
        }
    }
    return texture;
}

static void DrawHousingGlow(ID2D1RenderTarget* rt, const D2D1_ROUNDED_RECT& box, float glow)
{
    if (glow <= 0.0f || box.radiusX <= 0.0f) return;
    const auto& texture = GetPreviewGlow(rt, false);
    if (!texture.bitmap) return;

    // Fixed corners, repeatable edge strips, and a transparent center. This
    // uses the same small texture at every width, including during resize.
    const auto& r = box.rect;
    const auto& info = texture.info;
    const float slice = static_cast<float>(info.slice);
    const float extent = static_cast<float>(info.width);
    const float pad = box.radiusX * info.padding / (info.slice - info.padding);
    const float source[]{0.0f, slice, extent - slice, extent};
    const float x[]{r.left - pad, r.left + box.radiusX, r.right - box.radiusX, r.right + pad};
    const float y[]{r.top - pad, r.top + box.radiusY, r.bottom - box.radiusY, r.bottom + pad};
    for (int row = 0; row < 3; ++row) {
        for (int col = 0; col < 3; ++col) {
            if ((row == 1 && col == 1) || x[col] >= x[col + 1] || y[row] >= y[row + 1]) continue;
            const auto destination = D2D1::RectF(x[col], y[row], x[col + 1], y[row + 1]);
            const auto patch = D2D1::RectF(source[col], source[row], source[col + 1], source[row + 1]);
            rt->DrawBitmap(texture.bitmap, &destination, glow, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, &patch);
        }
    }
}

void KeyboardRender_DrawHousingD2D(ID2D1RenderTarget* rt, const RECT& bounds, float radius, float glow)
{
    if (bounds.right - bounds.left <= 1 || bounds.bottom - bounds.top <= 1) return;
    radius = std::min(radius, 0.5f * (std::min(bounds.right - bounds.left, bounds.bottom - bounds.top) - 1));
    const auto box = D2D1::RoundedRect(D2D1::RectF(bounds.left + 0.5f, bounds.top + 0.5f,
        bounds.right - 0.5f, bounds.bottom - 0.5f), radius, radius);
    if (auto* border = Brush(rt, Rgb(UiTheme::Color_Border())))
        rt->DrawRoundedRectangle(box, border);
    DrawHousingGlow(rt, box, glow);
}

static D2D1_RECT_F MouseGlowBounds(const RECT& bounds, const HallJoyPreviewGlowTexture& info)
{
    const float padX = static_cast<float>(bounds.right - bounds.left) * info.padding / (info.width - 2 * info.padding);
    const float padY = static_cast<float>(bounds.bottom - bounds.top) * info.padding / (info.height - 2 * info.padding);
    return D2D1::RectF(bounds.left - padX, bounds.top - padY, bounds.right + padX, bounds.bottom + padY);
}

bool KeyboardRender_PushMouseLayerD2D(ID2D1RenderTarget* rt, const RECT& bounds, float opacity, bool glowing)
{
    auto& layer = Res(rt).mouseOpacity;
    if (!layer && FAILED(rt->CreateLayer(nullptr, &layer))) return false;
    auto clip = RectF(bounds);
    if (glowing) {
        const auto& texture = GetPreviewGlow(rt, true);
        if (texture.bitmap) clip = MouseGlowBounds(bounds, texture.info);
    }
    rt->PushLayer(D2D1::LayerParameters(clip, nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        D2D1::IdentityMatrix(), opacity), layer);
    return true;
}

void KeyboardRender_DrawMouseShellD2D(ID2D1RenderTarget* rt, const RECT& bounds, float glow)
{
    if (IsRectEmpty(&bounds)) return;
    auto& bitmap = Res(rt).mouseShell;
    if (!bitmap) {
        UINT width{}, height{};
        if (const auto* pixels = halljoy_mouse_preview_bgra_v1(&width, &height)) {
            const auto format = D2D1::BitmapProperties(
                D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96.0f, 96.0f);
            rt->CreateBitmap(D2D1::SizeU(width, height), pixels, width * 4, format, &bitmap);
        }
    }
    if (bitmap) rt->DrawBitmap(bitmap, RectF(bounds), 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
    if (glow > 0.0f) {
        const auto& texture = GetPreviewGlow(rt, true);
        if (texture.bitmap)
            rt->DrawBitmap(texture.bitmap, MouseGlowBounds(bounds, texture.info), glow, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
    }
}
#endif

static void DrawKeyContents(ID2D1RenderTarget* rt, const KeyboardRenderKey& key,
    const KeyPaintPlan& plan, const BoundIconEntry* icons, int count, const RECT& inner, float labelSize)
{
    if (count > 0) {
        DrawBoundIcons(rt, plan, icons);
    } else if (key.label && *key.label) {
        auto* brush = Brush(rt, Rgb(key.disabled ? UiTheme::Color_TextMuted() : UiTheme::Color_Text()));
#if defined(HALLJOY_RUST_MAPPING)
        if (g_rustKeyPaint && !key.mouseSlot) {
            D2D1_POINT_2F origin{};
            if (auto* layout = CenteredKeyLabel(key.label, labelSize, inner, origin)) {
                rt->DrawTextLayout(origin, layout, brush);
                return;
            }
        }
#endif
        const float width = static_cast<float>(inner.right - inner.left);
        const float height = static_cast<float>(inner.bottom - inner.top);
        if (IDWriteTextLayout* layout = LabelLayout(key.label, labelSize, width, height, key.mouseSlot)) {
            rt->DrawTextLayout(D2D1::Point2F(static_cast<float>(inner.left), static_cast<float>(inner.top)), layout,
                brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
}

void KeyboardRender_DrawKeyD2D(ID2D1RenderTarget* rt, const KeyboardRenderKey& key, DWORD now)
{
    if (!rt) return;
    RECT rc = key.rc;
    if (rc.right - rc.left <= 1 || rc.bottom - rc.top <= 1) return;
    const POINT notch = key.notch;
    const uint16_t hid = key.hid, actualHid = key.actualHid;
    const bool realKey = hid != 0, realActual = actualHid != 0;
    float v01 = key.v01 < 0.0f ? KeyboardRender_ReadAnalog01(hid) : key.v01;
    v01 = std::clamp(v01, 0.0f, 1.0f);
    // One DPI query per key (or none when the caller supplies it per frame).
    const UINT dpi = key.dpi ? key.dpi : WinUtil_GetDpiForWindowCompat(key.dpiWindow);

    BoundIconEntry entries[4]{};
    const int iconCount = realKey ? CollectDisplayedIconsByHid(hid, entries) : 0;
    const auto plan = PrepareKeyPaint(rc, notch, dpi, iconCount, realKey ? v01 : 0.0f);

    if (key.mouseSlot) {
        const D2D1_RECT_F face{rc.left + 0.65f, rc.top + 0.65f, rc.right - 0.65f, rc.bottom - 0.65f};
        const float radius = std::min(face.right - face.left, face.bottom - face.top) * 0.21f;
        const auto bounds = D2D1::RoundedRect(face, radius, radius);
        const bool active = v01 > 0.0f;
        const bool wheel = MouseBind_IsWheelHid(hid);
        if (active) {
            if (auto* fill = Brush(rt, Rgb(UiTheme::Color_Accent(), wheel ? 0.40f : v01 * 0.40f))) {
                const bool partial = wheel && v01 < 1.0f;
                if (partial) {
                    const float fillTop = face.bottom - (face.bottom - face.top) * v01;
                    rt->PushAxisAlignedClip(D2D1::RectF(face.left, fillTop, face.right, face.bottom),
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                rt->FillRoundedRectangle(bounds, fill);
                if (partial) rt->PopAxisAlignedClip();
            }
        }

        COLORREF outline = LerpColor(UiTheme::Color_Border(), UiTheme::Color_TextMuted(), 0.34f);
        if (key.selected) outline = RGB(255, 170, 90);
        else if (active) outline = LerpColor(outline, UiTheme::Color_Accent(), wheel ? v01 : 1.0f);
        if (auto* stroke = Brush(rt, Rgb(outline)))
            rt->DrawRoundedRectangle(bounds, stroke, 1.0f);
        if (key.dropHover > 0.0f) {
            if (auto* glow = Brush(rt, Rgb(RGB(60, 200, 120)))) {
                glow->SetOpacity(key.dropHover);
                rt->DrawRoundedRectangle(bounds, glow, 1.6f);
                glow->SetOpacity(1.0f);
            }
        }

        RECT content = rc;
        InflateRect(&content, -2, -1);
        if (!IsRectEmpty(&content))
            DrawKeyContents(rt, key, plan, entries, iconCount, content, static_cast<float>(plan.labelPx));
        return;
    }

    float selT = 0.0f, flashAlpha = 0.0f;
    if (realActual && halljoy::keycode::IsSupported(actualHid)) {
        SelAnim_Notify(actualHid, key.selected, now);
        selT = SelAnim_GetT(actualHid, key.selected, now);
    }
    if (realKey && halljoy::keycode::IsSupported(actualHid)) {
        ImpactAnim_NotifyValue(actualHid, v01, now);
        flashAlpha = ImpactAnim_GetAlpha(actualHid, now);
    }


    // Everything for this key stays inside its own contour. Only the selection
    // glow (strokes up to 7 px wide) and compound shapes reach outside the
    // rectangle; every other element is drawn inside it, so a plain key needs
    // no clip push/pop.
    ID2D1PathGeometry* outer = nullptr;
    ID2D1Layer* outerLayer = nullptr;
    const bool clipToKey = notch.x != 0 || selT > 0.001f;
    if (clipToKey) rt->PushAxisAlignedClip(RectF(rc), D2D1_ANTIALIAS_MODE_ALIASED);
    if (notch.x) {
        const auto points = KeyShape_Points(rc, notch);
        outer = Polygon(points.data(), (int)points.size(), 0.0f);
        if (outer && SUCCEEDED(rt->CreateLayer(&outerLayer)))
            rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), outer, D2D1_ANTIALIAS_MODE_ALIASED), outerLayer);
    }
    // One anti-aliasing mode for the whole key (mode switches split batches).
    // Pixel-aligned rectangles and half-pixel 1 px lines render exactly the
    // same per-primitive as aliased; only the fractional fill edge blends.
    if (rt->GetAntialiasMode() != D2D1_ANTIALIAS_MODE_PER_PRIMITIVE)
        rt->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    rt->FillRectangle(RectF(rc), Brush(rt, Rgb(UiTheme::Color_ControlBg())));

    ID2D1PathGeometry* notchBorder = nullptr;
    if (selT > 0.001f) {
        const D2D1_RECT_F r = D2D1::RectF(rc.left + 0.5f, rc.top + 0.5f, rc.right - 0.5f, rc.bottom - 0.5f);
        const float alphas[3] = { 38.0f, 70.0f, 120.0f }, widths[3] = { 7.0f, 4.0f, 2.0f };
        ID2D1PathGeometry* contour = nullptr;
        if (notch.x) {
            RECT border = rc;
            --border.right; --border.bottom;
            const auto points = KeyShape_Points(border, notch);
            contour = Polygon(points.data(), (int)points.size(), 0.5f);
        }
        for (int i = 0; i < 3; ++i) {
            auto* brush = Brush(rt, Rgb(RGB(255, 170, 90), alphas[i] * selT / 255.0f));
            if (contour) rt->DrawGeometry(contour, brush, widths[i], RoundJoin());
            else rt->DrawRectangle(r, brush, widths[i], RoundJoin());
        }
#if defined(HALLJOY_RUST_MAPPING)
        if (g_rustKeyPaint) {
            notchBorder = contour;
            contour = nullptr;
        }
#endif
        SafeRelease(contour);
    }
    const COLORREF borderC = selT > 0.0f ? LerpColor(UiTheme::Color_Border(), RGB(255, 170, 90), selT)
                                         : UiTheme::Color_Border();
    if (!notch.x) Outline(rt, rc, Rgb(borderC));

    RECT inner = plan.inner;
    ID2D1PathGeometry* innerShape = nullptr;
    ID2D1Layer* innerLayer = nullptr;
    if (notch.x) {
        const auto contour = KeyShape_Points(inner, POINT{ notch.x, notch.y - 2 * plan.innerInset });
        innerShape = Polygon(contour.data(), (int)contour.size(), 0.0f);
        if (innerShape && SUCCEEDED(rt->CreateLayer(&innerLayer)))
            rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), innerShape, D2D1_ANTIALIAS_MODE_ALIASED), innerLayer);
    }
    rt->FillRectangle(RectF(inner), Brush(rt, Rgb(KEY_INNER_BG)));
    if (realKey && v01 > 0.0f) {
        const float top = (float)inner.top;
        const auto fill = RectF(inner);
        const float whole = plan.wholeRows, partial = plan.partialRow;
        if (whole > 0.0f)
            rt->FillRectangle(D2D1::RectF(fill.left, top, fill.right, top + whole), Brush(rt, Rgb(UiTheme::Color_Accent())));
        if (partial > 0.002f)
            rt->FillRectangle(D2D1::RectF(fill.left, top + whole, fill.right, top + whole + 1.0f),
                Brush(rt, Rgb(UiTheme::Color_Accent(), partial)));
        const float flashRows = whole + (partial > 0.002f ? 1.0f : 0.0f); // pixel-aligned height
        if (flashAlpha > 0.01f && flashRows > 0.0f) {
            if (auto* flash = FlashBrush(rt, flashAlpha * 200.0f / 255.0f)) {
                // Map the unit-square gradient onto the fill rectangle.
                D2D1_MATRIX_3X2_F saved{};
                rt->GetTransform(&saved);
                rt->SetTransform(D2D1::Matrix3x2F::Scale(fill.right - fill.left, flashRows) *
                    D2D1::Matrix3x2F::Translation(fill.left, top) * saved);
                rt->FillRectangle(D2D1::RectF(0, 0, 1, 1), flash);
                rt->SetTransform(saved);
            }
        }
    }
    if (innerLayer) { rt->PopLayer(); innerLayer->Release(); }
    SafeRelease(innerShape);

    if (notch.x) {
        if (!notchBorder) {
            RECT border = rc;
            --border.right; --border.bottom;
            const auto points = KeyShape_Points(border, notch);
            notchBorder = Polygon(points.data(), (int)points.size(), 0.5f);
        }
        if (notchBorder)
            rt->DrawGeometry(notchBorder, Brush(rt, Rgb(key.selected ? RGB(255, 170, 90) : UiTheme::Color_Border())), 1.0f);
        SafeRelease(notchBorder);
        inner.left += notch.x;
    }

    DrawKeyContents(rt, key, plan, entries, iconCount, inner, static_cast<float>(plan.labelPx));

    if (realKey && realActual && halljoy::keycode::IsStandardHid(actualHid) && IsDigitalDownByHid(actualHid)) {
        DrawDigitalIndicatorAA(rt, dpi, inner);
    }

    if (realActual && halljoy::keycode::IsSupported(actualHid)) {
        const bool overrideOn = KeySettings_GetUseUnique(actualHid);
        GearAnim_NotifyOverrideState(actualHid, overrideOn, now);
        if (overrideOn || g_gearMode[actualHid] == GEAR_DISAPPEAR || g_gearMode[actualHid] == GEAR_APPEAR)
            DrawGear(rt, dpi, inner, key.selected, actualHid, now);
    }

    if (key.dropHover > 0.0f) {
        if (auto* glow = Brush(rt, Rgb(RGB(60, 200, 120)))) {
            glow->SetOpacity(key.dropHover);
            const RECT& r = plan.hover;
            rt->SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            if (notch.x) {
                const auto points = KeyShape_Points(r, POINT{notch.x, notch.y - 2 * plan.hoverInset});
                if (ID2D1PathGeometry* path = Polygon(points.data(), static_cast<int>(points.size()), 0.0f)) {
                    rt->DrawGeometry(path, glow, 3.0f);
                    path->Release();
                }
            } else {
                rt->DrawRectangle(RectF(r), glow, 3.0f);
            }
            rt->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            glow->SetOpacity(1.0f);
        }
    }

    if (outerLayer) { rt->PopLayer(); outerLayer->Release(); }
    SafeRelease(outer);
    if (clipToKey) rt->PopAxisAlignedClip();
}

#if defined(HALLJOY_RUST_MAPPING)
static bool TestMouseBindingLabels()
{
    for (const wchar_t* text : {L"LMB", L"MMB", L"RMB", L"W+", L"W-", L"X1", L"X2"}) {
        for (const float width : {12.0f, 18.0f, 25.0f, 40.0f}) {
            for (const float height : {14.0f, 20.0f, 28.0f}) {
                auto* layout = LabelLayout(text, 16.0f, width, height, true);
                DWRITE_TEXT_METRICS metrics{};
                if (!layout || FAILED(layout->GetMetrics(&metrics)) ||
                    metrics.widthIncludingTrailingWhitespace > width || metrics.height > height ||
                    metrics.lineCount != 1) {
                    std::fprintf(stderr, "MOUSE_BINDING_LABEL=FAIL text=%ls box=%.0fx%.0f size=%.2fx%.2f\n",
                        text, width, height, metrics.widthIncludingTrailingWhitespace, metrics.height);
                    return false;
                }
            }
        }
    }
    return true;
}

static bool TestKeyPaintPlan()
{
    const bool previous = g_rustKeyPaint;
    bool ok = true;
    const auto sameRect = [](const RECT& a, const RECT& b) { return EqualRect(&a, &b) != FALSE; };
    for (const UINT dpi : {96u, 120u, 144u, 192u, 288u}) {
        for (const RECT bounds : {RECT{4, 8, 12, 16}, RECT{4, 8, 22, 38}, RECT{-9, -4, 57, 82},
                RECT{4, 8, 188, 46}, RECT{15, 25, 82, 116}}) {
            for (const POINT notch : {POINT{}, POINT{3, 5}, POINT{7, 12}}) {
                for (int count = 0; count <= 4; ++count) {
                    for (const float depth : {0.0f, 0.003f, 0.125f, 0.277f, 0.999f, 1.0f}) {
                        g_rustKeyPaint = false;
                        const auto legacy = PrepareKeyPaint(bounds, notch, dpi, count, depth);
                        g_rustKeyPaint = true;
                        const auto rust = PrepareKeyPaint(bounds, notch, dpi, count, depth);
                        RECT hit[4]{};
                        const int hits = KeyboardRender_BoundIconHitRects(bounds, notch, dpi, count, hit);
                        ok &= sameRect(legacy.inner, rust.inner) && sameRect(legacy.hover, rust.hover) &&
                            legacy.innerInset == rust.innerInset && legacy.hoverInset == rust.hoverInset &&
                            legacy.wholeRows == rust.wholeRows && legacy.partialRow == rust.partialRow &&
                            legacy.labelPx == rust.labelPx && legacy.iconCount == rust.iconCount && hits == rust.iconCount;
                        for (int i = 0; i < hits; ++i)
                            ok &= sameRect(legacy.icons[i], rust.icons[i]) && sameRect(hit[i], rust.icons[i]);
                    }
                }
            }
        }
    }
    g_rustKeyPaint = previous;
    return ok;
}

static bool TestKeyPaintPixels()
{
    constexpr int width = 90, height = 100;
    HDC dc = CreateCompatibleDC(nullptr);
    BITMAPINFO dib{};
    dib.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    dib.bmiHeader.biWidth = width;
    dib.bmiHeader.biHeight = -height;
    dib.bmiHeader.biPlanes = 1;
    dib.bmiHeader.biBitCount = 32;
    void* bits = nullptr;
    HBITMAP image = CreateDIBSection(dc, &dib, DIB_RGB_COLORS, &bits, nullptr, 0);
    HGDIOBJ original = image && dc ? SelectObject(dc, image) : nullptr;
    ID2D1DCRenderTarget* target = nullptr;
    const auto props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96.0f, 96.0f);
    const RECT canvas{0, 0, width, height};
    auto* factory = halljoy::keyboard_canvas::Factory();
    bool ok = original && original != HGDI_ERROR && bits && factory &&
        SUCCEEDED(factory->CreateDCRenderTarget(&props, &target)) && SUCCEEDED(target->BindDC(dc, &canvas));
    const bool previous = g_rustKeyPaint;
    std::array<uint32_t, width * height> reference{};
    const auto paint = [&](const KeyboardRenderKey& key, DWORD now, bool rust) {
        g_rustKeyPaint = rust;
        target->BeginDraw();
        target->Clear(D2D1::ColorF(0.13f, 0.14f, 0.15f));
        KeyboardRender_DrawKeyD2D(target, key, now);
        const HRESULT result = target->EndDraw();
        GdiFlush();
        return SUCCEEDED(result);
    };

    if (ok) {
        for (const wchar_t* label : {L"A", L"Enter", L"Ф", L"←"}) {
            for (const LONG sampleHeight : {21, 22, 38}) {
                for (const LONG sampleWidth : {15, 25, 26, 61}) {
                    KeyboardRenderKey key{};
                    key.dpi = 96;
                    key.rc = {9, 8, 9 + sampleWidth, 8 + sampleHeight};
                    key.label = label;
                    ok &= paint(key, 1031, false);
                    std::memcpy(reference.data(), bits, sizeof(reference));
                    ok &= paint(key, 1031, true);
                    ok &= std::memcmp(reference.data(), bits, sizeof(reference)) == 0;
                }
            }
        }
        D2D1_POINT_2F origin{};
        auto* layout = CenteredKeyLabel(L"A", 12.0f, RECT{0, 0, 30, 30}, origin);
        ok &= layout && layout == CenteredKeyLabel(L"A", 12.0f, RECT{0, 0, 40, 35}, origin);
    }
    if (ok) {
        KeyboardRenderKey wheel{};
        wheel.rc = {10, 10, 50, 50};
        wheel.dpi = 96;
        wheel.hid = wheel.actualHid = kMouseBindHidWheelUp;
        wheel.mouseSlot = true;

        constexpr size_t top = 20 * width + 30;
        constexpr size_t bottom = 45 * width + 30;
        const auto* pixels = static_cast<const uint32_t*>(bits);
        wheel.v01 = 0.0f;
        ok &= paint(wheel, 1031, true);
        const auto background = pixels[top];
        wheel.v01 = 0.25f;
        ok &= paint(wheel, 1031, true);
        ok &= pixels[top] == background && pixels[bottom] != background;
        wheel.v01 = 1.0f;
        ok &= paint(wheel, 1031, true);
        ok &= pixels[top] != background && pixels[bottom] != background;
    }
    for (const POINT notch : {POINT{}, POINT{17, 34}}) {
        if (!ok) break;
        KeyboardRenderKey key{};
        key.dpi = 144;
        key.rc = {9, 8, 74, 91};
        key.notch = notch;
        key.label = L"Enter";
        key.hid = key.actualHid = 40;
        key.selected = true;
        key.dropHover = 1.0f;
        constexpr float depths[] = {0.0f, 0.015f, 0.351f, 1.0f, 0.0f};
        for (const float depth : depths) {
            key.v01 = depth;
            // Each path starts from the same fully specified animation state.
            for (const bool rust : {false, true}) {
                g_selLast[key.hid] = 1;
                g_selMode[key.hid] = SEL_IN;
                g_selStartTick[key.hid] = 1000;
                g_impactActive[key.hid] = g_impactWasFull[key.hid] = false;
                g_impactStartTick[key.hid] = 0;
                ok &= paint(key, 1031, rust);
                if (rust) ok &= std::memcmp(reference.data(), bits, sizeof(reference)) == 0;
                else std::memcpy(reference.data(), bits, sizeof(reference));
            }
        }
        g_selLast[key.hid] = g_selMode[key.hid] = 0;
        g_selStartTick[key.hid] = g_impactStartTick[key.hid] = 0;
        g_impactActive[key.hid] = g_impactWasFull[key.hid] = false;
    }
    g_rustKeyPaint = previous;
    if (ok) {
        const auto pixel = [bits](int x, int y) {
            return static_cast<const uint32_t*>(bits)[y * width + x];
        };
        target->BeginDraw();
        target->Clear(D2D1::ColorF(0.0f, 0.0f, 0.0f, 0.0f));
        KeyboardRender_DrawHousingD2D(target, {12, 12, 78, 82}, 5.0f, 1.0f);
        ok &= SUCCEEDED(target->EndDraw());
        GdiFlush();
        const auto halo = pixel(9, 45);
        ok &= (halo >> 24) > 0 && ((halo >> 16) & 255) > (halo & 255);
        ok &= pixel(45, 50) == 0 && (pixel(15, 45) >> 24) < (halo >> 24);

        target->BeginDraw();
        target->Clear(D2D1::ColorF(0.0f, 0.0f, 0.0f, 0.0f));
        const RECT mouse{20, 7, 62, 90};
        const bool layered = KeyboardRender_PushMouseLayerD2D(target, mouse, 0.6f, true);
        KeyboardRender_DrawMouseShellD2D(target, mouse, 1.0f);
        if (layered) target->PopLayer();
        const HRESULT rendered = target->EndDraw();
        ok &= layered && SUCCEEDED(rendered);
        GdiFlush();
        bool outside = false;
        for (int y = mouse.top; y < mouse.bottom; ++y) {
            const auto haloPixel = pixel(mouse.left - 1, y);
            outside |= (haloPixel & 255) > ((haloPixel >> 16) & 255);
        }
        ok &= outside && pixel(41, 50) == 0;
    }
    if (target) {
        KeyboardRender_ReleaseTargetResources(target);
        target->Release();
    }
    if (original && original != HGDI_ERROR) SelectObject(dc, original);
    if (image) DeleteObject(image);
    if (dc) DeleteDC(dc);
    return ok;
}

static bool TestPreviewBindingChanges()
{
    BindingsSnapshot saved{};
    Bindings_Capture(saved);
    int styles[4]{};
    for (int pad = 0; pad < 4; ++pad) styles[pad] = Bindings_GetPadStyleVariant(pad);
    Bindings_Apply({});
    constexpr uint16_t key = halljoy::keycode::kCount - 1;
    BindAction actions[25]{};
    auto collect = [&](int pad) { return BindingActions_CollectByHidForPad(pad, key, actions, 25); };
    bool ok = collect(0) == 0;
    for (int a = 0; a < 4; ++a) {
        Bindings_SetAxisMinusForPad(0, static_cast<Axis>(a), key);
        Bindings_SetAxisPlusForPad(0, static_cast<Axis>(a), key);
        ok &= collect(0) == 2 * a + 2;
    }
    Bindings_SetTriggerForPad(0, Trigger::LT, key);
    Bindings_SetTriggerForPad(0, Trigger::RT, key);
    ok &= collect(0) == 10;
    for (int b = 0; b < 15; ++b) Bindings_AddButtonHidForPad(0, static_cast<GameButton>(b), key);
    ok &= collect(0) == 25 && BindingActions_CollectByHidForPad(0, key, nullptr, 3) == 3;
    for (unsigned i = 0; i < 25; ++i) ok &= static_cast<unsigned>(actions[i]) == i;
    DisplayedBinding visible[4]{};
    ok &= BindingActions_Visible(key, 1, 0, BindAction::Axis_LX_Plus, visible) == 3
        && visible[1].action == BindAction::Axis_LY_Minus;
    Bindings_ClearHidForPad(0, key);
    ok &= collect(0) == 0;
    Bindings_AddButtonHidForPad(1, GameButton::Y, key);
    ok &= collect(1) == 1 && actions[0] == BindAction::Btn_Y;
    Bindings_RemovePadAndCompact(0, 2);
    ok &= collect(1) == 0 && collect(0) == 1 && actions[0] == BindAction::Btn_Y;
    Bindings_RemoveButtonHidForPad(0, GameButton::Y, key);
    ok &= collect(0) == 0;
    BindingsSnapshot buttons{};
    buttons.buttons[0][14][key / 64] = 1ULL << (key % 64);
    Bindings_Apply(buttons);
    ok &= collect(0) == 1 && actions[0] == BindAction::Btn_DR;
    Bindings_Apply({});
    ok &= collect(0) == 0;
    Bindings_Apply(saved);
    for (int pad = 0; pad < 4; ++pad) Bindings_SetPadStyleVariant(pad, styles[pad]);
    return ok;
}

static bool TestBindingLandingAndHover()
{
    BindingsSnapshot saved{};
    Bindings_Capture(saved);
    Bindings_Apply({});
    const bool padsEnabled = Backend_GetVirtualGamepadsEnabled();
    Backend_SetVirtualGamepadsEnabled(true);
    Bindings_AddButtonHidForPad(0, GameButton::A, 4);
    Bindings_AddButtonHidForPad(0, GameButton::B, 4);
    const auto landings = g_landingBindings;
    KeyboardRender_SetLandingBinding(BindingLandingOwner::Palette, 4, 0, BindAction::Btn_A);
    BoundIconEntry icons[4]{};
    bool ok = CollectDisplayedIconsByHid(4, icons) == 2 && icons[0].landing && !icons[1].landing;
    KeyboardRender_SetLandingBinding(BindingLandingOwner::Key, 4, 0, BindAction::Btn_B);
    ok &= CollectDisplayedIconsByHid(4, icons) == 2 && icons[0].landing && icons[1].landing;
    KeyboardRender_SetLandingBinding(BindingLandingOwner::Palette, 0, 0, {});
    ok &= CollectDisplayedIconsByHid(4, icons) == 2 && !icons[0].landing && icons[1].landing;
    Bindings_AddButtonHidForPad(0, GameButton::Y, 5);
    KeyboardRender_SetLandingBinding(BindingLandingOwner::Swap, 5, 0, BindAction::Btn_Y);
    ok &= CollectDisplayedIconsByHid(5, icons) == 1 && icons[0].landing;
    KeyboardRender_SetLandingBinding(BindingLandingOwner::Key, 0, 0, {});
    ok &= CollectDisplayedIconsByHid(4, icons) == 2 && !icons[0].landing && !icons[1].landing;
    ok &= CollectDisplayedIconsByHid(5, icons) == 1 && icons[0].landing;
    g_landingBindings = landings;
    Bindings_Apply(saved);
    Backend_SetVirtualGamepadsEnabled(padsEnabled);

    const auto oldA = g_dropHover[4], oldB = g_dropHover[5];
    g_dropHover[4] = g_dropHover[5] = {};
    KeyboardRender_RetargetDropHover(4, true, 1000);
    const float lit = KeyboardRender_DropHoverAlpha(4, 1020);
    ok &= lit > 0.0f && lit < 1.0f;
    KeyboardRender_RetargetDropHover(4, false, 1020);
    KeyboardRender_RetargetDropHover(5, true, 1020);
    ok &= KeyboardRender_DropHoverAlpha(4, 1020) == lit &&
        KeyboardRender_DropHoverAlpha(4, 1059) < lit && KeyboardRender_DropHoverAlpha(5, 1059) == 1.0f &&
        KeyboardRender_DropHoverAlpha(4, 1179) > 0.0f && KeyboardRender_DropHoverAlpha(4, 1180) == 0.0f;
    g_dropHover[4] = oldA;
    g_dropHover[5] = oldB;
    std::printf("BINDING_LANDING_AND_HOVER=%s\n", ok ? "PASS" : "FAIL");
    return ok;
}

bool KeyboardRender_TestLivePreviewResize()
{
    if (!TestPreviewBindingChanges() || !TestBindingLandingAndHover()) return false;
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyLivePreview", [] {
        if (!TestMouseBindingLabels() || !TestKeyPaintPlan() || !TestKeyPaintPixels()) return false;
        constexpr uint16_t hid = 4;
        // A saved override starts its gear on the first paint. No UI timer
        // is needed for either transition to finish, even across DWORD wrap.
        constexpr DWORD beforeWrap = 0xffffff00u;
        const auto oldMode = g_gearMode[hid];
        const auto oldOverride = g_lastOverride[hid];
        const auto oldTick = g_gearStartTick[hid];
        g_lastOverride[hid] = 0;
        GearAnim_NotifyOverrideState(hid, true, beforeWrap);
        bool expired = GearAnim_Active(hid, 743u) && !GearAnim_Active(hid, 744u);
        GearAnim_NotifyOverrideState(hid, false, 800u);
        expired &= GearAnim_Active(hid, 959u) && !GearAnim_Active(hid, 960u);
        g_gearMode[hid] = oldMode;
        g_lastOverride[hid] = oldOverride;
        g_gearStartTick[hid] = oldTick;
        if (!expired) return false;

        const DWORD start = 1000;
        ImpactAnim_NotifyValue(hid, 1.0f, start);
        const float initial = ImpactAnim_GetAlpha(hid, start);
        const float after5 = ImpactAnim_GetAlpha(hid, start + 5);
        const float after10 = ImpactAnim_GetAlpha(hid, start + 10);
        if (initial != 1.0f || !(initial > after5 && after5 > after10 && after10 > 0) ||
            ImpactAnim_GetAlpha(hid, start + 250) != 0.0f)
            return false;
        ImpactAnim_NotifyValue(hid, 0.0f, start + 251);

        // These depths exist only in this isolated drawing test. Nothing is
        // injected into the input backend or the output reports.
        struct Sample {
            int width;
            int height;
            uint16_t milli;
            bool operator==(const Sample&) const = default;
        };
        struct Scene {
            Sample next{};
            Sample painted{};
            unsigned draws = 0;
        } scene;
        const HWND root = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE,
            0, 0, 440, 240, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!root) return false;
        const HWND canvas = halljoy::keyboard_canvas::Create(root,
            [](HWND window, ID2D1RenderTarget* target, void* context) {
                auto& scene = *static_cast<Scene*>(context);
                RECT bounds{};
                GetClientRect(window, &bounds);
                const auto size = target->GetPixelSize();
                if (size.width != static_cast<UINT32>(bounds.right) ||
                    size.height != static_cast<UINT32>(bounds.bottom)) return false;
                const DWORD now = KeyboardRender_AnimationTick();
                KeyboardRenderKey key{};
                key.dpi = 96;
                key.rc = {4, 4, bounds.right - 4, bounds.bottom - 4};
                key.hid = key.actualHid = hid;
                key.label = L"A";
                key.v01 = scene.next.milli / 1000.0f;
                target->Clear(D2D1::ColorF(0, 0, 0));
                KeyboardRender_DrawKeyD2D(target, key, now);
                scene.painted = {bounds.right, bounds.bottom, scene.next.milli};
                ++scene.draws;
                return KeyboardRender_AnyAnimationActive(now);
            }, &scene, nullptr, true);

        constexpr Sample sequence[] = {
            {30, 26, 0}, {41, 31, 250}, {51, 36, 640}, {60, 42, 1000},
            {47, 34, 900}, {32, 27, 280}, {26, 24, 0}, {60, 42, 1000}, {30, 26, 0},
        };
        bool ok = canvas != nullptr;
        for (const auto& sample : sequence)
        {
            if (!ok) break;
            scene.next = sample;
            halljoy::keyboard_canvas::Place(canvas, {0, 0, sample.width, sample.height});
            const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(1);
            while (scene.painted != sample && std::chrono::steady_clock::now() < deadline)
            {
                MSG message{};
                while (scene.painted != sample && PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE))
                    DispatchMessageW(&message);
                if (scene.painted != sample)
                    MsgWaitForMultipleObjectsEx(0, nullptr, 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            ok = scene.painted == sample && g_impactWasFull[hid] == (sample.milli == 1000);
        }
        halljoy::keyboard_canvas::Destroy(canvas);
        DestroyWindow(root);
        g_impactActive[hid] = g_impactWasFull[hid] = false;
        g_impactStartTick[hid] = 0;
        std::printf("LIVE_PREVIEW_RESIZE=%s samples=%zu rendered=%u\n",
            ok ? "PASS" : "FAIL", std::size(sequence), scene.draws);
        return ok;
    });
}
#endif

// Owner-draw for the layout editor through the same Direct2D renderer.
void KeyboardRender_DrawKey(const DRAWITEMSTRUCT* dis, uint16_t hid, bool selected, float v01)
{
    if (!dis) return;
    const RECT rc = dis->rcItem;
    const int w = rc.right - rc.left, h = rc.bottom - rc.top;
    if (w <= 1 || h <= 1) return;
    // Premultiplied target: pixels the key does not cover (the notch of a
    // compound key) stay transparent and keep the neighbour's pixels. The GDI
    // clip on the destination guards the same area a second time.
    static ID2D1DCRenderTarget* target = nullptr;
    if (!target) {
        ID2D1Factory* factory = halljoy::keyboard_canvas::Factory();
        const auto props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96.0f, 96.0f);
        if (!factory || FAILED(factory->CreateDCRenderTarget(&props, &target))) { target = nullptr; return; }
    }
    const POINT notch = KeyShape_Get(dis->hwndItem);
    struct RestoreOutputClip {
        HDC dc; int saved;
        ~RestoreOutputClip() { if (saved) RestoreDC(dc, saved); }
    } clip{ dis->hDC, notch.x ? SaveDC(dis->hDC) : 0 };
    if (notch.x && (!clip.saved || ExcludeClipRect(dis->hDC, rc.left, rc.top + notch.y,
        rc.left + notch.x, rc.bottom) == ERROR)) return;
    if (FAILED(target->BindDC(dis->hDC, &rc))) return;
    KeyboardRenderKey key{};
    key.dpiWindow = dis->hwndItem;
    key.rc = RECT{ 0, 0, w, h };
    key.notch = notch;
    key.hid = hid;
    key.actualHid = (uint16_t)GetWindowLongPtrW(dis->hwndItem, GWLP_USERDATA);
    key.selected = selected;
    key.disabled = (dis->itemState & ODS_DISABLED) != 0;
    key.v01 = v01;
    wchar_t text[64]{};
    GetWindowTextW(dis->hwndItem, text, 63);
    key.label = text;
    target->BeginDraw();
    target->Clear(D2D1::ColorF(0, 0, 0, 0));
    const DWORD now = KeyboardRender_AnimationTick();
    key.dropHover = KeyboardRender_DropHoverAlpha(key.actualHid, now);
    KeyboardRender_DrawKeyD2D(target, key, now);
    if (target->EndDraw() == D2DERR_RECREATE_TARGET) {
        KeyboardRender_ReleaseTargetResources(target);
        target->Release();
        target = nullptr;
    }
}


void KeyboardRender_NotifySelectedHid(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) hid = 0;

    g_renderSelectedHid = hid;

    // If user leaves the spinning key, begin smooth stop
    if (g_gspin.phase != GSPIN_NONE && g_gspin.hid != 0 && g_gspin.hid != hid)
    {
        GearSpin_BeginStop(KeyboardRender_AnimationTick());
    }
}

void KeyboardRender_OnGearClicked(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) return;

    // Only meaningful if Override is enabled (gear visible as "override marker")
    if (!KeySettings_GetUseUnique(hid)) return;

    // Do NOT hard-require g_renderSelectedHid==hid here.
    // UI tries to select the key before calling this, but in some edge cases
    // selection sync may lag by one message/tick. We still want the burst to start.
    GearSpin_Start(hid, KeyboardRender_AnimationTick());
}
