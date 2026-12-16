// backend.h
#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdint>
#include <cstddef>

#include "native_analog_backend.h"
#include "analog_key_codes.h"

#include <ViGEm/Client.h>

enum BackendInitIssue : uint32_t
{
    BackendInitIssue_None = 0,
    BackendInitIssue_PrivateUapUnavailable = 1u << 0,
    BackendInitIssue_PrivateUapNoDevices = 1u << 1,
    BackendInitIssue_PrivateUapIncompatible = 1u << 2,
    BackendInitIssue_VigemBusMissing = 1u << 3,
    BackendInitIssue_Unknown = 1u << 31,
};

bool Backend_Init();
#if defined(HALLJOY_ANALOG_SIMULATOR)
// Process-local oracle for file-only profile tests. It records attempted entry
// into Backend_Init while the command-line guard is active; it does not wrap
// Win32 APIs or alter production transport code.
uint32_t Backend_FileOnlyTestForbiddenInitAttempts() noexcept;
#endif
[[nodiscard]] bool Backend_Shutdown();
// The sole engine-runtime owner closes this gate before pause/release. It
// prevents input callbacks and topology notifications from reviving a stopped
// generation; Backend_Init itself remains an owner-only operation.
void Backend_SetRuntimeAdmission(bool admitted) noexcept;
bool Backend_IsRuntimeAdmissionOpen() noexcept;
// Allocation-free fail-safe publication used only when the realtime worker
// crosses its top-level exception boundary.
void Backend_ResetPublishedStateAfterRealtimeFault() noexcept;
void Backend_Tick();
// Runtime-supervisor watchdog: reap an unexpectedly completed ViGEm output generation,
// recreate its transport, and start a fresh worker. Healthy calls are cheap.
bool Backend_EnsureOutputRuntimeHealthy();
// Realtime-thread deadline for the newest coalesced ViGEm report, in QPC ticks.
// Zero means no output is pending.
LONGLONG Backend_GetNextOutputDeadlineQpc();
uint32_t Backend_GetLastInitIssues();

// Virtual X360 gamepad count in ViGEm (1..4). Can be changed at runtime.
void Backend_SetVirtualGamepadCount(int count);
int Backend_GetVirtualGamepadCount();
void Backend_SetVirtualGamepadsEnabled(bool on);
bool Backend_GetVirtualGamepadsEnabled();

SHORT Backend_GetLastRX();
XUSB_REPORT Backend_GetLastReport();
XUSB_REPORT Backend_GetLastReportForPad(int padIndex);

// ---- UI snapshot API (ordinary HID + supported extended key codes) ----

// UI tells backend which HID codes are present on the Main page (so backend doesn't depend on UI/layout)
void BackendUI_SetTrackedHids(const uint16_t* hids, int count);
void BackendUI_ClearTrackedHids();
// Independent overlay subscription; empty means follow the main subscription.
void BackendUI_SetOverlayTrackedHids(const uint16_t* hids, int count);
#if defined(HALLJOY_ANALOG_SIMULATOR)
bool BackendUI_TestTrackedUnion();
bool BackendUI_TestIsTracked(uint16_t hid);
#endif

// last analog value after curve/deadzones, milli-units [0..1000]
uint16_t BackendUI_GetAnalogMilli(uint16_t hid);

// NEW: raw analog value as reported by device (before invert/curve), milli-units [0..1000]
uint16_t BackendUI_GetRawMilli(uint16_t hid);

// Highest raw depth among the tracked keyboard keys in the latest preview.
float BackendUI_GetDeepestKeyRawDepth() noexcept;
float BackendUI_GetAnalogDepth(uint16_t hid);
float BackendUI_GetRawDepth(uint16_t hid);

// Bind-capture helpers for layout editor:
// - Enable capture mode
// - Consume first newly-pressed HID (edge-triggered) and its raw milli value
void BackendUI_SetBindCapture(bool enable, bool waitForRelease=false);
bool BackendUI_ConsumeBindCapture(uint16_t* outHid, uint16_t* outRawMilli);

// dirty bits: which HID values changed since last consume.
// chunk: 0..halljoy::keycode::kMaskChunkCount-1.
uint64_t BackendUI_ConsumeDirtyChunk(int chunk);

// ---- Status / hotplug ----
struct BackendStatus
{
    bool vigemOk = false;
    VIGEM_ERROR lastVigemError = VIGEM_ERROR_NONE;
};

BackendStatus Backend_GetStatus();



#include "native_analog_catalog_size.h"
static constexpr int kBackendMaxNativeProtocols = static_cast<int>(kNativeAnalogCatalogSize);

struct BackendNativeProtocolTelemetry
{
    std::uint32_t catalogIndex = 0;
    bool telemetryAvailable = false;
    bool lifecycleAvailable = false;
    std::uint32_t lifecycleState = 0, lifecycleError = 0, lifecycleOperation = 0, nativeError = 0;
    std::uint64_t generation = 0;
    std::uint64_t verifiedLayoutToken = 0;
    std::uint32_t verifiedBoardId = 0;
    bool present = false;
    bool connected = false;
    bool genericProtocol = false; // NativeAnalogBackendTelemetry::genericProtocol
    bool accessBusy = false; // NativeAnalogBackendTelemetry::accessBusy
    bool lowQualityStock = false;
    std::uint16_t protocol = 0;
    std::uint16_t vendorId = 0;
    std::uint16_t productId = 0;
    std::uint16_t usagePage = 0;
    std::uint16_t usage = 0;
    std::uint32_t flags = 0;
    std::uint32_t mappedKeys = 0;
    std::uint32_t activeKeys = 0;
    std::uint32_t nominalRawLevels = 0;
    std::uint32_t inputReportBytes = 0;
    std::uint32_t outputReportBytes = 0;
    std::uint32_t updateHz10 = 0;
    std::uint32_t averageIntervalUs = 0;
    std::uint32_t maximumIntervalUs = 0;
    std::uint32_t lastUpdateAgeMs = 0;
    // Measured by HallJoy from successfulUpdates (update_rate_meter.h):
    // last 0.5 s window, and the 99th percentile of windows with updates.
    std::uint32_t measuredHz10 = 0;
    std::uint32_t measuredPeakHz10 = 0;
    std::uint64_t successfulUpdates = 0;
    std::uint64_t failedUpdates = 0;
    char id[32]{};
    wchar_t name[64]{};
    wchar_t status[kNativeAnalogBackendStatusChars]{};
};

static constexpr int kBackendMaxAnalogDevices = 8;

enum BackendAnalogDeviceFlags : uint32_t
{
    BackendAnalogDeviceFlag_None = 0,
    BackendAnalogDeviceFlag_Connected = 1u << 0,
    BackendAnalogDeviceFlag_PolledTransport = 1u << 1,
    BackendAnalogDeviceFlag_SynchronousHallJoyPoll = 1u << 2,
    BackendAnalogDeviceFlag_StreamTransport = 1u << 3,
    BackendAnalogDeviceFlag_UnthrottledWorker = 1u << 4,
    BackendAnalogDeviceFlag_DuplicateSafeId = 1u << 5,
    BackendAnalogDeviceFlag_DeadlinePacedWorker = 1u << 6,
    BackendAnalogDeviceFlag_VerifiedModel = 1u << 7,
};

struct BackendAnalogDeviceTelemetry
{
    bool present = false;
    uint64_t deviceId = 0;
    uint16_t vendorId = 0;
    uint16_t productId = 0;
    uint16_t usagePage = 0;
    uint16_t usage = 0;
    uint32_t flags = 0;
    uint32_t rows = 0;
    uint32_t columns = 0;
    uint32_t layoutKeySlots = 0;
    uint32_t nominalRawLevels = 0;
    uint32_t inputReportBytes = 0;
    uint32_t outputReportBytes = 0;
    uint32_t featureReportBytes = 0;
    bool bluetooth = false;
    uint32_t observedDistinctLevels = 0;
    uint32_t observedKeys = 0;
    uint32_t observedLevelsPerKeyMin = 0;
    uint32_t observedLevelsPerKeyMax = 0;
    uint32_t observedLevelsPerKeyAverage10 = 0;
    uint32_t activeKeys = 0;
    uint32_t updateHz10 = 0;
    uint32_t averageUpdateIntervalUs = 0;
    uint32_t maximumUpdateIntervalUs = 0;
    uint32_t lastUpdateAgeMs = 0;
    uint64_t updateCount = 0;
    char manufacturer[48]{};
    char name[80]{};
};

struct BackendAnalogTelemetry
{
    std::uint32_t nativeCatalogCount = 0, nativeVisitedCount = 0, nativeTelemetryFailures = 0;
    std::uint32_t nativeConnectedCount = 0, sdkDeviceCount = 0;
    bool nativeTelemetryComplete = false;
    int nativeProtocolCount = 0;
    BackendNativeProtocolTelemetry nativeProtocols[kBackendMaxNativeProtocols]{};
    bool sdkInitialised = false;         // true when Wooting SDK or any native HID path is active
    int nativeIdentityDeviceCount = -1; // background physical inventory: -1 pending, -2 incomplete
    int deviceCount = 0;                 // connected analog sources (SDK devices + native HID paths)
    bool mad68Present = false;           // MAD68 Pro R vendor interface detected
    bool mad68Connected = false;         // validated native A0 stream is publishing
    bool mad68Full = false;              // complete 68/68 snapshot, 67 HID keys published
    bool mad68EmergencyWasd = false;     // degraded but real W/A/S/D analog publication
    uint16_t mad68ProductId = 0;        // routed MADLIONS PID
    uint16_t mad68FirmwareVersion = 0;   // USB bcdDevice
    uint32_t mad68Coverage = 0;          // observed descriptors out of 68
    uint32_t mad68PublishedKeys = 0;     // 0, 4, or 67
    bool hex80Present = false;            // ATK x QK Hex80 vendor interface detected
    bool hex80Connected = false;          // validated native 0x96 matrix polling active
    uint16_t hex80VendorId = 0;
    uint16_t hex80ProductId = 0;
    uint16_t hex80FirmwareVersion = 0;
    uint16_t hex80TravelMax = 0;
    uint32_t hex80MappedKeys = 0;
    uint32_t hex80ActiveKeys = 0;
    uint32_t hex80ObservedKeys = 0;
    uint32_t hex80InputReportBytes = 0;
    uint32_t hex80OutputReportBytes = 0;
    uint32_t hex80ChunkHz10 = 0;
    uint32_t hex80MatrixHz10 = 0;
    uint32_t hex80AvgTransactionUs = 0;
    uint32_t hex80MaxTransactionUs = 0;
    uint32_t hex80AvgMatrixIntervalUs = 0;
    uint32_t hex80MaxMatrixIntervalUs = 0;
    uint32_t hex80LastPacketAgeMs = 0;
    uint64_t hex80PollAttempts = 0;
    uint64_t hex80PollSuccess = 0;
    uint64_t hex80PollFail = 0;
    uint64_t hex80MatrixCycles = 0;
    bool addressedPresent = false;        // capability-validated 09/94/02 interface reserved from UAP
    bool addressedConnected = false;      // addressed polling is publishing fresh values
    uint16_t addressedVendorId = 0;
    uint16_t addressedProductId = 0;
    uint32_t addressedMappedKeys = 0;
    uint32_t addressedActiveKeys = 0;
    uint32_t addressedInputReportBytes = 0;
    uint32_t addressedOutputReportBytes = 0;
    uint32_t addressedLastResponseAgeMs = 0;
    uint64_t addressedPollAttempts = 0;
    uint64_t addressedPollSuccess = 0;
    uint64_t addressedPollFail = 0;
    bool sayoConnected = false;          // native SayoDevice HID path connected
    uint16_t sayoVendorId = 0;           // current SayoDevice VID when connected
    uint16_t sayoProductId = 0;          // current SayoDevice PID when connected
    int sayoReaders = 0;                 // active SayoDevice HID interfaces
    uint32_t sayoDepthHz10 = 0;          // Sayo depth response frequency * 10
    uint32_t sayoAvgDepthIntervalUs = 0; // average Sayo depth response interval
    uint32_t sayoMaxDepthIntervalUs = 0; // max Sayo depth response interval since connect
    uint32_t sayoDepthRawLevels = 0;     // source raw depth levels when known
    uint32_t sayoLastDepthAgeMs = 0;
    uint32_t sayoLastPacketAgeMs = 0;
    uint64_t sayoPollAttempts = 0;
    uint64_t sayoPollSuccess = 0;
    uint64_t sayoPollFail = 0;
    uint64_t sayoDepthPackets = 0;
    uint32_t sayoMappedKeys = 0;
    uint32_t sayoInputReportBytes = 0;
    uint32_t sayoOutputReportBytes = 0;
    uint32_t sayoWriteCapableReaders = 0;
    uint32_t sayoObservedKeys = 0;
    uint32_t sayoObservedPositionsMin = 0;
    uint32_t sayoObservedPositionsMax = 0;
    uint32_t sayoObservedPositionsAverage10 = 0;
    bool sparkConnected = false;         // native SparkLink HID path connected
    uint16_t sparkVendorId = 0;          // current SparkLink VID when connected
    uint16_t sparkProductId = 0;         // current SparkLink PID when connected
    int sparkRows = 0;                   // discovered SparkLink matrix rows
    int sparkActiveRows = 0;             // active/mapped rows that are polled
    uint32_t sparkRouteQueries = 0;      // cumulative route-row queries
    uint32_t sparkRouteOk = 0;           // cumulative successful route-row queries
    uint32_t sparkRouteFail = 0;         // cumulative failed route-row queries
    uint32_t sparkRouteHz10 = 0;         // route-row packet frequency * 10
    uint32_t sparkMatrixHz10 = 0;        // full-matrix refresh estimate * 10
    uint32_t sparkAvgIntervalUs = 0;     // average successful route-row interval
    uint32_t sparkMaxIntervalUs = 0;     // max successful route-row interval since connect
    uint32_t sparkAvgRouteTxUs = 0;      // average route-row USB request/response time
    uint32_t sparkMaxRouteTxUs = 0;      // max route-row USB request/response time
    uint32_t sparkMappedAnalogKeys = 0;  // mapped SparkLink HID keys
    uint32_t sparkObservedRawMin = 0;     // observed raw full-scale min across mapped keys
    uint32_t sparkObservedRawMax = 0;     // observed raw full-scale max across mapped keys
    uint32_t analogOutputLevels = 1001;   // HallJoy normalized output levels [0..1000]
    uint32_t sparkLastRouteAgeMs = 0;    // age of last route-row response
    uint32_t sparkMaxRowAgeMs = 0;       // max age among active rows
    uint8_t sparkLastRouteRow = 0xFF;    // last queried row
    bool sparkLastRouteOk = false;       // last queried row success
    uint32_t sparkPollMode = 0;           // SettingsSparkPollMode
    uint32_t sparkRowLimit = 0;           // 0 auto, 1..8 experimental cap
    bool pluginHostAvailable = false;
    bool pluginHostReady = false;
    bool pluginDeviceSnapshotValid = false;
    int pluginHostStatus = 0;
    int pluginHostLastError = 0;
    int pluginHostTransportError = 0;
    int pluginHostRestartCount = 0;
    int pluginHostUnplannedRestartCount = 0; // excludes protocol-requested restarts
    int pluginHostInvalidSnapshots = 0;
    int pluginHostActiveKeys = 0;
    int pluginHostDenseDeviceCount = 0;
    uint64_t pluginHostSnapshotGeneration = 0;
    uint64_t pluginHostSnapshotTimestampUs = 0;
    uint32_t pluginHostPollHz10 = 0;
    uint32_t pluginHostSuccessfulPollHz10 = 0;
    uint32_t pluginHostLastPublishAgeMs = 0;
    uint64_t pluginHostTotalPolls = 0;
    uint64_t pluginHostSuccessfulPolls = 0;
    bool providerV2ShadowAvailable = false;
    uint64_t providerV2ShadowEligibleTicks = 0;
    uint64_t providerV2ShadowMatchedReports = 0;
    uint64_t providerV2ShadowMismatchedReports = 0;
    uint64_t providerV2ShadowUnavailableTicks = 0;
    uint64_t providerV2ShadowDigitalFallbackTicks = 0;
    uint64_t providerV2ShadowCurveMutationTicks = 0;
    uint64_t providerV2ShadowFieldMismatches[7]{};
    uint64_t providerV2ShadowBackendInitCount = 0;
    uint64_t providerV2ShadowUniqueSampleGenerations = 0;
    uint64_t providerV2ShadowFirstEligibleTickMs = 0;
    uint64_t providerV2ShadowLastEligibleTickMs = 0;
    uint32_t providerV2ShadowConfiguredFieldMask = 0;
    uint32_t providerV2ShadowActivatedFieldMask = 0;
    uint32_t providerV2ShadowReleasedFieldMask = 0;
    uint32_t providerV2ShadowLastMismatchMask = 0;
    uint32_t providerV2ShadowLastMismatchPad = 0;
    uint64_t providerV2ShadowLastSampleGeneration = 0;
    int pluginDeviceCount = 0;
    BackendAnalogDeviceTelemetry pluginDevices[kBackendMaxAnalogDevices]{};
    uint32_t sdkPollHz10 = 0;             // configured HallJoy polling target * 10
    int keycodeMode = 0;                 // WootingAnalog_KeycodeType
    uint32_t keyboardEventSeq = 0;       // increments on physical key-down events
    uint16_t trackedMaxRawMilli = 0;     // last tracked-page max raw [0..1000]
    uint16_t trackedMaxOutMilli = 0;     // last tracked-page max filtered [0..1000]
    int fullBufferRet = 0;               // last read_full_buffer return
    uint16_t fullBufferMaxMilli = 0;     // last max value from read_full_buffer
    int fullBufferDeviceBestRet = 0;     // best return among read_full_buffer_device
    uint16_t fullBufferDeviceBestMaxMilli = 0; // best max among device buffers
    int lastAnalogError = 0;             // last negative read_analog code (if any)
};

void Backend_GetAnalogTelemetry(BackendAnalogTelemetry* out);
// All catalog entries, including absent/unavailable, plus lifecycle evidence.
// Background diagnostics only. No HID calls or realtime-thread instrumentation.
void Backend_GetAnalogDiagnosticTelemetry(BackendAnalogTelemetry* out);

struct BackendMouseStickDebug
{
    float outputX = 0.0f;
    float outputY = 0.0f;
    float speed = 0.0f;
    float curveInput = 0.0f;
    float curveTarget = 0.0f;
    bool operator==(const BackendMouseStickDebug&) const = default;
};

void Backend_GetMouseStickDebug(BackendMouseStickDebug* out);

// request reconnect attempt on next tick (e.g. on WM_DEVICECHANGE)
void Backend_NotifyDeviceChange();

// Optional hint from low-level keyboard hook for adaptive diagnostics/autofix.
bool Backend_IsPhysicalKeyDown(uint16_t hid) noexcept;
void Backend_NotifyKeyboardEvent(
    uint16_t hidHint,
    uint16_t scanCode,
    uint16_t vkCode,
    bool isKeyDown,
    bool isInjected);

// Feed raw mouse delta (from WM_INPUT) for Mouse->Stick path.
void Backend_AddMouseDelta(int dx, int dy);
void Backend_RequestMouseMotionReset() noexcept;

// Feed mouse button/wheel input for mouse pseudo-bindings.
void Backend_ResetMouseBindState() noexcept;
void Backend_SetMouseBindButtonState(uint16_t mouseBindHid, bool down);
void Backend_ScrollMouseBindWheel(int delta);

// Integrated SparkLink/Sayo implementations expose the same descriptor contract
// as standalone native protocol modules. New protocols should normally live in
// their own *_backend.cpp and export one descriptor getter.
const NativeAnalogBackendDescriptor& BackendNative_GetSparkDescriptor();
const NativeAnalogBackendDescriptor& BackendNative_GetSayoDescriptor();

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool Backend_TestSparkFnPublication();
#endif
bool Backend_TestSparkSu75();

// Coalesced preview hint; carries no input data. UI reads latest cache.
constexpr UINT WM_APP_ANALOG_PREVIEW_READY = WM_APP + 380;
void BackendUI_SetPreviewWindow(HWND window) noexcept;
void BackendUI_AcknowledgePreview() noexcept;
void BackendUI_SetMousePreviewVisible(bool visible) noexcept;
