#pragma once

#include <cstddef>
#include <cstdint>
#include <mutex>

#include "native_analog_backend.h"
#include "native_backend_lifecycle_registry.h"

#include "native_analog_catalog_size.h"
static constexpr std::size_t kNativeAnalogBackendMaxCount = kNativeAnalogCatalogSize;

struct NativeAnalogReadResult
{
    std::uint16_t milli = 0;
    bool owned = false;
    bool connected = false;
};

using NativeAnalogBackendLifecycleSnapshot =
    halljoy::lifecycle::BackendLifecycleRegistry<kNativeAnalogBackendMaxCount>::Snapshot;

struct NativeAnalogPhaseStartResult
{
    std::size_t considered = 0;
    std::size_t running = 0;
    std::size_t unavailable = 0;
    std::size_t requiredFailures = 0;
    std::size_t rejected = 0;

    [[nodiscard]] bool AnyRunning() const noexcept { return running != 0; }
    [[nodiscard]] bool TransactionSafe() const noexcept
    {
        return requiredFailures == 0 && rejected == 0;
    }

    // Preserve the original availability-oriented call sites. Transactional
    // startup must explicitly inspect TransactionSafe().
    operator bool() const noexcept { return AnyRunning(); }
};

// The built-in catalog is the single lifecycle/data/UI integration point for
// native protocols. New protocol modules implement NativeAnalogBackendDescriptor
// and add exactly one entry to native_analog_backends.def.
bool NativeAnalogBackends_CatalogIsValid();
bool NativeAnalogBackends_Reset();
bool NativeAnalogBackends_PrepareRouting();
void NativeAnalogBackends_ReprobeBeforeUapRestart(std::span<const std::string> presentHidPaths);
std::unique_lock<std::mutex> NativeAnalogBackends_LockDiscoveryForFallback();
void NativeAnalogBackends_RequestDiscovery();
NativeAnalogPhaseStartResult NativeAnalogBackends_StartPhase(NativeAnalogStartPhase phase);
bool NativeAnalogBackends_StopPhase(NativeAnalogStartPhase phase);
bool NativeAnalogBackends_StopAll();
void NativeAnalogBackends_NotifyDeviceChange();

bool NativeAnalogBackends_AnyProtocolDevicePresent();
bool NativeAnalogBackends_AnyConnected();
void NativeAnalogBackends_VisitObservations(halljoy::observation::Sink sink);
NativeAnalogReadResult NativeAnalogBackends_ReadMilli(std::uint16_t hidUsage);

// Reads one backend's source-preserving common V2 snapshot.  The caller picks
// the backend deliberately; this function never applies the legacy early-max
// policy across catalog entries.
bool NativeAnalogBackends_ReadSnapshotV2(
    std::size_t index, halljoy::native_analog_snapshot::OutputV1 output);

std::size_t NativeAnalogBackends_Count();
const NativeAnalogBackendDescriptor* NativeAnalogBackends_Descriptor(std::size_t index);
bool NativeAnalogBackends_GetTelemetry(std::size_t index, NativeAnalogBackendTelemetry* out);
bool NativeAnalogBackends_GetLifecycle(
    std::size_t index, NativeAnalogBackendLifecycleSnapshot* out);
