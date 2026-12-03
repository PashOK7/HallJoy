#include "embedded_analog_stack.h"
#include "analog_host_client.h"

#include <cwchar>
#include <shellapi.h>

namespace
{
bool RejectLegacyCommand(const wchar_t* argument, int& exitCode)
{
    int count = 0;
    auto argv = CommandLineToArgvW(GetCommandLineW(), &count);
    if (!argv)
        return false;
    const bool match = count > 1 && std::wcscmp(argv[1], argument) == 0;
    LocalFree(argv);
    if (match)
        exitCode = ERROR_NOT_SUPPORTED;
    return match;
}
}

bool AnalogHostClient_NativeOnly() noexcept { return true; }
int AnalogHostClient_Initialise() { return WootingAnalogResult_NotAvailable; }
bool AnalogHostClient_IsInitialised() { return false; }
void AnalogHostClient_SetObservationCapture(bool) noexcept {}
bool AnalogHostClient_RequestDeviceRefresh() noexcept { return false; }
WootingAnalogResult AnalogHostClient_Uninitialise() { return WootingAnalogResult_Ok; }
WootingAnalogResult AnalogHostClient_SetKeycodeMode(WootingAnalog_KeycodeType)
{
    return WootingAnalogResult_UnInitialized;
}
int AnalogHostClient_GetConnectedDevicesInfo(WootingAnalog_DeviceInfo_FFI**, unsigned int)
{
    return 0;
}
float AnalogHostClient_ReadAnalog(unsigned short)
{
    return static_cast<float>(WootingAnalogResult_UnInitialized);
}
float AnalogHostClient_ReadAnalogDevice(unsigned short, WootingAnalog_DeviceID)
{
    return static_cast<float>(WootingAnalogResult_UnInitialized);
}
int AnalogHostClient_ReadFullBuffer(unsigned short*, float*, unsigned int)
{
    return WootingAnalogResult_UnInitialized;
}
int AnalogHostClient_ReadFullBufferDevice(unsigned short*, float*, unsigned int, WootingAnalog_DeviceID)
{
    return WootingAnalogResult_UnInitialized;
}

bool AnalogHostClient_GetTelemetry(AnalogHostTelemetry* out)
{
    if (out)
        *out = {};
    return false;
}
bool AnalogHostClient_CaptureTickSnapshot(halljoy::uap_parent_snapshot::SnapshotV1* out)
{
    if (out)
        *out = {};
    return false;
}
AnalogHostProviderV2ReadLease AnalogHostClient_AcquireProviderV2Snapshot() noexcept
{
    return {};
}
bool AnalogHostClient_CaptureProviderV2PlaneHeader(halljoy::analog_provider_v2::AnalogSnapshotHeaderV2* out)
{
    if (out)
        *out = {};
    return false;
}
void AnalogHostClient_ResetDiagnosticFiles() {}

bool AnalogHost_TryRunCommand(int& exitCode)
{
    return RejectLegacyCommand(L"--halljoy-analog-host", exitCode) ||
        RejectLegacyCommand(L"--halljoy-test-k4-uap-capture", exitCode) ||
        RejectLegacyCommand(L"--halljoy-test-uap-provider-v2-dual-capture", exitCode);
}
bool EmbeddedAnalogStack_TryRunInstallerCommand(HINSTANCE, int& exitCode)
{
    return RejectLegacyCommand(L"--halljoy-install-embedded-uap", exitCode);
}
bool EmbeddedAnalogStack_Prepare(HINSTANCE) { return false; }
EmbeddedAnalogRuntimeInfo EmbeddedAnalogStack_GetRuntimeInfo()
{
    return {{}, EmbeddedAnalogRuntimeLocation::None, ERROR_NOT_SUPPORTED};
}
const wchar_t* EmbeddedAnalogStack_RuntimeLocationName(EmbeddedAnalogRuntimeLocation) noexcept
{
    return L"none";
}
