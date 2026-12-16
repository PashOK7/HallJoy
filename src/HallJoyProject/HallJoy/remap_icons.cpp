#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <cstdio>

#include <objidl.h>
#include <gdiplus.h>
#pragma comment(lib, "gdiplus.lib")

#include "remap_icons.h"
#include "midi_profile.h"
#include "remap_abxy.h"
#include "remap_startselect.h"
#include "remap_bumpers.h"
#include "remap_triggers.h"
#include "remap_dpad.h"
#include "remap_sticks.h"
#include "remap_guide.h" // NEW: Guide/Home icon moved to its own module

using namespace Gdiplus;

#if defined(HALLJOY_RUST_MAPPING)
extern "C" bool halljoy_remap_gamepad_icon_draw_v1(HDC dc, const RECT* bounds, uint32_t action,
    uint32_t style, bool pressed, float padding);
extern "C" uint32_t halljoy_gamepad_palette_action_v1(size_t index);

static bool g_rustIconPaint = true;
void RemapIcons_EnableRustPaint(bool enabled) { g_rustIconPaint = enabled; }

bool RemapIcons_TestRustPaint()
{
    struct Session {
        ULONG_PTR token = 0;
        ~Session() { if (token) GdiplusShutdown(token); }
    } gdi;
    GdiplusStartupInput input;
    if (GdiplusStartup(&gdi.token, &input, nullptr) != Ok) return false;

    constexpr int side = 76;
    struct Target {
        HDC dc = CreateCompatibleDC(nullptr);
        HBITMAP image = nullptr;
        HGDIOBJ original = nullptr;
        uint32_t* pixels = nullptr;
        bool Init()
        {
            if (!dc) return false;
            BITMAPINFO dib{};
            dib.bmiHeader = {sizeof(BITMAPINFOHEADER), side, -side, 1, 32, BI_RGB};
            void* bits = nullptr;
            image = CreateDIBSection(dc, &dib, DIB_RGB_COLORS, &bits, nullptr, 0);
            if (!image) return false;
            original = SelectObject(dc, image);
            pixels = static_cast<uint32_t*>(bits);
            return pixels && original && original != HGDI_ERROR;
        }
        ~Target()
        {
            if (original && original != HGDI_ERROR) SelectObject(dc, original);
            if (image) DeleteObject(image);
            if (dc) DeleteDC(dc);
        }
    } reference, rust;
    if (!reference.Init() || !rust.Init()) return false;
    struct RestoreMode {
        bool previous = g_rustIconPaint;
        ~RestoreMode() { g_rustIconPaint = previous; }
    } restore;
    g_rustIconPaint = false;

    unsigned scenes = 0;
    double worstError = 0.0;
    bool passed = true;
    for (int index = 0; index < 25; ++index) {
        const BindAction action = RemapIcons_Get(index).action;
        if (halljoy_gamepad_palette_action_v1(index) != static_cast<uint32_t>(action)) return false;
        for (const int size : {24, 35, 54})
            for (const int style : {0, 1, 2, 3, 4})
                for (const bool pressed : {false, true})
                    for (const float pad : {0.075f, 0.135f}) {
                        constexpr uint32_t background = 0xff19191a;
                        std::fill_n(reference.pixels, side * side, background);
                        std::fill_n(rust.pixels, side * side, background);
                        const RECT bounds{3, 3, 3 + size, 6 + size};
                        RemapIcons_DrawGlyphAA(reference.dc, bounds, index, pressed, pad, style);
                        if (!halljoy_remap_gamepad_icon_draw_v1(rust.dc, &bounds,
                                static_cast<uint32_t>(action), style, pressed, pad))
                            return false;
                        GdiFlush();

                        int sum = 0, covered = 0, overlap = 0;
                        for (int y = bounds.top; y < bounds.bottom; ++y)
                            for (int x = bounds.left; x < bounds.right; ++x) {
                                const auto a = reference.pixels[y * side + x] & 0x00ffffff;
                                const auto b = rust.pixels[y * side + x] & 0x00ffffff;
                                const bool hasA = a != (background & 0x00ffffff);
                                const bool hasB = b != (background & 0x00ffffff);
                                covered += hasA || hasB;
                                overlap += hasA && hasB;
                                for (int shift : {0, 8, 16})
                                    sum += std::abs(int((a >> shift) & 255) - int((b >> shift) & 255));
                            }
                        const double error = double(sum) / (3.0 * size * (size + 3));
                        // Scan converters can cover edge pixels differently. Enforce
                        // silhouette overlap and a small channel error across the tile.
                        worstError = std::max(worstError, error);
                        if (covered == 0 || overlap * 100 < covered * 78 || error > 8.0) {
                            std::printf("REMAP_RUST_ICONS=FAIL action=%u size=%d style=%d error=%.2f overlap=%d/%d\n",
                                static_cast<unsigned>(action), size, style, error, overlap, covered);
                            passed = false;
                        }
                        ++scenes;
                    }
    }
    std::printf("REMAP_RUST_ICONS=%s scenes=%u worst_channel_error=%.2f\n",
        passed && scenes == 1500 ? "PASS" : "FAIL", scenes, worstError);
    return passed && scenes == 1500;
}
#endif

static const RemapIconDef g_icons[] =
{
    // Row 1 (13):  Y X dU dL Lpress LU LL RU RL LT RT start home
    {L"Y",     BindAction::Btn_Y,        RGB(240, 200, 60),  true},
    {L"X",     BindAction::Btn_X,        RGB(80, 140, 255),  true},

    {L"DU",    BindAction::Btn_DU,       RGB(180, 180, 180), false},
    {L"DL",    BindAction::Btn_DL,       RGB(180, 180, 180), false},

    {L"LS",    BindAction::Btn_LS,       RGB(180, 180, 180), false}, // Lpress

    {L"LY+",   BindAction::Axis_LY_Plus,  RGB(180, 180, 180), false}, // LU
    {L"LX-",   BindAction::Axis_LX_Minus, RGB(180, 180, 180), false}, // LL

    {L"RY+",   BindAction::Axis_RY_Plus,  RGB(180, 180, 180), false}, // RU
    {L"RX-",   BindAction::Axis_RX_Minus, RGB(180, 180, 180), false}, // RL

    {L"LT",    BindAction::Trigger_LT,    RGB(180, 180, 180), false},
    {L"RT",    BindAction::Trigger_RT,    RGB(180, 180, 180), false},

    {L"Start", BindAction::Btn_Start,     RGB(180, 180, 180), false},
    {L"Guide", BindAction::Btn_Guide,     RGB(255, 170, 0),   true},  // home


    // Row 2 (12):  A B dD dR Rpress LD LR RD RR LB RB select
    {L"A",     BindAction::Btn_A,         RGB(70, 200, 80),   true},
    {L"B",     BindAction::Btn_B,         RGB(230, 80, 80),   true},

    {L"DD",    BindAction::Btn_DD,        RGB(180, 180, 180), false},
    {L"DR",    BindAction::Btn_DR,        RGB(180, 180, 180), false},

    {L"RS",    BindAction::Btn_RS,        RGB(180, 180, 180), false}, // Rpress

    {L"LY-",   BindAction::Axis_LY_Minus, RGB(180, 180, 180), false}, // LD
    {L"LX+",   BindAction::Axis_LX_Plus,  RGB(180, 180, 180), false}, // LR

    {L"RY-",   BindAction::Axis_RY_Minus, RGB(180, 180, 180), false}, // RD
    {L"RX+",   BindAction::Axis_RX_Plus,  RGB(180, 180, 180), false}, // RR

    {L"LB",    BindAction::Btn_LB,        RGB(180, 180, 180), false},
    {L"RB",    BindAction::Btn_RB,        RGB(180, 180, 180), false},

    {L"Select",BindAction::Btn_Back,      RGB(180, 180, 180), false}, // select


    // End of the built-in icon definitions.
};

struct RemapIconStyle
{
    COLORREF accent = RGB(255, 212, 92); // default legacy accent (single gamepad)
    bool extendedAccent = false;          // extra accent outline for ABXY/LT/RT/LB/RB/Start/Select
};

static RemapIconStyle ResolveStyleVariant(int styleVariant)
{
    switch (styleVariant)
    {
    case 1: return { RGB(255, 212, 92),  true  }; // gamepad #1 in multi-pad mode (yellow + extended outlines)
    case 2: return { RGB(96, 178, 255),  true  }; // gamepad #2 (sapphire)
    case 3: return { RGB(90, 255, 144), true  }; // gamepad #3 (emerald)
    case 4: return { RGB(255, 111, 135), true  }; // gamepad #4 (ruby)
    default: return { RGB(255, 212, 92), false }; // single gamepad mode: legacy default look
    }
}

int RemapIcons_Count()
{
    return (int)(sizeof(g_icons) / sizeof(g_icons[0]));
}

const RemapIconDef& RemapIcons_Get(int idx)
{
    static_assert(sizeof(g_icons) / sizeof(g_icons[0]) > 0);
    const int n = RemapIcons_Count();
#ifndef HALLJOY_DISABLE_MIDI
    if (idx >= n && idx < n + static_cast<int>(halljoy::midi::kLastBinding)) {
        struct MidiGlyphs {
            std::array<std::wstring, halljoy::midi::kAddressCount> labels;
            std::array<RemapIconDef, halljoy::midi::kLastBinding> defs;
            MidiGlyphs() {
                for (unsigned a = 0; a < halljoy::midi::kAddressCount; ++a) {
                    labels[a] = halljoy::midi::NoteName(a % 128);
                    defs[a] = {labels[a].c_str(), BindingAction_Midi(a), RGB(178, 150, 240), false};
                }
                using namespace halljoy::midi;
                for (unsigned code = kShiftBinding; code <= kLastBinding; ++code) {
                    const wchar_t* label = code == kShiftBinding ? L"Shift" : code == kControlBinding ? L"Ctrl" : L"CC64";
                    defs[code - 1] = {label, BindingAction_Midi(code - 1), RGB(158, 194, 240), false};
                }
            }
        };
        static const MidiGlyphs midi;
        return midi.defs[static_cast<std::size_t>(idx - n)];
    }
#endif
    if (idx < 0)
        idx = 0;
    else if (idx >= n)
        idx = n - 1;
    return g_icons[idx];
}

static int Clamp255(int v)
{
    if (v < 0) return 0;
    if (v > 255) return 255;
    return v;
}

COLORREF RemapIcons_Brighten(COLORREF c, int add)
{
    return RGB(
        Clamp255((int)GetRValue(c) + add),
        Clamp255((int)GetGValue(c) + add),
        Clamp255((int)GetBValue(c) + add));
}

static Color GpColorFromColorRef(COLORREF c, BYTE a = 255)
{
    return Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

static void AddRoundRectPath(GraphicsPath& path, const RectF& r, float radius)
{
    float d = radius * 2.0f;
    if (d > r.Width)  d = r.Width;
    if (d > r.Height) d = r.Height;

    RectF arc(r.X, r.Y, d, d);

    path.AddArc(arc, 180, 90);
    arc.X = r.GetRight() - d;
    path.AddArc(arc, 270, 90);
    arc.Y = r.GetBottom() - d;
    path.AddArc(arc, 0, 90);
    arc.X = r.X;
    path.AddArc(arc, 90, 90);
    path.CloseFigure();
}

void RemapIcons_DrawGlyphAA(HDC hdc, const RECT& rc, int iconIdx, bool brightFill, float padRatio, int styleVariant)
{
    const RemapIconDef& def = RemapIcons_Get(iconIdx);
    const RemapIconStyle style = ResolveStyleVariant(styleVariant);
    COLORREF borderAccent = style.extendedAccent ? style.accent : CLR_INVALID;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustIconPaint && halljoy_remap_gamepad_icon_draw_v1(hdc, &rc,
            static_cast<uint32_t>(def.action), static_cast<uint32_t>(styleVariant), brightFill, padRatio))
        return;
#endif

    if (def.action == BindAction::Btn_A ||
        def.action == BindAction::Btn_B ||
        def.action == BindAction::Btn_X ||
        def.action == BindAction::Btn_Y)
    {
        RemapABXY_DrawGlyphAA(hdc, rc, def.label, def.color, brightFill, padRatio, borderAccent);
        return;
    }

    if (def.action == BindAction::Btn_Start || def.action == BindAction::Btn_Back)
    {
        RemapStartSelect_DrawGlyphAA(hdc, rc, def.action, def.color, brightFill, padRatio, borderAccent);
        return;
    }

    // Guide/Home icon (moved to remap_guide.*)
    if (def.action == BindAction::Btn_Guide)
    {
        RemapGuide_DrawGlyphAA(hdc, rc, brightFill, padRatio, style.accent);
        return;
    }

    if (def.action == BindAction::Btn_LB || def.action == BindAction::Btn_RB)
    {
        RemapBumpers_DrawGlyphAA(hdc, rc, def.action, def.color, brightFill, padRatio, borderAccent);
        return;
    }

    if (def.action == BindAction::Trigger_LT || def.action == BindAction::Trigger_RT)
    {
        RemapTriggers_DrawGlyphAA(hdc, rc, def.action, def.color, brightFill, padRatio, borderAccent);
        return;
    }

    if (def.action == BindAction::Btn_DU ||
        def.action == BindAction::Btn_DD ||
        def.action == BindAction::Btn_DL ||
        def.action == BindAction::Btn_DR)
    {
        RemapDpad_DrawGlyphAA(hdc, rc, def.action, style.accent, brightFill, padRatio);
        return;
    }

    bool isStick = (def.action == BindAction::Btn_LS || def.action == BindAction::Btn_RS);
    if (!isStick)
    {
        switch (def.action)
        {
        case BindAction::Axis_LX_Minus: case BindAction::Axis_LX_Plus:
        case BindAction::Axis_LY_Minus: case BindAction::Axis_LY_Plus:
        case BindAction::Axis_RX_Minus: case BindAction::Axis_RX_Plus:
        case BindAction::Axis_RY_Minus: case BindAction::Axis_RY_Plus:
            isStick = true;
            break;
        }
    }

    if (isStick)
    {
        RemapSticks_DrawGlyphAA(hdc, rc, def.action, style.accent, brightFill, padRatio);
        return;
    }

    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 2 || h <= 2) return;

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);

    RectF r((float)rc.left, (float)rc.top, (float)w, (float)h);

    padRatio = std::clamp(padRatio, 0.0f, 0.40f);
    float pad = std::max(1.0f, std::round(w * padRatio));

    RectF inner = r;
    inner.Inflate(-pad, -pad);

    COLORREF fillC = brightFill ? RemapIcons_Brighten(def.color, 15) : def.color;

    SolidBrush fill(GpColorFromColorRef(fillC, 255));
    Pen outline(GpColorFromColorRef(RGB(70, 70, 70), 255), 2.0f);

    if (def.round)
    {
        g.FillEllipse(&fill, inner);
        g.DrawEllipse(&outline, inner);
    }
    else
    {
        GraphicsPath path;
        AddRoundRectPath(path, inner, 10.0f);
        g.FillPath(&fill, &path);
        g.DrawPath(&outline, &path);
    }

    SolidBrush txt(Color(255, 20, 20, 20));
    StringFormat fmt;
    fmt.SetAlignment(StringAlignmentCenter);
    fmt.SetLineAlignment(StringAlignmentCenter);
    fmt.SetFormatFlags(StringFormatFlagsNoWrap);

    const auto midiAction = BindingAction_IsMidi(def.action);
    const auto pedal = midiAction && halljoy::midi::IsControlBinding(BindingAction_MidiAddress(def.action) + 1);
    float fs = std::min(w, h) * (pedal ? 0.22f : midiAction ? 0.29f : 0.38f);
    Font font(L"Segoe UI", fs, FontStyleBold, UnitPixel);
    g.DrawString(def.label, -1, &font, r, &fmt, &txt);
}
