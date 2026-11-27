#include "key_settings.h"
#include "backend_curve.h"
#include "button_threshold.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <shared_mutex>
#include <mutex>
#include <cmath>
#include <cstdint>

// The complete supported semantic domain is compact (0x001..0x483), so all
// keys use the same prepared table. This deliberately excludes arbitrary
// 16-bit values and preserves the distinct UAP Fn/OEM identities.
static std::array<KeyDeadzone, halljoy::keycode::kCount> g_data{};
static std::shared_mutex g_dataMutex;
static std::atomic<std::shared_ptr<const BindingCurveTable>> g_bindingCurves{std::make_shared<const BindingCurveTable>()};

struct FastSnapshot
{
    std::atomic<uint32_t> seq{ 0 };
    std::atomic<uint8_t> useUnique{ 0 };
    std::atomic<uint8_t> separateBindings{0};
    std::atomic<uint8_t> uniqueButtonThreshold{0};
    std::atomic<int16_t> buttonThresholdM{100};
    std::atomic<uint8_t> invert{ 0 };
    std::atomic<uint8_t> curveMode{ 1 };
    std::atomic<int16_t> lowM{ 80 };
    std::atomic<int16_t> highM{ 900 };
    std::atomic<int16_t> antiDeadzoneM{ 0 };
    std::atomic<int16_t> outputCapM{ 1000 };
    std::atomic<int16_t> cp1xM{ 380 };
    std::atomic<int16_t> cp1yM{ 330 };
    std::atomic<int16_t> cp2xM{ 680 };
    std::atomic<int16_t> cp2yM{ 660 };
    std::atomic<int16_t> cp1wM{ 1000 };
    std::atomic<int16_t> cp2wM{ 1000 };
};

static std::array<FastSnapshot, halljoy::keycode::kCount> g_snapshot{};

static int16_t ToMilli(float v)
{
    int m = (int)lroundf(std::clamp(v, 0.0f, 1.0f) * 1000.0f);
    return (int16_t)std::clamp(m, 0, 1000);
}

static float FromMilli(int16_t m)
{
    return (float)std::clamp((int)m, 0, 1000) / 1000.0f;
}

static void SnapshotStore(uint16_t hid, const KeyDeadzone& s)
{
    FastSnapshot& snap = g_snapshot[hid];
    snap.seq.fetch_add(1u, std::memory_order_acq_rel); // odd => writer in progress

    snap.useUnique.store(s.useUnique ? 1u : 0u, std::memory_order_relaxed);
    snap.separateBindings.store(s.separateBindingCurves?1u:0u,std::memory_order_relaxed);
    snap.uniqueButtonThreshold.store(s.useUniqueButtonThreshold?1u:0u,std::memory_order_relaxed);
    snap.buttonThresholdM.store(ToMilli(s.buttonPressThreshold),std::memory_order_relaxed);
    snap.invert.store(s.invert ? 1u : 0u, std::memory_order_relaxed);
    snap.curveMode.store((s.curveMode == 0) ? 0u : 1u, std::memory_order_relaxed);

    snap.lowM.store(ToMilli(s.low), std::memory_order_relaxed);
    snap.highM.store(ToMilli(s.high), std::memory_order_relaxed);
    snap.antiDeadzoneM.store(ToMilli(s.antiDeadzone), std::memory_order_relaxed);
    snap.outputCapM.store(ToMilli(s.outputCap), std::memory_order_relaxed);
    snap.cp1xM.store(ToMilli(s.cp1_x), std::memory_order_relaxed);
    snap.cp1yM.store(ToMilli(s.cp1_y), std::memory_order_relaxed);
    snap.cp2xM.store(ToMilli(s.cp2_x), std::memory_order_relaxed);
    snap.cp2yM.store(ToMilli(s.cp2_y), std::memory_order_relaxed);
    snap.cp1wM.store(ToMilli(s.cp1_w), std::memory_order_relaxed);
    snap.cp2wM.store(ToMilli(s.cp2_w), std::memory_order_relaxed);

    snap.seq.fetch_add(1u, std::memory_order_release); // even => stable
}

static KeyDeadzone SnapshotLoad(uint16_t hid)
{
    KeyDeadzone out{};
    FastSnapshot& snap = g_snapshot[hid];

    for (unsigned attempt = 0; attempt < 3u; ++attempt)
    {
        uint32_t s1 = snap.seq.load(std::memory_order_acquire);
        if (s1 & 1u)
        {
            continue;
        }

        out.useUnique = snap.useUnique.load(std::memory_order_relaxed) != 0;
        out.separateBindingCurves = snap.separateBindings.load(std::memory_order_relaxed)!=0;
        out.useUniqueButtonThreshold = snap.uniqueButtonThreshold.load(std::memory_order_relaxed)!=0;
        out.buttonPressThreshold = FromMilli(snap.buttonThresholdM.load(std::memory_order_relaxed));
        out.invert = snap.invert.load(std::memory_order_relaxed) != 0;
        out.curveMode = (uint8_t)(snap.curveMode.load(std::memory_order_relaxed) == 0 ? 0 : 1);

        out.low = FromMilli(snap.lowM.load(std::memory_order_relaxed));
        out.high = FromMilli(snap.highM.load(std::memory_order_relaxed));
        out.antiDeadzone = FromMilli(snap.antiDeadzoneM.load(std::memory_order_relaxed));
        out.outputCap = FromMilli(snap.outputCapM.load(std::memory_order_relaxed));
        out.cp1_x = FromMilli(snap.cp1xM.load(std::memory_order_relaxed));
        out.cp1_y = FromMilli(snap.cp1yM.load(std::memory_order_relaxed));
        out.cp2_x = FromMilli(snap.cp2xM.load(std::memory_order_relaxed));
        out.cp2_y = FromMilli(snap.cp2yM.load(std::memory_order_relaxed));
        out.cp1_w = FromMilli(snap.cp1wM.load(std::memory_order_relaxed));
        out.cp2_w = FromMilli(snap.cp2wM.load(std::memory_order_relaxed));

        uint32_t s2 = snap.seq.load(std::memory_order_acquire);
        if (s1 == s2)
            return out;

    }

    // Every field is atomic, so this bounded fallback cannot race in the C++
    // sense. It is reached only while a direct UI writer is continuously
    // changing this one key; profile transactions remain excluded by their
    // outer commit gate.
    out.useUnique = snap.useUnique.load(std::memory_order_acquire) != 0;
    out.separateBindingCurves = snap.separateBindings.load(std::memory_order_relaxed)!=0;
    out.useUniqueButtonThreshold = snap.uniqueButtonThreshold.load(std::memory_order_relaxed)!=0;
    out.buttonPressThreshold = FromMilli(snap.buttonThresholdM.load(std::memory_order_relaxed));
    out.invert = snap.invert.load(std::memory_order_relaxed) != 0;
    out.curveMode = static_cast<uint8_t>(snap.curveMode.load(std::memory_order_relaxed));
    out.low = FromMilli(snap.lowM.load(std::memory_order_relaxed));
    out.high = FromMilli(snap.highM.load(std::memory_order_relaxed));
    out.antiDeadzone = FromMilli(snap.antiDeadzoneM.load(std::memory_order_relaxed));
    out.outputCap = FromMilli(snap.outputCapM.load(std::memory_order_relaxed));
    out.cp1_x = FromMilli(snap.cp1xM.load(std::memory_order_relaxed));
    out.cp1_y = FromMilli(snap.cp1yM.load(std::memory_order_relaxed));
    out.cp2_x = FromMilli(snap.cp2xM.load(std::memory_order_relaxed));
    out.cp2_y = FromMilli(snap.cp2yM.load(std::memory_order_relaxed));
    out.cp1_w = FromMilli(snap.cp1wM.load(std::memory_order_relaxed));
    out.cp2_w = FromMilli(snap.cp2wM.load(std::memory_order_relaxed));
    return out;
}

static KeyDeadzone Normalize(KeyDeadzone s)
{
    s.buttonPressThreshold=halljoy::buttons::NormalizeThreshold(s.buttonPressThreshold);
    // Normalize curveMode: only 0 or 1 for now
    s.curveMode = (s.curveMode == 0) ? 0 : 1;

    // Start / End constraints
    s.low = std::clamp(s.low, 0.0f, 0.99f);

    // Ensure High > Low (minimal gap)
    if (s.high < s.low + 0.01f) s.high = s.low + 0.01f;
    s.high = std::clamp(s.high, 0.01f, 1.0f);

    // Endpoint Y
    s.antiDeadzone = std::clamp(s.antiDeadzone, 0.0f, 0.99f);
    s.outputCap = std::clamp(s.outputCap, 0.01f, 1.0f);

    // Ensure Output Cap >= Anti-Deadzone
    if (s.outputCap < s.antiDeadzone + 0.01f)
        s.outputCap = s.antiDeadzone + 0.01f;

    // Control Points constraints (0..1 bounding box)
    s.cp1_x = std::clamp(s.cp1_x, 0.0f, 1.0f);
    s.cp1_y = std::clamp(s.cp1_y, 0.0f, 1.0f);

    s.cp2_x = std::clamp(s.cp2_x, 0.0f, 1.0f);
    s.cp2_y = std::clamp(s.cp2_y, 0.0f, 1.0f);

    // NEW: clamp CP weights (0..1)
    s.cp1_w = std::clamp(s.cp1_w, 0.0f, 1.0f);
    s.cp2_w = std::clamp(s.cp2_w, 0.0f, 1.0f);

    // NEW: enforce monotonic-ish order on X to avoid invalid curves coming from INI or other callers.
    // Keep a tiny gap so later inverse-evaluation is stable.
    {
        const float minGap = 0.001f;

        // clamp to [low..high]
        s.cp1_x = std::clamp(s.cp1_x, s.low, s.high);
        s.cp2_x = std::clamp(s.cp2_x, s.low, s.high);

        // ensure cp1_x <= cp2_x
        if (s.cp2_x < s.cp1_x)
            std::swap(s.cp1_x, s.cp2_x);

        // enforce small separation and keep inside end points
        s.cp1_x = std::clamp(s.cp1_x, s.low, s.high - minGap);
        s.cp2_x = std::clamp(s.cp2_x, s.cp1_x + minGap, s.high);
    }

    // We do NOT force cp y into [antiDeadzone..outputCap] (max flexibility).

    return s;
}

void KeySettings_Set(uint16_t hid, const KeyDeadzone& in)
{
    if (!halljoy::keycode::IsSupported(hid)) return;
    KeyDeadzone norm = Normalize(in);

    std::unique_lock lock(g_dataMutex);
    g_data[hid] = norm;
    SnapshotStore(hid, norm);
    BackendCurve_Invalidate();
}

KeyDeadzone KeySettings_Get(uint16_t hid)
{
    KeyDeadzone def;
    return halljoy::keycode::IsSupported(hid) ? SnapshotLoad(hid) : def;
}

bool KeySettings_GetUseUnique(uint16_t hid)
{
    return halljoy::keycode::IsSupported(hid) &&
        g_snapshot[hid].useUnique.load(std::memory_order_acquire) != 0;
}

void KeySettings_SetUseUnique(uint16_t hid, bool on)
{
    auto s = KeySettings_Get(hid);
    s.useUnique = on;
    KeySettings_Set(hid, s);
}

void KeySettings_SetLow(uint16_t hid, float low)
{
    auto s = KeySettings_Get(hid);
    s.low = low;
    KeySettings_Set(hid, s);
}

void KeySettings_SetHigh(uint16_t hid, float high)
{
    auto s = KeySettings_Get(hid);
    s.high = high;
    KeySettings_Set(hid, s);
}

void KeySettings_SetAntiDeadzone(uint16_t hid, float val)
{
    auto s = KeySettings_Get(hid);
    s.antiDeadzone = val;
    KeySettings_Set(hid, s);
}

void KeySettings_SetOutputCap(uint16_t hid, float val)
{
    auto s = KeySettings_Get(hid);
    s.outputCap = val;
    KeySettings_Set(hid, s);
}

void KeySettings_ClearAll()
{
    g_bindingCurves.store(std::make_shared<const BindingCurveTable>(),std::memory_order_release);
    {
        std::unique_lock lock(g_dataMutex);
        for (std::size_t hid = 0; hid < halljoy::keycode::kCount; ++hid)
        {
            g_data[hid] = KeyDeadzone{};
            SnapshotStore(static_cast<uint16_t>(hid), g_data[hid]);
        }
    }
    BackendCurve_Invalidate();
}

static bool NearlyEq(float a, float b, float eps = 1e-4f)
{
    return std::fabs(a - b) <= eps;
}

static bool IsDefaultLike(const KeyDeadzone& a)
{
    KeyDeadzone def; // default struct values

    if (a.useUniqueButtonThreshold != def.useUniqueButtonThreshold || !NearlyEq(a.buttonPressThreshold,def.buttonPressThreshold)) return false;
    if (a.useUnique != def.useUnique || a.separateBindingCurves != def.separateBindingCurves) return false;
    if (a.invert != def.invert) return false;
    if (a.curveMode != def.curveMode) return false;

    if (!NearlyEq(a.low, def.low)) return false;
    if (!NearlyEq(a.high, def.high)) return false;

    if (!NearlyEq(a.antiDeadzone, def.antiDeadzone)) return false;
    if (!NearlyEq(a.outputCap, def.outputCap)) return false;

    if (!NearlyEq(a.cp1_x, def.cp1_x)) return false;
    if (!NearlyEq(a.cp1_y, def.cp1_y)) return false;
    if (!NearlyEq(a.cp2_x, def.cp2_x)) return false;
    if (!NearlyEq(a.cp2_y, def.cp2_y)) return false;

    if (!NearlyEq(a.cp1_w, def.cp1_w)) return false;
    if (!NearlyEq(a.cp2_w, def.cp2_w)) return false;

    return true;
}

void KeySettings_Enumerate(std::vector<std::pair<uint16_t, KeyDeadzone>>& out)
{
    out.clear();

    {
        std::shared_lock lock(g_dataMutex);
        for (std::size_t index = 1; index < halljoy::keycode::kCount; ++index)
        {
            const auto& d = g_data[index];

            // IMPORTANT:
            // - if useUnique=true -> always save
            // - else save only if it deviates from defaults (rare, but safe)
            if (d.useUnique || !IsDefaultLike(d))
                out.emplace_back(static_cast<uint16_t>(index), d);
        }
    }
}

PreparedKeySettings KeySettings_Prepare(const std::vector<std::pair<uint16_t, KeyDeadzone>>& values) {
    PreparedKeySettings result;
    for (const auto& [hid, value] : values) {
        if (halljoy::keycode::IsSupported(hid)) result.values[hid] = Normalize(value);
    }
    return result;
}
void KeySettings_ApplyPrepared(PreparedKeySettings& values) {
    // The caller holds a profile commit lease; no controller reader is active.
    // All allocation occurred in Prepare. Swapping leaves retired data with caller.
    std::unique_lock lock(g_dataMutex);
    g_data = values.values;
    values.retiredBindings=g_bindingCurves.exchange(values.bindings,std::memory_order_acq_rel);
    for (std::size_t hid = 0; hid < halljoy::keycode::kCount; ++hid)
        SnapshotStore(static_cast<uint16_t>(hid), g_data[hid]);
    BackendCurve_Invalidate();
}

uint32_t KeySettings_BindingCurveId(uint16_t hid,unsigned pad,unsigned action) {
    return (uint32_t(hid)*4u+pad)*25u+action;
}
std::shared_ptr<const BindingCurveTable> KeySettings_CaptureBindingCurves() {
    return g_bindingCurves.load(std::memory_order_acquire);
}
bool KeySettings_FindBindingCurve(const BindingCurveTable& table,uint16_t hid,unsigned pad,unsigned action,KeyDeadzone& out) {
    if(!halljoy::keycode::IsSupported(hid) || pad>=4 || action>=25)return false;
    const auto id=KeySettings_BindingCurveId(hid,pad,action);
    auto it=std::lower_bound(table.begin(),table.end(),id,[](const BindingCurveEntry& e,uint32_t key){
        return KeySettings_BindingCurveId(e.hid,e.pad,e.action)<key;
    });
    if(it==table.end() || KeySettings_BindingCurveId(it->hid,it->pad,it->action)!=id)return false;
    out=it->curve;return true;
}
bool KeySettings_GetBindingCurve(uint16_t hid,unsigned pad,unsigned action,KeyDeadzone& out) {
    return KeySettings_FindBindingCurve(*KeySettings_CaptureBindingCurves(),hid,pad,action,out);
}
std::shared_ptr<const BindingCurveTable> KeySettings_PrepareBindingCurves(BindingCurveTable values) {
    for(auto& e:values) {
        e.curve=Normalize(e.curve);
        e.curve.useUnique=false;e.curve.separateBindingCurves=false;
        e.curve.useUniqueButtonThreshold=false;e.curve.buttonPressThreshold=.1f;
    }
    std::sort(values.begin(),values.end(),[](const auto& a,const auto& b){
        return KeySettings_BindingCurveId(a.hid,a.pad,a.action)<KeySettings_BindingCurveId(b.hid,b.pad,b.action);
    });
    return std::make_shared<const BindingCurveTable>(std::move(values));
}
void KeySettings_SetBindingCurve(uint16_t hid,unsigned pad,unsigned action,const KeyDeadzone& curve) {
    if(!halljoy::keycode::IsSupported(hid) || pad>=4 || action>=25)return;
    auto table=*KeySettings_CaptureBindingCurves();
    const auto id=KeySettings_BindingCurveId(hid,pad,action);
    table.erase(std::remove_if(table.begin(),table.end(),[&](const auto& e){
        return KeySettings_BindingCurveId(e.hid,e.pad,e.action)==id;
    }),table.end());
    table.push_back({hid,(uint8_t)pad,(uint8_t)action,curve});
    g_bindingCurves.store(KeySettings_PrepareBindingCurves(std::move(table)),std::memory_order_release);
    BackendCurve_Invalidate();
}
std::shared_ptr<const BindingCurveTable> KeySettings_PrepareCompactedBindingPads(unsigned removedPad) {
    auto table=*KeySettings_CaptureBindingCurves();
    table.erase(std::remove_if(table.begin(),table.end(),[&](const auto& e){return e.pad==removedPad;}),table.end());
    for(auto& e:table)if(e.pad>removedPad)--e.pad;
    return KeySettings_PrepareBindingCurves(std::move(table));
}
void KeySettings_ApplyBindingCurveSnapshot(std::shared_ptr<const BindingCurveTable>& prepared) {
    prepared=g_bindingCurves.exchange(prepared,std::memory_order_acq_rel);BackendCurve_Invalidate();
}
void KeySettings_CompactBindingPads(unsigned removedPad) {
    auto prepared=KeySettings_PrepareCompactedBindingPads(removedPad);KeySettings_ApplyBindingCurveSnapshot(prepared);
}
