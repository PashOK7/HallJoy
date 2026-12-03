// HallJoy for Linux: analog keyboard -> virtual Xbox 360 gamepad.
//
// Input comes from the Wooting Analog SDK (any keyboard that has an SDK
// plugin), output goes to /dev/uinput. Bindings, curves and the report
// builder are the same source files the Windows build uses.

#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <time.h>
#include <unistd.h>
#include <vector>

#include "ini_file.h"
#include "linux_config.h"
#include "mapping_engine.h"
#include "uinput_pad.h"
#include "version.h"
#include "wooting_sdk.h"

using namespace halljoy::linux_port;

namespace
{
std::atomic<bool> g_stop{false};
std::atomic<bool> g_reload{false};

void OnSignal(int signal)
{
    if (signal == SIGHUP)
        g_reload.store(true);
    else
        g_stop.store(true);
}

struct Options
{
    std::vector<std::string> configs;
    bool listKeys = false;
    bool printFrames = false;
    bool checkOnly = false;
    bool verbose = false;
};

void PrintUsage(const char* program)
{
    std::printf("Usage: %s [options]\n"
                "\n"
                "Maps an analog (Hall effect) keyboard to virtual Xbox 360 gamepads.\n"
                "\n"
                "Options:\n"
                "  -c, --config FILE   Load a HallJoy INI (repeatable; later files override).\n"
                "                      Accepts HallJoy.ini and profile exports from Windows.\n"
                "                      Default: $XDG_CONFIG_HOME/halljoy/halljoy.ini\n"
                "  -l, --list-keys     Print the HID codes of keys as you press them\n"
                "                      (to write bindings), no gamepad is created.\n"
                "  -p, --print         Print gamepad frames instead of creating gamepads\n"
                "                      (test bindings without /dev/uinput).\n"
                "  -n, --check         Load the configuration, print it and exit.\n"
                "  -v, --verbose       Log device and frame changes.\n"
                "  -V, --version       Print the version.\n"
                "  -h, --help          This help.\n"
                "\n"
                "Signals: SIGHUP reloads the configuration, SIGINT/SIGTERM exit.\n",
        program);
}

bool ParseOptions(int argc, char** argv, Options& options)
{
    for (int i = 1; i < argc; ++i)
    {
        const std::string arg = argv[i];
        if ((arg == "-c" || arg == "--config") && i + 1 < argc)
            options.configs.push_back(argv[++i]);
        else if (arg == "-l" || arg == "--list-keys")
            options.listKeys = true;
        else if (arg == "-p" || arg == "--print")
            options.printFrames = true;
        else if (arg == "-n" || arg == "--check")
            options.checkOnly = true;
        else if (arg == "-v" || arg == "--verbose")
            options.verbose = true;
        else if (arg == "-V" || arg == "--version")
        {
            std::printf("halljoy-linux %s\n", HALLJOY_VERSION_STRING_FULL);
            std::exit(0);
        }
        else if (arg == "-h" || arg == "--help")
        {
            PrintUsage(argv[0]);
            std::exit(0);
        }
        else
        {
            std::fprintf(stderr, "unknown option: %s\n", arg.c_str());
            PrintUsage(argv[0]);
            return false;
        }
    }
    return true;
}

std::string DefaultConfigPath()
{
    if (const char* xdg = std::getenv("XDG_CONFIG_HOME"); xdg && *xdg) return std::string(xdg) + "/halljoy/halljoy.ini";
    if (const char* home = std::getenv("HOME"); home && *home)
        return std::string(home) + "/.config/halljoy/halljoy.ini";
    return {};
}

bool LoadAll(const Options& options, LinuxConfig& config, MappingEngine& engine)
{
    config = LinuxConfig{};
    ResetToDefaults();
    std::vector<std::string> paths = options.configs;
    bool explicitPaths = !paths.empty();
    if (!explicitPaths)
    {
        const std::string fallback = DefaultConfigPath();
        if (!fallback.empty() && access(fallback.c_str(), R_OK) == 0) paths.push_back(fallback);
    }
    for (const std::string& path : paths)
    {
        IniFile ini;
        std::string error;
        if (!ini.Load(path, error) || !LoadConfig(ini, config, error))
        {
            std::fprintf(stderr, "halljoy: %s\n", error.c_str());
            return false;
        }
        std::fprintf(stderr, "halljoy: loaded %s\n", path.c_str());
    }
    if (paths.empty()) std::fprintf(stderr, "halljoy: no config file, using defaults (WASD -> left stick)\n");
    engine.Configure(config);
    return true;
}

void PrintConfig(const LinuxConfig& config, const MappingEngine& engine)
{
    const GlobalCurve& c = config.curve;
    std::printf("gamepads: %d\n", config.virtualGamepads);
    std::printf("curve: %s, deadzone %.3f..%.3f, output %.3f..%.3f, invert %s\n",
        c.curveMode == 0 ? "smooth" : "linear", c.low, c.high, c.antiDeadzone, c.outputCap, c.invert ? "yes" : "no");
    std::printf("button threshold: %.3f, snappy joystick: %s, last key priority: %s\n", c.buttonPressThreshold,
        config.snappyJoystick ? "on" : "off", config.lastKeyPriority ? "on" : "off");
    std::printf("bindings: %s, per-key curves: %d, bound keys:", config.bindingsFromFile ? "from file" : "defaults",
        config.perKeyCurves);
    for (std::uint16_t hid : engine.BoundKeys())
        std::printf(" %u", hid);
    std::printf("\npoll rate: %d Hz\n", config.pollHz);
}

void SleepUntil(timespec& deadline, long periodNs)
{
    deadline.tv_nsec += periodNs;
    while (deadline.tv_nsec >= 1000000000L)
    {
        deadline.tv_nsec -= 1000000000L;
        ++deadline.tv_sec;
    }
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &deadline, nullptr) == EINTR)
        if (g_stop.load()) break;
    timespec now{};
    clock_gettime(CLOCK_MONOTONIC, &now);
    // After a stall (suspend, debugger) restart the schedule instead of bursting.
    if (now.tv_sec > deadline.tv_sec + 1) deadline = now;
}

void PrintFrame(int pad, const halljoy::controller::VirtualControllerFrameV1& f)
{
    std::printf("pad %d: LX %6d LY %6d RX %6d RY %6d LT %3u RT %3u buttons 0x%04llx\n", pad + 1, f.leftStickX,
        f.leftStickY, f.rightStickX, f.rightStickY, f.leftTrigger, f.rightTrigger,
        static_cast<unsigned long long>(f.buttons));
    std::fflush(stdout);
}

int RunListKeys(WootingSdk& sdk, int pollHz)
{
    std::printf("Press keys (Ctrl+C to stop). Columns: HID code (decimal), depth.\n");
    std::array<std::uint16_t, 256> codes{};
    std::array<float, 256> values{};
    std::array<bool, 0x500> shown{};
    timespec deadline{};
    clock_gettime(CLOCK_MONOTONIC, &deadline);
    while (!g_stop.load())
    {
        const int count = sdk.ReadFullBuffer(codes.data(), values.data(), codes.size());
        std::array<bool, 0x500> now{};
        for (int i = 0; i < count; ++i)
        {
            if (codes[i] >= now.size() || values[i] < 0.05f) continue;
            now[codes[i]] = true;
            if (!shown[codes[i]]) std::printf("key %u  (0x%03X)  depth %.2f\n", codes[i], codes[i], values[i]);
        }
        shown = now;
        std::fflush(stdout);
        SleepUntil(deadline, 1000000000L / pollHz);
    }
    return 0;
}
}

int main(int argc, char** argv)
{
    Options options;
    if (!ParseOptions(argc, argv, options)) return 2;

    struct sigaction action
    {
    };
    action.sa_handler = OnSignal;
    sigemptyset(&action.sa_mask);
    sigaction(SIGINT, &action, nullptr);
    sigaction(SIGTERM, &action, nullptr);
    sigaction(SIGHUP, &action, nullptr);

    LinuxConfig config;
    MappingEngine engine;
    if (!LoadAll(options, config, engine)) return 1;
    if (options.checkOnly)
    {
        PrintConfig(config, engine);
        return 0;
    }

    WootingSdk sdk;
    std::string error;
    if (!sdk.Open(config.sdkLibrary, error))
    {
        std::fprintf(stderr, "halljoy: %s\n", error.c_str());
        return 1;
    }
    std::fprintf(stderr, "halljoy: Wooting Analog SDK ready, %d analog device(s) connected\n", sdk.ConnectedDevices());
    if (options.listKeys) return RunListKeys(sdk, config.pollHz);

    std::array<UinputPad, BINDINGS_MAX_GAMEPADS> pads;
    const auto createPads = [&]()
    {
        for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
            pads[pad].Destroy();
        for (int pad = 0; pad < engine.PadCount(); ++pad)
        {
            if (!pads[pad].Create(pad, config.uinputDevice, error))
            {
                std::fprintf(stderr, "halljoy: %s\n", error.c_str());
                return false;
            }
        }
        std::fprintf(stderr, "halljoy: %d virtual gamepad(s) created\n", engine.PadCount());
        return true;
    };
    if (!options.printFrames && !createPads()) return 1;
    std::array<halljoy::controller::VirtualControllerFrameV1, BINDINGS_MAX_GAMEPADS> printed{};
    bool printedAny = false;

    std::array<std::uint16_t, 256> codes{};
    std::array<float, 256> values{};
    std::array<halljoy::controller::VirtualControllerFrameV1, BINDINGS_MAX_GAMEPADS> frames{};
    timespec deadline{};
    clock_gettime(CLOCK_MONOTONIC, &deadline);
    auto lastRetry = std::chrono::steady_clock::now();
    int lastResult = 0;

    while (!g_stop.load())
    {
        if (g_reload.exchange(false))
        {
            const int previousPads = engine.PadCount();
            if (LoadAll(options, config, engine))
            {
                std::fprintf(stderr, "halljoy: configuration reloaded\n");
                if (!options.printFrames && engine.PadCount() != previousPads && !createPads()) return 1;
            }
        }

        int count = sdk.ReadFullBuffer(codes.data(), values.data(), codes.size());
        if (count < 0)
        {
            if (count != lastResult) std::fprintf(stderr, "halljoy: SDK read failed: %s\n", WootingResultName(count));
            lastResult = count;
            count = 0; // release everything while the keyboard is unavailable
            const auto now = std::chrono::steady_clock::now();
            if (now - lastRetry > std::chrono::seconds(2))
            {
                lastRetry = now;
                if (sdk.Reinitialise(error) && options.verbose)
                    std::fprintf(stderr, "halljoy: SDK re-initialised, %d device(s)\n", sdk.ConnectedDevices());
            }
        }
        else if (lastResult < 0)
        {
            std::fprintf(stderr, "halljoy: keyboard input restored\n");
            lastResult = 0;
        }

        engine.Tick(codes.data(), values.data(), count, frames);
        for (int pad = 0; pad < engine.PadCount(); ++pad)
        {
            if (options.printFrames)
            {
                if (!printedAny || !halljoy::controller::FramesEqual(printed[pad], frames[pad]))
                    PrintFrame(pad, frames[pad]);
                printed[pad] = frames[pad];
                continue;
            }
            if (!pads[pad].Submit(frames[pad], error))
            {
                std::fprintf(stderr, "halljoy: %s\n", error.c_str());
                g_stop.store(true);
                break;
            }
        }
        printedAny = true;
        SleepUntil(deadline, 1000000000L / config.pollHz);
    }

    for (UinputPad& pad : pads)
        pad.Destroy();
    std::fprintf(stderr, "halljoy: stopped\n");
    return 0;
}
