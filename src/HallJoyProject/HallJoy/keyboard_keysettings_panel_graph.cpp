// keyboard_keysettings_panel_graph.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <vector>
#include <utility>
#include <functional>
#include <cwchar>
#include <string>
#if defined(HALLJOY_RUST_MAPPING)
#include <limits>
#include "halljoy_curve_graph.h"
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

#include "curve_math.h"
#include "profile_runtime_gate.h"

using namespace Gdiplus;
#if defined(HALLJOY_RUST_MAPPING)
static bool g_rustCurveGraph = true;

static_assert(sizeof(HallJoyCurveGraphDefinition) == 48);
static_assert(sizeof(HallJoyCurveGraphMorph) == 100);
static_assert(sizeof(HallJoyCurveGraphPlan) == 2092);

void KeySettingsPanel_EnableRustGraph(bool enabled) { g_rustCurveGraph = enabled; }

static HallJoyCurveGraphDefinition GraphDefinition(const KeyDeadzone& curve)
{
    return {{{curve.low, curve.antiDeadzone}, {curve.cp1_x, curve.cp1_y},
        {curve.cp2_x, curve.cp2_y}, {curve.high, curve.outputCap}},
        {curve.cp1_w, curve.cp2_w}, curve.curveMode == 1 ? 1u : 0u, curve.invert ? 1u : 0u};
}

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
enum class DragTarget { None, Start, End, C1, C2 };
static DragTarget g_drag = DragTarget::None;
static bool g_hoverHandle = false;
static uint64_t g_dragProfileRevision=0;
static uint32_t g_dragCurveIdentity=0;
static uint32_t ActiveCurveIdentity() {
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

static RectF GraphRectF(HWND hParent)
{
    int x = S(hParent, 12);
    int y = S(hParent, 86) - KeySettingsPanel_HeaderOffsetPx(hParent);
    int w = KeySettingsPanel_GraphWidthPx(hParent);
    int h = S(hParent, 160)+KeySettingsPanel_GraphExtraHeightPx(hParent);
    return RectF((float)x, (float)y, (float)w, (float)h);
}

static RECT GraphRectR(HWND hParent)
{
    RectF r = GraphRectF(hParent);
    RECT rc{};
    rc.left = (int)std::floor(r.X);
    rc.top = (int)std::floor(r.Y);
    rc.right = (int)std::ceil(r.X + r.Width);
    rc.bottom = (int)std::ceil(r.Y + r.Height);
    return rc;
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

    RECT rcClient{};
    GetClientRect(parent, &rcClient);

    int x = S(parent, 12);
    int y = S(parent, 286) - KeySettingsPanel_HeaderOffsetPx(parent)+KeySettingsPanel_GraphExtraHeightPx(parent);
    y -= ParentScrollY(parent);

    int h = S(parent, 20);
    int w = (rcClient.right - rcClient.left) - x - S(parent, 12);
    if (w < S(parent, 60)) w = S(parent, 60);

    RECT r{ x, y, x + w, y + h };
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

static void DrawHandle(Graphics& g, PointF p, float r, bool filled, Color fill, Color outline)
{
    Pen pen(outline, 1.0f);
    if (filled) {
        SolidBrush br(fill);
        g.FillEllipse(&br, p.X - r, p.Y - r, r * 2, r * 2);
    }
    else {
        SolidBrush bg(Color(outline.GetA(), 30, 30, 30));
        g.FillEllipse(&bg, p.X - r, p.Y - r, r * 2, r * 2);
    }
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
    const DWORD elapsed = GetTickCount() - g_kspMorph.startTick;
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

// Both layers use the same closed curve area and translucent vertical gradient.
static void FillCurveArea(Graphics& g, const RectF& inner, GraphicsPath& curvePath,
    const RectF& activeRect, float baselineY, Color top, Color bottom)
{
    GraphicsPath fillPath;
    fillPath.AddPath(&curvePath,FALSE);
    fillPath.AddLine(activeRect.GetRight(),baselineY,activeRect.X,baselineY);
    fillPath.CloseFigure();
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

static void RenderGraphContent(Graphics& g, const RectF& inner, const KeyDeadzone& ks,
    bool isMorphing, const std::vector<KeyDeadzone>& backgrounds)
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

    GraphicsState st = g.Save();
    g.SetClip(activeRect, CombineModeIntersect);

    // Fill under curve down to baseline = yMin (not to bottom gray zone)
    float baselineY = yMinScr;

    Color accent(255, 255, 170, 0);
    Color topC(200, accent.GetR(), accent.GetG(), accent.GetB());
    Color botC(25, accent.GetR(), accent.GetG(), accent.GetB());
    FillCurveArea(g,inner,curvePath,activeRect,baselineY,topC,botC);

    Pen linePen(topC, 3.0f);
    g.DrawPath(&linePen, &curvePath);

    g.Restore(st);
}

// ----------------------------------------------------------------------------
// Graph Cache (struct + global + ensure/free)
// ----------------------------------------------------------------------------
struct GraphCache
{
    HDC memDC = nullptr;
    HBITMAP bmp = nullptr;
    HBITMAP oldBmp = nullptr;

    int w = 0;
    int h = 0;
    bool valid = false;

    KeyDeadzone lastKs{};
    KspGraphMode lastMode{};
    bool lastMorphing = false; // avoid keeping last morph frame into static
    std::vector<KeyDeadzone> lastBackgrounds;
};

static GraphCache g_cache;

static void GraphCache_Free(GraphCache& cache = g_cache)
{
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
static void RenderGraphToDC(HDC dc, int w, int h, const KeyDeadzone& ks, bool morphing,
    const std::vector<KeyDeadzone>& backgrounds)
{
    if (!dc || w <= 1 || h <= 1) return;

    Graphics g(dc);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    g.SetCompositingQuality(CompositingQualityHighQuality);
    g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);

    RectF bounds(0.0f, 0.0f, (float)w, (float)h);
    RectF inner = GraphInnerFromBounds(bounds);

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

    RenderGraphContent(g, inner, ks, morphing, backgrounds);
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

static void DrawLiveMarkerOverlay(Graphics& g, const RectF& inner, const KeyDeadzone& ks, bool morphing)
{
    if (!Ksp_IsKeySelected()) return;
    uint16_t hid = g_kspSelectedHid;
    if (!halljoy::keycode::IsSupported(hid)) return;

    float raw = (float)BackendUI_GetRawMilli(hid) / 1000.0f;
    float out = (float)BackendUI_GetAnalogMilli(hid)/1000.f;
    if(KeySettingsPanel_ActiveBinding(nullptr,nullptr))out=KeySettingsPanel_ApplySelectedCurve(raw);
    const PointF p = MarkerPoint(inner, ks, morphing, raw, out);

    {
        Pen vx(Color(70, 255, 255, 255), 1.0f);
        vx.SetDashStyle(DashStyleDot);
        g.DrawLine(&vx, PointF(p.X, inner.Y), PointF(p.X, inner.GetBottom()));
        Pen hy(Color(60, 255, 255, 255), 1.0f);
        hy.SetDashStyle(DashStyleDot);
        g.DrawLine(&hy, PointF(inner.X, p.Y), PointF(inner.GetRight(), p.Y));
    }

    {
        Color fill = GpFromColorRef(UiTheme::Color_Accent(), 255);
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

// ---------------- Mouse interaction ----------------

#if defined(HALLJOY_RUST_MAPPING)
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
    return true;
}
#endif

static float DistSq2(PointF a, POINT b)
{
    float dx = a.X - (float)b.x;
    float dy = a.Y - (float)b.y;
    return dx * dx + dy * dy;
}

bool Ksp_GraphHandleMouse(HWND parent, UINT msg, WPARAM wParam, LPARAM lParam)
{
    // A captured gesture may never write into a different key/action/profile.
    if(g_drag!=DragTarget::None && (g_dragProfileRevision!=halljoy::profile_runtime::revision.load(std::memory_order_acquire) ||
        g_dragCurveIdentity!=ActiveCurveIdentity())) {
        g_drag=DragTarget::None;if(GetCapture()==parent)ReleaseCapture();
        InvalidateCpHint(parent);InvalidateRect(parent,nullptr,FALSE);return true;
    }
    RectF grOuter = GraphRectF(parent);
    RectF gr = GraphInnerFromBounds(grOuter);

    POINT pt{};
    if (msg == WM_MOUSEWHEEL)
    {
        pt.x = (short)LOWORD(lParam);
        pt.y = (short)HIWORD(lParam);
        ScreenToClient(parent, &pt);
    }
    else
    {
        pt.x = (short)LOWORD(lParam);
        pt.y = (short)HIWORD(lParam);
    }

    float margin = (float)S(parent, 16);
    bool inArea =
        (pt.x >= grOuter.X - margin && pt.x <= grOuter.GetRight() + margin &&
            pt.y >= grOuter.Y - margin && pt.y <= grOuter.GetBottom() + margin);

    if (!inArea && msg == WM_LBUTTONDOWN) return false;

    KeyDeadzone ks = Ksp_GetActiveSettings();

    auto toScr = [&](float x, float y) -> PointF {
        return PointF(gr.X + x * gr.Width, gr.GetBottom() - y * gr.Height);
        };

    PointF p0 = toScr(ks.low, ks.antiDeadzone);
    PointF p3 = toScr(ks.high, ks.outputCap);
    PointF p1 = toScr(ks.cp1_x, ks.cp1_y);
    PointF p2 = toScr(ks.cp2_x, ks.cp2_y);

    float hitR = (float)S(parent, 10);
    float hitRSq = hitR * hitR;

    auto setCursor = [&](bool hover) {
        SetCursor(LoadCursorW(nullptr, hover ? IDC_HAND : IDC_ARROW));
        };

    // Capture can be lost without WM_LBUTTONUP (Alt-Tab, a menu, another
    // window taking capture). A drag must never survive it, or later plain
    // mouse movement would keep editing and saving the curve.
    if (g_drag != DragTarget::None && msg != WM_LBUTTONDOWN && msg != WM_LBUTTONUP &&
        GetCapture() != parent)
    {
        const DragTarget old = g_drag;
        g_drag = DragTarget::None;
        if (old == DragTarget::C1 || old == DragTarget::C2)
            InvalidateCpHint(parent);
        UpdateInfoLabelIfNeeded(true);
        Ksp_SyncUI();
        InvalidateRect(parent, nullptr, FALSE);
        Ksp_RequestSave(parent);
    }

    switch (msg)
    {
    case WM_LBUTTONDOWN:
    {
        Ksp_GraphCancelSelectionFade();
        DragTarget old = g_drag;
        g_drag = DragTarget::None;

        if (DistSq2(p0, pt) <= hitRSq) g_drag = DragTarget::Start;
        else if (DistSq2(p3, pt) <= hitRSq) g_drag = DragTarget::End;
        else if (DistSq2(p1, pt) <= hitRSq) g_drag = DragTarget::C1;
        else if (DistSq2(p2, pt) <= hitRSq) g_drag = DragTarget::C2;

        if (g_drag != DragTarget::None)
        {
            SetFocus(parent);
            SetCapture(parent);
            g_dragProfileRevision=halljoy::profile_runtime::revision.load(std::memory_order_acquire);
            g_dragCurveIdentity=ActiveCurveIdentity();

            // FIX #2: update hint immediately when a CP is grabbed
            if (g_drag == DragTarget::C1 || g_drag == DragTarget::C2)
                InvalidateCpHint(parent);

            if (old != g_drag) InvalidateRect(parent, nullptr, FALSE);
            UpdateInfoLabelIfNeeded(true);
            return true;
        }
        return false;
    }

    case WM_MOUSEMOVE:
    {
        if (g_drag == DragTarget::None)
        {
            bool hover =
                (DistSq2(p0, pt) <= hitRSq) || (DistSq2(p3, pt) <= hitRSq) ||
                (DistSq2(p1, pt) <= hitRSq) || (DistSq2(p2, pt) <= hitRSq);

            if (hover != g_hoverHandle)
            {
                g_hoverHandle = hover;
                setCursor(hover);
            }
            return false;
        }

        if (gr.Width <= 1.0f || gr.Height <= 1.0f)
            return true; // Collapsed graph: no finite position to store.
        float nx = (float)(pt.x - gr.X) / gr.Width;
        float ny = (float)(gr.GetBottom() - pt.y) / gr.Height;
        nx = std::clamp(nx, 0.0f, 1.0f);
        ny = std::clamp(ny, 0.0f, 1.0f);

        float minGap = 0.01f;

        if (g_drag == DragTarget::Start)
        {
            if (nx > ks.high - minGap) nx = ks.high - minGap;
            ks.low = nx;
            ks.antiDeadzone = ny;
            ks.cp1_x = std::clamp(ks.cp1_x, ks.low + minGap, ks.high - minGap);
            ks.cp2_x = std::clamp(ks.cp2_x, ks.cp1_x + minGap, ks.high - minGap);
            Ksp_SaveActiveSettings(ks);
        }
        else if (g_drag == DragTarget::End)
        {
            if (nx < ks.low + minGap) nx = ks.low + minGap;
            ks.high = nx;
            ks.outputCap = ny;
            ks.cp1_x = std::clamp(ks.cp1_x, ks.low + minGap, ks.high - minGap);
            ks.cp2_x = std::clamp(ks.cp2_x, ks.cp1_x + minGap, ks.high - minGap);
            Ksp_SaveActiveSettings(ks);
        }
        else if (g_drag == DragTarget::C1)
        {
            ks.cp1_x = std::clamp(nx, ks.low + minGap, ks.cp2_x - minGap);
            ks.cp1_y = ny;
            Ksp_SaveActiveSettings(ks);
        }
        else if (g_drag == DragTarget::C2)
        {
            ks.cp2_x = std::clamp(nx, ks.cp1_x + minGap, ks.high - minGap);
            ks.cp2_y = ny;
            Ksp_SaveActiveSettings(ks);
        }

        UpdateInfoLabelIfNeeded(false);
        RECT rcInv = GraphRectR(parent);
        InvalidateRect(parent, &rcInv, FALSE);
        return true;
    }

    case WM_MOUSEWHEEL:
    {
        if (g_drag != DragTarget::C1 && g_drag != DragTarget::C2) return false;
        int delta = GET_WHEEL_DELTA_WPARAM(wParam);
        if (delta == 0) return true;

        float step = 0.05f;
        float d = step * (float)delta / 120.0f;

        if (g_drag == DragTarget::C1)
            ks.cp1_w = std::clamp(ks.cp1_w + d, 0.0f, 1.0f);
        else
            ks.cp2_w = std::clamp(ks.cp2_w + d, 0.0f, 1.0f);

        Ksp_SaveActiveSettings(ks);

        RECT rcInv = GraphRectR(parent);
        InvalidateRect(parent, &rcInv, FALSE);

        // FIX #2: invalidate hint so percent updates live
        InvalidateCpHint(parent);

        UpdateInfoLabelIfNeeded(false);
        Ksp_RequestSave(parent);
        return true;
    }

    case WM_LBUTTONUP:
        if (g_drag != DragTarget::None)
        {
            DragTarget old = g_drag;
            g_drag = DragTarget::None;
            ReleaseCapture();

            // FIX #2: hide/update hint immediately on release
            if (old == DragTarget::C1 || old == DragTarget::C2)
                InvalidateCpHint(parent);

            if (old != DragTarget::None) InvalidateRect(parent, nullptr, FALSE);
            UpdateInfoLabelIfNeeded(true);
            Ksp_SyncUI();
            InvalidateRect(parent, nullptr, FALSE);
            Ksp_RequestSave(parent);
            return true;
        }
        return false;
    }

    return false;
}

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

static void DrawGraphRetainedContent(HDC hdc, const KspGraphFrame& frame, bool drawThreshold=true)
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
            RenderGraphToDC(g_cache.memDC, w, h, ks, morphing, backgrounds);
            g_cache.lastKs = ks;
            g_cache.lastMode = mode;
            g_cache.lastMorphing = morphing;
            g_cache.lastBackgrounds = std::move(backgrounds);
            g_cache.valid = true;
        }

        BitBlt(hdc,
            (int)std::lround(bounds.X), (int)std::lround(bounds.Y),
            w, h,
            g_cache.memDC, 0, 0, SRCCOPY);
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

static void DrawCurveHandles(Graphics& g,const RectF& bounds,const KeyDeadzone& ks,float opacity) {
    if(opacity<=0)return;
    RectF inner = GraphInnerFromBounds(bounds);
    auto toScr = [&](float x, float y) -> PointF {
        return PointF(inner.X + x * inner.Width, inner.GetBottom() - y * inner.Height);
        };

    PointF p0 = toScr(ks.low, ks.antiDeadzone);
    PointF p3 = toScr(ks.high, ks.outputCap);
    PointF p1 = toScr(ks.cp1_x, ks.cp1_y);
    PointF p2 = toScr(ks.cp2_x, ks.cp2_y);

    const BYTE alpha=(BYTE)std::lround(255.f*opacity);
    Color hFill(alpha, 255, 255, 255), hOutline(alpha, 0, 0, 0);
    DrawHandle(g, p0, 5.0f, true, hFill, hOutline);
    DrawHandle(g, p3, 5.0f, true, hFill, hOutline);
    DrawHandle(g, p1, 4.0f, false, hFill, hOutline);
    DrawHandle(g, p2, 4.0f, false, hFill, hOutline);

    float w1 = std::clamp(ks.cp1_w, 0.0f, 1.0f);
    float w2 = std::clamp(ks.cp2_w, 0.0f, 1.0f);
    BYTE a1 = (BYTE)std::clamp((int)std::lround(20.0f + 140.0f * w1), 0, 255);
    BYTE a2 = (BYTE)std::clamp((int)std::lround(20.0f + 140.0f * w2), 0, 255);

    Pen g1(Color((BYTE)std::lround(a1*opacity), 255, 255, 255), 1.0f);
    Pen g2(Color((BYTE)std::lround(a2*opacity), 255, 255, 255), 1.0f);
    g1.SetDashStyle(DashStyleDot);
    g2.SetDashStyle(DashStyleDot);

    g.DrawLine(&g1, p0, p1);
    g.DrawLine(&g2, p3, p2);
}

static void DrawGraphViewportOverlay(HDC hdc, const KspGraphFrame& frame, bool drawLive=true)
{
    const RectF& bounds = frame.bounds;
    const KeyDeadzone& ks = frame.settings;
    const bool morphing = frame.morphing;

    // The live marker is intentionally excluded from every retained cache.
    {
        Graphics gg(hdc);
        gg.SetSmoothingMode(SmoothingModeAntiAlias);
        gg.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        gg.SetCompositingQuality(CompositingQualityHighQuality);
        gg.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);

        gg.SetClip(bounds);
        RectF innerAbs = GraphInnerFromBounds(bounds);

        if(drawLive)DrawLiveMarkerOverlay(gg, innerAbs, ks, morphing);
    }

    // Old handles fade out in place; new handles fade in above the live marker.
    // Hit testing and actual output already belong to the selected action.
    {
        Graphics g(hdc);
        g.SetSmoothingMode(SmoothingModeAntiAlias);
        g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        g.SetClip(bounds);
        const float progress=SelectionProgress();
        for(const auto& layer:g_selectionFade.handles)
            DrawCurveHandles(g,bounds,layer.settings,layer.opacity*(1.f-progress));
        DrawCurveHandles(g,bounds,ks,progress);
    }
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
        DrawGraphViewportOverlay(dc,frame,false); // handles are tested, live telemetry is not frozen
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

void Ksp_GraphDrawRetainedContent(HDC hdc, const RECT&)
{
    KspGraphFrame frame{};
    if (CaptureGraphFrame(&frame))
        DrawGraphRetainedContent(hdc, frame);
}

void Ksp_GraphDrawViewportOverlay(HDC hdc, const RECT&)
{
    KspGraphFrame frame{};
    if (CaptureGraphFrame(&frame))
        DrawGraphViewportOverlay(hdc, frame);
}

void Ksp_GraphDraw(HDC hdc, const RECT&)
{
    KspGraphFrame frame{};
    if (!CaptureGraphFrame(&frame)) return;
    DrawGraphRetainedContent(hdc, frame);
    DrawGraphViewportOverlay(hdc, frame);
}

// -----------------------------------------------------------------------------
// Shutdown/cleanup
// -----------------------------------------------------------------------------
void KeySettingsPanel_Shutdown()
{
    if (g_kspParent && GetCapture() == g_kspParent)
        ReleaseCapture();

    g_drag = DragTarget::None;
    g_hoverHandle = false;
    g_lastInfoText.clear();

    Ksp_GraphCancelSelectionFade();
    GraphCache_Free();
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
