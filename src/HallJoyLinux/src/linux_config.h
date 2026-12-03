#pragma once

#include <array>
#include <string>

#include "analog_key_codes.h"
#include "bindings.h"
#include "key_settings.h"

namespace halljoy::linux_port
{
class IniFile;

// Global input settings, same meaning and defaults as the Windows [Input]
// section (fractions in 0..1; the files store them as milli-units).
struct GlobalCurve final
{
    float low = 0.08f;
    float high = 0.90f;
    float antiDeadzone = 0.0f;
    float outputCap = 1.0f;
    float cp1x = 0.38f, cp1y = 0.33f;
    float cp2x = 0.68f, cp2y = 0.66f;
    float cp1w = 1.0f, cp2w = 1.0f;
    unsigned curveMode = 1; // 0 = smooth (rational Bezier), 1 = linear segments
    bool invert = false;
    float buttonPressThreshold = 0.10f;
};

struct LinuxConfig final
{
    GlobalCurve curve{};
    int virtualGamepads = 1; // [Main] VirtualGamepads, 1..4
    bool snappyJoystick = false;
    bool lastKeyPriority = false;
    float lastKeyPrioritySensitivity = 0.12f;

    // [Linux] section, ignored by the Windows build.
    int pollHz = 1000;
    std::string sdkLibrary;   // empty: default dlopen search
    std::string uinputDevice; // empty: /dev/uinput

    // Profile shape after loading (for logging).
    bool bindingsFromFile = false;
    int perKeyCurves = 0;
};

// Loads one HallJoy INI. It may be a Windows settings file (HallJoy.ini), a
// bundled profile export, a bindings-only profile, or the Linux config; every
// section is optional. Bindings found in [PadN_*] replace the defaults, per-key
// curves from [KeyDeadzone] are applied through the shared KeySettings store.
bool LoadConfig(const IniFile& ini, LinuxConfig& config, std::string& error);

// Clears per-key curves and restores HallJoy's first-run bindings (WASD on the
// left stick of pad 1), identical to the Windows backend defaults.
void ResetToDefaults();

// Parses one bindings block from the file into the shared Bindings store.
// Returns false (and leaves the store untouched) on malformed values.
bool LoadBindings(const IniFile& ini, bool& foundAny, std::string& error);

int LoadKeyCurves(const IniFile& ini);
}
