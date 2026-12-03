#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include <dbghelp.h>
#include <cfgmgr32.h>
#include <hidsdi.h>
#include <hidpi.h>
#include "uap_standby_policy.h"
#pragma comment(lib, "cfgmgr32.lib")

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cwchar>
#include <limits>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

#include "analog_host_client.h"
#include "analog_observation_snapshot.h"
#include "analog_observation_provider.h"
#include "analog_host_observation_parent.h"
#include "provider_v2_controller_shadow.h"
#include "coherent_telemetry_cache.h"
#include "debug_event_handles.h"
#include "analog_host_shared.h"
#include "debug_log.h"
#include "support_log.h"
#include "embedded_analog_stack.h"
#include "halljoy_uap_provider_v2_projection.h"
#include "monotonic_time.h"
#include "native_analog_backend_registry.h"
#include "native_hid_interface_claim_registry.h"
#include "native_hid_inventory.h"
#include "perf_trace.h"
#include "provider_v2_data_plane_windows.h"
#include "provider_v2_snapshot_broker.h"
#include "realtime_loop.h"
#include "stability_trace.h"
#include "worker_exception_barrier.h"
#include "worker_lifecycle.h"
#include "windows_command_line.h"

#pragma comment(lib, "dbghelp.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "bcrypt.lib")

namespace
{
    using namespace HallJoyAnalogHost;

    constexpr wchar_t kHostArg[] = L"--halljoy-analog-host";
    constexpr DWORD kHostReadyTimeoutMs = 12000;
    constexpr DWORD kHeartbeatTimeoutMs = 2000;
    constexpr DWORD kRestartDelayMs = 750;
    constexpr ULONGLONG kHostStatsIntervalMs = 10000;
    constexpr DWORD kHostExitProviderPlaneResize = 0xE0485632u;
    constexpr DWORD kHostExitDeviceRefresh = 0xE0484456u;
    constexpr DWORD kHostExitPluginLoadFailed = 34;
#if defined(HALLJOY_DIAGNOSTIC)
    constexpr bool kUseChildDebugger = true;
#else
    // Production builds supervise the isolated plugin host as a normal child.
    // Attaching a debugger to every child start is unnecessary for normal use,
    // complicates shutdown, and is a common heuristic signal for AV products.
    constexpr bool kUseChildDebugger = false;
#endif

    // The running child's topology comparison does not open HID interfaces.
    bool ReadHidTopology(std::vector<std::string>& paths, bool uapOnly = true)
    {
        std::vector<wchar_t> buffer;
        if (!halljoy::native_hid::ReadPresentInterfaces(buffer)) return false;
        paths.clear();
        for (const wchar_t* p = buffer.data(); *p; p += wcslen(p) + 1)
            if (!uapOnly || halljoy::uap_discovery::MayUsePath(p))
                paths.push_back(halljoy::native_hid::MakeInterfaceClaimToken(p));
        std::sort(paths.begin(), paths.end());
        return true;
    }

    bool UseUapStandby() noexcept
    {
#if defined(HALLJOY_RUST_MAPPING) && !defined(HALLJOY_ANALOG_SIMULATOR) && !defined(HALLJOY_DIAGNOSTIC)
        const auto command = GetCommandLineW();
        return !wcsstr(command, L"--halljoy-test-k4-uap-capture") &&
            !wcsstr(command, L"--halljoy-test-uap-provider-v2-dual-capture");
#else
        return false;
#endif
    }

    bool MayUseUapCollection(const wchar_t* path)
    {
        const HANDLE device = CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (device == INVALID_HANDLE_VALUE) return true;
        HIDD_ATTRIBUTES attributes{};
        attributes.Size = sizeof(attributes);
        PHIDP_PREPARSED_DATA prepared = nullptr;
        HIDP_CAPS caps{};
        const bool known = HidD_GetAttributes(device, &attributes) &&
            HidD_GetPreparsedData(device, &prepared) &&
            HidP_GetCaps(prepared, &caps) == HIDP_STATUS_SUCCESS;
        if (prepared) HidD_FreePreparsedData(prepared);
        CloseHandle(device);
        return !known || halljoy::uap_discovery::MayUseCollection(
            attributes.VendorID, attributes.ProductID, caps.UsagePage, caps.Usage);
    }

    bool HasPossibleUapSource()
    {
        std::vector<wchar_t> buffer;
        if (!halljoy::native_hid::ReadPresentInterfaces(buffer)) return true;
        for (const wchar_t* p = buffer.data(); *p; p += wcslen(p) + 1)
            if (halljoy::uap_discovery::MayUsePath(p) && !NativeAnalogRouting_IsClaimed(p) &&
                MayUseUapCollection(p)) return true;
        return false;
    }

    struct ClientState
    {
        SRWLOCK lock = SRWLOCK_INIT;
        HANDLE mapping = nullptr;
        SharedState* shared = nullptr;
        HANDLE stopEvent = nullptr;
        HANDLE snapshotEvent = nullptr;
        HANDLE deviceRefreshEvent = nullptr;
        HANDLE ownerProcess = nullptr;
        HANDLE snapshotBridgeThread = nullptr;
        HANDLE supervisorThread = nullptr;
        HANDLE supervisorReadyEvent = nullptr;
        HANDLE job = nullptr;
        halljoy::provider_v2_data_plane::ParentPlaneOwner providerPlane;
        halljoy::provider_v2_snapshot_broker::ParentSnapshotBroker
            providerSnapshotBroker;
        std::uint64_t providerPlaneGenerationCounter = 0;
        std::uint32_t providerPlaneDeviceCapacity = 0;
        std::uint32_t providerPlaneSampleCapacity = 0;
        DWORD ownerPid = 0;
        unsigned long long nonce = 0;
        std::wstring privatePluginPath;
        std::atomic<bool> stopping{ false };
        std::atomic<bool> restartBlocked{ false };
        // Host restarts NOT requested by the protocol itself (crash, failed
        // launch). Planned provider-plane resize/device refresh are excluded:
        // they are not communication faults. Monotonic per client start.
        std::atomic<int> unplannedRestarts{ 0 };
        // Monotonic rather than boolean so the supervisor can distinguish a
        // notification that arrived before a fresh child launch (already
        // covered by its normal startup enumeration) from one that arrives
        // while that child owns plugin state.
        std::atomic<std::uint64_t> deviceRefreshGeneration{ 0 };
        std::atomic<DWORD> expectedHostPid{ 0 };
        bool injectSupervisorCppFault = false;
        bool injectChildReapTimeout = false;
        bool injectInvalidIpcHandle = false;
        halljoy::lifecycle::WorkerLifecycle lifecycle;
    };

    ClientState g_client;
    std::atomic<SharedState*> g_hostFaultShared{ nullptr };
    std::atomic<HANDLE> g_hostFaultSnapshotEvent{ nullptr };

    struct TelemetryRateState
    {
        SRWLOCK lock = SRWLOCK_INIT;
        ULONGLONG lastSampleMs = 0;
        std::uint64_t lastPolls = 0;
        std::uint64_t lastSuccessful = 0;
        std::uint32_t pollHz10 = 0;
        std::uint32_t successfulHz10 = 0;
    };

    TelemetryRateState g_telemetryRate;
    struct UiDeviceSnapshot {
        int activeKeyCount=0,denseDeviceCount=0,deviceCount=0;
        bool dualCoherent=false;
        std::uint64_t generation=0,timestampUs=0;
        std::array<HallJoyPluginTelemetry::DeviceV1,kMaxDevices> devices{};
    };
    halljoy::telemetry::CoherentCache<UiDeviceSnapshot> g_uiDeviceSnapshots;

    struct DeviceInfoCache
    {
        SRWLOCK lock = SRWLOCK_INIT;
        std::array<WootingAnalog_DeviceInfo_FFI, kMaxDevices> info{};
        std::array<std::array<char, 48>, kMaxDevices> manufacturers{};
        std::array<std::array<char, 80>, kMaxDevices> names{};
    };

    DeviceInfoCache g_deviceInfoCache;

    std::wstring BuildPathNearExe(const wchar_t* fileName)
    {
        std::vector<wchar_t> buf(1024);
        for (;;)
        {
            DWORD len = GetModuleFileNameW(nullptr, buf.data(), static_cast<DWORD>(buf.size()));
            if (len == 0 || len >= 65535)
                return fileName ? fileName : L"";
            if (len < buf.size())
            {
                std::wstring path(buf.data(), len);
                const size_t slash = path.find_last_of(L"\\/");
                if (slash != std::wstring::npos)
                    path.erase(slash + 1);
                else
                    path.clear();
                if (fileName)
                    path += fileName;
                return path;
            }
            buf.resize(buf.size() * 2);
        }
    }

    void DeleteFilesNearExe(const wchar_t* pattern)
    {
        WIN32_FIND_DATAW data{};
        const std::wstring search = BuildPathNearExe(pattern);
        HANDLE find = FindFirstFileW(search.c_str(), &data);
        if (find == INVALID_HANDLE_VALUE)
            return;
        do
        {
            if (!(data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
                DeleteFileW(BuildPathNearExe(data.cFileName).c_str());
        } while (FindNextFileW(find, &data));
        FindClose(find);
    }

    bool GenerateLaunchNonce(unsigned long long& nonce) noexcept
    {
        nonce = 0;
        const NTSTATUS status = BCryptGenRandom(
            nullptr,
            reinterpret_cast<PUCHAR>(&nonce),
            static_cast<ULONG>(sizeof(nonce)),
            BCRYPT_USE_SYSTEM_PREFERRED_RNG);
        return BCRYPT_SUCCESS(status) && nonce != 0;
    }

    const wchar_t* CheckpointName(LONG checkpoint)
    {
        switch (checkpoint)
        {
        case Checkpoint_ProcessStart: return L"process_start";
        case Checkpoint_OpenSharedMemory: return L"open_shared_memory";
        case Checkpoint_LoadSdk: return L"load_private_plugin";
        case Checkpoint_ResolveExports: return L"resolve_plugin_exports";
        case Checkpoint_SdkInitialise: return L"plugin_initialise";
        case Checkpoint_SetKeycodeMode: return L"set_keycode_mode";
        case Checkpoint_WaitForPoll: return L"wait_for_snapshot_update";
        case Checkpoint_BeforeReadFullBuffer: return L"before_read_full_buffer";
        case Checkpoint_AfterReadFullBuffer: return L"after_read_full_buffer";
        case Checkpoint_ValidateSnapshot: return L"validate_snapshot";
        case Checkpoint_PublishSnapshot: return L"publish_snapshot";
        case Checkpoint_SdkUninitialise: return L"plugin_unload";
        case Checkpoint_ProcessExit: return L"process_exit";
        case Checkpoint_PluginReadEntry: return L"plugin_read_entry";
        case Checkpoint_PluginBeforeDeviceLock: return L"plugin_before_device_lock";
        case Checkpoint_PluginBeforeKeyboardUpdate: return L"plugin_before_keyboard_update";
        case Checkpoint_PluginAfterKeyboardUpdate: return L"plugin_after_keyboard_update";
        case Checkpoint_PluginReadReturn: return L"plugin_read_return";
        case Checkpoint_MadlionsEntry: return L"madlions_entry";
        case Checkpoint_MadlionsBeforeMutex: return L"madlions_before_mutex";
        case Checkpoint_MadlionsTransportBegin: return L"madlions_transport_begin";
        case Checkpoint_MadlionsReadArm: return L"madlions_read_arm";
        case Checkpoint_MadlionsStaleDiscarded: return L"madlions_stale_report_discarded";
        case Checkpoint_MadlionsReadPending: return L"madlions_read_pending";
        case Checkpoint_MadlionsWriteBegin: return L"madlions_write_begin";
        case Checkpoint_MadlionsWriteWait: return L"madlions_write_wait";
        case Checkpoint_MadlionsWriteComplete: return L"madlions_write_complete";
        case Checkpoint_MadlionsReadWait: return L"madlions_read_wait";
        case Checkpoint_MadlionsReadComplete: return L"madlions_read_complete";
        case Checkpoint_MadlionsCancelRead: return L"madlions_cancel_read";
        case Checkpoint_MadlionsCancelWrite: return L"madlions_cancel_write";
        case Checkpoint_MadlionsTransportReturn: return L"madlions_transport_return";
        case Checkpoint_MadlionsTransportFailed: return L"madlions_transport_failed";
        case Checkpoint_MadlionsAfterTransaction: return L"madlions_after_transaction";
        case Checkpoint_MadlionsParse: return L"madlions_parse";
        case Checkpoint_MadlionsReturn: return L"madlions_return";
        default: return L"none_or_unknown";
        }
    }

    void HostSetCheckpoint(SharedState* shared, Checkpoint checkpoint)
    {
        if (shared)
            InterlockedExchange(&shared->checkpoint, static_cast<LONG>(checkpoint));
    }

    std::uint64_t HostNowUs()
    {
        static LARGE_INTEGER frequency = []() {
            LARGE_INTEGER value{};
            QueryPerformanceFrequency(&value);
            return value;
        }();
        LARGE_INTEGER counter{};
        QueryPerformanceCounter(&counter);
        if (frequency.QuadPart <= 0)
            return static_cast<std::uint64_t>(GetTickCount64()) * 1000ull;
        const std::uint64_t ticks = static_cast<std::uint64_t>(counter.QuadPart);
        const std::uint64_t hz = static_cast<std::uint64_t>(frequency.QuadPart);
        return (ticks / hz) * 1000000ull + ((ticks % hz) * 1000000ull) / hz;
    }

    void WriteUtf8(HANDLE file, const wchar_t* line)
    {
        if (file == INVALID_HANDLE_VALUE || !line)
            return;
        const int chars = static_cast<int>(wcslen(line));
        const int bytes = WideCharToMultiByte(CP_UTF8, 0, line, chars, nullptr, 0, nullptr, nullptr);
        if (bytes > 0)
        {
            std::string text(static_cast<size_t>(bytes), '\0');
            WideCharToMultiByte(CP_UTF8, 0, line, chars, text.data(), bytes, nullptr, nullptr);
            DWORD written = 0;
            WriteFile(file, text.data(), static_cast<DWORD>(text.size()), &written, nullptr);
        }
        static const char crlf[] = "\r\n";
        DWORD written = 0;
        WriteFile(file, crlf, 2, &written, nullptr);
    }

    void HostLog(const wchar_t* fmt, ...)
    {
#if !defined(HALLJOY_DIAGNOSTIC) || defined(HALLJOY_SINGLE_LOG_DIAGNOSTIC)
        // Production telemetry is kept in shared memory for the in-app debug
        // panels. Single-log diagnostics also use the parent-side shared-memory
        // telemetry and must not create a second HallJoyAnalogHost.log.
        (void)fmt;
        return;
#else
        wchar_t message[1600]{};
        va_list ap;
        va_start(ap, fmt);
        _vsnwprintf_s(message, _countof(message), _TRUNCATE, fmt, ap);
        va_end(ap);

        SYSTEMTIME st{};
        GetLocalTime(&st);
        wchar_t line[1900]{};
        _snwprintf_s(line, _countof(line), _TRUNCATE,
            L"[%02u:%02u:%02u.%03u][p%lu:t%lu] %s",
            st.wHour, st.wMinute, st.wSecond, st.wMilliseconds,
            GetCurrentProcessId(), GetCurrentThreadId(), message);

        HANDLE file = CreateFileW(BuildPathNearExe(L"HallJoyAnalogHost.log").c_str(),
            FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_WRITE_THROUGH, nullptr);
        if (file != INVALID_HANDLE_VALUE)
        {
            WriteUtf8(file, line);
            FlushFileBuffers(file);
            CloseHandle(file);
        }
#endif
    }

    // Direct ABI1 plugin interface. HallJoy deliberately bypasses the Wooting
    // SDK dynamic-plugin wrapper on this path; that removes one FFI/function-
    // pointer layer from every poll. The plugin still runs only in the child.
    using PluginDeviceId = std::uint64_t;
    using PluginEventHandler = void(__cdecl*)(void*, int, void*);

    struct HostApi
    {
        HMODULE module = nullptr;
        const char* (__cdecl* name)() = nullptr;
        int (__cdecl* initialise)(void*, PluginEventHandler) = nullptr;
        bool (__cdecl* isInitialised)() = nullptr;
        void (__cdecl* unload)() = nullptr;
        bool (__cdecl* unloadBounded)(std::uint32_t) = nullptr;
        int (__cdecl* readFullBuffer)(unsigned short*, float*, unsigned int, PluginDeviceId) = nullptr;
        std::uint32_t (__cdecl* getDeviceTelemetry)(HallJoyPluginTelemetry::DeviceV1*, std::uint32_t, std::uint32_t) = nullptr;
        std::uint32_t (__cdecl* getDenseSnapshots)(HallJoyDenseSnapshot::DeviceV1*, std::uint32_t, std::uint32_t) = nullptr;
        bool (__cdecl* getProviderSnapshotV2)(
            halljoy::analog_provider_v2::AnalogSnapshotHeaderV2*, std::uint32_t,
            halljoy::analog_provider_v2::AnalogDeviceV2*, std::uint32_t, std::uint32_t,
            halljoy::analog_provider_v2::AnalogSampleV2*, std::uint32_t, std::uint32_t) = nullptr;
        bool (__cdecl* getDualSnapshotV2)(
            halljoy::analog_provider_v2::AnalogSnapshotHeaderV2*, std::uint32_t,
            halljoy::analog_provider_v2::AnalogDeviceV2*, std::uint32_t, std::uint32_t,
            halljoy::analog_provider_v2::AnalogSampleV2*, std::uint32_t, std::uint32_t,
            HallJoyDenseSnapshot::DeviceV1*, std::uint32_t, std::uint32_t) = nullptr;
        std::uint64_t (__cdecl* waitForSnapshotUpdate)(std::uint64_t, std::uint32_t) = nullptr;
        void (__cdecl* setDiagnosticCheckpoint)(volatile LONG*) = nullptr;
        void (__cdecl* setDiagnosticTransportError)(volatile LONG*) = nullptr;
        const std::uint32_t* abiVersion = nullptr;
    };

    template<typename T>
    bool Resolve(HMODULE module, const char* name, T& out)
    {
        out = reinterpret_cast<T>(GetProcAddress(module, name));
        return out != nullptr;
    }

    bool LoadHostApi(HostApi& api, const std::wstring& pluginPath)
    {
        HostLog(L"load direct ABI1 plugin path=%s", pluginPath.c_str());
        api.module = LoadLibraryW(pluginPath.c_str());
        if (!api.module)
        {
            HostLog(L"LoadLibrary direct plugin failed err=%lu", GetLastError());
            return false;
        }

        bool ok = true;
        ok = Resolve(api.module, "name", api.name) && ok;
        ok = Resolve(api.module, "initialise", api.initialise) && ok;
        ok = Resolve(api.module, "is_initialised", api.isInitialised) && ok;
        ok = Resolve(api.module, "unload", api.unload) && ok;
        Resolve(api.module, "halljoy_unload_bounded", api.unloadBounded);
        ok = Resolve(api.module, "read_full_buffer", api.readFullBuffer) && ok;
        Resolve(api.module, "halljoy_get_device_telemetry", api.getDeviceTelemetry);
        Resolve(api.module, "halljoy_get_dense_snapshots", api.getDenseSnapshots);
        ok = Resolve(api.module, "halljoy_get_provider_snapshot_v2", api.getProviderSnapshotV2) && ok;
        ok = Resolve(api.module, "halljoy_get_dual_snapshot_v2", api.getDualSnapshotV2) && ok;
        Resolve(api.module, "halljoy_wait_for_snapshot_update", api.waitForSnapshotUpdate);
        Resolve(api.module, "halljoy_set_diagnostic_checkpoint", api.setDiagnosticCheckpoint);
        Resolve(api.module, "halljoy_set_diagnostic_transport_error", api.setDiagnosticTransportError);
        api.abiVersion = reinterpret_cast<const std::uint32_t*>(
            GetProcAddress(api.module, "ANALOG_SDK_PLUGIN_ABI_VERSION"));
        ok = api.abiVersion != nullptr && *api.abiVersion == 1 && ok;
        if (!ok)
        {
            HostLog(L"mandatory direct plugin exports missing or ABI mismatch abi=%lu",
                api.abiVersion ? static_cast<unsigned long>(*api.abiVersion) : 0ul);
            FreeLibrary(api.module);
            api = HostApi{};
            return false;
        }

        const char* pluginName = api.name ? api.name() : nullptr;
        HostLog(L"direct plugin loaded base=%p abi=%lu name=%S sdk_layer=bypassed",
            api.module, static_cast<unsigned long>(*api.abiVersion),
            pluginName ? pluginName : "<null>");
        return true;
    }

    void PublishHostError(SharedState* shared, LONG error, LONG initResult);

    bool UnloadHostPlugin(HostApi& api, SharedState* shared)
    {
        const bool joined = api.unloadBounded ? api.unloadBounded(3000u) : (api.unload(), true);
        if (joined)
            return true;
        constexpr LONG kUnloadTimeout = static_cast<LONG>(0xE048554Cu); // "UL"
        PublishHostError(shared, kUnloadTimeout, WootingAnalogResult_Failure);
        HostLog(L"bounded plugin unload incomplete; terminating isolated child without FreeLibrary/CRT teardown");
        TerminateProcess(GetCurrentProcess(), static_cast<UINT>(kUnloadTimeout));
        return false;
    }

    void PublishHostError(SharedState* shared, LONG error, LONG initResult)
    {
        if (!shared) return;
        InterlockedExchange(&shared->lastError, error);
        InterlockedExchange(&shared->initResult, initResult);
        InterlockedExchange(&shared->status, Status_Error);
        InterlockedExchange64(&shared->heartbeatTickMs, static_cast<LONG64>(GetTickCount64()));
    }

    struct ProviderPlaneCommitV1 final
    {
        std::uint64_t planeGeneration = 0;
        std::uint64_t transactionToken = 0;
        std::uint32_t committedSlot =
            halljoy::provider_v2_data_plane::kSlotCount;
        std::uint32_t requiredDeviceCount = 0;
        std::uint32_t requiredSampleCount = 0;
    };

    void PublishSnapshot(SharedState* shared,
        const unsigned short* codes, const float* values, int count,
        const float* denseValues,
        const HallJoyDenseSnapshot::DeviceV1* denseDevices, int denseDeviceCount,
        std::uint64_t snapshotTimestampUs,
        int rawResult, unsigned long long polls, unsigned long long successful,
        const HallJoyPluginTelemetry::DeviceV1* deviceTelemetry, int deviceTelemetryCount,
        const ProviderPlaneCommitV1* providerPlaneCommit,
        HANDLE snapshotEvent)
    {
        if (!shared) return;
        count = std::clamp(count, 0, static_cast<int>(kMaxKeys));
        denseDeviceCount = std::clamp(denseDeviceCount, 0, static_cast<int>(kMaxDevices));

        InterlockedIncrement(&shared->snapshotSequence); // odd
        MemoryBarrier();
        shared->keyCount = count;
        for (int i = 0; i < count; ++i)
        {
            shared->codes[i] = codes[i];
            shared->values[i] = values[i];
        }
        for (int i = count; i < static_cast<int>(kMaxKeys); ++i)
        {
            shared->codes[i] = 0;
            shared->values[i] = 0.0f;
        }

        LONG denseActive = 0;
        for (int code = 0; code < static_cast<int>(kMaxKeys); ++code)
        {
            const float value = denseValues ? std::clamp(denseValues[code], 0.0f, 1.0f) : 0.0f;
            shared->denseValues[code] = value;
            if (value > 0.0f)
                ++denseActive;
        }
        shared->denseActiveKeyCount = denseActive;
        shared->denseDeviceCount = denseDeviceCount;
        for (int i = 0; i < denseDeviceCount; ++i)
            shared->denseDevices[i] = denseDevices[i];
        for (int i = denseDeviceCount; i < static_cast<int>(kMaxDevices); ++i)
            shared->denseDevices[i] = HallJoyDenseSnapshot::DeviceV1{};

        shared->lastError = rawResult < 0 ? rawResult : 0;
        shared->pollCounterLow = static_cast<LONG>(polls & 0x7FFFFFFF);
        InterlockedExchange64(&shared->totalPolls, static_cast<LONG64>(polls));
        InterlockedExchange64(&shared->totalSuccessfulPolls, static_cast<LONG64>(successful));
        InterlockedIncrement64(&shared->snapshotGeneration);
        InterlockedExchange64(&shared->snapshotTimestampUs,
            static_cast<LONG64>(snapshotTimestampUs != 0 ? snapshotTimestampUs : HostNowUs()));
        const int telemetryCount = std::clamp(deviceTelemetryCount, 0, static_cast<int>(kMaxDevices));
        shared->deviceTelemetryCount = telemetryCount;
        for (int i = 0; i < telemetryCount; ++i)
            shared->deviceTelemetry[i] = deviceTelemetry[i];
        for (int i = telemetryCount; i < static_cast<int>(kMaxDevices); ++i)
            shared->deviceTelemetry[i] = HallJoyPluginTelemetry::DeviceV1{};
        if (providerPlaneCommit)
        {
            shared->providerV2PlaneDualCoherent = 1;
            shared->providerV2PlaneGeneration = static_cast<LONG64>(
                providerPlaneCommit->planeGeneration);
            shared->providerV2PlaneRequiredDeviceCount = static_cast<LONG>(
                providerPlaneCommit->requiredDeviceCount);
            shared->providerV2PlaneRequiredSampleCount = static_cast<LONG>(
                providerPlaneCommit->requiredSampleCount);
            shared->providerV2PlaneCommittedSlot = static_cast<LONG>(
                providerPlaneCommit->committedSlot);
            shared->providerV2PlaneTransactionToken = static_cast<LONG64>(
                providerPlaneCommit->transactionToken);
            shared->providerV2PlaneStatus = ProviderPlane_Committed;
        }
        else
        {
            shared->providerV2PlaneDualCoherent = 0;
            const LONG planeStatus = shared->providerV2PlaneStatus;
            if (planeStatus != ProviderPlane_ResizeRequested &&
                planeStatus != ProviderPlane_Error)
            {
                shared->providerV2PlaneTransactionToken = 0;
                shared->providerV2PlaneCommittedSlot = -1;
                shared->providerV2PlaneStatus = ProviderPlane_Unavailable;
            }
        }
        const LONG64 now = static_cast<LONG64>(GetTickCount64());
        InterlockedExchange64(&shared->heartbeatTickMs, now);
        InterlockedExchange64(&shared->lastPublishTickMs, now);
        MemoryBarrier();
        InterlockedIncrement(&shared->snapshotSequence); // even
        if (snapshotEvent)
            SetEvent(snapshotEvent);
    }

    void InvalidateSnapshot(SharedState* shared, LONG status, LONG error, HANDLE snapshotEvent)
    {
        if (!shared) return;
        InterlockedIncrement(&shared->snapshotSequence); // odd
        MemoryBarrier();
        shared->keyCount = 0;
        shared->denseActiveKeyCount = 0;
        shared->denseDeviceCount = 0;
        shared->deviceTelemetryCount = 0;
        for (int i = 0; i < static_cast<int>(kMaxDevices); ++i)
        {
            shared->deviceTelemetry[i] = HallJoyPluginTelemetry::DeviceV1{};
            shared->denseDevices[i] = HallJoyDenseSnapshot::DeviceV1{};
        }
        for (int i = 0; i < static_cast<int>(kMaxKeys); ++i)
        {
            shared->codes[i] = 0;
            shared->values[i] = 0.0f;
            shared->denseValues[i] = 0.0f;
        }
        shared->providerV2PlaneDualCoherent = 0;
        const LONG planeStatus = shared->providerV2PlaneStatus;
        if (planeStatus != ProviderPlane_ResizeRequested)
        {
            shared->providerV2PlaneTransactionToken = 0;
            shared->providerV2PlaneCommittedSlot = -1;
            if (planeStatus != ProviderPlane_Error)
                shared->providerV2PlaneStatus = ProviderPlane_Unavailable;
        }
        shared->lastError = error;
        InterlockedIncrement64(&shared->snapshotGeneration);
        InterlockedExchange64(&shared->snapshotTimestampUs, static_cast<LONG64>(HostNowUs()));
        const LONG64 now = static_cast<LONG64>(GetTickCount64());
        InterlockedExchange64(&shared->heartbeatTickMs, now);
        InterlockedExchange64(&shared->lastPublishTickMs, now);
        MemoryBarrier();
        InterlockedIncrement(&shared->snapshotSequence); // even
        InterlockedExchange(&shared->status, status);
        if (snapshotEvent)
            SetEvent(snapshotEvent);
    }

    void PublishProviderPlaneMapped(SharedState* shared,
        const halljoy::provider_v2_data_plane::ParentPlaneOwner& plane) noexcept
    {
        if (!shared)
            return;
        InterlockedExchange(&shared->providerV2PlaneDeviceCapacity,
            static_cast<LONG>(plane.Layout().deviceCapacity));
        InterlockedExchange(&shared->providerV2PlaneSampleCapacity,
            static_cast<LONG>(plane.Layout().sampleCapacity));
        InterlockedExchange(&shared->providerV2PlaneRequiredDeviceCount, 0);
        InterlockedExchange(&shared->providerV2PlaneRequiredSampleCount, 0);
        InterlockedExchange(&shared->providerV2PlaneCommittedSlot, -1);
        InterlockedExchange(&shared->providerV2PlaneDualCoherent, 0);
        InterlockedExchange64(&shared->providerV2PlaneGeneration,
            static_cast<LONG64>(plane.PlaneGeneration()));
        InterlockedExchange64(&shared->providerV2PlaneMappingBytes,
            static_cast<LONG64>(plane.MappingBytes()));
        InterlockedExchange64(&shared->providerV2PlaneTransactionToken, 0);
        InterlockedExchange(&shared->providerV2PlaneParentReadOnly,
            plane.ParentWriteMappingRejected() ? 1 : 0);
        MemoryBarrier();
        InterlockedExchange(&shared->providerV2PlaneStatus,
            ProviderPlane_Mapped);
    }

    void PublishProviderPlaneDemand(SharedState* shared,
        std::uint64_t planeGeneration, std::uint32_t requiredDevices,
        std::uint32_t requiredSamples) noexcept
    {
        if (!shared)
            return;
        InterlockedExchange64(&shared->providerV2PlaneGeneration,
            static_cast<LONG64>(planeGeneration));
        InterlockedExchange(&shared->providerV2PlaneRequiredDeviceCount,
            static_cast<LONG>(requiredDevices));
        InterlockedExchange(&shared->providerV2PlaneRequiredSampleCount,
            static_cast<LONG>(requiredSamples));
        InterlockedExchange64(&shared->providerV2PlaneTransactionToken, 0);
        InterlockedExchange(&shared->providerV2PlaneCommittedSlot, -1);
        InterlockedExchange(&shared->providerV2PlaneDualCoherent, 0);
        MemoryBarrier();
        InterlockedExchange(&shared->providerV2PlaneStatus,
            ProviderPlane_ResizeRequested);
    }

    void PublishProviderPlaneError(SharedState* shared, LONG error) noexcept
    {
        if (!shared)
            return;
        InterlockedIncrement(&shared->providerV2PlaneFailureCount);
        InterlockedExchange(&shared->providerV2PlaneDualCoherent, 0);
        InterlockedExchange(&shared->lastError, error);
        MemoryBarrier();
        InterlockedExchange(&shared->providerV2PlaneStatus,
            ProviderPlane_Error);
    }

    struct HostLaunchContext
    {
        DWORD ownerPid = 0;
        unsigned long long nonce = 0;
        HANDLE mapping = nullptr;
        HANDLE stopEvent = nullptr;
        HANDLE snapshotEvent = nullptr;
        HANDLE ownerProcess = nullptr;
        HANDLE providerPlaneMapping = nullptr;
        std::size_t providerPlaneMappingBytes = 0;
        std::uint64_t providerPlaneGeneration = 0;
        std::wstring privatePluginPath;
    };

    struct HostPollBuffers
    {
        std::array<unsigned short, kMaxKeys> rawCodes{};
        std::array<float, kMaxKeys> rawValues{};
        std::array<unsigned short, kMaxKeys> validCodes{};
        std::array<float, kMaxKeys> validValues{};
        std::array<float, kMaxKeys> mergedDense{};
        std::array<HallJoyDenseSnapshot::DeviceV1, kMaxDevices> rawDenseDevices{};
        std::array<HallJoyDenseSnapshot::DeviceV1, kMaxDevices> validDenseDevices{};
        std::array<HallJoyPluginTelemetry::DeviceV1, kMaxDevices> pluginTelemetry{};
        halljoy::analog_provider_v2::AnalogSnapshotHeaderV2
            providerPlaneHeader{};
        std::vector<halljoy::analog_provider_v2::AnalogDeviceV2>
            providerPlaneDevices;
        std::vector<halljoy::analog_provider_v2::AnalogSampleV2>
            providerPlaneSamples;
        std::vector<HallJoyDenseSnapshot::DeviceV1>
            providerPlaneDenseDevices;
    };

    bool ParseHandleArgument(const wchar_t* text, HANDLE& handle) noexcept
    {
        if (!text || !*text)
            return false;
        wchar_t* end = nullptr;
        const unsigned long long value = _wcstoui64(text, &end, 16);
        if (end == text || *end != L'\0' || value == 0 || value > UINTPTR_MAX)
            return false;
        handle = reinterpret_cast<HANDLE>(static_cast<std::uintptr_t>(value));
        return true;
    }

    bool ParseHostCommand(HostLaunchContext& launch)
    {
        int argc = 0;
        LPWSTR* argv = CommandLineToArgvW(GetCommandLineW(), &argc);
        if (!argv)
            return false;
        bool found = false;
        for (int i = 1; i + 10 < argc; ++i)
        {
            if (_wcsicmp(argv[i], kHostArg) == 0)
            {
                wchar_t* endPid = nullptr;
                wchar_t* endNonce = nullptr;
                wchar_t* endMappingBytes = nullptr;
                wchar_t* endPlaneGeneration = nullptr;
                const unsigned long pidValue = wcstoul(argv[i + 1], &endPid, 10);
                const unsigned long long nonceValue = _wcstoui64(argv[i + 2], &endNonce, 16);
                const unsigned long long mappingBytesValue =
                    _wcstoui64(argv[i + 8], &endMappingBytes, 16);
                const unsigned long long planeGenerationValue =
                    _wcstoui64(argv[i + 9], &endPlaneGeneration, 16);
                HANDLE mapping = nullptr;
                HANDLE stopEvent = nullptr;
                HANDLE snapshotEvent = nullptr;
                HANDLE ownerProcess = nullptr;
                HANDLE providerPlaneMapping = nullptr;
                if (endPid != argv[i + 1] && *endPid == L'\0' &&
                    endNonce != argv[i + 2] && *endNonce == L'\0' &&
                    endMappingBytes != argv[i + 8] && *endMappingBytes == L'\0' &&
                    endPlaneGeneration != argv[i + 9] && *endPlaneGeneration == L'\0' &&
                    pidValue != 0 && nonceValue != 0 &&
                    mappingBytesValue >= sizeof(
                        halljoy::provider_v2_data_plane::MappingHeaderV1) &&
                    mappingBytesValue <= SIZE_MAX && planeGenerationValue != 0 &&
                    ParseHandleArgument(argv[i + 3], mapping) &&
                    ParseHandleArgument(argv[i + 4], stopEvent) &&
                    ParseHandleArgument(argv[i + 5], snapshotEvent) &&
                    ParseHandleArgument(argv[i + 6], ownerProcess) &&
                    ParseHandleArgument(argv[i + 7], providerPlaneMapping) &&
                    argv[i + 10][0] != L'\0')
                {
                    launch.ownerPid = static_cast<DWORD>(pidValue);
                    launch.nonce = nonceValue;
                    launch.mapping = mapping;
                    launch.stopEvent = stopEvent;
                    launch.snapshotEvent = snapshotEvent;
                    launch.ownerProcess = ownerProcess;
                    launch.providerPlaneMapping = providerPlaneMapping;
                    launch.providerPlaneMappingBytes =
                        static_cast<std::size_t>(mappingBytesValue);
                    launch.providerPlaneGeneration = planeGenerationValue;
                    launch.privatePluginPath = argv[i + 10];
                    found = true;
                }
                break;
            }
        }
        LocalFree(argv);
        return found;
    }

    int RunHostImpl(const HostLaunchContext& launch)
    {
        HANDLE mapping = launch.mapping;
        HANDLE stopEvent = launch.stopEvent;
        HANDLE snapshotEvent = launch.snapshotEvent;
        HANDLE ownerProcess = launch.ownerProcess;
        halljoy::provider_v2_data_plane::ChildPlaneWriter providerPlane;
        DWORD providerPlaneOpenError = ERROR_SUCCESS;
        if (!providerPlane.Open(launch.providerPlaneMapping,
            launch.providerPlaneMappingBytes, launch.providerPlaneGeneration,
            launch.nonce, &providerPlaneOpenError))
        {
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            CloseHandle(mapping);
            return 40;
        }
        DWORD flags = 0;
        if (!GetHandleInformation(mapping, &flags) ||
            !GetHandleInformation(stopEvent, &flags) ||
            !GetHandleInformation(snapshotEvent, &flags) ||
            !GetHandleInformation(ownerProcess, &flags))
            return 31;
        auto* shared = static_cast<SharedState*>(MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(SharedState)));
        if (!shared)
        {
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            CloseHandle(mapping);
            return 32;
        }
        if (shared->magic != kMagic || shared->version != kVersion ||
            shared->structSize != sizeof(SharedState) ||
            InterlockedCompareExchange(&shared->ownerPid, 0, 0) != static_cast<LONG>(launch.ownerPid) ||
            InterlockedCompareExchange64(&shared->launchNonce, 0, 0) != static_cast<LONG64>(launch.nonce) ||
            GetProcessId(ownerProcess) != launch.ownerPid)
        {
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            UnmapViewOfFile(shared);
            CloseHandle(mapping);
            return 39;
        }
        g_hostFaultShared.store(shared, std::memory_order_release);
        g_hostFaultSnapshotEvent.store(snapshotEvent, std::memory_order_release);

        HostSetCheckpoint(shared, Checkpoint_ProcessStart);
        InterlockedExchange(&shared->hostPid, static_cast<LONG>(GetCurrentProcessId()));
        InterlockedExchange(&shared->status, Status_Starting);
        InterlockedExchange64(&shared->heartbeatTickMs, static_cast<LONG64>(GetTickCount64()));
        HostLog(L"session start owner_pid=%lu nonce=%016llX transport=inherited_handles shared=%p provider_plane_generation=%llu provider_plane_bytes=%llu provider_plane_devices=%u provider_plane_samples=%u",
            launch.ownerPid, launch.nonce, shared,
            static_cast<unsigned long long>(providerPlane.PlaneGeneration()),
            static_cast<unsigned long long>(launch.providerPlaneMappingBytes),
            providerPlane.Layout().deviceCapacity,
            providerPlane.Layout().sampleCapacity);

        HostApi api;
        HostSetCheckpoint(shared, Checkpoint_LoadSdk);
        HANDLE verifiedPluginLease = nullptr;
        if (!EmbeddedAnalogStack_OpenVerifiedPrivatePlugin(
                GetModuleHandleW(nullptr), launch.privatePluginPath.c_str(), &verifiedPluginLease))
        {
            PublishHostError(shared, static_cast<LONG>(GetLastError()), WootingAnalogResult_DLLNotFound);
            g_hostFaultSnapshotEvent.store(nullptr, std::memory_order_release);
            g_hostFaultShared.store(nullptr, std::memory_order_release);
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            UnmapViewOfFile(shared);
            CloseHandle(mapping);
            return kHostExitPluginLoadFailed;
        }
        if (!LoadHostApi(api, launch.privatePluginPath))
        {
            CloseHandle(verifiedPluginLease);
            PublishHostError(shared, static_cast<LONG>(GetLastError()), WootingAnalogResult_DLLNotFound);
            g_hostFaultSnapshotEvent.store(nullptr, std::memory_order_release);
            g_hostFaultShared.store(nullptr, std::memory_order_release);
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            UnmapViewOfFile(shared);
            CloseHandle(mapping);
            return kHostExitPluginLoadFailed;
        }
        CloseHandle(verifiedPluginLease);

        if (api.setDiagnosticCheckpoint)
        {
            api.setDiagnosticCheckpoint(&shared->checkpoint);
            HostLog(L"plugin checkpoint bridge enabled target=%p", &shared->checkpoint);
        }
        else
        {
            HostLog(L"plugin checkpoint bridge unavailable");
        }
        if (api.setDiagnosticTransportError)
        {
            InterlockedExchange(&shared->transportError, 0);
            api.setDiagnosticTransportError(&shared->transportError);
            HostLog(L"plugin transport-error bridge enabled target=%p", &shared->transportError);
        }
        else
        {
            HostLog(L"plugin transport-error bridge unavailable");
        }

        HostSetCheckpoint(shared, Checkpoint_SdkInitialise);
        const int initResult = api.initialise(nullptr, nullptr);
        InterlockedExchange(&shared->initResult, initResult);
        HostLog(L"SDK initialise result=%d", initResult);
        if (initResult < 0)
        {
            PublishHostError(shared, initResult, initResult);
            if (!UnloadHostPlugin(api, shared))
                return 38;
            FreeLibrary(api.module);
            g_hostFaultSnapshotEvent.store(nullptr, std::memory_order_release);
            g_hostFaultShared.store(nullptr, std::memory_order_release);
            CloseHandle(ownerProcess);
            CloseHandle(snapshotEvent);
            CloseHandle(stopEvent);
            UnmapViewOfFile(shared);
            CloseHandle(mapping);
            return 35;
        }

        // The direct Universal Analog Plugin ABI always publishes HID usage
        // codes. There is no SDK keycode-conversion layer in this process.
        HostSetCheckpoint(shared, Checkpoint_SetKeycodeMode);
        InterlockedExchange(&shared->requestedKeycodeMode, WootingAnalog_KeycodeType_HID);
        InterlockedExchange(&shared->appliedKeycodeMode, WootingAnalog_KeycodeType_HID);
        HostLog(L"keycode mode fixed to HID by direct ABI1 path");
        HostLog(L"snapshot scheduling=%s dense_device_api=%d dense_key_count=%u",
            api.waitForSnapshotUpdate ? L"event_driven" : L"1ms_fallback",
            api.getDenseSnapshots ? 1 : 0, static_cast<unsigned>(kMaxKeys));
        // Status remains Starting/Restarting until the first coherent snapshot
        // (including a valid all-zero snapshot) has been published below.

        unsigned long long polls = 0;
        unsigned long long successful = 0;
        unsigned int consecutivePluginErrors = 0;
        int hostExitCode = 0;
        ULONGLONG lastStats = GetTickCount64();
        std::uint64_t observedPluginGeneration = 0;
        auto buffers = std::make_unique<HostPollBuffers>();
        buffers->providerPlaneDevices.resize(
            providerPlane.Layout().deviceCapacity);
        buffers->providerPlaneSamples.resize(
            providerPlane.Layout().sampleCapacity);
        buffers->providerPlaneDenseDevices.resize(
            providerPlane.Layout().deviceCapacity);
        std::uint64_t providerPlaneTransaction =
            providerPlane.PlaneGeneration() << 32;
        int validDenseDeviceCount = 0;
        std::uint64_t snapshotTimestampUs = 0;
        int pluginTelemetryCount = 0;
        ULONGLONG nextTelemetryRefresh = 0;
        halljoy::observation::host_history::Child observationHistory;

        for (;;)
        {
            if (WaitForSingleObject(stopEvent, 0) == WAIT_OBJECT_0 ||
                WaitForSingleObject(ownerProcess, 0) == WAIT_OBJECT_0)
                break;

            observationHistory.Refresh(*shared);
            HostSetCheckpoint(shared, Checkpoint_WaitForPoll);
            if (api.waitForSnapshotUpdate)
            {
                // Wake immediately for fresh data from any device worker. The
                // 50 ms timeout is a heartbeat only; it does not pace device I/O.
                observedPluginGeneration = api.waitForSnapshotUpdate(observedPluginGeneration, 50);
            }
            else if (WaitForSingleObject(stopEvent, 1) == WAIT_OBJECT_0)
            {
                break;
            }

            if (WaitForSingleObject(stopEvent, 0) == WAIT_OBJECT_0 ||
                WaitForSingleObject(ownerProcess, 0) == WAIT_OBJECT_0)
                break;

            const ULONGLONG now = GetTickCount64();
            const LONG requestedMode = InterlockedCompareExchange(&shared->requestedKeycodeMode, 0, 0);
            if (requestedMode != WootingAnalog_KeycodeType_HID)
            {
                InterlockedExchange(&shared->lastError, WootingAnalogResult_NotAvailable);
                InterlockedExchange(&shared->requestedKeycodeMode, WootingAnalog_KeycodeType_HID);
                InterlockedExchange(&shared->appliedKeycodeMode, WootingAnalog_KeycodeType_HID);
                HostLog(L"non-HID keycode request=%ld rejected by direct ABI1 path", requestedMode);
            }

            if (api.getDeviceTelemetry && now >= nextTelemetryRefresh)
            {
                pluginTelemetryCount = static_cast<int>(api.getDeviceTelemetry(
                    buffers->pluginTelemetry.data(),
                    static_cast<std::uint32_t>(buffers->pluginTelemetry.size()),
                    static_cast<std::uint32_t>(sizeof(buffers->pluginTelemetry[0]))));
                pluginTelemetryCount = std::clamp(
                    pluginTelemetryCount, 0,
                    static_cast<int>(buffers->pluginTelemetry.size()));
                nextTelemetryRefresh = now + 250;
            }

            ++polls;
            const LONG cppFaultAfter = InterlockedCompareExchange(
                &shared->diagnosticCppFaultAfterPolls, 0, 0);
            if (cppFaultAfter > 0 && polls >= static_cast<unsigned long long>(cppFaultAfter))
            {
                InterlockedExchange(&shared->diagnosticCppFaultAfterPolls, 0);
                HostSetCheckpoint(shared, Checkpoint_BeforeReadFullBuffer);
                throw std::runtime_error("simulated child-host C++ fault");
            }
            const LONG crashAfter = InterlockedCompareExchange(&shared->diagnosticCrashAfterPolls, 0, 0);
            if (crashAfter > 0 && polls >= static_cast<unsigned long long>(crashAfter))
            {
                InterlockedExchange(&shared->diagnosticCrashAfterPolls, 0);
                HostSetCheckpoint(shared, Checkpoint_BeforeReadFullBuffer);
                HostLog(L"intentional isolated crash self-test at poll=%llu", polls);
                using CrashFn = void(*)();
                reinterpret_cast<CrashFn>(static_cast<uintptr_t>(0x21))();
            }
            HostSetCheckpoint(shared, Checkpoint_BeforeReadFullBuffer);
            const int result = api.readFullBuffer(
                buffers->rawCodes.data(), buffers->rawValues.data(),
                static_cast<unsigned int>(buffers->rawCodes.size()),
                static_cast<PluginDeviceId>(0));
            HostSetCheckpoint(shared, Checkpoint_AfterReadFullBuffer);

            int validCount = 0;
            validDenseDeviceCount = 0;
            snapshotTimestampUs = HostNowUs();
            buffers->mergedDense.fill(0.0f);
            buffers->providerPlaneHeader = halljoy::analog_provider_v2::AnalogSnapshotHeaderV2{};
            for (auto& item : buffers->validDenseDevices)
                item = HallJoyDenseSnapshot::DeviceV1{};
            bool providerPlaneDualCoherent = false;
            ProviderPlaneCommitV1 providerPlaneCommit{};
            bool providerPlaneCommitted = false;

            if (result >= 0)
            {
                consecutivePluginErrors = 0;
                HostSetCheckpoint(shared, Checkpoint_ValidateSnapshot);
                const int n = std::min(result, static_cast<int>(kMaxKeys));
                for (int i = 0; i < n; ++i)
                {
                    const unsigned short code = buffers->rawCodes[static_cast<size_t>(i)];
                    const float value = buffers->rawValues[static_cast<size_t>(i)];
                    if (code >= kMaxKeys || !std::isfinite(value))
                    {
                        InterlockedIncrement(&shared->invalidSnapshotCount);
                        continue;
                    }
                    buffers->validCodes[static_cast<size_t>(validCount)] = code;
                    buffers->validValues[static_cast<size_t>(validCount)] =
                        std::clamp(value, 0.0f, 1.0f);
                    ++validCount;
                }

                auto* const planeDevices = buffers->providerPlaneDevices.empty()
                    ? nullptr : buffers->providerPlaneDevices.data();
                auto* const planeSamples = buffers->providerPlaneSamples.empty()
                    ? nullptr : buffers->providerPlaneSamples.data();
                auto* const planeDenseDevices =
                    buffers->providerPlaneDenseDevices.empty()
                    ? nullptr : buffers->providerPlaneDenseDevices.data();
                const bool hasDynamicCapacity = planeDevices && planeSamples &&
                    planeDenseDevices;
                const bool planeCaptureOk = hasDynamicCapacity
                    ? api.getDualSnapshotV2(
                        &buffers->providerPlaneHeader,
                        static_cast<std::uint32_t>(
                            sizeof(buffers->providerPlaneHeader)),
                        planeDevices,
                        static_cast<std::uint32_t>(
                            buffers->providerPlaneDevices.size()),
                        static_cast<std::uint32_t>(
                            sizeof(halljoy::analog_provider_v2::AnalogDeviceV2)),
                        planeSamples,
                        static_cast<std::uint32_t>(
                            buffers->providerPlaneSamples.size()),
                        static_cast<std::uint32_t>(
                            sizeof(halljoy::analog_provider_v2::AnalogSampleV2)),
                        planeDenseDevices,
                        static_cast<std::uint32_t>(
                            buffers->providerPlaneDenseDevices.size()),
                        static_cast<std::uint32_t>(
                            sizeof(HallJoyDenseSnapshot::DeviceV1)))
                    : api.getProviderSnapshotV2(
                    &buffers->providerPlaneHeader,
                    static_cast<std::uint32_t>(
                        sizeof(buffers->providerPlaneHeader)),
                    planeDevices,
                    static_cast<std::uint32_t>(
                        buffers->providerPlaneDevices.size()),
                    static_cast<std::uint32_t>(
                        sizeof(halljoy::analog_provider_v2::AnalogDeviceV2)),
                    planeSamples,
                    static_cast<std::uint32_t>(
                        buffers->providerPlaneSamples.size()),
                    static_cast<std::uint32_t>(
                        sizeof(halljoy::analog_provider_v2::AnalogSampleV2)));
                if (planeCaptureOk)
                {
                    buffers->providerPlaneHeader.providerGeneration =
                        static_cast<std::uint64_t>(InterlockedCompareExchange64(
                            &shared->launchNonce, 0, 0));
                    const auto capacityPlan =
                        halljoy::provider_v2_data_plane::PlanCapacity(
                            providerPlane.Layout().deviceCapacity,
                            providerPlane.Layout().sampleCapacity,
                            buffers->providerPlaneHeader.requiredDeviceCount,
                            buffers->providerPlaneHeader.requiredSampleCount);
                    if (capacityPlan.action ==
                        halljoy::provider_v2_data_plane::CapacityAction::Replace)
                    {
                        PublishProviderPlaneDemand(shared,
                            providerPlane.PlaneGeneration(),
                            buffers->providerPlaneHeader.requiredDeviceCount,
                            buffers->providerPlaneHeader.requiredSampleCount);
                        hostExitCode = static_cast<int>(
                            kHostExitProviderPlaneResize);
                        InvalidateSnapshot(shared, Status_Restarting,
                            static_cast<LONG>(kHostExitProviderPlaneResize),
                            snapshotEvent);
                        HostLog(L"provider plane resize requested generation=%llu current_devices=%u current_samples=%u required_devices=%u required_samples=%u",
                            static_cast<unsigned long long>(
                                providerPlane.PlaneGeneration()),
                            providerPlane.Layout().deviceCapacity,
                            providerPlane.Layout().sampleCapacity,
                            buffers->providerPlaneHeader.requiredDeviceCount,
                            buffers->providerPlaneHeader.requiredSampleCount);
                        break;
                    }
                    if (capacityPlan.action ==
                        halljoy::provider_v2_data_plane::CapacityAction::Reject)
                    {
                        PublishProviderPlaneError(shared,
                            ERROR_INVALID_DATA);
                    }
                    else if (hasDynamicCapacity &&
                        halljoy::uap_parent_snapshot::ValidateDualViews(
                            buffers->providerPlaneHeader, planeDevices,
                            buffers->providerPlaneDevices.size(), planeSamples,
                            buffers->providerPlaneSamples.size(),
                            planeDenseDevices,
                            buffers->providerPlaneHeader.deviceCount) ==
                            halljoy::uap_parent_snapshot::ValidationError::None &&
                        halljoy::analog_provider_v2::IsAuthoritative(
                            buffers->providerPlaneHeader) &&
                        halljoy::analog_provider_v2::ValidateSnapshot(
                            buffers->providerPlaneHeader, planeDevices,
                            buffers->providerPlaneDevices.size(), planeSamples,
                            buffers->providerPlaneSamples.size()) ==
                            halljoy::analog_provider_v2::
                                SnapshotValidationError::None)
                    {
                        ++providerPlaneTransaction;
                        if (providerPlaneTransaction == 0)
                            ++providerPlaneTransaction;
                        std::uint32_t committedSlot =
                            halljoy::provider_v2_data_plane::kSlotCount;
                        DWORD publishError = ERROR_SUCCESS;
                        if (providerPlane.Publish(
                            buffers->providerPlaneHeader, planeDevices,
                            planeSamples, providerPlaneTransaction,
                            &committedSlot, &publishError))
                        {
                            providerPlaneCommit.planeGeneration =
                                providerPlane.PlaneGeneration();
                            providerPlaneCommit.transactionToken =
                                providerPlaneTransaction;
                            providerPlaneCommit.committedSlot = committedSlot;
                            providerPlaneCommit.requiredDeviceCount =
                                buffers->providerPlaneHeader.requiredDeviceCount;
                            providerPlaneCommit.requiredSampleCount =
                                buffers->providerPlaneHeader.requiredSampleCount;
                            providerPlaneCommitted = true;
                            providerPlaneDualCoherent = true;
                        }
                        else
                        {
                            PublishProviderPlaneError(shared,
                                static_cast<LONG>(publishError));
                        }
                    }
                    else
                    {
                        PublishProviderPlaneError(shared,
                            ERROR_INVALID_DATA);
                    }
                }

                if (providerPlaneDualCoherent)
                {
                    const std::uint32_t dynamicDenseCount =
                        buffers->providerPlaneHeader.deviceCount;
                    const bool fixedDenseFits =
                        dynamicDenseCount <= buffers->validDenseDevices.size();
                    for (std::uint32_t di = 0; di < dynamicDenseCount; ++di)
                    {
                        const auto& input = planeDenseDevices[di];
                        if (fixedDenseFits)
                            buffers->validDenseDevices[di] = input;
                        for (std::size_t code = 0; code < kMaxKeys; ++code)
                        {
                            buffers->mergedDense[code] = (std::max)(
                                buffers->mergedDense[code], input.values[code]);
                        }
                        snapshotTimestampUs = (std::max)(
                            snapshotTimestampUs, input.timestampUs);
                    }
                    validDenseDeviceCount = fixedDenseFits
                        ? static_cast<int>(dynamicDenseCount) : 0;

                }
                else
                {
                    // The dense compatibility route remains independently
                    // available, but it cannot qualify or substitute for the
                    // dynamic Provider V2 generation.
                    std::uint32_t rawDenseCount = 0;
                    if (api.getDenseSnapshots)
                    {
                        rawDenseCount = api.getDenseSnapshots(
                            buffers->rawDenseDevices.data(),
                            static_cast<std::uint32_t>(
                                buffers->rawDenseDevices.size()),
                            static_cast<std::uint32_t>(
                                sizeof(buffers->rawDenseDevices[0])));
                    }
                    const int denseCount = std::clamp(
                        static_cast<int>(rawDenseCount), 0,
                        static_cast<int>(kMaxDevices));
                    for (int di = 0; di < denseCount; ++di)
                    {
                        const auto& input = buffers->rawDenseDevices[
                            static_cast<std::size_t>(di)];
                        if (input.structSize != sizeof(
                                HallJoyDenseSnapshot::DeviceV1) ||
                            input.version != HallJoyDenseSnapshot::kVersion)
                        {
                            InterlockedIncrement(&shared->invalidSnapshotCount);
                            continue;
                        }
                        auto& output = buffers->validDenseDevices[
                            static_cast<std::size_t>(validDenseDeviceCount)];
                        output = input;
                        std::uint32_t active = 0;
                        for (std::size_t code = 0; code < kMaxKeys; ++code)
                        {
                            float value = input.values[code];
                            if (!std::isfinite(value))
                            {
                                value = 0.0f;
                                InterlockedIncrement(
                                    &shared->invalidSnapshotCount);
                            }
                            value = std::clamp(value, 0.0f, 1.0f);
                            output.values[code] = value;
                            buffers->mergedDense[code] = (std::max)(
                                buffers->mergedDense[code], value);
                            if (value > 0.0f)
                                ++active;
                        }
                        output.activeKeyCount = active;
                        snapshotTimestampUs = (std::max)(
                            snapshotTimestampUs, output.timestampUs);
                        ++validDenseDeviceCount;
                    }
                    if (denseCount == 0)
                    {
                        for (int i = 0; i < validCount; ++i)
                        {
                            const auto code = buffers->validCodes[
                                static_cast<std::size_t>(i)];
                            buffers->mergedDense[code] = (std::max)(
                                buffers->mergedDense[code],
                                buffers->validValues[
                                    static_cast<std::size_t>(i)]);
                        }
                    }
                    InterlockedIncrement(&shared->providerV2DualFailureCount);
                }

                // Rebuild the compatibility sparse view from the canonical dense
                // table. This deduplicates the same HID key across devices and
                // removes dependence on the plugin's sparse ordering.
                validCount = 0;
                for (std::size_t code = 0; code < buffers->mergedDense.size(); ++code)
                {
                    if (buffers->mergedDense[code] > 0.0f)
                    {
                        buffers->validCodes[static_cast<std::size_t>(validCount)] =
                            static_cast<unsigned short>(code);
                        buffers->validValues[static_cast<std::size_t>(validCount)] =
                            buffers->mergedDense[code];
                        ++validCount;
                    }
                }

                ++successful;
            }
            else
            {
                ++consecutivePluginErrors;
            }

            observationHistory.Capture(*shared,[&](auto put) {
                if(result<0) return; // Explicit empty frame fences lost devices.
                if(providerPlaneDualCoherent)
                    halljoy::observation::VisitProviderObservations(buffers->providerPlaneHeader,
                        buffers->providerPlaneDevices.data(),buffers->providerPlaneSamples.data(),put);
                else halljoy::observation::VisitDenseObservations(buffers->validDenseDevices.data(),
                    static_cast<unsigned>(validDenseDeviceCount),snapshotTimestampUs,put);
            });
            HostSetCheckpoint(shared, Checkpoint_PublishSnapshot);
            PublishSnapshot(
                shared, buffers->validCodes.data(), buffers->validValues.data(),
                result >= 0 ? validCount : 0,
                buffers->mergedDense.data(), buffers->validDenseDevices.data(),
                result >= 0 ? validDenseDeviceCount : 0, snapshotTimestampUs,
                result, polls, successful, buffers->pluginTelemetry.data(),
                pluginTelemetryCount,
                providerPlaneCommitted ? &providerPlaneCommit : nullptr,
                snapshotEvent);
            InterlockedExchange(&shared->status, Status_Ready);

            if (consecutivePluginErrors >= 4)
            {
                hostExitCode = 0xE0484944; // "HID" controlled transport restart
                HostLog(L"persistent plugin transport error result=%d transport_error=%ld count=%u; restarting isolated host",
                    result, InterlockedCompareExchange(&shared->transportError, 0, 0), consecutivePluginErrors);
                InvalidateSnapshot(shared, Status_Restarting, result, snapshotEvent);
                break;
            }

            if (now - lastStats >= kHostStatsIntervalMs)
            {
                float maxValue = 0.0f;
                for (int i = 0; i < validCount; ++i)
                    maxValue = std::max(
                        maxValue, buffers->validValues[static_cast<size_t>(i)]);
                HostLog(L"stats polls=%llu successful=%llu last_result=%d transport_error=%ld count=%d dense_devices=%d dense_generation=%lld max=%d checkpoint=%s",
                    polls, successful, result,
                    InterlockedCompareExchange(&shared->transportError, 0, 0),
                    validCount, validDenseDeviceCount,
                    InterlockedCompareExchange64(&shared->snapshotGeneration, 0, 0),
                    static_cast<int>(std::lround(maxValue * 1000.0f)),
                    CheckpointName(InterlockedCompareExchange(&shared->checkpoint, 0, 0)));
                lastStats = now;
            }
        }

        HostSetCheckpoint(shared, Checkpoint_SdkUninitialise);
#if defined(HALLJOY_ANALOG_SIMULATOR)
        if (wcsstr(GetCommandLineW(), L"--halljoy-test-analog-host-child-stop-hang"))
        {
            HostLog(L"simulated child-host shutdown hang before plugin unload");
            WaitForSingleObject(GetCurrentProcess(), INFINITE);
        }
#endif
        if (!UnloadHostPlugin(api, shared))
            return 38;
        if (api.setDiagnosticCheckpoint)
            api.setDiagnosticCheckpoint(nullptr);
        if (api.setDiagnosticTransportError)
            api.setDiagnosticTransportError(nullptr);
        HostSetCheckpoint(shared, Checkpoint_ProcessExit);
        InterlockedExchange(&shared->status, Status_Stopped);
        HostLog(L"session exit polls=%llu successful=%llu code=0x%08X", polls, successful, hostExitCode);
        FreeLibrary(api.module);
        g_hostFaultSnapshotEvent.store(nullptr, std::memory_order_release);
        g_hostFaultShared.store(nullptr, std::memory_order_release);
        CloseHandle(ownerProcess);
        CloseHandle(snapshotEvent);
        CloseHandle(stopEvent);
        UnmapViewOfFile(shared);
        CloseHandle(mapping);
        return hostExitCode;
    }

    void ChildHostOnCppFault(
        const halljoy::worker::WorkerExceptionRecord& record) noexcept
    {
        SharedState* shared = g_hostFaultShared.load(std::memory_order_acquire);
        const LONG error = record.kind == halljoy::worker::WorkerExceptionKind::StandardException
            ? static_cast<LONG>(0xE0484301u)
            : static_cast<LONG>(0xE0484302u);
        if (shared)
        {
            HostSetCheckpoint(shared, Checkpoint_ProcessExit);
            InvalidateSnapshot(shared, Status_Error, error,
                g_hostFaultSnapshotEvent.load(std::memory_order_acquire));
            InterlockedExchange(&shared->initResult, WootingAnalogResult_Failure);
        }
    }

    void ChildHostOnCppCompletion(
        const halljoy::worker::WorkerExceptionRecord&) noexcept
    {
    }

    int RunHostCpp(const HostLaunchContext& launch) noexcept
    {
        return static_cast<int>(halljoy::worker::RunWorkerEntryBarrier(
            [&] { return static_cast<std::uint32_t>(RunHostImpl(launch)); },
            ChildHostOnCppFault,
            ChildHostOnCppCompletion,
            0xE0484303u));
    }

    void ChildHostOnStructuredFault(DWORD code) noexcept
    {
        SharedState* shared = g_hostFaultShared.load(std::memory_order_acquire);
        if (shared)
        {
            HostSetCheckpoint(shared, Checkpoint_ProcessExit);
            InvalidateSnapshot(shared, Status_Error, static_cast<LONG>(code),
                g_hostFaultSnapshotEvent.load(std::memory_order_acquire));
            InterlockedExchange(&shared->initResult, WootingAnalogResult_Failure);
        }
    }

    int RunHost(const HostLaunchContext& launch) noexcept
    {
        __try
        {
            return RunHostCpp(launch);
        }
        __except (EXCEPTION_EXECUTE_HANDLER)
        {
            const DWORD code = GetExceptionCode();
            ChildHostOnStructuredFault(code);
            return static_cast<int>(code);
        }
    }

    struct ModuleRange
    {
        std::uintptr_t base = 0;
        std::uintptr_t end = 0;
        std::wstring name;
    };

    std::vector<ModuleRange> EnumerateModules(DWORD pid)
    {
        std::vector<ModuleRange> modules;
        HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        if (snapshot == INVALID_HANDLE_VALUE)
            return modules;
        MODULEENTRY32W entry{};
        entry.dwSize = sizeof(entry);
        if (Module32FirstW(snapshot, &entry))
        {
            do
            {
                ModuleRange range;
                range.base = reinterpret_cast<std::uintptr_t>(entry.modBaseAddr);
                range.end = range.base + entry.modBaseSize;
                range.name = entry.szModule;
                modules.emplace_back(std::move(range));
            } while (Module32NextW(snapshot, &entry));
        }
        CloseHandle(snapshot);
        return modules;
    }

    std::wstring ResolveAddress(std::uintptr_t address, const std::vector<ModuleRange>& modules)
    {
        for (const auto& module : modules)
        {
            if (address >= module.base && address < module.end)
            {
                wchar_t text[512]{};
                _snwprintf_s(text, _countof(text), _TRUNCATE, L"%s+0x%llX",
                    module.name.c_str(), static_cast<unsigned long long>(address - module.base));
                return text;
            }
        }
        wchar_t text[128]{};
        _snwprintf_s(text, _countof(text), _TRUNCATE, L"0x%llX",
            static_cast<unsigned long long>(address));
        return text;
    }

    bool WriteMiniDump(HANDLE process, DWORD pid, DWORD threadId,
        const EXCEPTION_RECORD& sourceRecord, const CONTEXT* sourceContext,
        const std::wstring& path)
    {
        HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, FILE_SHARE_READ, nullptr,
            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_WRITE_THROUGH, nullptr);
        if (file == INVALID_HANDLE_VALUE)
            return false;

        EXCEPTION_RECORD record = sourceRecord;
        // A chained-record pointer from the debug event belongs to the target
        // address space. Do not let DbgHelp follow it in the supervisor process.
        record.ExceptionRecord = nullptr;
        CONTEXT context{};
        EXCEPTION_POINTERS pointers{};
        MINIDUMP_EXCEPTION_INFORMATION exceptionInfo{};
        MINIDUMP_EXCEPTION_INFORMATION* exceptionInfoPtr = nullptr;
        if (sourceContext)
        {
            context = *sourceContext;
            pointers.ExceptionRecord = &record;
            pointers.ContextRecord = &context;
            exceptionInfo.ThreadId = threadId;
            exceptionInfo.ExceptionPointers = &pointers;
            exceptionInfo.ClientPointers = FALSE;
            exceptionInfoPtr = &exceptionInfo;
        }

        const MINIDUMP_TYPE type = static_cast<MINIDUMP_TYPE>(
            MiniDumpNormal |
            MiniDumpWithThreadInfo |
            MiniDumpWithUnloadedModules |
            MiniDumpWithIndirectlyReferencedMemory |
            MiniDumpWithDataSegs |
            MiniDumpWithFullMemoryInfo |
            MiniDumpIgnoreInaccessibleMemory);
        const BOOL ok = MiniDumpWriteDump(process, pid, file, type,
            exceptionInfoPtr, nullptr, nullptr);
        FlushFileBuffers(file);
        CloseHandle(file);
        return ok != FALSE;
    }

    void WriteHostCrashReport(HANDLE process, DWORD pid, DWORD threadId,
        const EXCEPTION_DEBUG_INFO& exceptionInfo, SharedState* shared, const wchar_t* reason)
    {
        const auto modules = EnumerateModules(pid);
        HANDLE thread = OpenThread(THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE, threadId);
        CONTEXT context{};
        context.ContextFlags = CONTEXT_ALL;
        const bool gotContext = thread && GetThreadContext(thread, &context);

        const std::wstring latest = BuildPathNearExe(L"HallJoyAnalogHostCrashLatest.txt");
        HANDLE file = CreateFileW(latest.c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_WRITE_THROUGH, nullptr);
        if (file != INVALID_HANDLE_VALUE)
        {
            WriteUtf8(file, L"HallJoy isolated analog host crash report");
            SYSTEMTIME st{};
            GetLocalTime(&st);
            wchar_t line[1400]{};
            _snwprintf_s(line, _countof(line), _TRUNCATE,
                L"time=%04u-%02u-%02u %02u:%02u:%02u.%03u",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds);
            WriteUtf8(file, line);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"reason=%s", reason ? reason : L"exception");
            WriteUtf8(file, line);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"host_pid=%lu", pid);
            WriteUtf8(file, line);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"thread=%lu", threadId);
            WriteUtf8(file, line);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"first_chance=%lu", exceptionInfo.dwFirstChance);
            WriteUtf8(file, line);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"exception=0x%08lX", exceptionInfo.ExceptionRecord.ExceptionCode);
            WriteUtf8(file, line);
            const auto exceptionAddress = reinterpret_cast<std::uintptr_t>(exceptionInfo.ExceptionRecord.ExceptionAddress);
            _snwprintf_s(line, _countof(line), _TRUNCATE, L"exception_address=%s",
                ResolveAddress(exceptionAddress, modules).c_str());
            WriteUtf8(file, line);
            if (exceptionInfo.ExceptionRecord.ExceptionCode == EXCEPTION_ACCESS_VIOLATION &&
                exceptionInfo.ExceptionRecord.NumberParameters >= 2)
            {
                const ULONG_PTR operation = exceptionInfo.ExceptionRecord.ExceptionInformation[0];
                const ULONG_PTR target = exceptionInfo.ExceptionRecord.ExceptionInformation[1];
                const wchar_t* operationName = operation == 0 ? L"read" : operation == 1 ? L"write" : operation == 8 ? L"execute" : L"unknown";
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"memory_operation=%s", operationName);
                WriteUtf8(file, line);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"memory_address=0x%llX", static_cast<unsigned long long>(target));
                WriteUtf8(file, line);
            }
            if (shared)
            {
                const LONG checkpoint = InterlockedCompareExchange(&shared->checkpoint, 0, 0);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"checkpoint=%ld (%s)", checkpoint, CheckpointName(checkpoint));
                WriteUtf8(file, line);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"host_status=%ld init_result=%ld last_error=%ld transport_error=%ld key_count=%ld restarts=%ld invalid_snapshots=%ld",
                    InterlockedCompareExchange(&shared->status, 0, 0),
                    InterlockedCompareExchange(&shared->initResult, 0, 0),
                    InterlockedCompareExchange(&shared->lastError, 0, 0),
                    InterlockedCompareExchange(&shared->transportError, 0, 0),
                    InterlockedCompareExchange(&shared->keyCount, 0, 0),
                    InterlockedCompareExchange(&shared->restartCount, 0, 0),
                    InterlockedCompareExchange(&shared->invalidSnapshotCount, 0, 0));
                WriteUtf8(file, line);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"total_polls=%lld successful_polls=%lld heartbeat_tick_ms=%lld",
                    InterlockedCompareExchange64(&shared->totalPolls, 0, 0),
                    InterlockedCompareExchange64(&shared->totalSuccessfulPolls, 0, 0),
                    InterlockedCompareExchange64(&shared->heartbeatTickMs, 0, 0));
                WriteUtf8(file, line);
            }

#if defined(_M_X64) || defined(__x86_64__)
            if (gotContext)
            {
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"RIP=%s RSP=0x%016llX RBP=0x%016llX EFLAGS=0x%08lX",
                    ResolveAddress(static_cast<std::uintptr_t>(context.Rip), modules).c_str(),
                    static_cast<unsigned long long>(context.Rsp),
                    static_cast<unsigned long long>(context.Rbp), context.EFlags);
                WriteUtf8(file, line);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"RAX=%016llX RBX=%016llX RCX=%016llX RDX=%016llX RSI=%016llX RDI=%016llX",
                    context.Rax, context.Rbx, context.Rcx, context.Rdx, context.Rsi, context.Rdi);
                WriteUtf8(file, line);
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"R8=%016llX R9=%016llX R10=%016llX R11=%016llX R12=%016llX R13=%016llX R14=%016llX R15=%016llX",
                    context.R8, context.R9, context.R10, context.R11, context.R12, context.R13, context.R14, context.R15);
                WriteUtf8(file, line);

                std::array<std::uintptr_t, 64> stack{};
                SIZE_T read = 0;
                if (ReadProcessMemory(process, reinterpret_cast<const void*>(context.Rsp), stack.data(), sizeof(stack), &read))
                {
                    WriteUtf8(file, L"stack_qwords:");
                    const size_t count = std::min(stack.size(), static_cast<size_t>(read / sizeof(stack[0])));
                    for (size_t i = 0; i < count; ++i)
                    {
                        const std::uintptr_t value = stack[i];
                        _snwprintf_s(line, _countof(line), _TRUNCATE,
                            L"  rsp+0x%03llX = 0x%016llX  %s",
                            static_cast<unsigned long long>(i * sizeof(std::uintptr_t)),
                            static_cast<unsigned long long>(value),
                            ResolveAddress(value, modules).c_str());
                        WriteUtf8(file, line);
                    }
                }
            }
#else
            WriteUtf8(file, L"register_capture=unsupported_non_x64_build");
#endif

            WriteUtf8(file, L"modules:");
            for (const auto& module : modules)
            {
                _snwprintf_s(line, _countof(line), _TRUNCATE, L"  %s base=0x%016llX size=0x%llX",
                    module.name.c_str(), static_cast<unsigned long long>(module.base),
                    static_cast<unsigned long long>(module.end - module.base));
                WriteUtf8(file, line);
            }
            WriteUtf8(file, L"dump=HallJoyAnalogHostCrashLatest.dmp");
            WriteUtf8(file, L"effect=only the isolated analog host terminates; HallJoy remains running and restarts it");
            FlushFileBuffers(file);
            CloseHandle(file);
        }

        const std::wstring latestDump = BuildPathNearExe(L"HallJoyAnalogHostCrashLatest.dmp");
        const bool dumpOk = WriteMiniDump(process, pid, threadId,
            exceptionInfo.ExceptionRecord, gotContext ? &context : nullptr, latestDump);

        // Preserve every captured failure instead of allowing a rapid restart
        // loop to overwrite the first and most useful report.
        SYSTEMTIME archiveTime{};
        GetLocalTime(&archiveTime);
        wchar_t archiveTextName[256]{};
        wchar_t archiveDumpName[256]{};
        _snwprintf_s(archiveTextName, _countof(archiveTextName), _TRUNCATE,
            L"HallJoyAnalogHostCrash_%04u%02u%02u-%02u%02u%02u-%03u_p%lu_t%lu.txt",
            archiveTime.wYear, archiveTime.wMonth, archiveTime.wDay,
            archiveTime.wHour, archiveTime.wMinute, archiveTime.wSecond,
            archiveTime.wMilliseconds, pid, threadId);
        _snwprintf_s(archiveDumpName, _countof(archiveDumpName), _TRUNCATE,
            L"HallJoyAnalogHostCrash_%04u%02u%02u-%02u%02u%02u-%03u_p%lu_t%lu.dmp",
            archiveTime.wYear, archiveTime.wMonth, archiveTime.wDay,
            archiveTime.wHour, archiveTime.wMinute, archiveTime.wSecond,
            archiveTime.wMilliseconds, pid, threadId);
        CopyFileW(latest.c_str(), BuildPathNearExe(archiveTextName).c_str(), TRUE);
        if (dumpOk)
            CopyFileW(latestDump.c_str(), BuildPathNearExe(archiveDumpName).c_str(), TRUE);

        DebugLog_Write(L"[analog.host.crash] report=%s dump=%d exception=0x%08lX thread=%lu checkpoint=%s transport_error=%ld archive=%s",
            latest.c_str(), dumpOk ? 1 : 0, exceptionInfo.ExceptionRecord.ExceptionCode,
            threadId, shared ? CheckpointName(InterlockedCompareExchange(&shared->checkpoint, 0, 0)) : L"unavailable",
            shared ? InterlockedCompareExchange(&shared->transportError, 0, 0) : 0,
            archiveTextName);
        if (thread)
            CloseHandle(thread);
    }

    DWORD FindAnyThreadId(DWORD pid)
    {
        HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if (snapshot == INVALID_HANDLE_VALUE)
            return 0;
        THREADENTRY32 entry{};
        entry.dwSize = sizeof(entry);
        DWORD result = 0;
        if (Thread32First(snapshot, &entry))
        {
            do
            {
                if (entry.th32OwnerProcessID == pid)
                {
                    result = entry.th32ThreadID;
                    break;
                }
            } while (Thread32Next(snapshot, &entry));
        }
        CloseHandle(snapshot);
        return result;
    }

    void WriteHostHangReport(HANDLE process, DWORD pid, SharedState* shared)
    {
        const DWORD threadId = FindAnyThreadId(pid);
        HANDLE thread = threadId ? OpenThread(THREAD_SUSPEND_RESUME | THREAD_QUERY_INFORMATION,
            FALSE, threadId) : nullptr;
        const bool suspended = thread && SuspendThread(thread) != static_cast<DWORD>(-1);

        EXCEPTION_DEBUG_INFO fake{};
        fake.ExceptionRecord.ExceptionCode = 0xE048414Eu; // synthetic HANG marker
        fake.ExceptionRecord.ExceptionAddress = nullptr;
        fake.dwFirstChance = 0;
        WriteHostCrashReport(process, pid, threadId, fake, shared, L"heartbeat_timeout");

        if (suspended)
            ResumeThread(thread);
        if (thread)
            CloseHandle(thread);
    }

    bool IsFatalExceptionCode(DWORD code)
    {
        switch (code)
        {
        case EXCEPTION_ACCESS_VIOLATION:
        case EXCEPTION_IN_PAGE_ERROR:
        case EXCEPTION_ILLEGAL_INSTRUCTION:
        case EXCEPTION_STACK_OVERFLOW:
        case 0xC0000374u:
        case 0xC0000409u:
            return true;
        default:
            return false;
        }
    }

    bool WaitForProviderSnapshotBrokerDrain(DWORD timeoutMs) noexcept
    {
        const ULONGLONG deadline = GetTickCount64() + timeoutMs;
        for (;;)
        {
            if (g_client.providerSnapshotBroker.IsDrained())
                return true;
            if (timeoutMs == 0 || GetTickCount64() >= deadline)
                return false;
            Sleep(1);
        }
    }

    bool PrepareProviderPlaneForChild(DWORD* win32Error) noexcept
    {
        if (win32Error)
            *win32Error = ERROR_SUCCESS;
        if (g_client.expectedHostPid.load(std::memory_order_acquire) != 0)
        {
            if (win32Error) *win32Error = ERROR_BUSY;
            SetLastError(ERROR_BUSY);
            return false;
        }
        g_client.providerSnapshotBroker.BeginReconfigure();
        if (!WaitForProviderSnapshotBrokerDrain(2000))
        {
            if (win32Error) *win32Error = ERROR_TIMEOUT;
            SetLastError(ERROR_TIMEOUT);
            return false;
        }
        DWORD retireError = ERROR_SUCCESS;
        if (g_client.providerPlane.OwnsResources() &&
            !g_client.providerPlane.Retire(2000, &retireError))
        {
            if (win32Error) *win32Error = retireError;
            return false;
        }
        if (g_client.providerPlaneGenerationCounter ==
            (std::numeric_limits<std::uint64_t>::max)())
        {
            if (win32Error) *win32Error = ERROR_ARITHMETIC_OVERFLOW;
            SetLastError(ERROR_ARITHMETIC_OVERFLOW);
            return false;
        }
        const std::uint64_t generation =
            ++g_client.providerPlaneGenerationCounter;
        DWORD prepareError = ERROR_SUCCESS;
        if (!g_client.providerPlane.Prepare(generation, g_client.nonce,
            g_client.providerPlaneDeviceCapacity,
            g_client.providerPlaneSampleCapacity, &prepareError))
        {
            if (win32Error) *win32Error = prepareError;
            return false;
        }
        if (!g_client.providerSnapshotBroker.Prepare(
                g_client.providerPlane.Layout().deviceCapacity,
                g_client.providerPlane.Layout().sampleCapacity))
        {
            DWORD cleanupError = ERROR_SUCCESS;
            (void)g_client.providerPlane.Retire(2000, &cleanupError);
            if (win32Error) *win32Error = ERROR_NOT_ENOUGH_MEMORY;
            SetLastError(ERROR_NOT_ENOUGH_MEMORY);
            return false;
        }
        if (!g_client.providerSnapshotBroker.Activate(generation))
        {
            DWORD cleanupError = ERROR_SUCCESS;
            (void)g_client.providerPlane.Retire(2000, &cleanupError);
            if (win32Error) *win32Error = ERROR_INVALID_STATE;
            SetLastError(ERROR_INVALID_STATE);
            return false;
        }
        PublishProviderPlaneMapped(g_client.shared, g_client.providerPlane);
        StabilityTrace_Write(L"INFO", L"analog-host", L"provider_plane.prepared",
            L"generation=%llu bytes=%llu devices=%u samples=%u parent_read_only=1 child_writer_handle=1 old_child_reaped=1 broker_slots=%u",
            static_cast<unsigned long long>(generation),
            static_cast<unsigned long long>(g_client.providerPlane.MappingBytes()),
            g_client.providerPlane.Layout().deviceCapacity,
            g_client.providerPlane.Layout().sampleCapacity,
            halljoy::provider_v2_snapshot_broker::kBrokerSlotCount);
        return true;
    }

    bool CreateHostProcess(PROCESS_INFORMATION& pi)
    {
        std::vector<wchar_t> exePath(32768);
        const DWORD len = GetModuleFileNameW(nullptr, exePath.data(), static_cast<DWORD>(exePath.size()));
        if (len == 0 || len >= exePath.size())
            return false;
        std::uintptr_t mappingArgument = reinterpret_cast<std::uintptr_t>(g_client.mapping);
#if defined(HALLJOY_ANALOG_SIMULATOR)
        if (g_client.injectInvalidIpcHandle)
        {
            g_client.injectInvalidIpcHandle = false;
            mappingArgument += static_cast<std::uintptr_t>(0x100000000ull);
            StabilityTrace_Write(L"WARN", L"analog-host", L"test.ipc_handle_rejection.injected",
                L"simulator_only=1 invalid_mapping_handle=1");
        }
#endif
        wchar_t identity[640]{};
        _snwprintf_s(identity, _countof(identity), _TRUNCATE,
            L" %s %lu %016llX %016llX %016llX %016llX %016llX %016llX %016llX %016llX ",
            kHostArg,
            g_client.ownerPid,
            g_client.nonce,
            static_cast<unsigned long long>(mappingArgument),
            static_cast<unsigned long long>(reinterpret_cast<std::uintptr_t>(g_client.stopEvent)),
            static_cast<unsigned long long>(reinterpret_cast<std::uintptr_t>(g_client.snapshotEvent)),
            static_cast<unsigned long long>(reinterpret_cast<std::uintptr_t>(g_client.ownerProcess)),
            static_cast<unsigned long long>(reinterpret_cast<std::uintptr_t>(
                g_client.providerPlane.InheritableWriterHandle())),
            static_cast<unsigned long long>(g_client.providerPlane.MappingBytes()),
            static_cast<unsigned long long>(g_client.providerPlane.PlaneGeneration()));
        std::wstring command = halljoy::windows_command_line::QuoteArgument(exePath.data());
        command += identity;
        command += halljoy::windows_command_line::QuoteArgument(g_client.privatePluginPath);
#if defined(HALLJOY_ANALOG_SIMULATOR)
        if (wcsstr(GetCommandLineW(), L"--halljoy-test-analog-host-child-stop-hang"))
            command += L" --halljoy-test-analog-host-child-stop-hang";
#endif

        HANDLE inheritedHandles[] = {
            g_client.mapping,
            g_client.stopEvent,
            g_client.snapshotEvent,
            g_client.ownerProcess,
            g_client.providerPlane.InheritableWriterHandle(),
        };
        SIZE_T attributeBytes = 0;
        InitializeProcThreadAttributeList(nullptr, 1, 0, &attributeBytes);
        if (attributeBytes == 0)
            return false;
        std::vector<unsigned char> attributeStorage(attributeBytes);
        STARTUPINFOEXW si{};
        si.StartupInfo.cb = sizeof(si);
        si.lpAttributeList = reinterpret_cast<PPROC_THREAD_ATTRIBUTE_LIST>(attributeStorage.data());
        if (!InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &attributeBytes))
            return false;
        if (!UpdateProcThreadAttribute(
            si.lpAttributeList,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            inheritedHandles,
            sizeof(inheritedHandles),
            nullptr,
            nullptr))
        {
            const DWORD error = GetLastError();
            DeleteProcThreadAttributeList(si.lpAttributeList);
            SetLastError(error);
            return false;
        }
        ZeroMemory(&pi, sizeof(pi));
        const DWORD creationFlags = CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT |
            (kUseChildDebugger ? DEBUG_ONLY_THIS_PROCESS : 0u);
        const BOOL ok = CreateProcessW(exePath.data(), command.data(), nullptr, nullptr, TRUE,
            creationFlags, nullptr, nullptr, &si.StartupInfo, &pi);
        const DWORD error = ok ? ERROR_SUCCESS : GetLastError();
        DeleteProcThreadAttributeList(si.lpAttributeList);
        if (!ok)
            SetLastError(error);
        return ok != FALSE;
    }

    bool ApplyProviderPlaneDemandAfterReap(DWORD processExitCode,
        bool* immediateRestart) noexcept
    {
        if (immediateRestart)
            *immediateRestart = false;
        if (processExitCode != kHostExitProviderPlaneResize)
            return true;
        SharedState* const shared = g_client.shared;
        if (!shared)
            return false;
        const LONG status = InterlockedCompareExchange(
            &shared->providerV2PlaneStatus, 0, 0);
        const std::uint64_t demandGeneration = static_cast<std::uint64_t>(
            InterlockedCompareExchange64(
                &shared->providerV2PlaneGeneration, 0, 0));
        const LONG requiredDevices = InterlockedCompareExchange(
            &shared->providerV2PlaneRequiredDeviceCount, 0, 0);
        const LONG requiredSamples = InterlockedCompareExchange(
            &shared->providerV2PlaneRequiredSampleCount, 0, 0);
        if (status != ProviderPlane_ResizeRequested ||
            demandGeneration != g_client.providerPlane.PlaneGeneration() ||
            requiredDevices < 0 || requiredSamples < 0)
        {
            PublishProviderPlaneError(shared, ERROR_INVALID_DATA);
            return false;
        }
        const auto plan = halljoy::provider_v2_data_plane::PlanCapacity(
            g_client.providerPlaneDeviceCapacity,
            g_client.providerPlaneSampleCapacity,
            static_cast<std::uint32_t>(requiredDevices),
            static_cast<std::uint32_t>(requiredSamples));
        if (plan.action !=
            halljoy::provider_v2_data_plane::CapacityAction::Replace)
        {
            PublishProviderPlaneError(shared, ERROR_INVALID_DATA);
            return false;
        }
        const auto oldDevices = g_client.providerPlaneDeviceCapacity;
        const auto oldSamples = g_client.providerPlaneSampleCapacity;
        g_client.providerPlaneDeviceCapacity = plan.deviceCapacity;
        g_client.providerPlaneSampleCapacity = plan.sampleCapacity;
        if (immediateRestart)
            *immediateRestart = true;
        StabilityTrace_Write(L"INFO", L"analog-host", L"provider_plane.resize_accepted",
            L"old_generation=%llu old_devices=%u old_samples=%u required_devices=%ld required_samples=%ld next_devices=%u next_samples=%u child_reaped=1",
            static_cast<unsigned long long>(demandGeneration),
            oldDevices, oldSamples, requiredDevices, requiredSamples,
            plan.deviceCapacity, plan.sampleCapacity);
        return true;
    }

    bool WaitForPossibleUapSource()
    {
        bool standby = false;
        const HANDLE waits[] = {g_client.stopEvent, g_client.deviceRefreshEvent};
        while (!g_client.stopping.load(std::memory_order_acquire))
        {
            const auto before = g_client.deviceRefreshGeneration.load(std::memory_order_acquire);
            if (HasPossibleUapSource())
            {
                if (!standby) return true;
                std::vector<std::string> presentHidPaths;
                if (!ReadHidTopology(presentHidPaths, false)) return true;
                NativeAnalogBackends_ReprobeBeforeUapRestart(presentHidPaths);
                if (HasPossibleUapSource()) return true;
            }
            if (!standby)
            {
                InterlockedExchange(&g_client.shared->initResult, 0);
                InterlockedExchange(&g_client.shared->transportError, 0);
                InvalidateSnapshot(g_client.shared, Status_Standby, 0, g_client.snapshotEvent);
                SupportLog_Event("uap.standby", 1);
                standby = true;
            }
            if (before != g_client.deviceRefreshGeneration.load(std::memory_order_acquire)) continue;
            const DWORD wait = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
            if (wait == WAIT_OBJECT_0) return false;
            if (wait != WAIT_OBJECT_0 + 1) return true; // Fall back to the normal host on a wait failure.
        }
        return false;
    }

    bool PreparePrivatePluginForLaunch()
    {
#if defined(HALLJOY_RUST_MAPPING)
        if (g_client.privatePluginPath.empty())
        {
            const auto start = halljoy::perf::Now();
            const bool prepared = EmbeddedAnalogStack_Prepare(GetModuleHandleW(nullptr));
            halljoy::perf::Span("analog.host.private_uap_prepare", 0, start);
            auto runtime = EmbeddedAnalogStack_GetRuntimeInfo();
            if (!prepared || runtime.pluginPath.empty())
            {
                const DWORD error = runtime.lastError ? runtime.lastError : ERROR_MOD_NOT_FOUND;
                PublishHostError(g_client.shared, static_cast<LONG>(error),
                    WootingAnalogResult_DLLNotFound);
                SupportLog_Event("uap.private_prepare_failed", 0, SupportLog_Win32(error));
                return false;
            }
            g_client.privatePluginPath = std::move(runtime.pluginPath);
            SupportLog_Event("uap.private_prepared", 1);
        }
#endif
        return true;
    }

    DWORD SupervisorThreadProcImpl()
    {
        if constexpr (kUseChildDebugger)
            DebugSetProcessKillOnExit(FALSE);
        HostLog(L"supervisor start mode=%s", kUseChildDebugger ? L"diagnostic_debugger" : L"production_process_wait");
        if (g_client.supervisorReadyEvent)
            SetEvent(g_client.supervisorReadyEvent);
#if defined(HALLJOY_ANALOG_SIMULATOR)
        if (g_client.injectSupervisorCppFault)
            throw std::runtime_error("simulated analog-host supervisor C++ fault");
#endif

        LONG restartCount = 0;
        g_client.unplannedRestarts.store(0, std::memory_order_release);
        while (!g_client.stopping.load(std::memory_order_acquire))
        {
            if (g_client.deviceRefreshEvent && !WaitForPossibleUapSource())
                break;
            if (g_client.stopping.load(std::memory_order_acquire)) break;
            if (g_client.shared)
            {
                InvalidateSnapshot(g_client.shared,
                    restartCount == 0 ? Status_Starting : Status_Restarting,
                    0, g_client.snapshotEvent);
                InterlockedExchange(&g_client.shared->restartCount, restartCount);
                InterlockedExchange(&g_client.shared->transportError, 0);
            }

            if (!PreparePrivatePluginForLaunch())
            {
                if (WaitForSingleObject(g_client.stopEvent, kRestartDelayMs) != WAIT_TIMEOUT)
                    break;
                g_client.unplannedRestarts.fetch_add(1, std::memory_order_release);
                ++restartCount;
                continue;
            }
            if (g_client.stopping.load(std::memory_order_acquire)) break;

            DWORD providerPlaneError = ERROR_SUCCESS;
            if (!PrepareProviderPlaneForChild(&providerPlaneError))
            {
                PublishProviderPlaneError(g_client.shared,
                    static_cast<LONG>(providerPlaneError));
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host",
                    L"provider_plane.prepare_failed",
                    L"win32=%lu restart=%ld old_child_reaped=1",
                    providerPlaneError, restartCount);
                if (WaitForSingleObject(g_client.stopEvent,
                    kRestartDelayMs) == WAIT_OBJECT_0)
                {
                    break;
                }
                g_client.unplannedRestarts.fetch_add(1, std::memory_order_release);
                ++restartCount;
                continue;
            }

            std::uint64_t deviceRefreshGenerationAtLaunch =
                g_client.deviceRefreshGeneration.load(std::memory_order_acquire);
            std::vector<std::string> uapTopology;
            bool topologyKnown = ReadHidTopology(uapTopology);

            PROCESS_INFORMATION pi{};
            std::string uapExclusions;
            g_client.expectedHostPid.store(0, std::memory_order_release);
            auto nativeDiscoveryLease = NativeAnalogBackends_LockDiscoveryForFallback();
            const bool created = NativeAnalogRouting_CreateUapChild(uapExclusions,
                [&] { return CreateHostProcess(pi); });
            const DWORD createError = created ? ERROR_SUCCESS : GetLastError();
            g_client.providerPlane.CloseWriterHandleInParent();
            if (!created)
            {
                nativeDiscoveryLease.unlock();
                if (g_client.shared)
                    PublishHostError(g_client.shared, static_cast<LONG>(createError), WootingAnalogResult_Failure);
                DebugLog_Write(L"[analog.host] child launch failed err=%lu", createError);
                SupportLog_ReportFailure("uap.create_process_failed", createError);
                if (WaitForSingleObject(g_client.stopEvent, kRestartDelayMs) == WAIT_OBJECT_0)
                    break;
                g_client.unplannedRestarts.fetch_add(1, std::memory_order_release);
                ++restartCount;
                continue;
            }
            if (!pi.hProcess || !pi.hThread)
            {
                constexpr DWORD invalidProcessInfo = ERROR_INVALID_HANDLE;
                const bool hadProcessHandle = pi.hProcess != nullptr;
                const bool hadThreadHandle = pi.hThread != nullptr;
                if (pi.hProcess)
                {
                    TerminateProcess(pi.hProcess, invalidProcessInfo);
                    // This is a defensive path. Retain the discovery lease as
                    // long as the unexpectedly incomplete process can use HID.
                    while (WaitForSingleObject(pi.hProcess, 250) != WAIT_OBJECT_0)
                        Sleep(100);
                    CloseHandle(pi.hProcess);
                }
                if (pi.hThread)
                    CloseHandle(pi.hThread);
                nativeDiscoveryLease.unlock();
                PublishHostError(g_client.shared, static_cast<LONG>(invalidProcessInfo), WootingAnalogResult_Failure);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"child.invalid_process_info",
                    L"process_handle=%d thread_handle=%d restart_blocked=0",
                    hadProcessHandle ? 1 : 0, hadThreadHandle ? 1 : 0);
                if (WaitForSingleObject(g_client.stopEvent, kRestartDelayMs) == WAIT_OBJECT_0)
                    break;
                g_client.unplannedRestarts.fetch_add(1, std::memory_order_release);
                ++restartCount;
                continue;
            }
            halljoy::native_hid::RemoveClaimedInterfaces(uapTopology, uapExclusions);
            g_client.expectedHostPid.store(pi.dwProcessId, std::memory_order_release);
            bool restartAllowed = true;
            if (!AssignProcessToJobObject(g_client.job, pi.hProcess))
            {
                const DWORD error = GetLastError();
                restartAllowed = false;
                g_client.restartBlocked.store(true, std::memory_order_release);
                PublishHostError(g_client.shared, static_cast<LONG>(error), WootingAnalogResult_Failure);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"child.job_assign_failed",
                    L"pid=%lu win32=%lu restart_blocked=1", pi.dwProcessId, error);
                DebugLog_Write(L"[analog.host] AssignProcessToJobObject failed err=%lu; restart blocked", error);
                TerminateProcess(pi.hProcess, 0xE0484A4Fu);
            }
            DebugLog_Write(L"[analog.host] started pid=%lu restart=%ld", pi.dwProcessId, restartCount);
            HostLog(L"supervisor child start pid=%lu restart=%ld", pi.dwProcessId, restartCount);
            SupportLog_Event("uap.child_started", restartCount);
            StabilityTrace_Write(L"INFO", L"analog-host", L"child.start",
                L"pid=%lu restart=%ld", pi.dwProcessId, restartCount);
            bool processExited = false;
            bool crashCaptured = false;
            // Debug-event process/thread handles are Windows-owned; never retain them for cleanup.
            DWORD processExitCode = STILL_ACTIVE;
            ULONGLONG lastHeartbeatSeen = GetTickCount64();
            LONG64 lastHeartbeatValue = 0;

            ULONGLONG stopDeadline = 0;
            while (!processExited)
            {
                if (g_client.stopping.load(std::memory_order_acquire) && stopDeadline == 0)
                {
                    SetEvent(g_client.stopEvent);
                    stopDeadline = GetTickCount64() + 2500;
                }

                // A broadcast can describe our own virtual controller or an
                // unrelated HID. Compare sources this particular child can open.
                const auto refreshGeneration=g_client.deviceRefreshGeneration.load(std::memory_order_acquire);
                if (!g_client.stopping.load(std::memory_order_acquire) &&
                    refreshGeneration != deviceRefreshGenerationAtLaunch) {
                    std::vector<std::string> observed;
                    if(ReadHidTopology(observed)) {
                        halljoy::native_hid::RemoveClaimedInterfaces(observed, uapExclusions);
                        deviceRefreshGenerationAtLaunch=refreshGeneration;
                        const bool changed=!topologyKnown || observed!=uapTopology;
                        topologyKnown=true;uapTopology=std::move(observed);
                        if(changed) {
                            InvalidateSnapshot(g_client.shared, Status_Restarting,0,g_client.snapshotEvent);
                            StabilityTrace_Write(L"INFO",L"analog-host",L"child.device_refresh",
                                L"pid=%lu reason=uap_source_topology_changed",pi.dwProcessId);
                            DebugLog_Write(L"[analog.host] UAP source topology changed; replacing child pid=%lu",pi.dwProcessId);
                            TerminateProcess(pi.hProcess,kHostExitDeviceRefresh);
                        }
                    }
                }

                if constexpr (kUseChildDebugger)
                {
                    DEBUG_EVENT event{};
                    if (WaitForDebugEvent(&event, 100))
                    {
                        halljoy::debug_event_handles::ReleaseOwnedFiles(event);
                        DWORD continueStatus = DBG_CONTINUE;
                        switch (event.dwDebugEventCode)
                        {
                        case CREATE_PROCESS_DEBUG_EVENT:
                            // ContinueDebugEvent owns the event process/thread handles.
                            break;
                        case CREATE_THREAD_DEBUG_EVENT:
                            // Windows closes this handle after the thread's exit event.
                            break;
                        case LOAD_DLL_DEBUG_EVENT:
                            // The file handle was released above.
                            break;
                        case EXCEPTION_DEBUG_EVENT:
                        {
                            const DWORD code = event.u.Exception.ExceptionRecord.ExceptionCode;
                            if (code == EXCEPTION_BREAKPOINT || code == 0x406D1388u)
                            {
                                continueStatus = DBG_CONTINUE;
                            }
                            else
                            {
                                continueStatus = DBG_EXCEPTION_NOT_HANDLED;
                                if ((IsFatalExceptionCode(code) || event.u.Exception.dwFirstChance == 0) && !crashCaptured)
                                {
                                    crashCaptured = true;
                                    InvalidateSnapshot(g_client.shared, Status_Restarting, static_cast<LONG>(code), g_client.snapshotEvent);
                                    WriteHostCrashReport(pi.hProcess, pi.dwProcessId, event.dwThreadId,
                                        event.u.Exception, g_client.shared,
                                        event.u.Exception.dwFirstChance ? L"fatal_first_chance_debug_exception" : L"unhandled_second_chance_debug_exception");
                                }
                            }
                            break;
                        }
                        case EXIT_PROCESS_DEBUG_EVENT:
                            processExitCode = event.u.ExitProcess.dwExitCode;
                            processExited = true;
                            break;
                        default:
                            break;
                        }
                        ContinueDebugEvent(event.dwProcessId, event.dwThreadId, continueStatus);
                    }
                    else if (GetLastError() != ERROR_SEM_TIMEOUT)
                    {
                        DebugLog_Write(L"[analog.host] WaitForDebugEvent failed err=%lu", GetLastError());
                        break;
                    }
                }
                else
                {
                    const DWORD processWait = WaitForSingleObject(pi.hProcess, 100);
                    if (processWait == WAIT_OBJECT_0)
                    {
                        GetExitCodeProcess(pi.hProcess, &processExitCode);
                        processExited = true;
                    }
                    else if (processWait == WAIT_FAILED)
                    {
                        DebugLog_Write(L"[analog.host] process wait failed err=%lu", GetLastError());
                        break;
                    }
                }

                if (stopDeadline != 0 && GetTickCount64() >= stopDeadline && !processExited)
                {
                    DebugLog_Write(L"[analog.host] graceful stop timed out; terminating pid=%lu", pi.dwProcessId);
                    StabilityTrace_WriteCritical(L"WARN", L"analog-host", L"child.stop_timeout",
                        L"pid=%lu action=terminate_process restart=0", pi.dwProcessId);
                    TerminateProcess(pi.hProcess, 0);
                    stopDeadline = GetTickCount64() + 1000;
                }

                if (g_client.shared)
                {
                    const LONG64 heartbeat = InterlockedCompareExchange64(&g_client.shared->heartbeatTickMs, 0, 0);
                    if (heartbeat != lastHeartbeatValue)
                    {
                        lastHeartbeatValue = heartbeat;
                        lastHeartbeatSeen = GetTickCount64();
                    }
                    else if (!g_client.stopping.load(std::memory_order_acquire) &&
                        InterlockedCompareExchange(&g_client.shared->status, 0, 0) == Status_Ready &&
                        GetTickCount64() - lastHeartbeatSeen > kHeartbeatTimeoutMs)
                    {
                        if (!crashCaptured)
                        {
                            crashCaptured = true;
                            InvalidateSnapshot(g_client.shared, Status_Restarting, 0xE048414E, g_client.snapshotEvent);
                            WriteHostHangReport(pi.hProcess, pi.dwProcessId, g_client.shared);
                        }
                        DebugLog_Write(L"[analog.host] heartbeat timeout; terminating pid=%lu", pi.dwProcessId);
                        TerminateProcess(pi.hProcess, 0xE048414Eu);
                    }
                }
            }

            if (!processExited)
            {
                if constexpr (kUseChildDebugger)
                    DebugActiveProcessStop(pi.dwProcessId);
                if (g_client.stopping.load(std::memory_order_acquire))
                    SetEvent(g_client.stopEvent);
                if (WaitForSingleObject(pi.hProcess, 2000) != WAIT_OBJECT_0)
                    TerminateProcess(pi.hProcess, 0);
            }
            DWORD finalProcessWait = WaitForSingleObject(pi.hProcess, 3000);
#if defined(HALLJOY_ANALOG_SIMULATOR)
            if (g_client.injectChildReapTimeout)
            {
                g_client.injectChildReapTimeout = false;
                finalProcessWait = WAIT_TIMEOUT;
                StabilityTrace_Write(L"WARN", L"analog-host", L"test.child_reap_timeout.injected",
                    L"simulator_only=1 pid=%lu", pi.dwProcessId);
            }
#endif
            if (finalProcessWait != WAIT_OBJECT_0)
            {
                const DWORD waitError = finalProcessWait == WAIT_FAILED ? GetLastError() : ERROR_TIMEOUT;
                restartAllowed = false;
                g_client.restartBlocked.store(true, std::memory_order_release);
                InvalidateSnapshot(g_client.shared, Status_Error, static_cast<LONG>(waitError), g_client.snapshotEvent);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"child.reap_timeout",
                    L"pid=%lu wait=%lu win32=%lu process_handle_retained=1 restart_blocked=1",
                    pi.dwProcessId, finalProcessWait, waitError);
                DebugLog_Write(L"[analog.host] child did not confirm exit; retaining process handle and blocking restart");

                do
                {
                    if (g_client.stopping.load(std::memory_order_acquire) && g_client.job)
                        TerminateJobObject(g_client.job, 0xE0485245u);
                    finalProcessWait = WaitForSingleObject(pi.hProcess, 250);
                    if (finalProcessWait == WAIT_FAILED)
                        Sleep(250);
                } while (finalProcessWait != WAIT_OBJECT_0);

                StabilityTrace_Write(L"INFO", L"analog-host", L"child.reaped_after_timeout",
                    L"pid=%lu restart_blocked=1", pi.dwProcessId);
            }
            GetExitCodeProcess(pi.hProcess, &processExitCode);
#if defined(HALLJOY_RUST_MAPPING)
            if (processExitCode == kHostExitPluginLoadFailed)
                g_client.privatePluginPath.clear();
#endif
            SupportLog_Event("uap.child_exit", processExitCode);
            const bool expectedHostRestart = processExitCode == kHostExitProviderPlaneResize ||
                processExitCode == kHostExitDeviceRefresh;
            if (processExitCode && !expectedHostRestart &&
                !g_client.stopping.load(std::memory_order_acquire))
                SupportLog_ReportFailure("uap.child_failure", processExitCode);
            if (pi.hThread)
                CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            nativeDiscoveryLease.unlock();

            bool immediateRestart = false;
            if (!ApplyProviderPlaneDemandAfterReap(
                processExitCode, &immediateRestart))
            {
                restartAllowed = false;
                g_client.restartBlocked.store(true, std::memory_order_release);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host",
                    L"provider_plane.resize_rejected",
                    L"child_exit=0x%08lX restart_blocked=1 child_reaped=1",
                    processExitCode);
            }

            if (g_client.shared)
            {
                InvalidateSnapshot(g_client.shared,
                    g_client.stopping.load(std::memory_order_acquire) ? Status_Stopped : Status_Restarting,
                    expectedHostRestart ? 0 : static_cast<LONG>(processExitCode), g_client.snapshotEvent);
            }
            g_client.expectedHostPid.store(0, std::memory_order_release);
            DebugLog_Write(L"[analog.host] exited code=0x%08lX captured=%d restart=%d",
                processExitCode, crashCaptured ? 1 : 0,
                g_client.stopping.load(std::memory_order_acquire) ? 0 : 1);
            HostLog(L"supervisor child exit pid=%lu code=0x%08lX captured=%d restart=%d",
                pi.dwProcessId, processExitCode, crashCaptured ? 1 : 0,
                g_client.stopping.load(std::memory_order_acquire) ? 0 : 1);
            StabilityTrace_Write(L"INFO", L"analog-host", L"child.exit",
                L"pid=%lu code=0x%08lX captured=%d restart=%d",
                pi.dwProcessId, processExitCode, crashCaptured ? 1 : 0,
                g_client.stopping.load(std::memory_order_acquire) ? 0 : 1);
#if defined(HALLJOY_ANALOG_SIMULATOR)
            if (restartCount == 0 && processExitCode == 31 &&
                wcsstr(GetCommandLineW(), L"--halljoy-test-analog-host-ipc-handle-rejection"))
            {
                StabilityTrace_Write(L"INFO", L"analog-host", L"ipc.handle_rejected",
                    L"invalid_mapping_handle=1 child_exit=31 restart_allowed=1");
            }
#endif

            if (g_client.stopping.load(std::memory_order_acquire) || !restartAllowed ||
                g_client.restartBlocked.load(std::memory_order_acquire))
                break;
            if (processExitCode == kHostExitDeviceRefresh)
            {
                std::vector<std::string> presentHidPaths;
                if (ReadHidTopology(presentHidPaths, false))
                    NativeAnalogBackends_ReprobeBeforeUapRestart(presentHidPaths);
                immediateRestart = true;
            }
            if (!expectedHostRestart)
                g_client.unplannedRestarts.fetch_add(1, std::memory_order_release);
            ++restartCount;
            if (!immediateRestart &&
                WaitForSingleObject(g_client.stopEvent,
                    kRestartDelayMs) == WAIT_OBJECT_0)
                break;
        }

        DWORD providerPlaneRetireError = ERROR_SUCCESS;
        if (!g_client.providerPlane.Retire(2000,
            &providerPlaneRetireError))
        {
            g_client.restartBlocked.store(true, std::memory_order_release);
            PublishProviderPlaneError(g_client.shared,
                static_cast<LONG>(providerPlaneRetireError));
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host",
                L"provider_plane.retire_timeout",
                L"win32=%lu restart_blocked=1 child_reaped=1",
                providerPlaneRetireError);
        }

        if (g_client.shared)
        {
            const bool blocked = g_client.restartBlocked.load(std::memory_order_acquire);
            InvalidateSnapshot(g_client.shared, blocked ? Status_Error : Status_Stopped,
                blocked ? WootingAnalogResult_Failure : 0, g_client.snapshotEvent);
        }
        HostLog(L"supervisor exit");
        return 0;
    }

    void PublishParentWorkerFault(const wchar_t* worker, LONG error,
        const char* message) noexcept
    {
        g_client.restartBlocked.store(true, std::memory_order_release);
        InvalidateSnapshot(g_client.shared, Status_Error, error, g_client.snapshotEvent);
        if (g_client.stopEvent)
            SetEvent(g_client.stopEvent);
        if (g_client.snapshotEvent)
            SetEvent(g_client.snapshotEvent);
        StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"parent_worker.fault",
            L"worker=%s error=0x%08lX neutralized=1 restart_blocked=1", worker, error);
        OutputDebugStringA("[HallJoy] analog-host parent worker fault: ");
        OutputDebugStringA(message ? message : "unknown");
        OutputDebugStringA("\n");
    }

    void SupervisorWorkerOnCppFault(
        const halljoy::worker::WorkerExceptionRecord& record) noexcept
    {
        PublishParentWorkerFault(L"supervisor",
            record.kind == halljoy::worker::WorkerExceptionKind::StandardException
                ? static_cast<LONG>(0xE0485301u)
                : static_cast<LONG>(0xE0485302u),
            record.message);
    }

    void SupervisorWorkerOnCompletion(
        const halljoy::worker::WorkerExceptionRecord& record) noexcept
    {
        StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
            L"analog-host", L"worker.exit", L"worker=supervisor fault_kind=%u",
            static_cast<unsigned>(record.kind));
    }

    DWORD SupervisorThreadProcCpp() noexcept
    {
        return static_cast<DWORD>(halljoy::worker::RunWorkerEntryBarrier(
            [] { return static_cast<std::uint32_t>(SupervisorThreadProcImpl()); },
            SupervisorWorkerOnCppFault,
            SupervisorWorkerOnCompletion,
            0xE0485303u));
    }

    DWORD WINAPI SupervisorThreadProc(LPVOID) noexcept
    {
        StabilityTrace_Write(L"INFO", L"analog-host", L"worker.start", L"worker=supervisor");
        __try
        {
            return SupervisorThreadProcCpp();
        }
        __except (EXCEPTION_EXECUTE_HANDLER)
        {
            const DWORD code = GetExceptionCode();
            PublishParentWorkerFault(L"supervisor", static_cast<LONG>(code), "structured exception");
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"worker.exit",
                L"worker=supervisor fault_kind=seh code=0x%08lX", code);
            return code;
        }
    }

    bool DenseSnapshot(std::array<float, kMaxKeys>& values,
        int& activeCount, WootingAnalog_DeviceID deviceId = 0)
    {
        SharedState* shared = g_client.shared;
        if (!shared || shared->magic != kMagic || shared->version != kVersion || shared->structSize != sizeof(SharedState))
            return false;
        if (InterlockedCompareExchange(&shared->status, 0, 0) != Status_Ready)
            return false;

        for (int attempt = 0; attempt < 5; ++attempt)
        {
            const LONG before = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
            if (before & 1)
            {
                YieldProcessor();
                continue;
            }
            MemoryBarrier();
            bool found = deviceId == 0;
            if (deviceId == 0)
            {
                std::copy_n(shared->denseValues, kMaxKeys, values.begin());
            }
            else
            {
                values.fill(0.0f);
                const int deviceCount = std::clamp(static_cast<int>(shared->denseDeviceCount), 0, static_cast<int>(kMaxDevices));
                for (int di = 0; di < deviceCount; ++di)
                {
                    const auto& device = shared->denseDevices[di];
                    if (device.deviceId == deviceId && device.structSize == sizeof(HallJoyDenseSnapshot::DeviceV1) &&
                        device.version == HallJoyDenseSnapshot::kVersion)
                    {
                        std::copy_n(device.values, kMaxKeys, values.begin());
                        found = true;
                        break;
                    }
                }
            }
            MemoryBarrier();
            const LONG after = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
            if (before == after && !(after & 1))
            {
                if (!found)
                    return false;
                activeCount = static_cast<int>(std::count_if(values.begin(), values.end(), [](float value) { return value > 0.0f; }));
                return true;
            }
        }
        return false;
    }

    bool Snapshot(std::array<unsigned short, kMaxKeys>& codes,
        std::array<float, kMaxKeys>& values, int& count, WootingAnalog_DeviceID deviceId = 0)
    {
        std::array<float, kMaxKeys> dense{};
        int activeCount = 0;
        if (!DenseSnapshot(dense, activeCount, deviceId))
            return false;
        count = 0;
        for (std::size_t code = 0; code < dense.size(); ++code)
        {
            if (dense[code] > 0.0f)
            {
                codes[static_cast<std::size_t>(count)] = static_cast<unsigned short>(code);
                values[static_cast<std::size_t>(count)] = dense[code];
                ++count;
            }
        }
        return true;
    }

    struct ProviderBrokerCommitContext final
    {
        SharedState* shared = nullptr;
        const volatile LONG64* planeSequence = nullptr;
        LONG denseSequence = 0;
        LONG committedSlot = -1;
        std::uint64_t observedPlaneSequence = 0;
        std::uint64_t planeGeneration = 0;
        std::uint64_t transactionToken = 0;
        std::uint64_t publicationGeneration = 0;
        std::uint64_t publicationTimestampUs = 0;
    };

    bool ValidateProviderBrokerCommit(void* opaque) noexcept
    {
        const auto* const context = static_cast<const
            ProviderBrokerCommitContext*>(opaque);
        if (!context || !context->shared || !context->planeSequence)
            return false;

        MemoryBarrier();
        // The mapped view is deliberately read-only. Never use an Interlocked
        // read-modify-write operation against this address.
        if (static_cast<std::uint64_t>(*context->planeSequence) !=
            context->observedPlaneSequence)
        {
            return false;
        }

        SharedState* const shared = context->shared;
        const LONG before = InterlockedCompareExchange(
            &shared->snapshotSequence, 0, 0);
        if (before != context->denseSequence || (before & 1))
            return false;
        MemoryBarrier();
        const bool matches =
            shared->providerV2PlaneDualCoherent == 1 &&
            shared->providerV2PlaneStatus == ProviderPlane_Committed &&
            shared->providerV2PlaneCommittedSlot == context->committedSlot &&
            static_cast<std::uint64_t>(shared->providerV2PlaneGeneration) ==
                context->planeGeneration &&
            static_cast<std::uint64_t>(
                shared->providerV2PlaneTransactionToken) ==
                context->transactionToken &&
            static_cast<std::uint64_t>(shared->snapshotGeneration) ==
                context->publicationGeneration &&
            static_cast<std::uint64_t>(shared->snapshotTimestampUs) ==
                context->publicationTimestampUs;
        MemoryBarrier();
        const LONG after = InterlockedCompareExchange(
            &shared->snapshotSequence, 0, 0);
        return matches && after == before && !(after & 1);
    }

    bool CaptureProviderPlaneIntoBroker() noexcept
    {
        SharedState* const shared = g_client.shared;
        if (!shared || shared->magic != kMagic || shared->version != kVersion ||
            shared->structSize != sizeof(SharedState))
        {
            return false;
        }

        for (int attempt = 0; attempt < 5; ++attempt)
        {
            ProviderBrokerCommitContext context{};
            context.shared = shared;
            const LONG before = InterlockedCompareExchange(
                &shared->snapshotSequence, 0, 0);
            if (before & 1)
            {
                YieldProcessor();
                continue;
            }
            MemoryBarrier();
            const bool dualCoherent =
                shared->providerV2PlaneDualCoherent == 1;
            const LONG planeStatus = shared->providerV2PlaneStatus;
            context.committedSlot = shared->providerV2PlaneCommittedSlot;
            context.planeGeneration = static_cast<std::uint64_t>(
                shared->providerV2PlaneGeneration);
            context.transactionToken = static_cast<std::uint64_t>(
                shared->providerV2PlaneTransactionToken);
            context.publicationGeneration = static_cast<std::uint64_t>(
                shared->snapshotGeneration);
            context.publicationTimestampUs = static_cast<std::uint64_t>(
                shared->snapshotTimestampUs);
            MemoryBarrier();
            const LONG after = InterlockedCompareExchange(
                &shared->snapshotSequence, 0, 0);
            if (before != after || (after & 1))
                continue;
            if (!dualCoherent || planeStatus != ProviderPlane_Committed ||
                context.planeGeneration == 0 ||
                context.transactionToken == 0 ||
                context.publicationGeneration == 0 ||
                context.committedSlot < 0 ||
                context.committedSlot >= static_cast<LONG>(
                    halljoy::provider_v2_data_plane::kSlotCount))
            {
                return false;
            }
            context.denseSequence = after;

            auto planeLease = g_client.providerPlane.AcquireRead();
            if (!planeLease ||
                planeLease.PlaneGeneration() != context.planeGeneration ||
                planeLease.LaunchNonce() != g_client.nonce)
            {
                return false;
            }
            halljoy::provider_v2_data_plane::ConstSlotViewV1 view{};
            if (planeLease.ValidateSlot(
                    static_cast<std::uint32_t>(context.committedSlot),
                    context.transactionToken, &view) !=
                halljoy::provider_v2_data_plane::ValidationError::None)
            {
                continue;
            }
            context.planeSequence = reinterpret_cast<const volatile LONG64*>(
                &view.commit->sequence);
            context.observedPlaneSequence = view.observedSequence;

            halljoy::provider_v2_snapshot_broker::SnapshotMetadataV1 metadata{};
            metadata.planeGeneration = context.planeGeneration;
            metadata.transactionToken = context.transactionToken;
            metadata.publicationGeneration = context.publicationGeneration;
            metadata.publicationTimestampUs = context.publicationTimestampUs;
            const auto published = g_client.providerSnapshotBroker.TryPublish(
                metadata, *view.snapshot, view.devices, view.samples,
                ValidateProviderBrokerCommit, &context);
            if (published == halljoy::provider_v2_snapshot_broker::
                    PublishResult::Published)
            {
                return true;
            }
            if (published != halljoy::provider_v2_snapshot_broker::
                    PublishResult::CommitInvalidated)
            {
                return false;
            }
        }
        return false;
    }

    DWORD SnapshotBridgeThreadProcImpl()
    {
#if defined(HALLJOY_ANALOG_SIMULATOR)
        const wchar_t* commandLine = GetCommandLineW();
        if (commandLine && wcsstr(commandLine, L"--halljoy-test-analog-host-bridge-stop-timeout"))
        {
            StabilityTrace_Write(L"WARN", L"analog-host", L"test.bridge_stop_timeout.injected",
                L"simulator_only=1");
            Sleep(INFINITE);
        }
#endif
        halljoy::observation::host_history::Parent observationHistory(*g_client.shared,g_client.job);
        HANDLE waits[2] = { g_client.stopEvent, g_client.snapshotEvent };
        while (!g_client.stopping.load(std::memory_order_acquire))
        {
            const DWORD result = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
            if (result == WAIT_OBJECT_0)
                break;
            if (result == WAIT_OBJECT_0 + 1)
            {
                (void)CaptureProviderPlaneIntoBroker();
                const bool capturing=halljoy::observation::enabled.load(std::memory_order_acquire);
                const auto tracker=capturing ? halljoy::observation::uap.load(std::memory_order_acquire) : nullptr;
                const bool ordered=observationHistory.Update(tracker,g_client.expectedHostPid.load());
                if (tracker && !ordered) {
                    halljoy::uap_parent_snapshot::SnapshotV1 snapshot{};
                    if(AnalogHostClient_CaptureTickSnapshot(&snapshot)) {
                        auto lease=g_client.providerSnapshotBroker.Acquire();
                        const bool coherent=lease && halljoy::provider_v2_shadow::MatchesCapturedPublication(lease.Metadata(),snapshot);
                        if(!snapshot.providerV2PlaneDualCoherent || coherent)
                            tracker->Frame(g_client.nonce ^ g_client.expectedHostPid.load(),snapshot.publicationGeneration,[&](auto put) {
                                if(coherent) halljoy::observation::VisitProviderObservations(lease.Header(),lease.Devices(),lease.Samples(),put);
                                else halljoy::observation::VisitDenseObservations(snapshot.denseDevices.data(),snapshot.denseDeviceCount,
                                    snapshot.publicationTimestampUs,put);
                            });
                    }
                }
                RealtimeLoop_NotifyInputChanged();
            }
            else
                break;
        }
        return 0;
    }

    void SnapshotBridgeWorkerOnCppFault(
        const halljoy::worker::WorkerExceptionRecord& record) noexcept
    {
        PublishParentWorkerFault(L"snapshot_bridge",
            record.kind == halljoy::worker::WorkerExceptionKind::StandardException
                ? static_cast<LONG>(0xE0484201u)
                : static_cast<LONG>(0xE0484202u),
            record.message);
    }

    void SnapshotBridgeWorkerOnCompletion(
        const halljoy::worker::WorkerExceptionRecord& record) noexcept
    {
        StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
            L"analog-host", L"worker.exit", L"worker=snapshot_bridge fault_kind=%u",
            static_cast<unsigned>(record.kind));
    }

    DWORD SnapshotBridgeThreadProcCpp() noexcept
    {
        return static_cast<DWORD>(halljoy::worker::RunWorkerEntryBarrier(
            [] { return static_cast<std::uint32_t>(SnapshotBridgeThreadProcImpl()); },
            SnapshotBridgeWorkerOnCppFault,
            SnapshotBridgeWorkerOnCompletion,
            0xE0484203u));
    }

    DWORD WINAPI SnapshotBridgeThreadProc(LPVOID) noexcept
    {
        StabilityTrace_Write(L"INFO", L"analog-host", L"worker.start", L"worker=snapshot_bridge");
        __try
        {
            return SnapshotBridgeThreadProcCpp();
        }
        __except (EXCEPTION_EXECUTE_HANDLER)
        {
            const DWORD code = GetExceptionCode();
            PublishParentWorkerFault(L"snapshot_bridge", static_cast<LONG>(code), "structured exception");
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"worker.exit",
                L"worker=snapshot_bridge fault_kind=seh code=0x%08lX", code);
            return code;
        }
    }

    bool ClientOwnsResourcesLocked() noexcept
    {
        return g_client.mapping || g_client.shared || g_client.stopEvent ||
            g_client.snapshotEvent || g_client.deviceRefreshEvent || g_client.ownerProcess || g_client.snapshotBridgeThread ||
            g_client.supervisorThread || g_client.supervisorReadyEvent || g_client.job ||
            g_client.providerPlane.OwnsResources();
    }

    void CloseClientResourcesLocked() noexcept
    {
        g_client.providerSnapshotBroker.BeginReconfigure();
        const bool brokerDrained = WaitForProviderSnapshotBrokerDrain(2000);
        if (!brokerDrained)
        {
            g_client.restartBlocked.store(true, std::memory_order_release);
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host",
                L"provider_broker.close_timeout",
                L"resources_retained=1 restart_blocked=1");
        }
        g_client.providerPlane.CloseWriterHandleInParent();
        DWORD providerPlaneError = ERROR_SUCCESS;
        if (brokerDrained &&
            !g_client.providerPlane.Retire(2000, &providerPlaneError))
        {
            g_client.restartBlocked.store(true, std::memory_order_release);
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host",
                L"provider_plane.close_timeout",
                L"win32=%lu resources_retained=1 restart_blocked=1",
                providerPlaneError);
        }
        if (g_client.snapshotBridgeThread) CloseHandle(g_client.snapshotBridgeThread);
        if (g_client.supervisorThread) CloseHandle(g_client.supervisorThread);
        if (g_client.shared) UnmapViewOfFile(g_client.shared);
        if (g_client.mapping) CloseHandle(g_client.mapping);
        if (g_client.stopEvent) CloseHandle(g_client.stopEvent);
        if (g_client.snapshotEvent) CloseHandle(g_client.snapshotEvent);
        if (g_client.deviceRefreshEvent) CloseHandle(g_client.deviceRefreshEvent);
        if (g_client.ownerProcess) CloseHandle(g_client.ownerProcess);
        if (g_client.supervisorReadyEvent) CloseHandle(g_client.supervisorReadyEvent);
        if (g_client.job) CloseHandle(g_client.job);
        g_client.snapshotBridgeThread = nullptr;
        g_client.supervisorThread = nullptr;
        g_client.job = nullptr;
        g_client.shared = nullptr;
        g_client.mapping = nullptr;
        g_client.stopEvent = nullptr;
        g_client.snapshotEvent = nullptr;
        g_client.deviceRefreshEvent = nullptr;
        g_client.privatePluginPath.clear();
        g_client.ownerProcess = nullptr;
        g_client.supervisorReadyEvent = nullptr;
        g_client.expectedHostPid.store(0, std::memory_order_release);
        g_client.providerPlaneDeviceCapacity = 0;
        g_client.providerPlaneSampleCapacity = 0;
        g_client.providerPlaneGenerationCounter = 0;
    }

    bool WaitForClientWorkers(HANDLE bridge, HANDLE supervisor, DWORD timeoutMs, DWORD* waitResult) noexcept
    {
        HANDLE workers[2]{};
        DWORD count = 0;
        if (bridge) workers[count++] = bridge;
        if (supervisor) workers[count++] = supervisor;
        if (count == 0)
        {
            if (waitResult) *waitResult = WAIT_OBJECT_0;
            return true;
        }
        const DWORD result = WaitForMultipleObjects(count, workers, TRUE, timeoutMs);
        if (waitResult) *waitResult = result;
        return result >= WAIT_OBJECT_0 && result < WAIT_OBJECT_0 + count;
    }

    bool EnsureClientResources()
    {
        AcquireSRWLockExclusive(&g_client.lock);
        if (g_client.restartBlocked.load(std::memory_order_acquire))
        {
            ReleaseSRWLockExclusive(&g_client.lock);
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"start.rejected",
                L"restart_blocked=1");
            return false;
        }
        if (g_client.lifecycle.State() == halljoy::lifecycle::WorkerState::Running &&
            g_client.mapping && g_client.shared && g_client.stopEvent && g_client.snapshotEvent &&
            g_client.ownerProcess && g_client.snapshotBridgeThread && g_client.supervisorThread)
        {
            ReleaseSRWLockExclusive(&g_client.lock);
            return true;
        }
        if (ClientOwnsResourcesLocked() || !g_client.lifecycle.RestartSafe())
        {
            const auto state = g_client.lifecycle.State();
            ReleaseSRWLockExclusive(&g_client.lock);
            StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"start.rejected",
                L"state=%u resources_owned=1", static_cast<unsigned>(state));
            return false;
        }

        const auto start = g_client.lifecycle.BeginStart();
        if (start.status != halljoy::lifecycle::StartStatus::Starting)
        {
            ReleaseSRWLockExclusive(&g_client.lock);
            return false;
        }

#if !defined(HALLJOY_RUST_MAPPING)
        auto runtime = EmbeddedAnalogStack_GetRuntimeInfo();
        g_client.privatePluginPath = std::move(runtime.pluginPath);
        if (g_client.privatePluginPath.empty())
        {
            const DWORD error = runtime.lastError;
            (void)g_client.lifecycle.FailStartBeforeWorker(start.generation, error);
            ReleaseSRWLockExclusive(&g_client.lock);
            DebugLog_Write(L"[analog.host] private UAP path is unavailable err=%lu",
                error);
            return false;
        }
#endif

        g_client.ownerPid = GetCurrentProcessId();
        if (!GenerateLaunchNonce(g_client.nonce))
        {
            const DWORD error = ERROR_GEN_FAILURE;
            (void)g_client.lifecycle.FailStartBeforeWorker(start.generation, error);
            ReleaseSRWLockExclusive(&g_client.lock);
            DebugLog_Write(L"[analog.host] secure launch nonce generation failed");
            return false;
        }
        g_client.providerPlaneGenerationCounter = 0;
        g_client.providerPlaneDeviceCapacity = 0;
        g_client.providerPlaneSampleCapacity = 0;

        DWORD resourceError = ERROR_SUCCESS;
        g_client.job = CreateJobObjectW(nullptr, nullptr);
        if (!g_client.job)
        {
            resourceError = GetLastError();
        }
        else
        {
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if (!SetInformationJobObject(g_client.job, JobObjectExtendedLimitInformation, &limits, sizeof(limits)))
            {
                resourceError = GetLastError();
                CloseHandle(g_client.job);
                g_client.job = nullptr;
            }
        }

        SECURITY_ATTRIBUTES inheritedSecurity{};
        inheritedSecurity.nLength = sizeof(inheritedSecurity);
        inheritedSecurity.bInheritHandle = TRUE;
        if (resourceError == ERROR_SUCCESS)
        {
            g_client.mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, &inheritedSecurity, PAGE_READWRITE, 0,
                static_cast<DWORD>(sizeof(SharedState)), nullptr);
            if (!g_client.mapping)
                resourceError = GetLastError();
        }
        if (resourceError == ERROR_SUCCESS)
        {
            g_client.shared = static_cast<SharedState*>(MapViewOfFile(g_client.mapping, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(SharedState)));
            if (!g_client.shared)
                resourceError = GetLastError();
        }
        if (resourceError == ERROR_SUCCESS)
        {
            g_client.stopEvent = CreateEventW(&inheritedSecurity, TRUE, FALSE, nullptr);
            if (!g_client.stopEvent)
                resourceError = GetLastError();
        }
        if (resourceError == ERROR_SUCCESS)
        {
            g_client.snapshotEvent = CreateEventW(&inheritedSecurity, FALSE, FALSE, nullptr);
            if (!g_client.snapshotEvent)
                resourceError = GetLastError();
        }
        if (resourceError == ERROR_SUCCESS && UseUapStandby())
            g_client.deviceRefreshEvent = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (resourceError == ERROR_SUCCESS && !DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            GetCurrentProcess(),
            &g_client.ownerProcess,
            SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            TRUE,
            0))
        {
            resourceError = GetLastError();
        }
        if (resourceError == ERROR_SUCCESS)
        {
            g_client.supervisorReadyEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (!g_client.supervisorReadyEvent)
                resourceError = GetLastError();
        }
        if (resourceError != ERROR_SUCCESS)
        {
            CloseClientResourcesLocked();
            (void)g_client.lifecycle.FailStartBeforeWorker(start.generation, resourceError);
            ReleaseSRWLockExclusive(&g_client.lock);
            DebugLog_Write(L"[analog.host] inherited IPC creation failed err=%lu", resourceError);
            return false;
        }

        ZeroMemory(g_client.shared, sizeof(SharedState));
        g_client.shared->magic = kMagic;
        g_client.shared->version = kVersion;
        g_client.shared->structSize = sizeof(SharedState);
        g_client.shared->observationCaptureWanted = halljoy::observation::enabled.load(std::memory_order_acquire) ? 1 : 0;
        InterlockedExchange(&g_client.shared->ownerPid, static_cast<LONG>(g_client.ownerPid));
        InterlockedExchange64(&g_client.shared->launchNonce, static_cast<LONG64>(g_client.nonce));
        g_client.shared->status = Status_Stopped;
        g_client.shared->requestedKeycodeMode = WootingAnalog_KeycodeType_HID;
        g_client.shared->appliedKeycodeMode = -1;
#if defined(HALLJOY_ANALOG_SIMULATOR)
        const wchar_t* commandLine = GetCommandLineW();
        g_client.injectSupervisorCppFault = commandLine &&
            wcsstr(commandLine, L"--halljoy-test-analog-host-supervisor-cpp-fault") != nullptr;
        g_client.injectChildReapTimeout = commandLine &&
            wcsstr(commandLine, L"--halljoy-test-analog-host-child-reap-timeout") != nullptr;
        g_client.injectInvalidIpcHandle = commandLine &&
            wcsstr(commandLine, L"--halljoy-test-analog-host-ipc-handle-rejection") != nullptr;
        if (commandLine &&
            wcsstr(commandLine, L"--halljoy-test-analog-host-child-cpp-fault") != nullptr)
        {
            g_client.shared->diagnosticCppFaultAfterPolls = 3;
        }
#else
        g_client.injectSupervisorCppFault = false;
        g_client.injectChildReapTimeout = false;
        g_client.injectInvalidIpcHandle = false;
#endif
        StabilityTrace_Write(L"INFO", L"analog-host", L"ipc.policy",
            L"transport=inherited_handles named_objects=0 handle_list=1 owner_handle=1 generation_bound=1");
#if defined(HALLJOY_DIAGNOSTIC)
        if (wcsstr(GetCommandLineW(), L"--diagnostic-analog-host-crash-test"))
            g_client.shared->diagnosticCrashAfterPolls = 250;
#endif
        g_client.stopping.store(false, std::memory_order_release);
        g_client.deviceRefreshGeneration.store(0, std::memory_order_release);
        ResetEvent(g_client.stopEvent);
        ResetEvent(g_client.snapshotEvent);
        g_client.snapshotBridgeThread = CreateThread(nullptr, 0, SnapshotBridgeThreadProc, nullptr, 0, nullptr);
        if (!g_client.snapshotBridgeThread)
        {
            const DWORD error = GetLastError();
            CloseClientResourcesLocked();
            (void)g_client.lifecycle.FailStartBeforeWorker(start.generation, error);
            ReleaseSRWLockExclusive(&g_client.lock);
            DebugLog_Write(L"[analog.host] snapshot bridge thread creation failed err=%lu", error);
            return false;
        }
#if defined(HALLJOY_ANALOG_SIMULATOR)
        const bool injectSupervisorStartFailure =
            wcsstr(GetCommandLineW(), L"--halljoy-test-analog-host-supervisor-start-failure") != nullptr;
#else
        constexpr bool injectSupervisorStartFailure = false;
#endif
        g_client.supervisorThread = injectSupervisorStartFailure
            ? nullptr
            : CreateThread(nullptr, 0, SupervisorThreadProc, nullptr, 0, nullptr);
        if (!g_client.supervisorThread)
        {
            const DWORD error = injectSupervisorStartFailure ? ERROR_NOT_ENOUGH_MEMORY : GetLastError();
            const auto requested = g_client.lifecycle.RequestStop(start.generation);
            g_client.stopping.store(true, std::memory_order_release);
            SetEvent(g_client.stopEvent);
            SetEvent(g_client.snapshotEvent);
            const HANDLE bridge = g_client.snapshotBridgeThread;
            ReleaseSRWLockExclusive(&g_client.lock);

            DWORD waitResult = WAIT_FAILED;
            const bool joined = requested.status == halljoy::lifecycle::StopStatus::StopRequested &&
                WaitForClientWorkers(bridge, nullptr, 3000, &waitResult);
            const DWORD waitError = waitResult == WAIT_FAILED ? GetLastError() : ERROR_TIMEOUT;

            AcquireSRWLockExclusive(&g_client.lock);
            if (joined)
            {
                CloseClientResourcesLocked();
                (void)g_client.lifecycle.ConfirmJoined(start.generation);
                StabilityTrace_Write(L"INFO", L"analog-host", L"partial_start.rollback",
                    L"stage=supervisor_create joined=1 resources_released=1 injected=%d",
                    injectSupervisorStartFailure ? 1 : 0);
            }
            else
            {
                g_client.restartBlocked.store(true, std::memory_order_release);
                (void)g_client.lifecycle.MarkPoisoned(start.generation,
                    halljoy::lifecycle::LifecycleOperation::ConfirmJoined,
                    waitResult == WAIT_TIMEOUT
                        ? halljoy::lifecycle::LifecycleErrorCode::StopTimedOut
                        : halljoy::lifecycle::LifecycleErrorCode::PrimitiveFailed,
                    waitError);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"partial_start.poisoned",
                    L"stage=supervisor_create wait=%lu bridge_handle_retained=1 ipc_retained=1 restart_blocked=1",
                    static_cast<unsigned long>(waitResult));
            }
            ReleaseSRWLockExclusive(&g_client.lock);
            DebugLog_Write(L"[analog.host] supervisor thread creation failed err=%lu", error);
            return false;
        }
        const auto running = g_client.lifecycle.ConfirmRunning(start.generation);
        if (!running.IsRunning())
        {
            g_client.restartBlocked.store(true, std::memory_order_release);
            g_client.stopping.store(true, std::memory_order_release);
            SetEvent(g_client.stopEvent);
            SetEvent(g_client.snapshotEvent);
            (void)g_client.lifecycle.MarkPoisoned(start.generation,
                halljoy::lifecycle::LifecycleOperation::ConfirmRunning,
                halljoy::lifecycle::LifecycleErrorCode::InvalidTransition);
            ReleaseSRWLockExclusive(&g_client.lock);
            return false;
        }
        const HANDLE supervisorReadyEvent = g_client.supervisorReadyEvent;
        ReleaseSRWLockExclusive(&g_client.lock);

        WaitForSingleObject(supervisorReadyEvent, 2000);
        DebugLog_Write(L"[analog.host] isolation client started transport=inherited_handles generation=%016llX",
            g_client.nonce);
        return true;
    }
}

void AnalogHostClient_ResetDiagnosticFiles()
{
#if defined(HALLJOY_DIAGNOSTIC)
    DeleteFileW(BuildPathNearExe(L"HallJoyAnalogHost.log").c_str());
    DeleteFileW(BuildPathNearExe(L"HallJoyAnalogHostCrashLatest.txt").c_str());
    DeleteFileW(BuildPathNearExe(L"HallJoyAnalogHostCrashLatest.dmp").c_str());
    DeleteFilesNearExe(L"HallJoyAnalogHostCrash_*.txt");
    DeleteFilesNearExe(L"HallJoyAnalogHostCrash_*.dmp");
#endif
}

bool AnalogHost_TryRunCommand(int& exitCode)
{
    HostLaunchContext launch;
    if (!ParseHostCommand(launch))
        return false;
    exitCode = RunHost(launch);
    return true;
}

bool AnalogHostClient_NativeOnly() noexcept
{
#if defined(HALLJOY_RUST_MAPPING)
    static const bool selected = []() noexcept {
        int count = 0;
        LPWSTR* args = CommandLineToArgvW(GetCommandLineW(), &count);
        if (!args) return false;
        bool matched = false;
        for (int i = 1; i < count; ++i)
            matched = matched || wcscmp(args[i], L"--halljoy-native-only") == 0;
        LocalFree(args);
        return matched;
    }();
    return selected;
#else
    return false;
#endif
}

int AnalogHostClient_Initialise()
{
    if (AnalogHostClient_NativeOnly())
        return WootingAnalogResult_NotAvailable;
    if (!EnsureClientResources())
        return WootingAnalogResult_Failure;

    const ULONGLONG deadline = GetTickCount64() + kHostReadyTimeoutMs;
    while (GetTickCount64() < deadline)
    {
        const LONG status = InterlockedCompareExchange(&g_client.shared->status, 0, 0);
        if (status == Status_Standby) return 0;
        if (status == Status_Ready)
        {
            const DWORD expectedHostPid = g_client.expectedHostPid.load(std::memory_order_acquire);
            const DWORD publishedHostPid = static_cast<DWORD>(
                InterlockedCompareExchange(&g_client.shared->hostPid, 0, 0));
            if (expectedHostPid == 0)
            {
                Sleep(1);
                continue;
            }
            if (publishedHostPid != expectedHostPid)
            {
                g_client.restartBlocked.store(true, std::memory_order_release);
                SetEvent(g_client.stopEvent);
                StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"child.identity_rejected",
                    L"expected_pid=%lu published_pid=%lu restart_blocked=1",
                    expectedHostPid, publishedHostPid);
                return WootingAnalogResult_Failure;
            }
            const int result = InterlockedCompareExchange(&g_client.shared->initResult, 0, 0);
            DebugLog_Write(L"[analog.host] ready init_result=%d pid=%ld restarts=%ld",
                result,
                InterlockedCompareExchange(&g_client.shared->hostPid, 0, 0),
                InterlockedCompareExchange(&g_client.shared->restartCount, 0, 0));
            return result >= 0 ? result : WootingAnalogResult_Failure;
        }
        if (status == Status_Error)
        {
            const int result = InterlockedCompareExchange(&g_client.shared->initResult, 0, 0);
            return result < 0 ? result : WootingAnalogResult_Failure;
        }
        Sleep(20);
    }
    DebugLog_Write(L"[analog.host] initialise timed out status=%ld checkpoint=%s",
        InterlockedCompareExchange(&g_client.shared->status, 0, 0),
        CheckpointName(InterlockedCompareExchange(&g_client.shared->checkpoint, 0, 0)));
    return WootingAnalogResult_Failure;
}

void AnalogHostClient_SetObservationCapture(bool enabled) noexcept
{
    AcquireSRWLockShared(&g_client.lock);
    if(g_client.shared) InterlockedExchange(&g_client.shared->observationCaptureWanted,enabled?1:0);
    if(g_client.snapshotEvent) SetEvent(g_client.snapshotEvent);
    ReleaseSRWLockShared(&g_client.lock);
}

bool AnalogHostClient_IsInitialised()
{
    if (!g_client.shared ||
        InterlockedCompareExchange(&g_client.shared->status, 0, 0) != Status_Ready)
        return false;
    const DWORD expectedHostPid = g_client.expectedHostPid.load(std::memory_order_acquire);
    return expectedHostPid != 0 &&
        static_cast<DWORD>(InterlockedCompareExchange(&g_client.shared->hostPid, 0, 0)) == expectedHostPid;
}

bool AnalogHostClient_RequestDeviceRefresh() noexcept
{
#if defined(HALLJOY_AJAZZ_DIAGNOSTIC)
    // This focused build keeps UAP's initial discovery, but does not restart it
    // on generic Windows topology noise. Native HID discovery remains active.
    // This is diagnostic isolation, not a production hotplug fix.
    return false;
#endif

    AcquireSRWLockShared(&g_client.lock);
    if (g_client.stopping.load(std::memory_order_acquire) ||
        g_client.restartBlocked.load(std::memory_order_acquire) ||
        g_client.lifecycle.State() != halljoy::lifecycle::WorkerState::Running)
    {
        ReleaseSRWLockShared(&g_client.lock);
        return false;
    }
    g_client.deviceRefreshGeneration.fetch_add(1,
        std::memory_order_release);
    if (g_client.deviceRefreshEvent) SetEvent(g_client.deviceRefreshEvent);
    ReleaseSRWLockShared(&g_client.lock);
    return true;
}

bool AnalogHostClient_GetTelemetry(AnalogHostTelemetry* out)
{
    if (!out)
        return false;

    AnalogHostTelemetry result{};
    SharedState* shared = g_client.shared;
    if (!shared || shared->magic != kMagic || shared->version != kVersion || shared->structSize != sizeof(SharedState))
    {
        *out = result;
        return false;
    }

    result.available = true;
    result.status = InterlockedCompareExchange(&shared->status, 0, 0);
    result.ready = result.status == Status_Ready;
    result.initResult = InterlockedCompareExchange(&shared->initResult, 0, 0);
    result.lastError = InterlockedCompareExchange(&shared->lastError, 0, 0);
    result.transportError = InterlockedCompareExchange(&shared->transportError, 0, 0);
    result.restartCount = InterlockedCompareExchange(&shared->restartCount, 0, 0);
    result.unplannedRestartCount = g_client.unplannedRestarts.load(std::memory_order_acquire);
    result.invalidSnapshotCount = InterlockedCompareExchange(&shared->invalidSnapshotCount, 0, 0);
    result.providerV2DualFailureCount =
        InterlockedCompareExchange(&shared->providerV2DualFailureCount, 0, 0);
    result.providerV2PlaneStatus = InterlockedCompareExchange(
        &shared->providerV2PlaneStatus, 0, 0);
    result.providerV2PlaneParentReadOnly =
        InterlockedCompareExchange(
            &shared->providerV2PlaneParentReadOnly, 0, 0) == 1 &&
        g_client.providerPlane.ParentWriteMappingRejected();
    result.providerV2PlaneDeviceCapacity = InterlockedCompareExchange(
        &shared->providerV2PlaneDeviceCapacity, 0, 0);
    result.providerV2PlaneSampleCapacity = InterlockedCompareExchange(
        &shared->providerV2PlaneSampleCapacity, 0, 0);
    result.providerV2PlaneRequiredDeviceCount = InterlockedCompareExchange(
        &shared->providerV2PlaneRequiredDeviceCount, 0, 0);
    result.providerV2PlaneRequiredSampleCount = InterlockedCompareExchange(
        &shared->providerV2PlaneRequiredSampleCount, 0, 0);
    result.providerV2PlaneFailureCount = InterlockedCompareExchange(
        &shared->providerV2PlaneFailureCount, 0, 0);
    result.providerV2PlaneGeneration = static_cast<std::uint64_t>(
        InterlockedCompareExchange64(
            &shared->providerV2PlaneGeneration, 0, 0));
    result.providerV2PlaneMappingBytes = static_cast<std::uint64_t>(
        InterlockedCompareExchange64(
            &shared->providerV2PlaneMappingBytes, 0, 0));
    result.providerV2PlaneTransactionToken = static_cast<std::uint64_t>(
        InterlockedCompareExchange64(
            &shared->providerV2PlaneTransactionToken, 0, 0));
    result.totalPolls = static_cast<std::uint64_t>(InterlockedCompareExchange64(&shared->totalPolls, 0, 0));
    result.totalSuccessfulPolls = static_cast<std::uint64_t>(InterlockedCompareExchange64(&shared->totalSuccessfulPolls, 0, 0));

    const ULONGLONG nowMs = GetTickCount64();
    const LONG64 lastPublish = InterlockedCompareExchange64(&shared->lastPublishTickMs, 0, 0);
    if (lastPublish > 0 && nowMs >= static_cast<ULONGLONG>(lastPublish))
    {
        result.lastPublishAgeMs = static_cast<std::uint32_t>(
            std::min<ULONGLONG>(nowMs - static_cast<ULONGLONG>(lastPublish), 0xffffffffull));
    }

    UiDeviceSnapshot candidate{}, accepted{};
    bool captured=false;
    const auto expectedPid=g_client.expectedHostPid.load(std::memory_order_acquire);
    const halljoy::telemetry::Owner owner{
        static_cast<std::uint64_t>(InterlockedCompareExchange64(&shared->launchNonce,0,0)),
        expectedPid,static_cast<std::uint32_t>(result.restartCount)};
    for (int attempt=0;attempt<5;++attempt) {
        const LONG before=InterlockedCompareExchange(&shared->snapshotSequence,0,0);
        if(before & 1) {YieldProcessor();continue;}
        MemoryBarrier();
        candidate.activeKeyCount=std::clamp(static_cast<int>(shared->denseActiveKeyCount),0,static_cast<int>(kMaxKeys));
        candidate.denseDeviceCount=std::clamp(static_cast<int>(shared->denseDeviceCount),0,static_cast<int>(kMaxDevices));
        candidate.dualCoherent=shared->providerV2PlaneDualCoherent==1;
        candidate.generation=static_cast<std::uint64_t>(InterlockedCompareExchange64(&shared->snapshotGeneration,0,0));
        candidate.timestampUs=static_cast<std::uint64_t>(InterlockedCompareExchange64(&shared->snapshotTimestampUs,0,0));
        candidate.deviceCount=std::clamp(static_cast<int>(shared->deviceTelemetryCount),0,static_cast<int>(kMaxDevices));
        for(int i=0;i<candidate.deviceCount;++i) candidate.devices[i]=shared->deviceTelemetry[i];
        MemoryBarrier();
        const LONG after=InterlockedCompareExchange(&shared->snapshotSequence,0,0);
        if(before==after && !(after & 1) && candidate.deviceCount==candidate.denseDeviceCount) {captured=true;break;}
    }
    const bool healthy=result.ready && expectedPid &&
        expectedPid==g_client.expectedHostPid.load(std::memory_order_acquire) &&
        expectedPid==static_cast<DWORD>(InterlockedCompareExchange(&shared->hostPid,0,0)) &&
        InterlockedCompareExchange(&shared->status,0,0)==Status_Ready && result.lastPublishAgeMs<=1000;
    result.deviceSnapshotValid=g_uiDeviceSnapshots.Resolve(owner,healthy,captured,candidate,nowMs,
        accepted,result.deviceSnapshotReused);
    result.activeKeyCount=accepted.activeKeyCount;
    result.denseDeviceCount=accepted.denseDeviceCount;
    result.deviceCount=accepted.deviceCount;
    result.snapshotGeneration=accepted.generation;
    result.snapshotTimestampUs=accepted.timestampUs;
    result.devices=accepted.devices;
    // Cached metadata cannot establish a new cross-plane transaction's coherence.
    result.providerV2PlaneDualCoherent=result.deviceSnapshotValid && !result.deviceSnapshotReused && accepted.dualCoherent;
    result.providerV2PlaneAvailable =
        result.providerV2PlaneStatus == ProviderPlane_Committed &&
        result.providerV2PlaneDualCoherent;

    AcquireSRWLockExclusive(&g_telemetryRate.lock);
    if (g_telemetryRate.lastSampleMs == 0 ||
        result.totalPolls < g_telemetryRate.lastPolls ||
        result.totalSuccessfulPolls < g_telemetryRate.lastSuccessful)
    {
        g_telemetryRate.lastSampleMs = nowMs;
        g_telemetryRate.lastPolls = result.totalPolls;
        g_telemetryRate.lastSuccessful = result.totalSuccessfulPolls;
        g_telemetryRate.pollHz10 = 0;
        g_telemetryRate.successfulHz10 = 0;
    }
    else
    {
        const ULONGLONG elapsedMs = halljoy::monotonic_time::SaturatingAgeMs(
            nowMs, g_telemetryRate.lastSampleMs);
        if (elapsedMs >= 250)
        {
            const std::uint64_t deltaPolls = result.totalPolls - g_telemetryRate.lastPolls;
            const std::uint64_t deltaSuccessful = result.totalSuccessfulPolls - g_telemetryRate.lastSuccessful;
            g_telemetryRate.pollHz10 = static_cast<std::uint32_t>(std::min<std::uint64_t>(
                1000000ull, (deltaPolls * 10000ull + elapsedMs / 2ull) / elapsedMs));
            g_telemetryRate.successfulHz10 = static_cast<std::uint32_t>(std::min<std::uint64_t>(
                1000000ull, (deltaSuccessful * 10000ull + elapsedMs / 2ull) / elapsedMs));
            g_telemetryRate.lastSampleMs = nowMs;
            g_telemetryRate.lastPolls = result.totalPolls;
            g_telemetryRate.lastSuccessful = result.totalSuccessfulPolls;
        }
    }
    result.hostPollHz10 = g_telemetryRate.pollHz10;
    result.hostSuccessfulPollHz10 = g_telemetryRate.successfulHz10;
    ReleaseSRWLockExclusive(&g_telemetryRate.lock);

    *out = result;
    return true;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool AnalogHostClient_TestTelemetryCoherence()
{
    if(g_client.shared || !wcsstr(GetCommandLineW(),L"--halljoy-test-forbid-backend-init")) return false;
    auto storage=std::make_unique<SharedState>();
    auto* shared=storage.get();
    const auto previousPid=g_client.expectedHostPid.load();
    struct Restore {
        DWORD pid;
        ~Restore(){g_client.shared=nullptr;g_client.expectedHostPid.store(pid);}
    } restore{previousPid};
    g_client.shared=shared;g_client.expectedHostPid=GetCurrentProcessId();
    shared->magic=kMagic;shared->version=kVersion;shared->structSize=sizeof(SharedState);
    shared->hostPid=GetCurrentProcessId();shared->launchNonce=123;shared->status=Status_Ready;
    shared->lastPublishTickMs=GetTickCount64();shared->snapshotSequence=2;shared->snapshotGeneration=1;
    shared->deviceTelemetryCount=shared->denseDeviceCount=1;
    shared->deviceTelemetry[0].vendorId=0x3434;shared->deviceTelemetry[0].productId=0x0e40;
    AnalogHostTelemetry result{};
    bool ok=AnalogHostClient_GetTelemetry(&result) && result.deviceSnapshotValid &&
        !result.deviceSnapshotReused && result.deviceCount==1;
    shared->snapshotSequence=3;
    shared->deviceTelemetryCount=0;shared->deviceTelemetry[0].vendorId=0xffff;
    for(int i=0;i<1000;++i) {
        ok &= AnalogHostClient_GetTelemetry(&result) && result.deviceSnapshotValid &&
            result.deviceSnapshotReused && result.deviceCount==1 && result.denseDeviceCount==1 &&
            result.devices[0].vendorId==0x3434;
    }
    // Even sequence alone is insufficient when descriptive/dense counts differ.
    shared->snapshotSequence=4;
    ok &= AnalogHostClient_GetTelemetry(&result) && result.deviceSnapshotReused && result.deviceCount==1;
    shared->denseDeviceCount=0;shared->snapshotGeneration=2;
    ok &= AnalogHostClient_GetTelemetry(&result) && result.deviceSnapshotValid &&
        !result.deviceSnapshotReused && result.deviceCount==0;
    shared->status=Status_Error;
    ok &= AnalogHostClient_GetTelemetry(&result) && !result.deviceSnapshotValid;
    shared->status=Status_Ready;shared->snapshotSequence=5;
    ok &= AnalogHostClient_GetTelemetry(&result) && !result.deviceSnapshotValid;
    shared->snapshotSequence=6;shared->snapshotGeneration=3;
    shared->deviceTelemetryCount=shared->denseDeviceCount=1;
    ok &= AnalogHostClient_GetTelemetry(&result) && result.deviceSnapshotValid;
    shared->hostPid=GetCurrentProcessId()+1;g_client.expectedHostPid=GetCurrentProcessId()+1;
    shared->snapshotSequence=7;
    ok &= AnalogHostClient_GetTelemetry(&result) && !result.deviceSnapshotValid;
    shared->status=Status_Stopped;AnalogHostClient_GetTelemetry(&result);
    return ok;
}
#endif

bool AnalogHostClient_CaptureTickSnapshot(
    halljoy::uap_parent_snapshot::SnapshotV1* out)
{
    if (!out)
        return false;
    using halljoy::uap_parent_snapshot::SnapshotV1;
    using halljoy::uap_parent_snapshot::ValidationError;
    SnapshotV1 result{};
    SharedState* shared = g_client.shared;
    if (!shared || shared->magic != kMagic || shared->version != kVersion ||
        shared->structSize != sizeof(SharedState) ||
        InterlockedCompareExchange(&shared->status, 0, 0) != Status_Ready)
    {
        *out = result;
        return false;
    }

    for (int attempt = 0; attempt < 5; ++attempt)
    {
        const LONG before = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
        if (before & 1)
        {
            YieldProcessor();
            continue;
        }
        MemoryBarrier();
        result.publicationGeneration = static_cast<std::uint64_t>(
            InterlockedCompareExchange64(&shared->snapshotGeneration, 0, 0));
        result.publicationTimestampUs = static_cast<std::uint64_t>(
            InterlockedCompareExchange64(&shared->snapshotTimestampUs, 0, 0));
        result.providerV2PlaneGeneration = static_cast<std::uint64_t>(
            InterlockedCompareExchange64(
                &shared->providerV2PlaneGeneration, 0, 0));
        result.providerV2PlaneTransactionToken = static_cast<std::uint64_t>(
            InterlockedCompareExchange64(
                &shared->providerV2PlaneTransactionToken, 0, 0));
        const LONG denseDeviceCount = shared->denseDeviceCount;
        const LONG denseActiveKeyCount = shared->denseActiveKeyCount;
        const bool denseCountsFit = denseDeviceCount >= 0 &&
            denseDeviceCount <= static_cast<LONG>(result.denseDevices.size()) &&
            denseActiveKeyCount >= 0 &&
            denseActiveKeyCount <= static_cast<LONG>(result.denseValues.size());
        if (denseCountsFit)
        {
            result.denseDeviceCount = static_cast<std::uint32_t>(denseDeviceCount);
            result.denseActiveKeyCount = static_cast<std::uint32_t>(denseActiveKeyCount);
            std::copy_n(shared->denseValues, result.denseValues.size(),
                result.denseValues.begin());
            for (std::uint32_t i = 0; i < result.denseDeviceCount; ++i)
                result.denseDevices[i] = shared->denseDevices[i];
        }

        result.providerV2PlaneDualCoherent = denseCountsFit &&
            shared->providerV2PlaneDualCoherent == 1 &&
            result.providerV2PlaneGeneration != 0 &&
            result.providerV2PlaneTransactionToken != 0;
        MemoryBarrier();
        const LONG after = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
        if (before != after || (after & 1))
        {
            result = SnapshotV1{};
            continue;
        }
        if (!denseCountsFit ||
            halljoy::uap_parent_snapshot::Validate(result) != ValidationError::None)
        {
            *out = SnapshotV1{};
            return false;
        }
        *out = result;
        return true;
    }
    *out = SnapshotV1{};
    return false;
}

bool AnalogHostClient_CaptureProviderV2PlaneHeader(
    halljoy::analog_provider_v2::AnalogSnapshotHeaderV2* out)
{
    if (!out)
        return false;
    *out = halljoy::analog_provider_v2::AnalogSnapshotHeaderV2{};
    SharedState* const shared = g_client.shared;
    if (!shared || shared->magic != kMagic || shared->version != kVersion ||
        shared->structSize != sizeof(SharedState) ||
        InterlockedCompareExchange(
            &shared->providerV2PlaneDualCoherent, 0, 0) != 1 ||
        InterlockedCompareExchange(&shared->providerV2PlaneStatus, 0, 0) !=
            ProviderPlane_Committed)
    {
        return false;
    }

    const std::uint64_t generation = static_cast<std::uint64_t>(
        InterlockedCompareExchange64(
            &shared->providerV2PlaneGeneration, 0, 0));
    const std::uint64_t token = static_cast<std::uint64_t>(
        InterlockedCompareExchange64(
            &shared->providerV2PlaneTransactionToken, 0, 0));
    const LONG slotValue = InterlockedCompareExchange(
        &shared->providerV2PlaneCommittedSlot, 0, 0);
    if (generation == 0 || token == 0 || slotValue < 0 ||
        slotValue >= static_cast<LONG>(
            halljoy::provider_v2_data_plane::kSlotCount))
    {
        return false;
    }

    auto lease = g_client.providerPlane.AcquireRead();
    if (!lease || lease.PlaneGeneration() != generation ||
        lease.LaunchNonce() != g_client.nonce)
    {
        return false;
    }
    halljoy::provider_v2_data_plane::ConstSlotViewV1 view{};
    if (lease.ValidateSlot(static_cast<std::uint32_t>(slotValue), token,
        &view) != halljoy::provider_v2_data_plane::ValidationError::None)
    {
        return false;
    }
    const auto candidate = *view.snapshot;
    MemoryBarrier();
    // The parent view deliberately has no write permission.  Interlocked
    // read-modify-write operations fault even when their exchange value is
    // unchanged, so force one aligned read without attempting a write.
    const volatile LONG64* const sequenceAddress =
        reinterpret_cast<const volatile LONG64*>(&view.commit->sequence);
    const auto sequenceAfter = static_cast<std::uint64_t>(
        *sequenceAddress);
    if (sequenceAfter != view.observedSequence ||
        InterlockedCompareExchange(
            &shared->providerV2PlaneDualCoherent, 0, 0) != 1 ||
        InterlockedCompareExchange(&shared->providerV2PlaneStatus, 0, 0) !=
            ProviderPlane_Committed ||
        static_cast<std::uint64_t>(InterlockedCompareExchange64(
            &shared->providerV2PlaneGeneration, 0, 0)) != generation ||
        static_cast<std::uint64_t>(InterlockedCompareExchange64(
            &shared->providerV2PlaneTransactionToken, 0, 0)) != token ||
        InterlockedCompareExchange(&shared->providerV2PlaneCommittedSlot,
            0, 0) != slotValue ||
        !halljoy::analog_provider_v2::IsAuthoritative(candidate))
    {
        return false;
    }
    *out = candidate;
    return true;
}

AnalogHostProviderV2ReadLease
AnalogHostClient_AcquireProviderV2Snapshot() noexcept
{
    return g_client.providerSnapshotBroker.Acquire();
}

WootingAnalogResult AnalogHostClient_Uninitialise()
{
    AcquireSRWLockExclusive(&g_client.lock);
    const auto lifecycleState = g_client.lifecycle.State();
    if (!ClientOwnsResourcesLocked() &&
        (lifecycleState == halljoy::lifecycle::WorkerState::Stopped ||
         lifecycleState == halljoy::lifecycle::WorkerState::Joined))
    {
        ReleaseSRWLockExclusive(&g_client.lock);
        return WootingAnalogResult_Ok;
    }
    if (lifecycleState == halljoy::lifecycle::WorkerState::Poisoned)
    {
        if (g_client.stopEvent) SetEvent(g_client.stopEvent);
        if (g_client.snapshotEvent) SetEvent(g_client.snapshotEvent);
        ReleaseSRWLockExclusive(&g_client.lock);
        return WootingAnalogResult_Failure;
    }

    const auto generation = g_client.lifecycle.Generation();
    const auto requested = g_client.lifecycle.RequestStop(generation);
    if (requested.status != halljoy::lifecycle::StopStatus::StopRequested)
    {
        g_client.restartBlocked.store(true, std::memory_order_release);
        ReleaseSRWLockExclusive(&g_client.lock);
        return WootingAnalogResult_Failure;
    }

    HostLog(L"client shutdown begin");
    g_client.stopping.store(true, std::memory_order_release);
    if (g_client.stopEvent) SetEvent(g_client.stopEvent);
    if (g_client.snapshotEvent) SetEvent(g_client.snapshotEvent);
    const HANDLE stopEvent = g_client.stopEvent;
    const HANDLE snapshotEvent = g_client.snapshotEvent;
    const HANDLE supervisor = g_client.supervisorThread;
    const HANDLE snapshotBridge = g_client.snapshotBridgeThread;
    const HANDLE job = g_client.job;
    ReleaseSRWLockExclusive(&g_client.lock);

    DWORD waitResult = WAIT_FAILED;
    bool cleanThreadShutdown = WaitForClientWorkers(snapshotBridge, supervisor, 6000, &waitResult);
    if (!cleanThreadShutdown)
    {
        const DWORD waitError = waitResult == WAIT_FAILED ? GetLastError() : ERROR_TIMEOUT;
        DebugLog_Write(L"[analog.host] worker group stop wait result=0x%08lX err=%lu; terminating child job and retrying",
            waitResult, waitError);
        if (stopEvent) SetEvent(stopEvent);
        if (snapshotEvent) SetEvent(snapshotEvent);
        if (job) TerminateJobObject(job, 0xE051484Fu);
        cleanThreadShutdown = WaitForClientWorkers(snapshotBridge, supervisor, 4000, &waitResult);
    }
    const DWORD waitError = waitResult == WAIT_FAILED ? GetLastError() : ERROR_TIMEOUT;

    AcquireSRWLockExclusive(&g_client.lock);
    if (!cleanThreadShutdown)
    {
        g_client.restartBlocked.store(true, std::memory_order_release);
        const auto poisoned = g_client.lifecycle.MarkPoisoned(generation,
            halljoy::lifecycle::LifecycleOperation::ConfirmJoined,
            waitResult == WAIT_TIMEOUT
                ? halljoy::lifecycle::LifecycleErrorCode::StopTimedOut
                : halljoy::lifecycle::LifecycleErrorCode::PrimitiveFailed,
            waitError);
        ReleaseSRWLockExclusive(&g_client.lock);
        StabilityTrace_WriteCritical(L"ERROR", L"analog-host", L"stop.timeout",
            L"generation=%llu wait=%lu win32=%lu bridge_handle_retained=%d supervisor_handle_retained=%d ipc_retained=1 job_retained=%d restart_blocked=1",
            static_cast<unsigned long long>(poisoned.generation.Value()),
            static_cast<unsigned long>(waitResult), static_cast<unsigned long>(waitError),
            snapshotBridge ? 1 : 0, supervisor ? 1 : 0, job ? 1 : 0);
        DebugLog_Write(L"[analog.host] parent worker group did not join; resources retained and restart blocked");
        HostLog(L"client shutdown poisoned; deferred process cleanup");
        SupportLog_ReportFailure("uap.shutdown_poisoned", waitError);
        return WootingAnalogResult_Failure;
    }
    CloseClientResourcesLocked();
    const auto joined = g_client.lifecycle.ConfirmJoined(generation);
    ReleaseSRWLockExclusive(&g_client.lock);
    StabilityTrace_Write(L"INFO", L"analog-host", L"stop.joined",
        L"generation=%llu workers=2 resources_released=1",
        static_cast<unsigned long long>(joined.generation.Value()));
    DebugLog_Write(L"[analog.host] isolation client stopped");
    HostLog(L"client shutdown complete");
    return joined.RestartSafe() ? WootingAnalogResult_Ok : WootingAnalogResult_Failure;
}

WootingAnalogResult AnalogHostClient_SetKeycodeMode(WootingAnalog_KeycodeType mode)
{
    if (!g_client.shared)
        return WootingAnalogResult_UnInitialized;
    const bool standby = InterlockedCompareExchange(&g_client.shared->status, 0, 0) == Status_Standby;
    if (!standby && !AnalogHostClient_IsInitialised()) return WootingAnalogResult_UnInitialized;
    if (mode < WootingAnalog_KeycodeType_HID || mode > WootingAnalog_KeycodeType_VirtualKeyTranslate)
        return WootingAnalogResult_InvalidArgument;
    if (standby) return mode == WootingAnalog_KeycodeType_HID ? WootingAnalogResult_Ok :
        WootingAnalogResult_NotAvailable;
    InterlockedExchange(&g_client.shared->requestedKeycodeMode, static_cast<LONG>(mode));
    const ULONGLONG deadline = GetTickCount64() + 500;
    while (GetTickCount64() < deadline)
    {
        if (InterlockedCompareExchange(&g_client.shared->appliedKeycodeMode, 0, 0) == static_cast<LONG>(mode))
            return WootingAnalogResult_Ok;
        if (!AnalogHostClient_IsInitialised())
            return WootingAnalogResult_UnInitialized;
        Sleep(1);
    }
    return WootingAnalogResult_Failure;
}

int AnalogHostClient_GetConnectedDevicesInfo(WootingAnalog_DeviceInfo_FFI** buffer, unsigned int len)
{
    if (!buffer || len == 0)
        return len == 0 ? 0 : WootingAnalogResult_InvalidArgument;
    std::fill_n(buffer, len, nullptr);

    SharedState* shared = g_client.shared;
    if (shared && InterlockedCompareExchange(&shared->status, 0, 0) == Status_Standby) return 0;
    if (!shared || !AnalogHostClient_IsInitialised())
        return WootingAnalogResult_UnInitialized;

    std::array<HallJoyPluginTelemetry::DeviceV1, kMaxDevices> devices{};
    int count = 0;
    bool copied = false;
    for (int attempt = 0; attempt < 5; ++attempt)
    {
        const LONG before = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
        if (before & 1)
        {
            YieldProcessor();
            continue;
        }
        MemoryBarrier();
        count = std::clamp(static_cast<int>(shared->deviceTelemetryCount), 0,
            static_cast<int>((std::min)(static_cast<unsigned int>(kMaxDevices), len)));
        for (int i = 0; i < count; ++i)
            devices[static_cast<std::size_t>(i)] = shared->deviceTelemetry[i];
        MemoryBarrier();
        const LONG after = InterlockedCompareExchange(&shared->snapshotSequence, 0, 0);
        if (before == after && !(after & 1))
        {
            copied = true;
            break;
        }
    }
    if (!copied)
        return WootingAnalogResult_Failure;
    if (count == 0)
        return WootingAnalogResult_NoDevices;

    AcquireSRWLockExclusive(&g_deviceInfoCache.lock);
    for (int i = 0; i < count; ++i)
    {
        const auto& source = devices[static_cast<std::size_t>(i)];
        auto& manufacturer = g_deviceInfoCache.manufacturers[static_cast<std::size_t>(i)];
        auto& name = g_deviceInfoCache.names[static_cast<std::size_t>(i)];
        manufacturer.fill('\0');
        name.fill('\0');
        std::copy_n(source.manufacturer, (std::min)(manufacturer.size() - 1, sizeof(source.manufacturer)), manufacturer.data());
        std::copy_n(source.name, (std::min)(name.size() - 1, sizeof(source.name)), name.data());

        auto& info = g_deviceInfoCache.info[static_cast<std::size_t>(i)];
        info.vendor_id = source.vendorId;
        info.product_id = source.productId;
        info.manufacturer_name = manufacturer.data();
        info.device_name = name.data();
        info.device_id = source.deviceId;
        info.device_type = WootingAnalog_DeviceType_Keyboard;
        buffer[i] = &info;
    }
    ReleaseSRWLockExclusive(&g_deviceInfoCache.lock);
    return count;
}

float AnalogHostClient_ReadAnalog(unsigned short code)
{
    if (code >= kMaxKeys)
        return static_cast<float>(WootingAnalogResult_InvalidArgument);
    std::array<float, kMaxKeys> values{};
    int activeCount = 0;
    if (!DenseSnapshot(values, activeCount))
        return static_cast<float>(WootingAnalogResult_UnInitialized);
    return values[code];
}

float AnalogHostClient_ReadAnalogDevice(unsigned short code, WootingAnalog_DeviceID deviceId)
{
    if (code >= kMaxKeys)
        return static_cast<float>(WootingAnalogResult_InvalidArgument);
    if (deviceId == 0)
        return AnalogHostClient_ReadAnalog(code);
    std::array<float, kMaxKeys> values{};
    int activeCount = 0;
    if (!DenseSnapshot(values, activeCount, deviceId))
        return static_cast<float>(WootingAnalogResult_NoDevices);
    return values[code];
}

int AnalogHostClient_ReadFullBuffer(unsigned short* codeBuffer, float* analogBuffer, unsigned int len)
{
    if (!codeBuffer || !analogBuffer || len == 0)
        return len == 0 ? 0 : WootingAnalogResult_InvalidArgument;
    std::array<unsigned short, kMaxKeys> codes{};
    std::array<float, kMaxKeys> values{};
    int count = 0;
    if (!Snapshot(codes, values, count))
        return WootingAnalogResult_UnInitialized;
    const int n = std::min(count, static_cast<int>(len));
    for (int i = 0; i < n; ++i)
    {
        codeBuffer[i] = codes[static_cast<size_t>(i)];
        analogBuffer[i] = values[static_cast<size_t>(i)];
    }
    return n;
}

int AnalogHostClient_ReadFullBufferDevice(unsigned short* codeBuffer, float* analogBuffer, unsigned int len, WootingAnalog_DeviceID deviceId)
{
    if (!codeBuffer || !analogBuffer || len == 0)
        return len == 0 ? 0 : WootingAnalogResult_InvalidArgument;
    if (deviceId == 0)
        return AnalogHostClient_ReadFullBuffer(codeBuffer, analogBuffer, len);
    std::array<unsigned short, kMaxKeys> codes{};
    std::array<float, kMaxKeys> values{};
    int count = 0;
    if (!Snapshot(codes, values, count, deviceId))
        return WootingAnalogResult_NoDevices;
    const int n = std::min(count, static_cast<int>(len));
    for (int i = 0; i < n; ++i)
    {
        codeBuffer[i] = codes[static_cast<size_t>(i)];
        analogBuffer[i] = values[static_cast<size_t>(i)];
    }
    return n;
}
