#pragma once

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <string>

enum class EmbeddedAnalogRuntimeLocation
{
    None = 0,
    PerUser = 2,
};

struct EmbeddedAnalogRuntimeInfo
{
    std::wstring pluginPath;
    EmbeddedAnalogRuntimeLocation location = EmbeddedAnalogRuntimeLocation::None;
    DWORD lastError = ERROR_SUCCESS;
};

// Handles a legacy helper invocation. V6 does not install anything into
// Program Files and does not request elevation.
bool EmbeddedAnalogStack_TryRunInstallerCommand(HINSTANCE hInst, int& exitCode);

// Verifies or atomically extracts the exact embedded ABI1 plugin into the
// versioned per-user AppData runtime directory, without elevation.
// The executable directory is never used, including in portable mode.
bool EmbeddedAnalogStack_Prepare(HINSTANCE hInst);

// Snapshot of the verified path and diagnostic state published by preparation.
EmbeddedAnalogRuntimeInfo EmbeddedAnalogStack_GetRuntimeInfo();
const wchar_t* EmbeddedAnalogStack_RuntimeLocationName(EmbeddedAnalogRuntimeLocation location) noexcept;

// Child-side trust boundary: compare the selected plugin with this exact
// executable's embedded ABI1 resource and retain a non-write/non-delete lease
// until LoadLibrary has opened the verified image. Caller closes leaseOut.
bool EmbeddedAnalogStack_OpenVerifiedPrivatePlugin(
    HINSTANCE hInst, const wchar_t* pluginPath, HANDLE* leaseOut);
