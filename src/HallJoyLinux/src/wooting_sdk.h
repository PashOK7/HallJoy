#pragma once

#include <cstdint>
#include <string>

namespace halljoy::linux_port
{
// Runtime binding to the Wooting Analog SDK (libwooting_analog_sdk.so).
// The SDK is loaded with dlopen so HallJoy builds and starts without it and
// can report a clear installation hint instead of failing at link time.
class WootingSdk final
{
public:
    WootingSdk() = default;
    ~WootingSdk();
    WootingSdk(const WootingSdk&) = delete;
    WootingSdk& operator=(const WootingSdk&) = delete;

    // Loads the library (explicit path, or the default search path when empty)
    // and initialises the SDK in HID key-code mode.
    bool Open(const std::string& libraryPath, std::string& error);
    void Close() noexcept;
    bool IsOpen() const noexcept { return handle_ != nullptr; }

    // Number of connected analog devices reported by the SDK (>= 0).
    int ConnectedDevices() const noexcept { return devices_; }

    // Reads every currently pressed key. Returns the number of entries written,
    // or a negative WootingAnalogResult on failure.
    int ReadFullBuffer(std::uint16_t* codes, float* values, unsigned capacity) noexcept;

    // Re-initialises after a disconnect. Cheap when already healthy.
    bool Reinitialise(std::string& error);

private:
    using InitialiseFn = int (*)();
    using UninitialiseFn = int (*)();
    using SetKeycodeModeFn = int (*)(unsigned int);
    using ReadFullBufferFn = int (*)(unsigned short*, float*, unsigned int);

    bool InitialiseLoaded(std::string& error);

    void* handle_ = nullptr;
    InitialiseFn initialise_ = nullptr;
    UninitialiseFn uninitialise_ = nullptr;
    SetKeycodeModeFn setKeycodeMode_ = nullptr;
    ReadFullBufferFn readFullBuffer_ = nullptr;
    int devices_ = 0;
    bool initialised_ = false;
};

const char* WootingResultName(int result) noexcept;
}
