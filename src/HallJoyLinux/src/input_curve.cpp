#include "input_curve.h"

#include <algorithm>
#include <cmath>

#include "button_threshold.h"
#include "curve_math.h"
#include "key_settings.h"

namespace halljoy::linux_port
{
namespace
{
float Clamp01(float value) noexcept
{
    return std::isfinite(value) ? std::clamp(value, 0.0f, 1.0f) : 0.0f;
}

float LinearSegments(float x, const InputCurves::Definition& c) noexcept
{
    float xa, ya, xb, yb;
    if (x <= c.x1)
    {
        xa = c.x0;
        ya = c.y0;
        xb = c.x1;
        yb = c.y1;
    }
    else if (x <= c.x2)
    {
        xa = c.x1;
        ya = c.y1;
        xb = c.x2;
        yb = c.y2;
    }
    else
    {
        xa = c.x2;
        ya = c.y2;
        xb = c.x3;
        yb = c.y3;
    }
    const float denominator = xb - xa;
    if (std::fabs(denominator) < 1e-6f) return Clamp01(yb);
    const float t = std::clamp((x - xa) / denominator, 0.0f, 1.0f);
    return Clamp01(ya + (yb - ya) * t);
}

float SmoothBezier(float x, const InputCurves::Definition& c) noexcept
{
    CurveMath::Curve01 curve{};
    curve.x0 = c.x0;
    curve.y0 = c.y0;
    curve.x1 = c.x1;
    curve.y1 = c.y1;
    curve.x2 = c.x2;
    curve.y2 = c.y2;
    curve.x3 = c.x3;
    curve.y3 = c.y3;
    curve.w1 = Clamp01(c.w1);
    curve.w2 = Clamp01(c.w2);
    return CurveMath::EvalRationalYForX(curve, x, 18);
}

InputCurves::Definition FromKey(const KeyDeadzone& ks) noexcept
{
    InputCurves::Definition c{};
    c.invert = ks.invert;
    c.mode = ks.curveMode == 0 ? 0u : 1u;
    c.x0 = ks.low;
    c.y0 = ks.antiDeadzone;
    c.x1 = ks.cp1_x;
    c.y1 = ks.cp1_y;
    c.x2 = ks.cp2_x;
    c.y2 = ks.cp2_y;
    c.x3 = ks.high;
    c.y3 = ks.outputCap;
    c.w1 = ks.cp1_w;
    c.w2 = ks.cp2_w;
    return InputCurves::Normalize(c);
}
}

// Same normalisation as NormalizeCurveDef in backend_curve.cpp.
InputCurves::Definition InputCurves::Normalize(Definition c) noexcept
{
    c.w1 = Clamp01(c.w1);
    c.w2 = Clamp01(c.w2);
    c.y0 = Clamp01(c.y0);
    c.y1 = Clamp01(c.y1);
    c.y2 = Clamp01(c.y2);
    c.y3 = Clamp01(c.y3);
    c.x0 = Clamp01(c.x0);
    c.x3 = Clamp01(c.x3);
    if (c.x3 < c.x0 + 0.01f) c.x3 = std::clamp(c.x0 + 0.01f, 0.01f, 1.0f);
    const float minGap = 0.001f;
    c.x1 = std::clamp(c.x1, c.x0, c.x3);
    c.x2 = std::clamp(c.x2, c.x0, c.x3);
    c.x1 = std::clamp(c.x1, c.x0, c.x3 - minGap);
    c.x2 = std::clamp(c.x2, c.x1, c.x3);
    return c;
}

float InputCurves::Evaluate(const Definition& c, float raw01) noexcept
{
    float x = Clamp01(raw01);
    if (c.invert) x = 1.0f - x;
    if (x < c.x0) return 0.0f;
    if (x > c.x3) return Clamp01(c.y3);
    return c.mode == 1 ? LinearSegments(x, c) : SmoothBezier(x, c);
}

void InputCurves::Build(const GlobalCurve& g)
{
    Definition global{};
    global.x0 = g.low;
    global.y0 = g.antiDeadzone;
    global.x1 = g.cp1x;
    global.y1 = g.cp1y;
    global.x2 = g.cp2x;
    global.y2 = g.cp2y;
    global.x3 = g.high;
    global.y3 = g.outputCap;
    global.w1 = g.cp1w;
    global.w2 = g.cp2w;
    global.mode = g.curveMode == 0 ? 0u : 1u;
    global.invert = g.invert;
    global_ = Normalize(global);

    const float globalThreshold = buttons::NormalizeThreshold(g.buttonPressThreshold);
    for (std::size_t hid = 0; hid < keycode::kCount; ++hid)
    {
        hasOwn_[hid] = 0;
        thresholds_[hid] = globalThreshold;
        if (hid == 0) continue;
        const KeyDeadzone ks = KeySettings_Get(static_cast<std::uint16_t>(hid));
        if (ks.useUnique)
        {
            own_[hid] = FromKey(ks);
            hasOwn_[hid] = 1;
        }
        if (ks.useUniqueButtonThreshold) thresholds_[hid] = buttons::NormalizeThreshold(ks.buttonPressThreshold);
    }
}

float InputCurves::Apply(std::uint16_t hid, float raw01) const noexcept
{
    if (keycode::IsSupported(hid) && hasOwn_[hid]) return Evaluate(own_[hid], raw01);
    return Evaluate(global_, raw01);
}

float InputCurves::ButtonThreshold(std::uint16_t hid) const noexcept
{
    return keycode::IsSupported(hid) ? thresholds_[hid] : thresholds_[0];
}
}

// The shared KeySettings store notifies the Windows curve cache through this
// hook. Linux rebuilds InputCurves explicitly on every (re)load instead.
void BackendCurve_Invalidate() {}
