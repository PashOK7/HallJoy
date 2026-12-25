#include "ui_language_win32.h"
#include "ui_activity.h"
// remap_panel.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <commctrl.h>

#include <cstdint>
#include <cstdio>
#include <string>
#include <algorithm>
#include <vector>
#include <cmath>
#include <cstring>
#include <unordered_map>

#include <objidl.h>
#include <gdiplus.h>
#pragma comment(lib, "gdiplus.lib")

#pragma comment(lib, "Msimg32.lib")
#pragma comment(lib, "Comctl32.lib")

#include "remap_panel.h"
#include "app.h"
#include "key_settings.h"
#include "profile_runtime_gate.h"
#ifndef HALLJOY_DISABLE_MIDI
#include "midi_output.h"
#include "midi_settings_page.h"
#include "ui_popup_menu.h"
#endif
#include "premium_combo.h"
#include "remap_hint_motion.h"
#include "analog_key_codes.h"
#include "key_shape_win.h"
#include "profile_ini.h"
#include "keyboard_ui.h"
#include "keyboard_ui_internal.h"
#include "keyboard_render.h"
#include "keyboard_ui_state.h"
#include "backend.h"
#include "settings.h"
#include "win_util.h"
#include "app_paths.h"
#include "binding_actions.h"
#include "../../HallJoyRust/include/halljoy_remap_drop.h"
#include "bindings.h"
#include "ui_theme.h"
#include "remap_icons.h"
#include "mouse_bind_codes.h"
#include "custom_page_surface.h"
#include "custom_page_controls.h"
#include "display_pacer.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "global_profiles.h"
#include "halljoy_remap_layout.h"
#include "test_thread_desktop.h"
#endif

using namespace Gdiplus;

static constexpr UINT WM_APP_REMAP_APPLY_SETTINGS = WM_APP + 42;
#ifndef HALLJOY_DISABLE_MIDI
static std::atomic<HWND> g_remapNotifyWindow{nullptr};
#endif
static constexpr UINT WM_APP_REQUEST_SAVE = WM_APP + 1;

static constexpr int ICON_GAP_X = 6;
static constexpr int ICON_GAP_Y = 6;
static constexpr int ICON_COLS = 13;

// Drag/fly-back animation frames: one per refresh of the monitor the ghost is
// on (display_pacer), not SetTimer, which ticks at ~64-100 Hz.
static constexpr UINT WM_APP_REMAP_ANIM_FRAME = WM_APP + 0x3A2;
static constexpr int REMAP_ID_ADD_GAMEPAD = 1901;
static constexpr int REMAP_ID_BLOCK_KEYS_LINK = 1905;
static const wchar_t* RemapHelp() {
#ifdef HALLJOY_DISABLE_MIDI
    return UiText(L"Drag a gamepad control onto a keyboard key to bind.\n"
        L"Shift-drop to add. Ctrl-drop to combine stick or trigger keys.\n"
        L"Right click a key on the keyboard to unbind.");
#else
    return UiText(L"Drag a gamepad control or MIDI note onto a keyboard key to bind.\n"
        L"Shift-drop to add. Ctrl-drop to combine stick or trigger keys.\n"
        L"Right click a key on the keyboard to unbind.");
#endif
}
#ifndef HALLJOY_DISABLE_MIDI
static constexpr int REMAP_ID_ADD_MIDI = 1902;
static constexpr int REMAP_ID_REMOVE_MIDI = 1903;
static constexpr int REMAP_ID_MIDI_PRESET = 1904;
static constexpr int REMAP_ID_MIDI_OCTAVE = 1911;
static constexpr int REMAP_ID_MIDI_CHANNEL = 1912;
static constexpr int REMAP_ID_MIDI_PORT = 1913;
static constexpr int REMAP_ID_MIDI_REFRESH = 1917;
static constexpr int REMAP_ID_MIDI_SETTINGS = 1926;
static constexpr int kMidiPaletteTop = 128;
static constexpr int REMAP_MIDI_ICON_BASE = 4000;
#if defined(HALLJOY_RUST_MAPPING)
extern "C" uint16_t halljoy_midi_palette_code_v1(int32_t octave, uint32_t channel, uint32_t index);
#else
static constexpr int REMAP_MIDI_ICONS = 25;
#endif
static constexpr int kMidiPaletteRows = 3;
#endif
static constexpr int REMAP_ID_REMOVE_GAMEPAD_BASE = 3000;
static constexpr int REMAP_ICON_ID_BASE = 2100;
static constexpr int REMAP_ICON_ID_PACK_STRIDE = 128;
static constexpr int REMAP_MAX_GAMEPADS = 4;

static int Remap_GetIconStyleVariantForPack(int packIdx, int totalPacks)
{
    totalPacks = std::clamp(totalPacks, 1, REMAP_MAX_GAMEPADS);
    packIdx = std::clamp(packIdx, 0, REMAP_MAX_GAMEPADS - 1);
    if (totalPacks <= 1) return 0;
    return std::clamp(Bindings_GetPadStyleVariant(packIdx), 1, REMAP_MAX_GAMEPADS);
}

#if defined(HALLJOY_RUST_MAPPING)
static HallJoyRemapCard Remap_CardChange(int count, int remove)
{
    int styles[4]{};
    for (int pad = 0; pad < count && pad < 4; ++pad)
        styles[pad] = Bindings_GetPadStyleVariant(pad);
    return halljoy_remap_card_v1(count, remove, styles);
}
#else
static int Remap_PickUnusedStyleVariant(int activePadCount)
{
    bool used[REMAP_MAX_GAMEPADS + 1]{};
    activePadCount = std::clamp(activePadCount, 0, REMAP_MAX_GAMEPADS);
    for (int p = 0; p < activePadCount; ++p)
    {
        int sv = std::clamp(Bindings_GetPadStyleVariant(p), 1, REMAP_MAX_GAMEPADS);
        used[sv] = true;
    }
    for (int sv = 1; sv <= REMAP_MAX_GAMEPADS; ++sv)
        if (!used[sv]) return sv;
    return REMAP_MAX_GAMEPADS;
}
#endif

static LRESULT CALLBACK IconSubclassProc(HWND hBtn, UINT msg, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR dwRefData);

static int S(HWND hwnd, int px) { return WinUtil_ScalePx(hwnd, px); }

struct RemapTextRows {
    RECT help, addPad, addMidi, blockKeys;
    int midiTitle, midiPreset, midiSettings, midiRefresh, outputLabel, notesLabel, rangeLabel, padTitle;
};

#if defined(HALLJOY_RUST_MAPPING)
static bool g_rustRemapHeader = true;
extern "C" bool halljoy_remap_power_glyph_draw_v1(HDC dc, const RECT* bounds, uint32_t dpi, uint32_t color);
void RemapPanel_EnableRustHeader(bool enabled) { g_rustRemapHeader = enabled; }
#endif

static RemapTextRows Remap_TextRows(HWND window, int width = -1, bool reference = false)
{
    if (width < 0) {
        RECT client{};
        GetClientRect(window, &client);
        width = client.right;
    }
    static int cachedWidth = -1;
    static UINT cachedDpi{};
    static auto cachedLanguage = halljoy::ui_language::Language::Count;
    static RemapTextRows rows{};
    const auto dpi = WinUtil_GetDpiForWindowCompat(window);
    const auto language = halljoy::ui_language::Get();
    if (!reference && width == cachedWidth && dpi == cachedDpi && language == cachedLanguage) return rows;
    const CustomPageTextMetrics text(window);
    const int left = S(window, 12), right = std::max(left + 1, width - S(window, 24));
    const int available = right - left, gap = S(window, 10);
    int padTitle = 0;
    for (int pad = 1; pad <= REMAP_MAX_GAMEPADS; ++pad) {
        wchar_t label[64]{};
        swprintf_s(label, UiText(L"Gamepad %d"), pad);
        padTitle = std::max(padTitle, text.Width(label));
    }
    const int helpTop = S(window, 10);
    const int helpHeight = std::max(S(window, 66) - helpTop, text.WrappedHeight(RemapHelp(), available));
    const RECT help{left, helpTop, right, helpTop + helpHeight};
    wchar_t canAdd[64]{}, atCapacity[64]{};
    swprintf_s(canAdd, UiText(L"Add Gamepad (%d/%d)"), REMAP_MAX_GAMEPADS - 1, REMAP_MAX_GAMEPADS);
    swprintf_s(atCapacity, UiText(L"Max Gamepads (%d/%d)"), REMAP_MAX_GAMEPADS, REMAP_MAX_GAMEPADS);
#if defined(HALLJOY_RUST_MAPPING)
    if (!reference && g_rustRemapHeader) {
        HallJoyRemapHeaderMeasurements metrics{};
        metrics.help_height = helpHeight;
        metrics.pad_title = padTitle;
        metrics.gamepad_button = std::max(text.Width(canAdd), text.Width(atCapacity));
        metrics.block_keys = text.Width(UiText(L"Block Bound Keys"));
#ifndef HALLJOY_DISABLE_MIDI
        constexpr bool midiAvailable = true;
        metrics.midi_title = text.Width(UiText(L"MIDI device"));
        metrics.midi_preset = text.Width(UiText(L"Piano preset..."));
        metrics.midi_settings = text.Width(UiText(L"Touch settings..."));
        metrics.midi_refresh = text.Width(UiText(L"Refresh ports"));
        metrics.output_label = text.Width(UiText(L"Output"));
        metrics.notes_label = text.Width(UiText(L"Notes"));
        metrics.range_label = text.Width(UiText(L"Range"));
        metrics.midi_button = std::max(text.Width(UiText(L"Add MIDI Device")), text.Width(UiText(L"MIDI Device (1/1)")));
#else
        constexpr bool midiAvailable = false;
#endif
        const auto header = halljoy_remap_header(dpi, width, midiAvailable, &metrics);
        const auto rect = [](const HallJoyRemapRect& r) -> RECT { return {r.left, r.top, r.right, r.bottom}; };
        rows = {rect(header.help), rect(header.add_pad), rect(header.add_midi), rect(header.block_keys),
            header.midi_title, header.midi_preset, header.midi_settings, header.midi_refresh,
            header.output_label, header.notes_label, header.range_label, header.pad_title};
        cachedWidth = width;
        cachedDpi = dpi;
        cachedLanguage = language;
        return rows;
    }
#endif
    RemapTextRows legacy{};
    legacy.help = help;
    legacy.padTitle = padTitle;
    const int gamepadMin = std::max(text.Width(canAdd), text.Width(atCapacity)) + S(window, 20);
    int gamepadW = std::max(S(window, 210), gamepadMin);
    int midiW = 0;
    legacy.addMidi = {};
#ifndef HALLJOY_DISABLE_MIDI
    legacy.midiTitle = text.Width(UiText(L"MIDI device")) + S(window, 6);
    legacy.midiPreset = text.Width(UiText(L"Piano preset...")) + S(window, 20);
    legacy.midiSettings = text.Width(UiText(L"Touch settings...")) + S(window, 20);
    legacy.midiRefresh = text.Width(UiText(L"Refresh ports")) + S(window, 20);
    legacy.outputLabel = text.Width(UiText(L"Output")) + S(window, 6);
    legacy.notesLabel = text.Width(UiText(L"Notes")) + S(window, 6);
    legacy.rangeLabel = text.Width(UiText(L"Range")) + S(window, 6);
    const int midiMin = std::max(text.Width(UiText(L"Add MIDI Device")), text.Width(UiText(L"MIDI Device (1/1)"))) + S(window, 20);
    midiW = std::max(S(window, 210), midiMin);
    if (gamepadW + midiW + gap > available && gamepadMin + midiMin + gap <= available) {
        const int spare = available - gamepadMin - midiMin - gap;
        gamepadW = gamepadMin + spare / 2;
        midiW = midiMin + spare - spare / 2;
    }
#endif
    CustomPageControlRow buttons(left, right, legacy.help.bottom + S(window, 4), S(window, 28), gap);
    legacy.addPad = buttons.Place(gamepadW);
    if (midiW) legacy.addMidi = buttons.Place(midiW);
    const int linkTop = buttons.Bottom() + S(window, 1);
    legacy.blockKeys = {left, linkTop, std::min(right, std::max(S(window, 350),
        left + text.Width(UiText(L"Block Bound Keys")))), linkTop + S(window, 23)};
    if (!reference) {
        rows = legacy;
        cachedWidth = width;
        cachedDpi = dpi;
        cachedLanguage = language;
    }
    return legacy;
}

static int Remap_PadTop(HWND window)
{
    return Remap_TextRows(window).blockKeys.bottom + S(window, 2);
}

static Gdiplus::Color Gp(COLORREF c, BYTE a = 255)
{
    return Gdiplus::Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

static void AddRoundRectPath(GraphicsPath& path, const RectF& r, float rad)
{
    float rr = std::clamp(rad, 0.0f, std::min(r.Width, r.Height) * 0.5f);
    float d = rr * 2.0f;
    RectF arc(r.X, r.Y, d, d);

    path.StartFigure();
    path.AddArc(arc, 180, 90);
    arc.X = r.GetRight() - d; path.AddArc(arc, 270, 90);
    arc.Y = r.GetBottom() - d; path.AddArc(arc, 0, 90);
    arc.X = r.X; path.AddArc(arc, 90, 90);
    path.CloseFigure();
}

// Animation clock in milliseconds. QPC based: GetTickCount advances in
// ~16 ms steps, which shows as uneven motion on high refresh monitors.
static DWORD AnimNowMs()
{
    return (DWORD)(uint64_t)(halljoy::display_pacer::NowSeconds() * 1000.0);
}

static void InvalidateHidKey(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) return;
    if (g_btnByHid[hid])
        InvalidateRect(g_btnByHid[hid], nullptr, FALSE);
}

static void ClampRectToMonitorFromPoint(int& x, int& y, int w, int h)
{
    POINT pt{ x + w / 2, y + h / 2 };
    HMONITOR hMon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);

    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    if (GetMonitorInfoW(hMon, &mi))
    {
        RECT wa = mi.rcWork;

        if (x < wa.left) x = wa.left;
        if (y < wa.top) y = wa.top;
        if (x + w > wa.right) x = wa.right - w;
        if (y + h > wa.bottom) y = wa.bottom - h;

        if (x < wa.left) x = wa.left;
        if (y < wa.top) y = wa.top;
    }
}

// ---------------- anim helpers ----------------
static inline float Clamp01(float v) { return (v < 0.0f) ? 0.0f : (v > 1.0f ? 1.0f : v); }

static inline float EaseOutCubic(float t)
{
    t = Clamp01(t);
    float inv = 1.0f - t;
    return 1.0f - inv * inv * inv;
}

static inline float Lerp(float a, float b, float t) { return a + (b - a) * t; }

static COLORREF LerpColor(COLORREF a, COLORREF b, float t)
{
    t = Clamp01(t);
    int ar = (int)GetRValue(a), ag = (int)GetGValue(a), ab = (int)GetBValue(a);
    int br = (int)GetRValue(b), bg = (int)GetGValue(b), bb = (int)GetBValue(b);
    int rr = (int)std::lround((float)ar + ((float)br - (float)ar) * t);
    int rg = (int)std::lround((float)ag + ((float)bg - (float)ag) * t);
    int rb = (int)std::lround((float)ab + ((float)bb - (float)ab) * t);
    rr = std::clamp(rr, 0, 255);
    rg = std::clamp(rg, 0, 255);
    rb = std::clamp(rb, 0, 255);
    return RGB(rr, rg, rb);
}

static COLORREF Remap_GetAccentColorForStyleVariant(int styleVariant)
{
    switch (styleVariant)
    {
    case 1: return RGB(255, 212, 92);   // yellow
    case 2: return RGB(96, 178, 255);   // sapphire
    case 3: return RGB(90, 255, 144);   // emerald
    case 4: return RGB(255, 111, 135);  // ruby
    default: return RGB(128, 136, 150); // neutral
    }
}

// ---------------- Icon glyph cache ----------------
// key = (size<<40) | (iconIdx<<8) | (styleVariant<<1) | (pressed?1:0)
struct CachedGlyph
{
    int size = 0;
    HDC dc = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    void* bits = nullptr;
};

static std::unordered_map<uint64_t, CachedGlyph> g_iconCache;
static constexpr size_t kIconCacheMaxEntries = 256;

static uint64_t MakeIconKey(int iconIdx, int size, bool pressed, int styleVariant)
{
    styleVariant = std::clamp(styleVariant, 0, 15);
    return ((uint64_t)(uint32_t)size << 40) |
        ((uint64_t)(uint32_t)iconIdx << 8) |
        ((uint64_t)(uint32_t)styleVariant << 1) |
        (pressed ? 1ULL : 0ULL);
}

static void Icon_Free(CachedGlyph& g)
{
    if (g.dc)
    {
        if (g.oldBmp) SelectObject(g.dc, g.oldBmp);
        g.oldBmp = nullptr;
        DeleteDC(g.dc);
        g.dc = nullptr;
    }
    if (g.bmp)
    {
        DeleteObject(g.bmp);
        g.bmp = nullptr;
    }
    g.bits = nullptr;
    g.size = 0;
}

static void IconCache_Clear()
{
    for (auto& kv : g_iconCache)
        Icon_Free(kv.second);
    g_iconCache.clear();
}

static void IconCache_EvictOneIfFull()
{
    if (g_iconCache.size() < kIconCacheMaxEntries)
        return;
    auto oldest = g_iconCache.begin();
    Icon_Free(oldest->second);
    g_iconCache.erase(oldest);
}

static CachedGlyph* Icon_GetOrCreate(int iconIdx, int size, bool pressed, float padRatio, int styleVariant)
{
    if (iconIdx < 0 || size <= 0) return nullptr;

    uint64_t key = MakeIconKey(iconIdx, size, pressed, styleVariant);
    auto it = g_iconCache.find(key);
    if (it != g_iconCache.end())
        return &it->second;

    CachedGlyph cg;
    cg.size = size;

    HDC screen = GetDC(nullptr);
    cg.dc = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    cg.bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &cg.bits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!cg.dc || !cg.bmp || !cg.bits)
    {
        Icon_Free(cg);
        return nullptr;
    }

    cg.oldBmp = SelectObject(cg.dc, cg.bmp);

    std::memset(cg.bits, 0, (size_t)size * (size_t)size * 4);

    RECT rc{ 0,0,size,size };
    RemapIcons_DrawGlyphAA(cg.dc, rc, iconIdx, pressed, padRatio, styleVariant);

    IconCache_EvictOneIfFull();
    auto [insIt, ok] = g_iconCache.emplace(key, cg);
    if (!ok)
    {
        Icon_Free(cg);
        return nullptr;
    }
    return &insIt->second;
}

static void AlphaBlitGlyph(HDC dst, int x, int y, int w, int h, CachedGlyph* g)
{
    if (!g || !g->dc) return;

    BLENDFUNCTION bf{};
    bf.BlendOp = AC_SRC_OVER;
    bf.BlendFlags = 0;
    bf.SourceConstantAlpha = 255;
    bf.AlphaFormat = AC_SRC_ALPHA;

    AlphaBlend(dst, x, y, w, h, g->dc, 0, 0, w, h, bf);
}

// ---------------- Ghost window ----------------
enum class RemapPostAnimMode : int
{
    None = 0,
    Land,       // The committed badge is still moving to its final slot.
    ShrinkAway, // ghost shrinks to 0 where it is
    FlyBack,    // fly to slot, hover, reveal panel icon under, then ghost hard-hide
};

struct RemapPanelState
{
    HWND hKeyboardHost = nullptr;
    HWND txtHelp = nullptr;
    HWND btnAddGamepad = nullptr;
    int gamepadPacks = 1;
    int iconsPerPack = 0;
#ifndef HALLJOY_DISABLE_MIDI
    std::vector<HWND> midiIcons;
    HWND midiOctave = nullptr, midiChannel = nullptr;
    HWND midiPort = nullptr;
    std::vector<MidiPort> midiPorts;
    std::shared_ptr<const halljoy::midi::Profile> displayedMidi;
#endif
    int scrollY = 0;
    int scrollMax = 0;
    int contentHeight = 0;
    CustomPageSurface surface;
    CustomPageScrollController scroll;
    int hotItem = 0;
    int pressedItem = 0;

    bool dragging = false;
    // Visual-only owner of the ghost while no real drag/post-animation runs.
    bool hintActive = false;
    ULONGLONG hintStarted = 0;
    HWND hintKey = nullptr;
    RECT hintKeyRect{}, hintPanelRect{};
    POINT hintSource{}, hintTarget{};
    BYTE hintAlpha = 255;
    BindAction dragAction{};
    std::uint64_t dragProfileRevision = 0;
    int dragPadIndex = 0;
    int dragIconIdx = 0;

    std::vector<HWND> keyBtns;

    uint16_t hoverHid = 0;
    RECT hoverKeyRectScreen{};

    HWND hGhost = nullptr;
    int ghostW = 0;
    int ghostH = 0;

    HDC     ghostMemDC = nullptr;
    HBITMAP ghostBmp = nullptr;
    HGDIOBJ ghostOldBmp = nullptr;
    void* ghostBits = nullptr;

    // Motion blur: the sharp ghost is averaged along its motion into a padded
    // surface (premultiplied alpha), which is what the layered window shows.
    HDC     blurMemDC = nullptr;
    HBITMAP blurBmp = nullptr;
    HGDIOBJ blurOldBmp = nullptr;
    void* blurBits = nullptr;
    int blurPad = 0, blurW = 0, blurH = 0;
    std::vector<uint16_t> blurAccum;
    bool blurHavePrev = false;
    float blurPrevX = 0.0f, blurPrevY = 0.0f;
    float blurVelX = 0.0f, blurVelY = 0.0f;
    LARGE_INTEGER blurPrevQpc{};

    float gx = 0.0f, gy = 0.0f; // ghost top-left (screen)
    float glyphSize = 0.0f, glyphPadding = kDragGlyphPadding;
    BindingDragTarget destination;
    BindingLanding landing;
    double lastFrameTime = 0.0; // display_pacer::NowSeconds of the previous frame

    // A copied state (the WM_CREATE init) starts with an idle pacer.
    struct AnimPacer
    {
        halljoy::display_pacer::Pacer pacer;
        AnimPacer() = default;
        AnimPacer(const AnimPacer&) {}
        AnimPacer& operator=(const AnimPacer&) { return *this; }
    } anim;
    std::vector<HWND> iconBtns;
    std::vector<HWND> packLabels;
    std::vector<HWND> packRemoveBtns;

    int ghostRenderedIconIdx = -1;
    int ghostRenderedSize = 0;
    int ghostRenderedPadding = -1;
    int ghostRenderedStyleVariant = -1;

    // source icon detach behavior
    HWND  dragSrcIconBtn = nullptr;
    POINT dragSrcCenterScreen{};
    float srcIconScale = 1.0f;
    float srcIconScaleTarget = 1.0f;

    // post animations
    RemapPostAnimMode postMode = RemapPostAnimMode::None;

    // FlyBack phases:
    // 0 = fly, 1 = hover, 2 = reveal-beat then ghost hide
    int   postPhase = 0;
    DWORD postPhaseStartTick = 0;
    DWORD postPhaseDurationMs = 0;

    // ShrinkAway
    DWORD shrinkStartMs = 0;
    DWORD shrinkDurMs = 0;

    // Fly targets
    float postX0 = 0.0f, postY0 = 0.0f;
    float postX1 = 0.0f, postY1 = 0.0f;
};

// The monitor the ghost is on (its centre), so frames follow that monitor's refresh.
static HMONITOR Anim_GhostMonitor(const RemapPanelState* st)
{
    POINT c{ (LONG)std::lround(st->gx) + st->ghostW / 2, (LONG)std::lround(st->gy) + st->ghostH / 2 };
    return MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST);
}

static void Anim_Start(HWND hPanel, RemapPanelState* st)
{
    if (!st->anim.pacer.Running()) st->lastFrameTime = 0.0;
    st->anim.pacer.Start(hPanel, WM_APP_REMAP_ANIM_FRAME, Anim_GhostMonitor(st));
}

static void Anim_Stop(RemapPanelState* st)
{
    st->anim.pacer.Stop();
    st->lastFrameTime = 0.0;
}

static COLORREF Remap_GetPackTileColor(RemapPanelState* st, int packIdx, bool stronger);

static HBRUSH g_packHeaderBrushes[REMAP_MAX_GAMEPADS]{};
static COLORREF g_packHeaderBrushColors[REMAP_MAX_GAMEPADS]{};

static HBRUSH Remap_GetPackHeaderBrush(RemapPanelState* st, int packIdx)
{
    packIdx = std::clamp(packIdx, 0, REMAP_MAX_GAMEPADS - 1);
    COLORREF want = Remap_GetPackTileColor(st, packIdx, false);

    if (g_packHeaderBrushes[packIdx] && g_packHeaderBrushColors[packIdx] == want)
        return g_packHeaderBrushes[packIdx];

    if (g_packHeaderBrushes[packIdx])
    {
        DeleteObject(g_packHeaderBrushes[packIdx]);
        g_packHeaderBrushes[packIdx] = nullptr;
    }

    g_packHeaderBrushes[packIdx] = CreateSolidBrush(want);
    g_packHeaderBrushColors[packIdx] = want;
    return g_packHeaderBrushes[packIdx] ? g_packHeaderBrushes[packIdx] : (HBRUSH)UiTheme::Brush_PanelBg();
}

static void Remap_FreePackHeaderBrushes()
{
    for (int i = 0; i < REMAP_MAX_GAMEPADS; ++i)
    {
        if (g_packHeaderBrushes[i])
        {
            DeleteObject(g_packHeaderBrushes[i]);
            g_packHeaderBrushes[i] = nullptr;
        }
        g_packHeaderBrushColors[i] = RGB(0, 0, 0);
    }
}

static void Ghost_FreeSurface(RemapPanelState* st)
{
    if (!st) return;

    if (st->ghostMemDC)
    {
        if (st->ghostOldBmp) SelectObject(st->ghostMemDC, st->ghostOldBmp);
        st->ghostOldBmp = nullptr;
        DeleteDC(st->ghostMemDC);
        st->ghostMemDC = nullptr;
    }

    if (st->ghostBmp)
    {
        DeleteObject(st->ghostBmp);
        st->ghostBmp = nullptr;
    }

    st->ghostBits = nullptr;
    st->ghostRenderedIconIdx = -1;
    st->ghostRenderedSize = 0;
    st->ghostRenderedStyleVariant = -1;

    if (st->blurMemDC)
    {
        if (st->blurOldBmp) SelectObject(st->blurMemDC, st->blurOldBmp);
        st->blurOldBmp = nullptr;
        DeleteDC(st->blurMemDC);
        st->blurMemDC = nullptr;
    }
    if (st->blurBmp) { DeleteObject(st->blurBmp); st->blurBmp = nullptr; }
    st->blurBits = nullptr;
    st->blurW = st->blurH = st->blurPad = 0;
    st->blurAccum.clear();
    st->blurHavePrev = false;
}

static bool Ghost_EnsureSurface(RemapPanelState* st)
{
    if (!st || !st->hGhost) return false;
    if (st->ghostW <= 0 || st->ghostH <= 0) return false;

    Ghost_FreeSurface(st);

    HDC screen = GetDC(nullptr);
    st->ghostMemDC = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = st->ghostW;
    bi.bmiHeader.biHeight = -st->ghostH;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    st->ghostBmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &st->ghostBits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!st->ghostMemDC || !st->ghostBmp || !st->ghostBits)
    {
        Ghost_FreeSurface(st);
        return false;
    }

    st->ghostOldBmp = SelectObject(st->ghostMemDC, st->ghostBmp);

    // Room around the icon for its streak.
    st->blurPad = std::max(4, (std::max(st->ghostW, st->ghostH) * 3) / 4);
    st->blurW = st->ghostW + 2 * st->blurPad;
    st->blurH = st->ghostH + 2 * st->blurPad;
    HDC screen2 = GetDC(nullptr);
    st->blurMemDC = CreateCompatibleDC(screen2);
    BITMAPINFO bb = bi;
    bb.bmiHeader.biWidth = st->blurW;
    bb.bmiHeader.biHeight = -st->blurH;
    st->blurBmp = CreateDIBSection(screen2, &bb, DIB_RGB_COLORS, &st->blurBits, nullptr, 0);
    ReleaseDC(nullptr, screen2);
    if (!st->blurMemDC || !st->blurBmp || !st->blurBits)
    {
        // Without the blur surface the ghost still works, just sharp.
        if (st->blurMemDC) DeleteDC(st->blurMemDC);
        if (st->blurBmp) DeleteObject(st->blurBmp);
        st->blurMemDC = nullptr; st->blurBmp = nullptr; st->blurBits = nullptr;
        st->blurW = st->blurH = st->blurPad = 0;
        return true;
    }
    st->blurOldBmp = SelectObject(st->blurMemDC, st->blurBmp);
    st->blurAccum.assign((size_t)st->blurW * (size_t)st->blurH * 4, 0);
    return true;
}

// Averages the sharp ghost along (lx, ly) pixels, centred on its rest
// position, into the padded blur surface. Premultiplied BGRA averages
// correctly: the streak fades out without dark fringes.
static void Ghost_ComposeBlur(RemapPanelState* st, float lx, float ly)
{
    const int w = st->ghostW, h = st->ghostH, bw = st->blurW, bh = st->blurH, pad = st->blurPad;
    const float length = std::sqrt(lx * lx + ly * ly);
    const int samples = std::clamp((int)std::ceil(length / 1.25f) + 1, 1, 32);
    std::fill(st->blurAccum.begin(), st->blurAccum.end(), (uint16_t)0);
    const auto* src = static_cast<const uint8_t*>(st->ghostBits);
    for (int k = 0; k < samples; ++k)
    {
        const float f = samples > 1 ? (float)k / (float)(samples - 1) - 0.5f : 0.0f;
        const int ox = pad + (int)std::lround(lx * f), oy = pad + (int)std::lround(ly * f);
        for (int y = 0; y < h; ++y)
        {
            const int ty = oy + y;
            if (ty < 0 || ty >= bh) continue;
            const uint8_t* row = src + (size_t)y * (size_t)w * 4;
            uint16_t* acc = st->blurAccum.data() + ((size_t)ty * (size_t)bw + (size_t)std::max(0, ox)) * 4;
            for (int x = std::max(0, -ox); x < w && ox + x < bw; ++x)
            {
                const uint8_t* s4 = row + (size_t)x * 4;
                if (!s4[3]) { acc += 4; continue; }
                acc[0] += s4[0]; acc[1] += s4[1]; acc[2] += s4[2]; acc[3] += s4[3];
                acc += 4;
            }
        }
    }
    auto* dst = static_cast<uint8_t*>(st->blurBits);
    const size_t count = (size_t)bw * (size_t)bh * 4;
    for (size_t i = 0; i < count; ++i)
        dst[i] = (uint8_t)((st->blurAccum[i] + samples / 2) / samples);
}

static void Ghost_RenderPressed(RemapPanelState* st, float size, float padding)
{
    if (!st || !st->ghostMemDC || !st->ghostBits) return;

    const int w = st->ghostW, h = st->ghostH;
    const int base = std::min(w, h);
    const int extent = std::clamp(static_cast<int>(std::lround(size)), 0, base);
    const int pad = extent > 1 ? static_cast<int>(std::lround(extent * padding)) : 0;
    const int style = BindingAction_IsMidi(st->dragAction) ? 0
        : Remap_GetIconStyleVariantForPack(st->dragPadIndex, st->gamepadPacks);
    if (st->ghostRenderedIconIdx == st->dragIconIdx && st->ghostRenderedSize == extent &&
        st->ghostRenderedPadding == pad && st->ghostRenderedStyleVariant == style)
        return;

    st->ghostRenderedIconIdx = st->dragIconIdx;
    st->ghostRenderedSize = extent;
    st->ghostRenderedPadding = pad;
    st->ghostRenderedStyleVariant = style;
    std::memset(st->ghostBits, 0, static_cast<size_t>(w) * h * 4);
    if (extent <= 1) return;

    const int x = (w - extent) / 2, y = (h - extent) / 2;
    if (extent == w && extent == h && padding == kDragGlyphPadding) {
        if (const auto* glyph = Icon_GetOrCreate(st->dragIconIdx, extent, true, padding, style)) {
            BitBlt(st->ghostMemDC, 0, 0, extent, extent, glyph->dc, 0, 0, SRCCOPY);
            return;
        }
    }
    const RECT rc{x, y, x + extent, y + extent};
    RemapIcons_DrawGlyphAA(st->ghostMemDC, rc, st->dragIconIdx, true, padding, style);
}

static void Ghost_UpdateLayered(RemapPanelState* st, int x, int y)
{
    if (!st || !st->hGhost || !st->ghostMemDC) return;

    BYTE alpha = st->hintActive ? st->hintAlpha : 255;

    // Ghost velocity from its smoothed (float) position; the streak covers the
    // distance travelled in half the measured frame time (180-degree shutter),
    // so it fades to sharp as the ghost settles.
    HDC source = st->ghostMemDC;
    POINT ptPos{ x, y };
    SIZE  sz{ st->ghostW, st->ghostH };
    if (st->blurMemDC)
    {
        LARGE_INTEGER now{}, freq{};
        QueryPerformanceCounter(&now);
        QueryPerformanceFrequency(&freq);
        float frame = 1.0f / 60.0f;
        if (st->blurHavePrev)
        {
            frame = std::clamp((float)(now.QuadPart - st->blurPrevQpc.QuadPart) / (float)freq.QuadPart, 1.0f / 240.0f, 1.0f / 30.0f);
            const float vx = (st->gx - st->blurPrevX) / frame, vy = (st->gy - st->blurPrevY) / frame;
            st->blurVelX += (vx - st->blurVelX) * 0.6f;
            st->blurVelY += (vy - st->blurVelY) * 0.6f;
        }
        else
        {
            st->blurVelX = st->blurVelY = 0.0f;
        }
        st->blurHavePrev = true;
        st->blurPrevX = st->gx; st->blurPrevY = st->gy;
        st->blurPrevQpc = now;
        float lx = st->blurVelX * frame * 0.5f, ly = st->blurVelY * frame * 0.5f;
        const float maxLength = (float)st->blurPad * 1.8f;
        const float length = std::sqrt(lx * lx + ly * ly);
        if (length > maxLength) { lx *= maxLength / length; ly *= maxLength / length; }
        Ghost_ComposeBlur(st, length < 1.0f ? 0.0f : lx, length < 1.0f ? 0.0f : ly);
        source = st->blurMemDC;
        ptPos = POINT{ x - st->blurPad, y - st->blurPad };
        sz = SIZE{ st->blurW, st->blurH };
    }

    HDC screen = GetDC(nullptr);
    POINT ptSrc{ 0, 0 };

    BLENDFUNCTION bf{};
    bf.BlendOp = AC_SRC_OVER;
    bf.BlendFlags = 0;
    bf.SourceConstantAlpha = alpha;
    bf.AlphaFormat = AC_SRC_ALPHA;

    UpdateLayeredWindow(st->hGhost, screen, &ptPos, &sz, source, &ptSrc, 0, &bf, ULW_ALPHA);
    ReleaseDC(nullptr, screen);

    ShowWindow(st->hGhost, SW_SHOWNOACTIVATE);
}

static LRESULT CALLBACK GhostWndProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

static void Ghost_EnsureCreated(RemapPanelState* st, HINSTANCE hInst, HWND hOwner)
{
    if (!st || st->hGhost) return;

    static bool reg = false;
    if (!reg)
    {
        WNDCLASSW wc{};
        wc.lpfnWndProc = GhostWndProc;
        wc.hInstance = hInst;
        wc.lpszClassName = L"RemapGhostWindow";
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassW(&wc);
        reg = true;
    }

    st->hGhost = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        L"RemapGhostWindow",
        L"",
        WS_POPUP,
        0, 0, 1, 1,
        hOwner, nullptr, hInst, nullptr);

    if (st->hGhost)
        ShowWindow(st->hGhost, SW_HIDE);
}

static bool Ghost_EnsureSurfaceAndResetCache(RemapPanelState* st)
{
    if (!st) return false;
    if (!st->hGhost) return false;

    if (!Ghost_EnsureSurface(st)) return false;

    st->ghostRenderedIconIdx = -1;
    st->ghostRenderedSize = 0;
    st->ghostRenderedStyleVariant = -1;
    return true;
}

static void Ghost_ShowAt(RemapPanelState* st, float x, float y, float size, float padding)
{
    if (!st || !st->hGhost || st->ghostW <= 0 || st->ghostH <= 0) return;
    st->gx = x;
    st->gy = y;

    int xi = static_cast<int>(std::lround(x));
    int yi = static_cast<int>(std::lround(y));
    const int extent = std::clamp(static_cast<int>(std::lround(size)), 1, std::min(st->ghostW, st->ghostH));
    const int dx = (st->ghostW - extent) / 2, dy = (st->ghostH - extent) / 2;
    // The transparent margin must not push the snapped glyph away from the destination.
    xi += dx;
    yi += dy;
    ClampRectToMonitorFromPoint(xi, yi, extent, extent);

    if (!st->ghostMemDC && !Ghost_EnsureSurfaceAndResetCache(st)) return;
    Ghost_RenderPressed(st, size, padding);
    Ghost_UpdateLayered(st, xi - dx, yi - dy);
}

static void Ghost_ShowFullAt(RemapPanelState* st, float x, float y)
{
    Ghost_ShowAt(st, x, y, static_cast<float>(st->ghostW), kDragGlyphPadding);
}

static void Ghost_Hide(RemapPanelState* st)
{
    if (!st || !st->hGhost) return;
    st->blurHavePrev = false; // the next appearance starts sharp
    ShowWindow(st->hGhost, SW_HIDE);
}

// ---------------- Detach thresholds ----------------
static void GetDetachThresholds(HWND hPanel, RemapPanelState* st, int& outShowPx, int& outHidePx)
{
#if defined(HALLJOY_RUST_MAPPING)
    RECT source{};
    if (st && st->dragSrcIconBtn) GetWindowRect(st->dragSrcIconBtn, &source);
    const auto detach = halljoy_remap_detach_v1(WinUtil_GetDpiForWindowCompat(hPanel),
        st ? st->ghostW : 0, std::max(source.right - source.left, source.bottom - source.top));
    outShowPx = detach.show;
    outHidePx = detach.hide;
#else
    static constexpr float kDetachDistanceMul = 1.5f;

    int oldShowBase = std::max(S(hPanel, 28), st ? (st->ghostW / 2) : S(hPanel, 20));
    int oldHideBase = std::max(S(hPanel, 24), st ? (st->ghostW / 2) : S(hPanel, 16));

    int oldShowPx = (int)std::lround((float)oldShowBase * kDetachDistanceMul);
    int oldHidePx = (int)std::lround((float)oldHideBase * kDetachDistanceMul);

    int geomShowPx = 0;
    int geomHidePx = 0;

    if (st && st->dragSrcIconBtn)
    {
        RECT rc{};
        GetWindowRect(st->dragSrcIconBtn, &rc);
        int bw = (rc.right - rc.left);
        int bh = (rc.bottom - rc.top);

        int srcHalf = std::max(bw, bh) / 2;
        int ghostHalf = std::max(1, st->ghostW / 2);

        int overlap = srcHalf + ghostHalf;

        int padHide = S(hPanel, 10);
        int padShow = S(hPanel, 20);

        geomHidePx = overlap + padHide;
        geomShowPx = overlap + padShow;

        geomHidePx = (int)std::lround((float)geomHidePx * kDetachDistanceMul);
        geomShowPx = (int)std::lround((float)geomShowPx * kDetachDistanceMul);
    }

    int showPx = std::max(oldShowPx, geomShowPx);
    int hidePx = std::max(oldHidePx, geomHidePx);

    if (showPx < 1) showPx = 1;
    if (hidePx < 1) hidePx = 1;

    int minGap = S(hPanel, 6);
    if (minGap < 2) minGap = 2;

    if (showPx < hidePx + minGap)
        showPx = hidePx + minGap;

    outShowPx = showPx;
    outHidePx = hidePx;
#endif
}

// ---------------- Post animation constants ----------------
static constexpr DWORD FLY_FLY_MS = 190;
static constexpr DWORD FLY_HOVER_MS = 85;
static constexpr DWORD FLY_REVEAL_BEAT_MS = 18;

static void StopAllPanelAnim_Immediate(HWND hPanel, RemapPanelState* st)
{
    if (!st) return;

    st->dragging = false;
    st->hoverHid = 0;
    st->hoverKeyRectScreen = RECT{};
    st->keyBtns.clear();

    if (GetCapture() == hPanel)
        ReleaseCapture();

    KeyboardUI_SetDragHoverHid(0);

    st->postMode = RemapPostAnimMode::None;
    st->postPhase = 0;
    st->postPhaseStartTick = 0;
    st->postPhaseDurationMs = 0;

    st->shrinkStartMs = 0;
    st->shrinkDurMs = 0;

    st->srcIconScale = 1.0f;
    st->srcIconScaleTarget = 1.0f;

    HWND src = st->dragSrcIconBtn;
    st->dragSrcIconBtn = nullptr;
    st->dragSrcCenterScreen = POINT{};

    if (src) InvalidateRect(src, nullptr, FALSE);
    CustomPageSurface_MarkDirty(hPanel, &st->surface);

    Anim_Stop(st);

    Ghost_Hide(st);
    st->landing.Finish(BindingLandingOwner::Palette);

    if (st->hKeyboardHost)
        InvalidateRect(st->hKeyboardHost, nullptr, FALSE);
}

static void PostAnim_StartShrinkAway(HWND hPanel, RemapPanelState* st)
{
    if (!st) return;

    st->postMode = RemapPostAnimMode::ShrinkAway;
    st->postPhase = 0;

    st->shrinkStartMs = AnimNowMs();
    st->shrinkDurMs = 140;

    // Ensure source icon is visible in this mode
    if (st->dragSrcIconBtn)
    {
        st->srcIconScale = 1.0f;
        st->srcIconScaleTarget = 1.0f;
        InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);
        CustomPageSurface_MarkDirty(hPanel, &st->surface);
    }

    Anim_Start(hPanel, st);
}

static void PostAnim_StartFlyBack(HWND hPanel, RemapPanelState* st)
{
    if (!st) return;

    if (!st->dragSrcIconBtn)
    {
        PostAnim_StartShrinkAway(hPanel, st);
        return;
    }

    RECT rcSrc{};
    GetWindowRect(st->dragSrcIconBtn, &rcSrc);

    int cx = (rcSrc.left + rcSrc.right) / 2;
    int cy = (rcSrc.top + rcSrc.bottom) / 2;

    st->postMode = RemapPostAnimMode::FlyBack;
    st->postPhase = 0;
    st->postPhaseStartTick = AnimNowMs();
    st->postPhaseDurationMs = FLY_FLY_MS;

    st->postX0 = st->gx;
    st->postY0 = st->gy;
    st->postX1 = (float)(cx - st->ghostW / 2);
    st->postY1 = (float)(cy - st->ghostH / 2);

    // Hide panel icon until REVEAL moment (under ghost)
    st->srcIconScale = 0.0f;
    st->srcIconScaleTarget = 0.0f;
    InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);
    CustomPageSurface_MarkDirty(hPanel, &st->surface);

    Anim_Start(hPanel, st);
}

static bool PostAnim_Tick(HWND hPanel, RemapPanelState* st, float elapsed)
{
    if (!st) return true;
    if (st->postMode == RemapPostAnimMode::None) return true;
    if (st->postMode == RemapPostAnimMode::Land) {
        HallJoyRemapDragPose pose{st->gx, st->gy, st->glyphSize, st->glyphPadding};
        if (st->landing.Advance(st->hKeyboardHost, st->ghostW, elapsed, pose)) return true;
        st->glyphSize = pose.size;
        st->glyphPadding = pose.padding;
        Ghost_ShowAt(st, pose.x, pose.y, pose.size, pose.padding);
        return false;
    }

    DWORD now = AnimNowMs();

    if (st->postMode == RemapPostAnimMode::ShrinkAway)
    {
        DWORD dt = now - st->shrinkStartMs;
        DWORD dur = (st->shrinkDurMs > 0) ? st->shrinkDurMs : 1;

        float t = Clamp01((float)dt / (float)dur);
        float e = EaseOutCubic(t);

        float scale = 1.0f - e;
        if (t >= 1.0f - 1e-4f) scale = 0.0f;

        Ghost_ShowAt(st, st->gx, st->gy, st->glyphSize * scale, st->glyphPadding);

        if (t >= 1.0f - 1e-4f)
            return true;

        return false;
    }

    if (st->postMode == RemapPostAnimMode::FlyBack)
    {
        // Phase 0: fly (ghost full, panel hidden)
        if (st->postPhase == 0)
        {
            DWORD dt = now - st->postPhaseStartTick;
            DWORD dur = (st->postPhaseDurationMs > 0) ? st->postPhaseDurationMs : 1;

            float t = Clamp01((float)dt / (float)dur);
            float e = EaseOutCubic(t);

            float x = Lerp(st->postX0, st->postX1, e);
            float y = Lerp(st->postY0, st->postY1, e);

            Ghost_ShowAt(st, x, y, st->glyphSize + (st->ghostW - st->glyphSize) * e,
                st->glyphPadding + (kDragGlyphPadding - st->glyphPadding) * e);

            if (t >= 1.0f - 1e-4f)
            {
                Ghost_ShowFullAt(st, st->postX1, st->postY1);

                st->postPhase = 1;
                st->postPhaseStartTick = now;
                st->postPhaseDurationMs = FLY_HOVER_MS;
            }

            return false;
        }

        // Phase 1: hover (panel still hidden)
        if (st->postPhase == 1)
        {
            Ghost_ShowFullAt(st, st->postX1, st->postY1);

            DWORD dt = now - st->postPhaseStartTick;
            if (dt >= st->postPhaseDurationMs)
            {
                // REVEAL under ghost
                if (st->dragSrcIconBtn)
                {
                    st->srcIconScale = 1.0f;
                    st->srcIconScaleTarget = 1.0f;
                    InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);
                    CustomPageSurface_MarkDirty(hPanel, &st->surface);

                    // best-effort immediate paint for the under-ghost reveal
                    UpdateWindow(st->dragSrcIconBtn);
                }

                st->postPhase = 2;
                st->postPhaseStartTick = now;
                st->postPhaseDurationMs = FLY_REVEAL_BEAT_MS;
            }

            return false;
        }

        // Phase 2: hold a beat, then hide ghost sharply
        if (st->postPhase == 2)
        {
            Ghost_ShowFullAt(st, st->postX1, st->postY1);

            DWORD dt = now - st->postPhaseStartTick;
            if (dt >= st->postPhaseDurationMs)
            {
                Ghost_Hide(st);
                return true;
            }

            return false;
        }

        return true;
    }

    (void)hPanel;
    return true;
}

static void PostAnim_Finish(HWND hPanel, RemapPanelState* st)
{
    if (!st) return;

    Ghost_Hide(st);
    st->landing.Finish(BindingLandingOwner::Palette);

    st->postMode = RemapPostAnimMode::None;
    st->postPhase = 0;
    st->postPhaseStartTick = 0;
    st->postPhaseDurationMs = 0;

    st->shrinkStartMs = 0;
    st->shrinkDurMs = 0;

    if (st->dragSrcIconBtn)
        InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);

    st->srcIconScale = 1.0f;
    st->srcIconScaleTarget = 1.0f;
    st->dragSrcIconBtn = nullptr;
    st->dragSrcCenterScreen = POINT{};
    CustomPageSurface_MarkDirty(hPanel, &st->surface);

    if (!st->dragging)
        Anim_Stop(st);
}

// ---------------- Icon buttons (owner-draw) ----------------
static bool BeginBuffered(HDC outDC, int w, int h, HDC& memDC, HBITMAP& bmp, HGDIOBJ& oldBmp)
{
    memDC = CreateCompatibleDC(outDC);
    if (!memDC) return false;

    bmp = CreateCompatibleBitmap(outDC, w, h);
    if (!bmp) { DeleteDC(memDC); memDC = nullptr; return false; }

    oldBmp = SelectObject(memDC, bmp);
    return true;
}

static void EndBuffered(HDC outDC, int dstX, int dstY, int w, int h, HDC memDC, HBITMAP bmp, HGDIOBJ oldBmp)
{
    BitBlt(outDC, dstX, dstY, w, h, memDC, 0, 0, SRCCOPY);
    SelectObject(memDC, oldBmp);
    DeleteObject(bmp);
    DeleteDC(memDC);
}

static void DrawIconButton(const DRAWITEMSTRUCT* dis, int iconIdx, RemapPanelState* st)
{
    HDC out = dis->hDC;
    RECT rc = dis->rcItem;

    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 2 || h <= 2) return;

    HDC mem = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    if (!BeginBuffered(out, w, h, mem, bmp, oldBmp))
    {
        // Fallback for transient GDI allocation failures during heavy scrolling:
        // render directly so we never show white empty tiles.
        bool pressed = (dis->itemState & ODS_SELECTED) != 0;
        bool srcDragging = (st && st->dragSrcIconBtn && dis->hwndItem == st->dragSrcIconBtn &&
            (st->dragging || st->postMode == RemapPostAnimMode::FlyBack));

        COLORREF tileBg = UiTheme::Color_PanelBg();
        if (st && dis->CtlID >= (UINT)REMAP_ICON_ID_BASE)
        {
            int packIdx = ((int)dis->CtlID - REMAP_ICON_ID_BASE) / REMAP_ICON_ID_PACK_STRIDE;
            bool stronger = (pressed && !srcDragging);
            tileBg = Remap_GetPackTileColor(st, packIdx, stronger);
        }
        HBRUSH bTile = CreateSolidBrush(tileBg);
        FillRect(out, &rc, bTile);
        DeleteObject(bTile);

        float scale = 1.0f;
        if (st && st->dragSrcIconBtn && dis->hwndItem == st->dragSrcIconBtn &&
            (st->dragging || st->postMode == RemapPostAnimMode::FlyBack))
        {
            scale = std::clamp(st->srcIconScale, 0.0f, 1.0f);
        }

        int size = std::min(w, h);
        int styleVariant = 0;
        if (dis->CtlID >= (UINT)REMAP_ICON_ID_BASE)
        {
            int packIdx = ((int)dis->CtlID - REMAP_ICON_ID_BASE) / REMAP_ICON_ID_PACK_STRIDE;
            int totalPacks = st ? st->gamepadPacks : 1;
            styleVariant = Remap_GetIconStyleVariantForPack(packIdx, totalPacks);
        }

        int dstSize = (int)std::lround((float)size * std::clamp(scale, 0.0f, 1.0f));
        if (dstSize <= 1) return;
        dstSize = std::clamp(dstSize, 2, size);

        int x = rc.left + (w - dstSize) / 2;
        int y = rc.top + (h - dstSize) / 2;

        CachedGlyph* cg = Icon_GetOrCreate(iconIdx, size, pressed, 0.135f, styleVariant);
        if (cg && cg->dc)
        {
            BLENDFUNCTION bf{};
            bf.BlendOp = AC_SRC_OVER;
            bf.BlendFlags = 0;
            bf.SourceConstantAlpha = 255;
            bf.AlphaFormat = AC_SRC_ALPHA;
            AlphaBlend(out, x, y, dstSize, dstSize, cg->dc, 0, 0, size, size, bf);
        }
        else
        {
            RECT rcIcon{ x, y, x + dstSize, y + dstSize };
            RemapIcons_DrawGlyphAA(out, rcIcon, iconIdx, pressed, 0.135f, styleVariant);
        }
        return;
    }

    bool pressed = (dis->itemState & ODS_SELECTED) != 0;
    bool srcDragging = (st && st->dragSrcIconBtn && dis->hwndItem == st->dragSrcIconBtn &&
        (st->dragging || st->postMode == RemapPostAnimMode::FlyBack));

    RECT local{ 0,0,w,h };
    COLORREF tileBg = UiTheme::Color_PanelBg();
    if (st && dis->CtlID >= (UINT)REMAP_ICON_ID_BASE)
    {
        int packIdx = ((int)dis->CtlID - REMAP_ICON_ID_BASE) / REMAP_ICON_ID_PACK_STRIDE;
        bool stronger = (pressed && !srcDragging);
        tileBg = Remap_GetPackTileColor(st, packIdx, stronger);
    }
    HBRUSH bTile = CreateSolidBrush(tileBg);
    FillRect(mem, &local, bTile);
    DeleteObject(bTile);

    // scale logic for the source button only
    float scale = 1.0f;
    if (st && st->dragSrcIconBtn && dis->hwndItem == st->dragSrcIconBtn)
    {
        // During dragging: animated detach scale.
        // During FlyBack: scale is controlled by reveal/hide (0 while hidden, 1 on reveal).
        if (st->dragging || st->postMode == RemapPostAnimMode::FlyBack)
            scale = std::clamp(st->srcIconScale, 0.0f, 1.0f);
        else
            scale = 1.0f;
    }

    int size = std::min(w, h);
    int styleVariant = 0;
    if (dis->CtlID >= (UINT)REMAP_ICON_ID_BASE)
    {
        int packIdx = ((int)dis->CtlID - REMAP_ICON_ID_BASE) / REMAP_ICON_ID_PACK_STRIDE;
        int totalPacks = st ? st->gamepadPacks : 1;
        styleVariant = Remap_GetIconStyleVariantForPack(packIdx, totalPacks);
    }

    // scale in [0..1]
    scale = std::clamp(scale, 0.0f, 1.0f);

    // IMPORTANT: keep center fixed. If size becomes too small => draw nothing.
    int dstSize = (int)std::lround((float)size * scale);
    if (dstSize <= 1)
    {
        // nothing: we already filled background above
        EndBuffered(out, rc.left, rc.top, w, h, mem, bmp, oldBmp);
        return;
    }

    // clamp (avoid artifacts, but keep center)
    dstSize = std::clamp(dstSize, 2, size);

    // center in the button tile
    int x = (w - dstSize) / 2;
    int y = (h - dstSize) / 2;

    // draw scaled glyph centered
    CachedGlyph* cg = Icon_GetOrCreate(iconIdx, size, pressed, 0.135f, styleVariant);
    if (cg && cg->dc)
    {
        BLENDFUNCTION bf{};
        bf.BlendOp = AC_SRC_OVER;
        bf.BlendFlags = 0;
        bf.SourceConstantAlpha = 255;
        bf.AlphaFormat = AC_SRC_ALPHA;

        // NOTE: src is full size (size x size), dst is (dstSize x dstSize) at centered x/y
        AlphaBlend(mem, x, y, dstSize, dstSize, cg->dc, 0, 0, size, size, bf);
    }
    else
    {
        RECT rcIcon{ x, y, x + dstSize, y + dstSize };
        RemapIcons_DrawGlyphAA(mem, rcIcon, iconIdx, pressed, 0.135f, styleVariant);
    }

    EndBuffered(out, rc.left, rc.top, w, h, mem, bmp, oldBmp);
}

// ---------------- Key cache / hit tests ----------------
static void BuildKeyCache(RemapPanelState* st)
{
    st->keyBtns.clear();
    if (!st->hKeyboardHost) return;

    for (HWND c = GetWindow(st->hKeyboardHost, GW_CHILD); c; c = GetWindow(c, GW_HWNDNEXT))
    {
        if (!IsWindowVisible(c)) continue;
        uint16_t hid = (uint16_t)GetWindowLongPtrW(c, GWLP_USERDATA);
        if (hid != 0 && KeyboardUI_HasHid(hid))
            st->keyBtns.push_back(c);
    }
}

static int DistSqPointToRect(POINT p, const RECT& r)
{
    int dx = 0;
    if (p.x < r.left) dx = r.left - p.x;
    else if (p.x > r.right) dx = p.x - r.right;

    int dy = 0;
    if (p.y < r.top) dy = r.top - p.y;
    else if (p.y > r.bottom) dy = p.y - r.bottom;

    return dx * dx + dy * dy;
}

static bool FindNearestKey(RemapPanelState* st, POINT ptScreen, int thresholdPx, uint16_t& outHid, RECT& outRc)
{
    outHid = 0;
    outRc = RECT{};

    if (!st || !st->hKeyboardHost) return false;
    if (KeyboardPageMain_UsesHitModel(st->hKeyboardHost))
        return KeyboardPageMain_FindModelKey(st->hKeyboardHost, ptScreen, thresholdPx, true, outHid, outRc);
    if (st->keyBtns.empty()) BuildKeyCache(st);

    int best = INT_MAX;
    HWND bestWnd = nullptr;
    RECT bestRc{};

    for (HWND w : st->keyBtns)
    {
        RECT rc{};
        GetWindowRect(w, &rc);
        int d2 = DistSqPointToRect(ptScreen, rc);
        const auto shape = KeyShape_Get(w);
        const int notchW = shape.x, notchY = shape.y;
        if (notchW) {
            RECT top = rc; top.bottom = top.top + notchY;
            RECT leg = rc; leg.left += notchW;
            d2 = std::min(DistSqPointToRect(ptScreen, top), DistSqPointToRect(ptScreen, leg));
        }
        if (d2 < best)
        {
            best = d2;
            bestWnd = w;
            bestRc = rc;
        }
    }

    const int thr2 = thresholdPx * thresholdPx;
    if (!bestWnd || best > thr2) return false;

    outHid = (uint16_t)GetWindowLongPtrW(bestWnd, GWLP_USERDATA);
    outRc = bestRc;
    return (outHid != 0);
}

static bool TryGetKeyUnderCursor(RemapPanelState* st, POINT ptScreen, uint16_t& outHid, RECT& outRc)
{
    outHid = 0;
    outRc = RECT{};

    if (!st || !st->hKeyboardHost) return false;
    if (KeyboardPageMain_UsesHitModel(st->hKeyboardHost))
        return KeyboardPageMain_FindModelKey(st->hKeyboardHost, ptScreen, -1, true, outHid, outRc);

    HWND w = WindowFromPoint(ptScreen);
    if (!w) return false;

    for (HWND cur = w; cur; cur = GetParent(cur))
    {
        if (GetParent(cur) == st->hKeyboardHost)
        {
            uint16_t hid = (uint16_t)GetWindowLongPtrW(cur, GWLP_USERDATA);
            if (hid != 0 && KeyboardUI_HasHid(hid))
            {
                GetWindowRect(cur, &outRc);
                outHid = hid;
                return true;
            }
            return false;
        }
        if (cur == st->hKeyboardHost) break;
    }
    return false;
}

static uint16_t Remap_TargetAt(HWND panel, RemapPanelState* st, POINT screenPoint, RECT& bounds)
{
    uint16_t hid = 0;
    if (!TryGetKeyUnderCursor(st, screenPoint, hid, bounds))
        FindNearestKey(st, screenPoint, S(panel, 42), hid, bounds);
    return hid;
}

// ---------------- Layout / sizing ----------------
static void Remap_RequestSettingsSave(HWND hWnd)
{
    HWND root = GetAncestor(hWnd, GA_ROOT);
    if (root)
        PostMessageW(root, WM_APP_REQUEST_SAVE, 0, 0);
}

static void Remap_UpdateAddGamepadButtonText(RemapPanelState* st)
{
    if (!st || !st->btnAddGamepad) return;

    wchar_t text[64]{};
    int packs = std::clamp(st->gamepadPacks, 0, REMAP_MAX_GAMEPADS);
    if (packs < REMAP_MAX_GAMEPADS)
        swprintf_s(text, UiText(L"Add Gamepad (%d/%d)"), packs, REMAP_MAX_GAMEPADS);
    else
        swprintf_s(text, UiText(L"Max Gamepads (%d/%d)"), packs, REMAP_MAX_GAMEPADS);

    bool canAdd = (packs < REMAP_MAX_GAMEPADS);
    SetWindowTextW(st->btnAddGamepad, text);
    EnableWindow(st->btnAddGamepad, canAdd);
}

static void DrawAddGamepadButton(const DRAWITEMSTRUCT* dis)
{
    if (!dis) return;

    RECT rc = dis->rcItem;
    HBRUSH bg = CreateSolidBrush(UiTheme::Color_PanelBg());
    FillRect(dis->hDC, &rc, bg);
    DeleteObject(bg);

    bool disabled = (dis->itemState & ODS_DISABLED) != 0;
    bool pushed = (dis->itemState & ODS_SELECTED) != 0;

    COLORREF fill = pushed ? RGB(44, 44, 48) : RGB(30, 30, 33);
    COLORREF border = disabled ? RGB(70, 70, 76) : UiTheme::Color_Border();
    COLORREF text = disabled ? UiTheme::Color_TextMuted() : UiTheme::Color_Text();

    HBRUSH bFill = CreateSolidBrush(fill);
    HPEN pBorder = CreatePen(PS_SOLID, 1, border);
    HGDIOBJ oldPen = SelectObject(dis->hDC, pBorder);
    HGDIOBJ oldBrush = SelectObject(dis->hDC, bFill);

    Rectangle(dis->hDC, rc.left, rc.top, rc.right, rc.bottom);

    SelectObject(dis->hDC, oldBrush);
    SelectObject(dis->hDC, oldPen);
    DeleteObject(bFill);
    DeleteObject(pBorder);

    wchar_t txt[96]{};
    GetWindowTextW(dis->hwndItem, txt, (int)(sizeof(txt) / sizeof(txt[0])));

    SetBkMode(dis->hDC, TRANSPARENT);
    SetTextColor(dis->hDC, text);

    RECT tr = rc;
    DrawTextW(dis->hDC, txt, -1, &tr, DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS);
}

static void DrawDisableGamepadPowerGlyph(HWND scaleWindow, HDC hdc, const RECT& rc, COLORREF glyph)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustRemapHeader && halljoy_remap_power_glyph_draw_v1(hdc, &rc,
            WinUtil_GetDpiForWindowCompat(scaleWindow), glyph)) return;
#endif
    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);

    const int w = rc.right - rc.left;
    const int h = rc.bottom - rc.top;
    const float cx = (float)(rc.left + rc.right) * 0.5f;
    const float cy = (float)(rc.top + rc.bottom) * 0.5f;
    const float radius = std::max(4.0f, std::min((float)w, (float)h) * 0.38f);

    Pen penPower(Gp(glyph, 248), std::max(2.0f, (float)S(scaleWindow, 2)));
    penPower.SetStartCap(LineCapRound);
    penPower.SetEndCap(LineCapRound);
    g.DrawArc(&penPower, cx - radius, cy - radius, radius * 2.0f, radius * 2.0f,
        -48.0f, 276.0f);
    g.DrawLine(&penPower, cx, cy - radius * 1.03f, cx, cy - radius * 0.18f);
}

static void DrawDisableGamepadIconButton(const DRAWITEMSTRUCT* dis, RemapPanelState* st, int packIdx)
{
    if (!dis) return;

    RECT rc = dis->rcItem;
    COLORREF bgC = st ? Remap_GetPackTileColor(st, packIdx, false) : UiTheme::Color_PanelBg();
    HBRUSH bg = CreateSolidBrush(bgC);
    FillRect(dis->hDC, &rc, bg);
    DeleteObject(bg);

    bool disabled = (dis->itemState & ODS_DISABLED) != 0;
    bool pushed = (dis->itemState & ODS_SELECTED) != 0;
    COLORREF glyph = disabled ? UiTheme::Color_TextMuted() : UiTheme::Color_Text();
    if (pushed && !disabled)
        glyph = LerpColor(glyph, UiTheme::Color_Accent(), 0.45f);

    DrawDisableGamepadPowerGlyph(dis->hwndItem, dis->hDC, rc, glyph);
}

static void Remap_CreateIconPackButtons(HWND hWnd, RemapPanelState* st, HINSTANCE hInst, HFONT hFont, int packIdx)
{
    if (!st || packIdx < 0 || packIdx >= REMAP_MAX_GAMEPADS) return;

    int iconsPerPack = std::max(0, RemapIcons_Count());
    if (iconsPerPack <= 0) return;

    if (st->iconsPerPack <= 0)
        st->iconsPerPack = iconsPerPack;

    int startX = S(hWnd, 12);
    int startY = Remap_PadTop(hWnd);
    int packGapY = S(hWnd, 16);
    int headerH = S(hWnd, 22);
    int btnW = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    int btnH = btnW;
    int gapX = S(hWnd, ICON_GAP_X);
    int gapY = S(hWnd, ICON_GAP_Y);
    int rowsPerPack = 2;
    int packStrideY = headerH + rowsPerPack * btnH + (rowsPerPack - 1) * gapY + packGapY;

    HWND lbl = CreateWindowW(L"STATIC", L"",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_CENTERIMAGE,
        startX, startY + packIdx * packStrideY, S(hWnd, 220), headerH,
        hWnd, nullptr, hInst, nullptr);
    SendMessageW(lbl, WM_SETFONT, (WPARAM)hFont, TRUE);

    wchar_t packName[64]{};
    swprintf_s(packName, UiText(L"Gamepad %d"), packIdx + 1);
    SetWindowTextW(lbl, packName);
    st->packLabels.push_back(lbl);

    HWND removeBtn = nullptr;
    if (packIdx >= 0)
    {
        int removeX = startX + S(hWnd, 98);
        removeBtn = CreateWindowW(L"BUTTON", L"",
            WS_CHILD | WS_VISIBLE | BS_OWNERDRAW,
            removeX, startY + packIdx * packStrideY, S(hWnd, 22), S(hWnd, 22),
            hWnd, (HMENU)(INT_PTR)(REMAP_ID_REMOVE_GAMEPAD_BASE + packIdx), hInst, nullptr);
        SendMessageW(removeBtn, WM_SETFONT, (WPARAM)hFont, TRUE);
    }
    st->packRemoveBtns.push_back(removeBtn);

    for (int i = 0; i < iconsPerPack; ++i)
    {
        int row = i / ICON_COLS;
        int col = i % ICON_COLS;

        const RemapIconDef& idef = RemapIcons_Get(i);
        int ctrlId = REMAP_ICON_ID_BASE + packIdx * REMAP_ICON_ID_PACK_STRIDE + i;

        HWND b = CreateWindowW(L"BUTTON", L"",
            WS_CHILD | WS_VISIBLE | BS_OWNERDRAW,
            startX + col * (btnW + gapX),
            startY + packIdx * packStrideY + headerH + row * (btnH + gapY),
            btnW, btnH,
            hWnd, (HMENU)(INT_PTR)ctrlId, hInst, nullptr);

        SendMessageW(b, WM_SETFONT, (WPARAM)hFont, TRUE);
        SetWindowLongPtrW(b, GWLP_USERDATA, (LONG_PTR)i);
        SetWindowSubclass(b, IconSubclassProc, 1, (DWORD_PTR)idef.action);
        st->iconBtns.push_back(b);
    }
}

static void Remap_DestroyPackControls(RemapPanelState* st)
{
    if (!st) return;

    for (HWND h : st->iconBtns)
        if (h && IsWindow(h)) DestroyWindow(h);
    st->iconBtns.clear();

    for (HWND h : st->packLabels)
        if (h && IsWindow(h)) DestroyWindow(h);
    st->packLabels.clear();

    for (HWND h : st->packRemoveBtns)
        if (h && IsWindow(h)) DestroyWindow(h);
    st->packRemoveBtns.clear();
}

static void Remap_RebuildGamepadPacks(HWND hWnd, RemapPanelState* st, HINSTANCE hInst, HFONT hFont, int newCount)
{
    if (!st) return;
    newCount = std::clamp(newCount, 0, REMAP_MAX_GAMEPADS);

    Remap_DestroyPackControls(st);
    st->iconsPerPack = RemapIcons_Count();
    st->gamepadPacks = newCount;

    for (int p = 0; p < st->gamepadPacks; ++p)
        Remap_CreateIconPackButtons(hWnd, st, hInst, hFont, p);
}

static void ApplyRemapSizing(HWND hWnd, RemapPanelState* st);

static void Remap_RebuildGamepadPacksBatched(HWND hWnd, RemapPanelState* st, HINSTANCE hInst, HFONT hFont, int newCount)
{
    if (!st) return;

    HWND hKeyboardHost = st->hKeyboardHost;

    // Only suspend visible windows: resuming redraw adds WS_VISIBLE.
    const bool redrawPage = (GetWindowLongPtrW(hWnd, GWL_STYLE) & WS_VISIBLE) != 0;
    const bool redrawHost = hKeyboardHost && IsWindow(hKeyboardHost) &&
        (GetWindowLongPtrW(hKeyboardHost, GWL_STYLE) & WS_VISIBLE) != 0;
    if (redrawPage) SendMessageW(hWnd, WM_SETREDRAW, FALSE, 0);
    if (redrawHost) SendMessageW(hKeyboardHost, WM_SETREDRAW, FALSE, 0);

    Remap_RebuildGamepadPacks(hWnd, st, hInst, hFont, newCount);
    ApplyRemapSizing(hWnd, st);

    if (redrawPage) SendMessageW(hWnd, WM_SETREDRAW, TRUE, 0);
    if (redrawHost) SendMessageW(hKeyboardHost, WM_SETREDRAW, TRUE, 0);

    RedrawWindow(hWnd, nullptr, nullptr, RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
    if (hKeyboardHost && IsWindow(hKeyboardHost))
        RedrawWindow(hKeyboardHost, nullptr, nullptr, RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
}

static int Remap_ScrollbarWidthPx(HWND hWnd) { return S(hWnd, 12); }
static int Remap_ScrollbarMarginPx(HWND hWnd) { return S(hWnd, 8); }

static int Remap_GetViewportHeight(HWND hWnd)
{
    RECT rc{};
    GetClientRect(hWnd, &rc);
    return std::max(0, (int)(rc.bottom - rc.top));
}

#if defined(HALLJOY_RUST_MAPPING)
static HallJoyRemapHeader Remap_RustHeader(HWND window, int width)
{
    const auto text = Remap_TextRows(window, width);
    const auto rect = [](const RECT& r) -> HallJoyRemapRect { return {r.left, r.top, r.right, r.bottom}; };
    return {rect(text.help), rect(text.addPad), rect(text.addMidi), rect(text.blockKeys),
        text.midiTitle, text.midiPreset, text.midiSettings, text.midiRefresh,
        text.outputLabel, text.notesLabel, text.rangeLabel, text.padTitle};
}

static HallJoyRemapLayout Remap_Layout(HWND window, const RemapPanelState& st, int paintWidth = -1)
{
    RECT client{};
    GetClientRect(window, &client);
#ifdef HALLJOY_DISABLE_MIDI
    const int midiIcons = 0;
    const unsigned midiState = 0;
#else
    const int midiIcons = static_cast<int>(st.midiIcons.size());
    const unsigned midiState = halljoy::midi::Get()->enabled ? 2 : 1;
#endif
    const int width = paintWidth < 0 ? client.right : paintWidth;
    const auto text = Remap_RustHeader(window, width);
    return halljoy_remap_layout(WinUtil_GetDpiForWindowCompat(window), width, client.bottom,
        static_cast<int>(Settings_GetRemapButtonSizePx()), st.gamepadPacks, st.iconsPerPack,
        static_cast<int>(st.iconBtns.size()), midiIcons, midiState, &text);
}

static RECT Remap_LayoutRect(const HallJoyRemapLayout& layout, unsigned item, int index = 0)
{
    const auto rect = halljoy_remap_rect(&layout, item, index);
    return {rect.left, rect.top, rect.right, rect.bottom};
}
#endif

static RECT Remap_BlockKeysLinkRect(HWND window)
{
    return Remap_TextRows(window).blockKeys;
}

static int Remap_RecalcContentHeight(HWND hWnd, RemapPanelState* st)
{
    if (!st) return 0;
#if defined(HALLJOY_RUST_MAPPING)
    st->contentHeight = Remap_Layout(hWnd, *st).content_height;
#else
    int clientH = Remap_GetViewportHeight(hWnd);

    const int startY = Remap_PadTop(hWnd);
    const int packGapY = S(hWnd, 16);
    const int headerH = S(hWnd, 22);
    const int btnW = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int btnH = btnW;
    const int gapY = S(hWnd, ICON_GAP_Y);
    const int rowsPerPack = 2;
    const int packs = std::max(0, st->gamepadPacks);

    const int iconsHeight = headerH + rowsPerPack * btnH + (rowsPerPack - 1) * gapY;
    const int packStrideY = iconsHeight + packGapY;
    int contentBottom = startY + packs * packStrideY;
#ifndef HALLJOY_DISABLE_MIDI
    if (halljoy::midi::Get()->enabled)
        contentBottom += S(hWnd, kMidiPaletteTop + 38) + kMidiPaletteRows * btnH + (kMidiPaletteRows - 1) * gapY;
#endif
    contentBottom = std::max(contentBottom, Remap_PadTop(hWnd));

    st->contentHeight = std::max(contentBottom, clientH);
#endif
    return st->contentHeight;
}

static int Remap_GetMaxScroll(HWND hWnd, RemapPanelState* st)
{
    if (!st) return 0;
    int viewH = Remap_GetViewportHeight(hWnd);
    int contentH = Remap_RecalcContentHeight(hWnd, st);
    return std::max(0, contentH - viewH);
}

static RECT Remap_GetPackRectClient(HWND hWnd, RemapPanelState* st, int packIdx)
{
    RECT rcClient{};
    GetClientRect(hWnd, &rcClient);

    const int yOff = st ? -st->scrollY : 0;
    const int startY = Remap_PadTop(hWnd);
    const int packGapY = S(hWnd, 16);
    const int headerH = S(hWnd, 22);
    const int btnW = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int btnH = btnW;
    const int gapY = S(hWnd, ICON_GAP_Y);
    const int rowsPerPack = 2;
    const int packStrideY = headerH + rowsPerPack * btnH + (rowsPerPack - 1) * gapY + packGapY;

    RECT r{};
    const int topPad = S(hWnd, 2);
    const int gridBottomPad = S(hWnd, 6);
    r.left = S(hWnd, 8);
    // Include the "Gamepad N" header line inside the colored card.
    r.top = yOff + startY + packIdx * packStrideY - topPad;
    r.right = rcClient.right - Remap_ScrollbarWidthPx(hWnd) - Remap_ScrollbarMarginPx(hWnd) * 2;
    r.bottom = yOff + startY + packIdx * packStrideY + headerH + rowsPerPack * btnH + (rowsPerPack - 1) * gapY + gridBottomPad;

    if (r.right <= r.left)
        r.right = r.left + S(hWnd, 320);

    return r;
}

static COLORREF Remap_GetPackTileColor(RemapPanelState* st, int packIdx, bool stronger)
{
    int total = st ? std::max(1, st->gamepadPacks) : 1;
    int styleVariant = Remap_GetIconStyleVariantForPack(packIdx, total);
    COLORREF accent = Remap_GetAccentColorForStyleVariant(styleVariant);
    COLORREF base = UiTheme::Color_PanelBg();
    float t = stronger ? 0.16f : 0.09f;
    return LerpColor(base, accent, t);
}

static void DrawPackBackgrounds(HWND hWnd, HDC hdc, RemapPanelState* st)
{
    if (!st) return;

    RECT rcClient{};
    GetClientRect(hWnd, &rcClient);

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);

    int packs = std::max(1, st->gamepadPacks);
    for (int p = 0; p < packs; ++p)
    {
        RECT rr = Remap_GetPackRectClient(hWnd, st, p);
        if (rr.bottom <= 0 || rr.top >= rcClient.bottom)
            continue;

        int total = std::max(1, st->gamepadPacks);
        int styleVariant = Remap_GetIconStyleVariantForPack(p, total);
        COLORREF accent = Remap_GetAccentColorForStyleVariant(styleVariant);

        COLORREF fill = LerpColor(UiTheme::Color_PanelBg(), accent, 0.10f);
        COLORREF border = LerpColor(UiTheme::Color_Border(), accent, 0.36f);

        RectF rf((REAL)rr.left, (REAL)rr.top, (REAL)(rr.right - rr.left), (REAL)(rr.bottom - rr.top));
        float rad = (float)std::max(4, S(hWnd, 10));

        SolidBrush brFill(Gp(fill, 232));
        Pen penBorder(Gp(border, 165), 1.0f);

        GraphicsPath pth;
        AddRoundRectPath(pth, rf, rad);
        g.FillPath(&brFill, &pth);
        g.DrawPath(&penBorder, &pth);
    }
}

static RECT Remap_GetScrollTrackRect(HWND hWnd)
{
    RECT rc{};
    GetClientRect(hWnd, &rc);
    int w = Remap_ScrollbarWidthPx(hWnd);
    int m = Remap_ScrollbarMarginPx(hWnd);
    int right = (int)rc.right;
    int bottom = (int)rc.bottom;

    RECT tr{};
    int left = std::max(0, right - m - w);
    tr.left = (LONG)left;
    tr.right = (LONG)std::max(left + 1, right - m);
    tr.top = m;
    tr.bottom = (LONG)std::max((int)tr.top + 1, bottom - m);
    return tr;
}

static RECT Remap_GetScrollThumbRect(HWND hWnd, RemapPanelState* st)
{
    RECT tr = Remap_GetScrollTrackRect(hWnd);
    if (!st) return tr;

    int trackH = std::max(1, (int)tr.bottom - (int)tr.top);
    int viewH = std::max(1, Remap_GetViewportHeight(hWnd));
    int maxScroll = Remap_GetMaxScroll(hWnd, st);
    int contentH = std::max(1, st->contentHeight);

    int thumbH = (int)std::lround((double)trackH * (double)viewH / (double)contentH);
    thumbH = std::clamp(thumbH, S(hWnd, 36), trackH);

    int travel = std::max(0, trackH - thumbH);
    int top = tr.top;
    if (travel > 0 && maxScroll > 0)
    {
        double t = (double)std::clamp(st->scrollY, 0, maxScroll) / (double)maxScroll;
        top = tr.top + (int)std::lround(t * (double)travel);
    }

    RECT th{ tr.left, top, tr.right, top + thumbH };
    return th;
}

static void Remap_RequestFullRepaint(HWND hWnd)
{
    RedrawWindow(hWnd, nullptr, nullptr,
        RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN);
}

static void Remap_SetScrollY(HWND hWnd, RemapPanelState* st, int newScrollY)
{
    if (!st) return;

    int maxScroll = Remap_GetMaxScroll(hWnd, st);
    st->scrollMax = maxScroll;

    int target = std::clamp(newScrollY, 0, maxScroll);
    if (target != st->scrollY)
    {
        st->scrollY = target;
        st->surface.scrollY = target;
        InvalidateRect(hWnd, nullptr, FALSE);
        return;
    }

    RECT tr = Remap_GetScrollTrackRect(hWnd);
    InvalidateRect(hWnd, &tr, FALSE);
}

static bool Remap_AddGamepadPack(HWND hWnd, RemapPanelState* st, HINSTANCE hInst, HFONT hFont)
{
    if (!st) return false;
    if (st->gamepadPacks >= REMAP_MAX_GAMEPADS) return false;

#if defined(HALLJOY_RUST_MAPPING)
    const auto change = Remap_CardChange(st->gamepadPacks, -1);
    const int newCount = change.count;
    const int styleForNewPad = change.style;
#else
    int newCount = std::clamp(st->gamepadPacks + 1, 1, REMAP_MAX_GAMEPADS);
    int styleForNewPad = Remap_PickUnusedStyleVariant(st->gamepadPacks);
#endif
    const int newPadIndex = newCount - 1;
    if (st->gamepadPacks > 0) Bindings_SetPadStyleVariant(newPadIndex, styleForNewPad);
    Settings_SetVirtualGamepadCount(newCount);
    Backend_SetVirtualGamepadCount(newCount);
    Settings_SetVirtualGamepadsEnabled(true);
    Backend_SetVirtualGamepadsEnabled(true);

    Remap_RebuildGamepadPacksBatched(hWnd, st, hInst, hFont, newCount);

    Settings_SetVirtualGamepadCount(st->gamepadPacks);
    Backend_SetVirtualGamepadCount(st->gamepadPacks);
    Remap_UpdateAddGamepadButtonText(st);
    Remap_RequestSettingsSave(hWnd);
    return true;
}

#ifndef HALLJOY_DISABLE_MIDI
static int Remap_MidiTop(HWND hWnd, RemapPanelState* st)
{
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int stride = S(hWnd, 22) + 2 * size + S(hWnd, ICON_GAP_Y) + S(hWnd, 16);
    return Remap_PadTop(hWnd) + st->gamepadPacks * stride;
}

#if defined(HALLJOY_RUST_MAPPING)
static unsigned Remap_MidiLayoutItem(int id)
{
    switch (id) {
    case REMAP_ID_REMOVE_MIDI: return HallJoyRemapMidiPower;
    case REMAP_ID_MIDI_PRESET: return HallJoyRemapMidiPreset;
    case REMAP_ID_MIDI_SETTINGS: return HallJoyRemapMidiSettings;
    case REMAP_ID_MIDI_CHANNEL: return HallJoyRemapMidiChannel;
    case REMAP_ID_MIDI_OCTAVE: return HallJoyRemapMidiOctave;
    case REMAP_ID_MIDI_PORT: return HallJoyRemapMidiPort;
    case REMAP_ID_MIDI_REFRESH: return HallJoyRemapMidiRefresh;
    default: return HallJoyRemapNone;
    }
}
#endif

static RECT Remap_MidiRect(HWND hWnd, RemapPanelState* st, int id)
{
#if defined(HALLJOY_RUST_MAPPING)
    return Remap_LayoutRect(Remap_Layout(hWnd, *st), Remap_MidiLayoutItem(id));
#else
    const int top = Remap_MidiTop(hWnd, st);
    if (id == REMAP_ID_REMOVE_MIDI) return RECT{S(hWnd, 122), top, S(hWnd, 144), top + S(hWnd, 22)};
    if (id == REMAP_ID_MIDI_PRESET) return RECT{S(hWnd, 154), top, S(hWnd, 292), top + S(hWnd, 24)};
    if (id == REMAP_ID_MIDI_PORT) return RECT{S(hWnd, 74), top + S(hWnd, 52), S(hWnd, 430), top + S(hWnd, 80)};
    if (id == REMAP_ID_MIDI_REFRESH) return RECT{S(hWnd, 440), top + S(hWnd, 52), S(hWnd, 550), top + S(hWnd, 80)};
    if (id == REMAP_ID_MIDI_CHANNEL) return RECT{S(hWnd, 74), top + S(hWnd, 86), S(hWnd, 204), top + S(hWnd, 114)};
    if (id == REMAP_ID_MIDI_OCTAVE) return RECT{S(hWnd, 266), top + S(hWnd, 86), S(hWnd, 430), top + S(hWnd, 114)};
    if (id == REMAP_ID_MIDI_SETTINGS) return RECT{S(hWnd, 302), top, S(hWnd, 460), top + S(hWnd, 24)};
    return {};
#endif
}

static RECT Remap_MidiIconRect(HWND hWnd, RemapPanelState* st, int local)
{
#if defined(HALLJOY_RUST_MAPPING)
    return Remap_LayoutRect(Remap_Layout(hWnd, *st), HallJoyRemapMidiIcon, local);
#else
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int noteCount = static_cast<int>(st->midiIcons.size()) - 3;
    const bool control = local >= noteCount;
    const int column = control ? local - noteCount : local % ICON_COLS;
    const int row = control ? kMidiPaletteRows - 1 : local / ICON_COLS;
    const int x = S(hWnd, 12) + column * (size + S(hWnd, ICON_GAP_X));
    const int y = Remap_MidiTop(hWnd, st) + S(hWnd, kMidiPaletteTop) + row * (size + S(hWnd, ICON_GAP_Y));
    return RECT{x, y, x + size, y + size};
#endif
}

static HWND Remap_MidiCombo(RemapPanelState* st, int id)
{
    if (id == REMAP_ID_MIDI_CHANNEL) return st->midiChannel;
    if (id == REMAP_ID_MIDI_OCTAVE) return st->midiOctave;
    if (id == REMAP_ID_MIDI_PORT) return st->midiPort;
    return nullptr;
}

static void Remap_CloseMidiCombos(RemapPanelState* st)
{
    if (!st) return;
    for (HWND combo : {st->midiChannel, st->midiOctave, st->midiPort}) {
        if (!combo) continue;
        PremiumCombo::ShowDropDown(combo, false);
        ShowWindow(combo, SW_HIDE);
    }
}

static void Remap_FillMidiPorts(RemapPanelState* st)
{
    PremiumCombo::Clear(st->midiPort);
    PremiumCombo::AddUiString(st->midiPort, L"Monitor only (no output)");
    const auto config = halljoy::midi::Get();
    int selection = 0;
    for (std::size_t i = 0; i < st->midiPorts.size(); ++i) {
        const auto& port = st->midiPorts[i];
        const auto label = port.ambiguous ? UiCompose(L"{0} (ambiguous)", {port.name}) : port.name;
        PremiumCombo::AddString(st->midiPort, label.c_str());
        if (config->port == st->midiPorts[i].name) selection = static_cast<int>(i + 1);
    }
    if (!config->port.empty() && !selection) {
        const auto label = UiCompose(L"{0} (unavailable)", {config->port});
        PremiumCombo::AddString(st->midiPort, label.c_str());
        selection = static_cast<int>(st->midiPorts.size()) + 1;
    }
    PremiumCombo::SetCurSel(st->midiPort, selection, false);
}

static void Remap_RefreshMidiPorts(RemapPanelState* st)
{
    st->midiPorts = MidiOutput_Ports();
    Remap_FillMidiPorts(st);
}

static void Remap_SyncMidi(HWND hWnd, RemapPanelState* st)
{
    const auto config = halljoy::midi::Get();
    const bool rebuild = !st->displayedMidi || config->enabled != st->displayedMidi->enabled ||
        config->paletteOctave != st->displayedMidi->paletteOctave ||
        config->paletteChannel != st->displayedMidi->paletteChannel;
    if (rebuild) {
        for (HWND icon : st->midiIcons) if (icon) DestroyWindow(icon);
        st->midiIcons.clear();
        if (config->enabled) {
            using namespace halljoy::midi;
            auto appendIcon = [&](unsigned address) {
                HWND button = CreateWindowW(L"BUTTON", L"", WS_CHILD | BS_OWNERDRAW, 0, 0, 1, 1,
                    hWnd, (HMENU)(INT_PTR)(REMAP_MIDI_ICON_BASE + st->midiIcons.size()),
                    (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE), nullptr);
                SetWindowLongPtrW(button, GWLP_USERDATA, RemapIcons_Count() + address);
                SetWindowSubclass(button, IconSubclassProc, 1, (DWORD_PTR)BindingAction_Midi(address));
                st->midiIcons.push_back(button);
            };
#if defined(HALLJOY_RUST_MAPPING)
            for (uint32_t index = 0; ; ++index) {
                const auto code = halljoy_midi_palette_code_v1(config->paletteOctave, config->paletteChannel, index);
                if (!code) break;
                appendIcon(code - 1);
            }
#else
            for (int local = 0; local < REMAP_MIDI_ICONS; ++local) {
                const unsigned note = (config->paletteOctave + 1) * 12 + local;
                if (note >= kNoteCount) break;
                appendIcon(config->paletteChannel * kNoteCount + note);
            }
            appendIcon(kShiftBinding - 1);
            appendIcon(kControlBinding - 1);
            appendIcon(SustainBinding(config->paletteChannel) - 1);
#endif
        }
    }
    if (config->enabled && (!st->displayedMidi || !st->displayedMidi->enabled ||
        st->displayedMidi->port != config->port)) Remap_RefreshMidiPorts(st);
    PremiumCombo::SetCurSel(st->midiChannel, config->paletteChannel, false);
    PremiumCombo::SetCurSel(st->midiOctave, config->paletteOctave + 1, false);
    st->displayedMidi = config;
}

static void Remap_FillMidiPalette(RemapPanelState* st)
{
    PremiumCombo::Clear(st->midiChannel);
    PremiumCombo::Clear(st->midiOctave);
    for (int i = 0; i < 16; ++i) {
        const auto text = UiCompose(L"Channel {0}", {std::to_wstring(i + 1)});
        PremiumCombo::AddString(st->midiChannel, text.c_str());
    }
    for (int i = -1; i <= 9; ++i) {
        const auto text = UiCompose(L"{0} and above", {halljoy::midi::NoteName((i + 1) * 12)});
        PremiumCombo::AddString(st->midiOctave, text.c_str());
    }
}

static void Remap_InitMidiCombos(HWND hWnd, RemapPanelState* st)
{
    const auto create = [&](int id) {
        HWND combo = PremiumCombo::Create(hWnd, (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE),
            0, 0, 10, 10, id, WS_CHILD | WS_TABSTOP);
        PremiumCombo::SetFont(combo, (HFONT)GetStockObject(SYSTEM_FONT), false);
        PremiumCombo::SetDropMaxVisible(combo, 10);
        ShowWindow(combo, SW_HIDE);
        return combo;
    };
    st->midiChannel = create(REMAP_ID_MIDI_CHANNEL);
    st->midiOctave = create(REMAP_ID_MIDI_OCTAVE);
    st->midiPort = create(REMAP_ID_MIDI_PORT);
    Remap_FillMidiPalette(st);
    Remap_SyncMidi(hWnd, st);
}

static void Remap_RenderMidi(HWND hWnd, HDC hdc, const RECT& full, RemapPanelState* st
#if defined(HALLJOY_RUST_MAPPING)
    , const HallJoyRemapLayout& layout
#endif
)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (layout.midi_state != 2) return;
    (void)full;
#else
    if (!halljoy::midi::Get()->enabled) return;
#endif
    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
#if defined(HALLJOY_RUST_MAPPING)
    const int size = layout.icon_size;
    const RECT card = Remap_LayoutRect(layout, HallJoyRemapMidiCard);
    const auto controlRect = [&](int id) { return Remap_LayoutRect(layout, Remap_MidiLayoutItem(id)); };
#else
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const auto controlRect = [&](int id) { return Remap_MidiRect(hWnd, st, id); };
    const int top = Remap_MidiTop(hWnd, st);
    RECT card{S(hWnd, 8), top - S(hWnd, 2), full.right - S(hWnd, 22),
        top + S(hWnd, kMidiPaletteTop + 30) + kMidiPaletteRows * size + (kMidiPaletteRows - 1) * S(hWnd, ICON_GAP_Y)};
#endif
    CustomPage_DrawRoundRect(g, card, LerpColor(UiTheme::Color_PanelBg(), RGB(178, 150, 240), 0.10f),
        LerpColor(UiTheme::Color_Border(), RGB(178, 150, 240), 0.36f), (float)S(hWnd, 10), 232);
#if defined(HALLJOY_RUST_MAPPING)
    const RECT title = Remap_LayoutRect(layout, HallJoyRemapMidiTitle);
#else
    RECT title{S(hWnd, 12), top, S(hWnd, 118), top + S(hWnd, 22)};
#endif
    CustomPage_DrawText(hdc, UiText(L"MIDI device"), title, UiTheme::Color_Text(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    RECT power = controlRect(REMAP_ID_REMOVE_MIDI);
    CustomPage_DrawRoundRect(g, power, RGB(52, 44, 62), UiTheme::Color_Border(), (float)S(hWnd, 5));
    DrawDisableGamepadPowerGlyph(hWnd, hdc, power, UiTheme::Color_Text());
    RECT preset = controlRect(REMAP_ID_MIDI_PRESET);
    CustomPage_DrawButton(g, hdc, preset, UiText(L"Piano preset..."),
        st->hotItem == REMAP_ID_MIDI_PRESET, st->pressedItem == REMAP_ID_MIDI_PRESET, true);
#if defined(HALLJOY_RUST_MAPPING)
    const RECT info = Remap_LayoutRect(layout, HallJoyRemapMidiStatus);
#else
    RECT info{S(hWnd, 12), top + S(hWnd, 27), full.right - S(hWnd, 30), top + S(hWnd, 48)};
#endif
    const auto midiStatus = MidiOutput_Status();
    CustomPage_DrawText(hdc, midiStatus.c_str(), info, UiTheme::Color_TextMuted(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
#if defined(HALLJOY_RUST_MAPPING)
    const RECT portLabel = Remap_LayoutRect(layout, HallJoyRemapMidiPortLabel);
#else
    RECT portLabel{S(hWnd, 12), top + S(hWnd, 52), S(hWnd, 72), top + S(hWnd, 80)};
#endif
    CustomPage_DrawText(hdc, UiText(L"Output"), portLabel, UiTheme::Color_Text(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    const RECT refresh = controlRect(REMAP_ID_MIDI_REFRESH);
    CustomPage_DrawButton(g, hdc, refresh, UiText(L"Refresh ports"),
        st->hotItem == REMAP_ID_MIDI_REFRESH, st->pressedItem == REMAP_ID_MIDI_REFRESH, true);
    const RECT settings = controlRect(REMAP_ID_MIDI_SETTINGS);
    CustomPage_DrawButton(g, hdc, settings, UiText(L"Touch settings..."),
        st->hotItem == REMAP_ID_MIDI_SETTINGS, st->pressedItem == REMAP_ID_MIDI_SETTINGS, true);
#if defined(HALLJOY_RUST_MAPPING)
    const RECT channelLabel = Remap_LayoutRect(layout, HallJoyRemapMidiChannelLabel);
#else
    RECT channelLabel{S(hWnd, 12), top + S(hWnd, 86), S(hWnd, 72), top + S(hWnd, 114)};
#endif
    CustomPage_DrawText(hdc, UiText(L"Notes"), channelLabel, UiTheme::Color_Text(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
#if defined(HALLJOY_RUST_MAPPING)
    const RECT octaveLabel = Remap_LayoutRect(layout, HallJoyRemapMidiOctaveLabel);
#else
    RECT octaveLabel{S(hWnd, 214), top + S(hWnd, 86), S(hWnd, 264), top + S(hWnd, 114)};
#endif
    CustomPage_DrawText(hdc, UiText(L"Range"), octaveLabel, UiTheme::Color_Text(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    for (int id : {REMAP_ID_MIDI_CHANNEL, REMAP_ID_MIDI_OCTAVE, REMAP_ID_MIDI_PORT}) {
        RECT rect = controlRect(id);
        PremiumCombo::PaintRetainedFace(Remap_MidiCombo(st, id), hdc, rect, st->hotItem == id);
    }
    for (int local = 0; local < (int)st->midiIcons.size(); ++local) {
#if defined(HALLJOY_RUST_MAPPING)
        const RECT rect = Remap_LayoutRect(layout, HallJoyRemapMidiIcon, local);
#else
        const RECT rect = Remap_MidiIconRect(hWnd, st, local);
#endif
        if (!RectVisible(hdc, &rect)) continue;
        const bool source = st->dragSrcIconBtn == st->midiIcons[local];
        const float scale = source && (st->dragging || st->postMode == RemapPostAnimMode::FlyBack)
            ? std::clamp(st->srcIconScale, 0.0f, 1.0f) : 1.0f;
        const int drawSize = std::clamp((int)std::lround(size * scale), 0, size);
        if (drawSize <= 1) continue;
        const int index = (int)GetWindowLongPtrW(st->midiIcons[local], GWLP_USERDATA);
        CachedGlyph* glyph = Icon_GetOrCreate(index, size, false, 0.135f, 0);
        if (glyph && glyph->dc) {
            BLENDFUNCTION blend{ AC_SRC_OVER, 0, 255, AC_SRC_ALPHA };
            AlphaBlend(hdc, rect.left + (size - drawSize) / 2, rect.top + (size - drawSize) / 2,
                drawSize, drawSize, glyph->dc, 0, 0, size, size, blend);
        }
    }
#if defined(HALLJOY_RUST_MAPPING)
    const RECT footer = Remap_LayoutRect(layout, HallJoyRemapMidiFooter);
#else
    RECT footer{S(hWnd, 12), card.bottom - S(hWnd, 25), full.right - S(hWnd, 30), card.bottom - S(hWnd, 3)};
#endif
    const int control = st->hotItem - REMAP_MIDI_ICON_BASE - static_cast<int>(st->midiIcons.size()) + 3;
    const wchar_t* hint = UiText(L"Drag MIDI actions onto the keyboard.");
    if (control == 0) hint = UiText(L"Shift layer: black keys");
    if (control == 1) hint = UiText(L"Ctrl layer: low and high notes");
    if (control == 2) hint = UiText(L"Sustain pedal (CC64)");
    CustomPage_DrawText(hdc, hint, footer, UiTheme::Color_TextMuted(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

#endif
static void ApplyRemapSizing(HWND hWnd, RemapPanelState* st)
{
    if (!st) return;

    st->ghostW = S(hWnd, (int)Settings_GetDragIconSizePx());
    st->ghostH = S(hWnd, (int)Settings_GetDragIconSizePx());

    if (st->hGhost)
        Ghost_EnsureSurfaceAndResetCache(st);

    const int savedPacks = Settings_GetVirtualGamepadsEnabled() ?
        std::clamp(Settings_GetVirtualGamepadCount(), 1, REMAP_MAX_GAMEPADS) : 0;
    if (st->gamepadPacks != savedPacks)
        Remap_RebuildGamepadPacks(hWnd, st, (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE),
            (HFONT)GetStockObject(SYSTEM_FONT), savedPacks);
#ifndef HALLJOY_DISABLE_MIDI
    Remap_CloseMidiCombos(st);
    Remap_SyncMidi(hWnd, st);
#endif
    Remap_UpdateAddGamepadButtonText(st);
    HWND retainedOnly[] = { st->txtHelp, st->btnAddGamepad };
    for (HWND child : retainedOnly)
        if (child) ShowWindow(child, SW_HIDE);
    for (HWND child : st->packLabels) if (child) ShowWindow(child, SW_HIDE);
    for (HWND child : st->packRemoveBtns) if (child) ShowWindow(child, SW_HIDE);
    for (HWND child : st->iconBtns) if (child) ShowWindow(child, SW_HIDE);

    st->scrollMax = Remap_GetMaxScroll(hWnd, st);
    st->scrollY = std::clamp(st->scrollY, 0, st->scrollMax);
    CustomPageSurface_SetState(&st->surface, st->scrollY, st->contentHeight);
    CustomPageSurface_SetContentHeight(hWnd, &st->surface, st->contentHeight);
    st->scrollY = st->surface.scrollY;
    CustomPageSurface_MarkDirty(hWnd, &st->surface);
}

// ---------------- Drag tick (while dragging only) ----------------
static void DragTick(HWND hPanel, RemapPanelState* st, float dt)
{
    if (!st || !st->dragging) return;
    if (st->dragProfileRevision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))
    {
        StopAllPanelAnim_Immediate(hPanel, st);
        return;
    }

    POINT pt{};
    GetCursorPos(&pt);

    // source icon detach/attach
    if (st->dragSrcIconBtn)
    {
        int showPx = 0, hidePx = 0;
        GetDetachThresholds(hPanel, st, showPx, hidePx);

        float dx = (float)(pt.x - st->dragSrcCenterScreen.x);
        float dy = (float)(pt.y - st->dragSrcCenterScreen.y);
        float dist = std::sqrt(dx * dx + dy * dy);

#if defined(HALLJOY_RUST_MAPPING)
        const auto oldScale = st->srcIconScale;
        const auto next = halljoy_remap_source_v1({showPx, hidePx}, dist,
            {oldScale, st->srcIconScaleTarget}, dt);
        st->srcIconScale = next.value;
        st->srcIconScaleTarget = next.target;
#else
        float target = st->srcIconScaleTarget;

        if (target < 0.5f)
            target = (dist >= (float)showPx) ? 1.0f : 0.0f;
        else
            target = (dist <= (float)hidePx) ? 0.0f : 1.0f;

        st->srcIconScaleTarget = target;

        const float lambda = 22.0f;
        float a = 1.0f - std::exp(-lambda * dt);

        float oldScale = st->srcIconScale;
        st->srcIconScale = std::clamp(oldScale + (target - oldScale) * a, 0.0f, 1.0f);
#endif

        if (std::fabs(st->srcIconScale - oldScale) >= 0.004f)
        {
            InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);
            CustomPageSurface_MarkDirty(hPanel, &st->surface);
        }
    }

    RECT rcKey{};
    const uint16_t hid = Remap_TargetAt(hPanel, st, pt, rcKey);

    if (hid != 0)
    {
        st->hoverHid = hid;
        st->hoverKeyRectScreen = rcKey;
    }
    else
    {
        st->hoverHid = 0;
        st->hoverKeyRectScreen = RECT{};
    }

    KeyboardUI_SetDragHoverHid(st->hoverHid);

    const bool snapped = st->destination.Update(st->hKeyboardHost, 0, hid, rcKey,
        st->dragPadIndex, st->dragAction, false, (GetKeyState(VK_SHIFT) & 0x8000) != 0 ||
            (BindingAction_IsAnalog(st->dragAction) && (GetKeyState(VK_CONTROL) & 0x8000) != 0));
    const RECT& slot = st->destination.icon;
    const auto target = halljoy_remap_drag_target(snapped ? slot.left : pt.x, snapped ? slot.top : pt.y,
        snapped ? slot.right - slot.left : 0, st->ghostW, st->ghostH);
    const auto pose = halljoy_remap_step_drag(
        {st->gx, st->gy, st->glyphSize, st->glyphPadding}, target, dt, snapped);
    st->glyphSize = pose.size;
    st->glyphPadding = pose.padding;
    Ghost_ShowAt(st, pose.x, pose.y, pose.size, pose.padding);
}

// ---------------- Frame tick (one per display refresh) ----------------
static void PanelAnimTick(HWND hPanel, RemapPanelState* st)
{
    if (!st) return;

    // dt between the refreshes that produced the frames: evenly spaced even
    // when the UI thread handles a frame message a little late.
    double now = st->anim.pacer.FrameTime();
    if (now <= 0.0) now = halljoy::display_pacer::NowSeconds();
    float dt = 0.016f;
    if (st->lastFrameTime > 0.0)
        dt = std::clamp((float)(now - st->lastFrameTime), 0.001f, 0.050f);
    st->lastFrameTime = now;

    if (st->dragging)
    {
        DragTick(hPanel, st, dt);
        st->anim.pacer.SetMonitor(Anim_GhostMonitor(st));
        return;
    }

    if (st->postMode != RemapPostAnimMode::None)
    {
        bool done = PostAnim_Tick(hPanel, st, dt);
        if (done)
            PostAnim_Finish(hPanel, st);
        else
            st->anim.pacer.SetMonitor(Anim_GhostMonitor(st));
        return;
    }

    Anim_Stop(st);
}

// ---------------- Panel background ----------------
static void DrawRemapScrollbar(HWND hWnd, HDC hdc, RemapPanelState* st)
{
    if (!st) return;
    int maxScroll = Remap_GetMaxScroll(hWnd, st);
    if (maxScroll <= 0) return;

    RECT trR = Remap_GetScrollTrackRect(hWnd);
    RECT thR = Remap_GetScrollThumbRect(hWnd, st);

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);

    RectF tr((REAL)trR.left, (REAL)trR.top, (REAL)(trR.right - trR.left), (REAL)(trR.bottom - trR.top));
    RectF th((REAL)thR.left, (REAL)thR.top, (REAL)(thR.right - thR.left), (REAL)(thR.bottom - thR.top));

    float rTrack = std::max(2.0f, tr.Width * 0.5f);
    float rThumb = std::max(2.0f, th.Width * 0.5f);

    {
        SolidBrush bg(Gp(RGB(44, 44, 48), 180));
        GraphicsPath p;
        AddRoundRectPath(p, tr, rTrack);
        g.FillPath(&bg, &p);
    }

    {
        Color thumbC = st->scroll.draggingThumb ? Gp(UiTheme::Color_Accent(), 240) : Gp(UiTheme::Color_Accent(), 205);
        SolidBrush br(thumbC);
        GraphicsPath p;
        AddRoundRectPath(p, th, rThumb);
        g.FillPath(&br, &p);
    }
}

static RECT Remap_IconRectContent(HWND hWnd, RemapPanelState* st, int flatIndex)
{
#if defined(HALLJOY_RUST_MAPPING)
    return Remap_LayoutRect(Remap_Layout(hWnd, *st), HallJoyRemapPadIcon, flatIndex);
#else
    const int perPack = std::max(1, st ? st->iconsPerPack : RemapIcons_Count());
    const int pack = std::max(0, flatIndex / perPack);
    const int local = std::max(0, flatIndex % perPack);
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int headerH = S(hWnd, 22);
    const int stride = headerH + 2 * size + S(hWnd, ICON_GAP_Y) + S(hWnd, 16);
    const int x = S(hWnd, 12) + (local % ICON_COLS) * (size + S(hWnd, ICON_GAP_X));
    const int y = Remap_PadTop(hWnd) + pack * stride + headerH +
        (local / ICON_COLS) * (size + S(hWnd, ICON_GAP_Y));
    return RECT{ x, y, x + size, y + size };
#endif
}

static RECT Remap_RemoveRectContent(HWND hWnd, RemapPanelState*, int pack)
{
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int stride = S(hWnd, 22) + 2 * size + S(hWnd, ICON_GAP_Y) + S(hWnd, 16);
    const int y = Remap_PadTop(hWnd) + pack * stride;
    return RECT{ S(hWnd, 80), y, S(hWnd, 102), y + S(hWnd, 22) };
}

static void Remap_RenderCacheContent(HWND hWnd, HDC hdc, const RECT& full, void* user)
{
    auto* st = (RemapPanelState*)user;
    if (!st) return;
    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);

#if defined(HALLJOY_RUST_MAPPING)
    const auto layout = Remap_Layout(hWnd, *st, full.right);
    const RECT help = Remap_LayoutRect(layout, HallJoyRemapHelp);
    const RECT add = Remap_LayoutRect(layout, HallJoyRemapAddPad);
    const RECT blockLink = Remap_LayoutRect(layout, HallJoyRemapBlockKeys);
#else
    const auto textRows = Remap_TextRows(hWnd, full.right);
    const RECT help = textRows.help;
    const RECT add = textRows.addPad;
    const RECT blockLink = textRows.blockKeys;
#endif
    CustomPage_DrawText(hdc,
        RemapHelp(),
        help, UiTheme::Color_Text(), DT_LEFT | DT_TOP | DT_WORDBREAK);

    wchar_t addText[64]{};
    if (st->gamepadPacks < REMAP_MAX_GAMEPADS)
        swprintf_s(addText, UiText(L"Add Gamepad (%d/%d)"), st->gamepadPacks, REMAP_MAX_GAMEPADS);
    else
        swprintf_s(addText, UiText(L"Max Gamepads (%d/%d)"), st->gamepadPacks, REMAP_MAX_GAMEPADS);
    CustomPage_DrawButton(g, hdc, add, addText, st->hotItem == REMAP_ID_ADD_GAMEPAD,
        st->pressedItem == REMAP_ID_ADD_GAMEPAD, st->gamepadPacks < REMAP_MAX_GAMEPADS);
    CustomPage_DrawText(hdc, UiText(L"Block Bound Keys"), blockLink,
        st->hotItem == REMAP_ID_BLOCK_KEYS_LINK ? UiTheme::Color_Text() : UiTheme::Color_Accent(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

#ifndef HALLJOY_DISABLE_MIDI
#if defined(HALLJOY_RUST_MAPPING)
    const RECT addMidi = Remap_LayoutRect(layout, HallJoyRemapAddMidi);
    const bool hasMidi = layout.midi_state == 2;
#else
    const RECT addMidi = textRows.addMidi;
    const bool hasMidi = halljoy::midi::Get()->enabled;
#endif
    CustomPage_DrawButton(g, hdc, addMidi, hasMidi ? UiText(L"MIDI Device (1/1)") : UiText(L"Add MIDI Device"),
        st->hotItem == REMAP_ID_ADD_MIDI, st->pressedItem == REMAP_ID_ADD_MIDI, !hasMidi);
#if defined(HALLJOY_RUST_MAPPING)
    Remap_RenderMidi(hWnd, hdc, full, st, layout);
#else
    Remap_RenderMidi(hWnd, hdc, full, st);
#endif
#endif

    const int perPack = std::max(1, st->iconsPerPack);
#if defined(HALLJOY_RUST_MAPPING)
    const int size = layout.icon_size;
#else
    const int size = S(hWnd, (int)Settings_GetRemapButtonSizePx());
    const int headerH = S(hWnd, 22);
    const int stride = headerH + 2 * size + S(hWnd, ICON_GAP_Y) + S(hWnd, 16);
#endif
    for (int pack = 0; pack < st->gamepadPacks; ++pack)
    {
#if defined(HALLJOY_RUST_MAPPING)
        const RECT card = Remap_LayoutRect(layout, HallJoyRemapPadCard, pack);
        const RECT titleRc = Remap_LayoutRect(layout, HallJoyRemapPadTitle, pack);
        const RECT remove = Remap_LayoutRect(layout, HallJoyRemapPadPower, pack);
#else
        const int packTop = Remap_PadTop(hWnd) + pack * stride;
        const RECT card{ S(hWnd, 8), packTop - S(hWnd, 2),
            full.right - S(hWnd, 22), packTop + headerH + 2 * size + S(hWnd, ICON_GAP_Y) + S(hWnd, 6) };
        const RECT titleRc{ S(hWnd, 12), packTop, S(hWnd, 78), packTop + headerH };
        const RECT remove = Remap_RemoveRectContent(hWnd, st, pack);
#endif
        const int style = Remap_GetIconStyleVariantForPack(pack, st->gamepadPacks);
        const COLORREF accent = Remap_GetAccentColorForStyleVariant(style);
        CustomPage_DrawRoundRect(g, card,
            LerpColor(UiTheme::Color_PanelBg(), accent, 0.10f),
            LerpColor(UiTheme::Color_Border(), accent, 0.36f), (float)S(hWnd, 10), 232);

        wchar_t title[64]{};
        swprintf_s(title, UiText(L"Gamepad %d"), pack + 1);
        CustomPage_DrawText(hdc, title, titleRc, UiTheme::Color_Text(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        const COLORREF tileColor = Remap_GetPackTileColor(st, pack, false);
        CustomPage_DrawRoundRect(g, remove, tileColor, UiTheme::Color_Border(), (float)S(hWnd, 5));
        DrawDisableGamepadPowerGlyph(hWnd, hdc, remove, UiTheme::Color_Text());

        HBRUSH tile = CreateSolidBrush(tileColor);
        for (int local = 0; local < perPack; ++local)
        {
            const int flat = pack * perPack + local;
#if defined(HALLJOY_RUST_MAPPING)
            const RECT iconRc = Remap_LayoutRect(layout, HallJoyRemapPadIcon, flat);
#else
            const RECT iconRc = Remap_IconRectContent(hWnd, st, flat);
#endif
            if (!RectVisible(hdc, &iconRc)) continue;
            const bool source = flat < (int)st->iconBtns.size() &&
                st->dragSrcIconBtn == st->iconBtns[(size_t)flat];
            const float scale = source && (st->dragging || st->postMode == RemapPostAnimMode::FlyBack)
                ? std::clamp(st->srcIconScale, 0.0f, 1.0f) : 1.0f;
            if (tile) FillRect(hdc, &iconRc, tile);
            const int drawSize = std::clamp((int)std::lround(size * scale), 0, size);
            if (drawSize > 1)
            {
                CachedGlyph* glyph = Icon_GetOrCreate(local, size, false, 0.135f, style);
                const int dx = iconRc.left + (size - drawSize) / 2;
                const int dy = iconRc.top + (size - drawSize) / 2;
                if (glyph && glyph->dc)
                {
                    BLENDFUNCTION blend{ AC_SRC_OVER, 0, 255, AC_SRC_ALPHA };
                    AlphaBlend(hdc, dx, dy, drawSize, drawSize,
                        glyph->dc, 0, 0, size, size, blend);
                }
            }
        }
        if (tile) DeleteObject(tile);
    }
}

#if defined(HALLJOY_RUST_MAPPING)
static int Remap_Win32HitId(HallJoyRemapHit hit)
{
    switch (hit.item) {
    case HallJoyRemapBlockKeys: return REMAP_ID_BLOCK_KEYS_LINK;
    case HallJoyRemapAddPad: return REMAP_ID_ADD_GAMEPAD;
    case HallJoyRemapPadPower: return REMAP_ID_REMOVE_GAMEPAD_BASE + hit.index;
    case HallJoyRemapPadIcon: return REMAP_ICON_ID_BASE + hit.index;
#ifndef HALLJOY_DISABLE_MIDI
    case HallJoyRemapAddMidi: return REMAP_ID_ADD_MIDI;
    case HallJoyRemapMidiPower: return REMAP_ID_REMOVE_MIDI;
    case HallJoyRemapMidiPreset: return REMAP_ID_MIDI_PRESET;
    case HallJoyRemapMidiSettings: return REMAP_ID_MIDI_SETTINGS;
    case HallJoyRemapMidiChannel: return REMAP_ID_MIDI_CHANNEL;
    case HallJoyRemapMidiOctave: return REMAP_ID_MIDI_OCTAVE;
    case HallJoyRemapMidiPort: return REMAP_ID_MIDI_PORT;
    case HallJoyRemapMidiRefresh: return REMAP_ID_MIDI_REFRESH;
    case HallJoyRemapMidiIcon: return REMAP_MIDI_ICON_BASE + hit.index;
#endif
    default: return 0;
    }
}
#endif

static int Remap_HitTestContent(HWND hWnd, RemapPanelState* st, POINT clientPoint)
{
    if (!st) return 0;
    POINT pt = CustomPageSurface_ClientToContent(&st->surface, clientPoint);
#if defined(HALLJOY_RUST_MAPPING)
    const auto layout = Remap_Layout(hWnd, *st);
    return Remap_Win32HitId(halljoy_remap_hit(&layout, pt.x, pt.y));
#else
    const RECT blockLink = Remap_BlockKeysLinkRect(hWnd);
    if (PtInRect(&blockLink, pt)) return REMAP_ID_BLOCK_KEYS_LINK;
    const auto textRows = Remap_TextRows(hWnd);
    RECT add = textRows.addPad;
    if (PtInRect(&add, pt) && st->gamepadPacks < REMAP_MAX_GAMEPADS)
        return REMAP_ID_ADD_GAMEPAD;
#ifndef HALLJOY_DISABLE_MIDI
    RECT addMidi = textRows.addMidi;
    if (PtInRect(&addMidi, pt) && !halljoy::midi::Get()->enabled) return REMAP_ID_ADD_MIDI;
    if (halljoy::midi::Get()->enabled) {
        for (int id : {REMAP_ID_REMOVE_MIDI, REMAP_ID_MIDI_PRESET, REMAP_ID_MIDI_SETTINGS, REMAP_ID_MIDI_CHANNEL, REMAP_ID_MIDI_OCTAVE, REMAP_ID_MIDI_PORT, REMAP_ID_MIDI_REFRESH}) {
            RECT rect = Remap_MidiRect(hWnd, st, id);
            if (PtInRect(&rect, pt)) return id;
        }
        for (int local = 0; local < (int)st->midiIcons.size(); ++local) {
            RECT rect = Remap_MidiIconRect(hWnd, st, local);
            if (PtInRect(&rect, pt)) return REMAP_MIDI_ICON_BASE + local;
        }
    }
#endif
    for (int pack = 0; pack < st->gamepadPacks; ++pack)
    {
        RECT remove = Remap_RemoveRectContent(hWnd, st, pack);
        if (PtInRect(&remove, pt)) return REMAP_ID_REMOVE_GAMEPAD_BASE + pack;
    }
    for (int flat = 0; flat < (int)st->iconBtns.size(); ++flat)
    {
        RECT icon = Remap_IconRectContent(hWnd, st, flat);
        if (PtInRect(&icon, pt)) return REMAP_ICON_ID_BASE + flat;
    }
    return 0;
#endif
}

static bool Remap_IsRetainedIconHit(const RemapPanelState* st, int hit)
{
    if (!st) return false;
    const int flatIndex = hit - REMAP_ICON_ID_BASE;
    return flatIndex >= 0 && flatIndex < (int)st->iconBtns.size();
}

static bool Remap_BeginRetainedIconDrag(HWND hWnd, RemapPanelState* st, int flatIndex)
{
    if (!st || flatIndex < 0 || flatIndex >= (int)st->iconBtns.size()) return false;
    HWND controller = st->iconBtns[(size_t)flatIndex];
    if (!controller) return false;
    RECT view = CustomPageSurface_ContentToClient(&st->surface,
        Remap_IconRectContent(hWnd, st, flatIndex));
    SetWindowPos(controller, nullptr, view.left, view.top,
        std::max(1L, view.right - view.left), std::max(1L, view.bottom - view.top),
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
    SendMessageW(controller, WM_LBUTTONDOWN, MK_LBUTTON, 0);
    CustomPageSurface_MarkDirty(hWnd, &st->surface);
    return true;
}

#ifndef HALLJOY_DISABLE_MIDI
static bool Remap_BeginMidiDrag(HWND hWnd, RemapPanelState* st, int local)
{
    if (!st || local < 0 || local >= (int)st->midiIcons.size()) return false;
    HWND controller = st->midiIcons[local];
    RECT view = CustomPageSurface_ContentToClient(&st->surface, Remap_MidiIconRect(hWnd, st, local));
    SetWindowPos(controller, nullptr, view.left, view.top,
        std::max(1L, view.right - view.left), std::max(1L, view.bottom - view.top),
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
    SendMessageW(controller, WM_LBUTTONDOWN, MK_LBUTTON, 0);
    CustomPageSurface_MarkDirty(hWnd, &st->surface);
    return true;
}

static void Remap_OpenMidiCombo(HWND hWnd, RemapPanelState* st, int id)
{
    HWND combo = Remap_MidiCombo(st, id);
    if (!combo) return;
    Remap_CloseMidiCombos(st);
    RECT view = CustomPageSurface_ContentToClient(&st->surface, Remap_MidiRect(hWnd, st, id));
    SetWindowPos(combo, HWND_TOP, view.left, view.top, view.right - view.left, view.bottom - view.top,
        SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetFocus(combo);
    PremiumCombo::ShowDropDown(combo, true);
}

#endif
static void PaintPanelBg(HWND hWnd, UINT msg, WPARAM wParam, RemapPanelState* st)
{
    if (st)
    {
        st->surface.scrollY = st->scrollY;
        st->surface.contentHeight = st->contentHeight;
    }
    CustomPageSurface_Paint(hWnd, msg, wParam, st ? &st->surface : nullptr,
        Remap_RenderCacheContent, st, st && st->scroll.draggingThumb);
}

// ---------------- Apply binding helpers ----------------
// Every key of the previous analog binding needs repainting on replacement.
static AxisKeys GetOldHidsForAction(int padIndex, BindAction act)
{
    AxisKeys out{};
    const auto side = [&](Axis a, bool minus) {
        const AxisBinding b = Bindings_GetAxisForPad(padIndex, a);
        out = minus ? b.minusHids : b.plusHids;
    };
    switch (act)
    {
    case BindAction::Axis_LX_Minus: side(Axis::LX, true); break;
    case BindAction::Axis_LX_Plus:  side(Axis::LX, false); break;
    case BindAction::Axis_LY_Minus: side(Axis::LY, true); break;
    case BindAction::Axis_LY_Plus:  side(Axis::LY, false); break;
    case BindAction::Axis_RX_Minus: side(Axis::RX, true); break;
    case BindAction::Axis_RX_Plus:  side(Axis::RX, false); break;
    case BindAction::Axis_RY_Minus: side(Axis::RY, true); break;
    case BindAction::Axis_RY_Plus:  side(Axis::RY, false); break;
    case BindAction::Trigger_LT:    out = Bindings_GetTriggerKeysForPad(padIndex, Trigger::LT); break;
    case BindAction::Trigger_RT:    out = Bindings_GetTriggerKeysForPad(padIndex, Trigger::RT); break;
    default: break;
    }
    return out;
}

static void ApplyBindingNow(HWND hWnd, RemapPanelState* st, uint16_t newHid, bool appendToExistingHid = false, bool compound = false)
{
    if (!st || newHid == 0) return;
    if (st->dragProfileRevision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))
    {
        StopAllPanelAnim_Immediate(hWnd, st);
        return;
    }

    BindAction act = st->dragAction;
    const auto oldHids = GetOldHidsForAction(st->dragPadIndex, act);

#if defined(HALLJOY_RUST_MAPPING)
    if (!BindingActions_CommitDrop(st->dragPadIndex, act, 0, newHid, compound, appendToExistingHid || compound)) {
        StopAllPanelAnim_Immediate(hWnd, st);
        return;
    }
#else
    if (appendToExistingHid || compound)
        BindingActions_AppendForPad(st->dragPadIndex, act, newHid, compound);
    else
        BindingActions_ApplyForPad(st->dragPadIndex, act, newHid);
#endif
    const HallJoyRemapDragPose released{st->gx, st->gy, st->glyphSize, st->glyphPadding};
    const bool landing = st->hGhost && st->ghostBits &&
        st->landing.Start(BindingLandingOwner::Palette, st->hKeyboardHost, newHid, st->dragPadIndex,
            act, released, st->ghostW);
    for (const uint16_t oldHid : oldHids)
        InvalidateHidKey(oldHid);
    InvalidateHidKey(newHid);
    if (st->hKeyboardHost) InvalidateRect(st->hKeyboardHost, nullptr, FALSE);

    st->dragging = false;
    if (GetCapture() == hWnd)
        ReleaseCapture();

    KeyboardUI_SetDragHoverHid(0);
    st->hoverHid = 0;
    st->hoverKeyRectScreen = RECT{};
    st->keyBtns.clear();

    if (st->dragSrcIconBtn)
    {
        st->srcIconScale = 1.0f;
        st->srcIconScaleTarget = 1.0f;
        InvalidateRect(st->dragSrcIconBtn, nullptr, FALSE);
    }
    st->dragSrcIconBtn = nullptr;
    st->dragSrcCenterScreen = POINT{};

    st->postMode = landing ? RemapPostAnimMode::Land : RemapPostAnimMode::None;
    st->postPhase = 0;
    st->postPhaseStartTick = 0;
    st->postPhaseDurationMs = 0;
    st->shrinkStartMs = 0;
    st->shrinkDurMs = 0;

    if (landing) {
        st->lastFrameTime = halljoy::display_pacer::NowSeconds();
        if (!st->anim.pacer.Running()) Anim_Start(hWnd, st);
    } else {
        Anim_Stop(st);
        Ghost_Hide(st);
    }
    CustomPageSurface_MarkDirty(hWnd, &st->surface);
    KeyboardUI_QueueBindingSave(hWnd);
}

// ---------------- Icon subclass (start drag) ----------------
static bool Remap_HasAnyBindings()
{
#ifndef HALLJOY_DISABLE_MIDI
    const auto midi = halljoy::midi::Get();
    if (midi->enabled) for (const auto key : midi->keys) if (key) return true;
#endif
    // Query storage, not the visible layout: hidden keys and inactive pads count.
    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
    {
        for (int axis = 0; axis <= (int)Axis::RY; ++axis)
        {
            const auto binding = Bindings_GetAxisForPad(pad, (Axis)axis);
            if (binding.minusHids[0] || binding.plusHids[0]) return true;
        }
        for (int trigger = 0; trigger <= (int)Trigger::RT; ++trigger)
            if (Bindings_GetTriggerForPad(pad, (Trigger)trigger)) return true;
        for (int button = 0; button <= (int)GameButton::DpadRight; ++button)
            if (Bindings_GetButtonForPad(pad, (GameButton)button)) return true;
    }
    return false;
}

static void Remap_StopBindingHint(HWND panel, RemapPanelState* st)
{
    if (!st || !st->hintActive) return;
    st->hintActive = false;
    st->hintKey = nullptr;
    // The hint yields to a drag or post-animation, which keep the frames.
    if (!st->dragging && st->postMode == RemapPostAnimMode::None)
        Anim_Stop(st);
    Ghost_Hide(st);
}

static void Remap_TickBindingHint(HWND panel, RemapPanelState* st)
{
    if (!st || !st->hintActive) return;
    RECT keyRect{}, panelRect{};
    GetWindowRect(panel, &panelRect);
    if (!KeyboardPageMain_GetModelKeyBounds(st->hKeyboardHost, 0x1A, keyRect))
        GetWindowRect(st->hintKey, &keyRect);
    const ULONGLONG elapsed = (ULONGLONG)AnimNowMs() - st->hintStarted;
    const auto frame = halljoy::remap_hint::FrameAt(elapsed);
    const HWND capture = GetCapture();
    // Repeated preview clicks temporarily capture the mouse. They must neither
    // cancel this sequence nor let their subsequent mouse-up restart it.
    const bool previewCapture = capture && GetParent(capture) == st->hKeyboardHost &&
        KeyboardUI_HasHid((uint16_t)GetWindowLongPtrW(capture, GWLP_USERDATA));
    if (frame.finished || !IsWindowVisible(panel) || !IsWindowVisible(st->hintKey) ||
        GetForegroundWindow() != GetAncestor(panel, GA_ROOT) || (capture && !previewCapture) ||
        !EqualRect(&keyRect, &st->hintKeyRect) || !EqualRect(&panelRect, &st->hintPanelRect) ||
        st->dragging || st->postMode != RemapPostAnimMode::None || Remap_HasAnyBindings())
    {
        Remap_StopBindingHint(panel, st);
        return;
    }
    // Fade in at the real palette slot, ease to the key, hold, then fade out.
    const float eased = frame.progress;
    st->hintAlpha = (BYTE)(220.0f * frame.opacity);
    Ghost_ShowFullAt(st,
        st->hintSource.x + (st->hintTarget.x - st->hintSource.x) * eased - st->ghostW * 0.5f,
        st->hintSource.y + (st->hintTarget.y - st->hintSource.y) * eased - st->ghostH * 0.5f);
}

void RemapPanel_ShowBindingHint(HWND panel)
{
    if (!panel || !IsWindowVisible(panel)) return;
    auto* st = (RemapPanelState*)GetWindowLongPtrW(panel, GWLP_USERDATA);
    if (!st || st->hintActive || st->dragging || st->postMode != RemapPostAnimMode::None ||
        GetCapture() || Remap_HasAnyBindings()) return;
    // Fixed teaching example, never an apparent assignment to the clicked key.
    HWND key = nullptr;
    BuildKeyCache(st);
    for (HWND candidate : st->keyBtns)
        if ((uint16_t)GetWindowLongPtrW(candidate, GWLP_USERDATA) == 0x1A) // HID W
        {
            key = candidate;
            break;
        }
    if (!key) return; // Custom layouts without W have no valid demonstration.
    RECT viewport{};
    GetClientRect(panel, &viewport);
    // Only demonstrate from a fully visible palette icon; never scroll the UI.
    for (int icon = 0; icon < st->iconsPerPack * st->gamepadPacks; ++icon)
    {
        if (RemapIcons_Get(icon % st->iconsPerPack).action != BindAction::Axis_LY_Plus) continue;
        RECT source = Remap_IconRectContent(panel, st, icon);
        OffsetRect(&source, 0, -st->scrollY);
        if (source.top < viewport.top || source.bottom > viewport.bottom ||
            source.left < viewport.left || source.right > viewport.right - S(panel, 22)) continue;
        st->hintSource = POINT{ (source.left + source.right) / 2, (source.top + source.bottom) / 2 };
        ClientToScreen(panel, &st->hintSource);
        if (!KeyboardPageMain_GetModelKeyBounds(st->hKeyboardHost, 0x1A, st->hintKeyRect))
            GetWindowRect(key, &st->hintKeyRect);
        GetWindowRect(panel, &st->hintPanelRect);
        st->hintTarget = POINT{ (st->hintKeyRect.left + st->hintKeyRect.right) / 2,
            (st->hintKeyRect.top + st->hintKeyRect.bottom) / 2 };
        st->dragIconIdx = icon % st->iconsPerPack;
        st->dragPadIndex = icon / st->iconsPerPack;
        Ghost_EnsureCreated(st, (HINSTANCE)GetWindowLongPtrW(panel, GWLP_HINSTANCE), GetAncestor(panel, GA_ROOT));
        if (!st->hGhost || !Ghost_EnsureSurfaceAndResetCache(st)) return;
        st->hintActive = true;
        st->hintKey = key;
        st->hintStarted = (ULONGLONG)AnimNowMs();
        Anim_Start(panel, st);
        if (!st->anim.pacer.Running())
        {
            Remap_StopBindingHint(panel, st);
            return;
        }
        Remap_TickBindingHint(panel, st);
        return;
    }
}

static LRESULT CALLBACK IconSubclassProc(HWND hBtn, UINT msg, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR dwRefData)
{
    if (msg == WM_LBUTTONDOWN)
    {
        HWND hPanel = GetParent(hBtn);
        auto* st = (RemapPanelState*)GetWindowLongPtrW(hPanel, GWLP_USERDATA);
        if (st)
        {
            Remap_StopBindingHint(hPanel, st);
            if (st->postMode != RemapPostAnimMode::None)
                StopAllPanelAnim_Immediate(hPanel, st);

            st->dragging = true;
            st->dragProfileRevision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
            st->dragAction = (BindAction)dwRefData;
            st->dragIconIdx = (int)GetWindowLongPtrW(hBtn, GWLP_USERDATA);
            {
                int ctrlId = GetDlgCtrlID(hBtn);
                int packIdx = (ctrlId - REMAP_ICON_ID_BASE) / REMAP_ICON_ID_PACK_STRIDE;
                st->dragPadIndex = BindingAction_IsMidi(st->dragAction) ? 0 : std::clamp(packIdx, 0, REMAP_MAX_GAMEPADS - 1);
            }

            st->hoverHid = 0;
            st->hoverKeyRectScreen = RECT{};
            st->keyBtns.clear();

            st->ghostRenderedIconIdx = -1;
            st->ghostRenderedSize = 0;
            st->ghostRenderedStyleVariant = -1;

            st->dragSrcIconBtn = hBtn;
            {
                RECT src{};
                GetWindowRect(hBtn, &src);
                st->dragSrcCenterScreen.x = (src.left + src.right) / 2;
                st->dragSrcCenterScreen.y = (src.top + src.bottom) / 2;
            }

            // Hide slot icon immediately
            st->srcIconScale = 0.0f;
            st->srcIconScaleTarget = 0.0f;
            RedrawWindow(hBtn, nullptr, nullptr, RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW);

            // Start ghost at icon position
            RECT src{};
            GetWindowRect(hBtn, &src);
            st->gx = (float)src.left;
            st->gy = (float)src.top;

            st->glyphSize = static_cast<float>(st->ghostW);
            st->glyphPadding = kDragGlyphPadding;
            st->destination = {};

            BuildKeyCache(st);

            SetFocus(hPanel);
            SetCapture(hPanel);

            Anim_Start(hPanel, st);

            KeyboardUI_SetDragHoverHid(0);

            Ghost_ShowFullAt(st, st->gx, st->gy);
        }
        return 0;
    }

    // IMPORTANT FIX: pass through the real wParam/lParam, NOT 0/0
    return DefSubclassProc(hBtn, msg, wParam, lParam);
}

// ---------------- Panel wndproc ----------------
static LRESULT CALLBACK RemapPanelProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    auto* st = (RemapPanelState*)GetWindowLongPtrW(hWnd, GWLP_USERDATA);
    if (msg == WM_MOUSEWHEEL || msg == WM_VSCROLL || msg == WM_CANCELMODE)
        Remap_StopBindingHint(hWnd, st);

#ifndef HALLJOY_DISABLE_MIDI
    if (msg == UiLanguageChangedMessage() && st) {
        Remap_CloseMidiCombos(st);
        Remap_FillMidiPalette(st);
        if (halljoy::midi::NeedsAnalog()) Remap_FillMidiPorts(st);
        Remap_SyncMidi(hWnd, st);
        CustomPageSurface_MarkDirty(hWnd, &st->surface);
        return 0;
    }
    if (msg == WM_MOUSEWHEEL || msg == WM_VSCROLL || msg == WM_CANCELMODE ||
        msg == WM_SIZE || (msg == WM_SHOWWINDOW && !wParam)) Remap_CloseMidiCombos(st);
    if (msg == PremiumCombo::MsgDropStateChanged()) {
        if (st && !wParam) {
            ShowWindow((HWND)lParam, SW_HIDE);
            CustomPageSurface_MarkDirty(hWnd, &st->surface);
        }
        return 0;
    }
    if (msg == WM_COMMAND && st && HIWORD(wParam) == CBN_SELCHANGE) {
        const int id = LOWORD(wParam);
        HWND combo = Remap_MidiCombo(st, id);
        if (combo && combo == (HWND)lParam) {
            const int selection = PremiumCombo::GetCurSel(combo);
            if (selection < 0) return 0;
            StopAllPanelAnim_Immediate(hWnd, st);
            halljoy::midi::Edit([&](halljoy::midi::Profile& value) {
                if (id == REMAP_ID_MIDI_CHANNEL) value.paletteChannel = std::clamp(selection, 0, 15);
                else if (id == REMAP_ID_MIDI_OCTAVE) value.paletteOctave = std::clamp(selection - 1, -1, 9);
                else if (id == REMAP_ID_MIDI_PORT) {
                    if (selection == 0) value.port.clear();
                    else if (selection <= (int)st->midiPorts.size() && !st->midiPorts[selection - 1].ambiguous)
                        value.port = st->midiPorts[selection - 1].name;
                }
            });
            KeyboardUI_QueueBindingSave(hWnd);
            ApplyRemapSizing(hWnd, st);
            return 0;
        }
    }

#endif
    switch (msg)
    {
    case WM_ERASEBKGND: return 1;

    case WM_PRINTCLIENT:
    case WM_PAINT:
        PaintPanelBg(hWnd, msg, wParam, st);
        return 0;

    case WM_CTLCOLORSTATIC:
    {
        HDC hdc = (HDC)wParam;
        SetTextColor(hdc, UiTheme::Color_Text());
        HWND hCtl = (HWND)lParam;
        if (st)
        {
            for (int i = 0; i < (int)st->packLabels.size(); ++i)
            {
                HWND h = st->packLabels[(size_t)i];
                if (h && h == hCtl)
                {
                    SetBkMode(hdc, OPAQUE);
                    HBRUSH hb = Remap_GetPackHeaderBrush(st, i);
                    SetBkColor(hdc, g_packHeaderBrushColors[std::clamp(i, 0, REMAP_MAX_GAMEPADS - 1)]);
                    return (LRESULT)hb;
                }
            }
        }
        SetBkMode(hdc, TRANSPARENT);
        return (LRESULT)UiTheme::Brush_PanelBg();
    }

#ifndef HALLJOY_DISABLE_MIDI
    case WM_APP + 43:
        if (st) CustomPageSurface_MarkDirty(hWnd, &st->surface);
        return 0;
#endif

    case WM_APP_REMAP_APPLY_SETTINGS:
        if (st) StopAllPanelAnim_Immediate(hWnd, st);
        Remap_StopBindingHint(hWnd, st);
        if (st) {
            ApplyRemapSizing(hWnd, st);
#ifndef HALLJOY_DISABLE_MIDI
            if (st->hKeyboardHost) PostMessageW(st->hKeyboardHost, WM_APP_MIDI_SETTINGS_CHANGED, 0, 0);
#endif
        }
        return 0;

    case WM_SIZE:
        Remap_StopBindingHint(hWnd, st);
        if (st) ApplyRemapSizing(hWnd, st);
        return 0;

    case WM_SHOWWINDOW:
        if (!wParam)
        {
            Remap_StopBindingHint(hWnd, st);
            if (st && (st->dragging || st->landing.hid)) StopAllPanelAnim_Immediate(hWnd, st);
        }
        if (st && wParam) ApplyRemapSizing(hWnd, st);
        break;

    case WM_LBUTTONDOWN:
        Remap_StopBindingHint(hWnd, st);
        if (st && !st->dragging)
        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            Remap_RecalcContentHeight(hWnd, st);
            CustomPageSurface_SetState(&st->surface, st->scrollY, st->contentHeight);
            auto scrollResult = CustomPageSurface_HandleScrollMessage(hWnd, &st->surface,
                &st->scroll, msg, wParam, lParam, S(hWnd, 54));
            if (scrollResult != CustomPageScrollResult::NotHandled)
            {
                st->scrollY = st->surface.scrollY;
                return 0;
            }
            const int hit = Remap_HitTestContent(hWnd, st, pt);
#ifndef HALLJOY_DISABLE_MIDI
            if (hit >= REMAP_MIDI_ICON_BASE && hit < REMAP_MIDI_ICON_BASE + (int)st->midiIcons.size()) {
                Remap_BeginMidiDrag(hWnd, st, hit - REMAP_MIDI_ICON_BASE);
                return 0;
            }
            if (Remap_MidiCombo(st, hit)) {
                Remap_OpenMidiCombo(hWnd, st, hit);
                return 0;
            }
#endif
            if (Remap_IsRetainedIconHit(st, hit))
            {
                Remap_BeginRetainedIconDrag(hWnd, st, hit - REMAP_ICON_ID_BASE);
                return 0;
            }
            st->pressedItem = hit;
            if (hit)
            {
                SetCapture(hWnd);
                CustomPageSurface_MarkDirty(hWnd, &st->surface);
                return 0;
            }
        }
        break;

    case WM_MOUSEMOVE:
        if (st && st->scroll.draggingThumb)
        {
            CustomPageSurface_HandleScrollMessage(hWnd, &st->surface,
                &st->scroll, msg, wParam, lParam, S(hWnd, 54));
            st->scrollY = st->surface.scrollY;
            return 0;
        }
        if (st && !st->dragging)
        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            int hot = Remap_HitTestContent(hWnd, st, pt);
            if (hot != st->hotItem)
            {
                st->hotItem = hot;
                CustomPageSurface_MarkDirty(hWnd, &st->surface);
            }
        }
        break;

    case WM_VSCROLL:
        if (st)
        {
            const int clientH = Remap_GetViewportHeight(hWnd);
            const int lineStep = std::max(S(hWnd, 28), 12);
            const int pageStep = std::max(clientH - S(hWnd, 32), lineStep);

            int next = st->scrollY;
            switch (LOWORD(wParam))
            {
            case SB_TOP:           next = 0; break;
            case SB_BOTTOM:        next = Remap_GetMaxScroll(hWnd, st); break;
            case SB_LINEUP:        next -= lineStep; break;
            case SB_LINEDOWN:      next += lineStep; break;
            case SB_PAGEUP:        next -= pageStep; break;
            case SB_PAGEDOWN:      next += pageStep; break;
            default:               return 0;
            }

            Remap_SetScrollY(hWnd, st, next);
        }
        return 0;

    case WM_MOUSEWHEEL:
        if (st && st->dragging)
        {
            short d = GET_WHEEL_DELTA_WPARAM(wParam);
            if (d > 0) ApplyBindingNow(hWnd, st, kMouseBindHidWheelUp);
            else if (d < 0) ApplyBindingNow(hWnd, st, kMouseBindHidWheelDown);
            return 0;
        }
        if (st)
        {
            CustomPageSurface_HandleScrollMessage(hWnd, &st->surface,
                &st->scroll, msg, wParam, lParam, S(hWnd, 54), {&st->scrollY});
            st->scrollY = st->surface.scrollY;
            return 0;
        }
        return 0;

    case WM_RBUTTONDOWN:
    case WM_RBUTTONUP:
        if (st && st->dragging)
        {
            ApplyBindingNow(hWnd, st, kMouseBindHidRButton);
            return 0;
        }
        break;

    case WM_MBUTTONDOWN:
    case WM_MBUTTONUP:
        if (st && st->dragging)
        {
            ApplyBindingNow(hWnd, st, kMouseBindHidMButton);
            return 0;
        }
        break;

    case WM_XBUTTONDOWN:
    case WM_XBUTTONUP:
        if (st && st->dragging)
        {
            WORD xb = HIWORD(wParam);
            if (xb == XBUTTON1) ApplyBindingNow(hWnd, st, kMouseBindHidX1);
            else if (xb == XBUTTON2) ApplyBindingNow(hWnd, st, kMouseBindHidX2);
            return TRUE;
        }
        break;

    case WM_CREATE:
    {
        auto* cs = (CREATESTRUCTW*)lParam;
        auto* init = (RemapPanelState*)cs->lpCreateParams;
        st = new RemapPanelState(*init);
        SetWindowLongPtrW(hWnd, GWLP_USERDATA, (LONG_PTR)st);

        HWND owner = st->hKeyboardHost ? GetAncestor(st->hKeyboardHost, GA_ROOT) : nullptr;
        Ghost_EnsureCreated(st, cs->hInstance, owner);

        HFONT hFont = (HFONT)GetStockObject(SYSTEM_FONT);

        st->txtHelp = CreateWindowW(L"STATIC",
            RemapHelp(),
            WS_CHILD | WS_VISIBLE,
            S(hWnd, 12), S(hWnd, 10), S(hWnd, 860), S(hWnd, 56),
            hWnd, nullptr, cs->hInstance, nullptr);
        SendMessageW(st->txtHelp, WM_SETFONT, (WPARAM)hFont, TRUE);

        st->btnAddGamepad = UiCreateWindow(L"BUTTON", L"Add Gamepad",
            WS_CHILD | WS_VISIBLE | BS_OWNERDRAW,
            S(hWnd, 12), S(hWnd, 70), S(hWnd, 210), S(hWnd, 28),
            hWnd, (HMENU)(INT_PTR)REMAP_ID_ADD_GAMEPAD, cs->hInstance, nullptr);
        SendMessageW(st->btnAddGamepad, WM_SETFONT, (WPARAM)hFont, TRUE);

        int savedPacks = Settings_GetVirtualGamepadsEnabled() ?
            std::clamp(Settings_GetVirtualGamepadCount(), 1, REMAP_MAX_GAMEPADS) : 0;
        Remap_RebuildGamepadPacks(hWnd, st, cs->hInstance, hFont, savedPacks);
#ifndef HALLJOY_DISABLE_MIDI
        Remap_InitMidiCombos(hWnd, st);
        g_remapNotifyWindow.store(hWnd, std::memory_order_release);
        halljoy::midi::onChanged.store(+[]() noexcept {
            if (HWND window = g_remapNotifyWindow.load(std::memory_order_acquire))
                PostMessageW(window, WM_APP_REMAP_APPLY_SETTINGS, 0, 0);
        }, std::memory_order_release);
#endif
        Backend_SetVirtualGamepadCount(Settings_GetVirtualGamepadCount());
        Backend_SetVirtualGamepadsEnabled(Settings_GetVirtualGamepadsEnabled());
        Remap_UpdateAddGamepadButtonText(st);

        ApplyRemapSizing(hWnd, st);
        return 0;
    }

    case WM_SETCURSOR:
        if (st && LOWORD(lParam) == HTCLIENT) {
            POINT pointer{};
            GetCursorPos(&pointer);
            ScreenToClient(hWnd, &pointer);
            if (Remap_HitTestContent(hWnd, st, pointer) == REMAP_ID_BLOCK_KEYS_LINK) {
                SetCursor(LoadCursorW(nullptr, IDC_HAND));
                return TRUE;
            }
        }
        break;

    case WM_GETDLGCODE:
        return DLGC_WANTALLKEYS;

    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
        if (wParam == VK_ESCAPE)
        {
            if (st) StopAllPanelAnim_Immediate(hWnd, st);
            return 0;
        }
        return 0;

    case WM_COMMAND:
        if (st && LOWORD(wParam) == (UINT)REMAP_ID_ADD_GAMEPAD && HIWORD(wParam) == BN_CLICKED)
        {
            HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE);
            HFONT hFont = (HFONT)GetStockObject(SYSTEM_FONT);
            if (Remap_AddGamepadPack(hWnd, st, hInst, hFont))
                InvalidateRect(hWnd, nullptr, FALSE);
            return 0;
        }
        if (st && HIWORD(wParam) == BN_CLICKED)
        {
            int id = (int)LOWORD(wParam);
            if (id == REMAP_ID_BLOCK_KEYS_LINK) {
                if (st->hKeyboardHost) PostMessageW(st->hKeyboardHost, WM_APP_REVEAL_BLOCK_KEYS, 0, 0);
                return 0;
            }
#ifndef HALLJOY_DISABLE_MIDI
            if (id == REMAP_ID_MIDI_SETTINGS) {
                if (st->hKeyboardHost) PostMessageW(st->hKeyboardHost, WM_APP_OPEN_MIDI_SETTINGS, 0, 0);
                return 0;
            }
            if (id == REMAP_ID_MIDI_REFRESH) {
                Remap_RefreshMidiPorts(st);
                MidiOutput_Retry();
                CustomPageSurface_MarkDirty(hWnd, &st->surface);
                return 0;
            }
            if (id == REMAP_ID_ADD_MIDI || id == REMAP_ID_REMOVE_MIDI || id == REMAP_ID_MIDI_PRESET) {
                StopAllPanelAnim_Immediate(hWnd, st);
                enum : UINT { Chromatic = 1, VirtualPiano };
                UINT preset = 0;
                if (id == REMAP_ID_MIDI_PRESET) {
                    const RECT button = Remap_MidiRect(hWnd, st, id);
                    POINT anchor{button.left, button.bottom};
                    ClientToScreen(hWnd, &anchor);
                    preset = halljoy::ui_menu::Track(hWnd, {
                        {Chromatic, UiText(L"Chromatic piano")},
                        {VirtualPiano, UiText(L"Virtual Piano (88 notes)")},
                    }, anchor);
                    if (!preset) return 0;
                    const auto prompt = preset == VirtualPiano
                        ? UiText(L"Replace the MIDI note bindings with Virtual Piano on the selected channel?\n"
                            L"Shift plays black keys. Ctrl reaches the lowest and highest notes. Ctrl+J plays C8.")
                        : UiText(L"Replace this MIDI device's note bindings with the QWERTY piano preset?\n"
                            L"The selected channel and range will be used. Gamepad bindings are kept.");
                    if (MessageBoxW(hWnd, prompt, UiText(L"Piano preset"),
                                    MB_OKCANCEL | MB_ICONQUESTION) != IDOK) return 0;
                }
                halljoy::midi::Edit([&](halljoy::midi::Profile& value) {
                    if (preset == VirtualPiano) halljoy::midi::VirtualPianoPreset(value);
                    else if (preset == Chromatic) halljoy::midi::PianoPreset(value);
                    else value.enabled = id == REMAP_ID_ADD_MIDI;
                });
                KeyboardUI_QueueBindingSave(hWnd);
                ApplyRemapSizing(hWnd, st);
                if (st->hKeyboardHost) InvalidateRect(st->hKeyboardHost, nullptr, FALSE);
                return 0;
            }
#endif
            if (id >= REMAP_ID_REMOVE_GAMEPAD_BASE && id < REMAP_ID_REMOVE_GAMEPAD_BASE + REMAP_MAX_GAMEPADS)
            {
                int packIdx = id - REMAP_ID_REMOVE_GAMEPAD_BASE;
                if (packIdx >= 0 && packIdx < st->gamepadPacks)
                {
                    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE);
                    HFONT hFont = (HFONT)GetStockObject(SYSTEM_FONT);
#if defined(HALLJOY_RUST_MAPPING)
                    const auto change = Remap_CardChange(st->gamepadPacks, packIdx);
                    const int newCount = change.count;
                    const bool compact = change.compact;
#else
                    const int newCount = std::clamp(st->gamepadPacks - 1, 0, REMAP_MAX_GAMEPADS);
                    const bool compact = newCount > 0;
#endif
                    // Prepare outside the lease; mappings and action-curve identities
                    // compact in the same publication so no tick mixes pad identities.
                    auto curves=compact?KeySettings_PrepareCompactedBindingPads(packIdx):std::shared_ptr<const BindingCurveTable>{};
                    {
                        halljoy::profile_runtime::CommitLease lease;
                        if(!lease)return 0;
                        // Disabling the last pad preserves assignments/curves.
                        if(compact){KeySettings_ApplyBindingCurveSnapshot(curves);Bindings_RemovePadAndCompact(packIdx,st->gamepadPacks);}
                        Settings_SetVirtualGamepadCount(std::max(1,newCount));
                        halljoy::profile_runtime::Changed();
                    }
                    Backend_SetVirtualGamepadCount(std::max(1, newCount));
                    Settings_SetVirtualGamepadsEnabled(newCount > 0);
                    Backend_SetVirtualGamepadsEnabled(newCount > 0);
                    KeyboardUI_QueueBindingSave(hWnd);

                    Remap_RebuildGamepadPacksBatched(hWnd, st, hInst, hFont, newCount);

                    Remap_UpdateAddGamepadButtonText(st);
                    Remap_RequestSettingsSave(hWnd);
                    InvalidateRect(hWnd, nullptr, FALSE);
                }
                return 0;
            }
        }
        return 0;

    case WM_APP_REMAP_ANIM_FRAME:
        if (st)
        {
            if (st->anim.pacer.FrameConsumed(wParam))
            {
                if (!HallJoyUiVisible(hWnd)) {
                    if (st->landing.hid) StopAllPanelAnim_Immediate(hWnd, st);
                    return 0;
                }
                if (st->hintActive)
                {
                    Remap_TickBindingHint(hWnd, st);
                    if (st->hintActive) st->anim.pacer.SetMonitor(Anim_GhostMonitor(st));
                }
                else
                {
                    PanelAnimTick(hWnd, st);
                }
            }
        }
        return 0;

    case WM_LBUTTONUP:
        if (st && st->scroll.draggingThumb)
        {
            CustomPageSurface_HandleScrollMessage(hWnd, &st->surface,
                &st->scroll, msg, wParam, lParam, S(hWnd, 54));
            return 0;
        }

        if (st && !st->dragging && st->pressedItem)
        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            int pressed = st->pressedItem;
            st->pressedItem = 0;
            if (GetCapture() == hWnd) ReleaseCapture();
            if (Remap_HitTestContent(hWnd, st, pt) == pressed)
                PostMessageW(hWnd, WM_COMMAND, MAKEWPARAM(pressed, BN_CLICKED), 0);
            CustomPageSurface_MarkDirty(hWnd, &st->surface);
            return 0;
        }

        if (st && st->dragging)
        {
            POINT point{static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam))};
            if (st->dragProfileRevision != halljoy::profile_runtime::revision.load(std::memory_order_acquire) ||
                !ClientToScreen(hWnd, &point))
            {
                StopAllPanelAnim_Immediate(hWnd, st);
                return 0;
            }

            RECT targetRect{};
            const auto drop = halljoy_remap_palette_drop(Remap_TargetAt(hWnd, st, point, targetRect),
                kMouseBindHidLButton, (wParam & MK_SHIFT) != 0);
            if (drop.target)
            {
                const bool compound = (wParam & MK_CONTROL) && BindingAction_IsAnalog(st->dragAction);
                ApplyBindingNow(hWnd, st, drop.target, drop.append || compound, compound);
                return 0;
            }

            st->dragging = false;

            if (GetCapture() == hWnd)
                ReleaseCapture();

            KeyboardUI_SetDragHoverHid(0);

            st->hoverHid = 0;
            st->hoverKeyRectScreen = RECT{};
            st->keyBtns.clear();

            bool shouldFlyBack = false;

            if (st->dragSrcIconBtn)
            {
                int showPx = 0, hidePx = 0;
                GetDetachThresholds(hWnd, st, showPx, hidePx);
                (void)hidePx;

                POINT pt{};
                GetCursorPos(&pt);

                float dx = (float)(pt.x - st->dragSrcCenterScreen.x);
                float dy = (float)(pt.y - st->dragSrcCenterScreen.y);
                float dist = std::sqrt(dx * dx + dy * dy);

                if (dist < (float)showPx && st->srcIconScale < 0.35f)
                    shouldFlyBack = true;
            }

            if (shouldFlyBack)
                PostAnim_StartFlyBack(hWnd, st);
            else
                PostAnim_StartShrinkAway(hWnd, st);

            return 0;
        }
        return 0;

    case WM_CANCELMODE:
        if (st && st->dragging)
        {
            StopAllPanelAnim_Immediate(hWnd, st);
            return 0;
        }
        break;

    case WM_CAPTURECHANGED:
        if (st)
        {
            CustomPageSurface_HandleScrollMessage(hWnd, &st->surface,
                &st->scroll, msg, wParam, lParam, S(hWnd, 54));
            st->pressedItem = 0;
        }
        if (st && st->dragging)
            StopAllPanelAnim_Immediate(hWnd, st);
        return 0;

    case WM_DESTROY:
        Remap_StopBindingHint(hWnd, st);
#ifndef HALLJOY_DISABLE_MIDI
        halljoy::midi::onChanged.store(nullptr, std::memory_order_release);
        g_remapNotifyWindow.store(nullptr, std::memory_order_release);
#endif
        KeyboardUI_SetDragHoverHid(0);
        if (st)
        {
            StopAllPanelAnim_Immediate(hWnd, st);
            Remap_DestroyPackControls(st);
#ifndef HALLJOY_DISABLE_MIDI
            Remap_CloseMidiCombos(st);
            for (HWND icon : st->midiIcons) if (icon) DestroyWindow(icon);
            st->midiIcons.clear();
#endif

            if (st->hGhost)
            {
                DestroyWindow(st->hGhost);
                st->hGhost = nullptr;
            }
            Ghost_FreeSurface(st);
            CustomPageSurface_Destroy(&st->surface);

            delete st;
            SetWindowLongPtrW(hWnd, GWLP_USERDATA, 0);
        }

        Remap_FreePackHeaderBrushes();
        IconCache_Clear();
        return 0;

    case WM_DRAWITEM:
    {
        const DRAWITEMSTRUCT* dis = (const DRAWITEMSTRUCT*)lParam;
        if (!dis || dis->CtlType != ODT_BUTTON) return FALSE;

        if (dis->CtlID == (UINT)REMAP_ID_ADD_GAMEPAD)
        {
            DrawAddGamepadButton(dis);
            return TRUE;
        }

        if (dis->CtlID >= (UINT)REMAP_ID_REMOVE_GAMEPAD_BASE &&
            dis->CtlID < (UINT)(REMAP_ID_REMOVE_GAMEPAD_BASE + REMAP_MAX_GAMEPADS))
        {
            int packIdx = (int)dis->CtlID - REMAP_ID_REMOVE_GAMEPAD_BASE;
            DrawDisableGamepadIconButton(dis, st, packIdx);
            return TRUE;
        }

        int idx = (int)GetWindowLongPtrW(dis->hwndItem, GWLP_USERDATA);
        if (idx < 0 || idx >= RemapIcons_Count()) return FALSE;

        DrawIconButton(dis, idx, st);
        return TRUE;
    }
    }

    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

HWND RemapPanel_Create(HWND hParent, HINSTANCE hInst, HWND hKeyboardHost)
{
    static bool reg = false;
    if (!reg)
    {
        WNDCLASSW wc{};
        wc.lpfnWndProc = RemapPanelProc;
        wc.hInstance = hInst;
        wc.lpszClassName = L"RemapPanelClass";
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = nullptr;
        RegisterClassW(&wc);
        reg = true;
    }

    RemapPanelState init{};
    init.hKeyboardHost = hKeyboardHost;

    return CreateWindowW(L"RemapPanelClass", L"",
        WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
        0, 0, 100, 100,
        hParent, nullptr, hInst, &init);
}

void RemapPanel_SetSelectedHid(uint16_t) {}

#if defined(HALLJOY_RUST_MAPPING)
bool RemapPanel_TestRustLayout()
{
    const bool success = halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyRemapLayout", [] {
        HWND page = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 780, 260, nullptr, nullptr,
            GetModuleHandleW(nullptr), nullptr);
        if (!page) return false;

        bool headerMatches = true;
        for (const int width : {260, 360, 540, 780}) {
            const auto actual = Remap_TextRows(page, width);
            const auto expected = Remap_TextRows(page, width, true);
            headerMatches &= actual.padTitle == expected.padTitle && actual.padTitle > 0 &&
                EqualRect(&actual.help, &expected.help) &&
                EqualRect(&actual.addPad, &expected.addPad) && EqualRect(&actual.addMidi, &expected.addMidi) &&
                EqualRect(&actual.blockKeys, &expected.blockKeys);
#ifndef HALLJOY_DISABLE_MIDI
            headerMatches &= actual.midiTitle == expected.midiTitle && actual.midiPreset == expected.midiPreset &&
                actual.midiSettings == expected.midiSettings && actual.midiRefresh == expected.midiRefresh &&
                actual.outputLabel == expected.outputLabel && actual.notesLabel == expected.notesLabel &&
                actual.rangeLabel == expected.rangeLabel;
#endif
        }

        RemapPanelState state{};
        state.gamepadPacks = 4;
        state.iconsPerPack = RemapIcons_Count();
        state.iconBtns.resize(state.gamepadPacks * state.iconsPerPack);
        const int size = S(page, static_cast<int>(Settings_GetRemapButtonSizePx()));
        const int stride = S(page, 22) + 2 * size + S(page, ICON_GAP_Y) + S(page, 16);
        const int offset = Remap_PadTop(page) + 2 * stride - S(page, 10);
        const int content = Remap_RecalcContentHeight(page, &state);
        CustomPageSurface_SetState(&state.surface, offset, content);

        const int index = 2 * state.iconsPerPack + ICON_COLS;
        const RECT actual = Remap_IconRectContent(page, &state, index);
        const int y = Remap_PadTop(page) + 2 * stride + S(page, 22) + size + S(page, ICON_GAP_Y);
        const RECT expected{S(page, 12), y, S(page, 12) + size, y + size};
        bool ok = headerMatches && EqualRect(&actual, &expected) != FALSE;
        ok &= Remap_HitTestContent(page, &state, {actual.left + 1, actual.top - offset + 1}) ==
            REMAP_ICON_ID_BASE + index;
        ok &= Remap_HitTestContent(page, &state, {actual.right, actual.top - offset + 1}) == 0;
        ok &= Remap_HitTestContent(page, &state, {S(page, 82), S(page, 11)}) ==
            REMAP_ID_REMOVE_GAMEPAD_BASE + 2;

        SetWindowPos(page, nullptr, 0, 0, 360, 260, SWP_NOZORDER | SWP_NOACTIVATE);
        const RECT narrow = Remap_IconRectContent(page, &state, index);
        ok &= Remap_HitTestContent(page, &state, {narrow.left + 1, narrow.top - offset + 1}) ==
            REMAP_ICON_ID_BASE + index;
        CustomPageSurface_SetState(&state.surface, 0, content);
        const auto textRows = Remap_TextRows(page);
        ok &= Remap_HitTestContent(page, &state, {S(page, 24), textRows.blockKeys.top + 1}) == REMAP_ID_BLOCK_KEYS_LINK;
        ok &= Remap_HitTestContent(page, &state, {S(page, 24), textRows.addPad.top + 1}) == 0;

        const auto swap = halljoy_remap_key_drop(4, 7, false, false, true, false, true, false);
        ok &= swap.operation == HallJoyRemapDropOperation::Swap && swap.remove_source;
        const auto copy = halljoy_remap_key_drop(4, 7, true, true, true, false, true, false);
        ok &= copy.operation == HallJoyRemapDropOperation::Append && !copy.remove_source;
        const auto bindKey = halljoy_remap_palette_drop(4, kMouseBindHidLButton, true);
        ok &= bindKey.target == 4 && bindKey.append;
        const auto bindMouse = halljoy_remap_palette_drop(0, kMouseBindHidLButton, true);
        ok &= bindMouse.target == kMouseBindHidLButton && !bindMouse.append;

        BindingsSnapshot saved{};
        Bindings_Capture(saved);
        Bindings_Apply({});
        const bool padsEnabled = Backend_GetVirtualGamepadsEnabled();
        Backend_SetVirtualGamepadsEnabled(true);
        Bindings_AddButtonHidForPad(0, GameButton::A, 4);
        const auto dpi = WinUtil_GetDpiForWindowCompat(page);
        const RECT keyClient{20, 20, 56, 56};
        RECT keyScreen = keyClient;
        MapWindowPoints(page, nullptr, reinterpret_cast<POINT*>(&keyScreen), 2);
        RECT slots[4]{};
        const auto matchesSlot = [&](const BindingDragTarget& target, int count, int slot) {
            if (KeyboardRender_BoundIconHitRects(keyClient, {}, dpi, count, slots) != count) return false;
            MapWindowPoints(page, nullptr, reinterpret_cast<POINT*>(&slots[slot]), 2);
            return EqualRect(&target.icon, &slots[slot]) != FALSE;
        };
        BindingDragTarget destination;
        ok &= destination.Update(page, 0, 4, keyScreen, 0, BindAction::Btn_B, false, false) &&
            matchesSlot(destination, 1, 0);
        ok &= destination.Update(page, 0, 4, keyScreen, 0, BindAction::Btn_B, false, true) &&
            matchesSlot(destination, 2, 1);
        destination = {};
        Bindings_AddButtonHidForPad(0, GameButton::B, 7);
        Bindings_AddButtonHidForPad(0, GameButton::Y, 4);
        ok &= destination.Update(page, 7, 4, keyScreen, 0, BindAction::Btn_B, false, false) &&
            matchesSlot(destination, 2, 0);
        ok &= !destination.Update(page, 7, 0, {}, 0, BindAction::Btn_B, false, false);

        const bool wasDirty = GlobalProfiles_IsDirty();
        state.dragProfileRevision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
        state.dragging = true;
        state.dragAction = BindAction::Btn_X;
        ApplyBindingNow(page, &state, 8);
        ok &= !state.dragging && Bindings_ButtonHasHidForPad(0, GameButton::X, 8);
        state.dragging = true;
        state.dragAction = BindAction::Btn_Y;
        ApplyBindingNow(page, &state, 9);
        ok &= !state.dragging && Bindings_ButtonHasHidForPad(0, GameButton::Y, 9);
        // Both in-memory edits are ready before the root handles either save request.
        MSG saveRequest{};
        ok &= PeekMessageW(&saveRequest, page, WM_APP_REQUEST_SAVE, WM_APP_REQUEST_SAVE, PM_REMOVE) != FALSE;
        ok &= PeekMessageW(&saveRequest, page, WM_APP_REQUEST_SAVE, WM_APP_REQUEST_SAVE, PM_REMOVE) != FALSE;
        ok &= GlobalProfiles_IsDirty();
        const auto drop = [&](BindAction action, std::uint16_t hid, WPARAM modifiers) {
            state.dragging = true;
            state.dragAction = action;
            state.dragPadIndex = 0;
            const bool join = (modifiers & MK_CONTROL) && BindingAction_IsAnalog(action);
            ApplyBindingNow(page, &state, hid, join || (modifiers & MK_SHIFT), join);
            return !state.dragging;
        };
        const auto rx = BindAction::Axis_RX_Plus;
        const auto lt = BindAction::Trigger_LT;
        const auto rt = BindAction::Trigger_RT;
        ok &= drop(rx, 7, 0) && drop(rx, 9, MK_CONTROL) &&
            drop(rx, 10, MK_SHIFT) && drop(rx, 11, MK_CONTROL) &&
            drop(lt, 12, 0) && drop(lt, 13, MK_SHIFT) && drop(lt, 16, MK_CONTROL) &&
            drop(rt, 14, 0) && drop(rt, 15, MK_SHIFT) && drop(rt, 17, MK_CONTROL);
        const auto axis = Bindings_GetAxis(Axis::RX);
        std::uint8_t leftCompound = 0, rightCompound = 0;
        const auto left = Bindings_GetTriggerKeysForPad(0, Trigger::LT, &leftCompound);
        const auto right = Bindings_GetTriggerKeysForPad(0, Trigger::RT, &rightCompound);
        ok &= axis.plusHids == AxisKeys{7, 9, 10, 11} && axis.plusCompound == 0b1011 &&
            left == AxisKeys{12, 13, 16} && leftCompound == 0b101 &&
            right == AxisKeys{14, 15, 17} && rightCompound == 0b101;
        GlobalProfiles_SetDirty(wasDirty);
        Bindings_Apply(saved);
        Backend_SetVirtualGamepadsEnabled(padsEnabled);

#ifndef HALLJOY_DISABLE_MIDI
        const auto text = Remap_RustHeader(page, 540);
        const auto midi = halljoy_remap_layout(WinUtil_GetDpiForWindowCompat(page), 540, 260,
            static_cast<int>(Settings_GetRemapButtonSizePx()), 0, state.iconsPerPack, 0, 11, 2, &text);
        for (const int id : {REMAP_ID_MIDI_CHANNEL, REMAP_ID_MIDI_PORT, REMAP_ID_MIDI_PRESET}) {
            const RECT rect = Remap_LayoutRect(midi, Remap_MidiLayoutItem(id));
            ok &= Remap_Win32HitId(halljoy_remap_hit(&midi, rect.left + 1, rect.top + 1)) == id;
        }
        const RECT sustain = Remap_LayoutRect(midi, HallJoyRemapMidiIcon, 10);
        ok &= Remap_Win32HitId(halljoy_remap_hit(&midi, sustain.left, sustain.top)) == REMAP_MIDI_ICON_BASE + 10;
#endif
        DestroyWindow(page);
        return ok;
    });
    std::printf("REMAP_RUST_LAYOUT=%s\n", success ? "PASS" : "FAIL");
    return success;
}
#endif

#if defined(HALLJOY_ANALOG_SIMULATOR) && defined(HALLJOY_DISABLE_MIDI)
#include "test_thread_desktop.h"
bool RemapPanel_TestGamepadOnly() {
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HJ-GamepadOnlyRemap", [] {
        const auto instance = GetModuleHandleW(nullptr);
        HWND owner = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW,
            0, 0, 800, 600, nullptr, nullptr, instance, nullptr);
        if (!owner) return false;
        HWND panel = RemapPanel_Create(owner, instance, owner);
        bool passed = false;
        if (panel) {
            SetWindowPos(panel, nullptr, 0, 0, 780, 540, SWP_NOZORDER);
            auto* state = reinterpret_cast<RemapPanelState*>(GetWindowLongPtrW(panel, GWLP_USERDATA));
            passed = state && Remap_HitTestContent(panel, state, {S(panel, 250), S(panel, 80)}) == 0 &&
                (state->gamepadPacks == REMAP_MAX_GAMEPADS ||
                 Remap_HitTestContent(panel, state, {S(panel, 80), S(panel, 80)}) == REMAP_ID_ADD_GAMEPAD);
        }
        DestroyWindow(owner);
        return passed;
    });
}
#endif
