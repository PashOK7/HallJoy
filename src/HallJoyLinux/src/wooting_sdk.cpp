#include "wooting_sdk.h"

#include <dlfcn.h>

namespace halljoy::linux_port
{
namespace
{
// Values from wooting-analog-sdk.h v0.9.1 (bundled under
// src/HallJoyProject/third_party/WootingAnalogSDK091). Kept local so the
// Linux build does not depend on the SDK's C header being installed.
constexpr unsigned kKeycodeModeHid = 0;
constexpr int kResultOk = 1;
constexpr int kResultNoDevices = -1999;

template<typename Fn> bool Resolve(void* handle, const char* name, Fn& out, std::string& error)
{
    out = reinterpret_cast<Fn>(dlsym(handle, name));
    if (out) return true;
    error = std::string("Wooting Analog SDK is missing symbol ") + name;
    return false;
}
}

const char* WootingResultName(int result) noexcept
{
    switch (result)
    {
    case 1:
        return "Ok";
    case -2000:
        return "UnInitialized";
    case -1999:
        return "NoDevices";
    case -1998:
        return "DeviceDisconnected";
    case -1997:
        return "Failure";
    case -1996:
        return "InvalidArgument";
    case -1995:
        return "NoPlugins";
    case -1994:
        return "FunctionNotFound";
    case -1993:
        return "NoMapping";
    case -1992:
        return "NotAvailable";
    case -1991:
        return "IncompatibleVersion";
    case -1990:
        return "DLLNotFound";
    default:
        return "Unknown";
    }
}

WootingSdk::~WootingSdk()
{
    Close();
}

bool WootingSdk::Open(const std::string& libraryPath, std::string& error)
{
    Close();
    const char* candidates[] = {
        "libwooting_analog_sdk.so", "/usr/lib/libwooting_analog_sdk.so", "/usr/local/lib/libwooting_analog_sdk.so"};
    if (!libraryPath.empty())
    {
        handle_ = dlopen(libraryPath.c_str(), RTLD_NOW | RTLD_LOCAL);
    }
    else
    {
        for (const char* candidate : candidates)
        {
            handle_ = dlopen(candidate, RTLD_NOW | RTLD_LOCAL);
            if (handle_) break;
        }
    }
    if (!handle_)
    {
        const char* reason = dlerror();
        error = std::string("cannot load the Wooting Analog SDK (libwooting_analog_sdk.so): ") +
            (reason ? reason : "not found") + ". Install the SDK and an analog plugin; see src/HallJoyLinux/README.md.";
        return false;
    }
    if (!Resolve(handle_, "wooting_analog_initialise", initialise_, error) ||
        !Resolve(handle_, "wooting_analog_uninitialise", uninitialise_, error) ||
        !Resolve(handle_, "wooting_analog_set_keycode_mode", setKeycodeMode_, error) ||
        !Resolve(handle_, "wooting_analog_read_full_buffer", readFullBuffer_, error))
    {
        Close();
        return false;
    }
    if (!InitialiseLoaded(error))
    {
        Close();
        return false;
    }
    return true;
}

bool WootingSdk::InitialiseLoaded(std::string& error)
{
    const int result = initialise_();
    if (result < 0)
    {
        error = std::string("Wooting Analog SDK initialisation failed: ") + WootingResultName(result);
        if (result == -1995) error += " (no analog plugin installed; see README)";
        return false;
    }
    initialised_ = true;
    devices_ = result;
    const int mode = setKeycodeMode_(kKeycodeModeHid);
    if (mode != kResultOk)
    {
        error = std::string("cannot switch the SDK to HID key codes: ") + WootingResultName(mode);
        return false;
    }
    return true;
}

void WootingSdk::Close() noexcept
{
    if (handle_)
    {
        if (initialised_ && uninitialise_) uninitialise_();
        dlclose(handle_);
    }
    handle_ = nullptr;
    initialise_ = nullptr;
    uninitialise_ = nullptr;
    setKeycodeMode_ = nullptr;
    readFullBuffer_ = nullptr;
    initialised_ = false;
    devices_ = 0;
}

int WootingSdk::ReadFullBuffer(std::uint16_t* codes, float* values, unsigned capacity) noexcept
{
    if (!readFullBuffer_) return -2000;
    const int result = readFullBuffer_(reinterpret_cast<unsigned short*>(codes), values, capacity);
    if (result == kResultNoDevices) return 0; // nothing pressed and nothing to read
    return result;
}

bool WootingSdk::Reinitialise(std::string& error)
{
    if (!handle_) return false;
    if (initialised_ && uninitialise_) uninitialise_();
    initialised_ = false;
    return InitialiseLoaded(error);
}
}
