// keyboard_keysettings_panel_graph.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "display_pacer.h"
#include <windows.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <vector>
#include <utility>
#include <functional>
#include <cwchar>
#include <string>
#if defined(HALLJOY_RUST_MAPPING)
#include <limits>
#include "test_thread_desktop.h"
#endif

#include <objidl.h>
#include <gdiplus.h>

#include "ui_language.h"
#include "keyboard_keysettings_panel_internal.h"
#include "keyboard_keysettings_panel.h"
#include "analog_key_codes.h"
#include "win_util.h"
#include "ui_theme.h"
#include "backend.h"
#include "backend_curve.h"

#include "curve_math.h"
#include "profile_runtime_gate.h"

using namespace Gdiplus;
#if defined(HALLJOY_RUST_MAPPING)
static bool g_rustCurveGraph = true;

static_assert(sizeof(HallJoyCurveGraphDefinition) == 48);
static_assert(sizeof(HallJoyCurveGraphMorph) == 100);
static_assert(sizeof(HallJoyCurveGraphPlan) == 2092);

void KeySettingsPanel_EnableRustGraph(bool enabled) { g_rustCurveGraph = enabled; }

static HallJoyCurveGraphBounds GraphBounds(const RectF& bounds)
{
    return {bounds.X, bounds.Y, bounds.Width, bounds.Height};
}
#endif

static int S(HWND hwnd, int px) { return WinUtil_ScalePx(hwnd, px); }
static constexpr const wchar_t* CONFIG_SCROLLY_PROP = L"DD_ConfigScrollY";

static int ParentScrollY(HWND parent)
{
    if (!parent) return 0;
    return (int)(INT_PTR)GetPropW(parent, CONFIG_SCROLLY_PROP);
}

// ----------------------------------------------------------------------------
// Drag state
// ----------------------------------------------------------------------------
enum class DragTarget : uint32_t { None, Start, End, C1, C2 };
#if defined(HALLJOY_RUST_MAPPING)
static_assert(static_cast<uint32_t>(DragTarget::None) == HallJoyCurveEditorNone);
static_assert(static_cast<uint32_t>(DragTarget::Start) == HallJoyCurveEditorStart);
static_assert(static_cast<uint32_t>(DragTarget::End) == HallJoyCurveEditorEnd);
static_assert(static_cast<uint32_t>(DragTarget::C1) == HallJoyCurveEditorFirstControl);
static_assert(static_cast<uint32_t>(DragTarget::C2) == HallJoyCurveEditorSecondControl);
#endif
static DragTarget g_drag = DragTarget::None;
static uint64_t g_dragProfileRevision=0;
static uint32_t g_dragCurveIdentity=0;
static uint32_t ActiveCurveIdentity() {
    if (!Ksp_EditingUniqueKey()) return 0xc0000000u | g_kspSelectedHid;
    unsigned pad=0,action=0;
    return KeySettingsPanel_ActiveBinding(&pad,&action)
        ?KeySettings_BindingCurveId(g_kspSelectedHid,pad,action):(0x80000000u|g_kspSelectedHid);
}

// ----------------------------------------------------------------------------

KeySettingsPanel_DragHint KeySettingsPanel_GetDragHint(float* outWeight01)
{
    if (outWeight01) *outWeight01 = 0.0f;

    KeyDeadzone ks = Ksp_GetVisualCurve();

    if (g_drag == DragTarget::C1)
    {
        if (outWeight01) *outWeight01 = std::clamp(ks.cp1_w, 0.0f, 1.0f);
        return KeySettingsPanel_DragHint::Cp1;
    }
    if (g_drag == DragTarget::C2)
    {
        if (outWeight01) *outWeight01 = std::clamp(ks.cp2_w, 0.0f, 1.0f);
        return KeySettingsPanel_DragHint::Cp2;
    }
    return KeySettingsPanel_DragHint::None;
}

static RECT GraphRectR(HWND parent)
{
    return ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).graph);
}

static RectF GraphRectF(HWND parent)
{
    const auto graph = GraphRectR(parent);
    return RectF(static_cast<float>(graph.left), static_cast<float>(graph.top),
        static_cast<float>(graph.right - graph.left), static_cast<float>(graph.bottom - graph.top));
}

bool KeySettingsPanel_GetGraphRect(HWND parent, RECT* outRc)
{
    if (!outRc) return false;
    *outRc = RECT{};
    if (!parent) return false;
    RECT r = GraphRectR(parent);
    int scrollY = ParentScrollY(parent);
    if (scrollY != 0) OffsetRect(&r, 0, -scrollY);
    InflateRect(&r, S(parent, 3), S(parent, 3));
    *outRc = r;
    return true;
}

// NEW: exact rect for the CP weight hint (drawn under the graph on Config page).
// Must match DrawCpWeightHintIfNeeded() in keyboard_subpages.cpp.
bool KeySettingsPanel_GetCpWeightHintRect(HWND parent, RECT* outRc)
{
    if (!outRc) return false;
    *outRc = RECT{};
    if (!parent) return false;

    RECT r = ConfigNativeRect(KeySettingsPanel_GetEditorLayout(parent).weight);
    OffsetRect(&r, 0, -ParentScrollY(parent));
    InflateRect(&r, S(parent, 4), S(parent, 4)); // cover AA edges
    *outRc = r;
    return true;
}

static void InvalidateCpHint(HWND parent)
{
    RECT r{};
    if (KeySettingsPanel_GetCpWeightHintRect(parent, &r))
        InvalidateRect(parent, &r, FALSE);
}

static float GraphPadPxFromSize(float w, float h)
{
    float s = std::min(w, h);
    return std::clamp(s * 0.045f, 5.0f, 11.0f);
}

static RectF GraphInnerFromBounds(const RectF& outer)
{
    float pad = GraphPadPxFromSize(outer.Width, outer.Height);
    RectF inner = outer;
    inner.Inflate(-pad, -pad);
    if (inner.Width < 10.0f) inner.Width = 10.0f;
    if (inner.Height < 10.0f) inner.Height = 10.0f;
    return inner;
}

// ---------------- Info label ----------------
static std::wstring g_lastInfoText;

static void SetStaticText_NoFlicker(HWND hStatic, const wchar_t* text)
{
    if (!hStatic) return;
    // Updating a hidden backing label must not make it visible.
    SetWindowTextW(hStatic, text ? text : L"");
    if (IsWindowVisible(hStatic))
        RedrawWindow(hStatic, nullptr, nullptr, RDW_INVALIDATE | RDW_NOERASE);
}

static float EvalLinear(float x, const KeyDeadzone& ks)
{
    float x0 = ks.low;
    float x3 = ks.high;
    float x1 = std::clamp(ks.cp1_x, x0, x3);
    float x2 = std::clamp(ks.cp2_x, x1, x3);

    float y0 = ks.antiDeadzone;
    float y1 = ks.cp1_y;
    float y2 = ks.cp2_y;
    float y3 = ks.outputCap;

    if (x <= x0) return y0;
    if (x >= x3) return y3;

    if (x <= x1)
    {
        if (x1 <= x0 + 1e-5f) return y0;
        float t = (x - x0) / (x1 - x0);
        return y0 + (y1 - y0) * t;
    }
    else if (x <= x2)
    {
        if (x2 <= x1 + 1e-5f) return y1;
        float t = (x - x1) / (x2 - x1);
        return y1 + (y2 - y1) * t;
    }
    else
    {
        if (x3 <= x2 + 1e-5f) return y2;
        float t = (x - x2) / (x3 - x2);
        return y2 + (y3 - y2) * t;
    }
}

static void ComputeYMinMaxLegacy(const KeyDeadzone& ks, float& outYMin, float& outYMax)
{
    if (ks.curveMode == 1) // Linear
    {
        outYMin = std::min({ ks.antiDeadzone, ks.outputCap, ks.cp1_y, ks.cp2_y });
        outYMax = std::max({ ks.antiDeadzone, ks.outputCap, ks.cp1_y, ks.cp2_y });
    }
    else
    {
        CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(ks);
        float yMin = 1.0f;
        float yMax = 0.0f;
        constexpr int N = 160;
        for (int i = 0; i <= N; ++i)
        {
            float t = (float)i / (float)N;
            CurveMath::Vec2 p = CurveMath::EvalRationalBezier(c, t);
            yMin = std::min(yMin, p.y);
            yMax = std::max(yMax, p.y);
        }
        outYMin = yMin;
        outYMax = yMax;
    }
    outYMin = std::clamp(outYMin, 0.0f, 1.0f);
    outYMax = std::clamp(outYMax, 0.0f, 1.0f);
    if (outYMax < outYMin) std::swap(outYMin, outYMax);
}

static void ComputeYMinMax(const KeyDeadzone& ks, float& outYMin, float& outYMax)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph) {
        const auto definition = GraphDefinition(ks);
        HallJoyCurveGraphRange range;
        halljoy_curve_graph_range(&definition, &range);
        outYMin = range.min;
        outYMax = range.max;
        return;
    }
#endif
    ComputeYMinMaxLegacy(ks, outYMin, outYMax);
}

static void BuildInfoText(const KeyDeadzone& ks, wchar_t out[256])
{
    auto pct = [](float f) { return f * 100.0f; };
    float shownAnti = 0.0f, shownCap = 1.0f;
    ComputeYMinMax(ks, shownAnti, shownCap);

    if (!Ksp_IsKeySelected())
        swprintf_s(out, 256, UiText(L"Global | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%"),
            pct(ks.low), pct(ks.high), pct(shownAnti), pct(shownCap));
    else if (!Ksp_EditingUniqueKey())
        swprintf_s(out, 256, UiText(L"Editing Global via Key 0x%02X | Min: %.1f%% | Max: %.1f%%"),
            g_kspSelectedHid, pct(shownAnti), pct(shownCap));
    else
        swprintf_s(out, 256, UiText(L"Key 0x%02X | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%"),
            g_kspSelectedHid, pct(ks.low), pct(ks.high), pct(shownAnti), pct(shownCap));
}

static void UpdateInfoLabelIfNeeded(bool force)
{
    if (!g_kspTxtInfo) return;
    KeyDeadzone ks = Ksp_GetActiveSettings();
    wchar_t buf[256]{};
    BuildInfoText(ks, buf);
    if (!force && g_lastInfoText == buf) return;
    g_lastInfoText = buf;
    SetStaticText_NoFlicker(g_kspTxtInfo, buf);
}

// ---------------- Stable evaluation for marker (y(x)) ----------------
static float Clamp01(float v) { return std::clamp(v, 0.0f, 1.0f); }

static float SampleSmoothY_Stable(const KeyDeadzone& ks, float x01)
{
    x01 = Clamp01(x01);

    CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(ks);

    // Dense sampling in t
    constexpr int M = 700;
    float xs[M + 1];
    float ys[M + 1];

    for (int i = 0; i <= M; ++i)
    {
        float t = (float)i / (float)M;
        CurveMath::Vec2 p = CurveMath::EvalRationalBezier(c, t);
        xs[i] = Clamp01(p.x);
        ys[i] = Clamp01(p.y);
    }

    // Enforce non-decreasing x to make inverse stable
    for (int i = 1; i <= M; ++i)
        if (xs[i] < xs[i - 1]) xs[i] = xs[i - 1];

    // Binary search for x01
    int lo = 0, hi = M;
    while (lo < hi)
    {
        int mid = (lo + hi) / 2;
        if (xs[mid] < x01) lo = mid + 1;
        else hi = mid;
    }
    int j = lo;

    if (j <= 0) return ys[0];
    if (j >= M) return ys[M];

    float x0 = xs[j - 1], x1 = xs[j];
    float y0 = ys[j - 1], y1 = ys[j];

    float denom = (x1 - x0);
    if (std::fabs(denom) < 1e-7f)
        return y1;

    float t = (x01 - x0) / denom;
    t = Clamp01(t);
    return y0 + (y1 - y0) * t;
}

// ---------------- Graph drawing helpers ----------------
static Color GpFromColorRef(COLORREF c, BYTE a = 255)
{
    return Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

static void DrawHandle(Graphics& g, PointF p, float r, Color fill, Color outline, float stroke = 1.0f)
{
    SolidBrush brush(fill);
    Pen pen(outline, stroke);
    g.FillEllipse(&brush, p.X - r, p.Y - r, r * 2, r * 2);
    g.DrawEllipse(&pen, p.X - r, p.Y - r, r * 2, r * 2);
}

static float LegacyMorphEase(DWORD elapsed, DWORD duration)
{
    float t = duration > 0 ? (float)elapsed / (float)duration : 1.0f;
    t = std::clamp(t, 0.0f, 1.0f);
    const float e = t < 0.5f ? 4.0f * t * t * t : 1.0f - powf(-2.0f * t + 2.0f, 3.0f) / 2.0f;
    return std::clamp(e, 0.0f, 1.0f);
}

static float MorphEase01()
{
    if (!g_kspMorph.running) return 1.0f;
    const DWORD elapsed = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds()) - g_kspMorph.startTick;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph) return halljoy_curve_graph_ease(elapsed, g_kspMorph.durationMs);
#endif
    return LegacyMorphEase(elapsed, g_kspMorph.durationMs);
}

// ---------------- Morph evaluation as parametric curve (no inverse y(x)) ----------------
static CurveMath::Vec2 EvalLinearPolylinePointT(const KeyDeadzone& ks, float t)
{
    t = Clamp01(t);

    CurveMath::Vec2 p0{ ks.low, ks.antiDeadzone };
    CurveMath::Vec2 p1{ ks.cp1_x, ks.cp1_y };
    CurveMath::Vec2 p2{ ks.cp2_x, ks.cp2_y };
    CurveMath::Vec2 p3{ ks.high, ks.outputCap };

    auto dist = [](const CurveMath::Vec2& a, const CurveMath::Vec2& b) -> float {
        float dx = b.x - a.x;
        float dy = b.y - a.y;
        return std::sqrt(dx * dx + dy * dy);
        };
    auto lerp = [](const CurveMath::Vec2& a, const CurveMath::Vec2& b, float u) -> CurveMath::Vec2 {
        return CurveMath::Vec2{ a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u };
        };

    float d01 = dist(p0, p1);
    float d12 = dist(p1, p2);
    float d23 = dist(p2, p3);
    float total = d01 + d12 + d23;
    if (total < 1e-6f) return p0;

    float s = t * total;

    if (s <= d01 && d01 > 1e-6f) return lerp(p0, p1, s / d01);
    s -= d01;
    if (s <= d12 && d12 > 1e-6f) return lerp(p1, p2, s / d12);
    s -= d12;
    if (d23 > 1e-6f) return lerp(p2, p3, s / d23);
    return p3;
}

static CurveMath::Vec2 EvalCurvePointT(const KeyDeadzone& ks, float t)
{
    t = Clamp01(t);
    if (ks.curveMode == 1)
        return EvalLinearPolylinePointT(ks, t);

    CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(ks);
    return CurveMath::EvalRationalBezier(c, t);
}

static void BuildCurvePathLegacy(GraphicsPath& curvePath, const RectF& inner,
    const KeyDeadzone& ks, const KeyDeadzone& from, const KeyDeadzone& to,
    bool isMorphing, float ease, float& yMin, float& yMax)
{
    yMin = 0.0f;
    yMax = 1.0f;

    if (isMorphing)
    {
        // Parametric morph sampling eliminates staircase artifacts at extreme weights
        constexpr int N = 260;
        std::vector<PointF> pts;
        pts.reserve(N);

        yMin = 1.0f;
        yMax = 0.0f;

        auto toScr = [&](float x, float y) -> PointF {
            x = std::clamp(x, 0.0f, 1.0f);
            y = std::clamp(y, 0.0f, 1.0f);
            return PointF(inner.X + x * inner.Width, inner.GetBottom() - y * inner.Height);
            };

        for (int i = 0; i < N; ++i)
        {
            float t = (float)i / (float)(N - 1);

            CurveMath::Vec2 a = EvalCurvePointT(from, t);
            CurveMath::Vec2 b = EvalCurvePointT(to, t);

            CurveMath::Vec2 p{
                a.x + (b.x - a.x) * ease,
                a.y + (b.y - a.y) * ease
            };

            p.x = std::clamp(p.x, 0.0f, 1.0f);
            p.y = std::clamp(p.y, 0.0f, 1.0f);

            yMin = std::min(yMin, p.y);
            yMax = std::max(yMax, p.y);

            pts.push_back(toScr(p.x, p.y));
        }

        if ((int)pts.size() >= 2)
            curvePath.AddLines(pts.data(), (INT)pts.size());
    }
    else
    {
        ComputeYMinMaxLegacy(ks, yMin, yMax);

        auto toScr = [&](float x, float y) -> PointF {
            x = std::clamp(x, 0.0f, 1.0f);
            y = std::clamp(y, 0.0f, 1.0f);
            return PointF(inner.X + x * inner.Width, inner.GetBottom() - y * inner.Height);
            };

        if (ks.curveMode == 1) // Linear
        {
            PointF p0 = toScr(ks.low, ks.antiDeadzone);
            PointF p3 = toScr(ks.high, ks.outputCap);
            PointF p1 = toScr(ks.cp1_x, ks.cp1_y);
            PointF p2 = toScr(ks.cp2_x, ks.cp2_y);
            std::vector<PointF> pts = { p0, p1, p2, p3 };
            curvePath.AddLines(pts.data(), (INT)pts.size());
        }
        else // Smooth
        {
            CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(ks);
            constexpr int N = 220;
            std::vector<PointF> pts;
            pts.reserve(N + 1);
            for (int i = 0; i <= N; ++i)
            {
                float t = (float)i / (float)N;
                CurveMath::Vec2 p = CurveMath::EvalRationalBezier(c, t);
                pts.push_back(toScr(p.x, p.y));
            }
            if ((int)pts.size() >= 2)
                curvePath.AddLines(pts.data(), (INT)pts.size());
        }
    }

}

static void BuildCurvePath(GraphicsPath& curvePath, const RectF& inner,
    const KeyDeadzone& ks, bool morphing, float& yMin, float& yMax)
{
    const float ease = morphing ? MorphEase01() : 1.0f;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph) {
        const auto definition = GraphDefinition(ks);
        HallJoyCurveGraphMorph morph;
        if (morphing) morph = {GraphDefinition(g_kspMorph.fromKs), GraphDefinition(g_kspMorph.toKs), ease};
        HallJoyCurveGraphPlan plan;
        halljoy_curve_graph_plan(&definition, GraphBounds(inner), morphing ? &morph : nullptr, &plan);
        yMin = plan.range.min;
        yMax = plan.range.max;
        PointF points[HallJoyCurveGraphMaxPoints];
        for (uint32_t i = 0; i < plan.count; ++i)
            points[i] = PointF(plan.points[i].x, plan.points[i].y);
        curvePath.AddLines(points, static_cast<INT>(plan.count));
        return;
    }
#endif
    BuildCurvePathLegacy(curvePath, inner, ks, g_kspMorph.fromKs, g_kspMorph.toKs, morphing, ease, yMin, yMax);
}

static bool SameKs2(const KeyDeadzone& a, const KeyDeadzone& b);

static void CloseCurveArea(GraphicsPath& fill, const GraphicsPath& curve,
    const RectF& active, float baselineY)
{
    fill.AddPath(&curve, FALSE);
    fill.AddLine(active.GetRight(), baselineY, active.X, baselineY);
    fill.CloseFigure();
}

static void FillCurveArea(Graphics& g, const RectF& inner, const GraphicsPath& curvePath,
    const RectF& activeRect, float baselineY, Color top, Color bottom)
{
    GraphicsPath fillPath;
    CloseCurveArea(fillPath, curvePath, activeRect, baselineY);
    LinearGradientBrush gradient(inner,top,bottom,LinearGradientModeVertical);
    g.FillPath(&gradient,&fillPath);
}

static void RenderBackgroundCurves(Graphics& g, const RectF& inner,
    const std::vector<KeyDeadzone>& curves)
{
    const auto state=g.Save();
    g.SetClip(inner,CombineModeIntersect);
    // Full translucent graphs behind the active curve; no extra handles or zones.
    Pen pen(Color(75,255,190,85),1.35f);
    for(size_t i=0;i<curves.size();++i) {
        // Repeated identical assignments must not accumulate into a bright line.
        if(std::any_of(curves.begin(),curves.begin()+i,
            [&](const auto& previous){return SameKs2(previous,curves[i]);}))continue;
        GraphicsPath path;
        float yMin=0,yMax=1;
        BuildCurvePath(path,inner,curves[i],false,yMin,yMax);
        const float xLow=inner.X+inner.Width*std::clamp(curves[i].low,0.0f,1.0f);
        const float xHigh=inner.X+inner.Width*std::clamp(curves[i].high,0.0f,1.0f);
        const RectF area(std::min(xLow,xHigh),inner.Y,std::fabs(xHigh-xLow),inner.Height);
        const float baseline=inner.GetBottom()-inner.Height*std::clamp(yMin,0.0f,1.0f);
        FillCurveArea(g,inner,path,area,baseline,Color(48,255,170,0),Color(6,255,170,0));
        g.DrawPath(&pen,&path);
    }
    g.Restore(state);
}

static void SetupPlotGraphics(Graphics& g);

struct CurvePaletteSurface
{
    HDC dc = nullptr;
    int width = 0;
    int height = 0;
    COLORREF color = 0;
};

static bool RenderGraphContent(Graphics& g, const RectF& inner, const KeyDeadzone& ks,
    bool isMorphing, const std::vector<KeyDeadzone>& backgrounds, COLORREF color = RGB(255, 170, 0),
    CurvePaletteSurface alternate = {})
{
    GraphicsPath curvePath;
    float yMin=0,yMax=1;
    BuildCurvePath(curvePath,inner,ks,isMorphing,yMin,yMax);
    yMin = std::clamp(yMin, 0.0f, 1.0f);
    yMax = std::clamp(yMax, 0.0f, 1.0f);
    if (yMax < yMin) std::swap(yMin, yMax);

    // Deadzones (gray areas)
    float xLow = inner.X + inner.Width * std::clamp(ks.low, 0.0f, 1.0f);
    float xHigh = inner.X + inner.Width * std::clamp(ks.high, 0.0f, 1.0f);

    float yMinScr = inner.GetBottom() - inner.Height * yMin;
    float yMaxScr = inner.GetBottom() - inner.Height * yMax;

    {
        SolidBrush zoneBrush(Color(40, 200, 200, 200));

        if (xLow > inner.X) g.FillRectangle(&zoneBrush, inner.X, inner.Y, xLow - inner.X, inner.Height);
        if (xHigh < inner.GetRight()) g.FillRectangle(&zoneBrush, xHigh, inner.Y, inner.GetRight() - xHigh, inner.Height);

        if (yMin > 0.0f) g.FillRectangle(&zoneBrush, inner.X, yMinScr, inner.Width, inner.GetBottom() - yMinScr);
        if (yMax < 1.0f) g.FillRectangle(&zoneBrush, inner.X, inner.Y, inner.Width, yMaxScr - inner.Y);
    }

    // Siblings use the full common plot, independently of the active deadzones.
    // Active fill/outline are drawn last; the selected curve keeps its normal color.
    RenderBackgroundCurves(g,inner,backgrounds);

    // Clip curve+fill to ACTIVE area so it doesn't render inside gray zones
    RectF activeRect;
    {
        float left = std::min(xLow, xHigh);
        float right = std::max(xLow, xHigh);
        float top = std::min(yMaxScr, yMinScr);
        float bottom = std::max(yMaxScr, yMinScr);

        activeRect = RectF(left, top, std::max(0.0f, right - left), std::max(0.0f, bottom - top));
        if (activeRect.Width < 1.0f || activeRect.Height < 1.0f)
            activeRect = inner;
    }

    GraphicsPath fillPath;
    CloseCurveArea(fillPath, curvePath, activeRect, yMinScr);
    const auto drawActive = [&](Graphics& graphics, const Color& tint) {
        const auto state = graphics.Save();
        graphics.SetClip(activeRect, CombineModeIntersect);
        const Color top(200, tint.GetR(), tint.GetG(), tint.GetB());
        const Color bottom(25, tint.GetR(), tint.GetG(), tint.GetB());
        LinearGradientBrush gradient(inner, top, bottom, LinearGradientModeVertical);
        graphics.FillPath(&gradient, &fillPath);
        Pen line(top, 3.0f);
        graphics.DrawPath(&line, &curvePath);
        graphics.Restore(state);
    };
    bool alternateReady = false;
    if (alternate.dc)
    {
        // Copy the same backdrop before drawing either palette of the active curve.
        const HDC backdrop = g.GetHDC();
        if (backdrop)
        {
            alternateReady = BitBlt(alternate.dc, 0, 0, alternate.width, alternate.height,
                backdrop, 0, 0, SRCCOPY) != FALSE;
            g.ReleaseHDC(backdrop);
        }
    }
    drawActive(g, GpFromColorRef(color));
    if (alternateReady)
    {
        Graphics opposite(alternate.dc);
        SetupPlotGraphics(opposite);
        drawActive(opposite, GpFromColorRef(alternate.color));
    }
    return alternateReady;
}

// ----------------------------------------------------------------------------
// Graph Cache (struct + global + ensure/free)
// ----------------------------------------------------------------------------
struct GraphCache
{
    HDC memDC = nullptr;
    HBITMAP bmp = nullptr;
    HBITMAP oldBmp = nullptr;
#if defined(HALLJOY_RUST_MAPPING)
    void* rustBitmap = nullptr;
    void* alternateBitmap = nullptr;
    bool alternateValid = false;
#endif

    int w = 0;
    int h = 0;
    bool valid = false;

    KeyDeadzone lastKs{};
    KspGraphMode lastMode{};
    bool lastMorphing = false; // avoid keeping last morph frame into static
    std::vector<KeyDeadzone> lastBackgrounds;
};

static GraphCache g_cache;
#if defined(HALLJOY_RUST_MAPPING)
static GraphCache g_plotBackground;
static GraphCache g_mouseGraph;
#endif

static void GraphCache_Free(GraphCache& cache = g_cache)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (cache.alternateBitmap)
    {
        halljoy_curve_graph_bitmap_destroy(cache.alternateBitmap);
        cache.alternateBitmap = nullptr;
    }
    cache.alternateValid = false;
    if (cache.rustBitmap)
    {
        halljoy_curve_graph_bitmap_destroy(cache.rustBitmap);
        cache.rustBitmap = nullptr;
        cache.memDC = nullptr;
    }
#endif
    if (cache.memDC)
    {
        if (cache.oldBmp)
        {
            SelectObject(cache.memDC, cache.oldBmp);
            cache.oldBmp = nullptr;
        }
        if (cache.bmp)
        {
            DeleteObject(cache.bmp);
            cache.bmp = nullptr;
        }
        DeleteDC(cache.memDC);
        cache.memDC = nullptr;
    }

    cache.w = 0;
    cache.h = 0;
    cache.valid = false;

    cache.lastKs = KeyDeadzone{};
    cache.lastMode = KspGraphMode::SmoothBezier;
    cache.lastMorphing = false;
    cache.lastBackgrounds.clear();
}

static bool GraphCache_Ensure(int w, int h, GraphCache& cache = g_cache)
{
    if (w <= 1 || h <= 1) return false;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        if (cache.rustBitmap && cache.w == w && cache.h == h) return true;
        if (cache.memDC && !cache.rustBitmap) GraphCache_Free(cache);
        if (const auto dc = halljoy_curve_graph_bitmap_prepare(&cache.rustBitmap, w, h))
        {
            cache.memDC = static_cast<HDC>(dc);
            cache.w = w;
            cache.h = h;
            cache.valid = false;
            return true;
        }
    }
    if (cache.rustBitmap) GraphCache_Free(cache);
#endif

    if (!cache.memDC)
    {
        cache.memDC = CreateCompatibleDC(nullptr);
        if (!cache.memDC) return false;
    }

    if (!cache.bmp || cache.w != w || cache.h != h)
    {
        if (cache.oldBmp)
        {
            SelectObject(cache.memDC, cache.oldBmp);
            cache.oldBmp = nullptr;
        }
        if (cache.bmp)
        {
            DeleteObject(cache.bmp);
            cache.bmp = nullptr;
        }

        HDC screen = GetDC(nullptr);
        if (!screen) return false;

        HBITMAP newBmp = CreateCompatibleBitmap(screen, w, h);
        ReleaseDC(nullptr, screen);

        if (!newBmp) return false;

        cache.bmp = newBmp;
        cache.oldBmp = (HBITMAP)SelectObject(cache.memDC, cache.bmp);

        cache.w = w;
        cache.h = h;
        cache.valid = false;
    }

    return (cache.memDC && cache.bmp);
}

struct SelectionHandleLayer { KeyDeadzone settings; float opacity; };
struct SelectionFade {
    bool running=false;
    ULONGLONG started=0;
    uint16_t hid=0;
    uint64_t revision=0;
    GraphCache from;
    std::vector<SelectionHandleLayer> handles;
};
static SelectionFade g_selectionFade;
#if defined(HALLJOY_ANALOG_SIMULATOR)
static bool g_selectionTestClock=false;
static ULONGLONG g_selectionTestNow=0;
#endif
static ULONGLONG SelectionNow() {
#if defined(HALLJOY_ANALOG_SIMULATOR)
    if(g_selectionTestClock)return g_selectionTestNow;
#endif
    return GetTickCount64();
}
void Ksp_GraphCancelSelectionFade() {
    g_selectionFade.running=false;
    GraphCache_Free(g_selectionFade.from);
    g_selectionFade.handles.clear();
}
static float SelectionProgress() {
    if(!g_selectionFade.running)return 1;
    if(g_selectionFade.hid!=g_kspSelectedHid ||
        g_selectionFade.revision!=halljoy::profile_runtime::revision.load(std::memory_order_acquire) ||
        !KeySettingsPanel_ActiveBinding(nullptr,nullptr)) {
        Ksp_GraphCancelSelectionFade();return 1;
    }
    const float t=std::min(1.f,float(SelectionNow()-g_selectionFade.started)/220.f);
    if(t>=1){Ksp_GraphCancelSelectionFade();return 1;}
    return t*t*(3.f-2.f*t);
}
bool Ksp_GraphSelectionFadeRunning() { SelectionProgress();return g_selectionFade.running; }

// ---------------- Comparison Helper ----------------
static bool NearlyEq2(float a, float b, float eps = 1e-5f) { return std::fabs(a - b) <= eps; }

static bool SameKs2(const KeyDeadzone& a, const KeyDeadzone& b)
{
    return a.useUnique == b.useUnique &&
        a.invert == b.invert &&
        a.curveMode == b.curveMode &&
        NearlyEq2(a.low, b.low) &&
        NearlyEq2(a.high, b.high) &&
        NearlyEq2(a.antiDeadzone, b.antiDeadzone) &&
        NearlyEq2(a.outputCap, b.outputCap) &&
        NearlyEq2(a.cp1_x, b.cp1_x) &&
        NearlyEq2(a.cp1_y, b.cp1_y) &&
        NearlyEq2(a.cp2_x, b.cp2_x) &&
        NearlyEq2(a.cp2_y, b.cp2_y) &&
        NearlyEq2(a.cp1_w, b.cp1_w) &&
        NearlyEq2(a.cp2_w, b.cp2_w);
}

// ----------------------------------------------------------------------------
// RenderGraphToDC
// ----------------------------------------------------------------------------
static void RenderPlotBackground(Graphics& g, const RectF& bounds, const RectF& inner)
{
    // Outer background
    {
        SolidBrush bg(Color(255, 16, 16, 16));
        g.FillRectangle(&bg, bounds);
    }

    // Inner plot background
    {
        SolidBrush plotBg(Color(255, 28, 28, 28));
        g.FillRectangle(&plotBg, inner);
    }

    // Frame
    {
        Pen frame(Color(90, 255, 255, 255), 1.0f);
        g.DrawRectangle(&frame, inner);
    }

    // Grid
    {
        Pen grid(Color(22, 255, 255, 255), 1.0f);
        grid.SetDashStyle(DashStyleDot);

        for (int i = 1; i < 4; ++i)
        {
            float x = inner.X + inner.Width * (float)i / 4.0f;
            g.DrawLine(&grid, PointF(x, inner.Y), PointF(x, inner.GetBottom()));
        }
        for (int i = 1; i < 4; ++i)
        {
            float y = inner.Y + inner.Height * (float)i / 4.0f;
            g.DrawLine(&grid, PointF(inner.X, y), PointF(inner.GetRight(), y));
        }
    }

}

static void SetupPlotGraphics(Graphics& g)
{
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    g.SetCompositingQuality(CompositingQualityHighQuality);
    g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
}

static void RenderGraphToDC(HDC dc, int w, int h, const KeyDeadzone& ks, bool morphing,
    const std::vector<KeyDeadzone>& backgrounds, bool useBackdrop = true, COLORREF color = RGB(255, 170, 0),
    GraphCache* cache = nullptr, COLORREF highlight = 0)
{
    if (!dc || w <= 1 || h <= 1) return;

    const RectF bounds(0.0f, 0.0f, static_cast<float>(w), static_cast<float>(h));
    const RectF inner = GraphInnerFromBounds(bounds);
    bool backgroundReady = false;
    CurvePaletteSurface alternate{};
#if defined(HALLJOY_RUST_MAPPING)
    if (cache && cache->rustBitmap)
    {
        const auto oppositeDC = halljoy_curve_graph_bitmap_prepare(&cache->alternateBitmap, w, h);
        alternate = {static_cast<HDC>(oppositeDC), w, h, highlight};
    }
    if (useBackdrop && g_rustCurveGraph && GraphCache_Ensure(w, h, g_plotBackground))
    {
        if (!g_plotBackground.valid)
        {
            Graphics background(g_plotBackground.memDC);
            SetupPlotGraphics(background);
            RenderPlotBackground(background, bounds, inner);
            g_plotBackground.valid = true;
        }
        backgroundReady = BitBlt(dc, 0, 0, w, h, g_plotBackground.memDC, 0, 0, SRCCOPY) != FALSE;
    }
#else
    (void)useBackdrop;
    (void)cache;
    (void)highlight;
#endif
    bool alternateReady;
    {
        Graphics g(dc);
        SetupPlotGraphics(g);
        if (!backgroundReady) RenderPlotBackground(g, bounds, inner);
        alternateReady = RenderGraphContent(g, inner, ks, morphing, backgrounds, color, alternate);
    }
#if defined(HALLJOY_RUST_MAPPING)
    if (cache) cache->alternateValid = alternateReady;
#endif
    if (alternateReady) GdiFlush();
}

// ----------------------------------------------------------------------------
// Live Marker
// ----------------------------------------------------------------------------
static PointF LegacyMarkerPoint(const RectF& inner, const KeyDeadzone& ks,
    const KeyDeadzone& from, const KeyDeadzone& to, bool morphing, float ease, float raw, float out)
{
    raw = std::clamp(raw, 0.0f, 1.0f);
    out = std::clamp(out, 0.0f, 1.0f);

    float x = ks.invert ? (1.0f - raw) : raw;
    x = std::clamp(x, 0.0f, 1.0f);

    auto evalExactY = [&](const KeyDeadzone& one) -> float
    {
        if (one.curveMode == 1)
            return EvalLinear(x, one);
        CurveMath::Curve01 c = CurveMath::FromKeyDeadzone(one);
        float y = CurveMath::EvalRationalYForX(c, x, 24);
        if (!std::isfinite(y))
            y = SampleSmoothY_Stable(one, x);
        return y;
    };

    float yCurve = 0.0f;
    if (morphing)
    {
        float y1 = evalExactY(from);
        float y2 = evalExactY(to);
        yCurve = y1 + (y2 - y1) * ease;
    }
    else
    {
        yCurve = evalExactY(ks);
    }

    // Backend output is authoritative, but it's quantized to milli-units.
    // Near the top edge this can snap to 100% one step early, so keep the
    // marker on the exact curve until x reaches the high endpoint.
    float y = out;
    if (!std::isfinite(y))
    {
        y = yCurve;
    }
    else
    {
        float xHigh = std::clamp(ks.high, 0.0f, 1.0f);
        if (y >= 0.9995f && x < (xHigh - 0.0005f))
            y = std::min(y, yCurve);
    }
    y = std::clamp(y, 0.0f, 1.0f);

    return PointF(inner.X + x * inner.Width, inner.GetBottom() - y * inner.Height);

}

static PointF MarkerPoint(const RectF& inner, const KeyDeadzone& ks, bool morphing, float raw, float out)
{
    const float ease = morphing ? MorphEase01() : 1.0f;
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph) {
        const auto definition = GraphDefinition(ks);
        HallJoyCurveGraphMorph morph;
        if (morphing) morph = {GraphDefinition(g_kspMorph.fromKs), GraphDefinition(g_kspMorph.toKs), ease};
        HallJoyCurveGraphPoint point;
        halljoy_curve_graph_marker(&definition, GraphBounds(inner), morphing ? &morph : nullptr, raw, out, &point);
        return PointF(point.x, point.y);
    }
#endif
    return LegacyMarkerPoint(inner, ks, g_kspMorph.fromKs, g_kspMorph.toKs, morphing, ease, raw, out);
}

KeySettingsPanel_MarkerSample KeySettingsPanel_GetMarkerSample()
{
    const auto hid = g_kspSelectedHid;
    if (halljoy::keycode::IsSupported(hid))
        return {hid, BackendUI_GetRawDepth(hid), BackendUI_GetAnalogDepth(hid)};
    return {0, BackendUI_GetDeepestKeyRawDepth(), 0};
}

static PointF LiveMarkerPoint(const RectF& inner, const KeyDeadzone& ks, bool morphing,
    const KeySettingsPanel_MarkerSample& sample)
{
    const float raw = sample.raw;
    if (!sample.selectedHid)
    {
        // HID zero selects the global response, even if the deepest key has an override.
        return MarkerPoint(inner, ks, morphing, raw, BackendCurve_ApplyByHid(0, raw));
    }
    const float output = KeySettingsPanel_ActiveBinding(nullptr, nullptr)
        ? KeySettingsPanel_ApplySelectedCurve(raw) : sample.output;
    return MarkerPoint(inner, ks, morphing, raw, output);
}

static void DrawCurveMarker(Graphics& g, const RectF& inner, PointF p, COLORREF accent)
{

    {
        Pen vx(Color(70, 255, 255, 255), 1.0f);
        vx.SetDashStyle(DashStyleDot);
        g.DrawLine(&vx, PointF(p.X, inner.Y), PointF(p.X, inner.GetBottom()));
        Pen hy(Color(60, 255, 255, 255), 1.0f);
        hy.SetDashStyle(DashStyleDot);
        g.DrawLine(&hy, PointF(inner.X, p.Y), PointF(inner.GetRight(), p.Y));
    }

    {
        Color fill = GpFromColorRef(accent, 255);
        Color ring = Color(255, 20, 20, 20);
        float rOuter = 5.6f;
        float rInner = 3.2f;
        SolidBrush brFill(fill);
        SolidBrush brInner(Color(255, 255, 255, 255));
        Pen penRing(ring, 1.5f);
        g.FillEllipse(&brFill, p.X - rOuter, p.Y - rOuter, rOuter * 2, rOuter * 2);
        g.DrawEllipse(&penRing, p.X - rOuter, p.Y - rOuter, rOuter * 2, rOuter * 2);
        g.FillEllipse(&brInner, p.X - rInner, p.Y - rInner, rInner * 2, rInner * 2);
    }
}

struct LiveCurveSpot
{
    PointF point;
    float input = 0.0f;
};

#if defined(HALLJOY_RUST_MAPPING)
static void DrawCurveTint(HDC dc, const RECT& frame, float plotHeight, const GraphCache& cache,
    const LiveCurveSpot& spot)
{
    if (!cache.alternateValid || !cache.rustBitmap || cache.w != frame.right - frame.left ||
        cache.h != frame.bottom - frame.top)
        return;

    halljoy_curve_graph_paint_tint_v1(dc, &frame, plotHeight,
        {spot.point.X - frame.left, spot.point.Y - frame.top}, spot.input,
        cache.rustBitmap, cache.alternateBitmap);
}
#endif

// ---------------- Mouse interaction ----------------

static std::array<PointF, 4> LegacyHandlePositions(const RectF& plot, const KeyDeadzone& ks)
{
    auto project = [&](float x, float y) {
        return PointF(plot.X + x * plot.Width, plot.GetBottom() - y * plot.Height);
    };
    return {project(ks.low, ks.antiDeadzone), project(ks.cp1_x, ks.cp1_y),
        project(ks.cp2_x, ks.cp2_y), project(ks.high, ks.outputCap)};
}

static std::array<PointF, 4> CurveHandlePositions(const RectF& plot, const KeyDeadzone& ks)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        const auto definition = GraphDefinition(ks);
        HallJoyCurveGraphPoint points[4];
        halljoy_curve_editor_handles(&definition, GraphBounds(plot), points);
        return {PointF(points[0].x, points[0].y), PointF(points[1].x, points[1].y),
            PointF(points[2].x, points[2].y), PointF(points[3].x, points[3].y)};
    }
#endif
    return LegacyHandlePositions(plot, ks);
}

static DragTarget CurveHandleAt(const RectF& plot, const KeyDeadzone& ks, POINT cursor, float radius)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        const auto definition = GraphDefinition(ks);
        return static_cast<DragTarget>(halljoy_curve_editor_hit(&definition, GraphBounds(plot),
            {static_cast<float>(cursor.x), static_cast<float>(cursor.y)}, radius));
    }
#endif
    const auto [start, first, second, end] = CurveHandlePositions(plot, ks);
    auto hit = [&](const PointF& point) {
        const float dx = point.X - cursor.x, dy = point.Y - cursor.y;
        return dx * dx + dy * dy <= radius * radius;
    };
    if (hit(start)) return DragTarget::Start;
    if (hit(end)) return DragTarget::End;
    if (hit(first)) return DragTarget::C1;
    if (hit(second)) return DragTarget::C2;
    return DragTarget::None;
}

static constexpr float kCurveEditGap = 0.01f;
static float CurveControlGap(const KeyDeadzone& ks)
{
    return std::min(kCurveEditGap, std::max(0.0f, ks.high - ks.low) / 3.0f);
}

void Ksp_LimitControlPointXs(KeyDeadzone& ks)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        auto definition = GraphDefinition(ks);
        halljoy_curve_editor_limit_controls(&definition);
        ks.cp1_x = definition.points[1].x;
        ks.cp2_x = definition.points[2].x;
        return;
    }
#endif
    const float gap = CurveControlGap(ks);
    const float firstMin = ks.low + gap, secondMax = ks.high - gap;
    ks.cp1_x = std::clamp(ks.cp1_x, firstMin, std::max(firstMin, secondMax - gap));
    ks.cp2_x = std::clamp(ks.cp2_x, std::min(ks.cp1_x + gap, secondMax), secondMax);
}

static bool MoveCurveHandle(const RectF& plot, KeyDeadzone& ks, POINT cursor, DragTarget target)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        auto definition = GraphDefinition(ks);
        if (!halljoy_curve_editor_drag(&definition, GraphBounds(plot),
            {static_cast<float>(cursor.x), static_cast<float>(cursor.y)}, static_cast<uint32_t>(target)))
            return false;
        ApplyGraphDefinition(ks, definition);
        return true;
    }
#endif
    if (plot.Width <= 1.0f || plot.Height <= 1.0f) return false;
    const float x = std::clamp((cursor.x - plot.X) / plot.Width, 0.0f, 1.0f);
    const float y = std::clamp((plot.GetBottom() - cursor.y) / plot.Height, 0.0f, 1.0f);
    const float gap = CurveControlGap(ks);
    switch (target)
    {
    case DragTarget::Start: ks.low = std::min(x, std::max(0.0f, ks.high - kCurveEditGap)); ks.antiDeadzone = y; break;
    case DragTarget::End: ks.high = std::max(x, std::min(1.0f, ks.low + kCurveEditGap)); ks.outputCap = y; break;
    case DragTarget::C1: ks.cp1_x = std::min(x, ks.cp2_x - gap); ks.cp1_y = y; break;
    case DragTarget::C2: ks.cp2_x = std::max(x, ks.cp1_x + gap); ks.cp2_y = y; break;
    default: return false;
    }
    Ksp_LimitControlPointXs(ks);
    return true;
}

static bool IsControlPoint(DragTarget target)
{
    return target == DragTarget::C1 || target == DragTarget::C2;
}

static void ScrollCurveWeight(KeyDeadzone& ks, DragTarget target, int delta)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustCurveGraph)
    {
        auto definition = GraphDefinition(ks);
        if (halljoy_curve_editor_wheel(&definition, static_cast<uint32_t>(target), delta))
        {
            ks.cp1_w = definition.weights[0];
            ks.cp2_w = definition.weights[1];
        }
        return;
    }
#endif
    float& weight = target == DragTarget::C1 ? ks.cp1_w : ks.cp2_w;
    weight = std::clamp(weight + 0.05f * static_cast<float>(delta) / 120.0f, 0.0f, 1.0f);
}

#if defined(HALLJOY_RUST_MAPPING)
static bool TestCurveCapture();
static bool TestCurveHandleContrast();

static bool TestGlobalLiveMarker()
{
    extern bool BackendUI_TestDeepestKeyPreview();
    const auto selected = g_kspSelectedHid;
    g_kspSelectedHid = 0;
    const auto curve = Ksp_GetActiveSettings();
    const RectF plot(0.f, 0.f, 240.f, 120.f);
    const KeySettingsPanel_MarkerSample deepest{0, 0.42f, 0.95f};
    const KeySettingsPanel_MarkerSample released{};
    const KeySettingsPanel_MarkerSample selectedKey{4, 0.42f, 0.10f};
    const auto global = LiveMarkerPoint(plot, curve, false, deepest);
    const auto key = LiveMarkerPoint(plot, curve, false, selectedKey);
    const float expectedX = plot.Width * (curve.invert ? 0.58f : 0.42f);
    const float expectedY = plot.Height * (1.f - BackendCurve_ApplyByHid(0, 0.42f));
    g_kspSelectedHid = selected;

    return BackendUI_TestDeepestKeyPreview() && deepest.Visible() && !released.Visible() &&
        KeySettingsPanel_MarkerSample{4, 0, 0}.Visible() &&
        std::abs(global.X - expectedX) < 0.001f && std::abs(global.Y - expectedY) < 0.001f &&
        std::abs(key.X - expectedX) < 0.001f && std::abs(key.Y - plot.Height * 0.9f) < 0.001f;
}

static bool TestPlotBackgroundCache()
{
    constexpr int width = 294, height = 146;
    GraphCache cached, direct;
    const bool ready = GraphCache_Ensure(width, height, cached) && GraphCache_Ensure(width, height, direct);
    bool ok = ready && cached.rustBitmap && direct.rustBitmap;
    if (ok)
    {
        const auto curve = Ksp_GetActiveSettings();
        for (const int w : {width, width - 18, width})
        {
            RenderGraphToDC(cached.memDC, w, height, curve, false, {});
            RenderGraphToDC(direct.memDC, w, height, curve, false, {}, false);
            GdiFlush();
            for (int y = 0; y < height; y += 3)
                for (int x = 0; x < w; x += 3)
                    ok &= GetPixel(cached.memDC, x, y) == GetPixel(direct.memDC, x, y);
        }
    }
    GraphCache_Free(cached);
    GraphCache_Free(direct);
    return ok;
}

static bool TestLiveCurveTint()
{
    constexpr int width = 294, height = 146;
    constexpr LONG left = 17, top = 23;
    const RECT frame{left, top, left + width, top + height};
    GraphCache cached, reference, painted;
    bool ok = GraphCache_Ensure(width, height, cached) && GraphCache_Ensure(width, height, reference) &&
        GraphCache_Ensure(frame.right, frame.bottom, painted);
    if (ok)
    {
        KeyDeadzone curve{};
        curve.low = 0.0f;
        curve.high = 1.0f;
        curve.cp1_x = curve.cp1_y = 0.33f;
        curve.cp2_x = curve.cp2_y = 0.67f;
        const RectF inner = GraphInnerFromBounds(RectF(0, 0, width, height));
        const int x = static_cast<int>(inner.X + inner.Width * 0.5f);
        const int y = static_cast<int>(inner.Y + inner.Height * 0.5f);

        const COLORREF amber = RGB(255, 170, 0);
        const COLORREF blue = kMouseCurveAccent;
        for (const COLORREF base : {amber, blue})
        {
            const bool amberBase = base == amber;
            const COLORREF highlight = amberBase ? blue : amber;
            RenderGraphToDC(reference.memDC, width, height, curve, false, {}, true, highlight);
            RenderGraphToDC(cached.memDC, width, height, curve, false, {}, true, base, &cached, highlight);
            const auto render = [&](float input) {
                BitBlt(painted.memDC, left, top, width, height, cached.memDC, 0, 0, SRCCOPY);
                DrawCurveTint(painted.memDC, frame, inner.Height, cached,
                    {PointF(left + x + 0.5f, top + y + 0.5f), input});
                GdiFlush();
            };
            const auto pixel = [&](int dx, int dy) { return GetPixel(painted.memDC, left + x + dx, top + y + dy); };
            const auto original = [&](int dx, int dy) { return GetPixel(cached.memDC, x + dx, y + dy); };
            const auto channel = [&](COLORREF color) { return amberBase ? GetBValue(color) : GetRValue(color); };
            const auto matchesHighlight = [&](int dx, int dy) {
                const auto actual = pixel(dx, dy);
                const auto expected = GetPixel(reference.memDC, x + dx, y + dy);
                const bool exact = actual == expected;
                if (!exact)
                    std::printf("LIVE_CURVE_TINT pixel=(%d,%d) actual=%06lx expected=%06lx\n", dx, dy, actual, expected);
                return exact;
            };
            render(0.05f);
            ok &= pixel(0, 0) == original(0, 0) && pixel(0, 8) == original(0, 8);
            render(0.10f);
            const auto partial = channel(pixel(0, 0));
            render(0.15f);
            const bool center = matchesHighlight(0, 0);
            const bool ramp = partial > channel(original(0, 0)) && channel(pixel(0, 0)) > partial;
            const auto mixAt = [&](int dx, int dy) {
                const int start = channel(original(dx, dy));
                const int end = channel(GetPixel(reference.memDC, x + dx, y + dy));
                return end > start ? static_cast<float>(channel(pixel(dx, dy)) - start) / (end - start) : -1.0f;
            };
            const float nearMix = mixAt(0, 8);
            const float middle = mixAt(0, 18);
            const float edgeVertical = mixAt(0, 26);
            const float edgeHorizontal = mixAt(26, 0);
            const bool feathered = nearMix > 0.7f && nearMix < 0.99f && middle > 0.30f && middle < nearMix &&
                edgeVertical > 0.0f && edgeVertical < 0.30f && edgeHorizontal > 0.0f && edgeHorizontal < 0.30f;
            const bool outside = pixel(0, 48) == original(0, 48) && pixel(60, 0) == original(60, 0) &&
                pixel(32, 32) == original(32, 32);
            const bool backdrop = pixel(0, -8) == original(0, -8);
            if (!cached.alternateValid || !center || !ramp || !feathered || !outside || !backdrop)
                std::printf("LIVE_CURVE_TINT base=%06lx alternate=%d center=%d ramp=%d falloff=%.3f/%.3f/%.3f/%.3f outside=%d backdrop=%d\n",
                    base, cached.alternateValid, center, ramp, nearMix, middle, edgeVertical, edgeHorizontal, outside, backdrop);
            ok &= cached.alternateValid && center && ramp && feathered && outside && backdrop;
        }
    }
    GraphCache_Free(cached);
    GraphCache_Free(reference);
    GraphCache_Free(painted);
    return ok;
}

bool KeySettingsPanel_TestRustGraph()
{
    struct RestoreMode {
        bool enabled;
        ~RestoreMode() { KeySettingsPanel_EnableRustGraph(enabled); }
    } restore{g_rustCurveGraph};

    struct GdiSession {
        ULONG_PTR token{};
        ~GdiSession() { if (token) GdiplusShutdown(token); }
    } gdi;
    GdiplusStartupInput input;
    if (GdiplusStartup(&gdi.token, &input, nullptr) != Ok) return false;

    auto close = [](float a, float b) { return std::fabs(a - b) <= 0.00015f; };
    KeyDeadzone curves[4]{};
    for (auto& curve : curves) {
        curve.low = 0.07f; curve.high = 0.94f;
        curve.antiDeadzone = 0.13f; curve.outputCap = 0.91f;
        curve.cp1_x = 0.19f; curve.cp1_y = 0.75f;
        curve.cp2_x = 0.79f; curve.cp2_y = 0.31f;
        curve.curveMode = 0; curve.invert = false;
    }
    curves[0].cp1_w = 0.17f; curves[0].cp2_w = 0.68f;
    curves[1].cp1_w = 1.0f; curves[1].cp2_w = 0.0f;
    curves[1].cp1_y = 1.0f; curves[1].invert = true;
    curves[2] = curves[0]; curves[2].curveMode = 1;
    curves[2].cp1_x = curves[2].low; curves[2].cp1_y = curves[2].antiDeadzone;
    curves[3] = curves[1]; curves[3].curveMode = 1;
    curves[3].cp2_x = curves[3].high; curves[3].cp2_y = curves[3].outputCap;

    for (unsigned elapsed = 0; elapsed <= 200; ++elapsed) {
        if (!close(halljoy_curve_graph_ease(elapsed, 140), LegacyMorphEase(elapsed, 140)))
            return false;
    }
    for (const RectF bounds : {RectF(8, 24, 312, 156), RectF(-5, -81, 490, 276)}) {
        for (const KeyDeadzone& curve : curves) {
            const auto definition = GraphDefinition(curve);
            for (const KeyDeadzone& to : curves) {
                for (float fraction : {-1.0f, 0.0f, 0.09f, 0.5f, 0.94f, 1.0f}) {
                    const bool moving = fraction >= 0.0f;
                    const HallJoyCurveGraphMorph morph{definition, GraphDefinition(to), fraction};
                    HallJoyCurveGraphPlan plan;
                    halljoy_curve_graph_plan(&definition, GraphBounds(bounds), moving ? &morph : nullptr, &plan);
                    GraphicsPath reference;
                    float min = 0.0f, max = 1.0f;
                    BuildCurvePathLegacy(reference, bounds, curve, curve, to, moving, fraction, min, max);
                    if (reference.GetPointCount() != static_cast<INT>(plan.count) ||
                        !close(min, plan.range.min) || !close(max, plan.range.max))
                        return false;
                    PointF points[HallJoyCurveGraphMaxPoints];
                    if (reference.GetPathPoints(points, static_cast<INT>(plan.count)) != Ok)
                        return false;
                    for (unsigned index = 0; index < plan.count; ++index) {
                        if (!close(points[index].X, plan.points[index].x) ||
                            !close(points[index].Y, plan.points[index].y))
                            return false;
                    }

                    for (unsigned step = 0; step <= 40; ++step) {
                        const float raw = step / 40.0f;
                        for (float output : {0.0f, 0.76f, 1.0f, std::numeric_limits<float>::quiet_NaN()}) {
                            const PointF expected = LegacyMarkerPoint(bounds, curve, curve, to, moving, fraction, raw, output);
                            HallJoyCurveGraphPoint actual;
                            halljoy_curve_graph_marker(&definition, GraphBounds(bounds), moving ? &morph : nullptr,
                                raw, output, &actual);
                            if (!close(expected.X, actual.x) || !close(expected.Y, actual.y))
                                return false;
                        }
                    }
                }
            }
        }
    }

    // Render the actual stationary graph, including sibling curves and zones.
    constexpr int width = 614, height = 190;
    std::vector<uint32_t> legacy(width * height), rust(width * height);
    for (const KeyDeadzone& curve : curves) {
        const std::vector<KeyDeadzone> siblings{curves[0], curves[1], curves[2], curves[2]};
        for (bool useRust : {false, true}) {
            auto& pixels = useRust ? rust : legacy;
            std::fill(pixels.begin(), pixels.end(), 0xff1c1c1cu);
            Bitmap bitmap(width, height, width * sizeof(uint32_t), PixelFormat32bppPARGB,
                reinterpret_cast<BYTE*>(pixels.data()));
            Graphics graphics(&bitmap);
            graphics.SetSmoothingMode(SmoothingModeAntiAlias);
            graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);
            KeySettingsPanel_EnableRustGraph(useRust);
            RenderGraphContent(graphics, RectF(8, 8, 598, 174), curve, false, siblings);
            if (graphics.GetLastStatus() != Ok) return false;
            graphics.Flush(FlushIntentionSync);
        }
        if (legacy != rust || std::all_of(rust.begin(), rust.end(), [](uint32_t pixel) {
                return pixel == 0xff1c1c1cu;
            }))
            return false;
    }
    for (const RectF bounds : {RectF(8, 24, 312, 156), RectF(-5, -81, 490, 276)}) {
        for (const auto& curve : curves) {
            const auto reference = LegacyHandlePositions(bounds, curve);
            const auto actual = CurveHandlePositions(bounds, curve);
            for (unsigned index = 0; index < actual.size(); ++index) {
                if (!close(reference[index].X, actual[index].X) || !close(reference[index].Y, actual[index].Y))
                    return false;
            }
            const auto cp = actual[2];
            const POINT hit{std::lround(cp.X), std::lround(cp.Y)};
            KeySettingsPanel_EnableRustGraph(false);
            const auto expected = CurveHandleAt(bounds, curve, hit, 10.0f);
            KeySettingsPanel_EnableRustGraph(true);
            if (CurveHandleAt(bounds, curve, hit, 10.0f) != expected) return false;
            for (auto target : {DragTarget::Start, DragTarget::End, DragTarget::C1, DragTarget::C2}) {
                KeyDeadzone legacyEdit = curve, rustEdit = curve;
                const POINT cursor{std::lround(bounds.X + 0.6f * bounds.Width), std::lround(bounds.Y)};
                KeySettingsPanel_EnableRustGraph(false);
                if (!MoveCurveHandle(bounds, legacyEdit, cursor, target)) return false;
                if (IsControlPoint(target)) ScrollCurveWeight(legacyEdit, target, -60);
                KeySettingsPanel_EnableRustGraph(true);
                MoveCurveHandle(bounds, rustEdit, cursor, target);
                if (IsControlPoint(target)) ScrollCurveWeight(rustEdit, target, -60);
                const auto a = GraphDefinition(legacyEdit), b = GraphDefinition(rustEdit);
                for (unsigned index = 0; index < 4; ++index)
                    if (!close(a.points[index].x, b.points[index].x) || !close(a.points[index].y, b.points[index].y))
                        return false;
                if (!close(a.weights[0], b.weights[0]) || !close(a.weights[1], b.weights[1]))
                    return false;
            }
        }
    }
    extern bool KeySettingsPanel_TestRustCurveHistory();
    extern bool KeySettingsPanel_TestRustCurveActions();
    extern bool KeySettingsPanel_TestRustPresetCatalog();
    KeySettingsPanel_EnableRustGraph(true);
    return TestGlobalLiveMarker() && TestPlotBackgroundCache() && TestLiveCurveTint() && TestCurveHandleContrast() &&
        TestCurveCapture() &&
        KeySettingsPanel_TestRustCurveHistory() &&
        KeySettingsPanel_TestRustCurveActions() && KeySettingsPanel_TestRustPresetCatalog();
}
#endif

bool KeySettingsPanel_CurveDragging()
{
    return g_drag != DragTarget::None;
}

static bool CurveDragMatchesActive()
{
    return g_dragProfileRevision == halljoy::profile_runtime::revision.load(std::memory_order_acquire) &&
        g_dragCurveIdentity == ActiveCurveIdentity();
}

void KeySettingsPanel_CancelCurveDrag(HWND parent)
{
    if (!KeySettingsPanel_CurveDragging()) return;
    const bool sameCurve = CurveDragMatchesActive();
    const DragTarget old = std::exchange(g_drag, DragTarget::None);
    Ksp_EndCurveHistoryGesture();
    if (GetCapture() == parent) ReleaseCapture();
    if (IsControlPoint(old)) InvalidateCpHint(parent);
    if (sameCurve && parent == g_kspParent)
    {
        UpdateInfoLabelIfNeeded(true);
        Ksp_SyncUI();
        Ksp_RequestSave(parent);
    }
    InvalidateRect(parent, nullptr, FALSE);
}

bool Ksp_GraphHandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (KeySettingsPanel_CurveDragging() && !CurveDragMatchesActive())
    {
        KeySettingsPanel_CancelCurveDrag(parent);
        if (msg != WM_SETCURSOR) return true;
    }
    const HWND capture = (msg == WM_SETCURSOR || KeySettingsPanel_CurveDragging()) ? GetCapture() : nullptr;
    if (KeySettingsPanel_CurveDragging() && capture != parent)
        KeySettingsPanel_CancelCurveDrag(parent);

    if (msg == WM_MOUSEMOVE && !KeySettingsPanel_CurveDragging()) return false;

    const RectF outer = GraphRectF(parent);
    const RectF plot = GraphInnerFromBounds(outer);
    const POINT cursor{static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam))};
    const auto nearGraph = [&]() {
        const float margin = static_cast<float>(S(parent, 16));
        return cursor.x >= outer.X - margin && cursor.x <= outer.GetRight() + margin &&
            cursor.y >= outer.Y - margin && cursor.y <= outer.GetBottom() + margin;
    };
    const auto hit = [&]() {
        return CurveHandleAt(plot, Ksp_GetActiveSettings(), cursor, static_cast<float>(S(parent, 10)));
    };

    switch (msg)
    {
    case WM_SETCURSOR:
        // Windows asks on each move. Use the same handle hit as button down.
        if (capture)
        {
            if (capture != parent || !KeySettingsPanel_CurveDragging()) return false;
        }
        else if (!nearGraph() || hit() == DragTarget::None) return false;
        SetCursor(LoadCursorW(nullptr, IDC_SIZEALL));
        return true;

    case WM_LBUTTONDOWN:
    {
        if (!nearGraph()) return false;
        Ksp_GraphCancelSelectionFade();
        const auto target = hit();
        if (target == DragTarget::None) return false;

        SetFocus(parent);
        SetCapture(parent);
        if (GetCapture() != parent) return false;
        g_drag = target;
        g_dragProfileRevision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
        g_dragCurveIdentity = ActiveCurveIdentity();
        SetCursor(LoadCursorW(nullptr, IDC_SIZEALL));
        if (IsControlPoint(g_drag)) InvalidateCpHint(parent);
        InvalidateRect(parent, nullptr, FALSE);
        UpdateInfoLabelIfNeeded(true);
        return true;
    }

    case WM_MOUSEMOVE:
    {
        auto settings = Ksp_GetActiveSettings();
        if (MoveCurveHandle(plot, settings, cursor, g_drag))
        {
            Ksp_SaveActiveSettings(settings);
            UpdateInfoLabelIfNeeded(false);
            RECT invalid{};
            if (KeySettingsPanel_GetGraphRect(parent, &invalid))
                InvalidateRect(parent, &invalid, FALSE);
            Ksp_InvalidateCurveFeedback(parent);
        }
        return true;
    }

    case WM_MOUSEWHEEL:
    {
        if (!IsControlPoint(g_drag)) return false;
        const int delta = GET_WHEEL_DELTA_WPARAM(wParam);
        if (!delta) return true;

        auto settings = Ksp_GetActiveSettings();
        ScrollCurveWeight(settings, g_drag, delta);
        Ksp_SaveActiveSettings(settings);
        RECT invalid{};
        if (KeySettingsPanel_GetGraphRect(parent, &invalid))
            InvalidateRect(parent, &invalid, FALSE);
        InvalidateCpHint(parent);
        UpdateInfoLabelIfNeeded(false);
        Ksp_RequestSave(parent);
        return true;
    }

    case WM_LBUTTONUP:
        if (!KeySettingsPanel_CurveDragging()) return false;
        KeySettingsPanel_CancelCurveDrag(parent);
        SetCursor(LoadCursorW(nullptr, hit() == DragTarget::None ? IDC_ARROW : IDC_SIZEALL));
        return true;
    }
    return false;
}

#if defined(HALLJOY_RUST_MAPPING)
static LRESULT CALLBACK CurveCaptureTestWindow(HWND window, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (msg == WM_CAPTURECHANGED || msg == WM_CANCELMODE)
        KeySettingsPanel_CancelCurveDrag(window);
    return DefWindowProcW(window, msg, wParam, lParam);
}

POINT KeySettingsPanel_TestCurvePoint(HWND page)
{
    const auto points = CurveHandlePositions(GraphInnerFromBounds(GraphRectF(page)), Ksp_GetActiveSettings());
    return {std::lround(points[1].X), std::lround(points[1].Y) - ParentScrollY(page)};
}

static bool TestCurveCapture()
{
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyCurveCursor", [] {
        WNDCLASSW cls{};
        cls.hInstance = GetModuleHandleW(nullptr);
        cls.lpfnWndProc = CurveCaptureTestWindow;
        cls.lpszClassName = L"HallJoyCurveCaptureCheck";
        if (!RegisterClassW(&cls)) return false;

        const HWND page = CreateWindowW(cls.lpszClassName, L"", WS_POPUP, 0, 0, 740, 500,
            nullptr, nullptr, cls.hInstance, nullptr);
        const HWND other = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 50, 50,
            nullptr, nullptr, cls.hInstance, nullptr);
        bool ok = page && other;
        if (ok)
        {
            const auto plot = GraphInnerFromBounds(GraphRectF(page));
            const auto handles = CurveHandlePositions(plot, Ksp_GetActiveSettings());
            const LPARAM click = MAKELPARAM(std::lround(handles[3].X), std::lround(handles[3].Y));
            const auto begin = [&]() {
                return Ksp_GraphHandleMouse(page, WM_LBUTTONDOWN, 0, click) &&
                    g_drag == DragTarget::End && GetCapture() == page;
            };
            const HCURSOR moveCursor = LoadCursorW(nullptr, IDC_SIZEALL);
            const HCURSOR arrow = LoadCursorW(nullptr, IDC_ARROW);
            for (const auto& handle : handles)
            {
                const LONG x = std::lround(handle.X), y = std::lround(handle.Y);
                for (const int dx : {0, -S(page, 4), S(page, 4)})
                {
                    SetCursor(arrow);
                    ok &= Ksp_GraphHandleMouse(page, WM_SETCURSOR, 0, MAKELPARAM(x + dx, y)) &&
                        GetCursor() == moveCursor;
                }
            }
            SetCursor(arrow);
            ok &= !Ksp_GraphHandleMouse(page, WM_SETCURSOR, 0, 0) && GetCursor() == arrow;
            if (ok && begin())
            {
                ok = GetCursor() == moveCursor &&
                    Ksp_GraphHandleMouse(page, WM_SETCURSOR, 0, 0) && GetCursor() == moveCursor &&
                    Ksp_GraphHandleMouse(page, WM_LBUTTONUP, 0, 0) && GetCursor() == arrow &&
                    !KeySettingsPanel_CurveDragging() && GetCapture() != page;
            }
            else ok = false;
            if (ok && begin())
            {
                SetCapture(other);
                ok = !KeySettingsPanel_CurveDragging() && GetCapture() == other;
                ReleaseCapture();
            }
            else ok = false;

            if (ok && begin())
            {
                SendMessageW(page, WM_CANCELMODE, 0, 0);
                ok = !KeySettingsPanel_CurveDragging() && GetCapture() != page;
            }
            else ok = false;

            if (ok && begin())
            {
                const auto prior = Ksp_GetActiveSettings();
                --g_dragProfileRevision;
                ok = Ksp_GraphHandleMouse(page, WM_MOUSEMOVE, MK_LBUTTON, 0) &&
                    !KeySettingsPanel_CurveDragging() && GetCapture() != page &&
                    Ksp_GetActiveSettings().high == prior.high &&
                    Ksp_GetActiveSettings().outputCap == prior.outputCap;
            }
            else ok = false;
        }
        if (page)
        {
            KeySettingsPanel_CancelCurveDrag(page);
            DestroyWindow(page);
        }
        if (other) DestroyWindow(other);
        UnregisterClassW(cls.lpszClassName, cls.hInstance);
        return ok;
    });
}
#endif

// ----------------------------------------------------------------------------
// Graph composition
// ----------------------------------------------------------------------------
struct KspGraphFrame
{
    RectF bounds{};
    int width = 0;
    int height = 0;
    KeyDeadzone settings{};
    bool morphing = false;
};

static bool CaptureGraphFrame(KspGraphFrame* out)
{
    if (!out) return false;

    HWND ref = g_kspParent ? g_kspParent : GetActiveWindow();
    if (!ref) ref = GetDesktopWindow();

    out->bounds = GraphRectF(ref);
    out->bounds.Y -= (float)ParentScrollY(ref);
    out->width = (int)std::lround(out->bounds.Width);
    out->height = (int)std::lround(out->bounds.Height);
    out->settings = Ksp_GetVisualCurve();
    out->morphing = g_kspMorph.running;
    return out->width > 1 && out->height > 1;
}

static void DrawGraphRetainedContent(HDC hdc, const KspGraphFrame& frame, bool drawThreshold=true,
    const LiveCurveSpot* spot = nullptr)
{
    const RectF& bounds = frame.bounds;
    const int w = frame.width;
    const int h = frame.height;
    const KeyDeadzone& ks = frame.settings;
    const bool morphing = frame.morphing;

    // Capture siblings only in retained composition, never during telemetry overlays.
    std::vector<KeyDeadzone> backgrounds;
    Ksp_CollectBackgroundCurves(backgrounds);

    // Always redraw cache while morphing (animation frames)
    if (morphing)
        g_cache.valid = false;

    if (!GraphCache_Ensure(w, h))
    {
        SaveDC(hdc);
        SetViewportOrgEx(hdc, (int)bounds.X, (int)bounds.Y, nullptr);
        RenderGraphToDC(hdc, w, h, ks, morphing, backgrounds);
        RestoreDC(hdc, -1);
    }
    else
    {
        KspGraphMode mode = Ksp_GetActiveMode();

        bool need =
            !g_cache.valid ||
            g_cache.w != w || g_cache.h != h ||
            mode != g_cache.lastMode ||
            !SameKs2(ks, g_cache.lastKs) ||
            !std::equal(backgrounds.begin(),backgrounds.end(),
                g_cache.lastBackgrounds.begin(),g_cache.lastBackgrounds.end(),SameKs2) ||
            (morphing != g_cache.lastMorphing); // IMPORTANT: redraw on morph end

        if (need)
        {
            RenderGraphToDC(g_cache.memDC, w, h, ks, morphing, backgrounds, true,
                RGB(255, 170, 0), &g_cache, UiTheme::Color_Accent());
            g_cache.lastKs = ks;
            g_cache.lastMode = mode;
            g_cache.lastMorphing = morphing;
            g_cache.lastBackgrounds = std::move(backgrounds);
            g_cache.valid = true;
        }

        const LONG left = std::lround(bounds.X);
        const LONG top = std::lround(bounds.Y);
        BitBlt(hdc, left, top, w, h, g_cache.memDC, 0, 0, SRCCOPY);
#if defined(HALLJOY_RUST_MAPPING)
        if (spot)
            DrawCurveTint(hdc, RECT{left, top, left + w, top + h}, GraphInnerFromBounds(bounds).Height,
                g_cache, *spot);
#else
        (void)spot;
#endif
    }
    const float progress=SelectionProgress();
    if(g_selectionFade.running) {
        if(g_selectionFade.from.w!=w || g_selectionFade.from.h!=h)Ksp_GraphCancelSelectionFade();
        else {
            const BYTE alpha=(BYTE)std::lround(255.f*(1.f-progress));
            BLENDFUNCTION blend{AC_SRC_OVER,0,alpha,0};
            AlphaBlend(hdc,(int)std::lround(bounds.X),(int)std::lround(bounds.Y),w,h,
                g_selectionFade.from.memDC,0,0,w,h,blend);
        }
    }
    if(!drawThreshold || !KeySettingsPanel_ShowButtonThreshold())return;
    // Output/Y coordinates: threshold is AFTER the curve.
    Graphics marker(hdc);
    Pen thresholdPen(Color(190,140,190,255),1.0f);
    thresholdPen.SetDashStyle(DashStyleDash);
    // Use the curve's plot area, not the surrounding padded graph frame.
    const RectF inner = GraphInnerFromBounds(bounds);
    const float y = inner.GetBottom() - KeySettingsPanel_ButtonThreshold()*inner.Height;
    marker.DrawLine(&thresholdPen,inner.X,y,inner.GetRight(),y);
}

static void DrawCurveHandles(Graphics& g, const RectF& bounds, const KeyDeadzone& ks, float opacity,
    bool mouse = false)
{
    if (opacity <= 0.0f) return;
    const auto [p0, p1, p2, p3] = CurveHandlePositions(GraphInnerFromBounds(bounds), ks);
    const auto alpha = [opacity](float value) { return static_cast<BYTE>(std::lround(value * opacity)); };

    // GDI+ measures custom dashes in multiples of the pen width.
    constexpr float guideWidth = 1.7f;
    const float guideDashes[] = {6.2f / guideWidth, 3.6f / guideWidth};
    const COLORREF guideColor = mouse ? RGB(119, 170, 226) : RGB(226, 175, 92);
    Pen guide(GpFromColorRef(guideColor), guideWidth);
    guide.SetDashPattern(guideDashes, 2);
    guide.SetDashCap(DashCapRound);
    auto drawGuide = [&](PointF endpoint, PointF control, float weight) {
        guide.SetColor(GpFromColorRef(guideColor, alpha(212.0f + 32.0f * std::clamp(weight, 0.0f, 1.0f))));
        g.DrawLine(&guide, endpoint, control);
    };
    drawGuide(p0, p1, ks.cp1_w);
    drawGuide(p3, p2, ks.cp2_w);

    const Color white(alpha(255.0f), 255, 255, 255), black(alpha(255.0f), 0, 0, 0);
    DrawHandle(g, p0, 5.0f, white, black);
    DrawHandle(g, p3, 5.0f, white, black);

    const auto rim = GpFromColorRef(mouse ? RGB(151, 196, 241) : RGB(241, 196, 115), alpha(255.0f));
    const auto core = GpFromColorRef(mouse ? RGB(25, 40, 54) : RGB(54, 40, 25), alpha(255.0f));
    constexpr float ringWidth = 1.6f;
    constexpr float ringRadius = 4.65f - ringWidth / 2.0f;
    DrawHandle(g, p1, ringRadius, core, rim, ringWidth);
    DrawHandle(g, p2, ringRadius, core, rim, ringWidth);
}

#if defined(HALLJOY_RUST_MAPPING)
static RectF EditorFrame(const RECT& rect)
{
    return RectF(float(rect.left), float(rect.top), float(rect.right - rect.left), float(rect.bottom - rect.top));
}

HallJoyCurveGraphBounds CurveEditor_PlotBounds(const RECT& frame)
{
    return GraphBounds(GraphInnerFromBounds(EditorFrame(frame)));
}

void CurveEditor_DrawMouseGraph(HDC hdc, const RECT& frame, const KeyDeadzone& curve, float input, float target)
{
    const int width = frame.right - frame.left;
    const int height = frame.bottom - frame.top;
    if (width <= 1 || height <= 1) return;
    const auto bounds = EditorFrame(frame);
    const auto inner = GraphInnerFromBounds(bounds);
    const LiveCurveSpot spot{
        PointF(inner.X + inner.Width * std::clamp(input, 0.0f, 1.0f),
            inner.GetBottom() - inner.Height * std::clamp(target, 0.0f, 1.0f)),
        input
    };
    if (GraphCache_Ensure(width, height, g_mouseGraph))
    {
        if (!g_mouseGraph.valid || !SameKs2(curve, g_mouseGraph.lastKs))
        {
            RenderGraphToDC(g_mouseGraph.memDC, width, height, curve, false, {}, true,
                kMouseCurveAccent, &g_mouseGraph, RGB(255, 170, 0));
            g_mouseGraph.lastKs = curve;
            g_mouseGraph.valid = true;
        }
        BitBlt(hdc, frame.left, frame.top, width, height, g_mouseGraph.memDC, 0, 0, SRCCOPY);
        DrawCurveTint(hdc, frame, inner.Height, g_mouseGraph, spot);
    }
    else
    {
        const int state = SaveDC(hdc);
        OffsetViewportOrgEx(hdc, frame.left, frame.top, nullptr);
        RenderGraphToDC(hdc, width, height, curve, false, {}, false, kMouseCurveAccent);
        RestoreDC(hdc, state);
    }

    Graphics graphics(hdc);
    SetupPlotGraphics(graphics);
    graphics.SetClip(bounds);
    if (input > 0.0f)
        DrawCurveMarker(graphics, inner, spot.point, RGB(255, 170, 0));
    DrawCurveHandles(graphics, bounds, curve, 1.0f, true);
}

void CurveEditor_ReleaseMouseCache()
{
    GraphCache_Free(g_mouseGraph);
}

static bool TestCurveHandleContrast()
{
    const RectF bounds(0, 0, 180, 90);
    Bitmap bitmap(180, 90, PixelFormat32bppARGB);
    Graphics graphics(&bitmap);
    const Color background(255, 27, 27, 27), fill(255, 215, 136, 25);
    graphics.Clear(background);
    SolidBrush fillBrush(fill);
    graphics.FillRectangle(&fillBrush, 90, 0, 90, 90);
    graphics.SetSmoothingMode(SmoothingModeAntiAlias);
    graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);

    KeyDeadzone curve{};
    curve.low = 0.05f; curve.cp1_x = 0.35f;
    curve.antiDeadzone = curve.cp1_y = 0.25f;
    curve.high = 0.95f; curve.cp2_x = 0.65f;
    curve.outputCap = curve.cp2_y = 0.75f;
    curve.cp1_w = curve.cp2_w = 0.0f;
    DrawCurveHandles(graphics, bounds, curve, 1.0f);
    graphics.Flush(FlushIntentionSync);

    auto pixel = [&](int x, int y) {
        Color color;
        bitmap.GetPixel(x, y, &color);
        return color;
    };
    const auto points = CurveHandlePositions(GraphInnerFromBounds(bounds), curve);
    for (int index : {1, 2})
    {
        const PointF point = points[index];
        const int x = static_cast<int>(std::lround(point.X));
        const int y = static_cast<int>(std::lround(point.Y));
        const int side = index == 1 ? 1 : -1;
        if (pixel(x, y).GetR() > 65) return false;
        int amberRim = 0;
        for (int dx = 3; dx <= 5; ++dx)
            for (int dy = -2; dy <= 2; ++dy)
            {
                const Color rimPixel = pixel(x + side * dx, y + dy);
                amberRim += rimPixel.GetG() > 148 && rimPixel.GetB() > 65 &&
                    rimPixel.GetR() > rimPixel.GetG() + 20;
            }
        if (amberRim < 2) return false;
    }

    auto guideContrast = [&](int firstX, int y, Color behind) {
        int lit = 0, gaps = 0;
        for (int x = firstX; x < firstX + 25; ++x)
        {
            const Color center = pixel(x, y);
            lit += center.GetG() > behind.GetG() + 10 && center.GetB() > behind.GetB() + 20 &&
                center.GetR() > center.GetG() + 20;
            gaps += center.GetValue() == behind.GetValue();
        }
        return lit >= 4 && gaps >= 2;
    };
    return guideContrast(25, 65, background) && guideContrast(130, 25, fill);
}
#endif

static void DrawGraphViewportOverlay(HDC hdc, const KspGraphFrame& frame, const LiveCurveSpot* spot = nullptr)
{
    const RectF& bounds = frame.bounds;
    const KeyDeadzone& ks = frame.settings;

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    g.SetClip(bounds);

    // Keep the marker and handles on the same graphics context, in that order.
    if (spot)
    {
        const auto state = g.Save();
        g.SetCompositingQuality(CompositingQualityHighQuality);
        DrawCurveMarker(g, GraphInnerFromBounds(bounds), spot->point, UiTheme::Color_Accent());
        g.Restore(state);
    }

    // Old handles fade out in place; new handles fade in above the live marker.
    const float progress = SelectionProgress();
    for (const auto& layer : g_selectionFade.handles)
        DrawCurveHandles(g, bounds, layer.settings, layer.opacity * (1.f - progress));
    DrawCurveHandles(g, bounds, ks, progress);
}

bool Ksp_GraphBeginSelectionFade() {
    KspGraphFrame frame{};
    if(!CaptureGraphFrame(&frame) || !KeySettingsPanel_ActiveBinding(nullptr,nullptr))return false;
    const float progress=SelectionProgress();
    std::vector<SelectionHandleLayer> handles;
    for(const auto& layer:g_selectionFade.handles) {
        const float opacity=layer.opacity*(1.f-progress);
        if(opacity>.001f)handles.push_back({layer.settings,opacity});
    }
    // Preserve layer order/opacities on interruption; merging overlapping handles
    // would change source-over compositing and cause a brightness discontinuity.
    if(progress>.001f)handles.push_back({frame.settings,progress});
    GraphCache captured;
    if(!GraphCache_Ensure(frame.width,frame.height,captured)) {
        GraphCache_Free(captured);
        Ksp_GraphCancelSelectionFade();return false;
    }
    frame.bounds.X=frame.bounds.Y=0;
    // Capture only the current retained composition, never telemetry or live markers.
    DrawGraphRetainedContent(captured.memDC,frame,false);
    std::swap(g_selectionFade.from,captured);
    GraphCache_Free(captured);
    g_selectionFade.handles=std::move(handles);
    g_selectionFade.running=true;g_selectionFade.started=SelectionNow();
    g_selectionFade.hid=g_kspSelectedHid;
    g_selectionFade.revision=halljoy::profile_runtime::revision.load(std::memory_order_acquire);
    return true;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeySettingsPanel_TestBackgroundCurveCache(unsigned pad,unsigned action)
{
    Ksp_GraphCancelSelectionFade();
    KeyDeadzone original{};
    if(!KeySettings_GetBindingCurve(g_kspSelectedHid,pad,action,original))return false;
    const auto selected=Ksp_GetActiveSettings();
    constexpr int width=320,height=200;
    BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=width;info.bmiHeader.biHeight=-height;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
    void* bits=nullptr;
    HDC dc=CreateCompatibleDC(nullptr);
    HBITMAP bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&bits,nullptr,0);
    if(!dc || !bitmap){if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);return false;}
    const auto old=SelectObject(dc,bitmap);
    KspGraphFrame frame{};frame.bounds=RectF(0,0,width,height);
    frame.width=width;frame.height=height;frame.settings=selected;
    auto render=[&]() {
        DrawGraphRetainedContent(dc,frame);
        GdiFlush();
        const auto* bytes=static_cast<const unsigned char*>(bits);
        return std::vector<unsigned char>(bytes,bytes+width*height*4);
    };
    const auto before=render();
    auto changed=original;changed.outputCap=original.outputCap>.5f?.23f:.87f;
    changed.antiDeadzone=0;changed.cp1_y=.11f;changed.cp2_y=.19f;
    KeySettings_SetBindingCurve(g_kspSelectedHid,pad,action,changed);
    const auto after=render();
    KeySettings_SetBindingCurve(g_kspSelectedHid,pad,action,original);
    const auto restored=render();
    const bool ok=before!=after && before==restored && SameKs2(selected,Ksp_GetActiveSettings());
    SelectObject(dc,old);DeleteObject(bitmap);DeleteDC(dc);
    return ok;
}
#endif

#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "app_paths.h"
#include <fstream>
bool KeySettingsPanel_TestSelectionFade(const std::function<bool(unsigned,unsigned)>& select) {
    std::ofstream trace(AppPaths_DataRoot()+L"/selection-fade-ui-test.txt");
    bool ok=true;
    auto check=[&](bool pass,const char* name){ok &= pass;trace<<name<<"="<<pass<<"\n";};
    Ksp_GraphCancelSelectionFade();
    g_selectionTestClock=true;g_selectionTestNow=1000;
    select(0,10);Ksp_StartCurveMorph(Ksp_GetActiveSettings(),false);
    KspGraphFrame frame{};
    if(!CaptureGraphFrame(&frame)){g_selectionTestClock=false;return false;}
    const int w=frame.width,h=frame.height;
    BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=w;info.bmiHeader.biHeight=-h;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
    HDC dc=CreateCompatibleDC(nullptr);void* bits=nullptr;
    HBITMAP bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&bits,nullptr,0);
    if(!dc || !bitmap){if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);g_selectionTestClock=false;return false;}
    const auto old=SelectObject(dc,bitmap);
    auto render=[&]() {
        CaptureGraphFrame(&frame);frame.bounds.X=frame.bounds.Y=0;
        DrawGraphRetainedContent(dc,frame);
        DrawGraphViewportOverlay(dc,frame); // handles are tested without live telemetry
        GdiFlush();const auto* bytes=static_cast<const unsigned char*>(bits);
        return std::vector<unsigned char>(bytes,bytes+w*h*4);
    };
    const auto before=render();
    check(select(1,10) && Ksp_GraphSelectionFadeRunning(),"selection_starts_fade");
    unsigned pad=0,action=0;
    check(KeySettingsPanel_ActiveBinding(&pad,&action) && pad==1 && action==10,"editing_target_changes_immediately");
    check(before==render(),"first_frame_matches_previous_graph");
    g_selectionTestNow=1110;const auto midpoint=render();
    check(midpoint!=before,"midpoint_changes_brightness");
    check(select(0,10) && Ksp_GraphSelectionFadeRunning(),"interrupt_retargets");
    check(midpoint==render(),"interrupted_first_frame_is_continuous");
    const auto started=g_selectionFade.started;
    select(0,10);check(started==g_selectionFade.started,"same_binding_does_not_restart");
    g_selectionTestNow=1165;const auto beforeThird=render();
    check(select(0,11) && beforeThird==render(),"third_binding_keeps_composite_and_handles_continuous");
    g_selectionTestNow=1220;const auto beforeReturn=render();
    check(select(0,10) && beforeReturn==render(),"repeated_interruption_keeps_continuity");
    g_selectionTestNow=1440;
    check(before==render() && !Ksp_GraphSelectionFadeRunning(),"completion_matches_exact_target_and_stops");
    select(1,10);halljoy::profile_runtime::Changed();
    check(!Ksp_GraphSelectionFadeRunning(),"profile_change_cancels_old_image");
    select(0,10);CaptureGraphFrame(&frame);frame.bounds.X=frame.bounds.Y=0;frame.width+=1;frame.bounds.Width+=1;
    DrawGraphRetainedContent(dc,frame);
    check(!Ksp_GraphSelectionFadeRunning(),"resize_cancels_old_geometry");
    Ksp_GraphCancelSelectionFade();g_selectionTestClock=false;
    SelectObject(dc,old);DeleteObject(bitmap);DeleteDC(dc);
    return ok;
}
#endif

void Ksp_GraphDraw(HDC hdc, const RECT& paint)
{
    KspGraphFrame frame{};
    if (!CaptureGraphFrame(&frame)) return;
    const RECT bounds{
        static_cast<LONG>(std::floor(frame.bounds.X)), static_cast<LONG>(std::floor(frame.bounds.Y)),
        static_cast<LONG>(std::ceil(frame.bounds.GetRight())), static_cast<LONG>(std::ceil(frame.bounds.GetBottom()))
    };
    RECT visible{};
    if (!IntersectRect(&visible, &bounds, &paint)) return;
    const auto sample = KeySettingsPanel_GetMarkerSample();
    LiveCurveSpot spot;
    const LiveCurveSpot* live = nullptr;
    if (sample.Visible())
    {
        spot.point = LiveMarkerPoint(GraphInnerFromBounds(frame.bounds), frame.settings, frame.morphing, sample);
        spot.input = sample.raw;
        live = &spot;
    }
    DrawGraphRetainedContent(hdc, frame, true, live);
    DrawGraphViewportOverlay(hdc, frame, live);
}

// -----------------------------------------------------------------------------
// Shutdown/cleanup
// -----------------------------------------------------------------------------
void KeySettingsPanel_Shutdown()
{
    g_drag = DragTarget::None;
    if (g_kspParent && GetCapture() == g_kspParent)
        ReleaseCapture();
    g_lastInfoText.clear();

    Ksp_GraphCancelSelectionFade();
    GraphCache_Free();
#if defined(HALLJOY_RUST_MAPPING)
    GraphCache_Free(g_plotBackground);
#endif
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "keyboard_layout.h"
#include "app_paths.h"
extern LRESULT CALLBACK KeyboardSubpages_ConfigPageProc(HWND, UINT, WPARAM, LPARAM);
bool KeySettingsPanel_TestCurveDragProfileGuard(HWND page) {
    const auto key=Ksp_GetActiveSettings();const auto plot=GraphInnerFromBounds(GraphRectF(page));
    const int scroll=ParentScrollY(page);
    auto lp=[&](float x,float y){return MAKELPARAM((int)std::lround(plot.X+x*plot.Width),
        (int)std::lround(plot.GetBottom()-y*plot.Height)-scroll);};
    SendMessageW(page,WM_LBUTTONDOWN,0,lp(key.high,key.outputCap));
    const bool captured=g_drag==DragTarget::End && GetCapture()==page;
    unsigned pad=0,action=0;if(!KeySettingsPanel_ActiveBinding(&pad,&action))return false;
    auto replacement=key;replacement.low=.42f;replacement.outputCap=.55f;
    KeySettings_SetBindingCurve(g_kspSelectedHid,pad,action,replacement);
    halljoy::profile_runtime::Changed();
    SendMessageW(page,WM_MOUSEMOVE,MK_LBUTTON,lp(.8f,.2f));
    SendMessageW(page,WM_LBUTTONUP,0,lp(.8f,.2f));
    const auto after=Ksp_GetActiveSettings();
    return captured && g_drag==DragTarget::None && after.low==.42f && after.outputCap==.55f;
}
bool KeySettingsPanel_TestHiddenControls()
{
    if (AppPaths_Mode() != AppDataMode::SimulatorOverride || IsWindow(g_kspParent)) return false;
    const int savedLayout = KeyboardLayout_GetCurrentPresetIndex();
    WNDCLASSW wc{};
    wc.lpfnWndProc = KeyboardSubpages_ConfigPageProc;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"HallJoyHiddenConfigRegression";
    RegisterClassW(&wc);
    // Never display the test window. Inspect the child's own WS_VISIBLE bit,
    // since IsWindowVisible would mask this defect beneath a hidden parent.
    HWND page = CreateWindowW(wc.lpszClassName, L"", WS_POPUP,
        0, 0, 800, 700, nullptr, nullptr, wc.hInstance, nullptr);
    bool ok = page != nullptr;
    HWND controls[] = { g_kspChkUnique, g_kspChkInvert, g_kspTxtInfo,
        g_kspLblMode, g_kspComboMode, g_kspLblProfile, g_kspComboProfile };
    auto checkHidden = [&]() {
        for (HWND control : controls)
            ok &= IsWindow(control) && !(GetWindowLongPtrW(control, GWL_STYLE) & WS_VISIBLE);
    };
    checkHidden();
    for (int i = 0; page && i < 6; ++i) {
        KeyboardLayout_SetPresetIndex(i % 2);
        KeySettingsPanel_SetSelectedHid(i % 2 ? 26 : 0);
        ok &= KeySettingsPanel_HeaderOffsetPx(page) == (i % 2 ? -KeySettingsPanel_SeparateCurveSectionHeightPx(page) : S(page, 28));
        ok &= GraphRectF(page).Y == static_cast<float>(S(page, 86) - KeySettingsPanel_HeaderOffsetPx(page));
        KeySettingsPanel_HandleCommand(page, 9999, 0);
        UpdateInfoLabelIfNeeded(true);
        SendMessageW(page, WM_SIZE, 0, MAKELPARAM(800, 700 - i * 10));
        checkHidden();
        // Selection refresh must neither replace nor duplicate backing controls.
        ok &= GetDlgItem(page, KSP_ID_MODE) == g_kspComboMode &&
            GetDlgItem(page, KSP_ID_PROFILE) == g_kspComboProfile;
    }
    extern bool KeySettingsPanel_TestButtonThreshold(HWND);
    if (page) ok &= KeySettingsPanel_TestButtonThreshold(page);
    extern bool KeySettingsPanel_TestBindingCurves(HWND);
    if (page) ok &= KeySettingsPanel_TestBindingCurves(page);
    if (page) DestroyWindow(page);
    g_kspParent = nullptr;
    g_kspChkUnique = g_kspChkInvert = g_kspTxtInfo = nullptr;
    g_kspLblMode = g_kspComboMode = g_kspLblProfile = g_kspComboProfile = nullptr;
    KeyboardLayout_SetPresetIndex(savedLayout);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
    return ok;
}
#endif
