#define NOMINMAX
#include "backend_curve.h"
#include "keychron_onboard_curve.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>

#include "analog_key_codes.h"
#include "curve_math.h"
#include "key_settings.h"
#include "publication_generation.h"
#include "settings.h"

namespace
{
struct CurveDef
{
    float x0 = 0.0f, y0 = 0.0f;
    float x1 = 0.0f, y1 = 0.0f;
    float x2 = 0.0f, y2 = 0.0f;
    float x3 = 1.0f, y3 = 1.0f;
    float w1 = 1.0f;
    float w2 = 1.0f;
    UINT mode = 0;
    bool invert = false;
    float buttonThreshold=0.10f;
    bool separateBindings=false;
};

static halljoy::publication::Generation g_curveCacheGeneration;

static float Clamp01(float v)
{
    return std::isfinite(v) ? std::clamp(v, 0.0f, 1.0f) : 0.0f;
}

static float ApplyCurve_LinearSegments(float x, const CurveDef& c)
{
    float xa, ya, xb, yb;
    if (x <= c.x1) {
        xa = c.x0; ya = c.y0;
        xb = c.x1; yb = c.y1;
    }
    else if (x <= c.x2) {
        xa = c.x1; ya = c.y1;
        xb = c.x2; yb = c.y2;
    }
    else {
        xa = c.x2; ya = c.y2;
        xb = c.x3; yb = c.y3;
    }

    float denom = (xb - xa);
    if (std::fabs(denom) < 1e-6f) return Clamp01(yb);

    float t = (x - xa) / denom;
    t = std::clamp(t, 0.0f, 1.0f);
    return Clamp01(ya + (yb - ya) * t);
}

static float ApplyCurve_SmoothRationalBezier(float x, const CurveDef& c)
{
    CurveMath::Curve01 cc{};
    cc.x0 = c.x0; cc.y0 = c.y0;
    cc.x1 = c.x1; cc.y1 = c.y1;
    cc.x2 = c.x2; cc.y2 = c.y2;
    cc.x3 = c.x3; cc.y3 = c.y3;
    cc.w1 = Clamp01(c.w1);
    cc.w2 = Clamp01(c.w2);
    return CurveMath::EvalRationalYForX(cc, x, 18);
}

static CurveDef NormalizeCurveDef(CurveDef c)
{
    c.w1 = Clamp01(c.w1);
    c.w2 = Clamp01(c.w2);

    c.y0 = Clamp01(c.y0); c.y1 = Clamp01(c.y1);
    c.y2 = Clamp01(c.y2); c.y3 = Clamp01(c.y3);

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

struct BindingCurveCacheEntry {
    uint64_t stamp=0;uint32_t identity=0;
    CurveDef curve{};bool active=false,sampled=false;
    float qualifiedRaw=0,shadowRaw=0,qualified=0,shadow=0;
};
struct CurveThreadCache
{
    uint64_t stamp = 0;
    bool globalReady = false;
    std::shared_ptr<const BindingCurveTable> bindingCurves;
    std::array<BindingCurveCacheEntry,512> actionCache{};
    CurveDef globalCurve{};
    std::array<uint8_t, halljoy::keycode::kCount> hasCurve{};
    std::array<CurveDef, halljoy::keycode::kCount> curves{};
};

static CurveThreadCache& GetCurveThreadCache()
{
    static thread_local CurveThreadCache c;
    uint64_t stamp = g_curveCacheGeneration.Observe();
    if (c.stamp != stamp)
    {
        c.stamp = stamp;
        c.globalReady = false;
        c.hasCurve.fill(0u);
        c.bindingCurves=KeySettings_CaptureBindingCurves();
    }
    return c;
}

static CurveDef BuildGlobalCurveSnapshot()
{
    CurveDef c{};
    c.invert = Settings_GetInputInvert();
    c.buttonThreshold=Settings_GetButtonPressThreshold();
    c.mode = Settings_GetInputCurveMode();

    c.x0 = Settings_GetInputDeadzoneLow();
    c.x3 = Settings_GetInputDeadzoneHigh();
    c.y0 = Settings_GetInputAntiDeadzone();
    c.y3 = Settings_GetInputOutputCap();

    c.x1 = Settings_GetInputBezierCp1X();
    c.y1 = Settings_GetInputBezierCp1Y();
    c.x2 = Settings_GetInputBezierCp2X();
    c.y2 = Settings_GetInputBezierCp2Y();

    c.w1 = Settings_GetInputBezierCp1W();
    c.w2 = Settings_GetInputBezierCp2W();
    return NormalizeCurveDef(c);
}

static CurveDef CurveFromSettings(const KeyDeadzone& ks) {
    CurveDef c{};
    c.invert=ks.invert;c.mode=ks.curveMode==0?0:1;
    c.x0=ks.low;c.y0=ks.antiDeadzone;c.x1=ks.cp1_x;c.y1=ks.cp1_y;
    c.x2=ks.cp2_x;c.y2=ks.cp2_y;c.x3=ks.high;c.y3=ks.outputCap;
    c.w1=ks.cp1_w;c.w2=ks.cp2_w;
    return NormalizeCurveDef(c);
}
static hjo_curve ExportCurveDef(const CurveDef& c) {
    return {{c.x0,c.x1,c.x2,c.x3},{c.y0,c.y1,c.y2,c.y3},
        {CurveMath::Weight01ToRational(c.w1),CurveMath::Weight01ToRational(c.w2)},
        static_cast<uint8_t>(c.mode==1),static_cast<uint8_t>(c.invert)};
}
static CurveDef BuildCurveForHid(uint16_t hid)
{
    CurveThreadCache& cache = GetCurveThreadCache();
    if (halljoy::keycode::IsSupported(hid) && cache.hasCurve[hid] != 0)
        return cache.curves[hid];

    CurveDef c{};
    const KeyDeadzone ks = KeySettings_Get(hid);
    if (ks.useUnique)
    {
        c=CurveFromSettings(ks);
    }
    else
    {
        if (!cache.globalReady)
        {
            cache.globalCurve = BuildGlobalCurveSnapshot();
            cache.globalReady = true;
        }
        c = cache.globalCurve;
    }

    c.buttonThreshold=ks.useUniqueButtonThreshold?ks.buttonPressThreshold:Settings_GetButtonPressThreshold();
    c.separateBindings=ks.useUnique && ks.separateBindingCurves;
    if (halljoy::keycode::IsSupported(hid))
    {
        cache.curves[hid] = c;
        cache.hasCurve[hid] = 1u;
    }
    return c;
}

static float ApplyCurve(float x01Raw, const CurveDef& c)
{
    float x01 = Clamp01(x01Raw);
    if (c.invert) x01 = 1.0f - x01;
    // Anti-deadzone applies once there is travel in the configured direction.
    if (x01 == 0.0f || x01 < c.x0) return 0.0f;
    if (x01 > c.x3) return Clamp01(c.y3);

    if (c.mode == 1) return ApplyCurve_LinearSegments(x01, c);
    return ApplyCurve_SmoothRationalBezier(x01, c);
}
}

void BackendCurve_BeginTick()
{
}

void BackendCurve_Invalidate()
{
    g_curveCacheGeneration.Publish();
}

uint64_t BackendCurve_GetGeneration()
{
    return g_curveCacheGeneration.Observe();
}

float BackendCurve_ButtonPressThresholdByHid(uint16_t hid)
{
    return BuildCurveForHid(hid).buttonThreshold;
}

float BackendCurve_ApplyByHid(uint16_t hid, float x01Raw)
{
    return ApplyCurve(x01Raw, BuildCurveForHid(hid));
}

void BackendCurve_ApplyPairByHid(uint16_t hid,
    float qualifiedRaw, float shadowRaw,
    float* qualifiedFiltered, float* shadowFiltered)
{
    const CurveDef curve = BuildCurveForHid(hid);
    if (qualifiedFiltered)
        *qualifiedFiltered = ApplyCurve(qualifiedRaw, curve);
    if (shadowFiltered)
        *shadowFiltered = ApplyCurve(shadowRaw, curve);
}

void BackendCurve_ExportPrepared(uint16_t hid, hjo_curve& out)
{
    out=ExportCurveDef(BuildCurveForHid(hid));
}

namespace {
BindingCurveCacheEntry* BindingDefinition(uint16_t hid,unsigned pad,unsigned action) {
    const auto shared=BuildCurveForHid(hid);
    if(!shared.separateBindings || pad>=4 || action>=25)return nullptr;
    auto& cache=GetCurveThreadCache();
    const auto identity=KeySettings_BindingCurveId(hid,pad,action);
    auto& entry=cache.actionCache[identity%cache.actionCache.size()];
    if(entry.stamp!=cache.stamp || entry.identity!=identity) {
        KeyDeadzone settings{};
        entry.stamp=cache.stamp;entry.identity=identity;entry.sampled=false;
        entry.active=cache.bindingCurves && KeySettings_FindBindingCurve(*cache.bindingCurves,hid,pad,action,settings);
        if(entry.active)entry.curve=CurveFromSettings(settings);
    }
    return entry.active?&entry:nullptr;
}
}
bool BackendCurve_ApplyBindingPair(uint16_t hid,unsigned pad,unsigned action,
    float qualifiedRaw,float shadowRaw,float* qualified,float* shadow) {
    auto* entry=BindingDefinition(hid,pad,action);if(!entry)return false;
    if(!entry->sampled || entry->qualifiedRaw!=qualifiedRaw || entry->shadowRaw!=shadowRaw) {
        entry->qualified=ApplyCurve(qualifiedRaw,entry->curve);
        entry->shadow=shadowRaw==qualifiedRaw?entry->qualified:ApplyCurve(shadowRaw,entry->curve);
        entry->qualifiedRaw=qualifiedRaw;entry->shadowRaw=shadowRaw;entry->sampled=true;
    }
    if(qualified)*qualified=entry->qualified;
    if(shadow)*shadow=entry->shadow;
    return true;
}
float BackendCurve_ApplyForBinding(uint16_t hid,unsigned pad,unsigned action,float raw) {
    float result=0;
    return BackendCurve_ApplyBindingPair(hid,pad,action,raw,raw,&result,nullptr)?result:BackendCurve_ApplyByHid(hid,raw);
}
bool BackendCurve_ExportBindingPrepared(uint16_t hid,unsigned pad,unsigned action,hjo_curve& out) {
    const auto* entry=BindingDefinition(hid,pad,action);if(!entry)return false;
    out=ExportCurveDef(entry->curve);return true;
}
