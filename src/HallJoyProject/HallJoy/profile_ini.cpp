#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdint>
#include <string>
#include <vector>
#include <algorithm>
#include <fstream> // for fast file writing

#if defined(_MSC_VER)
#include <intrin.h>
#endif

#include "profile_ini.h"
#include "analog_key_codes.h"
#include "bindings.h"
#include "ini_util.h"
#include "ini_write_batch.h"
#include "bounded_ini.h"
#include "profile_runtime_gate.h"

// -----------------------------------------------------------------------------
// Helpers
// -----------------------------------------------------------------------------
static std::wstring MaskToCsvForPad(int padIndex, GameButton b)
{
    std::wstring s;

    for (int chunk = 0; chunk < Bindings_GetButtonMaskChunkCount(); ++chunk)
    {
        uint64_t bits = Bindings_GetButtonMaskChunkForPad(padIndex, b, chunk);
        if (!bits) continue;

#if defined(_MSC_VER) && (defined(_M_X64) || defined(_M_ARM64))
        while (bits)
        {
            unsigned long idx = 0;
            _BitScanForward64(&idx, bits);
            bits &= (bits - 1);

            uint16_t hid = (uint16_t)(chunk * 64 + (int)idx);
            if (!s.empty()) s += L",";
            s += std::to_wstring((unsigned)hid);
        }
#else
        for (int bit = 0; bit < 64; ++bit)
        {
            if (bits & (1ULL << bit))
            {
                uint16_t hid = (uint16_t)(chunk * 64 + bit);
                if (!s.empty()) s += L",";
                s += std::to_wstring((unsigned)hid);
            }
        }
#endif
    }

    return s;
}

template<class Put>
static bool WriteMidiProfile(const halljoy::midi::Profile& midi, Put&& put) {
    bool ok = put(L"Midi", L"Enabled", midi.enabled ? L"1" : L"0");
    ok &= put(L"Midi", L"BlockBoundKeys", midi.blockBoundKeys ? L"1" : L"0");
    ok &= put(L"Midi", L"Octave", std::to_wstring(midi.paletteOctave));
    ok &= put(L"Midi", L"Channel", std::to_wstring(midi.paletteChannel));
    ok &= put(L"Midi", L"PortUtf16", halljoy::midi::EncodePort(midi.port));
    if(midi.touchVersion==1)ok &= put(L"Midi", L"Touch", std::to_wstring(midi.touch));
    ok &= put(L"Midi", L"AttackMilli", std::to_wstring(midi.attackMilli));
    ok &= put(L"Midi", L"DepthPressure", midi.depthPressure ? L"1" : L"0");
    ok &= put(L"Midi", L"TouchVersion", std::to_wstring(midi.touchVersion));
    ok &= put(L"Midi", L"ReleaseMilli", std::to_wstring(midi.releaseMilli));
    ok &= put(L"Midi", L"NoiseMilli", std::to_wstring(midi.noiseMilli));
    ok &= put(L"Midi",L"VelocityAxisMaximum",std::to_wstring(midi.velocityAxisMaximum));
    if(midi.touchVersion==1) {
        ok &= put(L"Midi", L"FullSpeedMilli", std::to_wstring(midi.fullSpeedMilli));
        for(unsigned i=1;i<4;++i)
            ok &= put(L"Midi",(L"Velocity"+std::to_wstring(i*25)).c_str(),std::to_wstring(midi.velocityCurve[i]));
    }else{
        for(unsigned i=0;i<5;++i) {
            ok &= put(L"Midi",(L"VelocityX"+std::to_wstring(i)).c_str(),std::to_wstring(midi.velocitySpeed[i]));
            ok &= put(L"Midi",(L"VelocityY"+std::to_wstring(i)).c_str(),std::to_wstring(midi.velocityCurve[i]));
        }
    }
    using namespace halljoy::midi;
    ok &= put(L"Midi", L"ControlBindings", L"1");
    for (std::size_t hid = 1; hid < midi.keys.size(); ++hid) {
        const auto code = midi.keys[hid];
        if (!code) continue;
        const auto key = (IsControlBinding(code) ? L"ControlK" : L"K") + std::to_wstring(hid);
        ok &= put(L"Midi", key.c_str(), std::to_wstring(code));
    }
    if (midi.qwerty) {
        ok &= put(L"Midi", L"QwertyLayers", L"1");
        for (unsigned i = 0; i < halljoy::midi::kQwertyCount; ++i) {
            const auto suffix = std::to_wstring(i + halljoy::midi::kQwertyFirst);
            if (const auto code = midi.qwerty->shift[i])
                ok &= put(L"Midi", (L"ShiftK" + suffix).c_str(), std::to_wstring(code));
            if (const auto code = midi.qwerty->control[i])
                ok &= put(L"Midi", (L"CtrlK" + suffix).c_str(), std::to_wstring(code));
        }
    }
    return ok;
}

static bool ReadMidiProfile(const wchar_t* path, halljoy::midi::Profile& midi) {
    // A pre-MIDI profile starts from the current factory curve on first enable.
#if defined(HALLJOY_RUST_MAPPING)
    const auto* snapshot=halljoy::ini::ReadSnapshot::For(path);
    if(!snapshot)return false;
    if(!snapshot->Has(L"Midi"))return true;
#else
    wchar_t presence[4]{};
    if (!GetPrivateProfileSectionW(L"Midi", presence, 4, path)) return true;
#endif
    auto number = [&](const wchar_t* key, unsigned maximum, unsigned fallback, unsigned& out) {
        std::wstring value;
        if (!halljoy::ini::Read(path, L"Midi", key, value)) return false;
        if (value.empty()) { out = fallback; return true; }
        std::uint32_t parsed = 0;
        if (!halljoy::ini::Unsigned(value, maximum, parsed)) return false;
        out = parsed; return true;
    };
    unsigned enabled = 0, channel = 0, attack = 200, pressure = 1, blockKeys = 0;
    std::int32_t octave = 4;
    std::wstring encodedPort;
    if (!number(L"Enabled", 1, 0, enabled) || !halljoy::ini::ReadSigned(path, L"Midi", L"Octave", -1, 9, 4, octave) ||
        !number(L"Channel", 15, 0, channel) ||
        !number(L"AttackMilli", 1000, 200, attack) || attack < 1 ||
        !number(L"DepthPressure", 1, 1, pressure) ||
        !number(L"BlockBoundKeys", 1, 0, blockKeys) ||
        !halljoy::ini::Read(path, L"Midi", L"PortUtf16", encodedPort) ||
        !halljoy::midi::DecodePort(encodedPort, midi.port))
        return false;
    midi.enabled = enabled != 0; midi.paletteOctave = octave;
    midi.blockBoundKeys = blockKeys != 0;
    midi.paletteChannel = channel; midi.attackMilli = attack; midi.depthPressure = pressure != 0;
    unsigned touchVersion = 1, release = 50, noise = 2;
    if (!number(L"TouchVersion", 2, 1, touchVersion) ||
        !number(L"ReleaseMilli", 999, 50, release) ||
        !number(L"NoiseMilli", 50, 2, noise) ||
        !number(L"VelocityAxisMaximum", 1000000000,
            halljoy::midi::kDefaultVelocityAxisMaximum, midi.velocityAxisMaximum)) return false;
    midi.touchVersion = touchVersion;
    midi.releaseMilli = static_cast<int>(release);
    midi.noiseMilli = static_cast<int>(noise);
    if(touchVersion==1) {
        unsigned touch=1;
        if(attack<100 || attack>800 || !number(L"Touch",2,1,touch) ||
           !number(L"FullSpeedMilli",1000000000,0,midi.fullSpeedMilli))return false;
        midi.touch=static_cast<int>(touch);
        midi.velocityCurve={0,500,707,866,1000};
        for(unsigned i=1;i<4;++i) {
            unsigned point=0;
            if(!number((L"Velocity"+std::to_wstring(i*25)).c_str(),1000,
                static_cast<unsigned>(midi.velocityCurve[i]),point))return false;
            midi.velocityCurve[i]=static_cast<int>(point);
        }
    }else{
        // Existing v2 files with incomplete coordinates used these fallbacks.
        // The writer always saves all five coordinates of a new curve.
        constexpr unsigned legacySpeedDefaults[] = {0, 25000, 50000, 75000, 100000};
        for(unsigned i=0;i<5;++i) {
            unsigned level=0;
            if(!number((L"VelocityX"+std::to_wstring(i)).c_str(),1000000000,legacySpeedDefaults[i],midi.velocitySpeed[i]) ||
               !number((L"VelocityY"+std::to_wstring(i)).c_str(),1000,static_cast<unsigned>(midi.velocityCurve[i]),level))return false;
            midi.velocityCurve[i]=static_cast<int>(level);
        }
    }
    if (!halljoy::midi::ValidTouch(midi)) return false;
    using namespace halljoy::midi;
    unsigned controlsPresent = 0;
    if (!number(L"ControlBindings", 1, 0, controlsPresent)) return false;
    for (std::size_t hid = 1; hid < midi.keys.size(); ++hid) {
        const auto suffix = std::to_wstring(hid);
        unsigned note = 0, control = 0;
        if (!number((L"K" + suffix).c_str(), kAddressCount, 0, note)) return false;
        if (controlsPresent && (!number((L"ControlK" + suffix).c_str(), kLastBinding, 0, control) ||
            (control && (note || !IsControlBinding(control))))) return false;
        midi.keys[hid] = static_cast<std::uint16_t>(note ? note : control);
    }
    unsigned layersPresent = 0;
    if (!number(L"QwertyLayers", 1, 0, layersPresent)) return false;
    midi.qwerty.reset();
    if (layersPresent) {
        auto& layers = midi.qwerty.emplace();
        for (unsigned i = 0; i < kQwertyCount; ++i) {
            const auto suffix = std::to_wstring(i + kQwertyFirst);
            unsigned shift = 0, control = 0;
            if (!number((L"ShiftK" + suffix).c_str(), kSilentLayer, 0, shift) ||
                !number((L"CtrlK" + suffix).c_str(), kSilentLayer, 0, control)) return false;
            layers.shift[i] = static_cast<std::uint16_t>(shift);
            layers.control[i] = static_cast<std::uint16_t>(control);
        }
        if (layers == QwertyLayers{}) midi.qwerty.reset();
        else if (!controlsPresent) {
            // Legacy Virtual Piano files already encode their actual note channel.
            const auto firstNote = std::find_if(midi.keys.begin(), midi.keys.end(), IsNoteBinding);
            if (firstNote != midi.keys.end()) InstallVirtualPianoControls(midi, (*firstNote - 1) / 128);
        }
    }
    return true;
}

static constexpr const wchar_t* kAxes[] = {L"LX", L"LY", L"RX", L"RY"};

static std::uint8_t LegacyCompoundSlots(const AxisKeys& keys)
{
    // Legacy profiles have no modifier metadata. The first key seeds a future
    // Ctrl binding, while the other existing keys stay independent.
    return keys[0] != 0;
}

static std::wstring CompoundSlotValue(const AxisKeys& keys, std::uint8_t compound)
{
    return compound == LegacyCompoundSlots(keys) ? std::wstring{} : std::to_wstring(compound);
}

// NEW: Optimized saving using streams instead of slow WritePrivateProfileString
static bool Profile_SaveIni_Internal(const wchar_t* path)
{
    std::wofstream f(path, std::ios::out | std::ios::trunc);
    if (!f.is_open()) return false;

    f << L"[HallJoyPersistence]\n";
    f << L"SchemaVersion=1\n";
    f << L"Kind=Bindings\n\n";

    f << L"[General]\n";
    f << L"Pads=" << BINDINGS_MAX_GAMEPADS << L"\n\n";

    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
    {
        const int padNum = pad + 1;

        const auto writeSide = [&](const std::wstring& base, const AxisKeys& keys, std::uint8_t compound) {
            f << base << L"=" << keys[0] << L"\n";
            for (std::size_t i = 1; i < keys.size(); ++i)
                if (keys[i]) f << base << (i + 1) << L"=" << keys[i] << L"\n";
            const auto value = CompoundSlotValue(keys, compound);
            if (!value.empty()) f << base << L"_Compound=" << value << L"\n";
        };
        f << L"[Pad" << padNum << L"_Axes]\n";
        for (int a = 0; a < 4; ++a) {
            const auto axis = Bindings_GetAxisForPad(pad, static_cast<Axis>(a));
            const std::wstring name(kAxes[a]);
            writeSide(name + L"_Minus", axis.minusHids, axis.minusCompound);
            writeSide(name + L"_Plus", axis.plusHids, axis.plusCompound);
        }
        f << L"\n";

        f << L"[Pad" << padNum << L"_Triggers]\n";
        std::uint8_t compound = 0;
        const auto left = Bindings_GetTriggerKeysForPad(pad, Trigger::LT, &compound);
        writeSide(L"LT", left, compound);
        const auto right = Bindings_GetTriggerKeysForPad(pad, Trigger::RT, &compound);
        writeSide(L"RT", right, compound);
        f << L"\n";

        // [PadN_Buttons]
        f << L"[Pad" << padNum << L"_Buttons]\n";
        auto wBtn = [&](GameButton b, const wchar_t* name)
            {
                std::wstring csv = MaskToCsvForPad(pad, b);
                f << name << L"=" << csv << L"\n";
            };

        wBtn(GameButton::A, L"A");
        wBtn(GameButton::B, L"B");
        wBtn(GameButton::X, L"X");
        wBtn(GameButton::Y, L"Y");
        wBtn(GameButton::LB, L"LB");
        wBtn(GameButton::RB, L"RB");
        wBtn(GameButton::Back, L"Back");
        wBtn(GameButton::Start, L"Start");
        wBtn(GameButton::Guide, L"Guide");
        wBtn(GameButton::LS, L"LS");
        wBtn(GameButton::RS, L"RS");

        wBtn(GameButton::DpadUp, L"DpadUp");
        wBtn(GameButton::DpadDown, L"DpadDown");
        wBtn(GameButton::DpadLeft, L"DpadLeft");
        wBtn(GameButton::DpadRight, L"DpadRight");
        f << L"\n";
    }

    f << L"[Midi]\n";
    const auto midi = halljoy::midi::Get();
    WriteMidiProfile(*midi, [&](const wchar_t*, const wchar_t* key, const std::wstring& value) {
        if (!value.empty()) f << key << L"=" << value << L"\n";
        return true;
    });
    f.flush();
    if (!f.good())
    {
        f.close();
        return false;
    }
    f.close();
    return !f.fail();
}

namespace
{
    bool ProfileTransactionWrite(const wchar_t* temporaryPath, void*, DWORD* errorOut)
    {
        if (Profile_SaveIni_Internal(temporaryPath))
            return true;
        if (errorOut)
        {
            const DWORD error = GetLastError();
            *errorOut = error != ERROR_SUCCESS ? error : ERROR_WRITE_FAULT;
        }
        return false;
    }

    bool ProfileTransactionValidate(const wchar_t* temporaryPath, void*, DWORD* errorOut)
    {
        wchar_t schema[32]{};
        wchar_t kind[32]{};
        wchar_t pads[32]{};
        wchar_t firstAxis[32]{};
        GetPrivateProfileStringW(L"HallJoyPersistence", L"SchemaVersion", L"{missing}", schema, (DWORD)_countof(schema), temporaryPath);
        GetPrivateProfileStringW(L"HallJoyPersistence", L"Kind", L"{missing}", kind, (DWORD)_countof(kind), temporaryPath);
        GetPrivateProfileStringW(L"General", L"Pads", L"{missing}", pads, (DWORD)_countof(pads), temporaryPath);
        GetPrivateProfileStringW(L"Pad1_Axes", L"LX_Minus", L"{missing}", firstAxis, (DWORD)_countof(firstAxis), temporaryPath);

        BindingsSnapshot parsed;
        std::uint32_t parsedPads = 0;
        const bool ok = Profile_PrepareIni(temporaryPath, parsed) && wcscmp(schema, L"1") == 0 &&
            wcscmp(kind, L"Bindings") == 0 &&
            halljoy::ini::Unsigned(pads, BINDINGS_MAX_GAMEPADS, parsedPads) &&
            parsedPads == BINDINGS_MAX_GAMEPADS &&
            wcscmp(firstAxis, L"{missing}") != 0;
        if (!ok && errorOut) *errorOut = ERROR_INVALID_DATA;
        return ok;
    }
}

bool Profile_SaveIni(const wchar_t* path)
{
    if (!path || !*path) return false;
    const auto result = IniUtil_SaveAtomic(path, ProfileTransactionWrite, ProfileTransactionValidate, nullptr);
    if (!result.Succeeded())
    {
        IniUtil_ReportSaveFailure(L"bindings", path, result);
        return false;
    }
    return true;
}


namespace {
constexpr const wchar_t* kButtons[] = {L"A", L"B", L"X", L"Y", L"LB", L"RB",
    L"Back", L"Start", L"Guide", L"LS", L"RS", L"DpadUp", L"DpadDown", L"DpadLeft", L"DpadRight"};
bool ReadCode(const wchar_t* path, const wchar_t* section, const wchar_t* key,
    uint16_t& code, bool required, bool& recognized) {
    std::wstring value;
    if (!halljoy::ini::Read(path, section, key, value)) return false;
    if (value.empty()) { code = 0; return !required; }
    recognized = true;
    std::uint32_t parsed = 0;
    if (!halljoy::ini::Unsigned(value, static_cast<std::uint32_t>(halljoy::keycode::kCount - 1), parsed))
        return false;
    code = static_cast<uint16_t>(parsed); return true;
}
// The first key stays in the legacy entry (e.g. LT or LX_Plus).
// Numbered entries 2..8 add keys. The resulting list is compact and unique.
bool ReadAnalogKeys(const wchar_t* path, const wchar_t* section, const std::wstring& base,
    bool required, bool& recognized, AxisKeys& out) {
    uint16_t first = 0;
    if (!ReadCode(path, section, base.c_str(), first, required, recognized)) return false;
    AxisKeys keys{};
    std::size_t count = 0;
    const auto push = [&](uint16_t hid) {
        if (!hid || std::find(keys.begin(), keys.begin() + count, hid) != keys.begin() + count) return true;
        if (count >= keys.size()) return false;
        keys[count++] = hid;
        return true;
    };
    if (!push(first)) return false;
    for (int i = 2; i <= BINDINGS_MAX_AXIS_KEYS; ++i) {
        const auto key = base + std::to_wstring(i);
        wchar_t presence[32]{};
        GetPrivateProfileStringW(section, key.c_str(), L"{missing}", presence, 32, path);
        if (wcscmp(presence, L"{missing}") == 0) continue;
        uint16_t hid = 0;
        if (!ReadCode(path, section, key.c_str(), hid, false, recognized) || !push(hid)) return false;
    }
    out = keys;
    return true;
}

bool ReadAnalogSide(const wchar_t* path, const wchar_t* section, const std::wstring& base,
    bool required, bool& recognized, AxisKeys& keys, std::uint8_t& compound) {
    if (!ReadAnalogKeys(path, section, base, required, recognized, keys)) return false;
    std::wstring value;
    if (!halljoy::ini::Read(path, section, (base + L"_Compound").c_str(), value)) return false;
    if (value.empty()) {
        compound = LegacyCompoundSlots(keys);
        return true;
    }

    std::uint32_t slots = 0;
    for (std::size_t i = 0; i < keys.size(); ++i)
        if (keys[i]) slots |= 1u << i;
    std::uint32_t parsed = 0;
    if (!halljoy::ini::Unsigned(value, slots, parsed) || (parsed & ~slots)) return false;
    compound = static_cast<std::uint8_t>(parsed);
    return true;
}

// Writes every key slot of the action; unused extra slots are written empty
// so a stale extra key from an earlier file can never survive.
template <class Put>
bool PutAnalogKeys(const std::wstring& section, const std::wstring& base, const AxisKeys& keys, Put&& put) {
    bool ok = put(section, base, std::to_wstring(keys[0]));
    for (std::size_t i = 1; i < keys.size(); ++i)
        ok &= put(section, base + std::to_wstring(i + 1), keys[i] ? std::to_wstring(keys[i]) : std::wstring{});
    return ok;
}

template <class Put>
bool PutAnalogSide(const std::wstring& section, const std::wstring& base,
    const AxisKeys& keys, std::uint8_t compound, const Put& put) {
    const bool keysOk = PutAnalogKeys(section, base, keys, put);
    const bool groupOk = put(section, base + L"_Compound", CompoundSlotValue(keys, compound));
    return keysOk && groupOk;
}

bool ParseCodes(const std::wstring& text,
    std::array<uint64_t, halljoy::keycode::kMaskChunkCount>& mask) {
    std::size_t pos = 0;
    while (pos < text.size()) {
        const auto begin = text.find_first_not_of(L",; \t\r\n", pos);
        if (begin == std::wstring::npos) break;
        auto end = text.find_first_of(L",; \t\r\n", begin);
        if (end == std::wstring::npos) end = text.size();
        std::uint32_t code = 0;
        if (!halljoy::ini::Unsigned(std::wstring_view(text).substr(begin, end-begin),
                static_cast<std::uint32_t>(halljoy::keycode::kCount - 1), code) || !code)
            return false;
        mask[code / 64] |= uint64_t{1} << (code % 64);
        pos = end;
    }
    return true;
}
}

bool Profile_PrepareIni(const wchar_t* path, BindingsSnapshot& out) {
    halljoy::ini::ReadFile file(path);
    if (!file) return false;
    // The read lease covers both gamepad and MIDI data.
    halljoy::ini::ReadSnapshot snapshot(path);
#if defined(HALLJOY_RUST_MAPPING)
    HallJoyMappingConfigV1 pads[BINDINGS_MAX_GAMEPADS]{};
    static_assert(BINDINGS_MAX_GAMEPADS==4 && BINDINGS_MAX_AXIS_KEYS==HALLJOY_MAPPING_SIDE_CAPACITY &&
                  halljoy::keycode::kMaskChunkCount==HALLJOY_MAPPING_MASK_CHUNKS);
    if(!snapshot.Load(file,pads))return false;
#endif
    std::wstring schema, kind, bundle;
    if (!halljoy::ini::Read(path, L"HallJoyPersistence", L"SchemaVersion", schema) ||
        !halljoy::ini::Read(path, L"HallJoyPersistence", L"Kind", kind) ||
        !halljoy::ini::Read(path, L"HallJoyProfile", L"BundleVersion", bundle)) return false;
    const bool bundled = !bundle.empty();
    if (bundled && bundle != L"1") return false;
    if (!schema.empty() || !kind.empty()) {
        if (schema != L"1" || (bundled ? (kind != L"Settings" && kind != L"ProfileSettings")
            : kind != L"Bindings")) return false;
    } else if (bundled) return false;
    BindingsSnapshot candidate{};
#if defined(HALLJOY_RUST_MAPPING)
    const bool recognized=true;
    for (int p=0;p<BINDINGS_MAX_GAMEPADS;++p) {
        const auto& pad=pads[p];
        for (int side=0;side<HALLJOY_MAPPING_SIDES;++side) {
            auto& axis = candidate.axes[p][side < 8 ? side / 2 : 0];
            auto& keys = side >= 8 ? candidate.triggers[p][side-8] : side % 2 ? axis.plusHids : axis.minusHids;
            auto& mask = side >= 8 ? candidate.triggerCompound[p][side-8] : side % 2 ? axis.plusCompound : axis.minusCompound;
            for (std::size_t k=0;k<keys.size();++k) {
                const auto encoded = pad.sides[side][k];
                keys[k] = encoded & ~HALLJOY_MAPPING_COMPOUND_KEY;
                if (encoded & HALLJOY_MAPPING_COMPOUND_KEY) mask |= static_cast<std::uint8_t>(1u << k);
            }
        }
        for (int i=0;i<15;++i)
            std::copy_n(pad.button_masks[i],HALLJOY_MAPPING_MASK_CHUNKS,candidate.buttons[p][i].begin());
    }
#else
    bool recognized = false;
    for (int p=0; p<BINDINGS_MAX_GAMEPADS; ++p) {
        const auto prefix = L"Pad" + std::to_wstring(p+1);
        const auto axes = prefix + L"_Axes", triggers = prefix + L"_Triggers", buttons = prefix + L"_Buttons";
        for (const auto* section : {axes.c_str(), triggers.c_str(), buttons.c_str()}) {
            wchar_t probe[4]{};
            const bool present = GetPrivateProfileSectionW(section, probe, 4, path) > 0;
            if (bundled && !present) return false;
        }
        for (int a=0; a<4; ++a) {
            auto& binding = candidate.axes[p][a];
            const std::wstring name(kAxes[a]);
            if (!ReadAnalogSide(path, axes.c_str(), name + L"_Minus", bundled, recognized, binding.minusHids, binding.minusCompound) ||
                !ReadAnalogSide(path, axes.c_str(), name + L"_Plus", bundled, recognized, binding.plusHids, binding.plusCompound)) return false;
        }
        if (!ReadAnalogSide(path, triggers.c_str(), L"LT", bundled, recognized,
                candidate.triggers[p][0], candidate.triggerCompound[p][0]) ||
            !ReadAnalogSide(path, triggers.c_str(), L"RT", bundled, recognized,
                candidate.triggers[p][1], candidate.triggerCompound[p][1])) return false;
        for (int b=0; b<15; ++b) {
            wchar_t presence[32]{};
            GetPrivateProfileStringW(buttons.c_str(), kButtons[b], L"{missing}", presence, 32, path);
            const bool present = wcscmp(presence, L"{missing}") != 0;
            if (bundled && !present) return false;
            recognized |= present;
            std::wstring codes;
            if (!halljoy::ini::Read(path, buttons.c_str(), kButtons[b], codes) ||
                !ParseCodes(codes, candidate.buttons[p][b])) return false;
        }
    }
#endif
    auto midi = std::make_shared<halljoy::midi::Profile>();
    if (!recognized || !ReadMidiProfile(path, *midi)) return false;
    candidate.midi = std::move(midi);
    out = candidate;
    return true;
}

bool Profile_LoadIni(const wchar_t* path) {
    BindingsSnapshot candidate{};
    if (!Profile_PrepareIni(path, candidate)) return false;
    halljoy::profile_runtime::CommitLease commit;
    if (!commit) return false;
    Bindings_Apply(candidate);
    return true;
}

// Writes into the caller-owned temporary settings file: one atomic replacement
// commits settings and bindings together. Never truncates or replaces the file.
bool Profile_WriteBindingsSections(const wchar_t* path) {
    const auto midi = halljoy::midi::Get();
    bool midiOk = halljoy::ini::WriteBatch::Put(L"Midi", nullptr, nullptr, path) != FALSE;
    midiOk &= WriteMidiProfile(*midi, [&](const wchar_t* section, const wchar_t* key, const std::wstring& value) {
        return halljoy::ini::WriteBatch::Put(section, key, value.c_str(), path) != FALSE;
    });
    bool ok = halljoy::ini::WriteBatch::Put(L"HallJoyProfile", L"BundleVersion", L"1", path) != FALSE;
    const auto pads = std::to_wstring(BINDINGS_MAX_GAMEPADS);
    ok &= halljoy::ini::WriteBatch::Put(L"General", L"Pads", pads.c_str(), path) != FALSE;
    for (int p=0; p<BINDINGS_MAX_GAMEPADS; ++p) {
        const auto prefix = L"Pad" + std::to_wstring(p+1);
        const auto axes = prefix + L"_Axes", triggers = prefix + L"_Triggers", buttons = prefix + L"_Buttons";
        const auto put = [&](const std::wstring& section, const std::wstring& key, const std::wstring& value) {
            return halljoy::ini::WriteBatch::Put(section.c_str(), key.c_str(), value.c_str(), path) != FALSE;
        };
        for (int a=0; a<4; ++a) {
            const auto binding = Bindings_GetAxisForPad(p, static_cast<Axis>(a));
            const std::wstring name(kAxes[a]);
            ok &= PutAnalogSide(axes, name + L"_Minus", binding.minusHids, binding.minusCompound, put);
            ok &= PutAnalogSide(axes, name + L"_Plus", binding.plusHids, binding.plusCompound, put);
        }
        std::uint8_t compound = 0;
        const auto left = Bindings_GetTriggerKeysForPad(p, Trigger::LT, &compound);
        ok &= PutAnalogSide(triggers, L"LT", left, compound, put);
        const auto right = Bindings_GetTriggerKeysForPad(p, Trigger::RT, &compound);
        ok &= PutAnalogSide(triggers, L"RT", right, compound, put);
        for (int b=0; b<15; ++b)
            ok &= halljoy::ini::WriteBatch::Put(buttons.c_str(), kButtons[b],
                MaskToCsvForPad(p, static_cast<GameButton>(b)).c_str(), path) != FALSE;
    }
    return ok && midiOk;
}

bool Profile_WriteBindingsSnapshot(const wchar_t* path, const BindingsSnapshot& snapshot) {
    auto put = [&](const std::wstring& section, const wchar_t* key, const std::wstring& value) {
        return WritePrivateProfileStringW(section.c_str(), key, value.c_str(), path) != FALSE;
    };
    bool ok = WritePrivateProfileStringW(L"Midi", nullptr, nullptr, path) != FALSE;
    ok &= WriteMidiProfile(*snapshot.midi, [&](const wchar_t* section, const wchar_t* key, const std::wstring& value) {
        return put(section, key, value);
    });
    ok &= put(L"HallJoyProfile", L"BundleVersion", L"1");
    ok &= put(L"General", L"Pads", std::to_wstring(BINDINGS_MAX_GAMEPADS));
    for (int p=0; p<BINDINGS_MAX_GAMEPADS; ++p) {
        const auto prefix = L"Pad" + std::to_wstring(p+1);
        const auto axes = prefix + L"_Axes", triggers = prefix + L"_Triggers", buttons = prefix + L"_Buttons";
        const auto write = [&](const std::wstring& section, const std::wstring& key, const std::wstring& value) {
            return put(section, key.c_str(), value);
        };
        for (int a=0; a<4; ++a) {
            const auto& binding = snapshot.axes[p][a];
            const std::wstring name(kAxes[a]);
            ok &= PutAnalogSide(axes, name + L"_Minus", binding.minusHids, binding.minusCompound, write);
            ok &= PutAnalogSide(axes, name + L"_Plus", binding.plusHids, binding.plusCompound, write);
        }
        ok &= PutAnalogSide(triggers, L"LT", snapshot.triggers[p][0], snapshot.triggerCompound[p][0], write);
        ok &= PutAnalogSide(triggers, L"RT", snapshot.triggers[p][1], snapshot.triggerCompound[p][1], write);
        for (int b=0; b<15; ++b) {
            std::wstring csv;
            const auto& mask = snapshot.buttons[p][b];
            for (std::size_t chunk=0; chunk<mask.size(); ++chunk)
                for (unsigned bit=0; bit<64; ++bit)
                    if (mask[chunk] & (uint64_t{1} << bit)) {
                        if (!csv.empty()) csv += L",";
                        csv += std::to_wstring(chunk*64 + bit);
                    }
            ok &= put(buttons, kButtons[b], csv);
        }
    }
    return ok;
}
