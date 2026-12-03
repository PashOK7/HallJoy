// Unit tests for HallJoy for Linux: config/profile parsing, curves, mapping
// through the shared report builder, and uinput event translation.

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <linux/input.h>
#include <string>
#include <unistd.h>

#include "ini_file.h"
#include "input_curve.h"
#include "linux_config.h"
#include "mapping_engine.h"
#include "uinput_pad.h"

using namespace halljoy::linux_port;
using halljoy::controller::ButtonMask;
using halljoy::controller::ButtonV1;
using halljoy::controller::VirtualControllerFrameV1;

namespace
{
int g_failures = 0;
int g_checks = 0;

#define CHECK(condition)                                                                 \
    do                                                                                   \
    {                                                                                    \
        ++g_checks;                                                                      \
        if (!(condition))                                                                \
        {                                                                                \
            ++g_failures;                                                                \
            std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #condition); \
        }                                                                                \
    } while (0)

using Frames = std::array<VirtualControllerFrameV1, BINDINGS_MAX_GAMEPADS>;

bool Load(const std::string& text, LinuxConfig& config, MappingEngine& engine)
{
    config = {};
    ResetToDefaults();
    IniFile ini;
    std::string error;
    if (!ini.Parse(text) || !LoadConfig(ini, config, error))
    {
        std::fprintf(stderr, "load failed: %s\n", error.c_str());
        return false;
    }
    engine.Configure(config);
    return true;
}

Frames Tick(MappingEngine& engine, std::initializer_list<std::pair<std::uint16_t, float>> keys)
{
    std::vector<std::uint16_t> codes;
    std::vector<float> values;
    for (const auto& [code, value] : keys)
    {
        codes.push_back(code);
        values.push_back(value);
    }
    Frames frames{};
    engine.Tick(codes.data(), values.data(), static_cast<int>(codes.size()), frames);
    return frames;
}

void TestDefaults()
{
    LinuxConfig config;
    MappingEngine engine;
    CHECK(Load("", config, engine));
    CHECK(!config.bindingsFromFile);
    CHECK(engine.PadCount() == 1);
    // Linear default curve: full travel beyond DeadzoneHigh (0.90) -> full stick.
    auto frames = Tick(engine, { { 26, 1.0f } }); // W
    CHECK(frames[0].leftStickY == 32767);
    CHECK(frames[0].leftStickX == 0);
    frames = Tick(engine, { { 4, 1.0f } }); // A
    CHECK(frames[0].leftStickX == -32768);
    CHECK(frames[0].leftStickY == 0); // W released
    // Below the 0.08 deadzone nothing moves.
    frames = Tick(engine, { { 7, 0.05f } });
    CHECK(frames[0].leftStickX == 0);
    // Half travel is between the endpoints and strictly monotonic.
    const auto half = Tick(engine, { { 7, 0.5f } })[0].leftStickX;
    const auto more = Tick(engine, { { 7, 0.7f } })[0].leftStickX;
    CHECK(half > 0 && half < more && more < 32767);
    // Releasing everything returns to neutral.
    frames = Tick(engine, {});
    CHECK(frames[0].leftStickX == 0 && frames[0].leftStickY == 0 && frames[0].buttons == 0);
}

void TestWindowsProfile()
{
    // A bindings profile exactly as the Windows build writes it (CRLF).
    const std::string profile =
        "[HallJoyPersistence]\r\nSchemaVersion=1\r\nKind=Bindings\r\n\r\n"
        "[General]\r\nPads=4\r\n\r\n"
        "[Pad1_Axes]\r\nLX_Minus=4\r\nLX_Plus=7\r\nLY_Minus=22\r\nLY_Plus=26\r\nLY_Plus2=82\r\n"
        "RX_Minus=0\r\nRX_Plus=0\r\nRY_Minus=0\r\nRY_Plus=0\r\n\r\n"
        "[Pad1_Triggers]\r\nLT=20\r\nRT=8\r\n\r\n"
        "[Pad1_Buttons]\r\nA=44\r\nB=\r\nX=21,9\r\nY=\r\nLB=\r\nRB=\r\nBack=\r\nStart=40\r\nGuide=\r\n"
        "LS=\r\nRS=\r\nDpadUp=82\r\nDpadDown=\r\nDpadLeft=\r\nDpadRight=\r\n\r\n"
        "[Pad2_Axes]\r\nLX_Minus=80\r\nLX_Plus=79\r\n\r\n"
        "[Pad2_Triggers]\r\nLT=\r\nRT=\r\n\r\n"
        "[Pad2_Buttons]\r\nA=\r\n\r\n"
        "[Main]\r\nVirtualGamepads=2\r\n";
    LinuxConfig config;
    MappingEngine engine;
    CHECK(Load(profile, config, engine));
    CHECK(config.bindingsFromFile);
    CHECK(engine.PadCount() == 2);

    auto frames = Tick(engine, { { 20, 1.0f }, { 8, 0.5f } });
    CHECK(frames[0].leftTrigger == 255);
    CHECK(frames[0].rightTrigger > 0 && frames[0].rightTrigger < 255);

    frames = Tick(engine, { { 44, 0.3f }, { 9, 0.5f } });
    CHECK(frames[0].buttons == (ButtonMask(ButtonV1::South) | ButtonMask(ButtonV1::West)));

    // Up arrow is both an extra LY_Plus key and DpadUp on pad 1.
    frames = Tick(engine, { { 82, 1.0f } });
    CHECK(frames[0].leftStickY == 32767);
    CHECK((frames[0].buttons & ButtonMask(ButtonV1::DpadUp)) != 0);

    // Pad 2 owns the left/right arrows; pad 1 does not react.
    frames = Tick(engine, { { 79, 1.0f } });
    CHECK(frames[1].leftStickX == 32767);
    CHECK(frames[0].leftStickX == 0);

    // A button below the press threshold (0.10 after the curve) is not pressed.
    frames = Tick(engine, { { 44, 0.09f } });
    CHECK(frames[0].buttons == 0);
}

void TestUtf16File()
{
    const std::string text = "[Pad1_Buttons]\r\nA=44\r\n";
    std::string bytes = "\xFF\xFE";
    for (char c : text)
    {
        bytes += c;
        bytes += '\0';
    }
    char path[] = "/tmp/halljoy-test-XXXXXX";
    const int fd = mkstemp(path);
    CHECK(fd >= 0);
    CHECK(write(fd, bytes.data(), bytes.size()) == static_cast<ssize_t>(bytes.size()));
    close(fd);
    IniFile ini;
    std::string error;
    CHECK(ini.Load(path, error));
    CHECK(ini.Get("pad1_buttons", "a").value_or("") == "44");
    unlink(path);
}

void TestCurves()
{
    InputCurves::Definition linear{};
    linear.x0 = 0.1f; linear.y0 = 0.0f;
    linear.x1 = 0.4f; linear.y1 = 0.3f;
    linear.x2 = 0.7f; linear.y2 = 0.6f;
    linear.x3 = 1.0f; linear.y3 = 1.0f;
    linear.mode = 1;
    linear = InputCurves::Normalize(linear);
    CHECK(InputCurves::Evaluate(linear, 0.05f) == 0.0f);
    CHECK(std::fabs(InputCurves::Evaluate(linear, 0.4f) - 0.3f) < 1e-4f);
    CHECK(std::fabs(InputCurves::Evaluate(linear, 0.85f) - 0.8f) < 1e-4f);
    linear.invert = true;
    CHECK(InputCurves::Evaluate(linear, 0.0f) == 1.0f);

    InputCurves::Definition smooth = linear;
    smooth.invert = false;
    smooth.mode = 0;
    float previous = 0.0f;
    for (int i = 0; i <= 100; ++i)
    {
        const float value = InputCurves::Evaluate(smooth, i / 100.0f);
        CHECK(value >= previous - 1e-4f);
        previous = value;
    }

    // Per-key curve from [KeyDeadzone]: W gets a large deadzone.
    LinuxConfig config;
    MappingEngine engine;
    CHECK(Load("[KeyDeadzone]\n26_Use=1\n26_Mode=1\n26_L=500\n26_H=900\n", config, engine));
    CHECK(config.perKeyCurves == 1);
    CHECK(Tick(engine, { { 26, 0.45f } })[0].leftStickY == 0);  // inside W's own deadzone
    CHECK(Tick(engine, { { 22, 0.45f } })[0].leftStickY < 0);   // S still uses the global curve
}

void TestInvertedGlobalCurve()
{
    LinuxConfig config;
    MappingEngine engine;
    CHECK(Load("[Input]\nInvert=1\n[Pad1_Triggers]\nLT=20\n", config, engine));
    // With invert, an untouched bound key reads as fully pressed (Windows does the same)...
    auto frames = Tick(engine, {});
    CHECK(frames[0].leftTrigger == 255);
    // ...opposite stick keys are both "pressed" and cancel out...
    CHECK(frames[0].leftStickX == 0);
    // ...and pressing the key releases it.
    frames = Tick(engine, { { 20, 1.0f } });
    CHECK(frames[0].leftTrigger == 0);
}

void TestMalformedProfile()
{
    LinuxConfig config;
    MappingEngine engine;
    ResetToDefaults();
    IniFile ini;
    std::string error;
    CHECK(ini.Parse("[Pad1_Buttons]\nA=44,notakey\n"));
    CHECK(!LoadConfig(ini, config, error));
    CHECK(!error.empty());
    CHECK(ini.Parse("[Pad1_Axes]\nLX_Plus=99999\n"));
    CHECK(!LoadConfig(ini, config, error));
}

std::int32_t FindValue(const std::vector<PadEvent>& events, std::uint16_t type, std::uint16_t code, bool& found)
{
    for (const PadEvent& event : events)
        if (event.type == type && event.code == code)
        {
            found = true;
            return event.value;
        }
    found = false;
    return 0;
}

void TestTranslation()
{
    std::vector<PadEvent> events;
    VirtualControllerFrameV1 neutral{};
    TranslateFrame(neutral, neutral, false, events);
    CHECK(events.empty());

    TranslateFrame(neutral, neutral, true, events);
    CHECK(events.size() == 8 + 11 + 1); // 8 axes, 11 buttons, SYN
    CHECK(events.back().type == EV_SYN);

    VirtualControllerFrameV1 frame{};
    frame.leftStickY = 32767;  // XInput up
    frame.rightStickY = -32768; // XInput down
    frame.leftTrigger = 200;
    frame.buttons = ButtonMask(ButtonV1::South) | ButtonMask(ButtonV1::West) | ButtonMask(ButtonV1::North) |
        ButtonMask(ButtonV1::DpadUp) | ButtonMask(ButtonV1::DpadLeft) | ButtonMask(ButtonV1::DpadRight);
    TranslateFrame(neutral, frame, false, events);
    bool found = false;
    CHECK(FindValue(events, EV_ABS, ABS_Y, found) == -32768 && found);  // Linux up is negative
    CHECK(FindValue(events, EV_ABS, ABS_RY, found) == 32767 && found);
    CHECK(FindValue(events, EV_ABS, ABS_Z, found) == 200 && found);
    CHECK(FindValue(events, EV_KEY, BTN_A, found) == 1 && found);
    CHECK(FindValue(events, EV_KEY, BTN_X, found) == 1 && found); // Xbox X (west) like xpad
    CHECK(FindValue(events, EV_KEY, BTN_Y, found) == 1 && found); // Xbox Y (north) like xpad
    CHECK(FindValue(events, EV_ABS, ABS_HAT0Y, found) == -1 && found);
    FindValue(events, EV_ABS, ABS_HAT0X, found);
    CHECK(!found); // left+right cancel, unchanged from neutral
    FindValue(events, EV_ABS, ABS_X, found);
    CHECK(!found); // only changes are emitted
    CHECK(events.back().type == EV_SYN && events.back().code == SYN_REPORT);
}
}

int main()
{
    TestDefaults();
    TestWindowsProfile();
    TestUtf16File();
    TestCurves();
    TestInvertedGlobalCurve();
    TestMalformedProfile();
    TestTranslation();
    if (g_failures)
    {
        std::fprintf(stderr, "%d of %d checks failed\n", g_failures, g_checks);
        return 1;
    }
    std::printf("all %d checks passed\n", g_checks);
    return 0;
}
