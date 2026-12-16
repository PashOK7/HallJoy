#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include "analog_depth_rust.h"
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include "hex80_backend.h"
#include "support_notice_catalog.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_hex80.h"
#include "bindings.h"
#include "settings.h"
#endif
#include "keyboard_layout.h"
#include "hex80_protocol.h"
#include "generated/layout_pipeline/identities.h"
#include "native_analog_routing.h"
#include "hid_io_operation.h"
#include "realtime_loop.h"
#include "debug_log.h"
#include "stability_trace.h"
#include "support_log.h"
#include "worker_exception_barrier.h"
#include "worker_join_policy.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cwchar>
#include <cstring>
#include <mutex>
#include <process.h>
#include <string>
#include <stdexcept>
#include <vector>

#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")

namespace
{
constexpr DWORD kIoWriteTimeoutMs = 40;
constexpr DWORD kProbeReadTimeoutMs = 120;
constexpr DWORD kPollReadTimeoutMs = 30;
constexpr DWORD kReconnectWaitMs = 1500;
constexpr DWORD kStopJoinTimeoutMs = 3000;
constexpr unsigned kMaxConsecutiveFailures = 8;

struct Candidate
{
    std::wstring path;
    HIDD_ATTRIBUTES attributes{};
    HIDP_CAPS caps{};
    std::uint16_t usagePage = 0;
    std::uint16_t usage = 0;
    const hex80::Model* model = nullptr;
};

// Reason codes recorded in ordinary support reports.
enum class ProofStage : unsigned
{
    Ok = 0, Open = 1, TravelInfo = 2, TravelBuffer = 3, Collection = 4,
    ReportSize = 5, ForeignClaim = 6, Cancelled = 7, Identity = 8
};

ProofStage CheckCandidate(const Candidate& candidate, bool foreignClaim) noexcept
{
    if (candidate.attributes.VendorID != hex80::kVendorId || !candidate.model ||
        candidate.model != hex80::FindModel(candidate.attributes.ProductID))
        return ProofStage::Identity;
    if (foreignClaim) return ProofStage::ForeignClaim;
    if (candidate.usagePage != hex80::kUsagePage || candidate.usage != hex80::kUsage)
        return ProofStage::Collection;
    if (candidate.caps.InputReportByteLength < hex80::kMinPayloadBytes + 1u ||
        candidate.caps.OutputReportByteLength < hex80::kMinPayloadBytes + 1u)
        return ProofStage::ReportSize;
    return ProofStage::Ok;
}

void LogProbe(const Candidate& candidate, ProofStage stage)
{
    SupportLog_Event("hex80.probe", candidate.attributes.ProductID,
        SupportLog_Data(static_cast<unsigned>(stage)));
    if (stage == ProofStage::Collection || stage == ProofStage::ReportSize)
        SupportLog_Event(stage == ProofStage::Collection ? "hex80.collection" : "hex80.report_size",
            stage == ProofStage::Collection ? candidate.usagePage : candidate.caps.InputReportByteLength,
            SupportLog_Data(stage == ProofStage::Collection ? candidate.usage : candidate.caps.OutputReportByteLength));
}

struct ScopedHandle
{
    HANDLE value = INVALID_HANDLE_VALUE;
    ScopedHandle() = default;
    explicit ScopedHandle(HANDLE handle) : value(handle) {}
    ~ScopedHandle() { if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    ScopedHandle(const ScopedHandle&) = delete;
    ScopedHandle& operator=(const ScopedHandle&) = delete;
    ScopedHandle(ScopedHandle&& other) noexcept : value(other.value) { other.value = INVALID_HANDLE_VALUE; }
    ScopedHandle& operator=(ScopedHandle&& other) noexcept
    {
        if (this != &other)
        {
            if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value);
            value = other.value;
            other.value = INVALID_HANDLE_VALUE;
        }
        return *this;
    }
    explicit operator bool() const { return value && value != INVALID_HANDLE_VALUE; }
};

std::atomic<bool> g_routingPrepared{ false };
std::mutex g_routingMutex;
std::vector<std::uint16_t> g_routedProductIds;

std::atomic<bool> g_running{ false };
std::atomic<bool> g_stop{ false };
std::atomic<bool> g_present{ false };
std::atomic<bool> g_connected{ false };
HANDLE g_threadHandle = nullptr;
HANDLE g_wakeEvent = nullptr;
std::atomic<halljoy::worker::WorkerExceptionKind> g_workerFaultKind{
    halljoy::worker::WorkerExceptionKind::None };
halljoy::worker::WorkerExceptionRecord g_workerFaultRecord{};
std::mutex g_serviceMutex;
std::mutex g_signalMutex;
std::mutex g_activeSessionMutex;
HANDLE g_activeSessionHandle = INVALID_HANDLE_VALUE;

halljoy::observation::Source g_observation;
std::array<std::atomic<float>, hex80::kHidCount> g_depth{};
std::array<std::atomic<std::uint64_t>, hex80::kHidCount> g_sampleMs{};
std::array<std::atomic<std::uint16_t>, hex80::kHidCount> g_travel{};
std::array<std::atomic<std::uint8_t>, hex80::kHidCount> g_observed{};
std::atomic<std::uint32_t> g_observedCount{ 0 };

std::atomic<std::uint16_t> g_detectedPid{ 0 };
std::atomic<std::uint16_t> g_activePid{ 0 };
std::atomic<std::uint16_t> g_activeVersion{ 0 };
std::atomic<std::uint16_t> g_travelMax{ 0 };
// Model of the connected session (matrix, scale, HID ownership, layout).
std::atomic<const hex80::Model*> g_activeModel{ nullptr };
std::atomic<std::uint32_t> g_inputReportBytes{ 0 };
std::atomic<std::uint32_t> g_outputReportBytes{ 0 };
std::atomic<ULONGLONG> g_lastPacketMs{ 0 };
std::atomic<std::uint64_t> g_pollAttempts{ 0 };
std::atomic<std::uint64_t> g_pollSuccess{ 0 };
std::atomic<std::uint64_t> g_pollFail{ 0 };
std::atomic<std::uint64_t> g_matrixCycles{ 0 };
std::atomic<std::uint64_t> g_lastChunkUs{ 0 };
std::atomic<std::uint32_t> g_avgChunkIntervalUs{ 0 };
std::atomic<std::uint32_t> g_avgTransactionUs{ 0 };
std::atomic<std::uint32_t> g_maxTransactionUs{ 0 };
std::atomic<std::uint64_t> g_lastMatrixUs{ 0 };
std::atomic<std::uint32_t> g_avgMatrixIntervalUs{ 0 };
std::atomic<std::uint32_t> g_maxMatrixIntervalUs{ 0 };

bool InjectStopTimeout() noexcept
{
#if defined(HALLJOY_ANALOG_SIMULATOR)
    const wchar_t* commandLine = GetCommandLineW();
    return commandLine &&
        wcsstr(commandLine, L"--halljoy-test-hex80-stop-timeout");
#else
    return false;
#endif
}

class ScopedActiveSessionHandle
{
public:
    explicit ScopedActiveSessionHandle(HANDLE handle) noexcept : handle_(handle)
    {
        std::lock_guard<std::mutex> lock(g_activeSessionMutex);
        g_activeSessionHandle = handle_;
    }

    ~ScopedActiveSessionHandle() noexcept
    {
        std::lock_guard<std::mutex> lock(g_activeSessionMutex);
        if (g_activeSessionHandle == handle_)
            g_activeSessionHandle = INVALID_HANDLE_VALUE;
    }

    ScopedActiveSessionHandle(const ScopedActiveSessionHandle&) = delete;
    ScopedActiveSessionHandle& operator=(const ScopedActiveSessionHandle&) = delete;

private:
    HANDLE handle_ = INVALID_HANDLE_VALUE;
};

void CancelActiveSessionIo()
{
    std::lock_guard<std::mutex> lock(g_activeSessionMutex);
    if (g_activeSessionHandle && g_activeSessionHandle != INVALID_HANDLE_VALUE)
        (void)CancelIoEx(g_activeSessionHandle, nullptr);
}

bool ActiveSessionHandleIsRegistered()
{
    std::lock_guard<std::mutex> lock(g_activeSessionMutex);
    return g_activeSessionHandle && g_activeSessionHandle != INVALID_HANDLE_VALUE;
}

using OwnedHids = std::array<std::uint8_t, hex80::kHidCount>;
constexpr OwnedHids BuildOwnedHids(const hex80::Model& model)
{
    OwnedHids owned{};
    for (std::size_t slot = 0; slot < model.slots; ++slot)
    {
        const auto hid = model.slotToHid[slot];
        if (hid != 0 && hid < owned.size()) owned[hid] = 1u;
    }
    return owned;
}
constexpr OwnedHids BuildOwnedAny()
{
    OwnedHids any{};
    for (const auto* model : hex80::kModels)
    {
        const auto owned = BuildOwnedHids(*model);
        for (std::size_t hid = 0; hid < any.size(); ++hid) any[hid] |= owned[hid];
    }
    return any;
}
// One owned-HID table per model, in hex80::kModels order.
constexpr auto kOwnedByModel = [] {
    std::array<OwnedHids, hex80::kModels.size()> tables{};
    for (std::size_t i = 0; i < hex80::kModels.size(); ++i) tables[i] = BuildOwnedHids(*hex80::kModels[i]);
    return tables;
}();
constexpr auto kOwnedHids = BuildOwnedAny(); // cleanup covers every model
const OwnedHids* OwnedFor(const hex80::Model* model)
{
    for (std::size_t i = 0; i < hex80::kModels.size(); ++i)
        if (model == hex80::kModels[i]) return &kOwnedByModel[i];
    return nullptr;
}

std::uint64_t NowUs()
{
    static const std::uint64_t frequency = [] {
        LARGE_INTEGER value{};
        QueryPerformanceFrequency(&value);
        return static_cast<std::uint64_t>(value.QuadPart > 0 ? value.QuadPart : 1);
    }();
    LARGE_INTEGER now{};
    QueryPerformanceCounter(&now);
    return (static_cast<std::uint64_t>(now.QuadPart) * 1000000ull) / frequency;
}

LONGLONG NowQpc()
{
    LARGE_INTEGER now{};
    QueryPerformanceCounter(&now);
    return now.QuadPart;
}

void AtomicMax(std::atomic<std::uint32_t>& target, std::uint32_t value)
{
    std::uint32_t current = target.load(std::memory_order_relaxed);
    while (current < value &&
        !target.compare_exchange_weak(current, value, std::memory_order_relaxed)) {}
}

void UpdateSmoothed(std::atomic<std::uint32_t>& target, std::uint32_t value)
{
    std::uint32_t current = target.load(std::memory_order_relaxed);
    for (;;)
    {
        std::uint32_t next = current == 0 ? value :
            (value > current
                ? current + (value - current + 3u) / 4u
                : current - (current - value + 3u) / 4u);
        if (target.compare_exchange_weak(current, next, std::memory_order_relaxed))
            break;
    }
}

void RecordChunkTiming(std::uint64_t transactionUs)
{
    const auto tx = static_cast<std::uint32_t>(std::min<std::uint64_t>(transactionUs, 0xffffffffull));
    UpdateSmoothed(g_avgTransactionUs, tx);
    AtomicMax(g_maxTransactionUs, tx);

    const std::uint64_t now = NowUs();
    const std::uint64_t previous = g_lastChunkUs.exchange(now, std::memory_order_relaxed);
    if (previous != 0 && now > previous)
    {
        const auto interval = static_cast<std::uint32_t>(std::min<std::uint64_t>(now - previous, 0xffffffffull));
        UpdateSmoothed(g_avgChunkIntervalUs, interval);
    }
}

void RecordMatrixCycle()
{
    const std::uint64_t now = NowUs();
    const std::uint64_t previous = g_lastMatrixUs.exchange(now, std::memory_order_relaxed);
    if (previous != 0 && now > previous)
    {
        const auto interval = static_cast<std::uint32_t>(std::min<std::uint64_t>(now - previous, 0xffffffffull));
        UpdateSmoothed(g_avgMatrixIntervalUs, interval);
        AtomicMax(g_maxMatrixIntervalUs, interval);
    }
    g_matrixCycles.fetch_add(1, std::memory_order_relaxed);
}

std::vector<Candidate> EnumerateCandidates(bool routedOnly)
{
    GUID hidGuid{};
    HidD_GetHidGuid(&hidGuid);
    HDEVINFO info = SetupDiGetClassDevsW(
        &hidGuid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (info == INVALID_HANDLE_VALUE) return {};

    std::vector<Candidate> candidates;
    for (DWORD index = 0;; ++index)
    {
        SP_DEVICE_INTERFACE_DATA iface{};
        iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(info, nullptr, &hidGuid, index, &iface))
        {
            if (GetLastError() == ERROR_NO_MORE_ITEMS) break;
            continue;
        }

        DWORD detailBytes = 0;
        SetupDiGetDeviceInterfaceDetailW(info, &iface, nullptr, 0, &detailBytes, nullptr);
        if (detailBytes < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)) continue;
        std::vector<std::uint8_t> storage(detailBytes, 0);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(storage.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(info, &iface, detail, detailBytes, nullptr, nullptr))
            continue;

        const bool routedToHex80 = NativeAnalogRouting_IsClaimedBy(
            detail->DevicePath, NativeAnalogProtocol::Hex80);
        const bool foreignClaim = !routedToHex80 && NativeAnalogRouting_IsClaimed(detail->DevicePath);
        if (routedOnly && !routedToHex80)
            continue;

        ScopedHandle metadata(CreateFileW(
            detail->DevicePath, 0, FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr));
        if (!metadata) continue;

        Candidate candidate{};
        candidate.path = detail->DevicePath;
        candidate.attributes.Size = sizeof(candidate.attributes);
        if (!HidD_GetAttributes(metadata.value, &candidate.attributes) ||
            candidate.attributes.VendorID != hex80::kVendorId)
            continue;
        candidate.model = hex80::FindModel(candidate.attributes.ProductID);
        if (!candidate.model)
            continue;

        PHIDP_PREPARSED_DATA preparsed = nullptr;
        if (!HidD_GetPreparsedData(metadata.value, &preparsed)) continue;
        const NTSTATUS capsStatus = HidP_GetCaps(preparsed, &candidate.caps);
        HidD_FreePreparsedData(preparsed);
        if (capsStatus != HIDP_STATUS_SUCCESS) continue;

        candidate.usagePage = candidate.caps.UsagePage;
        candidate.usage = candidate.caps.Usage;
        const auto stage = CheckCandidate(candidate, foreignClaim);
        if (stage == ProofStage::Ok)
            candidates.push_back(std::move(candidate));
        else if (!routedOnly && candidate.model->fallbackTravelMax)
            LogProbe(candidate, stage);
    }
    SetupDiDestroyDeviceInfoList(info);
    return candidates;
}

bool RunTimedIo(HANDLE handle, bool write, void* buffer, DWORD bytes,
    DWORD timeoutMs, DWORD* outTransferred, DWORD* outError)
{
    if (outTransferred) *outTransferred = 0;
    if (outError) *outError = ERROR_SUCCESS;
    HidIoOperation operation(handle);
    if (!operation.IsValid())
    {
        if (outError) *outError = ERROR_NOT_ENOUGH_MEMORY;
        return false;
    }

    DWORD error = ERROR_SUCCESS;
    const auto started = write
        ? operation.StartWrite(buffer, bytes, &error)
        : operation.StartRead(buffer, bytes, &error);
    if (started == HidIoOperation::StartResult::Failed)
    {
        if (outError) *outError = error;
        return false;
    }

    if (started == HidIoOperation::StartResult::Pending)
    {
        const DWORD wait = operation.Wait(timeoutMs);
        if (wait != WAIT_OBJECT_0)
        {
            DWORD transferred = 0;
            DWORD finalError = ERROR_SUCCESS;
            operation.CancelAndDrain(&transferred, &finalError);
            if (outTransferred) *outTransferred = transferred;
            if (outError) *outError = wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : finalError;
            return false;
        }
    }

    DWORD transferred = 0;
    const bool ok = operation.Finish(&transferred, &error, false);
    if (outTransferred) *outTransferred = transferred;
    if (outError) *outError = error;
    return ok;
}

class Session
{
public:
    // Only the worker's session follows the worker stop flag. Routing probes
    // run between generations, while the flag from the previous Pause is
    // still set; they must not treat it as a cancelled request.
    Session(const Candidate& candidate, const std::atomic<bool>* cancel)
        : candidate_(candidate),
          cancel_(cancel),
          writeBuffer_(candidate.caps.OutputReportByteLength, 0),
          readBuffer_(candidate.caps.InputReportByteLength, 0)
    {
    }

    bool Open()
    {
        handle_ = ScopedHandle(CreateFileW(
            candidate_.path.c_str(), GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
        if (!handle_) return false;
        if (!HidD_SetNumInputBuffers(handle_.value, 128))
            DebugLog_Write(L"[backend.hex80] input-buffer tuning unavailable err=%lu", GetLastError());
        return true;
    }

    bool SendOnly(const std::array<std::uint8_t, hex80::kPayloadBytes>& payload)
    {
        if (!hex80::EncodeOutputReport(payload, writeBuffer_.data(), writeBuffer_.size())) return false;
        DWORD sent = 0, error = ERROR_SUCCESS;
        return RunTimedIo(handle_.value, true, writeBuffer_.data(),
            static_cast<DWORD>(writeBuffer_.size()), kIoWriteTimeoutMs, &sent, &error) &&
            sent == writeBuffer_.size();
    }

    bool Request(const std::array<std::uint8_t, hex80::kPayloadBytes>& payload,
        std::uint8_t expectedOperation, std::uint8_t expectedSubcommand,
        DWORD timeoutMs, const std::uint8_t** outData, std::size_t* outBytes)
    {
        if (outData) *outData = nullptr;
        if (outBytes) *outBytes = 0;
        if (!SendOnly(payload)) return false;

        const ULONGLONG deadline = GetTickCount64() + timeoutMs;
        while (true)
        {
            if (cancel_ && cancel_->load(std::memory_order_acquire)) return false;
            const ULONGLONG now = GetTickCount64();
            if (now >= deadline) break;
            std::fill(readBuffer_.begin(), readBuffer_.end(), std::uint8_t{ 0 });
            const DWORD remaining = static_cast<DWORD>(std::max<ULONGLONG>(1, deadline - now));
            DWORD got = 0, error = ERROR_SUCCESS;
            if (!RunTimedIo(handle_.value, false, readBuffer_.data(),
                static_cast<DWORD>(readBuffer_.size()), remaining, &got, &error))
            {
                if (error == WAIT_TIMEOUT || error == ERROR_OPERATION_ABORTED)
                    continue;
                return false;
            }
            if (got == 0) continue;
            if (!hex80::FindPayload(readBuffer_.data(), got,
                expectedOperation, expectedSubcommand, nullptr))
                continue;
            if (!hex80::MatchesRequest(payload, readBuffer_.data(), got)) continue;
            if (outData) *outData = readBuffer_.data();
            if (outBytes) *outBytes = got;
            return true;
        }
        return false;
    }

    std::size_t ReceiveTravel(DWORD waitMs, std::uint8_t* buffer)
    {
        DWORD got = 0, error = ERROR_SUCCESS;
        if (!RunTimedIo(handle_.value, false, readBuffer_.data(),
            static_cast<DWORD>(readBuffer_.size()), waitMs, &got, &error))
            return 0;
        std::size_t length = 0;
        const auto* payload = hex80::FindPayload(readBuffer_.data(), got,
            hex80::kGetValue, hex80::kTravelBuffer, &length);
        if (!payload || length > 4096) return 0;
        std::copy_n(payload, length, buffer);
        return length;
    }

    bool Cancelled() const { return cancel_ && cancel_->load(std::memory_order_acquire); }
    HANDLE Handle() const { return handle_.value; }

private:
    Candidate candidate_{};
    const std::atomic<bool>* cancel_ = nullptr;
    ScopedHandle handle_{};
    std::vector<std::uint8_t> writeBuffer_;
    std::vector<std::uint8_t> readBuffer_;
};

// A matching live matrix reply is required even if scale metadata needs a default.
ProofStage ProveProtocol(auto& session, const Candidate& candidate, std::uint16_t& travelMax)
{
    if (session.Cancelled()) return ProofStage::Cancelled;
    const auto& model = *candidate.model;
    const std::uint8_t* data = nullptr;
    std::size_t bytes = 0;
    travelMax = model.fixedTravelMax;
    if (!travelMax &&
        (!session.Request(hex80::BuildTravelInfoPayload(), hex80::kGetValue,
            hex80::kTravelInfo, kProbeReadTimeoutMs, &data, &bytes) ||
         !hex80::DecodeTravelInfo(data, bytes, travelMax)))
    {
        if (session.Cancelled()) return ProofStage::Cancelled;
        travelMax = model.fallbackTravelMax;
        if (!travelMax) return ProofStage::TravelInfo;
        SupportLog_Event("hex80.scale_fallback", candidate.attributes.ProductID, SupportLog_Data(travelMax));
    }
    if (session.Cancelled()) return ProofStage::Cancelled;

    std::array<hex80::TravelEntry, hex80::kChunkSize> entries{};
    std::size_t count = 0;
    if (!session.Request(hex80::BuildTravelBufferPayload(0, 4), hex80::kGetValue,
        hex80::kTravelBuffer, kProbeReadTimeoutMs, &data, &bytes) ||
        !hex80::DecodeTravelChunk(model, data, bytes, 0, 4, travelMax, entries, count) ||
        count != 4)
        return session.Cancelled() ? ProofStage::Cancelled : ProofStage::TravelBuffer;
    return session.Cancelled() ? ProofStage::Cancelled : ProofStage::Ok;
}

bool ProveAndClaim(const Candidate& candidate, auto& session)
{
    const bool foreign = NativeAnalogRouting_IsClaimed(candidate.path.c_str()) &&
        !NativeAnalogRouting_IsClaimedBy(candidate.path.c_str(), NativeAnalogProtocol::Hex80);
    auto stage = CheckCandidate(candidate, foreign);
    std::uint16_t travelMax = 0;
    if (stage == ProofStage::Ok)
        stage = !session.Open() ? ProofStage::Open : ProveProtocol(session, candidate, travelMax);
    if (stage == ProofStage::Ok &&
        !NativeAnalogRouting_Claim(candidate.attributes.VendorID, candidate.attributes.ProductID,
            candidate.path.c_str(), NativeAnalogProtocol::Hex80))
        stage = ProofStage::ForeignClaim;
    LogProbe(candidate, stage);
    return stage == ProofStage::Ok;
}

void ResetTelemetry()
{
    g_activePid.store(0, std::memory_order_relaxed);
    g_activeVersion.store(0, std::memory_order_relaxed);
    g_travelMax.store(0, std::memory_order_relaxed);
    g_inputReportBytes.store(0, std::memory_order_relaxed);
    g_outputReportBytes.store(0, std::memory_order_relaxed);
    g_lastPacketMs.store(0, std::memory_order_relaxed);
    g_pollAttempts.store(0, std::memory_order_relaxed);
    g_pollSuccess.store(0, std::memory_order_relaxed);
    g_pollFail.store(0, std::memory_order_relaxed);
    g_matrixCycles.store(0, std::memory_order_relaxed);
    g_lastChunkUs.store(0, std::memory_order_relaxed);
    g_avgChunkIntervalUs.store(0, std::memory_order_relaxed);
    g_avgTransactionUs.store(0, std::memory_order_relaxed);
    g_maxTransactionUs.store(0, std::memory_order_relaxed);
    g_lastMatrixUs.store(0, std::memory_order_relaxed);
    g_avgMatrixIntervalUs.store(0, std::memory_order_relaxed);
    g_maxMatrixIntervalUs.store(0, std::memory_order_relaxed);
    g_observedCount.store(0, std::memory_order_relaxed);
    for (auto& value : g_observed) value.store(0, std::memory_order_relaxed);
}

void ClearPublishedValues() noexcept
{
    g_observation.Clear();
    bool changed = false;
    for (std::size_t hid = 1; hid < g_depth.size(); ++hid)
    {
        if (!kOwnedHids[hid]) continue;
        if (g_depth[hid].exchange(0, std::memory_order_relaxed) != 0)
            changed = true;
        g_travel[hid].store(0, std::memory_order_relaxed);
        g_sampleMs[hid].store(0, std::memory_order_release);
    }
    if (changed) RealtimeLoop_NotifyInputChanged();
}

bool PollSession(const Candidate& candidate, auto& session)
{
    // Prove the reopened collection before starting a new matrix sweep.
    const auto& model = *candidate.model;
    const std::uint8_t* data = nullptr;
    std::size_t bytes = 0;
    std::uint16_t travelMax = 0;
    const auto stage = ProveProtocol(session, candidate, travelMax);
    if (stage != ProofStage::Ok)
    {
        LogProbe(candidate, stage);
        return false;
    }

    // The Hex80 reference protocol defines 03 96 19 as an idempotent recovery
    // from calibration mode. It is sent only after the currently opened path has
    // passed both GET-only protocol proofs above, and never to other models:
    // MAD68 HE V2 has a different SET table.
    if (model.calibrationFinish && !session.SendOnly(hex80::BuildCalibrationFinishPayload()))
        return false;

    g_activePid.store(candidate.attributes.ProductID, std::memory_order_relaxed);
    g_activeVersion.store(candidate.attributes.VersionNumber, std::memory_order_relaxed);
    g_travelMax.store(travelMax, std::memory_order_relaxed);
    g_activeModel.store(&model, std::memory_order_release);
    g_inputReportBytes.store(candidate.caps.InputReportByteLength, std::memory_order_relaxed);
    g_outputReportBytes.store(candidate.caps.OutputReportByteLength, std::memory_order_relaxed);
    g_connected.store(true, std::memory_order_release);
    SupportLog_Event("hex80.session_ready", candidate.attributes.ProductID,
        SupportLog_Data(travelMax));
    DebugLog_Write(L"[backend.hex80] connected vid=%04X pid=%04X version=%04X travel_max=%u slots=%u mapped=%u in=%u out=%u",
        (unsigned)candidate.attributes.VendorID,
        (unsigned)candidate.attributes.ProductID,
        (unsigned)candidate.attributes.VersionNumber,
        (unsigned)travelMax,
        (unsigned)model.slots,
        (unsigned)hex80::MappedKeyCount(model),
        (unsigned)candidate.caps.InputReportByteLength,
        (unsigned)candidate.caps.OutputReportByteLength);

    std::uint8_t consecutiveFailures = 0;
    unsigned previousActive = 0;
    bool reportedChord = false;
    bool reportedRelease = false;
    bool firstSample = true;
    const auto publish = [&](const auto& entries, std::size_t count, std::uint64_t transactionUs) {
        if (firstSample && model.fallbackTravelMax)
        {
            SupportLog_Event("hex80.first_sample", candidate.attributes.ProductID, SupportLog_Data(count));
            firstSample = false;
        }
        g_pollSuccess.fetch_add(1, std::memory_order_relaxed);
        RecordChunkTiming(transactionUs);
        g_lastPacketMs.store(GetTickCount64(), std::memory_order_relaxed);
        const LONGLONG receivedQpc = NowQpc();
        bool changed = false;
        for (std::size_t index = 0; index < count; ++index)
        {
            const auto& entry = entries[index];
            if (entry.hid == 0 || entry.hid >= hex80::kHidCount) continue;
            g_travel[entry.hid].store(entry.travel, std::memory_order_relaxed);
            const auto depth = calibrated_depth(entry.travel, model.rawDeadzone, travelMax);
            const auto previous = g_depth[entry.hid].exchange(depth, std::memory_order_relaxed);
            g_observation.PublishDepth(entry.hid,entry.hid,depth,previous);
            g_sampleMs[entry.hid].store(GetTickCount64(), std::memory_order_release);
            if (previous != depth) changed = true;
            if (g_observed[entry.hid].exchange(1, std::memory_order_relaxed) == 0)
                g_observedCount.fetch_add(1, std::memory_order_relaxed);
        }
        if (changed)
            RealtimeLoop_NotifyInputChangedAt(receivedQpc);
    };
    const auto finishSweep = [&] {
        RecordMatrixCycle();
        if (model.fallbackTravelMax && (!reportedChord || !reportedRelease))
        {
            unsigned active = 0;
            for (std::size_t slot = 0; slot < model.slots; ++slot)
                if (const auto hid = model.slotToHid[slot]; hid && g_depth[hid].load(std::memory_order_relaxed) > 0.0f)
                    ++active;
            if (!reportedChord && active > 1)
            {
                SupportLog_Event("hex80.multikey", candidate.attributes.ProductID, SupportLog_Data(active));
                reportedChord = true;
            }
            if (!reportedRelease && previousActive && !active)
            {
                SupportLog_Event("hex80.release", candidate.attributes.ProductID, SupportLog_Data(previousActive));
                reportedRelease = true;
            }
            previousActive = active;
        }
    };
#if defined(HALLJOY_RUST_MAPPING)
    if (candidate.attributes.VendorID == 0x373b && candidate.attributes.ProductID == 0x1330 &&
        model.slots == 80)
    {
        struct Context {
            decltype(session) transport;
            const hex80::Model& model;
            decltype(publish)& accept;
            decltype(finishSweep)& finish;
        } context{ session, model, publish, finishSweep };
        HallJoyRs6Host host{
            &context, NowUs,
            [](void* ctx) { return static_cast<Context*>(ctx)->transport.Cancelled(); },
            [](void* ctx, std::uint8_t* classes) {
                const auto* hids = static_cast<Context*>(ctx)->model.slotToHid;
                std::fill_n(classes, 80, std::uint8_t{0});
                if (!Settings_GetVirtualGamepadsEnabled()) return;
#ifndef HALLJOY_DISABLE_MIDI
                if (halljoy::midi::Get()->enabled) return;
#endif
                const int pads = std::clamp(Settings_GetVirtualGamepadCount(), 1, BINDINGS_MAX_GAMEPADS);
                std::array<std::uint8_t, hex80::kHidCount> priority{};
                std::array<std::uint64_t, (hex80::kHidCount + 63) / 64> buttons{};
                const auto mark = [&](const AxisKeys& keys) {
                    for (auto hid : keys)
                        if (hid && hid < priority.size()) priority[hid] = 2;
                };
                for (int pad = 0; pad < pads; ++pad)
                {
                    for (int a = 0; a < 4; ++a)
                    {
                        const auto axis = Bindings_GetAxisForPad(pad, static_cast<Axis>(a));
                        mark(axis.minusHids);
                        mark(axis.plusHids);
                    }
                    for (int t = 0; t < 2; ++t)
                        mark(Bindings_GetTriggerKeysForPad(pad, static_cast<Trigger>(t)));
                    for (int b = 0; b < 15; ++b)
                        for (int chunk = 0; chunk < static_cast<int>(buttons.size()); ++chunk)
                            buttons[chunk] |= Bindings_GetButtonMaskChunkForPad(pad, static_cast<GameButton>(b), chunk);
                }
                for (unsigned i = 0; i < 80; ++i)
                {
                    const auto hid = hids[i];
                    if (!hid || hid >= priority.size()) continue;
                    classes[i] = priority[hid];
                    if (!classes[i] && (buttons[hid / 64] & (std::uint64_t{1} << (hid % 64))))
                        classes[i] = 1;
                }
            },
            [](void* ctx, std::uint8_t offset) {
                g_pollAttempts.fetch_add(1, std::memory_order_relaxed);
                return static_cast<Context*>(ctx)->transport.SendOnly(hex80::BuildTravelBufferPayload(offset, 4));
            },
            [](void* ctx, std::uint32_t ms, std::uint8_t* buffer) {
                return static_cast<Context*>(ctx)->transport.ReceiveTravel(ms, buffer);
            },
            [](void* ctx, std::uint8_t offset, const HallJoyHexReading* data, std::uint32_t elapsed, bool sweep) {
                auto& state = *static_cast<Context*>(ctx);
                std::array<hex80::TravelEntry, 4> entries{};
                for (unsigned i = 0; i < 4; ++i)
                {
                    entries[i].hid = state.model.slotToHid[offset + i];
                    entries[i].travel = data[i].travel;
                }
                state.accept(entries, entries.size(), elapsed);
                if (sweep) state.finish();
            },
            [](std::uint32_t code, std::uint32_t value) {
                static constexpr const char* names[] = {
                    "", "rs6.serial_us", "rs6.paired_us", "rs6.window",
                    "rs6.failure_window", "rs6.repeats", "rs6.period_us", "rs6.max_gap_us"
                };
                if (code == 4) g_pollFail.fetch_add(1, std::memory_order_relaxed);
                if (code && code < std::size(names))
                    SupportLog_Event(names[code], value, SupportLog_Data(0x1330));
            }
        };
        if (halljoy_rs6_poll_v1(&host, travelMax, model.rawDeadzone)) return true;
        SupportLog_Event("hex80.session_lost", candidate.attributes.ProductID,
            SupportLog_Data(g_pollSuccess.load(std::memory_order_relaxed)));
        return false;
    }
#endif
    auto poll = [&](std::uint16_t offset, std::uint8_t size, std::uint32_t timeout) -> std::int32_t {
        if (session.Cancelled()) return -1;
        g_pollAttempts.fetch_add(1, std::memory_order_relaxed);
        const std::uint64_t startedUs = NowUs();
        const bool received = session.Request(
            hex80::BuildTravelBufferPayload(offset, size),
            hex80::kGetValue, hex80::kTravelBuffer,
            timeout, &data, &bytes);
        const std::uint64_t finishedUs = NowUs();
        if (session.Cancelled()) return -1;

        std::array<hex80::TravelEntry, hex80::kChunkSize> entries{};
        std::size_t count = 0;
        const bool valid = received && hex80::DecodeTravelChunk(
            model, data, bytes, offset, size, travelMax, entries, count);
        if (!valid)
        {
            g_pollFail.fetch_add(1, std::memory_order_relaxed);
            return 0;
        }
        publish(entries, count, finishedUs >= startedUs ? finishedUs - startedUs : 0);
        return 1;
    };
    while (!session.Cancelled())
    {
#if defined(HALLJOY_RUST_MAPPING)
        static_assert(hex80::kChunkSize == 4 && kPollReadTimeoutMs == 30 && kMaxConsecutiveFailures == 8);
        const auto result = halljoy_hex_sweep_v1(model.slots, &consecutiveFailures, &poll,
            [](void* ctx, std::uint16_t offset, std::uint8_t size, std::uint32_t timeout) {
                return (*static_cast<decltype(poll)*>(ctx))(offset, size, timeout);
            });
        if (result == HallJoyHexSweep::Cancelled) return true;
        const bool completeCycle = result == HallJoyHexSweep::Complete;
        const bool lost = result == HallJoyHexSweep::Lost;
#else
        bool completeCycle = true;
        for (std::size_t offset = 0; offset < model.slots; offset += hex80::kChunkSize)
        {
            const auto size = std::min<std::size_t>(hex80::kChunkSize, model.slots - offset);
            const auto result = poll(static_cast<std::uint16_t>(offset),
                static_cast<std::uint8_t>(size), kPollReadTimeoutMs);
            if (result < 0) return true;
            if (result) consecutiveFailures = 0;
            else {
                completeCycle = false;
                if (++consecutiveFailures >= kMaxConsecutiveFailures) break;
            }
        }
        const bool lost = consecutiveFailures >= kMaxConsecutiveFailures;
#endif
        if (lost)
        {
            SupportLog_Event("hex80.session_lost", candidate.attributes.ProductID,
                SupportLog_Data(g_pollSuccess.load(std::memory_order_relaxed)));
            return false;
        }
        if (completeCycle) finishSweep();
        SwitchToThread();
    }
    return true;
}

void EndSession(const Candidate& candidate)
{
    g_connected.store(false, std::memory_order_release);
    g_activeModel.store(nullptr, std::memory_order_release);
    g_activePid.store(0, std::memory_order_relaxed);
    g_activeVersion.store(0, std::memory_order_relaxed);
    ClearPublishedValues();
    if (candidate.model->fallbackTravelMax)
        SupportLog_Event("hex80.cleanup", candidate.attributes.ProductID);
}

bool RunSession(const Candidate& candidate)
{
    Session session(candidate, &g_stop);
    if (!session.Open())
    {
        LogProbe(candidate, ProofStage::Open);
        return false;
    }
    ScopedActiveSessionHandle activeSession(session.Handle());
    const bool result = PollSession(candidate, session);
    EndSession(candidate);
    return result;
}

std::uint32_t Hex80WorkerBody()
{
    const HANDLE wakeEvent = g_wakeEvent;
    if (!wakeEvent)
        throw std::runtime_error("Hex80 worker started without wake event");
#if defined(HALLJOY_ANALOG_SIMULATOR)
    if (InjectStopTimeout())
    {
        StabilityTrace_Write(L"INFO", L"hex80", L"test.start", L"simulator_only=1");
        while (!g_stop.load(std::memory_order_acquire))
            WaitForSingleObject(wakeEvent, 100);
        StabilityTrace_Write(L"WARN", L"hex80", L"test.stop_timeout.injected",
            L"simulator_only=1");
        WaitForSingleObject(GetCurrentProcess(), INFINITE);
    }
#endif

    while (!g_stop.load(std::memory_order_acquire))
    {
        const auto candidates = EnumerateCandidates(true);
        g_present.store(!candidates.empty(), std::memory_order_release);
        g_detectedPid.store(candidates.empty() ? 0 : candidates.front().attributes.ProductID,
            std::memory_order_relaxed);
        if (candidates.empty())
        {
            g_connected.store(false, std::memory_order_release);
            g_detectedPid.store(0, std::memory_order_relaxed);
            ClearPublishedValues();
            WaitForSingleObject(wakeEvent, kReconnectWaitMs);
            ResetEvent(wakeEvent);
            continue;
        }

        bool opened = false;
        for (const auto& candidate : candidates)
        {
            if (RunSession(candidate))
            {
                opened = true;
                break;
            }
        }
        (void)opened;
        g_connected.store(false, std::memory_order_release);
        g_activeModel.store(nullptr, std::memory_order_release);
        g_activePid.store(0, std::memory_order_relaxed);
        g_activeVersion.store(0, std::memory_order_relaxed);
        ClearPublishedValues();
        if (!g_stop.load(std::memory_order_acquire))
        {
            WaitForSingleObject(wakeEvent, 250);
            ResetEvent(wakeEvent);
        }
    }

    g_connected.store(false, std::memory_order_release);
    g_present.store(false, std::memory_order_release);
    g_detectedPid.store(0, std::memory_order_relaxed);
    ClearPublishedValues();
    g_running.store(false, std::memory_order_release);
    return 0u;
}

void Hex80WorkerOnFault(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_workerFaultRecord = record;
    g_workerFaultKind.store(record.kind, std::memory_order_release);
    g_stop.store(true, std::memory_order_release);
    g_connected.store(false, std::memory_order_release);
    g_present.store(false, std::memory_order_release);
    g_detectedPid.store(0, std::memory_order_relaxed);
    g_activePid.store(0, std::memory_order_relaxed);
    g_activeVersion.store(0, std::memory_order_relaxed);
    ClearPublishedValues();
    StabilityTrace_WriteCritical(L"ERROR", L"hex80", L"worker.fault",
        L"kind=%u neutralized=1", static_cast<unsigned>(record.kind));
    OutputDebugStringA("[HallJoy] Hex80 native worker exception: ");
    OutputDebugStringA(record.message[0] ? record.message : "unknown");
    OutputDebugStringA("\n");
}

void Hex80WorkerOnCompletion(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_running.store(false, std::memory_order_release);
    StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
        L"hex80", L"worker.exit", L"fault_kind=%u", static_cast<unsigned>(record.kind));
}

unsigned __stdcall Hex80WorkerEntry(void*) noexcept
{
    StabilityTrace_Write(L"INFO", L"hex80", L"worker.start");
    return static_cast<unsigned>(halljoy::worker::RunWorkerEntryBarrier(
        [] { return Hex80WorkerBody(); },
        Hex80WorkerOnFault,
        Hex80WorkerOnCompletion,
        0xE0520002u));
}
}

bool Hex80_PrepareProtocolRouting()
{
    if (g_routingPrepared.load(std::memory_order_acquire))
    {
        // Each engine generation (startup, Resume after Pause) resets all
        // routing claims before asking providers again. Reuse the earlier
        // result only while our claim still exists; otherwise prove and claim
        // again, or the resumed worker finds no routed interface.
        if (!EnumerateCandidates(true).empty())
        {
            std::lock_guard<std::mutex> lock(g_routingMutex);
            return !g_routedProductIds.empty();
        }
        g_routingPrepared.store(false, std::memory_order_release);
    }

    const auto candidates = EnumerateCandidates(false);
    g_present.store(!candidates.empty(), std::memory_order_release);
    g_detectedPid.store(candidates.empty() ? 0 : candidates.front().attributes.ProductID,
        std::memory_order_relaxed);
    std::vector<std::uint16_t> routed;
    for (const auto& candidate : candidates)
    {
        const auto pid = candidate.attributes.ProductID;
        Session session(candidate, nullptr);
        if (ProveAndClaim(candidate, session))
        {
            routed.push_back(pid);
            DebugLog_Write(L"[backend.hex80.route] validated GET-only protocol vid=%04X pid=%04X usage=FF60:0061",
                (unsigned)candidate.attributes.VendorID, (unsigned)pid);
        }
    }

    std::sort(routed.begin(), routed.end());
    routed.erase(std::unique(routed.begin(), routed.end()), routed.end());
    {
        std::lock_guard<std::mutex> lock(g_routingMutex);
        g_routedProductIds = routed;
    }
    g_routingPrepared.store(true, std::memory_order_release);
    return !routed.empty();
}

bool Hex80_Start()
{
    std::lock_guard<std::mutex> serviceLock(g_serviceMutex);
    const bool injectStopTimeout = InjectStopTimeout();
    if (!injectStopTimeout && !g_routingPrepared.load(std::memory_order_acquire))
        Hex80_PrepareProtocolRouting();
    if (!injectStopTimeout)
    {
        std::lock_guard<std::mutex> lock(g_routingMutex);
        if (g_routedProductIds.empty()) return false;
    }
    if (g_threadHandle)
        return g_running.load(std::memory_order_acquire);

    bool expected = false;
    if (!g_running.compare_exchange_strong(expected, true, std::memory_order_acq_rel))
        return true;

    g_workerFaultRecord = {};
    g_workerFaultKind.store(halljoy::worker::WorkerExceptionKind::None,
        std::memory_order_release);
    g_stop.store(false, std::memory_order_release);
    ResetTelemetry();
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        g_wakeEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!g_wakeEvent)
        {
            const DWORD error = GetLastError();
            g_running.store(false, std::memory_order_release);
            StabilityTrace_WriteCritical(L"ERROR", L"hex80", L"start.failed", L"stage=create_event win32=%lu", error);
            return false;
        }
    }

    unsigned threadId = 0;
    const uintptr_t thread = _beginthreadex(
        nullptr, 0, Hex80WorkerEntry, nullptr, 0, &threadId);
    if (thread == 0)
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) CloseHandle(g_wakeEvent);
        g_wakeEvent = nullptr;
        g_running.store(false, std::memory_order_release);
        StabilityTrace_WriteCritical(L"ERROR", L"hex80", L"start.failed", L"stage=create_thread");
        return false;
    }
    g_threadHandle = reinterpret_cast<HANDLE>(thread);
    if (WaitForSingleObject(g_threadHandle, 0) == WAIT_OBJECT_0 &&
        !g_running.load(std::memory_order_acquire))
    {
        CloseHandle(g_threadHandle);
        g_threadHandle = nullptr;
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) CloseHandle(g_wakeEvent);
        g_wakeEvent = nullptr;
        StabilityTrace_WriteCritical(L"ERROR", L"hex80", L"start.failed", L"stage=worker_early_exit");
        return false;
    }
    StabilityTrace_Write(L"INFO", L"hex80", L"start.ok", L"thread_id=%u", threadId);
    return true;
}

halljoy::lifecycle::StopResult Hex80_StopGeneration(
    halljoy::lifecycle::GenerationId generation)
{
    std::lock_guard<std::mutex> serviceLock(g_serviceMutex);
    if (!g_threadHandle)
        return NativeAnalogBackendStopJoined(generation);
    StabilityTrace_Write(L"INFO", L"hex80", L"stop.begin", L"worker_handle=1");
    g_stop.store(true, std::memory_order_release);
    g_connected.store(false, std::memory_order_release);
    ClearPublishedValues();
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) SetEvent(g_wakeEvent);
    }
    CancelActiveSessionIo();

    const DWORD wait = WaitForSingleObject(g_threadHandle, kStopJoinTimeoutMs);
    if (wait != WAIT_OBJECT_0)
    {
        const DWORD error = wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError();
        StabilityTrace_WriteCritical(L"ERROR", L"hex80", L"stop.incomplete",
            L"wait=%lu native_error=%lu thread_handle_retained=1 wake_event_retained=1 active_hid_retained=%d restart_blocked=1",
            static_cast<unsigned long>(wait), static_cast<unsigned long>(error),
            ActiveSessionHandleIsRegistered() ? 1 : 0);
        return halljoy::lifecycle::ObserveWorkerJoin(
            generation,
            wait == WAIT_TIMEOUT
                ? halljoy::lifecycle::JoinWaitStatus::TimedOut
                : halljoy::lifecycle::JoinWaitStatus::Failed,
            error);
    }

    CloseHandle(g_threadHandle);
    g_threadHandle = nullptr;
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) CloseHandle(g_wakeEvent);
        g_wakeEvent = nullptr;
    }
    g_running.store(false, std::memory_order_release);
    ClearPublishedValues();
    StabilityTrace_Write(L"INFO", L"hex80", L"neutralized", L"reason=stop");
    StabilityTrace_Write(L"INFO", L"hex80", L"stop.joined");
    return NativeAnalogBackendStopJoined(generation);
}

void Hex80_Stop()
{
    (void)Hex80_StopGeneration(halljoy::lifecycle::GenerationId{});
}

void Hex80_NotifyDeviceChange()
{
    std::unique_lock<std::mutex> signalLock(g_signalMutex, std::try_to_lock);
    if (signalLock.owns_lock() && g_wakeEvent)
        SetEvent(g_wakeEvent);
}

bool Hex80_IsRunning()
{
    return g_running.load(std::memory_order_acquire);
}

bool Hex80_IsDevicePresent()
{
    return g_present.load(std::memory_order_acquire);
}

bool Hex80_IsProtocolDevicePresent()
{
    if (!g_routingPrepared.load(std::memory_order_acquire))
        Hex80_PrepareProtocolRouting();
    const auto candidates = EnumerateCandidates(true);
    g_present.store(!candidates.empty(), std::memory_order_release);
    g_detectedPid.store(candidates.empty() ? 0 : candidates.front().attributes.ProductID,
        std::memory_order_relaxed);
    return !candidates.empty();
}

bool Hex80_IsConnected()
{
    return g_connected.load(std::memory_order_acquire);
}

bool Hex80_OwnsHid(std::uint16_t hidUsage)
{
    if (!Hex80_IsConnected()) return false;
    const auto* owned = OwnedFor(g_activeModel.load(std::memory_order_acquire));
    return owned && hidUsage < owned->size() && (*owned)[hidUsage] != 0;
}

static float Hex80_GetDepth(std::uint16_t hidUsage)
{
    // Keep native ownership while connected: a stale analog sample must not
    // fall through to a full-depth digital key press.
    if (!Hex80_OwnsHid(hidUsage) ||
        !hex80::IsFresh(g_sampleMs[hidUsage].load(std::memory_order_acquire), GetTickCount64())) return 0;
    return g_depth[hidUsage].load(std::memory_order_relaxed);
}

std::uint16_t Hex80_GetMilli(std::uint16_t hidUsage)
{
    return static_cast<std::uint16_t>(Hex80_GetDepth(hidUsage) * 1000.0f + 0.5f);
}

void Hex80_GetTelemetry(Hex80Telemetry* out)
{
    if (!out) return;
    Hex80Telemetry telemetry{};
    telemetry.present = Hex80_IsDevicePresent();
    telemetry.connected = Hex80_IsConnected();
    telemetry.vendorId = telemetry.present ? hex80::kVendorId : 0;
    telemetry.productId = g_activePid.load(std::memory_order_relaxed);
    if (telemetry.productId == 0)
        telemetry.productId = g_detectedPid.load(std::memory_order_relaxed);
    telemetry.firmwareVersion = g_activeVersion.load(std::memory_order_relaxed);
    telemetry.travelMax = g_travelMax.load(std::memory_order_relaxed);
    const auto* model = g_activeModel.load(std::memory_order_acquire);
    telemetry.mappedKeys = static_cast<std::uint32_t>(
        hex80::MappedKeyCount(model ? *model : hex80::kHex80Model));
    telemetry.observedKeys = g_observedCount.load(std::memory_order_relaxed);
    telemetry.inputReportBytes = g_inputReportBytes.load(std::memory_order_relaxed);
    telemetry.outputReportBytes = g_outputReportBytes.load(std::memory_order_relaxed);
    telemetry.averageTransactionUs = g_avgTransactionUs.load(std::memory_order_relaxed);
    telemetry.maximumTransactionUs = g_maxTransactionUs.load(std::memory_order_relaxed);
    telemetry.averageMatrixIntervalUs = g_avgMatrixIntervalUs.load(std::memory_order_relaxed);
    telemetry.maximumMatrixIntervalUs = g_maxMatrixIntervalUs.load(std::memory_order_relaxed);
    const auto chunkInterval = g_avgChunkIntervalUs.load(std::memory_order_relaxed);
    if (chunkInterval != 0)
        telemetry.chunkHz10 = static_cast<std::uint32_t>(
            std::min<std::uint64_t>(1000000ull, (10000000ull + chunkInterval / 2u) / chunkInterval));
    if (telemetry.averageMatrixIntervalUs != 0)
        telemetry.matrixHz10 = static_cast<std::uint32_t>(
            std::min<std::uint64_t>(1000000ull,
                (10000000ull + telemetry.averageMatrixIntervalUs / 2u) /
                telemetry.averageMatrixIntervalUs));
    const auto lastPacket = g_lastPacketMs.load(std::memory_order_relaxed);
    const auto now = GetTickCount64();
    if (lastPacket != 0 && now >= lastPacket)
        telemetry.lastPacketAgeMs = static_cast<std::uint32_t>(
            std::min<ULONGLONG>(now - lastPacket, 0xffffffffull));
    telemetry.pollAttempts = g_pollAttempts.load(std::memory_order_relaxed);
    telemetry.pollSuccess = g_pollSuccess.load(std::memory_order_relaxed);
    telemetry.pollFail = g_pollFail.load(std::memory_order_relaxed);
    telemetry.matrixCycles = g_matrixCycles.load(std::memory_order_relaxed);
    for (std::size_t hid = 1; hid < g_depth.size(); ++hid)
        if (kOwnedHids[hid] && hex80::IsFresh(g_sampleMs[hid].load(std::memory_order_acquire), GetTickCount64()) &&
            g_depth[hid].load(std::memory_order_relaxed) != 0)
            ++telemetry.activeKeys;
    *out = telemetry;
}

namespace
{
void Hex80_FillGenericTelemetry(NativeAnalogBackendTelemetry* out)
{
    if (!out) return;
    *out = NativeAnalogBackendTelemetry{};
    Hex80Telemetry t{};
    Hex80_GetTelemetry(&t);
    out->present = t.present;
    out->connected = t.connected;
    const auto* model = g_activeModel.load(std::memory_order_acquire);
    if (t.connected && model) out->verifiedLayoutToken=halljoy::layout_identity::Token("hex80",model->layoutProduct);
    out->vendorId = t.vendorId;
    out->productId = t.productId;
    out->usagePage = 0xFF60;
    out->usage = 0x0061;
    out->mappedKeys = t.mappedKeys;
    out->activeKeys = t.activeKeys;
    out->nominalRawLevels = t.travelMax == 0 ? 0u : static_cast<std::uint32_t>(t.travelMax) + 1u;
    out->inputReportBytes = t.inputReportBytes;
    out->outputReportBytes = t.outputReportBytes;
    out->updateHz10 = t.matrixHz10;
    out->averageIntervalUs = t.averageMatrixIntervalUs;
    out->maximumIntervalUs = t.maximumMatrixIntervalUs;
    out->lastUpdateAgeMs = t.lastPacketAgeMs;
    out->successfulUpdates = t.pollSuccess;
    out->failedUpdates = t.pollFail;
    _snwprintf_s(out->status, kNativeAnalogBackendStatusChars, _TRUNCATE,
        L"%ls: 0x96 matrix polling, %u mapped keys, travel_max=%u",
        model ? model->name : L"Hex80 family",
        static_cast<unsigned>(t.mappedKeys), static_cast<unsigned>(t.travelMax));
}
}

int Hex80_TestRs6V2()
{
    enum class Mode { Factory, MissingScale, BadScaleMetadata, WrongUsb, SharedPidBoot,
        WrongCollection, ShortReport, ForeignClaim, Busy, WrongAddress, Truncated, Cancelled };
    struct Replay
    {
        Mode mode;
        std::array<std::uint8_t, 385> reply{};
        unsigned opens = 0;
        unsigned requests = 0;
        unsigned reads = 0;
        unsigned sweeps = 0;
        bool unexpected = false;
        bool chord = false;
        bool released = false;
        bool heldAtExit = false;

        bool Open()
        {
            ++opens;
            return mode != Mode::Busy;
        }

        bool Cancelled() const {
#if defined(HALLJOY_RUST_MAPPING)
            return mode == Mode::Cancelled || unexpected || requests > 100 || (sweeps >= 4 && g_pollSuccess.load() >= 80);
#else
            return mode == Mode::Cancelled || sweeps == 4;
#endif
        }
        std::array<std::array<std::uint8_t, hex80::kPayloadBytes>, 2> queue{};
        unsigned pending = 0;
        bool overlapped = false;
        bool SendOnly(const std::array<std::uint8_t, hex80::kPayloadBytes>& query)
        {
            if (pending >= 2 || query[0] != 2 || query[1] != 0x96 || query[2] != 0x1c)
                return !(unexpected = true);
            queue[pending++] = query;
            if (pending == 2) overlapped = true;
            return true;
        }
        std::size_t ReceiveTravel(DWORD, std::uint8_t* buffer)
        {
            if (!pending) return 0;
            const auto request = queue[0];
            queue[0] = queue[1];
            --pending;
            const std::uint8_t* data = nullptr;
            std::size_t bytes = 0;
            if (!Request(request, 2, 0x1c, 0, &data, &bytes) || !bytes) return 0;
            std::copy_n(data + 1, bytes - 1, buffer);
            return bytes - 1;
        }
        bool Request(const std::array<std::uint8_t, hex80::kPayloadBytes>& request,
            std::uint8_t operation, std::uint8_t subcommand, DWORD, const std::uint8_t** data,
            std::size_t* bytes)
        {
            ++requests;
            reply.fill(0);
            auto* payload = reply.data() + 1;
            std::copy(request.begin(), request.end(), payload);
            *data = reply.data();
            *bytes = reply.size();
            if (operation != hex80::kGetValue || request[0] != operation ||
                request[1] != hex80::kCustomCommand || request[2] != subcommand)
                return !(unexpected = true);
            if (subcommand == hex80::kTravelInfo)
            {
                if (mode == Mode::MissingScale) return false;
                const auto max = mode == Mode::BadScaleMetadata ? 1u : 3500u;
                payload[3] = static_cast<std::uint8_t>(max >> 8);
                payload[4] = static_cast<std::uint8_t>(max);
                return hex80::MatchesRequest(request, *data, *bytes);
            }
            const auto offset = request[6];
            if (subcommand != hex80::kTravelBuffer || request[5] != 0 ||
                request[7] != 4 || offset > 76 || offset % 4)
                return !(unexpected = true);
            ++reads;
            if (mode == Mode::WrongAddress) payload[6] ^= 4;
            if (mode == Mode::Truncated) *bytes = 24;
            if (reads > 2)
            {
                // Slots 18 (W) and 79 (Right) are read in different chunks.
                if (offset == 16 && (sweeps == 0 || sweeps == 2 || sweeps == 3))
                {
                    payload[20] = 0x06;
                    payload[21] = 0x72;
                }
                if (offset == 76 && sweeps == 0)
                {
                    payload[25] = 0x0c;
                    payload[26] = 0xe4;
                }
                if (offset == 0)
                {
                    const auto w = Hex80_GetDepth(0x1a);
                    const auto right = Hex80_GetDepth(0x4f);
                    if (sweeps == 1) chord = w > 0.45f && w < 0.55f && right > 0.93f;
                    if (sweeps == 2) released = w == 0 && right == 0;
                    if (sweeps == 3) heldAtExit = w > 0.45f && right == 0;
                }
#if defined(HALLJOY_RUST_MAPPING)
                if (offset == 76) ++sweeps;
#else
                if (sweeps == 3 && offset == 0) ++sweeps;
                else if (offset == 76) ++sweeps;
#endif
            }
            return hex80::MatchesRequest(request, *data, *bytes);
        }
    };
    constexpr std::uint16_t pid = 0x1330;
    for (unsigned index = 0; index <= static_cast<unsigned>(Mode::Cancelled); ++index)
    {
        const auto mode = static_cast<Mode>(index);
        const bool positive = index <= static_cast<unsigned>(Mode::BadScaleMetadata);
        Candidate candidate{};
        candidate.path = L"halljoy-test-atk-rs6-v2";
        candidate.attributes.VendorID = mode == Mode::WrongUsb ? 0x048d : hex80::kVendorId;
        candidate.attributes.ProductID = mode == Mode::SharedPidBoot ? 0x21eb : pid;
        candidate.model = hex80::FindModel(candidate.attributes.ProductID);
        candidate.usagePage = mode == Mode::WrongCollection ? 0x0001 : hex80::kUsagePage;
        candidate.usage = hex80::kUsage;
        candidate.caps.InputReportByteLength = mode == Mode::ShortReport ? 32 : 385;
        candidate.caps.OutputReportByteLength = 385;
        NativeAnalogRouting_Reset();
        if (mode == Mode::ForeignClaim &&
            !NativeAnalogRouting_Claim(hex80::kVendorId, pid, candidate.path.c_str(), NativeAnalogProtocol::Addressed09402))
            return 2;
        Replay replay{ mode };
        const bool admitted = ProveAndClaim(candidate, replay);
        if (admitted != positive || replay.unexpected) return 10 + index;
        if (!admitted)
        {
            const bool beforeOpen = index <= static_cast<unsigned>(Mode::ForeignClaim);
            const unsigned expected = mode == Mode::WrongAddress || mode == Mode::Truncated ? 2 : 0;
            if (replay.opens != (beforeOpen ? 0u : 1u) || replay.requests != expected ||
                NativeAnalogRouting_IsClaimedBy(candidate.path.c_str(), NativeAnalogProtocol::Hex80))
                return 30 + index;
            continue;
        }
        ResetTelemetry();
        if (!PollSession(candidate, replay) || !replay.chord || !replay.released || !replay.heldAtExit ||
#if defined(HALLJOY_RUST_MAPPING)
            replay.unexpected || !replay.overlapped || replay.pending || g_pollSuccess.load() != 80 ||
#else
            replay.unexpected || g_pollSuccess.load() != 60 ||
#endif
            g_travelMax.load() != (mode == Mode::Factory ? 3500 : 3300))
            return 50 + index;
        NativeAnalogBackendTelemetry telemetry{};
        Hex80_FillGenericTelemetry(&telemetry);
        const auto* preset = halljoy::layout_identity::Match(telemetry.verifiedLayoutToken);
        if (!preset || wcscmp(preset, L"ATK RS6 + RS6 Ultra + RS6 Air ANSI") || telemetry.mappedKeys != 68 ||
            candidate.model->slotToHid[14] != 0x4c || candidate.model->slotToHid[30] != 0x49 ||
            candidate.model->slotToHid[75] != 0x409)
            return 60;
        // The layout is shared with the original RS6, Ultra and Air.
        using halljoy::keyboard_support::NativeNotice;
        const auto token = telemetry.verifiedLayoutToken;
        const auto protocol = static_cast<unsigned>(NativeAnalogProtocol::Hex80);
        if (!telemetry.connected || telemetry.productId != pid ||
            NativeNotice(protocol, token, true, telemetry.productId) ||
            !NativeNotice(protocol, token, true, 0x109c) ||
            !NativeNotice(protocol, token, true, 0x11d0))
            return 64;
#if defined(HALLJOY_RUST_MAPPING)
        if (!KeyboardLayout_InitOverlayTestPresets()) return 61;
        int presetIndex = 0;
        while (presetIndex < KeyboardLayout_GetPresetCount() &&
            wcscmp(KeyboardLayout_GetPresetName(presetIndex), preset)) ++presetIndex;
        std::vector<KeyDef> keys;
        std::vector<std::wstring> labels;
        if (!KeyboardLayout_GetPresetSnapshot(presetIndex, keys, labels, nullptr, nullptr) ||
            keys.size() != telemetry.mappedKeys) return 62;
#endif
        EndSession(candidate);
        if (Hex80_IsConnected() || g_depth[0x1a].load() != 0 || g_travel[0x1a].load() != 0)
            return 63;
    }
    NativeAnalogRouting_Reset();
    constexpr char line[] = "ATK_RS6_V2_SELF_TEST=PASS scenarios=3 negatives=9 proof_to_subscribe=1 "
        "first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
    DWORD written = 0;
    return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, sizeof(line) - 1, &written, nullptr) &&
        written == sizeof(line) - 1 ? 0 : 70;
}

const NativeAnalogBackendDescriptor& Hex80_GetNativeBackendDescriptor()
{
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion,
        sizeof(NativeAnalogBackendDescriptor),
        "hex80-0x96",
        L"Hex80 family 0x96 (ATK Hex80, MADLIONS MAD68 HE V2)",
        NativeAnalogProtocol::Hex80,
        NativeAnalogStartPhase::AfterRealtime,
        NativeAnalogBackendFlag_PolledTransport |
            NativeAnalogBackendFlag_ReadOnlyProbe |
            NativeAnalogBackendFlag_DynamicVidPid,
        &Hex80_PrepareProtocolRouting,
        &Hex80_Start,
        [](halljoy::lifecycle::GenerationId generation) {
            return Hex80_StopGeneration(generation);
        },
        &Hex80_NotifyDeviceChange,
        &Hex80_IsProtocolDevicePresent,
        &Hex80_IsConnected,
        &Hex80_OwnsHid,
        &Hex80_GetMilli,
        &Hex80_FillGenericTelemetry,
     nullptr, +[](halljoy::observation::Sink sink) { g_observation.VisitDepth(sink,&Hex80_OwnsHid,&Hex80_GetDepth); }, nullptr, &Hex80_GetDepth};
    return descriptor;
}
