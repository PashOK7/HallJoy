#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cstdarg>
#include <cwchar>
#include <mutex>
#include <memory>
#include <process.h>
#include <string>
#include <stdexcept>
#include <thread>
#include <vector>

#include "addressed_analog_backend.h"
#include "addressed_poll_scheduler.h"
#include "ipi_protocol.h"
#include "native_layout_state.h"
#include "generated/ipi_models.h"
#include "generated/layout_pipeline/identities.h"
#include "bindings.h"
#include "debug_log.h"
#include "stability_trace.h"
#include "hid_io_operation.h"
#include "native_analog_routing.h"
#include "support_log.h"
#include "realtime_loop.h"
#include "monotonic_time.h"
#include "worker_exception_barrier.h"
#include "worker_join_policy.h"

#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")

namespace
{
constexpr USAGE kProtocolUsagePage = 0xFF60;
constexpr USAGE kProtocolUsage = 0x0061;
constexpr std::size_t kProtocolReportBytes = 64;
constexpr DWORD kResponseTimeoutMs = 8;
constexpr DWORD kLateResponseWindowMs = 20;
constexpr DWORD kReadWaitMs = 100;
constexpr DWORD kReaderStopWaitMs = 750;
constexpr DWORD kStopJoinTimeoutMs = 3000;
constexpr std::uint32_t kMaxConsecutiveResponseMisses = 8;
constexpr std::uint64_t kMaxNoResponseUs = 1000000ull;
constexpr DWORD kProbeMapWindowMs = 35;
constexpr DWORD kProbeResponseWindowMs = 120;
constexpr ULONGLONG kFreshMs = 500;
constexpr ULONGLONG kBindingRefreshMs = 25;
constexpr ULONGLONG kSummaryMs = 10000;
constexpr std::size_t kTraceCount = 256;

// Historical fallback for unidentified non-IPI addressed devices only.
// Its zero assignments and ID69 Right Alt differ from IPI vendor defaults.
// IPI shared USB identities never enter this path: exact UUID, full live map
// and stored calibration must pass ReadIpiProfile before any session is claimed.
// See docs/current/IPI_NATIVE_SUPPORT_2026-09-14.md.
constexpr std::array<addressed::PollKeyConfig, 82> kCanonicalKeys = {{
    { 0x01, 0x29 }, { 0x02, 0x3A }, { 0x03, 0x3B }, { 0x04, 0x3C },
    { 0x05, 0x3D }, { 0x06, 0x3E }, { 0x07, 0x3F }, { 0x08, 0x40 },
    { 0x09, 0x41 }, { 0x0A, 0x42 }, { 0x0B, 0x43 }, { 0x0C, 0x44 },
    { 0x0D, 0x45 }, { 0x5F, 0x46 }, { 0x64, 0x4C }, { 0x63, 0x4B },
    { 0x0E, 0x35 }, { 0x0F, 0x1E }, { 0x10, 0x1F }, { 0x11, 0x20 },
    { 0x12, 0x21 }, { 0x13, 0x22 }, { 0x14, 0x23 }, { 0x15, 0x24 },
    { 0x16, 0x25 }, { 0x17, 0x26 }, { 0x18, 0x27 }, { 0x19, 0x2D },
    { 0x1A, 0x2E }, { 0x1B, 0x2A }, { 0x1C, 0x2B }, { 0x1D, 0x14 },
    { 0x1E, 0x1A }, { 0x1F, 0x08 }, { 0x20, 0x15 }, { 0x21, 0x17 },
    { 0x22, 0x1C }, { 0x23, 0x18 }, { 0x24, 0x0C }, { 0x25, 0x12 },
    { 0x26, 0x13 }, { 0x27, 0x2F }, { 0x28, 0x30 }, { 0x65, 0x4A },
    { 0x2A, 0x39 }, { 0x2B, 0x04 }, { 0x2C, 0x16 }, { 0x2D, 0x07 },
    { 0x2E, 0x09 }, { 0x2F, 0x0A }, { 0x30, 0x0B }, { 0x31, 0x0D },
    { 0x32, 0x0E }, { 0x33, 0x0F }, { 0x34, 0x33 }, { 0x35, 0x34 },
    { 0x36, 0x28 }, { 0x37, 0xE1 }, { 0x38, 0x1D }, { 0x39, 0x1B },
    { 0x3A, 0x06 }, { 0x3B, 0x19 }, { 0x3C, 0x05 }, { 0x3D, 0x11 },
    { 0x3E, 0x10 }, { 0x3F, 0x36 }, { 0x40, 0x37 }, { 0x66, 0x4D },
    { 0x42, 0x00 }, { 0x43, 0xE0 }, { 0x44, 0xE3 }, { 0x45, 0xE6 },
    { 0x46, 0x2C }, { 0x47, 0x00 }, { 0x48, 0x00 }, { 0x4C, 0x50 },
    { 0x29, 0x31 }, { 0x41, 0x38 }, { 0x4A, 0x52 }, { 0x67, 0x4E },
    { 0x4B, 0x51 }, { 0x4D, 0x4F },
}};

struct ScopedHandle
{
    HANDLE value = INVALID_HANDLE_VALUE;
    ScopedHandle() = default;
    explicit ScopedHandle(HANDLE h) : value(h) {}
    ~ScopedHandle() { reset(); }
    ScopedHandle(const ScopedHandle&) = delete;
    ScopedHandle& operator=(const ScopedHandle&) = delete;
    ScopedHandle(ScopedHandle&& other) noexcept : value(other.value) { other.value = INVALID_HANDLE_VALUE; }
    ScopedHandle& operator=(ScopedHandle&& other) noexcept
    {
        if (this != &other) { reset(); value = other.value; other.value = INVALID_HANDLE_VALUE; }
        return *this;
    }
    explicit operator bool() const { return value && value != INVALID_HANDLE_VALUE; }
    void reset(HANDLE next = INVALID_HANDLE_VALUE)
    {
        if (*this) CloseHandle(value);
        value = next;
    }
};

struct ScopedPreparsed
{
    PHIDP_PREPARSED_DATA value = nullptr;
    ~ScopedPreparsed() { if (value) HidD_FreePreparsedData(value); }
};

struct HidPath
{
    std::wstring path;
    HIDP_CAPS caps{};
    HIDD_ATTRIBUTES attrs{};
    USAGE usagePage = 0;
    USAGE usage = 0;
    std::wstring manufacturer;
    std::wstring product;
    std::wstring serial;
};

struct DeviceProfile
{
    std::vector<addressed::PollKeyConfig> keys;
    std::wstring source;
    std::size_t mapEntries = 0;
    std::vector<halljoy::native_layout::Key> fullLayout;
    const ipi::Model* ipiModel = nullptr;
    std::array<ipi::Calibration, 256> calibration{};
    // BY/IPI keyboard outside the catalog: physical IDs, live map and
    // calibration come from the keyboard itself (no layout token).
    bool genericBy = false;
    std::uint64_t uuid = 0;
};

struct ClaimState
{
    bool valid = false;
    HidPath device{};
    DeviceProfile profile{};
};

struct TraceRecord
{
    std::uint64_t sendUs = 0;
    std::uint64_t receiveUs = 0;
    std::uint32_t rttUs = 0;
    std::uint8_t count = 0;
    std::uint8_t result = 0;
    std::array<std::uint8_t, addressed::kMaxKeysPerPacket> ids{};
    std::array<std::uint16_t, addressed::kMaxKeysPerPacket> raw{};
    std::array<std::uint16_t, addressed::kMaxKeysPerPacket> milli{};
};

struct SessionStats
{
    std::uint64_t sent = 0;
    std::uint64_t responses = 0;
    std::uint64_t timeouts = 0;
    std::uint64_t writeFailures = 0;
    std::uint64_t invalidResponses = 0;
    std::uint64_t lateResponses = 0;
    std::uint64_t recoveredMisses = 0;
    std::uint32_t consecutiveMissPeak = 0;
    std::uint64_t classBound = 0;
    std::uint64_t classLive = 0;
    std::uint64_t classBackground = 0;
    std::array<std::uint32_t, 2048> rtt{};
    std::size_t rttCount = 0;
    std::size_t rttNext = 0;
};

std::atomic<bool> g_running{false};
std::atomic<bool> g_stop{false};
std::atomic<bool> g_deviceChanged{false};
std::atomic<bool> g_connected{false};
std::atomic<bool> g_routingPrepared{false};
std::atomic<std::uint16_t> g_claimedVendorId{0};
std::atomic<std::uint16_t> g_claimedProductId{0};
std::atomic<std::uint32_t> g_claimedInputBytes{0};
std::atomic<std::uint32_t> g_claimedOutputBytes{0};
std::atomic<std::uint32_t> g_mappedKeys{0};
std::atomic<std::uint64_t> g_pollAttempts{0};
std::atomic<std::uint64_t> g_pollSuccess{0};
std::atomic<std::uint64_t> g_pollFail{0};
std::atomic<ULONGLONG> g_lastResponseMs{0};
ipi::Publication g_factoryPublication;
ipi::Publication g_publication;
std::array<std::atomic<std::uint16_t>, 256> g_releaseRawByKey{};
std::array<std::atomic<std::uint16_t>, 256> g_bottomRawByKey{};
std::atomic<std::uint64_t> g_ipiUuid{0};
std::atomic<bool> g_genericBy{false};
std::atomic<std::uint64_t> g_verifiedLayoutToken{0};
HANDLE g_wakeEvent = nullptr;
HANDLE g_responseEvent = nullptr;
HANDLE g_readerExitEvent = nullptr;
HANDLE g_threadHandle = nullptr;
std::atomic<bool> g_workerExited{true};
halljoy::worker::WorkerExceptionRecord g_workerFaultRecord{};
std::atomic<halljoy::worker::WorkerExceptionKind> g_workerFaultKind{
    halljoy::worker::WorkerExceptionKind::None};
halljoy::worker::WorkerExceptionRecord g_readerFaultRecord{};
std::atomic<halljoy::worker::WorkerExceptionKind> g_readerFaultKind{
    halljoy::worker::WorkerExceptionKind::None};
LARGE_INTEGER g_qpcFreq{};
LARGE_INTEGER g_qpcStart{};

std::mutex g_sessionMutex;
std::mutex g_schedulerMutex;
std::mutex g_statsMutex;
std::mutex g_claimMutex;
std::mutex g_probeMutex;
std::mutex g_serviceMutex;
std::mutex g_signalMutex;
std::mutex g_readerHandleMutex;
HANDLE g_readerHandle = INVALID_HANDLE_VALUE;
addressed::PollScheduler* g_scheduler = nullptr;
std::uint64_t g_pendingSendUs = 0;
addressed::PollPlan g_pendingPlan{};
SessionStats g_stats{};
std::array<TraceRecord, kTraceCount> g_trace{};
std::size_t g_traceNext = 0;
ULONGLONG g_lastTraceDumpMs = 0;
ClaimState g_claim{};

bool InjectStopTimeout() noexcept
{
#if defined(HALLJOY_ANALOG_SIMULATOR)
    const wchar_t* commandLine = GetCommandLineW();
    return commandLine &&
        wcsstr(commandLine, L"--halljoy-test-addressed-stop-timeout");
#else
    return false;
#endif
}

std::uint64_t NowUs()
{
    LARGE_INTEGER now{};
    QueryPerformanceCounter(&now);
    const std::uint64_t delta = static_cast<std::uint64_t>(now.QuadPart - g_qpcStart.QuadPart);
    const std::uint64_t freq = static_cast<std::uint64_t>(g_qpcFreq.QuadPart);
    if (!freq) return GetTickCount64() * 1000ull;
    return (delta / freq) * 1000000ull + ((delta % freq) * 1000000ull) / freq;
}

std::wstring PathNearExe(const wchar_t* fileName)
{
    std::vector<wchar_t> path(32768);
    const DWORD n = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    std::wstring out(path.data(), n);
    const auto slash = out.find_last_of(L"\\/");
    if (slash != std::wstring::npos) out.resize(slash + 1); else out.clear();
    out += fileName ? fileName : L"HallJoyAddressedAnalog.log";
    return out;
}


void SupportLog(const wchar_t* fmt, ...)
{
#if defined(HALLJOY_DIAGNOSTIC)
    if (!fmt) return;
    wchar_t body[2048]{};
    va_list args;
    va_start(args, fmt);
    _vsnwprintf_s(body, _countof(body), _TRUNCATE, fmt, args);
    va_end(args);
    DebugLog_WriteBuffered(L"[addressed] %s", body);
#else
    (void)fmt;
#endif
}

ScopedHandle OpenPath(const std::wstring& path, DWORD access, bool overlapped)
{
    const DWORD flags = FILE_ATTRIBUTE_NORMAL | (overlapped ? FILE_FLAG_OVERLAPPED : 0);
    return ScopedHandle(halljoy::hid::OpenDevice(path.c_str(), access,
            FILE_SHARE_READ | FILE_SHARE_WRITE, flags));
}

std::wstring ReadHidString(HANDLE handle, BOOLEAN (__stdcall *fn)(HANDLE, PVOID, ULONG))
{
    std::array<wchar_t, 256> buffer{};
    if (!fn || !fn(handle, buffer.data(), static_cast<ULONG>(buffer.size() * sizeof(wchar_t)))) return {};
    return std::wstring(buffer.data());
}

bool PopulateCaps(HANDLE handle, HidPath& out)
{
    out.attrs = {};
    out.attrs.Size = sizeof(out.attrs);
    if (!HidD_GetAttributes(handle, &out.attrs)) return false;
    ScopedPreparsed pp;
    if (!HidD_GetPreparsedData(handle, &pp.value)) return false;
    if (HidP_GetCaps(pp.value, &out.caps) != HIDP_STATUS_SUCCESS) return false;
    out.usagePage = out.caps.UsagePage;
    out.usage = out.caps.Usage;
    return true;
}

bool IsFingerprintCandidate(const HidPath& item)
{
    return item.usagePage == kProtocolUsagePage && item.usage == kProtocolUsage &&
        item.caps.InputReportByteLength >= kProtocolReportBytes &&
        item.caps.OutputReportByteLength >= kProtocolReportBytes;
}

std::vector<HidPath> EnumerateCandidates()
{
    GUID guid{};
    HidD_GetHidGuid(&guid);
    HDEVINFO info = SetupDiGetClassDevsW(&guid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (info == INVALID_HANDLE_VALUE) return {};
    std::vector<HidPath> out;
    for (DWORD index = 0;; ++index)
    {
        SP_DEVICE_INTERFACE_DATA iface{};
        iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(info, nullptr, &guid, index, &iface))
        {
            if (GetLastError() == ERROR_NO_MORE_ITEMS) break;
            continue;
        }
        DWORD bytes = 0;
        SetupDiGetDeviceInterfaceDetailW(info, &iface, nullptr, 0, &bytes, nullptr);
        if (!bytes) continue;
        std::vector<std::uint8_t> storage(bytes);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(storage.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(info, &iface, detail, bytes, nullptr, nullptr)) continue;
        HidPath item{};
        item.path = detail->DevicePath;
        const bool routedToAddressed = NativeAnalogRouting_IsClaimedBy(
            item.path.c_str(), NativeAnalogProtocol::Addressed09402);
        if (NativeAnalogRouting_IsClaimed(item.path.c_str()) && !routedToAddressed)
            continue;
        auto metadata = OpenPath(item.path, 0, false);
        if (!metadata || !PopulateCaps(metadata.value, item) || !IsFingerprintCandidate(item)) continue;
        out.push_back(std::move(item));
    }
    SetupDiDestroyDeviceInfoList(info);
    return out;
}

bool ValidChecksum(const std::uint8_t* data, std::size_t size)
{
    if (!data || size != kProtocolReportBytes) return false;
    std::uint32_t sum = 0;
    for (std::size_t i = 0; i < size; ++i) sum += data[i];
    return (sum & 0xFFu) == 0xFFu;
}

const std::uint8_t* FindPayload64(const std::uint8_t* data, std::size_t size)
{
    if (!data || size < kProtocolReportBytes) return nullptr;
    for (std::size_t offset = 0; offset <= 1; ++offset)
    {
        if (offset + kProtocolReportBytes > size) continue;
        const auto* candidate = data + offset;
        if (ValidChecksum(candidate, kProtocolReportBytes)) return candidate;
    }
    return nullptr;
}

std::array<std::uint8_t, kProtocolReportBytes> MakePacket(
    std::uint8_t command, std::uint8_t sub,
    const std::uint8_t* payload = nullptr, std::uint16_t payloadBytes = 0)
{
    std::array<std::uint8_t, kProtocolReportBytes> packet{};
    if (payloadBytes > 54) return packet;
    packet[0] = 0x09;
    packet[1] = command;
    packet[2] = sub;
    packet[4] = 0x01;
    packet[6] = static_cast<std::uint8_t>(payloadBytes & 0xFFu);
    packet[7] = static_cast<std::uint8_t>(payloadBytes >> 8);
    if (payload && payloadBytes) std::copy(payload, payload + payloadBytes, packet.begin() + 8);
    std::uint32_t sum = 0;
    for (std::size_t i = 0; i < packet.size() - 1; ++i) sum += packet[i];
    packet.back() = static_cast<std::uint8_t>(0xFFu - (sum & 0xFFu));
    return packet;
}

std::array<std::uint8_t, kProtocolReportBytes> MakePollPacket(const addressed::PollPlan& plan)
{
    std::array<std::uint8_t, 18> payload{};
    for (std::size_t i = 0; i < plan.count; ++i)
    {
        payload[i * 2] = plan.keyIds[i];
        payload[i * 2 + 1] = 0;
    }
    return MakePacket(0x94, 0x02, payload.data(), static_cast<std::uint16_t>(plan.count * 2));
}

class Transport
{
public:
    explicit Transport(const HidPath& path) : path_(path)
    {
        write_ = OpenPath(path.path, GENERIC_WRITE, true);
        if (!write_) write_ = OpenPath(path.path, GENERIC_READ | GENERIC_WRITE, true);
        output_ = OpenPath(path.path, GENERIC_WRITE, false);
        if (!output_) output_ = OpenPath(path.path, 0, false);
    }

    bool Send(const std::array<std::uint8_t, kProtocolReportBytes>& packet)
    {
        if (write_ && SendWrite(packet)) return true;
        if (output_)
        {
            std::vector<std::uint8_t> wire(
                std::max<std::size_t>(kProtocolReportBytes, path_.caps.OutputReportByteLength), 0);
            const std::size_t offset = wire.size() > kProtocolReportBytes ? 1u : 0u;
            if (offset + packet.size() > wire.size()) return false;
            std::copy(packet.begin(), packet.end(), wire.begin() + offset);
            if (HidD_SetOutputReport(output_.value, wire.data(), static_cast<ULONG>(wire.size()))) return true;
        }
        return false;
    }

private:
    bool SendWrite(const std::array<std::uint8_t, kProtocolReportBytes>& packet)
    {
        std::vector<std::uint8_t> wire(
            std::max<std::size_t>(kProtocolReportBytes, path_.caps.OutputReportByteLength), 0);
        const std::size_t offset = wire.size() > kProtocolReportBytes ? 1u : 0u;
        if (offset + packet.size() > wire.size()) return false;
        std::copy(packet.begin(), packet.end(), wire.begin() + offset);
        HidIoOperation operation(write_.value);
        DWORD error = ERROR_SUCCESS;
        const auto start = operation.StartWrite(wire.data(), static_cast<DWORD>(wire.size()), &error);
        DWORD transferred = 0;
        if (start == HidIoOperation::StartResult::Completed)
            return operation.Finish(&transferred, &error, false) && transferred == wire.size();
        if (start != HidIoOperation::StartResult::Pending) return false;
        const DWORD wait = operation.Wait(1000);
        if (wait != WAIT_OBJECT_0)
        {
            operation.CancelAndDrain(&transferred, &error);
            return false;
        }
        return operation.Finish(&transferred, &error, false) && transferred == wire.size();
    }

    const HidPath& path_;
    ScopedHandle write_;
    ScopedHandle output_;
};

bool ReadNextPayload(HANDLE handle, const HidPath& path, DWORD timeoutMs,
                     std::array<std::uint8_t, kProtocolReportBytes>& out)
{
    if (!handle || handle == INVALID_HANDLE_VALUE) return false;
    std::vector<std::uint8_t> buffer(
        std::max<std::size_t>(kProtocolReportBytes, path.caps.InputReportByteLength), 0);
    HidIoOperation operation(handle);
    DWORD error = ERROR_SUCCESS;
    const auto start = operation.StartRead(buffer.data(), static_cast<DWORD>(buffer.size()), &error);
    DWORD transferred = 0;
    bool ok = false;
    if (start == HidIoOperation::StartResult::Completed)
        ok = operation.Finish(&transferred, &error, false);
    else if (start == HidIoOperation::StartResult::Pending)
    {
        const DWORD wait = operation.Wait(timeoutMs);
        if (wait == WAIT_OBJECT_0) ok = operation.Finish(&transferred, &error, false);
        else operation.CancelAndDrain(&transferred, &error);
    }
    if (!ok || !transferred) return false;
    const std::uint8_t* payload = FindPayload64(buffer.data(), transferred);
    if (!payload) return false;
    std::copy(payload, payload + kProtocolReportBytes, out.begin());
    return true;
}

// One physical ID through a read-only command: 83 00 (assigned code) or
// 94 02 (live sample). Firmware audit 2026-10-07 (FuryCube M35HE image, same
// handlers as the IPI/RK set): both handlers skip an ID that is not in the
// firmware's ID table, so a reply that does not echo the ID means "absent".
// 94 05 (calibration) has no such check and is asked only for present IDs.
enum class IdProbe { Present, Absent, NoReply };
IdProbe ProbeIpiId(const HidPath& path, Transport& transport, HANDLE handle, std::uint8_t cmd,
                   std::uint8_t sub, std::uint8_t id, std::array<std::uint16_t, 256>& mapping)
{
    ipi::Frame request{};
    if (!ipi::Request(cmd, sub, &id, 1, request) || !transport.Send(request)) return IdProbe::NoReply;
    const auto deadline = GetTickCount64() + 30;
    while (GetTickCount64() < deadline)
    {
        const auto remaining = halljoy::monotonic_time::RemainingTimeoutMs(GetTickCount64(), deadline);
        if (!remaining) break;
        ipi::Frame reply{};
        if (!ReadNextPayload(handle, path, remaining, reply)) continue;
        unsigned sum = 0;
        for (auto b : reply) sum += b;
        if ((sum & 255) != 255 || reply[0] != 9 || reply[1] != cmd || reply[2] != sub) continue;
        if (cmd == 0x83) return ipi::Map(reply, &id, 1, mapping) ? IdProbe::Present : IdProbe::Absent;
        std::array<ipi::Sample, ipi::kBatchKeys> sample{};
        return ipi::Samples(reply, &id, 1, sample) ? IdProbe::Present : IdProbe::Absent;
    }
    return IdProbe::NoReply;
}

// BY/IPI keyboard whose UUID is not in the verified catalog (owner decision
// 2026-10-07: yellow support for keyboards on a known protocol). Read-only:
// IDs 1..127 are probed one at a time with 83 00 and 94 02; an ID counts only
// when both echo it. Calibration (94 05) is then read for those IDs; keys with
// invalid calibration are dropped. At least 8 keys are required.
bool ReadGenericIpiProfile(const HidPath& path, Transport& transport, HANDLE handle,
                           std::uint64_t uuid, DeviceProfile& profile)
{
    std::array<std::uint16_t, 256> mapping{};
    std::vector<std::uint8_t> present;
    unsigned silent = 0;
    bool answered = false;
    for (unsigned id = 1; id < 128; ++id)
    {
        const auto byte = static_cast<std::uint8_t>(id);
        auto map = ProbeIpiId(path, transport, handle, 0x83, 0, byte, mapping);
        if (map == IdProbe::NoReply && !answered) map = ProbeIpiId(path, transport, handle, 0x83, 0, byte, mapping);
        // Long gaps of absent IDs are normal (M35HE: 73..111); give up only
        // when the keyboard never answered this framing at all.
        if (map == IdProbe::NoReply && !answered && ++silent > 16) break;
        if (map == IdProbe::NoReply) continue;
        answered = true;
        if (map != IdProbe::Present) continue;
        auto live = ProbeIpiId(path, transport, handle, 0x94, 2, byte, mapping);
        if (live == IdProbe::NoReply) live = ProbeIpiId(path, transport, handle, 0x94, 2, byte, mapping);
        if (live == IdProbe::Present) present.push_back(byte);
    }
    std::array<ipi::Calibration, 256> calibration{};
    std::vector<std::uint8_t> calibrated;
    for (const auto id : present)
    {
        ipi::Frame request{};
        if (!ipi::Request(0x94, 5, &id, 1, request)) continue;
        for (unsigned attempt = 0; attempt < 2; ++attempt)
        {
            if (!transport.Send(request)) break;
            bool accepted = false;
            const auto deadline = GetTickCount64() + 40;
            while (GetTickCount64() < deadline)
            {
                const auto remaining = halljoy::monotonic_time::RemainingTimeoutMs(GetTickCount64(), deadline);
                if (!remaining) break;
                ipi::Frame reply{};
                if (!ReadNextPayload(handle, path, remaining, reply)) continue;
                if ((accepted = ipi::Calibrations(reply, &id, 1, calibration))) break;
            }
            if (accepted) { calibrated.push_back(id); break; }
        }
    }
    SupportLog_Event("ipi.generic_profile", uuid,
        SupportLog_Data((std::uint64_t{present.size()} << 16) | calibrated.size()));
    if (calibrated.size() < 8) return false;
    profile = DeviceProfile{};
    profile.genericBy = true;
    profile.uuid = uuid;
    profile.calibration = calibration;
    profile.source = L"BY/IPI generic: UUID outside catalog, IDs + live map + calibration from the keyboard";
    profile.mapEntries = calibrated.size();
    for (const auto id : calibrated) profile.keys.push_back({id, mapping[id]});
    return true;
}

constexpr bool IsTac75Usb(const HidPath& path) noexcept
{
    return path.attrs.VendorID == 0x38EE && path.attrs.ProductID == 0x0016;
}

// Three ATC75 descriptors in the manufacturer's BY driver share this 83-position matrix.
constexpr auto kTac75Ids = [] {
    std::array<std::uint8_t, 83> ids{};
    for (unsigned i = 0; i < 77; ++i) ids[i] = static_cast<std::uint8_t>(i + 1);
    for (unsigned i = 77; i < ids.size(); ++i) ids[i] = static_cast<std::uint8_t>(i + 21);
    return ids;
}();
constexpr ipi::Model kTac75[] = {
    {0x11000000004Dull, L"Akko TAC75 HE", "11000000004D", kTac75Ids.data(), kTac75Ids.size()},
    {0x11000000004Eull, L"Akko TAC75 HE", "11000000004E", kTac75Ids.data(), kTac75Ids.size()},
    {0x110000000059ull, L"Akko TAC75 HE", "110000000059", kTac75Ids.data(), kTac75Ids.size()},
};

constexpr const ipi::Model* FindTac75(std::uint64_t uuid) noexcept
{
    for (const auto& model : kTac75)
        if (model.uuid == uuid) return &model;
    return nullptr;
}

enum class Tac75Refusal : unsigned { UuidUnavailable=1, OtherUuid, LiveUnavailable, CalibrationUnavailable };
bool Tac75Refuse(Tac75Refusal reason, std::uint64_t uuid)
{
    SupportLog_Event("tac75.admission_refused", static_cast<unsigned>(reason), SupportLog_Data(uuid));
    return false;
}

template <class Exchange>
bool ReadTac75Profile(Exchange&& exchange, DeviceProfile& profile)
{
    std::uint64_t uuid = 0;
    if (!exchange(ipi::UuidRequest(), [&](const ipi::Frame& reply) {
            uuid = ipi::ParseUuid(reply);
            return uuid != 0;
        }))
        return Tac75Refuse(Tac75Refusal::UuidUnavailable, 0);
    const auto* model = FindTac75(uuid);
    if (!model) return Tac75Refuse(Tac75Refusal::OtherUuid, uuid);
    SupportLog_Event("tac75.uuid_verified", uuid, SupportLog_Data(kTac75Ids.size()));
    profile = {};
    profile.ipiModel = model;
    profile.source = L"Akko TAC75 HE BY saved calibration";
    std::array<std::uint16_t, 256> assignment{};
    for (const auto id : kTac75Ids) assignment[id] = ipi::factoryHids[id];

    for (size_t start = 0; start < kTac75Ids.size(); start += ipi::kBatchKeys)
    {
        const auto* ids = kTac75Ids.data() + start;
        const auto count = std::min(ipi::kBatchKeys, kTac75Ids.size() - start);
        ipi::Frame request{};
        ipi::Request(0x94, 5, ids, count, request);
        exchange(request, [&](const ipi::Frame& reply) {
            const unsigned bytes = reply[6];
            if (!bytes || bytes % 6 || bytes > count * 6 ||
                !ipi::Header(reply, 0x94, 5, bytes)) return false;
            std::array<bool, 256> seen{};
            for (unsigned off = 0; off < bytes; off += 6)
            {
                const auto id = ipi::BE16(reply.data() + 7 + off);
                if (id > 255 || seen[id] || std::find(ids, ids + count, id) == ids + count)
                    return false;
                seen[id] = true;
            }
            for (unsigned off = 0; off < bytes; off += 6)
            {
                const auto* record = reply.data() + 7 + off;
                const ipi::Calibration values{ipi::BE16(record + 2), ipi::BE16(record + 4)};
                if (ipi::Valid(values)) profile.calibration[ipi::BE16(record)] = values;
            }
            return true;
        });
    }

    std::array<std::uint8_t, 4> proof{};
    size_t proofCount = 0;
    for (const auto id : kTac75Ids)
        if (ipi::Valid(profile.calibration[id]) && proofCount < proof.size())
            proof[proofCount++] = id;
    const bool calibrated = proofCount != 0;
    if (!calibrated) { proof[0] = kTac75Ids.front(); proofCount = 1; }
    ipi::Frame live{};
    ipi::Request(0x94, 2, proof.data(), proofCount, live);
    SupportLog_Event("tac75.live_attempt", uuid, SupportLog_Data(proofCount));
    if (!exchange(live, [&](const ipi::Frame& reply) {
            std::array<ipi::Sample, ipi::kBatchKeys> samples{};
            return ipi::Samples(reply, proof.data(), proofCount, samples);
        }))
        return Tac75Refuse(Tac75Refusal::LiveUnavailable, uuid);
    if (!calibrated) return Tac75Refuse(Tac75Refusal::CalibrationUnavailable, uuid);

    for (size_t start = 0; start < kTac75Ids.size(); start += ipi::kBatchKeys)
    {
        const auto* ids = kTac75Ids.data() + start;
        const auto count = std::min(ipi::kBatchKeys, kTac75Ids.size() - start);
        ipi::Frame request{};
        ipi::Request(0x83, 0, ids, count, request);
        if (exchange(request, [&](const ipi::Frame& reply) { return ipi::Map(reply, ids, count, assignment); }))
            profile.mapEntries += count;
    }
    for (const auto id : kTac75Ids)
    {
        profile.fullLayout.push_back({ipi::factoryHids[id], assignment[id]});
        if (ipi::Valid(profile.calibration[id])) profile.keys.push_back({id, assignment[id]});
    }
    SupportLog_Event("tac75.profile", profile.keys.size(), SupportLog_Data(profile.mapEntries));
    return true;
}

enum class IpiProfileResult { Unidentified, Ready, Rejected };
IpiProfileResult ReadIpiProfile(const HidPath& path, Transport& transport,
                                HANDLE handle, DeviceProfile& profile)
{
    // Other addressed devices retain their previous protocol proof path.
    // 105C/106C: IPI boards; 10BF/10C0: Royal Kludge RK68 HE / RK68 HE UK on the
    // same BY platform (exact UUID still required; RK68HE_HUBX_2026-10-02.md).
    // Any other 372E PID is asked for its BY UUID too (generic BY support,
    // 2026-10-07); without a UUID reply it keeps the previous path.
    if (path.attrs.VendorID != 0x372E) return IpiProfileResult::Unidentified;
    // AULA HERO84 HE (103E) has its own backend; never probe it here.
    if (path.attrs.ProductID == 0x103E) return IpiProfileResult::Unidentified;
    const bool listed = path.attrs.ProductID == 0x105C || path.attrs.ProductID == 0x106C ||
                        path.attrs.ProductID == 0x10BF || path.attrs.ProductID == 0x10C0;
    std::uint64_t uuid = 0;
    for (unsigned attempt = 0; attempt < 2 && !uuid; ++attempt)
    {
        if (!transport.Send(ipi::UuidRequest())) break;
        const auto deadline = GetTickCount64() + 40;
        while (GetTickCount64() < deadline)
        {
            ipi::Frame reply{};
            const auto remaining = halljoy::monotonic_time::RemainingTimeoutMs(GetTickCount64(), deadline);
            if (!remaining) break;
            if (ReadNextPayload(handle, path, remaining, reply)) uuid = ipi::ParseUuid(reply);
            if (uuid) break;
        }
    }
    if (!uuid)
    {
        if (!listed) return IpiProfileResult::Unidentified;
        SupportLog(L"IPI UUID unavailable; generic mapping disabled for this shared USB identity");
        return IpiProfileResult::Rejected;
    }
    const auto* model = ipi::FindModel(uuid);
    if (!model)
    {
        SupportLog(L"IPI UUID not in verified catalog uuid=%012llX; generic BY discovery", static_cast<unsigned long long>(uuid));
        return ReadGenericIpiProfile(path, transport, handle, uuid, profile)
            ? IpiProfileResult::Ready : IpiProfileResult::Rejected;
    }
    std::array<std::uint16_t, 256> mapping{};
    std::array<ipi::Calibration, 256> calibration{};
    for (std::size_t start = 0; start < model->count; start += ipi::kBatchKeys)
    {
        const auto count = std::min(ipi::kBatchKeys, model->count - start);
        const auto* ids = model->ids + start;
        for (unsigned phase = 0; phase < 2; ++phase)
        {
            ipi::Frame request{};
            if (!ipi::Request(phase ? 0x94 : 0x83, phase ? 5 : 0, ids, count, request))
                return IpiProfileResult::Rejected;
            bool accepted = false;
            for (unsigned attempt = 0; attempt < 2 && !accepted; ++attempt)
            {
                if (!transport.Send(request)) break;
                const auto deadline = GetTickCount64() + 40;
                while (GetTickCount64() < deadline)
                {
                    const auto remaining = halljoy::monotonic_time::RemainingTimeoutMs(GetTickCount64(), deadline);
                    if (!remaining) break;
                    ipi::Frame reply{};
                    if (!ReadNextPayload(handle, path, remaining, reply)) continue;
                    accepted = phase ? ipi::Calibrations(reply, ids, count, calibration)
                                     : ipi::Map(reply, ids, count, mapping);
                    if (accepted) break;
                }
            }
            if (!accepted)
            {
                SupportLog(L"IPI setup incomplete uuid=%012llX stage=%s first_id=%u count=%u",
                    static_cast<unsigned long long>(uuid), phase ? L"calibration-read" : L"keymap-read",
                    unsigned(ids[0]), unsigned(count));
                return IpiProfileResult::Rejected;
            }
        }
    }
    profile = DeviceProfile{};
    profile.ipiModel = model;
    profile.calibration = calibration;
    profile.source = L"IPI UUID + complete live map + device calibration";
    profile.mapEntries = model->count;
    unsigned unassigned = 0;
    for (std::size_t i = 0; i < model->count; ++i)
    {
        const auto id = model->ids[i];
        profile.keys.push_back({id, mapping[id]});
        if (!mapping[id]) ++unassigned;
    }
    SupportLog(L"IPI profile prepared uuid=%012llX physical_keys=%u nonkeyboard_bindings=%u",
        static_cast<unsigned long long>(uuid), unsigned(model->count), unassigned);
    return IpiProfileResult::Ready;
}

std::size_t ParseMapPacket(
    const std::array<std::uint8_t, kProtocolReportBytes>& packet,
    std::array<std::uint16_t, 256>& keyToHid)
{
    if (packet[0] != 0x09 || packet[1] != 0x83 || packet[2] != 0x00 ||
        packet[3] != 0x00 || packet[4] != 0x01 || packet[5] != 0x00)
        return 0;
    const std::uint16_t length = static_cast<std::uint16_t>(packet[6]) |
        (static_cast<std::uint16_t>(packet[7]) << 8);
    if (!length || length > 54 || (length % 6) != 0) return 0;
    std::size_t updates = 0;
    for (std::uint16_t off = 0; off + 5 < length; off += 6)
    {
        const std::uint16_t keyId = static_cast<std::uint16_t>(packet[8 + off]) |
            (static_cast<std::uint16_t>(packet[9 + off]) << 8);
        const std::uint16_t hid = static_cast<std::uint16_t>(packet[12 + off]) |
            (static_cast<std::uint16_t>(packet[13 + off]) << 8);
        if (!keyId || keyId >= 256 || !hid || hid >= 256) continue;
        if (keyToHid[keyId] != hid)
        {
            keyToHid[keyId] = hid;
            ++updates;
        }
    }
    return updates;
}

std::uint8_t FindKeyIdForHid(const std::array<std::uint16_t, 256>& map, std::uint16_t hid)
{
    for (std::size_t keyId = 1; keyId < map.size(); ++keyId)
        if (map[keyId] == hid) return static_cast<std::uint8_t>(keyId);
    for (const auto& key : kCanonicalKeys)
        if (key.hidUsage == hid) return key.keyId;
    return 0;
}

bool ProbeAddressedResponse(
    const HidPath& path,
    Transport& transport,
    HANDLE readHandle,
    const std::array<std::uint8_t, addressed::kMaxKeysPerPacket>& ids,
    std::size_t count,
    std::uint32_t* outRttUs)
{
    addressed::PollPlan plan{};
    plan.count = count;
    for (std::size_t i = 0; i < count; ++i) plan.keyIds[i] = ids[i];
    const auto request = MakePollPacket(plan);
    const std::uint64_t sendUs = NowUs();
    if (!transport.Send(request)) return false;

    const ULONGLONG deadline = GetTickCount64() + kProbeResponseWindowMs;
    while (true)
    {
        const ULONGLONG nowMs = GetTickCount64();
        const DWORD remaining = halljoy::monotonic_time::RemainingTimeoutMs(nowMs, deadline);
        if (remaining == 0) break;
        std::array<std::uint8_t, kProtocolReportBytes> packet{};
        if (!ReadNextPayload(readHandle, path, remaining, packet)) continue;
        if (packet[0] != 0x09 || packet[1] != 0x94 || packet[2] != 0x02) continue;
        const std::uint16_t length = static_cast<std::uint16_t>(packet[6]) |
            (static_cast<std::uint16_t>(packet[7]) << 8);
        if (length != count * 6) continue;
        std::array<bool, 256> expected{};
        std::array<bool, 256> seen{};
        for (std::size_t i = 0; i < count; ++i) expected[ids[i]] = true;
        std::size_t plausible = 0;
        bool valid = true;
        for (std::uint16_t off = 0; off + 5 < length; off += 6)
        {
            const std::uint8_t keyId = packet[8 + off];
            if (!expected[keyId] || seen[keyId]) { valid = false; break; }
            seen[keyId] = true;
            const std::uint16_t raw = static_cast<std::uint16_t>(
                (static_cast<std::uint16_t>(packet[9 + off] & 0x7Fu) << 8) | packet[10 + off]);
            if (raw > 0 && raw <= 0x7FFF) ++plausible;
        }
        if (!valid || plausible == 0) continue;
        if (outRttUs)
        {
            const std::uint64_t nowUs = NowUs();
            *outRttUs = nowUs >= sendUs
                ? static_cast<std::uint32_t>(std::min<std::uint64_t>(0xffffffffu, nowUs - sendUs))
                : 0;
        }
        return true;
    }
    return false;
}

DeviceProfile BuildProfile(const HidPath& path, const std::array<std::uint16_t, 256>& dynamicMap,
                           std::size_t dynamicEntries)
{
    DeviceProfile profile{};
    profile.mapEntries = dynamicEntries;
    std::array<std::uint16_t, 256> merged{};
    for (const auto& key : kCanonicalKeys) merged[key.keyId] = key.hidUsage;
    for (std::size_t keyId = 1; keyId < dynamicMap.size(); ++keyId)
        if (dynamicMap[keyId]) merged[keyId] = dynamicMap[keyId];

    // A sufficiently complete device-provided map defines the physical profile.
    // With a partial/no map, retain the canonical fallback so verified firmware
    // variants remain usable.
    if (dynamicEntries >= 20)
    {
        for (std::size_t keyId = 1; keyId < dynamicMap.size(); ++keyId)
            if (dynamicMap[keyId]) profile.keys.push_back({ static_cast<std::uint8_t>(keyId), dynamicMap[keyId] });
        profile.source = L"device-map";
    }
    else
    {
        for (const auto& key : kCanonicalKeys) profile.keys.push_back({ key.keyId, merged[key.keyId] });
        profile.source = dynamicEntries ? L"canonical+partial-map" : L"canonical-fallback";
    }
    return profile;
}

bool ProbeCandidate(const HidPath& path, DeviceProfile& outProfile, std::uint32_t& outRttUs)
{
    auto read = OpenPath(path.path, GENERIC_READ | GENERIC_WRITE, true);
    if (!read) read = OpenPath(path.path, GENERIC_READ, true);
    if (!read)
    {
        if (IsTac75Usb(path)) SupportLog_Event("tac75.open_failed", path.attrs.ProductID, SupportLog_Win32(GetLastError()));
        return false;
    }
    if (!HidD_SetNumInputBuffers(read.value, 64))
        SupportLog(L"probe input-buffer tuning unavailable err=%lu", GetLastError());
    Transport transport(path);
    if (IsTac75Usb(path))
    {
        const bool ready = ReadTac75Profile([&](const ipi::Frame& request, auto&& accept) {
            const auto begin = NowUs();
            if (!transport.Send(request))
            {
                SupportLog_Event("tac75.send_failed", request[1], SupportLog_Win32(GetLastError()));
                return false;
            }
            const auto deadline = GetTickCount64() + kProbeResponseWindowMs;
            unsigned observed = 0;
            while (const auto remaining = halljoy::monotonic_time::RemainingTimeoutMs(GetTickCount64(), deadline))
            {
                if (g_running.load(std::memory_order_acquire) && g_stop.load(std::memory_order_acquire))
                {
                    SupportLog_Event("tac75.exchange_cancelled", request[1], SupportLog_Data(request[2]));
                    return false;
                }
                ipi::Frame reply{};
                if (!ReadNextPayload(read.value, path, remaining, reply)) continue;
                observed = (unsigned(reply[0]) << 24) | (unsigned(reply[1]) << 16) |
                           (unsigned(reply[2]) << 8) | reply[6];
                if (accept(reply))
                {
                    if (request[1] == 0x94 && request[2] == 2)
                        outRttUs = static_cast<std::uint32_t>(NowUs() - begin);
                    return true;
                }
            }
            SupportLog_Event("tac75.exchange_incomplete", (unsigned(request[1]) << 8) | request[2],
                             SupportLog_Data(observed));
            return false;
        }, outProfile);
        return ready;
    }

    DeviceProfile ipiProfile{};
    const auto ipiResult = ReadIpiProfile(path, transport, read.value, ipiProfile);
    if (ipiResult == IpiProfileResult::Rejected) return false;
    if (ipiResult == IpiProfileResult::Ready)
    {
        std::array<std::uint8_t, addressed::kMaxKeysPerPacket> ids{};
        const auto count = std::min<std::size_t>(4, ipiProfile.keys.size());
        for (std::size_t i = 0; i < count; ++i) ids[i] = ipiProfile.keys[i].keyId;
        if (!ProbeAddressedResponse(path, transport, read.value, ids, count, &outRttUs)) return false;
        outProfile = std::move(ipiProfile);
        return true;
    }

    std::array<std::uint16_t, 256> dynamicMap{};
    std::size_t dynamicEntries = 0;
    for (int attempt = 0; attempt < 3; ++attempt)
    {
        // Firmware audit: recent QBZ65/QBZ75/Aurora75 images require explicit
        // IDs here; an empty request does not enumerate the full map.
        // See docs/current/IPI_FIRMWARE_REVERSE_2026-09-14.md before changing framing.
        if (!transport.Send(MakePacket(0x83, 0x00))) break;
        const ULONGLONG deadline = GetTickCount64() + kProbeMapWindowMs;
        std::size_t before = dynamicEntries;
        while (true)
        {
            const ULONGLONG nowMs = GetTickCount64();
            const DWORD remaining = halljoy::monotonic_time::RemainingTimeoutMs(nowMs, deadline);
            if (remaining == 0) break;
            std::array<std::uint8_t, kProtocolReportBytes> packet{};
            if (!ReadNextPayload(read.value, path, remaining, packet)) continue;
            dynamicEntries += ParseMapPacket(packet, dynamicMap);
        }
        if (dynamicEntries == before && attempt > 0) break;
    }

    const std::array<std::uint16_t, 4> probeHids = { 0x1A, 0x04, 0x16, 0x07 }; // W A S D
    std::array<std::uint8_t, addressed::kMaxKeysPerPacket> probeIds{};
    std::size_t probeCount = 0;
    for (const std::uint16_t hid : probeHids)
    {
        const std::uint8_t keyId = FindKeyIdForHid(dynamicMap, hid);
        if (keyId) probeIds[probeCount++] = keyId;
    }
    if (probeCount < 2) return false;
    if (!ProbeAddressedResponse(path, transport, read.value, probeIds, probeCount, &outRttUs)) return false;
    outProfile = BuildProfile(path, dynamicMap, dynamicEntries);
    return !outProfile.keys.empty();
}

bool SamePath(const std::wstring& a, const std::wstring& b)
{
    return _wcsicmp(a.c_str(), b.c_str()) == 0;
}

bool TryClaimCandidate(const HidPath& candidate)
{
    if (!IsFingerprintCandidate(candidate)) return false;
    const bool alreadyOurs = NativeAnalogRouting_IsClaimedBy(
        candidate.path.c_str(), NativeAnalogProtocol::Addressed09402);
    if (NativeAnalogRouting_IsClaimed(candidate.path.c_str()) && !alreadyOurs)
    {
        if (IsTac75Usb(candidate)) SupportLog_Event("tac75.interface_owned", candidate.attrs.ProductID);
        return false;
    }
    // After UAP starts, only a previously proven interface may be re-opened.
    // A newly attached protocol candidate requires restart so ownership can be
    // recalculated before the UAP child enumerates HID paths.
    if (g_routingPrepared.load(std::memory_order_acquire) && !alreadyOurs)
    {
        if (IsTac75Usb(candidate)) SupportLog_Event("tac75.routing_deferred", candidate.attrs.ProductID);
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(g_claimMutex);
        if (g_claim.valid) return SamePath(g_claim.device.path, candidate.path);
    }

    std::lock_guard<std::mutex> probeLock(g_probeMutex);
    {
        std::lock_guard<std::mutex> lock(g_claimMutex);
        if (g_claim.valid) return SamePath(g_claim.device.path, candidate.path);
    }

    SupportLog(L"candidate vid=%04X pid=%04X usage=%04X:%04X in=%u out=%u product=\"%s\"",
        candidate.attrs.VendorID, candidate.attrs.ProductID,
        candidate.usagePage, candidate.usage,
        candidate.caps.InputReportByteLength, candidate.caps.OutputReportByteLength,
        candidate.product.empty() ? L"" : candidate.product.c_str());

    DeviceProfile profile{};
    std::uint32_t rttUs = 0;
    if (!ProbeCandidate(candidate, profile, rttUs))
    {
        SupportLog(L"probe rejected vid=%04X pid=%04X reason=no-valid-94/02-response",
            candidate.attrs.VendorID, candidate.attrs.ProductID);
        return false;
    }

    if (!NativeAnalogRouting_Claim(candidate.attrs.VendorID, candidate.attrs.ProductID,
            candidate.path.c_str(), NativeAnalogProtocol::Addressed09402))
    {
        if (IsTac75Usb(candidate)) SupportLog_Event("tac75.claim_failed", candidate.attrs.ProductID);
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(g_claimMutex);
        if (g_claim.valid) return SamePath(g_claim.device.path, candidate.path);
        g_claim.valid = true;
        g_claim.device = candidate;
        g_claim.profile = profile;
    }
    g_claimedVendorId.store(candidate.attrs.VendorID, std::memory_order_release);
    g_claimedProductId.store(candidate.attrs.ProductID, std::memory_order_release);
    g_claimedInputBytes.store(candidate.caps.InputReportByteLength, std::memory_order_release);
    g_claimedOutputBytes.store(candidate.caps.OutputReportByteLength, std::memory_order_release);
    g_mappedKeys.store(static_cast<std::uint32_t>(profile.keys.size()), std::memory_order_release);
    SupportLog(L"probe accepted vid=%04X pid=%04X profile=%s keys=%u map_entries=%u rtt_us=%u",
        candidate.attrs.VendorID, candidate.attrs.ProductID, profile.source.c_str(),
        static_cast<unsigned>(profile.keys.size()), static_cast<unsigned>(profile.mapEntries), rttUs);
    if (g_wakeEvent) SetEvent(g_wakeEvent);
    return true;
}

bool FindAndClaimCandidate()
{
    const auto candidates = EnumerateCandidates();
    for (const auto& candidate : candidates)
        if (TryClaimCandidate(candidate)) return true;
    return false;
}

bool GetClaimSnapshot(HidPath& path, DeviceProfile& profile)
{
    std::lock_guard<std::mutex> lock(g_claimMutex);
    if (!g_claim.valid) return false;
    path = g_claim.device;
    profile = g_claim.profile;
    return true;
}

void ClearClaimForPath(const std::wstring& path)
{
    std::lock_guard<std::mutex> lock(g_claimMutex);
    if (g_claim.valid && SamePath(g_claim.device.path, path)) g_claim = ClaimState{};
}

// Physical key identity. Catalog models use the BY factory table; a generic
// BY keyboard uses it where it has an entry and its own live code otherwise.
std::uint16_t FactoryHid(const DeviceProfile& profile, const addressed::PollKeyConfig& key) noexcept
{
    if (profile.ipiModel) return ipi::factoryHids[key.keyId];
    if (profile.genericBy) return ipi::factoryHids[key.keyId] ? ipi::factoryHids[key.keyId] : key.hidUsage;
    return key.hidUsage;
}

// The fault path can neutralize a session while its reader is exiting.
struct Tac75SessionEvidence {
    std::atomic<unsigned> active{0}, peak{0}, releases{0};
} g_tac75Evidence;
void ResetPublished(const DeviceProfile* profile = nullptr) noexcept
{
    const auto previousUuid = g_ipiUuid.load(std::memory_order_acquire);
    if (FindTac75(previousUuid))
        SupportLog_Event("tac75.session_end", g_tac75Evidence.releases, SupportLog_Data(g_tac75Evidence.peak));
    g_tac75Evidence.active.store(0);
    g_tac75Evidence.peak.store(0);
    g_tac75Evidence.releases.store(0);
    g_connected.store(false, std::memory_order_release);
    halljoy::native_layout::Clear(g_verifiedLayoutToken.load(std::memory_order_acquire));
    const bool factoryChanged = g_factoryPublication.Clear();
    const bool analogueChanged = g_publication.Clear() || factoryChanged;
    for (auto& v : g_releaseRawByKey) v.store(0, std::memory_order_relaxed);
    for (auto& v : g_bottomRawByKey) v.store(0, std::memory_order_relaxed);
    g_ipiUuid.store(profile && profile->ipiModel ? profile->ipiModel->uuid :
                    profile && profile->genericBy ? profile->uuid : 0, std::memory_order_release);
    g_genericBy.store(profile && profile->genericBy, std::memory_order_release);
    g_verifiedLayoutToken.store(profile && profile->ipiModel
        ? halljoy::layout_identity::Token("ipi-addressed", profile->ipiModel->product) : 0, std::memory_order_release);
    if (profile)
    {
        std::vector<halljoy::native_layout::Key> remaps;
        for (const auto& key : profile->keys)
        {
            if (key.hidUsage && key.hidUsage < ipi::kHidCount)
            {
                g_publication.Bind(key.keyId, key.hidUsage);
            }
            const auto factory = FactoryHid(*profile, key);
            g_factoryPublication.Bind(key.keyId, factory);
            if (profile->ipiModel && factory) remaps.push_back({factory,key.hidUsage});
            if (profile->ipiModel || profile->genericBy)
            {
                const auto c = profile->calibration[key.keyId];
                g_releaseRawByKey[key.keyId].store(c.released, std::memory_order_relaxed);
                g_bottomRawByKey[key.keyId].store(c.bottom, std::memory_order_relaxed);
            }
        }
        const auto& layout = profile->fullLayout.empty() ? remaps : profile->fullLayout;
        if (profile->ipiModel && !layout.empty())
            halljoy::native_layout::Publish(g_verifiedLayoutToken.load(), layout.data(), layout.size());
    }
    g_lastResponseMs.store(0, std::memory_order_release);
    g_connected.store(false, std::memory_order_release);
    if (analogueChanged)
    {
        try { RealtimeLoop_NotifyInputChanged(); }
        catch (...) { OutputDebugStringA("[HallJoy] Addressed neutral notification failed\n"); }
    }
}

float Normalise(std::uint8_t keyId, std::uint16_t raw)
{
    if (g_ipiUuid.load(std::memory_order_acquire)) {
        const auto released = g_releaseRawByKey[keyId].load(std::memory_order_relaxed);
        const auto bottom = g_bottomRawByKey[keyId].load(std::memory_order_relaxed);
#if defined(HALLJOY_RUST_MAPPING)
        return halljoy_addressed_depth(raw, released, bottom, true);
#else
        return ipi::Normalise(raw, {released, bottom}) / 1000.0f;
#endif
    }
    if (!keyId || raw < 500 || raw > 20000) return 0;
    auto& releaseAtomic = g_releaseRawByKey[keyId];
    auto& bottomAtomic = g_bottomRawByKey[keyId];
    std::uint16_t released = releaseAtomic.load(std::memory_order_relaxed);
    std::uint16_t bottom = bottomAtomic.load(std::memory_order_relaxed);
#if defined(HALLJOY_RUST_MAPPING)
    const auto oldTop = released, oldEnd = bottom;
    const auto value = halljoy_addressed_legacy_v1(raw, &released, &bottom);
    if (released != oldTop) releaseAtomic.store(released, std::memory_order_relaxed);
    if (bottom != oldEnd) bottomAtomic.store(bottom, std::memory_order_relaxed);
    return value;
#else
    if (!released) { released = raw; releaseAtomic.store(released, std::memory_order_relaxed); }
    if (!bottom)
    {
        bottom = released > 8400 ? static_cast<std::uint16_t>(released - 8400) : 500;
        bottomAtomic.store(bottom, std::memory_order_relaxed);
    }
    if (raw > released && raw < 20000) { released = raw; releaseAtomic.store(raw, std::memory_order_relaxed); }
    if (raw < bottom && raw > 500) { bottom = raw; bottomAtomic.store(raw, std::memory_order_relaxed); }
    if (released <= bottom + 256 || raw >= released) return 0;
    const std::uint32_t den = released - bottom;
    std::uint16_t milli = static_cast<std::uint16_t>(std::min<std::uint32_t>(1000,
        ((released - raw) * 1000u + den / 2u) / den));
    return milli < 8 ? 0.0f : milli / 1000.0f;
#endif
}

void PushTrace(const addressed::PollPlan& plan, std::uint64_t sendUs, std::uint64_t receiveUs,
               std::uint32_t rttUs, std::uint8_t result,
               const std::array<std::uint16_t, addressed::kMaxKeysPerPacket>* raw = nullptr,
               const std::array<std::uint16_t, addressed::kMaxKeysPerPacket>* milli = nullptr)
{
    std::lock_guard<std::mutex> lock(g_sessionMutex);
    auto& t = g_trace[g_traceNext++ % g_trace.size()];
    t = TraceRecord{};
    t.sendUs = sendUs;
    t.receiveUs = receiveUs;
    t.rttUs = rttUs;
    t.count = static_cast<std::uint8_t>(plan.count);
    t.result = result;
    t.ids = plan.keyIds;
    if (raw) t.raw = *raw;
    if (milli) t.milli = *milli;
}

void DumpTrace(const wchar_t* reason)
{
#if defined(HALLJOY_DIAGNOSTIC)
    const ULONGLONG now = GetTickCount64();
    if (now - g_lastTraceDumpMs < 10000) return;
    g_lastTraceDumpMs = now;
    const std::wstring path = PathNearExe(L"HallJoyAddressedAnalogTrace.log");
    HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS,
                              FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return;
    char line[512]{};
    int n = _snprintf_s(line, _countof(line), _TRUNCATE, "reason=%ls\r\n", reason ? reason : L"unknown");
    DWORD written = 0;
    WriteFile(file, line, static_cast<DWORD>(std::max(0, n)), &written, nullptr);
    std::lock_guard<std::mutex> lock(g_sessionMutex);
    for (std::size_t k = 0; k < g_trace.size(); ++k)
    {
        const auto& t = g_trace[(g_traceNext + k) % g_trace.size()];
        if (!t.sendUs) continue;
        n = _snprintf_s(line, _countof(line), _TRUNCATE,
            "send_us=%llu recv_us=%llu rtt_us=%u result=%u count=%u values=",
            static_cast<unsigned long long>(t.sendUs), static_cast<unsigned long long>(t.receiveUs),
            t.rttUs, t.result, t.count);
        std::string s(line, static_cast<std::size_t>(std::max(0, n)));
        for (std::size_t i = 0; i < t.count; ++i)
        {
            char item[48]{};
            _snprintf_s(item, _countof(item), _TRUNCATE, "%s%02X:%u/%u",
                i ? "," : "", t.ids[i], t.raw[i], t.milli[i]);
            s += item;
        }
        s += "\r\n";
        WriteFile(file, s.data(), static_cast<DWORD>(s.size()), &written, nullptr);
    }
    CloseHandle(file);
    SupportLog(L"anomaly trace saved reason=%s path=%s", reason, path.c_str());
#else
    (void)reason;
#endif
}

void RegisterReaderHandle(HANDLE handle)
{
    std::lock_guard<std::mutex> lock(g_readerHandleMutex);
    g_readerHandle = handle;
}

void ReleaseReaderHandle(HANDLE handle)
{
    bool closeHandle = false;
    {
        std::lock_guard<std::mutex> lock(g_readerHandleMutex);
        if (g_readerHandle == handle)
        {
            g_readerHandle = INVALID_HANDLE_VALUE;
            closeHandle = true;
        }
    }
    if (closeHandle && handle && handle != INVALID_HANDLE_VALUE)
        CloseHandle(handle);
    if (g_readerExitEvent)
        SetEvent(g_readerExitEvent);
}

class ScopedRegisteredReaderHandle
{
public:
    explicit ScopedRegisteredReaderHandle(HANDLE handle) noexcept : handle_(handle) {}
    ~ScopedRegisteredReaderHandle() noexcept { ReleaseReaderHandle(handle_); }
    ScopedRegisteredReaderHandle(const ScopedRegisteredReaderHandle&) = delete;
    ScopedRegisteredReaderHandle& operator=(const ScopedRegisteredReaderHandle&) = delete;

private:
    HANDLE handle_ = INVALID_HANDLE_VALUE;
};

void CancelReaderIo()
{
    std::lock_guard<std::mutex> lock(g_readerHandleMutex);
    if (g_readerHandle && g_readerHandle != INVALID_HANDLE_VALUE)
        CancelIoEx(g_readerHandle, nullptr);
}

bool ReaderHandleIsRegistered()
{
    std::lock_guard<std::mutex> lock(g_readerHandleMutex);
    return g_readerHandle && g_readerHandle != INVALID_HANDLE_VALUE;
}

void RecordRtt(std::uint32_t rtt)
{
    g_stats.rtt[g_stats.rttNext++ % g_stats.rtt.size()] = rtt;
    g_stats.rttCount = std::min(g_stats.rttCount + 1, g_stats.rtt.size());
}

void PublishResponse(const std::uint8_t* data, std::size_t size, std::uint64_t receiveUs)
{
    const std::uint8_t* packet = FindPayload64(data, size);
    if (!packet || packet[0] != 0x09 || packet[1] != 0x94 || packet[2] != 0x02) return;
    const std::uint16_t payloadBytes = static_cast<std::uint16_t>(packet[6]) |
        (static_cast<std::uint16_t>(packet[7]) << 8);
    if (!payloadBytes || payloadBytes > 54 || payloadBytes % 6)
    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        ++g_stats.invalidResponses;
        return;
    }

    std::uint64_t sendUs = 0;
    addressed::PollPlan plan{};
    {
        std::lock_guard<std::mutex> lock(g_sessionMutex);
        sendUs = g_pendingSendUs;
        plan = g_pendingPlan;
    }
    if (!sendUs || !plan.count)
    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        ++g_stats.lateResponses;
        return;
    }
    if (payloadBytes / 6 != plan.count)
    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        ++g_stats.invalidResponses;
        return;
    }

#if defined(HALLJOY_RUST_MAPPING)
    static_assert(ipi::kBatchKeys == addressed::kMaxKeysPerPacket);
    std::array<HallJoyAddressedSample, ipi::kBatchKeys> decoded{};
    if (!halljoy_addressed_samples(packet, plan.keyIds.data(), plan.count,
                                   g_ipiUuid.load(std::memory_order_acquire) != 0, decoded.data()))
    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        ++g_stats.invalidResponses;
        return;
    }
#else
    if (g_ipiUuid.load(std::memory_order_acquire))
    {
        ipi::Frame frame{};
        std::copy(packet, packet + frame.size(), frame.begin());
        std::array<ipi::Sample, ipi::kBatchKeys> samples{};
        if (!ipi::Samples(frame, plan.keyIds.data(), plan.count, samples))
        {
            std::lock_guard<std::mutex> statsLock(g_statsMutex);
            ++g_stats.invalidResponses;
            return;
        }
    }
    std::array<bool, 256> expected{};
    std::array<bool, 256> seen{};
    for (std::size_t i = 0; i < plan.count; ++i) expected[plan.keyIds[i]] = true;
    for (std::uint16_t off = 0; off + 5 < payloadBytes; off += 6)
    {
        const std::uint8_t keyId = packet[8 + off];
        if (!expected[keyId] || seen[keyId])
        {
            std::lock_guard<std::mutex> statsLock(g_statsMutex);
            ++g_stats.invalidResponses;
            return;
        }
        seen[keyId] = true;
    }
#endif

    {
        std::lock_guard<std::mutex> lock(g_sessionMutex);
        if (g_pendingSendUs != sendUs)
        {
            std::lock_guard<std::mutex> statsLock(g_statsMutex);
            ++g_stats.lateResponses;
            return;
        }
        g_pendingSendUs = 0;
    }

    const std::uint32_t rtt = receiveUs >= sendUs
        ? static_cast<std::uint32_t>(std::min<std::uint64_t>(0xffffffffu, receiveUs - sendUs)) : 0;
    const ULONGLONG nowMs = GetTickCount64();
    const auto uuid = g_ipiUuid.load(std::memory_order_acquire);
    const bool tac75 = FindTac75(uuid) != nullptr;
    std::array<std::uint16_t, addressed::kMaxKeysPerPacket> rawValues{};
    std::array<std::uint16_t, addressed::kMaxKeysPerPacket> milliValues{};
    bool analogueChanged = false;

#if defined(HALLJOY_RUST_MAPPING)
    for (std::size_t sampleIndex = 0; sampleIndex < plan.count; ++sampleIndex)
    {
        const std::uint8_t keyId = decoded[sampleIndex].key;
        const std::uint16_t raw = decoded[sampleIndex].raw;
#else
    for (std::uint16_t off = 0; off + 5 < payloadBytes; off += 6)
    {
        const std::uint8_t keyId = packet[8 + off];
        const std::uint16_t raw = static_cast<std::uint16_t>(
            (static_cast<std::uint16_t>(packet[9 + off] & 0x7Fu) << 8) | packet[10 + off]);
#endif
        std::uint16_t hid = 0;
        {
            std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
            if (g_scheduler) hid = g_scheduler->HidForKeyId(keyId);
        }
        const auto depth = Normalise(keyId, raw);
        const auto milli = static_cast<std::uint16_t>(depth * 1000.0f + 0.5f);
        if (tac75)
        {
            const bool wasPressed = g_factoryPublication.PhysicalDepth(keyId) != 0;
            if (depth > 0 && !wasPressed)
            {
                const unsigned active = ++g_tac75Evidence.active;
                if (active > g_tac75Evidence.peak.load())
                {
                    g_tac75Evidence.peak.store(active);
                    SupportLog_Event("tac75.multikey_peak", active);
                }
            }
            else if (depth == 0 && wasPressed)
            {
                if (g_tac75Evidence.active.load()) --g_tac75Evidence.active;
                const auto releases = ++g_tac75Evidence.releases;
                if (!(releases & (releases - 1))) SupportLog_Event("tac75.releases", releases);
            }
        }
        analogueChanged = g_factoryPublication.PublishDepth(keyId, depth, nowMs) || analogueChanged;
        if (hid && hid < ipi::kHidCount)
        {
            const bool changed = g_publication.PublishDepth(keyId, depth, nowMs);
            analogueChanged = analogueChanged || changed;
        }
        {
            std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
            if (g_scheduler) g_scheduler->OnSample(keyId, raw, milli, receiveUs);
        }
        for (std::size_t i = 0; i < plan.count; ++i)
            if (plan.keyIds[i] == keyId) { rawValues[i] = raw; milliValues[i] = milli; break; }
    }

    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        ++g_stats.responses;
        if (rtt) RecordRtt(rtt);
    }
    g_lastResponseMs.store(nowMs, std::memory_order_release);
    if (tac75 && !g_connected.load(std::memory_order_acquire))
        SupportLog_Event("tac75.first_sample", uuid, SupportLog_Data(plan.count));
    g_connected.store(true, std::memory_order_release);
    g_pollSuccess.fetch_add(1, std::memory_order_relaxed);
    if (analogueChanged) RealtimeLoop_NotifyInputChanged();
    PushTrace(plan, sendUs, receiveUs, rtt, 1, &rawValues, &milliValues);
    if (g_responseEvent) SetEvent(g_responseEvent);
}

std::uint32_t ReaderLoopBody(const HidPath* path)
{
    if (!path)
    {
        if (g_readerExitEvent) SetEvent(g_readerExitEvent);
        return 0u;
    }
    auto opened = OpenPath(path->path, GENERIC_READ | GENERIC_WRITE, true);
    if (!opened) opened = OpenPath(path->path, GENERIC_READ, true);
    if (!opened)
    {
        if (g_readerExitEvent) SetEvent(g_readerExitEvent);
        return 0u;
    }

    // The reader generation exclusively owns and closes this HID handle. Other
    // threads may only request cancellation; buffer/OVERLAPPED/event lifetimes
    // remain on this stack until CancelAndDrain confirms completion.
    HANDLE handle = opened.value;
    opened.value = INVALID_HANDLE_VALUE;
    RegisterReaderHandle(handle);
    ScopedRegisteredReaderHandle registeredHandle(handle);
    if (!HidD_SetNumInputBuffers(handle, 128))
        SupportLog(L"reader input-buffer tuning unavailable err=%lu", GetLastError());
    std::vector<std::uint8_t> buffer(
        std::max<std::size_t>(kProtocolReportBytes, path->caps.InputReportByteLength), 0);

    while (!g_stop.load(std::memory_order_acquire) && !g_deviceChanged.load(std::memory_order_acquire))
    {
        HidIoOperation operation(handle);
        DWORD error = ERROR_SUCCESS;
        const auto start = operation.StartRead(buffer.data(), static_cast<DWORD>(buffer.size()), &error);
        if (start == HidIoOperation::StartResult::Failed)
        {
            if (error == ERROR_INVALID_HANDLE || error == ERROR_DEVICE_NOT_CONNECTED ||
                error == ERROR_OPERATION_ABORTED)
                break;
            Sleep(10);
            continue;
        }
        DWORD transferred = 0;
        bool ok = false;
        if (start == HidIoOperation::StartResult::Completed)
            ok = operation.Finish(&transferred, &error, false);
        else
        {
            const DWORD wait = operation.Wait(kReadWaitMs);
            if (wait == WAIT_OBJECT_0)
                ok = operation.Finish(&transferred, &error, false);
            else
            {
                operation.CancelAndDrain(&transferred, &error);
                if (g_stop.load(std::memory_order_acquire) ||
                    g_deviceChanged.load(std::memory_order_acquire) ||
                    error == ERROR_INVALID_HANDLE || error == ERROR_DEVICE_NOT_CONNECTED)
                    break;
                continue;
            }
        }
        if (ok && transferred &&
            !g_stop.load(std::memory_order_acquire) &&
            !g_deviceChanged.load(std::memory_order_acquire))
            PublishResponse(buffer.data(), transferred, NowUs());
        else if (error == ERROR_INVALID_HANDLE || error == ERROR_DEVICE_NOT_CONNECTED ||
            error == ERROR_OPERATION_ABORTED)
            break;
    }

    return 0u;
}

void AddressedReaderOnFault(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_readerFaultRecord = record;
    g_readerFaultKind.store(record.kind, std::memory_order_release);
    g_deviceChanged.store(true, std::memory_order_release);
    ResetPublished();
    StabilityTrace_WriteCritical(L"ERROR", L"addressed.reader", L"worker.fault",
        L"kind=%u neutralized=1", static_cast<unsigned>(record.kind));
    OutputDebugStringA("[HallJoy] Addressed reader exception: ");
    OutputDebugStringA(record.message[0] ? record.message : "unknown");
    OutputDebugStringA("\n");
}

void AddressedReaderOnCompletion(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    if (g_readerExitEvent) SetEvent(g_readerExitEvent);
    StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
        L"addressed.reader", L"worker.exit", L"fault_kind=%u", static_cast<unsigned>(record.kind));
}

void AddressedReaderEntry(const HidPath* path) noexcept
{
    StabilityTrace_Write(L"INFO", L"addressed.reader", L"worker.start");
    (void)halljoy::worker::RunWorkerEntryBarrier(
        [path] { return ReaderLoopBody(path); },
        AddressedReaderOnFault,
        AddressedReaderOnCompletion,
        0xE0520004u);
}

void RefreshBindings(const DeviceProfile& profile)
{
    std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
    if (!g_scheduler) return;
    const bool remapped=halljoy::native_layout::UsesRemapping(g_verifiedLayoutToken.load());
    for (const auto& key : profile.keys) {
        const auto hid=(profile.ipiModel || profile.genericBy) && !remapped ? FactoryHid(profile,key) : key.hidUsage;
        g_scheduler->SetPhysicalBound(key.keyId,hid && Bindings_IsHidBound(hid));
    }
}

void LogSummary(std::uint64_t windowStartUs, std::uint64_t nowUs, const SessionStats& before)
{
    SessionStats current{};
    {
        std::lock_guard<std::mutex> statsLock(g_statsMutex);
        current = g_stats;
    }
    const double seconds = std::max(0.001, static_cast<double>(nowUs - windowStartUs) / 1000000.0);
    std::vector<std::uint32_t> rtt;
    rtt.reserve(current.rttCount);
    for (std::size_t i = 0; i < current.rttCount; ++i) rtt.push_back(current.rtt[i]);
    std::sort(rtt.begin(), rtt.end());
    auto pct = [&](double p) -> std::uint32_t {
        if (rtt.empty()) return 0;
        const std::size_t last = rtt.size() - 1;
        const double scaled = p * static_cast<double>(last);
        const std::size_t index = std::min(last, static_cast<std::size_t>(scaled));
        return rtt[index];
    };
    addressed::PollSchedulerStats sched{};
    {
        std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
        if (g_scheduler) sched = g_scheduler->GetStats(nowUs);
    }
    const std::uint64_t sent = current.sent - before.sent;
    const std::uint64_t recv = current.responses - before.responses;
    const std::uint64_t boundSlots = current.classBound - before.classBound;
    const std::uint64_t liveSlots = current.classLive - before.classLive;
    const std::uint64_t backgroundSlots = current.classBackground - before.classBackground;
    const double pps = static_cast<double>(recv) / seconds;
    const double boundHz = sched.boundCount ? static_cast<double>(boundSlots) / seconds / sched.boundCount : 0.0;
    const std::uint32_t liveCount = sched.movingCount + sched.activeCount + sched.recentCount;
    const double liveHz = liveCount ? static_cast<double>(liveSlots) / seconds / liveCount : 0.0;
    const double backgroundHz = sched.backgroundCount
        ? static_cast<double>(backgroundSlots) / seconds / sched.backgroundCount : 0.0;

    SupportLog(L"pps=%.1f sent=%llu recv=%llu timeout=%llu recovered=%llu late=%llu fail=%llu invalid=%llu miss_peak=%u rtt_us=%u/%u/%u keys=%u/%u/%u/%u/%u hz=%.1f/%.1f/%.1f age_us=%llu/%llu/%llu missed=%llu",
        pps, static_cast<unsigned long long>(sent), static_cast<unsigned long long>(recv),
        static_cast<unsigned long long>(current.timeouts - before.timeouts),
        static_cast<unsigned long long>(current.recoveredMisses - before.recoveredMisses),
        static_cast<unsigned long long>(current.lateResponses - before.lateResponses),
        static_cast<unsigned long long>(current.writeFailures - before.writeFailures),
        static_cast<unsigned long long>(current.invalidResponses - before.invalidResponses),
        current.consecutiveMissPeak,
        pct(0.50), pct(0.95), pct(0.99),
        sched.boundCount, sched.movingCount, sched.activeCount, sched.recentCount, sched.backgroundCount,
        boundHz, liveHz, backgroundHz,
        static_cast<unsigned long long>(sched.maxBoundAgeUs),
        static_cast<unsigned long long>(sched.maxActiveAgeUs),
        static_cast<unsigned long long>(sched.maxBackgroundAgeUs),
        static_cast<unsigned long long>(sched.deadlineMisses));

    DebugLog_WriteBuffered(L"[addressed] pps=%.1f sent=%llu recv=%llu timeout=%llu recovered=%llu late=%llu invalid=%llu",
        pps, static_cast<unsigned long long>(sent), static_cast<unsigned long long>(recv),
        static_cast<unsigned long long>(current.timeouts - before.timeouts),
        static_cast<unsigned long long>(current.recoveredMisses - before.recoveredMisses),
        static_cast<unsigned long long>(current.lateResponses - before.lateResponses),
        static_cast<unsigned long long>(current.invalidResponses - before.invalidResponses));

    if (FindTac75(g_ipiUuid.load()))
    {
        char line[176]{};
        _snprintf_s(line,_TRUNCATE,
            "evidence.tac75.poll ok=%llu timeouts=%llu invalid=%llu write_failures=%llu",
            static_cast<unsigned long long>(current.responses),
            static_cast<unsigned long long>(current.timeouts),
            static_cast<unsigned long long>(current.invalidResponses),
            static_cast<unsigned long long>(current.writeFailures));
        SupportLog_Evidence(line,false);
    }
    if (current.invalidResponses > before.invalidResponses) DumpTrace(L"invalid addressed response");
    else if (sched.maxBoundAgeUs > 20000 || sched.maxActiveAgeUs > 40000 || sched.maxBackgroundAgeUs > 150000)
        DumpTrace(L"scheduler age anomaly");
}

bool RunSession(const HidPath& path, const DeviceProfile& profile)
{
    ResetPublished(&profile);
    auto scheduler = std::make_unique<addressed::PollScheduler>(
        profile.keys.data(), profile.keys.size());
    std::thread reader;
    try
    {
        scheduler->Reset(NowUs());
        {
            std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
            g_scheduler = scheduler.get();
        }
        {
            std::lock_guard<std::mutex> lock(g_sessionMutex);
            g_pendingSendUs = 0;
            g_trace = {};
            g_traceNext = 0;
        }
        {
            std::lock_guard<std::mutex> statsLock(g_statsMutex);
            g_stats = SessionStats{};
        }

        Transport transport(path);
        g_readerFaultRecord = {};
        g_readerFaultKind.store(halljoy::worker::WorkerExceptionKind::None,
            std::memory_order_release);
        if (g_readerExitEvent) ResetEvent(g_readerExitEvent);
        reader = std::thread(AddressedReaderEntry, &path);
        transport.Send(MakePacket(0x98, 0x02));
        SupportLog(L"session start vid=%04X pid=%04X profile=%s keys=%u",
            path.attrs.VendorID, path.attrs.ProductID, profile.source.c_str(), static_cast<unsigned>(profile.keys.size()));

        ULONGLONG lastBindMs = 0;
        ULONGLONG lastSummaryMs = GetTickCount64();
        std::uint64_t summaryStartUs = NowUs();
        SessionStats summaryBefore{};
        bool ok = true;
        std::uint32_t consecutiveMisses = 0;
        std::uint64_t lastGoodResponseUs = NowUs();

        while (!g_stop.load(std::memory_order_acquire) && !g_deviceChanged.load(std::memory_order_acquire))
        {
            const ULONGLONG nowMs = GetTickCount64();
            if (nowMs - lastBindMs >= kBindingRefreshMs) { RefreshBindings(profile); lastBindMs = nowMs; }
            const std::uint64_t sendUs = NowUs();
            addressed::PollPlan plan{};
            {
                std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
                plan = scheduler->BuildPlan(sendUs);
            }
            if (!plan.count) { Sleep(1); continue; }
            const auto packet = MakePollPacket(plan);
            if (g_responseEvent) ResetEvent(g_responseEvent);
            {
                std::lock_guard<std::mutex> lock(g_sessionMutex);
                g_pendingSendUs = sendUs;
                g_pendingPlan = plan;
            }
            g_pollAttempts.fetch_add(1, std::memory_order_relaxed);
            {
                std::lock_guard<std::mutex> statsLock(g_statsMutex);
                ++g_stats.sent;
                for (std::size_t i = 0; i < plan.count; ++i)
                {
                    switch (plan.classes[i])
                    {
                    case addressed::PollClass::Bound: ++g_stats.classBound; break;
                    case addressed::PollClass::Background: ++g_stats.classBackground; break;
                    default: ++g_stats.classLive; break;
                    }
                }
            }
            if (!transport.Send(packet))
            {
                g_pollFail.fetch_add(1, std::memory_order_relaxed);
                { std::lock_guard<std::mutex> statsLock(g_statsMutex); ++g_stats.writeFailures; }
                PushTrace(plan, sendUs, 0, 0, 3);
                DumpTrace(L"write failure");
                ok = false;
                break;
            }
            const DWORD wait = WaitForSingleObject(g_responseEvent, kResponseTimeoutMs);
            bool received = wait == WAIT_OBJECT_0;
            if (!received)
            {
                const DWORD late = WaitForSingleObject(g_responseEvent, kLateResponseWindowMs);
                received = late == WAIT_OBJECT_0;
            }

            if (received)
            {
                if (consecutiveMisses)
                {
                    std::lock_guard<std::mutex> statsLock(g_statsMutex);
                    g_stats.recoveredMisses += consecutiveMisses;
                }
                consecutiveMisses = 0;
                lastGoodResponseUs = NowUs();
            }
            else
            {
                g_pollFail.fetch_add(1, std::memory_order_relaxed);
                ++consecutiveMisses;
                {
                    std::lock_guard<std::mutex> statsLock(g_statsMutex);
                    ++g_stats.timeouts;
                    g_stats.consecutiveMissPeak = std::max(g_stats.consecutiveMissPeak, consecutiveMisses);
                }
                {
                    // Make a late reply harmless. The next request will install a
                    // new token; PublishResponse counts an old reply as late rather
                    // than corrupting or terminating the session.
                    std::lock_guard<std::mutex> lock(g_sessionMutex);
                    if (g_pendingSendUs == sendUs)
                        g_pendingSendUs = 0;
                }
                PushTrace(plan, sendUs, 0, 0, 2);

                const std::uint64_t nowUs = NowUs();
                if (consecutiveMisses >= kMaxConsecutiveResponseMisses ||
                    nowUs - lastGoodResponseUs >= kMaxNoResponseUs)
                {
                    SupportLog(L"response recovery exhausted consecutive=%u no_response_ms=%llu",
                        consecutiveMisses,
                        static_cast<unsigned long long>((nowUs - lastGoodResponseUs) / 1000ull));
                    DumpTrace(L"addressed response recovery exhausted");
                    ok = false;
                    break;
                }
                continue;
            }
            if (nowMs - lastSummaryMs >= kSummaryMs)
            {
                LogSummary(summaryStartUs, NowUs(), summaryBefore);
                { std::lock_guard<std::mutex> statsLock(g_statsMutex); summaryBefore = g_stats; }
                summaryStartUs = NowUs();
                lastSummaryMs = nowMs;
            }
        }

        g_deviceChanged.store(true, std::memory_order_release);
        CancelReaderIo();
        if (g_readerExitEvent && WaitForSingleObject(g_readerExitEvent, kReaderStopWaitMs) != WAIT_OBJECT_0)
        {
            SupportLog(L"reader cancellation reap delayed; preserving reader-owned HID resources");
            StabilityTrace_WriteCritical(L"ERROR", L"addressed.reader", L"cancellation_reap_delayed",
                L"phase=normal_cleanup owner=reader resources_retained=1");
        }
        // This join is deliberately inside the main worker. If the kernel never
        // reaps the cancelled request, the externally visible main-worker wait
        // times out while this stack and every reader-owned resource stay alive.
        if (reader.joinable()) reader.join();
        {
            std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
            g_scheduler = nullptr;
        }
        {
            std::lock_guard<std::mutex> lock(g_sessionMutex);
            g_pendingSendUs = 0;
        }
        ResetPublished();
        SupportLog(L"session end vid=%04X pid=%04X ok=%d", path.attrs.VendorID, path.attrs.ProductID, ok ? 1 : 0);
        return ok;
    }
    catch (...)
    {
        // A joinable std::thread must be reaped before stack unwinding reaches
        // its destructor. Otherwise an allocation/logging exception in the
        // session owner would bypass the outer worker barrier via std::terminate.
        g_deviceChanged.store(true, std::memory_order_release);
        CancelReaderIo();
        if (g_readerExitEvent && WaitForSingleObject(g_readerExitEvent, kReaderStopWaitMs) != WAIT_OBJECT_0)
        {
            StabilityTrace_WriteCritical(L"ERROR", L"addressed.reader", L"cancellation_reap_delayed",
                L"phase=exception_cleanup owner=reader resources_retained=1");
        }
        if (reader.joinable()) reader.join();
        {
            std::lock_guard<std::mutex> schedulerLock(g_schedulerMutex);
            g_scheduler = nullptr;
        }
        {
            std::lock_guard<std::mutex> lock(g_sessionMutex);
            g_pendingSendUs = 0;
        }
        ResetPublished();
        throw;
    }
}

std::uint32_t AddressedWorkerBody()
{
    const HANDLE wakeEvent = g_wakeEvent;
    if (!wakeEvent)
        throw std::runtime_error("Addressed worker started without wake event");
#if defined(HALLJOY_ANALOG_SIMULATOR)
    if (InjectStopTimeout())
    {
        StabilityTrace_Write(L"INFO", L"addressed", L"test.start", L"simulator_only=1");
        while (!g_stop.load(std::memory_order_acquire))
            WaitForSingleObject(wakeEvent, 100);
        StabilityTrace_Write(L"WARN", L"addressed", L"test.stop_timeout.injected",
            L"simulator_only=1");
        Sleep(INFINITE);
    }
#endif

    while (!g_stop.load(std::memory_order_acquire))
    {
        g_deviceChanged.store(false, std::memory_order_release);
        HidPath path{};
        DeviceProfile profile{};
        if (!GetClaimSnapshot(path, profile))
        {
            FindAndClaimCandidate();
            if (!GetClaimSnapshot(path, profile))
            {
                ResetPublished();
                WaitForSingleObject(wakeEvent, 5000);
                ResetEvent(wakeEvent);
                continue;
            }
        }
        RunSession(path, profile);
        ClearClaimForPath(path.path);
        if (!g_stop.load(std::memory_order_acquire))
        {
            WaitForSingleObject(wakeEvent, 500);
            ResetEvent(wakeEvent);
        }
    }
    ResetPublished();
    g_running.store(false, std::memory_order_release);
    return 0u;
}

void AddressedWorkerOnFault(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_workerFaultRecord = record;
    g_workerFaultKind.store(record.kind, std::memory_order_release);
    g_stop.store(true, std::memory_order_release);
    g_deviceChanged.store(true, std::memory_order_release);
    ResetPublished();
    if (g_wakeEvent) SetEvent(g_wakeEvent);
    StabilityTrace_WriteCritical(L"ERROR", L"addressed", L"worker.fault",
        L"kind=%u neutralized=1", static_cast<unsigned>(record.kind));
    OutputDebugStringA("[HallJoy] Addressed worker exception: ");
    OutputDebugStringA(record.message[0] ? record.message : "unknown");
    OutputDebugStringA("\n");
}

void AddressedWorkerOnCompletion(
    const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_running.store(false, std::memory_order_release);
    g_workerExited.store(true, std::memory_order_release);
    StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
        L"addressed", L"worker.exit", L"fault_kind=%u", static_cast<unsigned>(record.kind));
}

unsigned __stdcall AddressedWorkerEntry(void*) noexcept
{
    StabilityTrace_Write(L"INFO", L"addressed", L"worker.start");
    return static_cast<unsigned>(halljoy::worker::RunWorkerEntryBarrier(
        [] { return AddressedWorkerBody(); },
        AddressedWorkerOnFault,
        AddressedWorkerOnCompletion,
        0xE0520005u));
}
} // namespace

bool AddressedAnalog_PrepareProtocolRouting()
{
    if (g_routingPrepared.load(std::memory_order_acquire))
    {
        // Resume resets routing claims. Keep the proven claim only while the
        // routing registry still holds it; otherwise drop the stale claim
        // (the worker is stopped between generations) and prove again.
        HidPath retained{};
        DeviceProfile retainedProfile{};
        if (GetClaimSnapshot(retained, retainedProfile) &&
            NativeAnalogRouting_IsClaimedBy(retained.path.c_str(), NativeAnalogProtocol::Addressed09402))
            return g_claimedProductId.load(std::memory_order_acquire) != 0;
        if (GetClaimSnapshot(retained, retainedProfile)) ClearClaimForPath(retained.path);
        g_claimedProductId.store(0, std::memory_order_release);
        g_routingPrepared.store(false, std::memory_order_release);
    }
    QueryPerformanceFrequency(&g_qpcFreq);
    QueryPerformanceCounter(&g_qpcStart);
    const bool found = FindAndClaimCandidate();
    g_routingPrepared.store(true, std::memory_order_release);
    return found;
}

bool AddressedAnalog_Start()
{
    std::lock_guard<std::mutex> serviceLock(g_serviceMutex);
    const bool injectStopTimeout = InjectStopTimeout();
    if (!injectStopTimeout && !AddressedAnalog_PrepareProtocolRouting()) return false;
    if (g_threadHandle)
        return g_running.load(std::memory_order_acquire);
    bool expected = false;
    if (!g_running.compare_exchange_strong(expected, true, std::memory_order_acq_rel)) return true;

    g_workerFaultRecord = {};
    g_workerFaultKind.store(halljoy::worker::WorkerExceptionKind::None,
        std::memory_order_release);
    g_readerFaultRecord = {};
    g_readerFaultKind.store(halljoy::worker::WorkerExceptionKind::None,
        std::memory_order_release);
    g_workerExited.store(false, std::memory_order_release);
    g_stop.store(false, std::memory_order_release);
    g_deviceChanged.store(false, std::memory_order_release);
    QueryPerformanceFrequency(&g_qpcFreq);
    QueryPerformanceCounter(&g_qpcStart);
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        g_wakeEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        g_responseEvent = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        g_readerExitEvent = CreateEventW(nullptr, TRUE, TRUE, nullptr);
        if (!g_wakeEvent || !g_responseEvent || !g_readerExitEvent)
        {
            if (g_wakeEvent) CloseHandle(g_wakeEvent);
            if (g_responseEvent) CloseHandle(g_responseEvent);
            if (g_readerExitEvent) CloseHandle(g_readerExitEvent);
            g_wakeEvent = g_responseEvent = g_readerExitEvent = nullptr;
            g_workerExited.store(true, std::memory_order_release);
            g_running.store(false, std::memory_order_release);
            StabilityTrace_WriteCritical(L"ERROR", L"addressed", L"start.failed", L"stage=create_events");
            return false;
        }
    }

    // The startup routing pass already proved and reserved the device before UAP.
    unsigned threadId = 0;
    const uintptr_t thread = _beginthreadex(
        nullptr, 0, AddressedWorkerEntry, nullptr, 0, &threadId);
    if (thread == 0)
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) CloseHandle(g_wakeEvent);
        if (g_responseEvent) CloseHandle(g_responseEvent);
        if (g_readerExitEvent) CloseHandle(g_readerExitEvent);
        g_wakeEvent = g_responseEvent = g_readerExitEvent = nullptr;
        g_workerExited.store(true, std::memory_order_release);
        g_running.store(false, std::memory_order_release);
        StabilityTrace_WriteCritical(L"ERROR", L"addressed", L"start.failed", L"stage=create_thread");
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
        if (g_responseEvent) CloseHandle(g_responseEvent);
        if (g_readerExitEvent) CloseHandle(g_readerExitEvent);
        g_wakeEvent = g_responseEvent = g_readerExitEvent = nullptr;
        g_running.store(false, std::memory_order_release);
        StabilityTrace_WriteCritical(L"ERROR", L"addressed", L"start.failed", L"stage=worker_early_exit");
        return false;
    }
    StabilityTrace_Write(L"INFO", L"addressed", L"start.ok", L"thread_id=%u", threadId);
    return true;
}

halljoy::lifecycle::StopResult AddressedAnalog_StopGeneration(
    halljoy::lifecycle::GenerationId generation)
{
    std::lock_guard<std::mutex> serviceLock(g_serviceMutex);
    if (!g_threadHandle)
        return NativeAnalogBackendStopJoined(generation);
    StabilityTrace_Write(L"INFO", L"addressed", L"stop.begin", L"worker_handle=1");
    g_stop.store(true, std::memory_order_release);
    g_deviceChanged.store(true, std::memory_order_release);
    ResetPublished();
    {
        std::lock_guard<std::mutex> signalLock(g_signalMutex);
        if (g_wakeEvent) SetEvent(g_wakeEvent);
        if (g_responseEvent) SetEvent(g_responseEvent);
    }
    CancelReaderIo();

    const DWORD wait = WaitForSingleObject(g_threadHandle, kStopJoinTimeoutMs);
    if (wait != WAIT_OBJECT_0)
    {
        const DWORD error = wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError();
        StabilityTrace_WriteCritical(L"ERROR", L"addressed", L"stop.incomplete",
            L"wait=%lu native_error=%lu thread_handle_retained=1 signal_handles_retained=1 reader_handle_retained=%d restart_blocked=1",
            static_cast<unsigned long>(wait), static_cast<unsigned long>(error),
            ReaderHandleIsRegistered() ? 1 : 0);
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
        if (g_responseEvent) CloseHandle(g_responseEvent);
        if (g_readerExitEvent) CloseHandle(g_readerExitEvent);
        g_wakeEvent = g_responseEvent = g_readerExitEvent = nullptr;
    }
    {
        std::lock_guard<std::mutex> lock(g_claimMutex);
        g_claim = ClaimState{};
    }
    g_running.store(false, std::memory_order_release);
    StabilityTrace_Write(L"INFO", L"addressed", L"neutralized", L"reason=stop");
    StabilityTrace_Write(L"INFO", L"addressed", L"stop.joined");
    return NativeAnalogBackendStopJoined(generation);
}

void AddressedAnalog_Stop()
{
    (void)AddressedAnalog_StopGeneration(halljoy::lifecycle::GenerationId{});
}

void AddressedAnalog_NotifyDeviceChange()
{
    g_deviceChanged.store(true, std::memory_order_release);
    std::unique_lock<std::mutex> signalLock(g_signalMutex, std::try_to_lock);
    if (signalLock.owns_lock())
    {
        if (g_wakeEvent) SetEvent(g_wakeEvent);
        if (g_responseEvent) SetEvent(g_responseEvent);
    }
    CancelReaderIo();
}

bool AddressedAnalog_IsProtocolDevicePresent()
{
    return g_claimedVendorId.load(std::memory_order_acquire) != 0 &&
        g_claimedProductId.load(std::memory_order_acquire) != 0;
}

bool AddressedAnalog_IsConnected()
{
    if (!g_connected.load(std::memory_order_acquire)) return false;
    const ULONGLONG last = g_lastResponseMs.load(std::memory_order_acquire);
    const ULONGLONG now = GetTickCount64();
    return last && now >= last && now - last <= kFreshMs;
}

bool AddressedAnalog_OwnsHid(std::uint16_t hidUsage)
{
    return AddressedAnalog_IsConnected() && (halljoy::native_layout::UsesRemapping(g_verifiedLayoutToken.load())
        ? g_publication : g_factoryPublication).Read(hidUsage, GetTickCount64()).fresh;
}

static float AddressedAnalog_GetDepth(std::uint16_t hidUsage)
{
    return AddressedAnalog_IsConnected() ? (halljoy::native_layout::UsesRemapping(g_verifiedLayoutToken.load())
        ? g_publication : g_factoryPublication).ReadDepth(hidUsage, GetTickCount64()).value : 0.0f;
}

std::uint16_t AddressedAnalog_GetMilli(std::uint16_t hidUsage)
{
    return AddressedAnalog_IsConnected() ? (halljoy::native_layout::UsesRemapping(g_verifiedLayoutToken.load())
        ? g_publication : g_factoryPublication).Read(hidUsage, GetTickCount64()).milli : 0;
}

void AddressedAnalog_GetTelemetry(AddressedAnalogTelemetry* out)
{
    if (!out) return;
    AddressedAnalogTelemetry t{};
    t.present = g_claimedProductId.load(std::memory_order_acquire) != 0;
    t.connected = AddressedAnalog_IsConnected();
    t.vendorId = g_claimedVendorId.load(std::memory_order_relaxed);
    t.productId = g_claimedProductId.load(std::memory_order_relaxed);
    t.mappedKeys = g_mappedKeys.load(std::memory_order_relaxed);
    t.inputReportBytes = g_claimedInputBytes.load(std::memory_order_relaxed);
    t.outputReportBytes = g_claimedOutputBytes.load(std::memory_order_relaxed);
    t.pollAttempts = g_pollAttempts.load(std::memory_order_relaxed);
    t.pollSuccess = g_pollSuccess.load(std::memory_order_relaxed);
    t.pollFail = g_pollFail.load(std::memory_order_relaxed);
    const ULONGLONG last = g_lastResponseMs.load(std::memory_order_relaxed);
    const ULONGLONG now = GetTickCount64();
    if (last != 0 && now >= last)
        t.lastResponseAgeMs = static_cast<std::uint32_t>(
            std::min<ULONGLONG>(now - last, 0xffffffffull));
    t.activeKeys = g_publication.Active(now);
    *out = t;
}


namespace
{
void AddressedAnalog_FillGenericTelemetry(NativeAnalogBackendTelemetry* out)
{
    if (!out) return;
    *out = NativeAnalogBackendTelemetry{};
    const auto identity = g_verifiedLayoutToken.load(std::memory_order_acquire);
    AddressedAnalogTelemetry t{};
    AddressedAnalog_GetTelemetry(&t);
    if (t.connected && identity == g_verifiedLayoutToken.load(std::memory_order_acquire))
        out->verifiedLayoutToken = identity;
    out->present = t.present;
    out->connected = t.connected;
    out->genericProtocol = t.connected && g_genericBy.load(std::memory_order_acquire);
    out->vendorId = t.vendorId;
    out->productId = t.productId;
    out->usagePage = 0xFF60;
    out->usage = 0x0061;
    out->mappedKeys = t.mappedKeys;
    out->activeKeys = t.activeKeys;
    out->nominalRawLevels = 1001u;
    out->inputReportBytes = t.inputReportBytes;
    out->outputReportBytes = t.outputReportBytes;
    out->lastUpdateAgeMs = t.lastResponseAgeMs;
    out->successfulUpdates = t.pollSuccess;
    out->failedUpdates = t.pollFail;
    _snwprintf_s(out->status, kNativeAnalogBackendStatusChars, _TRUNCATE,
        L"09/94/02 addressed polling, up to 9 keys/request, mapped=%u",
        static_cast<unsigned>(t.mappedKeys));
}
}

const NativeAnalogBackendDescriptor& AddressedAnalog_GetNativeBackendDescriptor()
{
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion,
        sizeof(NativeAnalogBackendDescriptor),
        "addressed-099402",
        L"Addressed Analog 09/94/02",
        NativeAnalogProtocol::Addressed09402,
        NativeAnalogStartPhase::AfterRealtime,
        NativeAnalogBackendFlag_PolledTransport |
            NativeAnalogBackendFlag_ReadOnlyProbe |
            NativeAnalogBackendFlag_DynamicVidPid,
        &AddressedAnalog_PrepareProtocolRouting,
        &AddressedAnalog_Start,
        [](halljoy::lifecycle::GenerationId generation) {
            return AddressedAnalog_StopGeneration(generation);
        },
        &AddressedAnalog_NotifyDeviceChange,
        &AddressedAnalog_IsProtocolDevicePresent,
        &AddressedAnalog_IsConnected,
        &AddressedAnalog_OwnsHid,
        &AddressedAnalog_GetMilli,
        &AddressedAnalog_FillGenericTelemetry,
     nullptr, +[](halljoy::observation::Sink sink) { (halljoy::native_layout::UsesRemapping(g_verifiedLayoutToken.load()) ? g_publication : g_factoryPublication).Observations(sink); }, nullptr, &AddressedAnalog_GetDepth};
    return descriptor;
}

#include "akko_tac75_self_test.h"
