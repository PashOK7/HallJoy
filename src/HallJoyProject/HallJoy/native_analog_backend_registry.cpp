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

#if defined(HALLJOY_RUST_MAPPING)
namespace registry_abi {
using namespace halljoy::lifecycle;
using Host = BackendLifecycleRegistry<kNativeAnalogBackendMaxCount>;
struct Call {
    std::uint64_t owner, generation = 0, returned = 0;
    std::uint32_t native = 0;
    std::uint8_t op = 0, status = 0, state = 0, error = 0;
};
struct Decision {
    std::uint64_t supplied, active;
    std::uint32_t native;
    LifecycleErrorCode code;
    LifecycleOperation operation;
    WorkerState from, requested;
    std::uint64_t owner, generation;
    WorkerState state;
    std::uint8_t status, invoke, reserved[5];

    LifecycleError fault() const noexcept {
        return {code, operation, from, requested, GenerationId(supplied), GenerationId(active), native};
    }
    StartResult started() const noexcept {
        return {static_cast<StartStatus>(status), state, GenerationId(generation), fault()};
    }
    StopResult stopped() const noexcept {
        return {static_cast<StopStatus>(status), state, GenerationId(generation), fault()};
    }
};
static_assert(sizeof(Call)==32 && offsetof(Call,op)==28);
static_assert(sizeof(Decision)==48 && offsetof(Decision,state)==40);
static_assert(static_cast<unsigned>(WorkerState::Poisoned)==6 &&
              static_cast<unsigned>(LifecycleErrorCode::BackendContractViolation)==10 &&
              static_cast<unsigned>(LifecycleOperation::ConfirmJoined)==5 &&
              static_cast<unsigned>(StopStatus::Rejected)==6 &&
              static_cast<unsigned>(StartStatus::Rejected)==5);
extern "C" Decision halljoy_backend_step_v1(std::size_t, Call) noexcept;
struct Registry {
    Host::StartDecision BeginStart(std::size_t i, std::uint64_t owner) const noexcept {
        Call call{owner}; call.op=1;
        const auto d=halljoy_backend_step_v1(i,call);
        return {d.started(),d.invoke!=0};
    }
    StartResult CompleteStart(std::size_t i, std::uint64_t owner, GenerationId generation, bool ok) const noexcept {
        Call call{owner,generation.Value()}; call.op=ok?2:3;
        return halljoy_backend_step_v1(i,call).started();
    }
    Host::StopDecision BeginStop(std::size_t i, std::uint64_t owner) const noexcept {
        Call call{owner}; call.op=4;
        const auto d=halljoy_backend_step_v1(i,call);
        return {d.stopped(),d.invoke!=0};
    }
    StopResult CompleteStop(std::size_t i, std::uint64_t owner, GenerationId generation, const StopResult& result) const noexcept {
        Call call{owner,generation.Value(),result.generation.Value(),result.error.native_error,
            5,static_cast<std::uint8_t>(result.status),static_cast<std::uint8_t>(result.state),
            static_cast<std::uint8_t>(result.error.code)};
        return halljoy_backend_step_v1(i,call).stopped();
    }
    Host::Snapshot GetSnapshot(std::size_t i) const noexcept {
        const auto d=halljoy_backend_step_v1(i,{});
        return {d.state,GenerationId(d.generation),d.fault(),d.owner};
    }
};
}
registry_abi::Registry g_lifecycle;
#else
halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount> g_lifecycle;
std::mutex g_lifecycleMutex;
#endif
std::mutex g_discoveryGate;

std::uint64_t CurrentOwnerToken() noexcept
{
    return static_cast<std::uint64_t>(GetCurrentThreadId());
}

bool DescriptorValidAt(std::size_t index)
{
    return index < std::size(kCatalog) && kCatalog[index] &&
        NativeAnalogBackendDescriptor_IsValid(*kCatalog[index]);
}

#if defined(HALLJOY_RUST_MAPPING)
struct RustProvider {
    const char* id;
    std::uint32_t protocol;
    bool (*connected)();
    bool (*owns)(std::uint16_t);
    float (*depth)(std::uint16_t);
};
struct RustSample {
    float depth;
    std::uint8_t owned, connected;
    std::uint16_t reserved;
};
static_assert(sizeof(RustSample) == 8);
extern "C" unsigned halljoy_providers_valid_v1(const RustProvider*, std::size_t);
extern "C" RustSample halljoy_providers_read_v1(const RustProvider*, std::size_t, std::uint16_t);

// Descriptors and their function pointers are process-lifetime constants.
struct Providers {
    std::array<RustProvider, std::size(kCatalog)> rows{};
    bool valid = false;
    Providers() {
        for (std::size_t i = 0; i < rows.size(); ++i) {
            if (!DescriptorValidAt(i)) return;
            const auto& d = *kCatalog[i];
            rows[i] = { d.id, static_cast<std::uint32_t>(d.protocol), d.isConnected, d.ownsHid, d.getDepth };
        }
        valid = halljoy_providers_valid_v1(rows.data(), rows.size()) != 0;
    }
};
const Providers& GetProviders() {
    static const Providers table;
    return table;
}
#endif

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
#if defined(HALLJOY_RUST_MAPPING)
    return GetProviders().valid;
#else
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
#endif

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
extern "C" unsigned halljoy_discovery_start_v1(unsigned (*)(const void*,unsigned)) noexcept;
extern "C" unsigned halljoy_discovery_stopping_v1(const void*) noexcept;
extern "C" void halljoy_discovery_wake_v1() noexcept;
extern "C" unsigned halljoy_discovery_stop_v1() noexcept;

// Calls are serialized by the Rust worker. Only the OS inventory and the
// existing hand-off to the fallback process require Windows resources.
unsigned ScanNativeDevices(const void* cancel, unsigned first) noexcept
{
    return halljoy::worker::RunWorkerEntryBarrier([=] {
        static std::vector<std::string> last;
        static bool haveInventory = false;
        if (first) { last.clear(); haveInventory = false; }
        std::unique_lock gate(g_discoveryGate, std::try_to_lock);
        if (!gate.owns_lock() || halljoy_discovery_stopping_v1(cancel)) return 0u;
        std::vector<wchar_t> paths;
        if (!halljoy::native_hid::ReadPresentInterfaces(paths)) return 0u;
        std::vector<std::string> present;
        for (const wchar_t* path = paths.data(); *path; path += wcslen(path) + 1)
            present.push_back(halljoy::native_hid::MakeInterfaceClaimToken(path));
        std::sort(present.begin(), present.end());
        if (haveInventory && present == last) return 0u;
        if (halljoy_discovery_stopping_v1(cancel)) return 0u;
        ReprobeNativeRoutes(present);
        haveInventory = true;
        last = std::move(present);
        return 0u;
    }, [](const halljoy::worker::WorkerExceptionRecord&) noexcept {
        StabilityTrace_WriteCritical(L"ERROR", L"native-registry", L"discovery.fault", L"worker=hid");
    }, [](const halljoy::worker::WorkerExceptionRecord&) noexcept {}, 1);
}

bool StartDiscovery()
{
    return halljoy_discovery_start_v1(ScanNativeDevices) != 0;
}

bool StopDiscovery()
{
    if (halljoy_discovery_stop_v1()) return true;
    StabilityTrace_WriteCritical(L"ERROR", L"native-registry", L"discovery.stop_incomplete",
        L"worker=hid resources_retained=1");
    return false;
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
    halljoy_discovery_wake_v1();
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
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision = g_lifecycle.BeginStart(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto startStart = halljoy::perf::Now();
            const bool started = d.start();
            halljoy::perf::Span("native.start", i, startStart, d.id);
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision.result = g_lifecycle.CompleteStart(
                i, CurrentOwnerToken(), decision.result.generation, started);
        }
        if (decision.result.status == halljoy::lifecycle::StartStatus::Failed ||
            decision.result.status == halljoy::lifecycle::StartStatus::Rejected)
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
#if !defined(HALLJOY_RUST_MAPPING)
                const std::lock_guard lock(g_lifecycleMutex);
#endif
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
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision = g_lifecycle.BeginStop(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto stopStart = halljoy::perf::Now();
            const auto backendResult = d.stop(decision.result.generation);
            halljoy::perf::Span("native.stop", i, stopStart, d.id);
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision.result = g_lifecycle.CompleteStop(
                i, CurrentOwnerToken(), decision.result.generation, backendResult);
        }
        if (!decision.result.Completed())
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
#if !defined(HALLJOY_RUST_MAPPING)
                const std::lock_guard lock(g_lifecycleMutex);
#endif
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
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision = g_lifecycle.BeginStop(i, CurrentOwnerToken());
        }
        if (decision.invokeBackend)
        {
            const auto stopStart = halljoy::perf::Now();
            const auto backendResult = kCatalog[i]->stop(decision.result.generation);
            halljoy::perf::Span("native.stop", i, stopStart, kCatalog[i]->id);
#if !defined(HALLJOY_RUST_MAPPING)
            const std::lock_guard lock(g_lifecycleMutex);
#endif
            decision.result = g_lifecycle.CompleteStop(
                i, CurrentOwnerToken(), decision.result.generation, backendResult);
        }
        if (!decision.result.Completed())
        {
            NativeAnalogBackendLifecycleSnapshot snapshot;
            {
#if !defined(HALLJOY_RUST_MAPPING)
                const std::lock_guard lock(g_lifecycleMutex);
#endif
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

NativeAnalogReadResult NativeAnalogBackends_ReadDepth(std::uint16_t hidUsage)
{
#if defined(HALLJOY_RUST_MAPPING)
    const auto& table = GetProviders();
    if (!table.valid) return {};
    const auto sample = halljoy_providers_read_v1(table.rows.data(), table.rows.size(), hidUsage);
    return {sample.depth, sample.owned != 0, sample.connected != 0};
#else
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
        const auto depth = d.getDepth(hidUsage);
        result.depth = std::max(result.depth, std::clamp(depth, 0.0f, 1.0f));
    }
    return result;
#endif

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
#if !defined(HALLJOY_RUST_MAPPING)
    const std::lock_guard lock(g_lifecycleMutex);
#endif
    *out = g_lifecycle.GetSnapshot(index);
    return true;
}
