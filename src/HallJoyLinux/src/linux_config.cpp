#include "linux_config.h"

#include <algorithm>

#include "ini_file.h"

namespace halljoy::linux_port
{
namespace
{
constexpr const char* kAxisNames[] = { "LX", "LY", "RX", "RY" };
constexpr const char* kButtonNames[] = { "A", "B", "X", "Y", "LB", "RB", "Back", "Start", "Guide",
    "LS", "RS", "DpadUp", "DpadDown", "DpadLeft", "DpadRight" };
static_assert(std::size(kButtonNames) == 15);

bool ReadCode(const std::string& text, std::uint16_t& code)
{
    if (text.empty())
    {
        code = 0;
        return true;
    }
    unsigned parsed = 0;
    if (!ParseUnsigned(text, static_cast<unsigned>(keycode::kCount - 1), parsed)) return false;
    code = static_cast<std::uint16_t>(parsed);
    return true;
}

// Same rule as the Windows loader: the first key lives in "LX_Plus", extra keys
// in "LX_Plus2".."LX_Plus8"; the list is compacted and de-duplicated.
bool ReadAnalogKeys(const IniFile& ini, const std::string& section, const std::string& base,
    bool& found, AxisKeys& out)
{
    AxisKeys keys{};
    std::size_t count = 0;
    for (int i = 1; i <= BINDINGS_MAX_AXIS_KEYS; ++i)
    {
        const std::string key = i == 1 ? base : base + std::to_string(i);
        const auto value = ini.Get(section, key);
        if (!value) continue;
        found = true;
        std::uint16_t code = 0;
        if (!ReadCode(*value, code)) return false;
        if (!code || std::find(keys.begin(), keys.begin() + count, code) != keys.begin() + count) continue;
        if (count >= keys.size()) return false;
        keys[count++] = code;
    }
    out = keys;
    return true;
}

bool ParseButtonCodes(const std::string& text, std::array<std::uint64_t, keycode::kMaskChunkCount>& mask)
{
    std::size_t pos = 0;
    const char* separators = ",; \t\r\n";
    while (pos < text.size())
    {
        const auto begin = text.find_first_not_of(separators, pos);
        if (begin == std::string::npos) break;
        auto end = text.find_first_of(separators, begin);
        if (end == std::string::npos) end = text.size();
        unsigned code = 0;
        if (!ParseUnsigned(text.substr(begin, end - begin), static_cast<unsigned>(keycode::kCount - 1), code) || !code)
            return false;
        mask[code / 64] |= std::uint64_t{ 1 } << (code % 64);
        pos = end;
    }
    return true;
}

float Clamp01(float value)
{
    return std::clamp(value, 0.0f, 1.0f);
}
}

void ResetToDefaults()
{
    KeySettings_ClearAll();
    BindingsSnapshot empty{};
    Bindings_Apply(empty);
    // Same as Backend first-run defaults on Windows (backend.cpp).
    Bindings_SetAxisMinusForPad(0, Axis::LX, 4);  // A
    Bindings_SetAxisPlusForPad(0, Axis::LX, 7);   // D
    Bindings_SetAxisMinusForPad(0, Axis::LY, 22); // S
    Bindings_SetAxisPlusForPad(0, Axis::LY, 26);  // W
}

bool LoadBindings(const IniFile& ini, bool& foundAny, std::string& error)
{
    BindingsSnapshot candidate{};
    foundAny = false;
    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
    {
        const std::string prefix = "Pad" + std::to_string(pad + 1);
        const std::string axes = prefix + "_Axes";
        const std::string triggers = prefix + "_Triggers";
        const std::string buttons = prefix + "_Buttons";
        for (int axis = 0; axis < 4; ++axis)
        {
            const std::string name = kAxisNames[axis];
            if (!ReadAnalogKeys(ini, axes, name + "_Minus", foundAny, candidate.axes[pad][axis].minusHids) ||
                !ReadAnalogKeys(ini, axes, name + "_Plus", foundAny, candidate.axes[pad][axis].plusHids))
            {
                error = "invalid key code in [" + axes + "] " + name;
                return false;
            }
        }
        if (!ReadAnalogKeys(ini, triggers, "LT", foundAny, candidate.triggers[pad][0]) ||
            !ReadAnalogKeys(ini, triggers, "RT", foundAny, candidate.triggers[pad][1]))
        {
            error = "invalid key code in [" + triggers + "]";
            return false;
        }
        for (int button = 0; button < 15; ++button)
        {
            const auto value = ini.Get(buttons, kButtonNames[button]);
            if (!value) continue;
            foundAny = true;
            if (!ParseButtonCodes(*value, candidate.buttons[pad][button]))
            {
                error = std::string("invalid key list in [") + buttons + "] " + kButtonNames[button];
                return false;
            }
        }
    }
    if (foundAny) Bindings_Apply(candidate);
    return true;
}

int LoadKeyCurves(const IniFile& ini)
{
    int count = 0;
    for (const std::string& key : ini.Keys("KeyDeadzone"))
    {
        // Keys look like "<hid>_Use"; every curve field shares the HID prefix.
        const auto underscore = key.find('_');
        if (underscore == std::string::npos || key.substr(underscore) != "_use") continue;
        unsigned hid = 0;
        if (!ParseUnsigned(key.substr(0, underscore), static_cast<unsigned>(keycode::kCount - 1), hid) || !hid)
            continue;
        const std::string p = std::to_string(hid);
        KeyDeadzone ks{};
        ks.useUnique = ini.GetInt("KeyDeadzone", p + "_Use", 0) != 0;
        ks.separateBindingCurves = ini.GetInt("KeyDeadzone", p + "_SeparateBindings", 0) != 0;
        ks.useUniqueButtonThreshold = ini.GetInt("KeyDeadzone", p + "_ButtonUse", 0) != 0;
        ks.buttonPressThreshold = ini.GetMilli("KeyDeadzone", p + "_ButtonThreshold", 0.10f);
        ks.invert = ini.GetInt("KeyDeadzone", p + "_Inv", 0) != 0;
        ks.curveMode = ini.GetInt("KeyDeadzone", p + "_Mode", 0) == 0 ? 0 : 1;
        ks.low = ini.GetMilli("KeyDeadzone", p + "_L", 0.08f);
        ks.high = ini.GetMilli("KeyDeadzone", p + "_H", 0.90f);
        ks.antiDeadzone = ini.GetMilli("KeyDeadzone", p + "_ADZ", 0.0f);
        ks.outputCap = ini.GetMilli("KeyDeadzone", p + "_Cap", 1.0f);
        ks.cp1_x = ini.GetMilli("KeyDeadzone", p + "_C1X", 0.38f);
        ks.cp1_y = ini.GetMilli("KeyDeadzone", p + "_C1Y", 0.33f);
        ks.cp2_x = ini.GetMilli("KeyDeadzone", p + "_C2X", 0.68f);
        ks.cp2_y = ini.GetMilli("KeyDeadzone", p + "_C2Y", 0.66f);
        ks.cp1_w = Clamp01(ini.GetMilli("KeyDeadzone", p + "_C1W", 1.0f));
        ks.cp2_w = Clamp01(ini.GetMilli("KeyDeadzone", p + "_C2W", 1.0f));
        if (!ks.useUnique && !ks.useUniqueButtonThreshold) continue;
        KeySettings_Set(static_cast<std::uint16_t>(hid), ks);
        ++count;
    }
    return count;
}

bool LoadConfig(const IniFile& ini, LinuxConfig& config, std::string& error)
{
    GlobalCurve& c = config.curve;
    c.low = ini.GetMilli("Input", "DeadzoneLow", c.low);
    c.high = ini.GetMilli("Input", "DeadzoneHigh", c.high);
    c.antiDeadzone = ini.GetMilli("Input", "AntiDeadzone", c.antiDeadzone);
    c.outputCap = ini.GetMilli("Input", "OutputCap", c.outputCap);
    c.cp1x = ini.GetMilli("Input", "Cp1X", c.cp1x);
    c.cp1y = ini.GetMilli("Input", "Cp1Y", c.cp1y);
    c.cp2x = ini.GetMilli("Input", "Cp2X", c.cp2x);
    c.cp2y = ini.GetMilli("Input", "Cp2Y", c.cp2y);
    c.cp1w = Clamp01(ini.GetMilli("Input", "Cp1W", c.cp1w));
    c.cp2w = Clamp01(ini.GetMilli("Input", "Cp2W", c.cp2w));
    c.curveMode = ini.GetInt("Input", "CurveMode", static_cast<int>(c.curveMode)) == 0 ? 0u : 1u;
    c.invert = ini.GetInt("Input", "Invert", c.invert ? 1 : 0) != 0;
    c.buttonPressThreshold = ini.GetMilli("Input", "ButtonPressThreshold", c.buttonPressThreshold);
    config.snappyJoystick = ini.GetInt("Input", "SnappyJoystick", config.snappyJoystick ? 1 : 0) != 0;
    config.lastKeyPriority = ini.GetInt("Input", "LastKeyPriority", config.lastKeyPriority ? 1 : 0) != 0;
    config.lastKeyPrioritySensitivity =
        ini.GetMilli("Input", "LastKeyPrioritySensitivity", config.lastKeyPrioritySensitivity);
    config.virtualGamepads =
        std::clamp(ini.GetInt("Main", "VirtualGamepads", config.virtualGamepads), 1, BINDINGS_MAX_GAMEPADS);

    config.pollHz = std::clamp(ini.GetInt("Linux", "PollHz", config.pollHz), 60, 8000);
    config.sdkLibrary = ini.GetString("Linux", "SdkLibrary", config.sdkLibrary);
    config.uinputDevice = ini.GetString("Linux", "UinputDevice", config.uinputDevice);

    bool found = false;
    if (!LoadBindings(ini, found, error)) return false;
    config.bindingsFromFile = config.bindingsFromFile || found;
    config.perKeyCurves += LoadKeyCurves(ini);
    return true;
}
}
