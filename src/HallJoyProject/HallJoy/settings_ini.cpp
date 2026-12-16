#if defined(HALLJOY_RUST_MAPPING)
#include "../../HallJoyRust/include/halljoy_settings_pages.h"
#include "../../HallJoyRust/include/halljoy_overlay_palette.h"
#endif
#include "ui_language.h"
// settings_ini.cpp
#include "perf_trace.h"
#include "block_keys_policy.h"
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <string>
#include <cstdint>
#include <vector>
#include <utility>
#include <cmath>
#include <unordered_set>
#include <algorithm>
#include <limits>
#include <condition_variable>
#include <cstdio>
#include <mutex>
#include <optional>
#include <thread>

#include "settings_ini.h"
#include "settings.h"
#include "backend.h"
#include "key_settings.h"
#include "ini_util.h"
#include "ini_write_batch.h"
#include "stability_trace.h"
#include "keyboard_layout.h"
#include "global_profiles.h"
#include "overlay_server.h"
#include "bounded_ini.h"
#include "profile_ini.h"
#include "profile_runtime_gate.h"
#include "keyboard_scan_hid.h"

static float ClampF(float v, float lo, float hi)
{
    if (v < lo) return lo;
    if (v > hi) return hi;
    return v;
}

static bool IniWriteFloat1000(const wchar_t* section, const wchar_t* key, float v, const wchar_t* path)
{
    int iv = (int)lroundf(v * 1000.0f);
    wchar_t buf[32]{};
    swprintf_s(buf, L"%d", iv);
    return halljoy::ini::WriteBatch::Put(section, key, buf, path) != FALSE;
}

static float IniReadFloat1000(const wchar_t* section, const wchar_t* key, float def, const wchar_t* path)
{
    int defI = (int)lroundf(def * 1000.0f);
    std::int32_t iv = defI;
    if (!halljoy::ini::ReadSigned(path, section, key,
            std::numeric_limits<std::int32_t>::min(),
            std::numeric_limits<std::int32_t>::max(), defI, iv))
        iv = defI;
    return (float)iv / 1000.0f;
}

static bool IniWriteU32(const wchar_t* section, const wchar_t* key, UINT v, const wchar_t* path)
{
    wchar_t buf[32]{};
    swprintf_s(buf, L"%u", (unsigned)v);
    return halljoy::ini::WriteBatch::Put(section, key, buf, path) != FALSE;
}

static UINT IniReadU32(const wchar_t* section, const wchar_t* key, UINT def, const wchar_t* path)
{
    std::uint32_t value = def;
    if (!halljoy::ini::ReadUnsigned(path, section, key,
            std::numeric_limits<std::uint32_t>::max(), def, value))
        value = def;
    return static_cast<UINT>(value);
}

static bool IniWriteI32(const wchar_t* section, const wchar_t* key, int v, const wchar_t* path)
{
    wchar_t buf[32]{};
    swprintf_s(buf, L"%d", v);
    return halljoy::ini::WriteBatch::Put(section, key, buf, path) != FALSE;
}

static int IniReadI32(const wchar_t* section, const wchar_t* key, int def, const wchar_t* path)
{
    std::int32_t value = def;
    if (!halljoy::ini::ReadSigned(path, section, key,
            std::numeric_limits<std::int32_t>::min(),
            std::numeric_limits<std::int32_t>::max(), def, value))
        value = def;
    return static_cast<int>(value);
}

#if !defined(HALLJOY_RUST_MAPPING)
static int OverlayClampStrengthPercent(int value)
{
    return std::clamp(value, 0, 100);
}

static int OverlayLegacyStrengthToNormalized(int value, float legacyValueAt50Percent)
{
    if (legacyValueAt50Percent <= 0.0f)
        return OverlayClampStrengthPercent(value);
    return OverlayClampStrengthPercent((int)lroundf((float)value * 50.0f / legacyValueAt50Percent));
}

static int OverlayLegacyRimLightToNormalized(int value)
{
    return OverlayClampStrengthPercent((int)lroundf((float)value * 50.0f / 359.0f));
}

static int OverlayLegacyGlassToMaterialScale(int value)
{
    if (value <= 0)
        return 50;
    return OverlayClampStrengthPercent(50 + (value / 2));
}

#endif

static bool OverlaySettingsIni_SaveToSettingsIni(const wchar_t* path)
{
    bool ok = true;
    ok &= IniWriteI32(L"InputOverlay", L"StrengthScaleVersion", 5, path);
    ok &= halljoy::ini::WriteBatch::Put(L"InputOverlay", L"LayoutPresetName",
        KeyboardLayout_GetOverlayPresetName(), path) != FALSE;
    ok &= IniWriteI32(L"InputOverlay", L"AutoStart", OverlayServer_GetAutoStart() ? 1 : 0, path);
    ok &= IniWriteI32(L"InputOverlay", L"UseRawDepth", OverlayServer_GetUseRawDepth() ? 1 : 0, path);
    ok &= IniWriteU32(L"InputOverlay", L"Port", OverlayServer_GetConfiguredPort(), path);
    ok &= IniWriteU32(L"InputOverlay", L"FillDirection", (UINT)OverlayServer_GetFillDirection(), path);
    ok &= IniWriteU32(L"InputOverlay", L"EffectFlags", OverlayServer_GetEffectFlags(), path);
    ok &= IniWriteU32(L"InputOverlay", L"AccentColor", OverlayServer_GetAccentColor(), path);
    ok &= IniWriteI32(L"InputOverlay", L"RefreshMs", OverlayServer_GetRefreshIntervalMs(), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthSmoothing", OverlayServer_GetEffectStrengthPercent(OverlayEffect_Smoothing), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthGlass", OverlayServer_GetEffectStrengthPercent(OverlayEffect_Glass), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthBloom", OverlayServer_GetEffectStrengthPercent(OverlayEffect_Bloom), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthEdgeSweep", OverlayServer_GetEffectStrengthPercent(OverlayEffect_EdgeSweep), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthMicroScale", OverlayServer_GetEffectStrengthPercent(OverlayEffect_MicroScale), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthLabelContrast", OverlayServer_GetEffectStrengthPercent(OverlayEffect_LabelContrast), path);
    ok &= IniWriteI32(L"InputOverlay", L"StrengthGlassRimLight", OverlayServer_GetEffectStrengthPercent(OverlayEffect_GlassRimLight), path);
    ok &= IniWriteI32(L"InputOverlay", L"LabelFont", OverlayServer_GetLabelFontIndex(), path);
    ok &= IniWriteI32(L"InputOverlay", L"LabelSizePx", OverlayServer_GetLabelSizePx(), path);
    ok &= IniWriteI32(L"InputOverlay", L"LabelShadow", OverlayServer_GetLabelShadowPercent(), path);
    ok &= IniWriteU32(L"InputOverlay", L"LabelColor", OverlayServer_GetLabelColor(), path);
    return ok;
}

static bool ReadSectionKeys(const wchar_t* section, const wchar_t* path, std::vector<std::wstring>& keysOut)
{
    keysOut.clear();
    if (!section || !path) return false;

#if defined(HALLJOY_RUST_MAPPING)
    if (const auto* snapshot=halljoy::ini::ReadSnapshot::For(path)) {
        snapshot->Keys(section,keysOut);
        return true;
    }
#endif
    // GetPrivateProfileSectionW truncates output if buffer is too small.
    // If truncated, return value is typically (cap - 2).
    // We grow the buffer until it fits or we hit a sane limit.
    DWORD cap = 64 * 1024;
    const DWORD CAP_MAX = 4 * 1024 * 1024; // 4 MB safety cap

    std::vector<wchar_t> buf;

    for (;;)
    {
        buf.assign(cap, 0);

        DWORD n = GetPrivateProfileSectionW(section, buf.data(), cap, path);
        if (n == 0)
        {
            // section missing or empty
            return false;
        }

        // If truncated, n will be close to cap-2 (no guaranteed contract, but this is the common behavior).
        // Also ensure double-null termination exists.
        bool likelyTruncated = (n >= cap - 2);

        if (!likelyTruncated)
        {
            // parse normally
            const wchar_t* p = buf.data();
            while (*p)
            {
                const wchar_t* eq = wcschr(p, L'=');
                if (eq && eq > p)
                    keysOut.emplace_back(p, (size_t)(eq - p));

                p += wcslen(p) + 1;
            }
            return true;
        }

        // grow buffer
        if (cap >= CAP_MAX)
        {
            // still truncated at maximum size -> fail fast (better than silently losing settings)
            return false;
        }

        cap = std::min<DWORD>(cap * 2, CAP_MAX);
    }
}

static bool KeySettingsIni_SaveToSettingsIni(const wchar_t* path)
{
    bool ok = true;
    // rewrite the whole section
    ok &= halljoy::ini::WriteBatch::Put(L"BindingCurves",nullptr,nullptr,path)!=FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"KeyDeadzone", nullptr, nullptr, path) != FALSE;

    std::vector<std::pair<uint16_t, KeyDeadzone>> all;
    KeySettings_Enumerate(all);

    for (const auto& kv : all)
    {
        uint16_t hid = kv.first;
        const KeyDeadzone& ks = kv.second;

        wchar_t kUse[64], kInv[64], kMode[64], kButtonUse[64], kButtonThreshold[64];
        wchar_t kLow[64], kHigh[64], kADZ[64], kCap[64];
        wchar_t kC1X[64], kC1Y[64], kC2X[64], kC2Y[64];
        wchar_t kC1W[64], kC2W[64];

        swprintf_s(kUse, L"%u_Use", (unsigned)hid);
        swprintf_s(kButtonUse,L"%u_ButtonUse",(unsigned)hid);
        swprintf_s(kButtonThreshold,L"%u_ButtonThreshold",(unsigned)hid);
        swprintf_s(kInv, L"%u_Inv", (unsigned)hid);
        swprintf_s(kMode, L"%u_Mode", (unsigned)hid);

        swprintf_s(kLow, L"%u_L", (unsigned)hid);
        swprintf_s(kHigh, L"%u_H", (unsigned)hid);
        swprintf_s(kADZ, L"%u_ADZ", (unsigned)hid);
        swprintf_s(kCap, L"%u_Cap", (unsigned)hid);

        swprintf_s(kC1X, L"%u_C1X", (unsigned)hid);
        swprintf_s(kC1Y, L"%u_C1Y", (unsigned)hid);
        swprintf_s(kC2X, L"%u_C2X", (unsigned)hid);
        swprintf_s(kC2Y, L"%u_C2Y", (unsigned)hid);

        swprintf_s(kC1W, L"%u_C1W", (unsigned)hid);
        swprintf_s(kC2W, L"%u_C2W", (unsigned)hid);

        ok &= IniWriteI32(L"KeyDeadzone", kUse, ks.useUnique ? 1 : 0, path);
        const auto splitKey=std::to_wstring(hid)+L"_SeparateBindings";
        ok &= IniWriteI32(L"KeyDeadzone",splitKey.c_str(),ks.separateBindingCurves?1:0,path);
        ok &= IniWriteI32(L"KeyDeadzone",kButtonUse,ks.useUniqueButtonThreshold?1:0,path);
        ok &= IniWriteI32(L"KeyDeadzone",kButtonThreshold,static_cast<int>(lroundf(ks.buttonPressThreshold*1000.0f)),path);

        if (ks.invert) ok &= IniWriteI32(L"KeyDeadzone", kInv, 1, path);
        if (ks.curveMode != 0) ok &= IniWriteI32(L"KeyDeadzone", kMode, (int)ks.curveMode, path);

        ok &= IniWriteI32(L"KeyDeadzone", kLow, (int)lroundf(ks.low * 1000.0f), path);
        ok &= IniWriteI32(L"KeyDeadzone", kHigh, (int)lroundf(ks.high * 1000.0f), path);

        if (ks.antiDeadzone > 0.001f)
            ok &= IniWriteI32(L"KeyDeadzone", kADZ, (int)lroundf(ks.antiDeadzone * 1000.0f), path);

        if (ks.outputCap < 0.999f)
            ok &= IniWriteI32(L"KeyDeadzone", kCap, (int)lroundf(ks.outputCap * 1000.0f), path);

        ok &= IniWriteI32(L"KeyDeadzone", kC1X, (int)lroundf(ks.cp1_x * 1000.0f), path);
        ok &= IniWriteI32(L"KeyDeadzone", kC1Y, (int)lroundf(ks.cp1_y * 1000.0f), path);
        ok &= IniWriteI32(L"KeyDeadzone", kC2X, (int)lroundf(ks.cp2_x * 1000.0f), path);
        ok &= IniWriteI32(L"KeyDeadzone", kC2Y, (int)lroundf(ks.cp2_y * 1000.0f), path);

        float w1 = ClampF(ks.cp1_w, 0.0f, 1.0f);
        float w2 = ClampF(ks.cp2_w, 0.0f, 1.0f);
        ok &= IniWriteI32(L"KeyDeadzone", kC1W, (int)lroundf(w1 * 1000.0f), path);
        ok &= IniWriteI32(L"KeyDeadzone", kC2W, (int)lroundf(w2 * 1000.0f), path);
    }
    const auto bindingCurves=KeySettings_CaptureBindingCurves();
    for(const auto& entry:*bindingCurves) {
        const auto& c=entry.curve;
        const auto name=std::to_wstring(entry.hid)+L"_"+std::to_wstring(entry.pad)+L"_"+std::to_wstring(entry.action);
        std::wstring text=std::to_wstring(c.invert?1:0)+L","+std::to_wstring(c.curveMode);
        for(float v:{c.low,c.high,c.antiDeadzone,c.outputCap,c.cp1_x,c.cp1_y,c.cp2_x,c.cp2_y,c.cp1_w,c.cp2_w})
            text+=L","+std::to_wstring((int)std::lround(v*1000.f));
        ok &= halljoy::ini::WriteBatch::Put(L"BindingCurves",name.c_str(),text.c_str(),path)!=FALSE;
    }
    return ok;
}

static bool BindingCurvesIni_Prepare(const wchar_t* path,PreparedKeySettings& prepared) {
    std::vector<std::wstring> keys;
    if(!ReadSectionKeys(L"BindingCurves",path,keys)) {
        wchar_t probe[4]{};return GetPrivateProfileSectionW(L"BindingCurves",probe,4,path)==0;
    }
    BindingCurveTable curves;
    std::unordered_set<uint32_t> identities;
    auto tokens=[](const std::wstring& text,wchar_t delimiter,unsigned count,std::vector<uint32_t>& out) {
        size_t begin=0;out.clear();
        for(unsigned i=0;i<count;++i) {
            auto end=text.find(delimiter,begin);uint32_t v=0;
            if((i+1==count)!=(end==std::wstring::npos))return false;
            auto part=text.substr(begin,end==std::wstring::npos?end:end-begin);
            if(!halljoy::ini::Unsigned(part,65535,v))return false;
            out.push_back(v);begin=end+1;
        }
        return true;
    };
    for(const auto& key:keys) {
        std::vector<uint32_t> id,v;std::wstring text;
        if(!tokens(key,L'_',3,id) || !halljoy::keycode::IsSupported((uint16_t)id[0]) || id[1]>=4 || id[2]>=25 ||
            !identities.insert(KeySettings_BindingCurveId((uint16_t)id[0],id[1],id[2])).second ||
            !halljoy::ini::Read(path,L"BindingCurves",key.c_str(),text) || !tokens(text,L',',12,v))return false;
        if(v[0]>1 || v[1]>1)return false;
        for(unsigned i=2;i<v.size();++i)if(v[i]>1000)return false;
        KeyDeadzone c{};c.invert=v[0]!=0;c.curveMode=(uint8_t)v[1];
        c.low=v[2]/1000.f;c.high=v[3]/1000.f;c.antiDeadzone=v[4]/1000.f;c.outputCap=v[5]/1000.f;
        c.cp1_x=v[6]/1000.f;c.cp1_y=v[7]/1000.f;c.cp2_x=v[8]/1000.f;c.cp2_y=v[9]/1000.f;
        c.cp1_w=v[10]/1000.f;c.cp2_w=v[11]/1000.f;
        curves.push_back({(uint16_t)id[0],(uint8_t)id[1],(uint8_t)id[2],c});
    }
    prepared.bindings=KeySettings_PrepareBindingCurves(std::move(curves));return true;
}

static bool KeySettingsIni_Prepare(const wchar_t* path, PreparedKeySettings& prepared)
{
    std::vector<std::pair<uint16_t, KeyDeadzone>> values;

    std::vector<std::wstring> keys;
    if (!ReadSectionKeys(L"KeyDeadzone", path, keys)) {
        wchar_t probe[4]{};
        if (GetPrivateProfileSectionW(L"KeyDeadzone", probe, 4, path) != 0) return false;
        prepared = KeySettings_Prepare(values);
        return BindingCurvesIni_Prepare(path,prepared);
    }

    std::unordered_set<uint16_t> hids;
    hids.reserve(keys.size());

    for (const auto& k : keys)
    {
        size_t us = k.find(L'_');
        std::wstring prefix = (us == std::wstring::npos) ? k : k.substr(0, us);
        std::uint32_t hidI = 0, value = 0;
        std::wstring numeric;
        if (us == std::wstring::npos || !halljoy::ini::Unsigned(prefix, 65535, hidI) || !hidI ||
            !halljoy::ini::Read(path, L"KeyDeadzone", k.c_str(), numeric) ||
            !halljoy::ini::Unsigned(numeric, INT_MAX, value)) return false;
        hids.insert(static_cast<uint16_t>(hidI));
    }

    for (uint16_t hid : hids)
    {
        wchar_t kUse[64], kInv[64], kMode[64], kButtonUse[64], kButtonThreshold[64];
        wchar_t kLow[64], kHigh[64], kADZ[64], kCap[64];
        wchar_t kC1X[64], kC1Y[64], kC2X[64], kC2Y[64];
        wchar_t kC1W[64], kC2W[64];

        swprintf_s(kUse, L"%u_Use", (unsigned)hid);
        swprintf_s(kButtonUse,L"%u_ButtonUse",(unsigned)hid);
        swprintf_s(kButtonThreshold,L"%u_ButtonThreshold",(unsigned)hid);
        swprintf_s(kInv, L"%u_Inv", (unsigned)hid);
        swprintf_s(kMode, L"%u_Mode", (unsigned)hid);

        swprintf_s(kLow, L"%u_L", (unsigned)hid);
        swprintf_s(kHigh, L"%u_H", (unsigned)hid);
        swprintf_s(kADZ, L"%u_ADZ", (unsigned)hid);
        swprintf_s(kCap, L"%u_Cap", (unsigned)hid);

        swprintf_s(kC1X, L"%u_C1X", (unsigned)hid);
        swprintf_s(kC1Y, L"%u_C1Y", (unsigned)hid);
        swprintf_s(kC2X, L"%u_C2X", (unsigned)hid);
        swprintf_s(kC2Y, L"%u_C2Y", (unsigned)hid);

        swprintf_s(kC1W, L"%u_C1W", (unsigned)hid);
        swprintf_s(kC2W, L"%u_C2W", (unsigned)hid);

        int use = IniReadI32(L"KeyDeadzone", kUse, 0, path);
        int inv = IniReadI32(L"KeyDeadzone", kInv, 0, path);
        int mode = IniReadI32(L"KeyDeadzone", kMode, 0, path);

        int lowM = IniReadI32(L"KeyDeadzone", kLow, 80, path);
        int higM = IniReadI32(L"KeyDeadzone", kHigh, 900, path);

        int adzM = IniReadI32(L"KeyDeadzone", kADZ, 0, path);
        int capM = IniReadI32(L"KeyDeadzone", kCap, 1000, path);

        int c1x = IniReadI32(L"KeyDeadzone", kC1X, 380, path);
        int c1y = IniReadI32(L"KeyDeadzone", kC1Y, 330, path);
        int c2x = IniReadI32(L"KeyDeadzone", kC2X, 680, path);
        int c2y = IniReadI32(L"KeyDeadzone", kC2Y, 660, path);

        int c1w = IniReadI32(L"KeyDeadzone", kC1W, 1000, path);
        int c2w = IniReadI32(L"KeyDeadzone", kC2W, 1000, path);

        KeyDeadzone ks;
        ks.useUnique = (use != 0);
        const auto splitKey=std::to_wstring(hid)+L"_SeparateBindings";
        ks.separateBindingCurves=IniReadI32(L"KeyDeadzone",splitKey.c_str(),0,path)!=0;
        ks.useUniqueButtonThreshold=IniReadI32(L"KeyDeadzone",kButtonUse,0,path)!=0;
        ks.buttonPressThreshold=IniReadFloat1000(L"KeyDeadzone",kButtonThreshold,0.10f,path);
        ks.invert = (inv != 0);
        ks.curveMode = (uint8_t)((mode == 0) ? 0 : 1);

        ks.low = (float)lowM / 1000.0f;
        ks.high = (float)higM / 1000.0f;
        ks.antiDeadzone = (float)adzM / 1000.0f;
        ks.outputCap = (float)capM / 1000.0f;

        ks.cp1_x = (float)c1x / 1000.0f;
        ks.cp1_y = (float)c1y / 1000.0f;
        ks.cp2_x = (float)c2x / 1000.0f;
        ks.cp2_y = (float)c2y / 1000.0f;

        ks.cp1_w = ClampF((float)c1w / 1000.0f, 0.0f, 1.0f);
        ks.cp2_w = ClampF((float)c2w / 1000.0f, 0.0f, 1.0f);

        values.emplace_back(hid, ks);
    }
    prepared = KeySettings_Prepare(values);
    return BindingCurvesIni_Prepare(path,prepared);
}

static bool ValidateProfileNumbers(const wchar_t* path, bool complete)
{
    const auto validate = [&](const wchar_t* section, std::initializer_list<const wchar_t*> names) {
        for (const auto* name : names) {
            std::wstring text;
            if (!halljoy::ini::Read(path, section, name, text)) return false;
            if (text.empty()) { if (complete) return false; else continue; }
            std::uint32_t value = 0;
            if (!halljoy::ini::Unsigned(text, INT_MAX, value)) return false;
        }
        return true;
    };
    // Added after the original profile schema: missing means legacy10%.
    std::wstring buttonThresholdText;std::uint32_t buttonThresholdNumber=0;
    if (!halljoy::ini::Read(path,L"Input",L"ButtonPressThreshold",buttonThresholdText) ||
        (!buttonThresholdText.empty() && !halljoy::ini::Unsigned(buttonThresholdText,INT_MAX,buttonThresholdNumber)))return false;
    const auto optionalMouseNumber = [&](const wchar_t* name, unsigned maximum, const wchar_t* section = L"Main") {
        std::wstring text;
        std::uint32_t number = 0;
        return halljoy::ini::Read(path, section, name, text) &&
            (text.empty() || halljoy::ini::Unsigned(text, maximum, number));
    };
    if (!optionalMouseNumber(L"MouseSpeedSmoothingMs", kMouseSpeedMaxSmoothingMs) ||
        !optionalMouseNumber(L"MouseSpeedReturnMs", kMouseSpeedMaxReturnMs) ||
        !optionalMouseNumber(L"MouseStickHold", 1) ||
        !optionalMouseNumber(L"BlockBoundMouseButtons", 1, L"Input") ||
        !optionalMouseNumber(L"MouseCurveStartX", kMouseCurveScale - 1) ||
        !optionalMouseNumber(L"MouseCurveStartY", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveFirstX", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveFirstY", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveSecondX", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveSecondY", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveEndX", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveEndY", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveFirstWeight", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveSecondWeight", kMouseCurveScale) ||
        !optionalMouseNumber(L"MouseCurveLinear", 1)) return false;
    return validate(L"Main", {L"VirtualGamepads",
        L"VirtualGamepadsEnabled", L"SparkPollMode", L"SparkRowLimit",
        L"MouseToStickEnabled", L"MouseToStickTarget", L"MouseToStickSensitivity"}) &&
        validate(L"Input", {L"DeadzoneLow", L"DeadzoneHigh", L"AntiDeadzone", L"OutputCap",
        L"Cp1X", L"Cp1Y", L"Cp2X", L"Cp2Y", L"Cp1W", L"Cp2W", L"CurveMode",
        L"Invert", L"SnappyJoystick", L"LastKeyPriority", L"LastKeyPrioritySensitivity",
        L"BlockBoundKeys", L"BlockMouseInput"});
}

static bool SettingsIni_Load_Core(const wchar_t* path, bool loadWindow, bool loadLayout, bool loadActiveProfileKey,
    std::function<void()>* preparedApply = nullptr)
{
    if (!path) return false;

    halljoy::ini::ReadFile inputFile(path);
    if (!inputFile) return false;
    halljoy::ini::ReadSnapshot snapshot(path);
#if defined(HALLJOY_RUST_MAPPING)
    if(!snapshot.Load(inputFile))return false;
#endif
    std::wstring schema, kind, bundle;
    if (!halljoy::ini::Read(path, L"HallJoyPersistence", L"SchemaVersion", schema) ||
        !halljoy::ini::Read(path, L"HallJoyPersistence", L"Kind", kind) ||
        !halljoy::ini::Read(path, L"HallJoyProfile", L"BundleVersion", bundle)) return false;
    if ((!schema.empty() || !kind.empty()) &&
        (schema != L"1" || (kind != L"Settings" && kind != L"ProfileSettings"))) return false;
    if (!bundle.empty() && (bundle != L"1" || schema != L"1")) return false;
    std::wstring pollingProof, deadzoneProof;
    if (!halljoy::ini::Read(path, L"Main", L"PollingMs", pollingProof) ||
        !halljoy::ini::Read(path, L"Input", L"DeadzoneLow", deadzoneProof) ||
        (pollingProof.empty() && deadzoneProof.empty())) return false;
    PreparedKeySettings preparedKeys;
    if (!ValidateProfileNumbers(path, !bundle.empty()) || !KeySettingsIni_Prepare(path, preparedKeys)) return false;

    const bool profileOnly = (!loadWindow && !loadLayout && !loadActiveProfileKey);
    // Optional application preference, never part of a gameplay profile schema.
    std::uint32_t diagnosticLogging = 0, blockAllowAltTab = 1, blockHotkey = 0;
    std::uint32_t midiAllowAltTab = 1, midiBlockHotkey = 0, mouseBlockShortcut = 0, mouseKeepLeftButton = 1;
    if (!profileOnly) {
        std::wstring text;
        if (!halljoy::ini::Read(path, L"Main", L"DiagnosticLogging", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 1, diagnosticLogging))) return false;
        if (!halljoy::ini::Read(path, L"Main", L"BlockKeysAllowAltTab", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 1, blockAllowAltTab))) return false;
        midiAllowAltTab = blockAllowAltTab;
        if (!halljoy::ini::Read(path, L"Window", L"MidiBlockKeysAllowAltTab", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 1, midiAllowAltTab))) return false;
        if (!halljoy::ini::Read(path, L"Window", L"MidiBlockKeysShortcut", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 4095, midiBlockHotkey)) ||
            !halljoy::shortcuts::Valid(midiBlockHotkey)) return false;
        if (!halljoy::ini::Read(path, L"Window", L"MouseKeepLeftButton", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 1, mouseKeepLeftButton))) return false;
        if (!halljoy::ini::Read(path, L"Window", L"MouseBlockShortcut", text) ||
            (!text.empty() && !halljoy::ini::Unsigned(text, 4095, mouseBlockShortcut)) ||
            !halljoy::shortcuts::Valid(mouseBlockShortcut)) return false;
        // Current format: HID key + modifiers. The legacy virtual-key chord is
        // converted once so an existing shortcut keeps working after update.
        if (!halljoy::ini::Read(path, L"Main", L"BlockKeysShortcut", text)) return false;
        if (!text.empty()) {
            if (!halljoy::ini::Unsigned(text, 4095, blockHotkey) ||
                !halljoy::shortcuts::Valid(blockHotkey)) return false;
        } else {
            std::uint32_t legacy = 0;
            if (!halljoy::ini::Read(path, L"Main", L"BlockKeysHotkey", text) ||
                (!text.empty() && !halljoy::ini::Unsigned(text, 4095, legacy)) ||
                !halljoy::block_keys::ValidShortcut(legacy)) return false;
            blockHotkey = ShortcutFromLegacyVkChord(legacy);
        }
    }

    // For profile loading, never inherit current runtime values for missing keys.
    // Profile must be self-contained; missing values fall back to stable defaults.
    float lowDef = profileOnly ? 0.08f : Settings_GetInputDeadzoneLow();
    float highDef = profileOnly ? 0.90f : Settings_GetInputDeadzoneHigh();
    float adzDef = profileOnly ? 0.0f : Settings_GetInputAntiDeadzone();
    float capDef = profileOnly ? 1.0f : Settings_GetInputOutputCap();
    float c1xDef = profileOnly ? 0.38f : Settings_GetInputBezierCp1X();
    float c1yDef = profileOnly ? 0.33f : Settings_GetInputBezierCp1Y();
    float c2xDef = profileOnly ? 0.68f : Settings_GetInputBezierCp2X();
    float c2yDef = profileOnly ? 0.66f : Settings_GetInputBezierCp2Y();
    float c1wDef = profileOnly ? 1.0f : Settings_GetInputBezierCp1W();
    float c2wDef = profileOnly ? 1.0f : Settings_GetInputBezierCp2W();
    UINT curveModeDef = profileOnly ? 1u : Settings_GetInputCurveMode();
    int invertDef = profileOnly ? 0 : (Settings_GetInputInvert() ? 1 : 0);
    int snappyDef = profileOnly ? 0 : (Settings_GetSnappyJoystick() ? 1 : 0);
    int lkpDef = profileOnly ? 0 : (Settings_GetLastKeyPriority() ? 1 : 0);
    float lkpSensDef = profileOnly ? 0.12f : Settings_GetLastKeyPrioritySensitivity();
    int blockDef = profileOnly ? 0 : (Settings_GetBlockBoundKeys() ? 1 : 0);
    int padsDef = profileOnly ? 1 : Settings_GetVirtualGamepadCount();
    int padsEnabledDef = profileOnly ? 1 : (Settings_GetVirtualGamepadsEnabled() ? 1 : 0);
    UINT sparkPollModeDef = profileOnly ? 0u : Settings_GetSparkPollMode();
    UINT sparkRowLimitDef = profileOnly ? 0u : Settings_GetSparkRowLimit();
    int mouseToStickEnabledDef = profileOnly ? 0 : (Settings_GetMouseToStickEnabled() ? 1 : 0);
    int mouseToStickTargetDef = profileOnly ? 1 : Settings_GetMouseToStickTarget();
    float mouseToStickSensDef = profileOnly ? 1.0f : Settings_GetMouseToStickSensitivity();
    int overlayAutoStartDef = OverlayServer_GetAutoStart() ? 1 : 0;
    int overlayUseRawDepthDef = OverlayServer_GetUseRawDepth() ? 1 : 0;
    UINT overlayPortDef = OverlayServer_GetConfiguredPort();
    UINT overlayFillDirectionDef = (UINT)OverlayServer_GetFillDirection();
    UINT overlayEffectsDef = OverlayServer_GetEffectFlags();
    UINT overlayAccentDef = OverlayServer_GetAccentColor();
    int overlayRefreshDef = OverlayServer_GetRefreshIntervalMs();
    int overlaySmoothDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_Smoothing);
    int overlayGlassDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_Glass);
    int overlayBloomDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_Bloom);
    int overlayEdgeDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_EdgeSweep);
    int overlayScaleDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_MicroScale);
    int overlayLabelDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_LabelContrast);
    int overlayRimLightDef = OverlayServer_GetEffectStrengthPercent(OverlayEffect_GlassRimLight);
    int overlayLabelFontDef = OverlayServer_GetLabelFontIndex();
    int overlayLabelSizeDef = OverlayServer_GetLabelSizePx();
    int overlayLabelShadowDef = OverlayServer_GetLabelShadowPercent();
    UINT overlayLabelColorDef = OverlayServer_GetLabelColor();

    float low = IniReadFloat1000(L"Input", L"DeadzoneLow", lowDef, path);
    float high = IniReadFloat1000(L"Input", L"DeadzoneHigh", highDef, path);

    float adz = IniReadFloat1000(L"Input", L"AntiDeadzone", adzDef, path);
    float cap = IniReadFloat1000(L"Input", L"OutputCap", capDef, path);

    float c1x = IniReadFloat1000(L"Input", L"Cp1X", c1xDef, path);
    float c1y = IniReadFloat1000(L"Input", L"Cp1Y", c1yDef, path);
    float c2x = IniReadFloat1000(L"Input", L"Cp2X", c2xDef, path);
    float c2y = IniReadFloat1000(L"Input", L"Cp2Y", c2yDef, path);

    float c1w = IniReadFloat1000(L"Input", L"Cp1W", c1wDef, path);
    float c2w = IniReadFloat1000(L"Input", L"Cp2W", c2wDef, path);

    const float buttonPressThreshold=IniReadFloat1000(L"Input",L"ButtonPressThreshold",0.10f,path);
    UINT curveMode = IniReadU32(L"Input", L"CurveMode", curveModeDef, path);
    int invert = IniReadI32(L"Input", L"Invert", invertDef, path);
    int snappy = IniReadI32(L"Input", L"SnappyJoystick", snappyDef, path);
    int lastKeyPriority = IniReadI32(L"Input", L"LastKeyPriority", lkpDef, path);
    float lastKeyPrioritySensitivity = IniReadFloat1000(
        L"Input", L"LastKeyPrioritySensitivity",
        lkpSensDef, path);
    int blockBoundKeys = IniReadI32(L"Input", L"BlockBoundKeys", blockDef, path);
    const bool blockBoundMouse = IniReadI32(L"Input", L"BlockBoundMouseButtons", 0, path) != 0;
    const bool mouseStickHold = IniReadI32(L"Main", L"MouseStickHold", 0, path) != 0;

    int vpadCount = IniReadI32(L"Main", L"VirtualGamepads", padsDef, path);
    int vpadEnabled = IniReadI32(L"Main", L"VirtualGamepadsEnabled", padsEnabledDef, path);
    UINT sparkPollMode = IniReadU32(L"Main", L"SparkPollMode", sparkPollModeDef, path);
    UINT sparkRowLimit = IniReadU32(L"Main", L"SparkRowLimit", sparkRowLimitDef, path);
    int mouseToStickEnabled = IniReadI32(L"Main", L"MouseToStickEnabled", mouseToStickEnabledDef, path);
    int mouseToStickTarget = IniReadI32(L"Main", L"MouseToStickTarget", mouseToStickTargetDef, path);
    float mouseToStickSensitivity = IniReadFloat1000(L"Main", L"MouseToStickSensitivity", mouseToStickSensDef, path);
    const int mouseSpeedSmoothingMs = IniReadI32(L"Main", L"MouseSpeedSmoothingMs", 0, path);
    const int mouseSpeedReturnMs = IniReadI32(L"Main", L"MouseSpeedReturnMs", 0, path);
    const int mouseCurveMode = IniReadI32(L"Main", L"MouseCurveLinear", -1, path);
    MouseSpeedCurve mouseCurve{
        IniReadI32(L"Main", L"MouseCurveStartX", 0, path),
        IniReadI32(L"Main", L"MouseCurveStartY", 0, path),
        IniReadI32(L"Main", L"MouseCurveFirstX", HallJoyMouseCurveFirst, path),
        IniReadI32(L"Main", L"MouseCurveFirstY", HallJoyMouseCurveFirst, path),
        IniReadI32(L"Main", L"MouseCurveSecondX", HallJoyMouseCurveSecond, path),
        IniReadI32(L"Main", L"MouseCurveSecondY", HallJoyMouseCurveSecond, path),
        IniReadI32(L"Main", L"MouseCurveEndX", kMouseCurveScale, path),
        IniReadI32(L"Main", L"MouseCurveEndY", kMouseCurveScale, path),
        IniReadI32(L"Main", L"MouseCurveFirstWeight", kMouseCurveScale, path),
        IniReadI32(L"Main", L"MouseCurveSecondWeight", kMouseCurveScale, path),
        mouseCurveMode != 0,
    };
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_mouse_restore_curve_v1(mouseCurve, mouseCurveMode);
#else
    if (mouseCurveMode < 0)
    {
        // Older mouse profiles stored middle points relative to their start.
        const auto absolute = [](int start, int relative) {
            start = std::clamp(start, 0, kMouseCurveScale);
            return start + MulDiv(std::clamp(relative, 0, kMouseCurveScale), kMouseCurveScale - start, kMouseCurveScale);
        };
        mouseCurve.firstX = absolute(mouseCurve.startX, mouseCurve.firstX);
        mouseCurve.firstY = absolute(mouseCurve.startY, mouseCurve.firstY);
        mouseCurve.secondX = absolute(mouseCurve.startX, mouseCurve.secondX);
        mouseCurve.secondY = absolute(mouseCurve.startY, mouseCurve.secondY);
    }
#endif
    int overlayAutoStart = overlayAutoStartDef;
    int overlayUseRawDepth = overlayUseRawDepthDef;
    UINT overlayPort = overlayPortDef;
    UINT overlayFillDirection = overlayFillDirectionDef;
    UINT overlayEffects = overlayEffectsDef;
    UINT overlayAccent = overlayAccentDef;
    int overlayRefresh = overlayRefreshDef;
    int overlaySmooth = overlaySmoothDef;
    int overlayGlass = overlayGlassDef;
    int overlayBloom = overlayBloomDef;
    int overlayEdge = overlayEdgeDef;
    int overlayScale = overlayScaleDef;
    int overlayLabel = overlayLabelDef;
    int overlayRimLight = overlayRimLightDef;
    int overlayLabelFont = overlayLabelFontDef;
    int overlayLabelSize = overlayLabelSizeDef;
    int overlayLabelShadow = overlayLabelShadowDef;
    UINT overlayLabelColor = overlayLabelColorDef;
    if (!profileOnly)
    {
        int overlayStrengthScaleVersion = IniReadI32(L"InputOverlay", L"StrengthScaleVersion", 0, path);
        overlayAutoStart = IniReadI32(L"InputOverlay", L"AutoStart", overlayAutoStartDef, path);
        overlayUseRawDepth = IniReadI32(L"InputOverlay", L"UseRawDepth", overlayUseRawDepthDef, path);
        overlayPort = IniReadU32(L"InputOverlay", L"Port", overlayPortDef, path);
        overlayFillDirection = IniReadU32(L"InputOverlay", L"FillDirection", overlayFillDirectionDef, path);
        overlayEffects = IniReadU32(L"InputOverlay", L"EffectFlags", overlayEffectsDef, path);
        overlayAccent = IniReadU32(L"InputOverlay", L"AccentColor", overlayAccentDef, path);
        overlayRefresh = IniReadI32(L"InputOverlay", L"RefreshMs", overlayRefreshDef, path);
        overlaySmooth = IniReadI32(L"InputOverlay", L"StrengthSmoothing", overlaySmoothDef, path);
        overlayGlass = IniReadI32(L"InputOverlay", L"StrengthGlass", overlayGlassDef, path);
        overlayBloom = IniReadI32(L"InputOverlay", L"StrengthBloom", overlayBloomDef, path);
        overlayEdge = IniReadI32(L"InputOverlay", L"StrengthEdgeSweep", overlayEdgeDef, path);
        overlayScale = IniReadI32(L"InputOverlay", L"StrengthMicroScale", overlayScaleDef, path);
        overlayLabel = IniReadI32(L"InputOverlay", L"StrengthLabelContrast", overlayLabelDef, path);
        overlayRimLight = IniReadI32(L"InputOverlay", L"StrengthGlassRimLight", overlayRimLightDef, path);
        overlayLabelFont = IniReadI32(L"InputOverlay", L"LabelFont", overlayLabelFontDef, path);
        overlayLabelSize = IniReadI32(L"InputOverlay", L"LabelSizePx", overlayLabelSizeDef, path);
        overlayLabelShadow = IniReadI32(L"InputOverlay", L"LabelShadow", overlayLabelShadowDef, path);
        overlayLabelColor = IniReadU32(L"InputOverlay", L"LabelColor", overlayLabelColorDef, path);
#if defined(HALLJOY_RUST_MAPPING)
        // An INI that predates Input Overlay has no legacy values to convert.
        if (overlayStrengthScaleVersion < 5) {
            const wchar_t* markers[] = {L"Port", L"EffectFlags", L"StrengthSmoothing", L"StrengthGlass",
                L"StrengthBloom", L"StrengthEdgeSweep", L"StrengthMicroScale", L"StrengthLabelContrast",
                L"StrengthGlassRimLight"};
            bool present = false;
            for (const auto* key : markers) {
                wchar_t probe[3]{};
                if (GetPrivateProfileStringW(L"InputOverlay", key, L"", probe, 3, path)) {
                    present = true;
                    break;
                }
            }
            if (!present) overlayStrengthScaleVersion = 5;
        }
        int32_t values[] = {overlaySmooth, overlayGlass, overlayBloom, overlayEdge,
            overlayScale, overlayLabel, overlayRimLight};
        overlayEffects = halljoy_overlay_strengths_v1(overlayStrengthScaleVersion, overlayEffects,
            overlayRimLightDef, values);
        overlaySmooth = values[0]; overlayGlass = values[1]; overlayBloom = values[2];
        overlayEdge = values[3]; overlayScale = values[4]; overlayLabel = values[5];
        overlayRimLight = values[6];
#else
        if (overlayStrengthScaleVersion < 2)
        {
            overlayGlass = OverlayClampStrengthPercent(overlayGlass);
            overlayBloom = OverlayLegacyStrengthToNormalized(overlayBloom, 204.0f);
            overlayEdge = OverlayLegacyStrengthToNormalized(overlayEdge, 33.0f);
            overlayScale = OverlayLegacyStrengthToNormalized(overlayScale, 269.0f);
            overlayLabel = OverlayClampStrengthPercent(overlayLabel);
            overlayRimLight = overlayRimLightDef;
        }
        if (overlayStrengthScaleVersion < 3)
        {
            overlayEffects |= OverlayEffect_GlassRimLight;
            overlayRimLight = overlayRimLightDef;
        }
        if (overlayStrengthScaleVersion == 3)
        {
            overlayRimLight = OverlayLegacyRimLightToNormalized(overlayRimLight);
        }
        if (overlayStrengthScaleVersion < 5)
        {
            overlayGlass = OverlayLegacyGlassToMaterialScale(overlayGlass);
        }
#endif
    }
    int winW = Settings_GetMainWindowWidthPx();
    int winH = Settings_GetMainWindowHeightPx();
    int winX = std::numeric_limits<int>::min();
    int winY = std::numeric_limits<int>::min();
    int winVersion = 0, winDpi = 0, winMaximized = 0;
    bool minimizeToTray = false, closeToTray = false;
    int k4OnboardPreference = -1;
    auto language = halljoy::ui_language::Language::English;
    unsigned pauseShortcuts[3]{};
    bool pauseSeparate = false;
    if (loadWindow)
    {
        wchar_t languageCode[32]{};
        GetPrivateProfileStringW(L"Window", L"Language", L"en", languageCode, _countof(languageCode), path);
        language = halljoy::ui_language::Parse(languageCode);
        k4OnboardPreference = IniReadI32(L"Window", L"K4OnboardMode", -1, path);
        winW = IniReadI32(L"Window", L"Width", Settings_GetMainWindowWidthPx(), path);
        winH = IniReadI32(L"Window", L"Height", Settings_GetMainWindowHeightPx(), path);
        winX = IniReadI32(L"Window", L"PosX", std::numeric_limits<int>::min(), path);
        winY = IniReadI32(L"Window", L"PosY", std::numeric_limits<int>::min(), path);
        winVersion = IniReadI32(L"Window", L"PlacementVersion", 0, path);
        winDpi = IniReadI32(L"Window", L"Dpi", 0, path);
        winMaximized = IniReadI32(L"Window", L"Maximized", 0, path);
        // Current format: one packed shortcut per slot. The legacy value held
        // three single keys (8 bits each) plus the separate-mode flag (bit 24).
        static const wchar_t* const kPauseKeys[3] = {L"PauseShortcutToggle", L"PauseShortcutPause", L"PauseShortcutResume"};
#if defined(HALLJOY_RUST_MAPPING)
        const int slots[3] = { IniReadI32(L"Window", kPauseKeys[0], -1, path),
            IniReadI32(L"Window", kPauseKeys[1], 0, path), IniReadI32(L"Window", kPauseKeys[2], 0, path) };
        const auto pause = halljoy_pause_settings_v1(slots, IniReadI32(L"Window", L"PauseSeparate", 0, path),
            static_cast<unsigned>(IniReadI32(L"Window", L"PauseHotkeys", 0, path)));
        for (int i = 0; i < 3; ++i) pauseShortcuts[i] = pause.keys[i];
        pauseSeparate = pause.split != 0;
#else
        if (IniReadI32(L"Window", kPauseKeys[0], -1, path) >= 0) {
            for (unsigned i = 0; i < 3; ++i) {
                const int value = IniReadI32(L"Window", kPauseKeys[i], 0, path);
                pauseShortcuts[i] = value > 0 && halljoy::shortcuts::Valid(static_cast<unsigned>(value))
                    ? static_cast<unsigned>(value) : 0u;
            }
            pauseSeparate = IniReadI32(L"Window", L"PauseSeparate", 0, path) == 1;
        } else {
            const unsigned legacy = static_cast<unsigned>(IniReadI32(L"Window", L"PauseHotkeys", 0, path));
            for (unsigned i = 0; i < 3; ++i) {
                const unsigned key = (legacy >> (8 * i)) & 255u;
                pauseShortcuts[i] = halljoy::shortcuts::ValidKey(key) ? key : 0u;
            }
            pauseSeparate = (legacy & (1u << 24)) != 0;
        }
#endif
        minimizeToTray = IniReadI32(L"Window", L"MinimizeToTray", 0, path) == 1;
        closeToTray = IniReadI32(L"Window", L"CloseToTray", 0, path) == 1;
    }

    auto apply = [=, keys = std::move(preparedKeys)]() mutable {
    halljoy::perf::Mark("apply.begin");
    Settings_SetInputDeadzoneLow(low);
    Settings_SetInputDeadzoneHigh(high);

    Settings_SetInputEndpoints(adz, cap);

    Settings_SetInputBezierCp1X(c1x);
    Settings_SetInputBezierCp1Y(c1y);
    Settings_SetInputBezierCp2X(c2x);
    Settings_SetInputBezierCp2Y(c2y);

    Settings_SetInputBezierCp1W(ClampF(c1w, 0.0f, 1.0f));
    Settings_SetInputBezierCp2W(ClampF(c2w, 0.0f, 1.0f));

    Settings_SetInputCurveMode(curveMode);
    Settings_SetButtonPressThreshold(buttonPressThreshold);
    Settings_SetInputInvert(invert != 0);
    Settings_SetSnappyJoystick(snappy != 0);
    Settings_SetLastKeyPriority(lastKeyPriority != 0);
    Settings_SetLastKeyPrioritySensitivity(lastKeyPrioritySensitivity);
    Settings_SetBlockBoundKeys(blockBoundKeys != 0);
    Settings_SetBlockMouseInput(false);
    Settings_SetBlockBoundMouseButtons(blockBoundMouse);
    halljoy::perf::Mark("apply.input");

    Settings_SetVirtualGamepadCount(vpadCount);
    Settings_SetVirtualGamepadsEnabled(vpadEnabled != 0);
    Settings_SetSparkPollMode(sparkPollMode);
    Settings_SetSparkRowLimit(sparkRowLimit);
    Settings_SetMouseSpeedSmoothingMs(mouseSpeedSmoothingMs);
    Settings_SetMouseSpeedReturnMs(mouseSpeedReturnMs);
    Settings_SetMouseStickHold(mouseStickHold);
    Settings_SetMouseSpeedCurve(mouseCurve);
    Settings_SetMouseToStickEnabled(mouseToStickEnabled != 0);
    Settings_SetMouseToStickTarget(mouseToStickTarget);
    Settings_SetMouseToStickSensitivity(mouseToStickSensitivity);
    Backend_RequestMouseMotionReset();
    halljoy::perf::Mark("apply.pads");
    if (!profileOnly)
    {
#if defined(HALLJOY_RUST_MAPPING)
        const auto wheel = halljoy_wheel_settings_v1(
            IniReadI32(L"Window", L"ShowMouseBindings", mouseToStickEnabled != 0, path),
            IniReadI32(L"Window", L"MouseWheelPressMs", kMouseWheelDefaultPressMs, path),
            IniReadI32(L"Window", L"MouseWheelStepPercent", kMouseWheelDefaultStepPercent, path),
            IniReadI32(L"Window", L"MouseWheelDecay", kMouseWheelDefaultDecay, path));
        Settings_SetMouseBindingsPreview(wheel.visible);
        Settings_SetMouseWheelPressMs(wheel.pressMs);
        Settings_SetMouseWheelStepPercent(wheel.step);
        Settings_SetMouseWheelDecay(wheel.decay);
#else
        Settings_SetMouseBindingsPreview(IniReadI32(L"Window", L"ShowMouseBindings", mouseToStickEnabled != 0, path) != 0);
        Settings_SetMouseWheelPressMs(IniReadI32(L"Window", L"MouseWheelPressMs", kMouseWheelDefaultPressMs, path));
        Settings_SetMouseWheelStepPercent(IniReadI32(L"Window", L"MouseWheelStepPercent", kMouseWheelDefaultStepPercent, path));
        Settings_SetMouseWheelDecay(IniReadI32(L"Window", L"MouseWheelDecay", kMouseWheelDefaultDecay, path));
#endif
        OverlayServer_SetAutoStart(overlayAutoStart != 0);
        wchar_t overlayLayoutName[260]{};
        GetPrivateProfileStringW(L"InputOverlay", L"LayoutPresetName", L"",
            overlayLayoutName, (DWORD)_countof(overlayLayoutName), path);
        halljoy::perf::Mark("apply.overlay_name_read");
        KeyboardLayout_SetOverlayPresetName(overlayLayoutName);
        halljoy::perf::Mark("apply.overlay_preset");
        Settings_SetDiagnosticLogging(diagnosticLogging != 0);
        Settings_SetBlockKeysAllowAltTab(blockAllowAltTab != 0);
        Settings_SetBlockKeysHotkey(blockHotkey);
        Settings_SetMouseBlockShortcut(mouseBlockShortcut);
        Settings_SetMouseKeepLeftButton(mouseKeepLeftButton != 0);
        halljoy::midi::blockKeysAllowAltTab.store(midiAllowAltTab != 0, std::memory_order_release);
        halljoy::midi::blockKeysShortcut.store(midiBlockHotkey, std::memory_order_release);
        OverlayServer_SetUseRawDepth(overlayUseRawDepth != 0);
        OverlayServer_SetConfiguredPort((uint16_t)std::clamp<UINT>(overlayPort, 1u, 65535u));
        OverlayServer_SetFillDirection(overlayFillDirection == (UINT)OverlayFillDirection::TopDown
            ? OverlayFillDirection::TopDown
            : OverlayFillDirection::BottomUp);
        OverlayServer_SetEffectFlags(overlayEffects);
        OverlayServer_SetAccentColor(overlayAccent);
        OverlayServer_SetRefreshIntervalMs(overlayRefresh);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_Smoothing, overlaySmooth);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_Glass, overlayGlass);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_Bloom, overlayBloom);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_EdgeSweep, overlayEdge);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_MicroScale, overlayScale);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_LabelContrast, overlayLabel);
        OverlayServer_SetEffectStrengthPercent(OverlayEffect_GlassRimLight, overlayRimLight);
        OverlayServer_SetLabelFontIndex(overlayLabelFont);
        OverlayServer_SetLabelSizePx(overlayLabelSize);
        OverlayServer_SetLabelShadowPercent(overlayLabelShadow);
        OverlayServer_SetLabelColor(overlayLabelColor);
        halljoy::perf::Mark("apply.overlay");
    }
    if (loadWindow)
    {
        halljoy::ui_language::Set(language);
        Settings_SetMainWindowWidthPx(winW);
        Settings_SetMainWindowHeightPx(winH);
        Settings_SetMainWindowPosXPx(winX);
        Settings_SetMainWindowPosYPx(winY);
        Settings_SetMainWindowPlacementMeta(winVersion, winDpi, winMaximized == 1);
        for (unsigned i = 0; i < 3; ++i) Settings_SetPauseShortcut(i, pauseShortcuts[i]);
        Settings_SetPauseSeparate(pauseSeparate);
        Settings_SetK4OnboardPreference(k4OnboardPreference);
        Settings_SetMinimizeToTray(minimizeToTray);
        Settings_SetCloseToTray(closeToTray);
    }

    halljoy::perf::Mark("apply.window");
    KeySettings_ApplyPrepared(keys);
    halljoy::perf::Mark("apply.keys");
    };
    if (preparedApply) {
        *preparedApply = std::move(apply);
        return true;
    }
    halljoy::perf::Mark("settings.load.parsed");
    {
        halljoy::profile_runtime::CommitLease commit;
        if (!commit) return false;
        apply();
    }
    halljoy::perf::Mark("settings.load.applied");
    if (loadActiveProfileKey) GlobalProfiles_InitFromSettingsIni(path);
    halljoy::perf::Mark("settings.load.profiles_key");
    if (loadLayout) KeyboardLayout_LoadFromIni(path);
    halljoy::perf::Mark("settings.load.layout");
    return true;
}

bool SettingsIni_Load(const wchar_t* path)
{
    return SettingsIni_Load_Core(path, true, true, true);
}

bool SettingsIni_CanLoad(const wchar_t* path)
{
    std::function<void()> ignored;
    return SettingsIni_Load_Core(path, true, true, true, &ignored);
}

bool SettingsIni_LoadProfile(const wchar_t* path)
{
    return SettingsIni_Load_Core(path, false, false, false);
}

// Writes ONLY application settings (settings.ini).
// Curve presets are stored separately by KeyboardProfiles (CurvePresets folder).
static bool SettingsIni_WriteWindow(const wchar_t* tmpPath)
{
    bool ok = halljoy::ini::WriteBatch::Put(L"Window", L"Language", halljoy::ui_language::Code(), tmpPath) != FALSE;
    ok &= IniWriteI32(L"Window", L"PauseShortcutToggle", static_cast<int>(Settings_GetPauseShortcut(0)), tmpPath);
    ok &= IniWriteI32(L"Window", L"PauseShortcutPause", static_cast<int>(Settings_GetPauseShortcut(1)), tmpPath);
    ok &= IniWriteI32(L"Window", L"PauseShortcutResume", static_cast<int>(Settings_GetPauseShortcut(2)), tmpPath);
    ok &= IniWriteI32(L"Window", L"PauseSeparate", Settings_GetPauseSeparate() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Window", L"MidiBlockKeysAllowAltTab", halljoy::midi::blockKeysAllowAltTab.load(), tmpPath);
    ok &= IniWriteI32(L"Window", L"MidiBlockKeysShortcut", static_cast<int>(halljoy::midi::blockKeysShortcut.load()), tmpPath);
    ok &= IniWriteI32(L"Window", L"MouseBlockShortcut", static_cast<int>(Settings_GetMouseBlockShortcut()), tmpPath);
    ok &= IniWriteI32(L"Window", L"MouseKeepLeftButton", Settings_GetMouseKeepLeftButton() ? 1 : 0, tmpPath);
    // The legacy single-key value is superseded; drop it so it cannot shadow.
    ok &= halljoy::ini::WriteBatch::Put(L"Window", L"PauseHotkeys", nullptr, tmpPath) != FALSE;
    const int k4OnboardPreference = Settings_GetK4OnboardPreference();
    if (k4OnboardPreference >= 0)
        ok &= IniWriteI32(L"Window", L"K4OnboardMode", k4OnboardPreference, tmpPath);
    else
        ok &= halljoy::ini::WriteBatch::Put(L"Window", L"K4OnboardMode", nullptr, tmpPath) != FALSE;
    ok &= IniWriteI32(L"Window", L"Width", Settings_GetMainWindowWidthPx(), tmpPath);
    ok &= IniWriteI32(L"Window", L"Height", Settings_GetMainWindowHeightPx(), tmpPath);
    const int x = Settings_GetMainWindowPosXPx(), y = Settings_GetMainWindowPosYPx();
    if (x != std::numeric_limits<int>::min()) ok &= IniWriteI32(L"Window", L"PosX", x, tmpPath);
    else ok &= halljoy::ini::WriteBatch::Put(L"Window", L"PosX", nullptr, tmpPath) != FALSE;
    if (y != std::numeric_limits<int>::min()) ok &= IniWriteI32(L"Window", L"PosY", y, tmpPath);
    else ok &= halljoy::ini::WriteBatch::Put(L"Window", L"PosY", nullptr, tmpPath) != FALSE;
    ok &= IniWriteI32(L"Window", L"PlacementVersion", Settings_GetMainWindowPlacementVersion(), tmpPath);
    ok &= IniWriteI32(L"Window", L"Dpi", Settings_GetMainWindowDpi(), tmpPath);
    ok &= IniWriteI32(L"Window", L"Maximized", Settings_GetMainWindowMaximized() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Window", L"MinimizeToTray", Settings_GetMinimizeToTray() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Window", L"CloseToTray", Settings_GetCloseToTray() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Window", L"ShowMouseBindings", Settings_GetMouseBindingsPreview() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Window", L"MouseWheelPressMs", Settings_GetMouseWheelPressMs(), tmpPath);
    ok &= IniWriteI32(L"Window", L"MouseWheelStepPercent", Settings_GetMouseWheelStepPercent(), tmpPath);
    ok &= IniWriteI32(L"Window", L"MouseWheelDecay", Settings_GetMouseWheelDecay(), tmpPath);
    return ok;
}

static bool SettingsIni_Save_Internal(
    const wchar_t* tmpPath,
    bool saveWindow,
    bool saveLayout,
    bool saveActiveProfileKey,
    const wchar_t* persistenceKind)
{
    if (!tmpPath) return false;
    bool ok = true;

    ok &= IniWriteI32(L"HallJoyPersistence", L"SchemaVersion", 1, tmpPath);
    ok &= halljoy::ini::WriteBatch::Put(L"HallJoyPersistence", L"Kind", persistenceKind, tmpPath) != FALSE;

    ok &= IniWriteFloat1000(L"Input", L"DeadzoneLow", Settings_GetInputDeadzoneLow(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"DeadzoneHigh", Settings_GetInputDeadzoneHigh(), tmpPath);

    ok &= IniWriteFloat1000(L"Input", L"AntiDeadzone", Settings_GetInputAntiDeadzone(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"OutputCap", Settings_GetInputOutputCap(), tmpPath);

    ok &= IniWriteFloat1000(L"Input", L"Cp1X", Settings_GetInputBezierCp1X(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"Cp1Y", Settings_GetInputBezierCp1Y(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"Cp2X", Settings_GetInputBezierCp2X(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"Cp2Y", Settings_GetInputBezierCp2Y(), tmpPath);

    ok &= IniWriteFloat1000(L"Input", L"Cp1W", Settings_GetInputBezierCp1W(), tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"Cp2W", Settings_GetInputBezierCp2W(), tmpPath);

    ok &= IniWriteU32(L"Input", L"CurveMode", Settings_GetInputCurveMode(), tmpPath);
    ok &= IniWriteFloat1000(L"Input",L"ButtonPressThreshold",Settings_GetButtonPressThreshold(),tmpPath);
    ok &= IniWriteI32(L"Input", L"Invert", Settings_GetInputInvert() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Input", L"SnappyJoystick", Settings_GetSnappyJoystick() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Input", L"LastKeyPriority", Settings_GetLastKeyPriority() ? 1 : 0, tmpPath);
    ok &= IniWriteFloat1000(L"Input", L"LastKeyPrioritySensitivity", Settings_GetLastKeyPrioritySensitivity(), tmpPath);
    ok &= IniWriteI32(L"Input", L"BlockBoundKeys", Settings_GetBlockBoundKeys() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Input", L"BlockMouseInput", Settings_GetBlockMouseInput() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Input", L"BlockBoundMouseButtons", Settings_GetBlockBoundMouseButtons() ? 1 : 0, tmpPath);

    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"PollingMs", nullptr, tmpPath) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"UIRefreshMs", nullptr, tmpPath) != FALSE;
    ok &= IniWriteI32(L"Main", L"VirtualGamepads", std::clamp(Settings_GetVirtualGamepadCount(), 1, 4), tmpPath);
    ok &= IniWriteI32(L"Main", L"VirtualGamepadsEnabled", Settings_GetVirtualGamepadsEnabled() ? 1 : 0, tmpPath);
    ok &= IniWriteU32(L"Main", L"SparkPollMode", Settings_GetSparkPollMode(), tmpPath);
    ok &= IniWriteU32(L"Main", L"SparkRowLimit", Settings_GetSparkRowLimit(), tmpPath);
    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"SparkMissedHidDebug", nullptr, tmpPath) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"SparkTelemetryDebug", nullptr, tmpPath) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"SparkExperimentFlags", nullptr, tmpPath) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"Main", L"VendorProtocolMode", nullptr, tmpPath) != FALSE;
    ok &= IniWriteI32(L"Main", L"MouseToStickEnabled", Settings_GetMouseToStickEnabled() ? 1 : 0, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseSpeedSmoothingMs", Settings_GetMouseSpeedSmoothingMs(), tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseSpeedReturnMs", Settings_GetMouseSpeedReturnMs(), tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseStickHold", Settings_GetMouseStickHold() ? 1 : 0, tmpPath);
    const auto mouseCurve = Settings_GetMouseSpeedCurve();
    ok &= IniWriteI32(L"Main", L"MouseCurveStartX", mouseCurve.startX, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveStartY", mouseCurve.startY, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveFirstX", mouseCurve.firstX, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveFirstY", mouseCurve.firstY, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveSecondX", mouseCurve.secondX, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveSecondY", mouseCurve.secondY, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveEndX", mouseCurve.endX, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveEndY", mouseCurve.endY, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveFirstWeight", mouseCurve.firstWeight, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveSecondWeight", mouseCurve.secondWeight, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseCurveLinear", mouseCurve.linear, tmpPath);
    ok &= IniWriteI32(L"Main", L"MouseToStickTarget", Settings_GetMouseToStickTarget(), tmpPath);
    ok &= IniWriteFloat1000(L"Main", L"MouseToStickSensitivity", Settings_GetMouseToStickSensitivity(), tmpPath);
    if (saveWindow)
        ok &= OverlaySettingsIni_SaveToSettingsIni(tmpPath);
    if (saveActiveProfileKey)
        ok &= halljoy::ini::WriteBatch::Put(L"Main", L"ActiveGlobalProfile", GlobalProfiles_GetActiveName().c_str(), tmpPath) != FALSE;

    if (saveWindow)
    {
        ok &= IniWriteI32(L"Main", L"DiagnosticLogging", Settings_GetDiagnosticLogging() ? 1 : 0, tmpPath);
        ok &= IniWriteI32(L"Main", L"BlockKeysAllowAltTab", Settings_GetBlockKeysAllowAltTab() ? 1 : 0, tmpPath);
        ok &= IniWriteI32(L"Main", L"BlockKeysShortcut", Settings_GetBlockKeysHotkey(), tmpPath);
        ok &= halljoy::ini::WriteBatch::Put(L"Main", L"BlockKeysHotkey", nullptr, tmpPath) != FALSE;
        ok &= SettingsIni_WriteWindow(tmpPath);
    }

    ok &= KeySettingsIni_SaveToSettingsIni(tmpPath);
    if (saveLayout)
        ok &= KeyboardLayout_SaveToIni(tmpPath);
    ok &= Profile_WriteBindingsSections(tmpPath);
    return ok;
}

namespace
{
    enum class SettingsTransactionKind
    {
        FullSettings,
        ProfileSettings,
        OverlayUpdate,
        WindowUpdate,
        LayoutUpdate, // [KeyboardLayout] of the base file only
    };

    struct SettingsTransactionContext
    {
        const wchar_t* destinationPath = nullptr;
        SettingsTransactionKind kind = SettingsTransactionKind::FullSettings;
    };

    const wchar_t* PersistenceKindName(SettingsTransactionKind kind)
    {
        return kind == SettingsTransactionKind::ProfileSettings ? L"ProfileSettings" : L"Settings";
    }

    bool SettingsTransactionWrite(const wchar_t* temporaryPath, void* rawContext, DWORD* errorOut)
    {
        auto* context = static_cast<SettingsTransactionContext*>(rawContext);
        bool ok = false;
        if (context->kind == SettingsTransactionKind::WindowUpdate)
        {
            if (!IniUtil_CopyExistingForUpdate(context->destinationPath, temporaryPath, errorOut)) return false;
            ok = SettingsIni_WriteWindow(temporaryPath);
        }
        else if (context->kind == SettingsTransactionKind::LayoutUpdate)
        {
            if (!IniUtil_CopyExistingForUpdate(context->destinationPath, temporaryPath, errorOut)) return false;
            ok = KeyboardLayout_SaveToIni(temporaryPath);
        }
        else if (context->kind == SettingsTransactionKind::OverlayUpdate)
        {
            if (!IniUtil_CopyExistingForUpdate(context->destinationPath, temporaryPath, errorOut))
                return false;
            ok = IniWriteI32(L"HallJoyPersistence", L"SchemaVersion", 1, temporaryPath);
            ok &= halljoy::ini::WriteBatch::Put(L"HallJoyPersistence", L"Kind", L"Settings", temporaryPath) != FALSE;
            ok &= OverlaySettingsIni_SaveToSettingsIni(temporaryPath);
        }
        else
        {
            halljoy::ini::WriteBatch batch(temporaryPath);
            const bool full = context->kind == SettingsTransactionKind::FullSettings;
            ok = SettingsIni_Save_Internal(
                temporaryPath,
                full,
                full,
                full,
                PersistenceKindName(context->kind));
            if (ok) ok = batch.Finish(errorOut);
        }

        if (!ok && errorOut)
        {
            const DWORD error = GetLastError();
            *errorOut = error != ERROR_SUCCESS ? error : ERROR_WRITE_FAULT;
        }
        return ok;
    }

    bool ReadExpectedIniValue(
        const wchar_t* path,
        const wchar_t* section,
        const wchar_t* key,
        const wchar_t* expected)
    {
        wchar_t value[128]{};
        GetPrivateProfileStringW(section, key, L"{missing}", value, (DWORD)_countof(value), path);
        return wcscmp(value, expected) == 0;
    }

    bool SettingsTransactionValidate(const wchar_t* temporaryPath, void* rawContext, DWORD* errorOut)
    {
        auto* context = static_cast<SettingsTransactionContext*>(rawContext);
        if (context->kind == SettingsTransactionKind::WindowUpdate) {
            const wchar_t* names[] = {L"Width", L"Height", L"PosX", L"PosY", L"PlacementVersion", L"Dpi", L"Maximized", L"MinimizeToTray", L"CloseToTray",
                L"PauseShortcutToggle", L"PauseShortcutPause", L"PauseShortcutResume", L"PauseSeparate",
                L"MidiBlockKeysAllowAltTab", L"MidiBlockKeysShortcut", L"MouseBlockShortcut", L"MouseKeepLeftButton", L"K4OnboardMode"};
            const int k4OnboardPreference = Settings_GetK4OnboardPreference();
            const int values[] = {Settings_GetMainWindowWidthPx(), Settings_GetMainWindowHeightPx(),
                Settings_GetMainWindowPosXPx(), Settings_GetMainWindowPosYPx(), Settings_GetMainWindowPlacementVersion(),
                Settings_GetMainWindowDpi(), Settings_GetMainWindowMaximized() ? 1 : 0,
                Settings_GetMinimizeToTray() ? 1 : 0, Settings_GetCloseToTray() ? 1 : 0,
                static_cast<int>(Settings_GetPauseShortcut(0)), static_cast<int>(Settings_GetPauseShortcut(1)),
                static_cast<int>(Settings_GetPauseShortcut(2)), Settings_GetPauseSeparate() ? 1 : 0,
                halljoy::midi::blockKeysAllowAltTab.load() ? 1 : 0,
                static_cast<int>(halljoy::midi::blockKeysShortcut.load()),
                static_cast<int>(Settings_GetMouseBlockShortcut()), Settings_GetMouseKeepLeftButton() ? 1 : 0,
                k4OnboardPreference >= 0 ? k4OnboardPreference : std::numeric_limits<int>::min()};
            bool valid = ReadExpectedIniValue(temporaryPath, L"Window", L"Language", halljoy::ui_language::Code());
            for (size_t i = 0; i < _countof(names); ++i) {
                wchar_t expected[32]{};
                if (values[i] == std::numeric_limits<int>::min()) wcscpy_s(expected, L"{missing}");
                else swprintf_s(expected, L"%d", values[i]);
                valid &= ReadExpectedIniValue(temporaryPath, L"Window", names[i], expected);
            }
            if (!valid && errorOut) *errorOut = ERROR_INVALID_DATA;
            return valid;
        }
        if (context->kind == SettingsTransactionKind::LayoutUpdate) {
            const bool valid = ReadExpectedIniValue(temporaryPath, L"KeyboardLayout", L"Automatic",
                KeyboardLayout_GetAutomatic() ? L"1" : L"0");
            if (!valid && errorOut) *errorOut = ERROR_INVALID_DATA;
            return valid;
        }
        bool ok = ReadExpectedIniValue(temporaryPath, L"HallJoyPersistence", L"SchemaVersion", L"1") &&
            ReadExpectedIniValue(
                temporaryPath,
                L"HallJoyPersistence",
                L"Kind",
                PersistenceKindName(context->kind));

        if (context->kind == SettingsTransactionKind::OverlayUpdate)
        {
            ok &= ReadExpectedIniValue(temporaryPath, L"InputOverlay", L"StrengthScaleVersion", L"5");
            wchar_t refresh[64]{};
            GetPrivateProfileStringW(L"InputOverlay", L"RefreshMs", L"{missing}", refresh, (DWORD)_countof(refresh), temporaryPath);
            ok &= wcscmp(refresh, L"{missing}") != 0;
        }
        else
        {
            wchar_t deadzone[64]{};
            GetPrivateProfileStringW(L"Input", L"DeadzoneLow", L"{missing}", deadzone, (DWORD)_countof(deadzone), temporaryPath);
            ok &= wcscmp(deadzone, L"{missing}") != 0;
            BindingsSnapshot bindings;
            ok &= Profile_PrepareIni(temporaryPath, bindings);
        }

        if (!ok && errorOut) *errorOut = ERROR_INVALID_DATA;
        return ok;
    }

    HallJoyPersistence::SaveResult PreserveLegacyBundle(const wchar_t* path)
    {
        if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES || halljoy::ini::HasBundle(path))
            return {};
        const std::wstring backup = std::wstring(path) + L".pre-bundle.bak";
        if (!CopyFileW(path, backup.c_str(), TRUE) && GetLastError() != ERROR_FILE_EXISTS)
            return {HallJoyPersistence::SaveStage::Prepare, GetLastError()};
        return {};
    }

    bool SaveSettingsTransaction(const wchar_t* path, SettingsTransactionKind kind, const wchar_t* displayKind,
        bool preserveLegacy = true)
    {
        if (IniUtil_IsSessionReadOnly()) return false;
        if (!path || !*path) return false;
        SettingsIni_WaitForAutosave();
        // Keep the readable legacy document before its first bundle commit.
        if (preserveLegacy && (kind == SettingsTransactionKind::FullSettings ||
            kind == SettingsTransactionKind::ProfileSettings)) {
            const auto backup = PreserveLegacyBundle(path);
            if (!backup.Succeeded()) {
                IniUtil_ReportSaveFailure(displayKind, path, backup);
                return false;
            }
        }
        const ULONGLONG started = GetTickCount64();
        SettingsTransactionContext context{ path, kind };
        const auto result = IniUtil_SaveAtomic(path, SettingsTransactionWrite, SettingsTransactionValidate, &context);
        StabilityTrace_Write(result.Succeeded() ? L"INFO" : L"WARN", L"settings", L"save.complete",
            L"kind=%ls duration_ms=%llu success=%d", displayKind, GetTickCount64() - started, result.Succeeded() ? 1 : 0);
        if (!result.Succeeded())
        {
            IniUtil_ReportSaveFailure(displayKind, path, result);
            return false;
        }
        return true;
    }
}

namespace
{
    struct AutosaveSnapshot {
        HWND notifyWindow = nullptr;
        std::wstring basePath;
        std::wstring profileName;
        std::wstring profileDocument;
        halljoy::ini::WriteBatch::Patch basePatch;
    };

    bool CaptureAutosave(AutosaveSnapshot& snapshot)
    {
        constexpr wchar_t captureTarget[] = L"settings-snapshot";
        const bool defaultProfile = GlobalProfiles_IsDefault(snapshot.profileName);
        {
            halljoy::ini::WriteBatch batch(captureTarget);
            const auto kind = defaultProfile ? SettingsTransactionKind::FullSettings :
                SettingsTransactionKind::ProfileSettings;
            if (!SettingsIni_Save_Internal(captureTarget, defaultProfile, defaultProfile,
                defaultProfile, PersistenceKindName(kind)) ||
                !batch.Render(snapshot.profileDocument, nullptr))
                return false;
        }
        if (defaultProfile) return true;

        // A named profile keeps Default's mappings intact. Capture only the base
        // fields that are shared between profiles, including explicit key removals.
        halljoy::ini::WriteBatch batch(captureTarget, &snapshot.basePatch);
        return IniWriteI32(L"HallJoyPersistence", L"SchemaVersion", 1, captureTarget) &&
            halljoy::ini::WriteBatch::Put(L"HallJoyPersistence", L"Kind", L"Settings", captureTarget) &&
            halljoy::ini::WriteBatch::Put(L"Main", L"ActiveGlobalProfile", snapshot.profileName.c_str(), captureTarget) &&
            OverlaySettingsIni_SaveToSettingsIni(captureTarget) &&
            SettingsIni_WriteWindow(captureTarget) &&
            KeyboardLayout_SaveToIni(captureTarget);
    }

    HallJoyPersistence::SaveResult WriteAutosaveDocument(AutosaveSnapshot& snapshot, const wchar_t* path)
    {
        using HallJoyPersistence::SaveStage;
        if (!path || !*path) return {SaveStage::Prepare, ERROR_INVALID_NAME};
        const auto backup = PreserveLegacyBundle(path);
        if (!backup.Succeeded()) return backup;
        struct DocumentRequest {
            const std::wstring& document;
            SettingsTransactionContext transaction;
        } request{snapshot.profileDocument, {path, snapshot.basePatch.empty() ?
            SettingsTransactionKind::FullSettings : SettingsTransactionKind::ProfileSettings}};
        const auto write = [](const wchar_t* temp, void* context, DWORD* error) {
            const auto& request = *static_cast<const DocumentRequest*>(context);
            return halljoy::layout_storage::WriteUtf16(temp, request.document, error);
        };
        const auto validate = [](const wchar_t* temp, void* context, DWORD* error) {
            auto& request = *static_cast<DocumentRequest*>(context);
            return SettingsTransactionValidate(temp, &request.transaction, error);
        };
        return IniUtil_SaveAtomic(path, write, validate, &request);
    }

    HallJoyPersistence::SaveResult WriteAutosaveBasePatch(AutosaveSnapshot& snapshot)
    {
        const auto write = [](const wchar_t* temp, void* context, DWORD* error) {
            const auto& save = *static_cast<const AutosaveSnapshot*>(context);
            if (!IniUtil_CopyExistingForUpdate(save.basePath.c_str(), temp, error)) return false;
            for (const auto& change : save.basePatch) {
                if (!WritePrivateProfileStringW(change.section.c_str(),
                    change.key ? change.key->c_str() : nullptr,
                    change.value ? change.value->c_str() : nullptr, temp))
                {
                    if (error) *error = GetLastError();
                    return false;
                }
            }
            return true;
        };
        const auto validate = [](const wchar_t* temp, void* context, DWORD* error) {
            const auto& save = *static_cast<const AutosaveSnapshot*>(context);
            std::wstring profile;
            const bool valid = halljoy::ini::Read(temp, L"Main", L"ActiveGlobalProfile", profile) &&
                profile == save.profileName &&
                ReadExpectedIniValue(temp, L"HallJoyPersistence", L"Kind", L"Settings") &&
                ReadExpectedIniValue(temp, L"InputOverlay", L"StrengthScaleVersion", L"5");
            if (!valid && error) *error = ERROR_INVALID_DATA;
            return valid;
        };
        return IniUtil_SaveAtomic(snapshot.basePath.c_str(), write, validate,
            &snapshot);
    }

    struct AutosaveFailure {
        std::wstring path;
        HallJoyPersistence::SaveResult result;
    };

    std::optional<AutosaveFailure> CommitAutosave(AutosaveSnapshot& snapshot)
    {
        const bool defaultProfile = snapshot.basePatch.empty();
        auto path = defaultProfile ? snapshot.basePath :
            GlobalProfiles_GetSettingsPath(snapshot.profileName);
        auto result = WriteAutosaveDocument(snapshot, path.c_str());
        if (!result.Succeeded()) return AutosaveFailure{std::move(path), result};
        if (!defaultProfile) {
            result = WriteAutosaveBasePatch(snapshot);
            if (!result.Succeeded())
                return AutosaveFailure{std::move(snapshot.basePath), result};
        }
        return std::nullopt;
    }

    class AutosaveWorker {
    public:
        ~AutosaveWorker()
        {
            {
                std::lock_guard lock(mutex_);
                stopping_ = true;
            }
            changed_.notify_all();
            if (worker_.joinable()) worker_.join();
        }

        void Submit(AutosaveSnapshot snapshot)
        {
            {
                std::lock_guard lock(mutex_);
                if (!worker_.joinable()) worker_ = std::thread(&AutosaveWorker::Run, this);
                pending_ = std::move(snapshot);
            }
            changed_.notify_all();
        }

        void WaitForIdle()
        {
            std::unique_lock lock(mutex_);
            changed_.wait(lock, [this] { return !pending_ && !writing_; });
        }

        std::optional<AutosaveFailure> TakeFailure()
        {
            std::lock_guard lock(mutex_);
            return std::exchange(failure_, std::nullopt);
        }

    private:
        void Run()
        {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            for (;;) {
                AutosaveSnapshot snapshot;
                {
                    std::unique_lock lock(mutex_);
                    changed_.wait(lock, [this] { return pending_ || stopping_; });
                    if (!pending_) return;
                    snapshot = std::move(*pending_);
                    pending_.reset();
                    writing_ = true;
                }

                const ULONGLONG started = GetTickCount64();
                std::optional<AutosaveFailure> failure;
                try {
                    failure = CommitAutosave(snapshot);
                } catch (...) {
                    failure = AutosaveFailure{std::move(snapshot.basePath),
                        {HallJoyPersistence::SaveStage::UnexpectedException, ERROR_UNHANDLED_EXCEPTION}};
                }
                StabilityTrace_Write(failure ? L"WARN" : L"INFO", L"settings", L"autosave.complete",
                    L"duration_ms=%llu success=%d", GetTickCount64() - started, failure ? 0 : 1);
                const bool failed = failure.has_value();
                {
                    std::lock_guard lock(mutex_);
                    if (failed) failure_ = std::move(failure);
                    writing_ = false;
                }
                if (failed && snapshot.notifyWindow)
                    PostMessageW(snapshot.notifyWindow, WM_APP_SETTINGS_AUTOSAVE_FAILED, 0, 0);
                changed_.notify_all();
            }
        }

        std::mutex mutex_;
        std::condition_variable changed_;
        std::optional<AutosaveSnapshot> pending_;
        std::optional<AutosaveFailure> failure_;
        bool writing_ = false;
        bool stopping_ = false;
        std::thread worker_;
    };

    AutosaveWorker& SaveWorker()
    {
        static AutosaveWorker worker;
        return worker;
    }
}

bool SettingsIni_QueueAutosave(HWND notifyWindow, const wchar_t* basePath, const std::wstring& activeProfile)
{
    if (!basePath || !*basePath || IniUtil_IsSessionReadOnly()) return false;
    try {
        halljoy::perf::Scope captureScope("settings.autosave.capture");
        AutosaveSnapshot snapshot{notifyWindow, basePath, activeProfile};
        if (!CaptureAutosave(snapshot)) return false;
        SaveWorker().Submit(std::move(snapshot));
        return true;
    } catch (...) {
        return false;
    }
}

void SettingsIni_ReportAutosaveFailure()
{
    if (const auto failure = SaveWorker().TakeFailure())
        IniUtil_ReportSaveFailure(L"settings", failure->path.c_str(), failure->result);
}

void SettingsIni_WaitForAutosave()
{
    SaveWorker().WaitForIdle();
}

#if defined(HALLJOY_RUST_MAPPING)
bool SettingsIni_TestAutosave()
{
    wchar_t folder[MAX_PATH]{}, path[MAX_PATH]{};
    const DWORD length = GetTempPathW(_countof(folder), folder);
    if (!length || length >= _countof(folder) || !GetTempFileNameW(folder, L"hjs", 0, path))
        return false;
    DeleteFileW(path);

    const int original = Settings_GetK4OnboardPreference();
    Settings_SetK4OnboardPreference(0);
    const bool first = SettingsIni_QueueAutosave(nullptr, path, L"Default");
    Settings_SetK4OnboardPreference(1);
    const bool last = SettingsIni_QueueAutosave(nullptr, path, L"Default");
    Settings_SetK4OnboardPreference(0);
    SettingsIni_WaitForAutosave();
    const bool saved = ReadExpectedIniValue(path, L"Window", L"K4OnboardMode", L"1");
    const bool seeded = WritePrivateProfileStringW(L"Input", L"DeadzoneLow", L"123", path) != FALSE;
    AutosaveSnapshot named{nullptr, path, L"Autosave test profile"};
    const bool namedSaved = CaptureAutosave(named) && WriteAutosaveBasePatch(named).Succeeded() &&
        ReadExpectedIniValue(path, L"Main", L"ActiveGlobalProfile", L"Autosave test profile") &&
        ReadExpectedIniValue(path, L"Input", L"DeadzoneLow", L"123") &&
        ReadExpectedIniValue(path, L"Window", L"K4OnboardMode", L"0");
    const bool initialSaveSucceeded = !SaveWorker().TakeFailure();
    bool previousFileKept = false;
    const HANDLE locked = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (locked != INVALID_HANDLE_VALUE) {
        Settings_SetK4OnboardPreference(1);
        const bool queued = SettingsIni_QueueAutosave(nullptr, path, L"Default");
        SettingsIni_WaitForAutosave();
        CloseHandle(locked);
        const auto failure = SaveWorker().TakeFailure();
        previousFileKept = queued && failure &&
            failure->result.stage == HallJoyPersistence::SaveStage::Replace &&
            ReadExpectedIniValue(path, L"Window", L"K4OnboardMode", L"0");
    }
    Settings_SetK4OnboardPreference(original);
    DeleteFileW(path);
    // Load the bytes produced by the Linux exporter in the Windows host.
    std::function<void()> prepared;
    BindingsSnapshot imported;
    const bool fixture=halljoy_profile_fixture_v1(path,wcslen(path));
    extern bool ProfilesPage_TestPortable(const wchar_t*);
    const bool portable=fixture && SettingsIni_PrepareProfile(path,prepared) &&
        Profile_PrepareIni(path,imported) && imported.axes[0][0].plusHids[0]==26 &&
        imported.axes[0][0].plusHids[1]==7 && imported.buttons[0][0][0]==48 &&
        ReadExpectedIniValue(path,L"HallJoyExport",L"Name",L"Профиль A") &&
        ReadExpectedIniValue(path,L"Input",L"DeadzoneLow",L"80") &&
        ProfilesPage_TestPortable(path);
    if (fixture) DeleteFileW(path);
    std::printf("PROFILE_PORTABLE_BUNDLE=%s\n",portable?"PASS":"FAIL");
    const bool ok = portable && first && last && saved && seeded && namedSaved &&
        initialSaveSucceeded && previousFileKept;
    std::printf("SETTINGS_AUTOSAVE_SNAPSHOT=%s\n", ok ? "PASS" : "FAIL");
    return ok;
}
#endif

bool SettingsIni_Save(const wchar_t* path)
{
    return SaveSettingsTransaction(path, SettingsTransactionKind::FullSettings, L"settings");
}

bool SettingsIni_SaveRecovered(const wchar_t* path)
{
    return SaveSettingsTransaction(path, SettingsTransactionKind::FullSettings, L"recovered settings", false);
}

bool SettingsIni_SaveProfile(const wchar_t* path)
{
    return SaveSettingsTransaction(path, SettingsTransactionKind::ProfileSettings, L"profile settings");
}

bool SettingsIni_SaveOverlay(const wchar_t* path)
{
    return SaveSettingsTransaction(path, SettingsTransactionKind::OverlayUpdate, L"overlay settings");
}

bool SettingsIni_SaveWindow(const wchar_t* path)
{
    // Never turn a missing base file into a geometry-only profile.
    if (!path || GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) return false;
    return SaveSettingsTransaction(path, SettingsTransactionKind::WindowUpdate, L"window position");
}

bool SettingsIni_SaveLayout(const wchar_t* path)
{
    // The keyboard layout (automatic flag, manual and last automatic preset)
    // is global: named profiles do not carry it, so it lives in the base file.
    if (!path || GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) return false;
    return SaveSettingsTransaction(path, SettingsTransactionKind::LayoutUpdate, L"keyboard layout");
}

bool SettingsIni_PrepareProfile(const wchar_t* path, std::function<void()>& apply) {
    return SettingsIni_Load_Core(path, false, false, false, &apply);
}
