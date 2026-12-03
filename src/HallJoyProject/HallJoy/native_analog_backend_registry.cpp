#include "perf_trace.h"
#include "native_analog_backend_registry.h"

#include "native_analog_routing.h"
#include "stability_trace.h"
#include "worker_exception_barrier.h"

#include <algorithm>
#include <array>
#include <cstring>
#include <iterator>
#include <mutex>
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <Windows.h>
#include "native_hid_inventory.h"
#include "native_hid_interface_claim_registry.h"

// The manifest is the only central source edit required by a manually added
// native protocol. Getter declarations and catalog entries are both generated
// from it, so the registry never needs protocol-specific headers.
#define HALLJOY_NATIVE_BACKEND(getter) const NativeAnalogBackendDescriptor& getter();
#include "native_analog_backends.def"
#undef HALLJOY_NATIVE_BACKEND

namespace
{
#define HALLJOY_NATIVE_BACKEND(getter) &getter(),
const NativeAnalogBackendDescriptor* const kCatalog[] = {
#include "native_analog_backends.def"
};
#undef HALLJOY_NATIVE_BACKEND

static_assert(std::size(kCatalog) == kNativeAnalogBackendMaxCount,
    "Compiled catalog and shared diagnostic/lifecycle capacity must match.");

halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount> g_lifecycle;
std::mutex g_lifecycleMutex;
std::mutex g_discoveryGate;
#if defined(HALLJOY_RUST_MAPPING)
std::mutex g_discoveryControl;
HANDLE g_discoveryThread = nullptr;
HANDLE g_discoveryStop = nullptr;
HANDLE g_discoveryWake = nullptr;
#endif

std::uint64_t CurrentOwnerToken() noexcept
{
    return static_cast<std::uint64_t>(GetCurrentThreadId());
}

bool DescriptorValidAt(std::size_t index)
{
    return index < std::size(kCatalog) && kCatalog[index] &&
        NativeAnalogBackendDescriptor_IsValid(*kCatalog[index]);
}

void TraceLifecycleFailure(
    std::size_t index,
    const wchar_t* level,
    const wchar_t* event,
    const NativeAnalogBackendLifecycleSnapshot& snapshot) noexcept
{
    StabilityTrace_WriteCritical(level, L"native-registry", event,
        L"index=%llu state=%u generation=%llu error=%u operation=%u native_error=%lu owner=%llu",
        static_cast<unsigned long long>(index),
        static_cast<unsigned>(snapshot.state),
        static_cast<unsigned long long>(snapshot.generation.Value()),
        static_cast<unsigned>(snapshot.lastError.code),
        static_cast<unsigned>(snapshot.lastError.operation),
        static_cast<unsigned long>(snapshot.lastError.native_error),
        static_cast<unsigned long long>(snapshot.ownerToken));
}
}

bool NativeAnalogBackends_CatalogIsValid()
{
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (!DescriptorValidAt(i))
            return false;
        for (std::size_t j = 0; j < i; ++j)
        {
            if (!DescriptorValidAt(j))
                return false;
            if (std::strcmp(kCatalog[i]->id, kCatalog[j]->id) == 0 ||
                kCatalog[i]->protocol == kCatalog[j]->protocol)
                return false;
        }
    }
    return true;
}

bool NativeAnalogBackends_Reset()
{
    if (!NativeAnalogBackends_StopAll())
        return false;
    NativeAnalogRouting_Reset();
    return true;
}

bool NativeAnalogBackends_PrepareRouting()
{
    if (!NativeAnalogBackends_CatalogIsValid())
        return false;
    bool any = false;
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (!DescriptorValidAt(i))
            continue;
        const auto& d = *kCatalog[i];
        if (!d.prepareRouting)
            continue;
#if defined(HALLJOY_AJAZZ_DIAGNOSTIC)
        StabilityTrace_Write(L"INFO",L"ajazz-startup",L"provider.probe.begin",L"provider=%hs",d.id);
#endif
        const auto prepareStart = halljoy::perf::Now();
        const bool found=d.prepareRouting();
        halljoy::perf::Span("native.prepare_routing", i, prepareStart, d.id);
#if defined(HALLJOY_AJAZZ_DIAGNOSTIC)
        StabilityTrace_Write(L"INFO",L"ajazz-startup",L"provider.probe.end",L"provider=%hs found=%u",d.id,found?1u:0u);
#endif
        any = found || any;
    }
    return any;
}

namespace
{
void ReprobeNativeRoutes(std::span<const std::string> presentHidPaths)
{
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (DescriptorValidAt(i) && kCatalog[i]->reprobeBeforeUapRestart)
            kCatalog[i]->reprobeBeforeUapRestart(presentHidPaths);
    }
}

#if defined(HALLJOY_RUST_MAPPING)
DWORD WINAPI DiscoveryThread(void*) noexcept
{
    return halljoy::worker::RunWorkerEntryBarrier([] {
        const HANDLE waits[] = {g_discoveryStop, g_discoveryWake};
        std::vector<std::string> last;
        bool haveInventory = false;
        while (WaitForMultipleObjects(2, waits, FALSE, INFINITE) == WAIT_OBJECT_0 + 1)
        {
            std::unique_lock gate(g_discoveryGate, std::try_to_lock);
            if (!gate.owns_lock()) continue; // The fallback still owns its HID handles.
            std::vector<wchar_t> paths;
            if (!halljoy::native_hid::ReadPresentInterfaces(paths)) continue;
            std::vector<std::string> present;
            for (const wchar_t* path = paths.data(); *path; path += wcslen(path) + 1)
                present.push_back(halljoy::native_hid::MakeInterfaceClaimToken(path));
            std::sort(present.begin(), present.end());
            if (haveInventory && present == last) continue;
            haveInventory = true;
            last = std::move(present);
            if (WaitForSingleObject(g_discoveryStop, 0) == WAIT_TIMEOUT)
                ReprobeNativeRoutes(last);
        }
        return 0u;
    }, [](const halljoy::worker::WorkerExceptionRecord&) noexcept {
        StabilityTrace_WriteCritical(L"ERROR", L"native-registry", L"discovery.fault", L"worker=hid");
    }, [](const halljoy::worker::WorkerExceptionRecord&) noexcept {}, 1);
}

bool StartDiscovery()
{
    const std::lock_guard lock(g_discoveryControl);
    if (g_discoveryThread)
        return WaitForSingleObject(g_discoveryThread, 0) == WAIT_TIMEOUT;
    g_discoveryStop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    g_discoveryWake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (g_discoveryStop && g_discoveryWake)
        g_discoveryThread = CreateThread(nullptr, 0, DiscoveryThread, nullptr, 0, nullptr);
    if (g_discoveryThread) return true;
    if (g_discoveryStop) CloseHandle(g_discoveryStop);
    if (g_discoveryWake) CloseHandle(g_discoveryWake);
    g_discoveryStop = g_discoveryWake = nullptr;
    return false;
}

bool StopDiscovery()
{
    HANDLE thread = nullptr;
    {
        const std::lock_guard lock(g_discoveryControl);
        if (!g_discoveryThread) return true;
        thread = g_discoveryThread;
        SetEvent(g_discoveryStop);
    }
    if (WaitForSingleObject(thread, 5000) != WAIT_OBJECT_0)
    {
        StabilityTrace_WriteCritical(L"ERROR", L"native-registry", L"discovery.stop_incomplete",
            L"worker=hid resources_retained=1");
        return false;
    }
    const std::lock_guard lock(g_discoveryControl);
    CloseHandle(thread);
    CloseHandle(g_discoveryStop);
    CloseHandle(g_discoveryWake);
    g_discoveryThread = g_discoveryStop = g_discoveryWake = nullptr;
    return true;
}
#endif
}

void NativeAnalogBackends_ReprobeBeforeUapRestart(std::span<const std::string> presentHidPaths)
{
    const std::lock_guard lock(g_discoveryGate);
    ReprobeNativeRoutes(presentHidPaths);
}

std::unique_lock<std::mutex> NativeAnalogBackends_LockDiscoveryForFallback()
{
    return std::unique_lock(g_discoveryGate);
}

void NativeAnalogBackends_RequestDiscovery()
{
#if defined(HALLJOY_RUST_MAPPING)
    const std::lock_guard lock(g_discoveryControl);
    if (g_discoveryWake) SetEvent(g_discoveryWake);
#endif
}

NativeAnalogPhaseStartResult NativeAnalogBackends_StartPhase(NativeAnalogStartPhase phase)
{
    NativeAnalogPhaseStartResult phaseResult{};
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (!DescriptorValidAt(i))
            continue;
        const auto& d = *kCatalog[i];
        if (d.startPhase != phase)
            continue;
        ++phaseResult.considered;
        const bool presentBefore = d.isProtocolDevicePresent();
        halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount>::StartDecision decision;
        {
            const std::lock_guard lock(g_lifecycleMutex);
            decision = g_lifecycle.BeginStart(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto startStart = halljoy::perf::Now();
            const bool started = d.start();
            halljoy::perf::Span("native.start", i, startStart, d.id);
            const std::lock_guard lock(g_lifecycleMutex);
            decision.result = g_lifecycle.CompleteStart(
                i, CurrentOwnerToken(), decision.result.generation, started);
        }
        if (decision.result.status == halljoy::lifecycle::StartStatus::Failed ||
            decision.result.status == halljoy::lifecycle::StartStatus::Rejected)
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
                const std::lock_guard lock(g_lifecycleMutex);
                snapshot = g_lifecycle.GetSnapshot(i);
            }
            TraceLifecycleFailure(i,
                decision.result.status == halljoy::lifecycle::StartStatus::Failed
                    ? L"WARN" : L"ERROR",
                decision.result.status == halljoy::lifecycle::StartStatus::Failed
                    ? L"start.unavailable" : L"start.rejected",
                snapshot);
        }

        if (decision.result.IsRunning())
        {
            ++phaseResult.running;
        }
        else if (decision.result.status == halljoy::lifecycle::StartStatus::Failed)
        {
            if (presentBefore || d.isProtocolDevicePresent())
                ++phaseResult.requiredFailures;
            else
                ++phaseResult.unavailable;
        }
        else
        {
            // Rejected/ambiguous ownership is never safe to commit as part of
            // a new application startup transaction.
            ++phaseResult.rejected;
        }
    }
#if defined(HALLJOY_RUST_MAPPING)
    if (phase == NativeAnalogStartPhase::BeforeUap && phaseResult.TransactionSafe() && !StartDiscovery())
        StabilityTrace_WriteCritical(L"ERROR", L"native-registry", L"discovery.start_failed", L"worker=hid");
#endif
    return phaseResult;
}

bool NativeAnalogBackends_StopPhase(NativeAnalogStartPhase phase)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (phase == NativeAnalogStartPhase::BeforeUap && !StopDiscovery()) return false;
#endif
    bool allStopped = true;
    for (std::size_t i = std::size(kCatalog); i-- > 0;)
    {
        if (!DescriptorValidAt(i))
            continue;
        const auto& d = *kCatalog[i];
        if (d.startPhase != phase)
            continue;
        halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount>::StopDecision decision;
        {
            const std::lock_guard lock(g_lifecycleMutex);
            decision = g_lifecycle.BeginStop(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto stopStart = halljoy::perf::Now();
            const auto backendResult = d.stop(decision.result.generation);
            halljoy::perf::Span("native.stop", i, stopStart, d.id);
            const std::lock_guard lock(g_lifecycleMutex);
            decision.result = g_lifecycle.CompleteStop(
                i, CurrentOwnerToken(), decision.result.generation, backendResult);
        }
        if (!decision.result.Completed())
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
                const std::lock_guard lock(g_lifecycleMutex);
                snapshot = g_lifecycle.GetSnapshot(i);
            }
            TraceLifecycleFailure(i, L"ERROR", L"stop.incomplete", snapshot);
        }
        allStopped = decision.result.Completed() && allStopped;
    }
    return allStopped;
}

bool NativeAnalogBackends_StopAll()
{
#if defined(HALLJOY_RUST_MAPPING)
    if (!StopDiscovery()) return false;
#endif
    bool allStopped = true;
    for (std::size_t i = std::size(kCatalog); i-- > 0;)
    {
        if (!DescriptorValidAt(i))
            continue;
        halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount>::StopDecision decision;
        {
            const std::lock_guard lock(g_lifecycleMutex);
            decision = g_lifecycle.BeginStop(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto stopStart = halljoy::perf::Now();
            const auto backendResult = kCatalog[i]->stop(decision.result.generation);
            halljoy::perf::Span("native.stop", i, stopStart, kCatalog[i]->id);
            const std::lock_guard lock(g_lifecycleMutex);
            decision.result = g_lifecycle.CompleteStop(
                i, CurrentOwnerToken(), decision.result.generation, backendResult);
        }
        if (!decision.result.Completed())
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
                const std::lock_guard lock(g_lifecycleMutex);
                snapshot = g_lifecycle.GetSnapshot(i);
            }
            TraceLifecycleFailure(i, L"ERROR", L"stop.incomplete", snapshot);
        }
        allStopped = decision.result.Completed() && allStopped;
    }
    return allStopped;
}

void NativeAnalogBackends_NotifyDeviceChange()
{
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (!DescriptorValidAt(i) || !kCatalog[i]->notifyDeviceChange)
            continue;
        kCatalog[i]->notifyDeviceChange();
    }
}

bool NativeAnalogBackends_AnyProtocolDevicePresent()
{
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (DescriptorValidAt(i) && kCatalog[i]->isProtocolDevicePresent())
            return true;
    }
    return false;
}

bool NativeAnalogBackends_AnyConnected()
{
    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (DescriptorValidAt(i) && kCatalog[i]->isConnected())
            return true;
    }
    return false;
}

void NativeAnalogBackends_VisitObservations(halljoy::observation::Sink sink)
{
    for (const auto* descriptor : kCatalog)
        if (descriptor->getObservations && descriptor->isConnected())
            descriptor->getObservations(sink);
}

NativeAnalogReadResult NativeAnalogBackends_ReadMilli(std::uint16_t hidUsage)
{
    NativeAnalogReadResult result{};
    if (hidUsage == 0)
        return result;

    for (std::size_t i = 0; i < std::size(kCatalog); ++i)
    {
        if (!DescriptorValidAt(i))
            continue;
        const auto& d = *kCatalog[i];
        if (!d.isConnected())
            continue;
        result.connected = true;
        if (!d.ownsHid(hidUsage))
            continue;
        result.owned = true;
        result.milli = std::max(result.milli,
            static_cast<std::uint16_t>(std::min<std::uint32_t>(d.getMilli(hidUsage), 1000u)));
    }
    return result;
}

bool NativeAnalogBackends_ReadSnapshotV2(
    std::size_t index, halljoy::native_analog_snapshot::OutputV1 output)
{
    if (!DescriptorValidAt(index) || !kCatalog[index]->getSnapshotV2)
        return false;
    return kCatalog[index]->getSnapshotV2(output);
}

std::size_t NativeAnalogBackends_Count()
{
    return std::size(kCatalog);
}

const NativeAnalogBackendDescriptor* NativeAnalogBackends_Descriptor(std::size_t index)
{
    return DescriptorValidAt(index) ? kCatalog[index] : nullptr;
}

bool NativeAnalogBackends_GetTelemetry(std::size_t index, NativeAnalogBackendTelemetry* out)
{
    if (!out)
        return false;
    *out = NativeAnalogBackendTelemetry{};
    if (!DescriptorValidAt(index))
        return false;
    kCatalog[index]->getTelemetry(out);
    return true;
}

bool NativeAnalogBackends_GetLifecycle(
    std::size_t index, NativeAnalogBackendLifecycleSnapshot* out)
{
    if (!out || index >= std::size(kCatalog))
        return false;
    const std::lock_guard lock(g_lifecycleMutex);
    *out = g_lifecycle.GetSnapshot(index);
    return true;
}
