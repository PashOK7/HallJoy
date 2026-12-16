#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "ui_language.h"
#include <windows.h>
#include "analog_depth_rust.h"
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include "aula_w669_backend.h"
#include "input_trace.h"
#include "aula_w669_protocol.h"
#include "generated/layout_pipeline/identities.h"
#include "keyboard_layout.h"
#include "debug_log.h"
#include "hid_io_operation.h"
#include "native_analog_routing.h"
#include "realtime_loop.h"
#include "physical_analog_state.h"
#include "stability_trace.h"
#include "support_log.h"
#include "support_notice_catalog.h"
#include "worker_join_policy.h"
#include "worker_exception_barrier.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <mutex>
#include <process.h>
#include <string>
#include <vector>

#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")

#if defined(HALLJOY_RUST_MAPPING)
struct W669Port {
    void* port;
    bool (*cancelled)();
    bool (*send)(void*, const uint8_t*);
    int32_t (*read)(void*, uint8_t*, uint32_t);
};
extern "C" bool halljoy_w669_stream_v1(W669Port*, const uint8_t*, bool, uint16_t, void*,
    bool (*)(void*, uint32_t, const uint16_t*));
#endif

namespace
{
constexpr std::uint16_t kKnownVendor = 0x2e3c;
constexpr std::uint16_t kSharedStandardPid = 0xc365;
constexpr std::uint16_t kUsagePage = 0xff1b;
constexpr std::uint16_t kUsage = 0x0091;
constexpr DWORD kIoTimeoutMs = 120;
constexpr DWORD kIdentityTimeoutMs = 400;
constexpr DWORD kProofTimeoutMs = 1200;
constexpr DWORD kReconnectMs = 1000;
constexpr DWORD kStopTimeoutMs = 3000;

struct Handle
{
    HANDLE value = INVALID_HANDLE_VALUE;
    ~Handle() { if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    Handle() = default;
    explicit Handle(HANDLE h) : value(h) {}
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    Handle(Handle&& other) noexcept : value(other.value) { other.value = INVALID_HANDLE_VALUE; }
    Handle& operator=(Handle&& other) noexcept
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

struct Candidate
{
    std::wstring path;
    std::wstring manufacturer;
    std::wstring product;
    std::wstring serial;
    HIDD_ATTRIBUTES attributes{};
    HIDP_CAPS caps{};
};

struct Proof
{
    aula_w669::DeviceInfo deviceInfo{};
    aula_w669::FactoryLayoutProfile factoryProfile =
        aula_w669::FactoryLayoutProfile::Unknown;
    bool firmwareIdentity = false;
    bool win68Physical = false;
    aula_w669::TravelInfo travel{};
    aula_w669::PositionToHid map{};
    std::size_t mapped = 0;
    bool useControlWrite = false;
    bool exclusive = false;
};

bool IsStandardUsb(const HIDD_ATTRIBUTES& attributes)
{
    return attributes.VendorID == kKnownVendor && attributes.ProductID == kSharedStandardPid;
}

bool HasW669Shape(const HIDP_CAPS& caps)
{
    return caps.UsagePage == kUsagePage && caps.Usage == kUsage &&
        caps.InputReportByteLength >= aula_w669::kReportBytes &&
        caps.OutputReportByteLength >= aula_w669::kReportBytes;
}

void LogDiscovery(const char* stage, const HIDP_CAPS& caps, unsigned long error = 0,
    unsigned long hidStatus = 0)
{
    char line[236]{};
    sprintf_s(line, "trace.w669.collection revision=2 stage=%s vid=2E3C pid=C365 usage=%04X:%04X in=%u out=%u feature=%u win32=%lu hid_status=%08lX",
        stage, caps.UsagePage, caps.Usage, caps.InputReportByteLength,
        caps.OutputReportByteLength, caps.FeatureReportByteLength, error, hidStatus);
    SupportLog_Trace(line);
}

void LogAttempt(const Candidate& candidate, const Proof& proof, const char* stage,
    const char* result, unsigned long win32 = 0)
{
    if (!IsStandardUsb(candidate.attributes)) return;
    char line[220]{};
    sprintf_s(line, "trace.w669.admission stage=%s result=%s share=%s write=%s win32=%lu profile=%u",
        stage, result, proof.exclusive ? "exclusive" : "shared",
        proof.useControlWrite ? "control" : "interrupt", win32,
        static_cast<unsigned>(proof.factoryProfile));
    SupportLog_Trace(line);
}

std::atomic<bool> g_prepared{ false }, g_running{ false }, g_stop{ false };
std::atomic<bool> g_present{ false }, g_connected{ false };
std::atomic<std::uint64_t> g_verifiedLayoutToken{0};
std::mutex g_serviceMutex, g_routeMutex, g_handleMutex, g_signalMutex;
std::vector<std::uint16_t> g_routedPids;
HANDLE g_thread = nullptr, g_wake = nullptr, g_activeHandle = INVALID_HANDLE_VALUE;
halljoy::physical_analog::Publication g_physical;
std::array<std::atomic<std::uint16_t>, 256> g_milli{};
std::array<std::atomic<std::uint8_t>, 256> g_owned{};
std::atomic<std::uint16_t> g_vid{ 0 }, g_pid{ 0 }, g_maxTravel{ 0 };
std::atomic<std::uint32_t> g_inputBytes{ 0 }, g_outputBytes{ 0 }, g_mapped{ 0 };
std::atomic<std::uint32_t> g_active{ 0 }, g_hz10{ 0 }, g_avgUs{ 0 }, g_maxUs{ 0 };
std::atomic<std::uint64_t> g_updates{ 0 }, g_failures{ 0 }, g_lastMs{ 0 };
std::atomic<std::uint64_t> g_liveEvents{ 0 };
std::atomic<halljoy::worker::WorkerExceptionKind> g_fault{ halljoy::worker::WorkerExceptionKind::None };

std::uint64_t NowUs()
{
    static const std::uint64_t frequency = [] { LARGE_INTEGER f{}; QueryPerformanceFrequency(&f); return f.QuadPart; }();
    LARGE_INTEGER n{}; QueryPerformanceCounter(&n);
    return static_cast<std::uint64_t>(n.QuadPart) * 1000000ull / frequency;
}

std::uint64_t HashPath(const std::wstring& value)
{
    std::uint64_t hash = 1469598103934665603ull;
    for (wchar_t ch : value) { hash ^= static_cast<std::uint16_t>(towlower(ch)); hash *= 1099511628211ull; }
    return hash;
}

std::wstring HidString(HANDLE h, BOOLEAN (__stdcall *getter)(HANDLE, PVOID, ULONG))
{
    wchar_t text[256]{};
    return getter(h, text, sizeof(text)) ? std::wstring(text) : std::wstring();
}

void TraceReport(const wchar_t* direction, const std::uint8_t* bytes, std::size_t count)
{
#if defined(HALLJOY_DIAGNOSTIC)
    wchar_t hex[aula_w669::kReportBytes * 3 + 1]{};
    std::size_t used = 0;
    for (std::size_t i = 0; i < std::min(count, aula_w669::kReportBytes); ++i)
        used += static_cast<std::size_t>(_snwprintf_s(hex + used, _countof(hex) - used,
            _TRUNCATE, L"%02X%ls", bytes[i], i + 1 == count ? L"" : L" "));
    DebugLog_WriteBuffered(L"[aula.w669.raw] dir=%ls bytes=%llu data=%ls", direction,
        static_cast<unsigned long long>(count), hex);
#else
    (void)direction; (void)bytes; (void)count;
#endif
}

bool TimedIo(HANDLE h, bool write, void* data, DWORD bytes, DWORD timeout, DWORD* transferred)
{
    if (transferred) *transferred = 0;
    HidIoOperation io(h);
    DWORD error = 0;
    const auto start = write ? io.StartWrite(data, bytes, &error) : io.StartRead(data, bytes, &error);
    if (start == HidIoOperation::StartResult::Failed)
    {
        SetLastError(error);
        return false;
    }
    if (start == HidIoOperation::StartResult::Pending)
    {
        const DWORD wait = io.Wait(timeout);
        if (wait == WAIT_OBJECT_0)
        {
            const bool ok = io.Finish(transferred, &error, false);
            if (!ok) SetLastError(error);
            return ok;
        }

        // CancelAndDrain normally ends a timed-out request with
        // ERROR_OPERATION_ABORTED.  That is the cancellation result, not the
        // reason the caller stopped waiting.  Preserve WAIT_TIMEOUT so an
        // ordinary event-stream idle period is not reported as a transport
        // failure.
        const DWORD waitError = wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError();
        DWORD drained = 0;
        io.CancelAndDrain(&drained, &error);
        // The request can complete between the wait timeout and CancelIoEx.
        // Its data is a real report (for example a key release); keep it.
        if (error == ERROR_SUCCESS && drained != 0)
        {
            if (transferred) *transferred = drained;
            return true;
        }
        SetLastError(waitError ? waitError : ERROR_GEN_FAILURE);
        return false;
    }
    const bool ok = io.Finish(transferred, &error, false);
    if (!ok) SetLastError(error);
    return ok;
}

std::vector<Candidate> Enumerate(bool routedOnly, bool verbose)
{
    GUID guid{}; HidD_GetHidGuid(&guid);
    HDEVINFO set = SetupDiGetClassDevsW(&guid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) return {};
    std::vector<Candidate> result;
    for (DWORD index = 0;; ++index)
    {
        SP_DEVICE_INTERFACE_DATA iface{}; iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(set, nullptr, &guid, index, &iface))
        { if (GetLastError() == ERROR_NO_MORE_ITEMS) break; continue; }
        DWORD needed = 0; SetupDiGetDeviceInterfaceDetailW(set, &iface, nullptr, 0, &needed, nullptr);
        if (needed < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)) continue;
        std::vector<std::uint8_t> storage(needed);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(storage.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, needed, nullptr, nullptr)) continue;
        const bool routed = NativeAnalogRouting_IsClaimedBy(detail->DevicePath, NativeAnalogProtocol::AulaW669);
        if (routedOnly && !routed) continue;
        const bool standardPath = wcsstr(detail->DevicePath, L"vid_2e3c&pid_c365") ||
            wcsstr(detail->DevicePath, L"VID_2E3C&PID_C365");
        if (NativeAnalogRouting_IsClaimed(detail->DevicePath) && !routed)
        {
            if (standardPath) LogDiscovery("claimed_by_other_backend", {});
            continue;
        }
        Handle meta(CreateFileW(detail->DevicePath, 0, FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr));
        if (!meta)
        {
            if (standardPath) LogDiscovery("metadata_open_failed", {}, GetLastError());
            continue;
        }
        Candidate c{}; c.path = detail->DevicePath; c.attributes.Size = sizeof(c.attributes);
        if (!HidD_GetAttributes(meta.value, &c.attributes))
        {
            if (standardPath) LogDiscovery("attributes_failed", {}, GetLastError());
            continue;
        }
        PHIDP_PREPARSED_DATA pp = nullptr;
        if (!HidD_GetPreparsedData(meta.value, &pp))
        {
            if (IsStandardUsb(c.attributes)) LogDiscovery("preparsed_data_failed", {}, GetLastError());
            continue;
        }
        const NTSTATUS status = HidP_GetCaps(pp, &c.caps); HidD_FreePreparsedData(pp);
        if (status != HIDP_STATUS_SUCCESS)
        {
            if (IsStandardUsb(c.attributes))
                LogDiscovery("caps_failed", c.caps, 0, static_cast<unsigned long>(status));
            continue;
        }
        const bool protocolShape = HasW669Shape(c.caps);
        if (verbose && IsStandardUsb(c.attributes))
            LogDiscovery(protocolShape ? "eligible" : "incompatible_shape", c.caps);
        if (verbose && (c.attributes.VendorID == kKnownVendor || protocolShape))
        {
            DebugLog_Write(L"[aula.w669.enumeration] path_hash=%016llX vid=%04X pid=%04X version=%04X usage=%04X:%04X in=%u out=%u feature=%u manufacturer=%ls product=%ls serial_present=%d serial_chars=%llu protocol_shape=%d",
                static_cast<unsigned long long>(HashPath(c.path)), c.attributes.VendorID,
                c.attributes.ProductID, c.attributes.VersionNumber, c.caps.UsagePage, c.caps.Usage,
                c.caps.InputReportByteLength, c.caps.OutputReportByteLength, c.caps.FeatureReportByteLength,
                c.manufacturer.empty() ? L"-" : c.manufacturer.c_str(),
                c.product.empty() ? L"-" : c.product.c_str(), c.serial.empty() ? 0 : 1,
                static_cast<unsigned long long>(c.serial.size()), protocolShape ? 1 : 0);
        }
        if (protocolShape) result.push_back(std::move(c));
    }
    SetupDiDestroyDeviceInfoList(set);
    return result;
}

class Session
{
public:
    Session(const Candidate& c, bool exclusive, bool control)
        : candidate_(c), exclusive_(exclusive), control_(control) {}
    bool Open()
    {
        const DWORD share = exclusive_ ? 0 : FILE_SHARE_READ | FILE_SHARE_WRITE;
        handle_ = Handle(CreateFileW(candidate_.path.c_str(), GENERIC_READ | GENERIC_WRITE, share,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
        if (!handle_) return false;
        HidD_SetNumInputBuffers(handle_.value, 256);
        return true;
    }
    bool Send(const aula_w669::Report& report)
    {
        TraceReport(L"TX", report.data(), report.size());
        if (control_)
        {
            auto copy = report;
            const bool ok = HidD_SetOutputReport(handle_.value, copy.data(), static_cast<ULONG>(copy.size())) != FALSE;
            if (!ok) g_failures.fetch_add(1, std::memory_order_relaxed);
            return ok;
        }
        auto copy = report; DWORD sent = 0;
        const bool ok = TimedIo(handle_.value, true, copy.data(), static_cast<DWORD>(copy.size()), kIoTimeoutMs, &sent) && sent == copy.size();
        if (!ok) g_failures.fetch_add(1, std::memory_order_relaxed);
        return ok;
    }
    bool Read(aula_w669::Report* out, DWORD timeout)
    {
        if (!out) return false; out->fill(0); DWORD got = 0;
        if (!TimedIo(handle_.value, false, out->data(), static_cast<DWORD>(out->size()), timeout, &got)) return false;
        if (got < out->size()) { SetLastError(ERROR_BAD_LENGTH); return false; }
        TraceReport(L"RX", out->data(), got); return true;
    }
    HANDLE Native() const { return handle_.value; }
    std::wstring Product() const
    {
        Handle metadata(CreateFileW(candidate_.path.c_str(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr));
        return metadata ? HidString(metadata.value, HidD_GetProductString) : std::wstring{};
    }
private:
    Candidate candidate_; bool exclusive_ = false, control_ = false; Handle handle_{};
};

bool UsesWin68PhysicalMap(const Candidate& candidate, const Proof& proof)
{
    return IsStandardUsb(candidate.attributes) && HasW669Shape(candidate.caps) &&
        proof.factoryProfile == aula_w669::FactoryLayoutProfile::Si2828Win68;
}

template<class Transport>
bool ReceiveTravel(Transport& s, const Candidate& candidate, Proof& proof)
{
    const auto request = aula_w669::BuildTravelInfoRequest(proof.win68Physical);
    if (!s.Send(request))
    {
        LogAttempt(candidate, proof, "travel_query", "write_failed", GetLastError());
        return false;
    }
    const auto deadline = GetTickCount64() + kProofTimeoutMs; aula_w669::Report r{};
    bool invalidDescriptorLogged = false;
    while (GetTickCount64() < deadline)
    {
        if (!s.Read(&r, 100))
        {
            const auto error = GetLastError();
            if (error == WAIT_TIMEOUT) continue;
            if (error == ERROR_BAD_LENGTH)
            {
                if (!invalidDescriptorLogged)
                    LogAttempt(candidate, proof, "travel_query", "short_report", error);
                invalidDescriptorLogged = true;
                continue;
            }
            LogAttempt(candidate, proof, "travel_query", "read_failed", error);
            return false;
        }
        const bool valid = aula_w669::DecodeTravelInfo(r.data(), r.size(), &proof.travel,
            proof.win68Physical);
        if (proof.win68Physical && (valid || !invalidDescriptorLogged) &&
            r[0] == 1 && r[1] == 0x21 && r[6] == 0x04)
        {
            char line[160]{};
            sprintf_s(line, "trace.w669.win68_travel request_length=%u declared_length=%u maximum=%u unit=%u format=%u valid=%u",
                unsigned(request[5]), unsigned(r[5]), unsigned(r[7]) | (unsigned(r[10]) << 8),
                unsigned(r[8]), unsigned(r[11]), unsigned(valid));
            SupportLog_Trace(line);
        }
        if (valid)
        {
            LogAttempt(candidate, proof, "travel_query", "valid");
            return true;
        }
        if (!invalidDescriptorLogged && r[0] == 1 && r[1] == 0x21 && r[6] == 0x04)
        {
            LogAttempt(candidate, proof, "travel_query", "invalid_descriptor");
            invalidDescriptorLogged = true;
        }
    }
    LogAttempt(candidate, proof, "travel_query", "no_valid_reply");
    return false;
}

const wchar_t* ProfileName(aula_w669::FactoryLayoutProfile profile)
{
    switch (profile)
    {
    case aula_w669::FactoryLayoutProfile::Si2825Win60: return L"si2825_win60_61";
    case aula_w669::FactoryLayoutProfile::Si2828Win68: return L"si2828_win68_68";
    case aula_w669::FactoryLayoutProfile::Si2851KpTe153Uk: return L"si2851_kp_te153_uk_69";
    case aula_w669::FactoryLayoutProfile::K673Br: return L"redragon_k673_br_81";
    case aula_w669::FactoryLayoutProfile::K673Uk: return L"redragon_k673_uk_81";
    case aula_w669::FactoryLayoutProfile::K673Us: return L"redragon_k673_us_80";
    case aula_w669::FactoryLayoutProfile::K617Us: return L"redragon_k617_us_61";
    case aula_w669::FactoryLayoutProfile::K617Br: return L"redragon_k617_br_63";
    case aula_w669::FactoryLayoutProfile::K686Us: return L"redragon_k686_us_98";
    case aula_w669::FactoryLayoutProfile::K686Br: return L"redragon_k686_br_99";
    case aula_w669::FactoryLayoutProfile::K686Uk: return L"redragon_k686_uk_99";
    case aula_w669::FactoryLayoutProfile::K552Us: return L"redragon_k552m_us_87";
    case aula_w669::FactoryLayoutProfile::K552Uk: return L"redragon_k552m_uk_88";
    case aula_w669::FactoryLayoutProfile::K552Br: return L"redragon_k552m_br_89";
    default: return L"unknown_explicit_only";
    }
}

aula_w669::FactoryLayoutProfile DescriptorFallbackProfile(std::wstring product)
{
    while (!product.empty() && iswspace(product.back())) product.pop_back();
    while (!product.empty() && iswspace(product.front())) product.erase(product.begin());
    std::transform(product.begin(), product.end(), product.begin(), towupper);
    if (product == L"WIN 60 HE")
        return aula_w669::FactoryLayoutProfile::Si2825Win60;
    if (product == L"WIN 68 HE")
        return aula_w669::FactoryLayoutProfile::Si2828Win68;
    if (product == L"KP-TE153")
        return aula_w669::FactoryLayoutProfile::Si2851KpTe153Uk;
    return aula_w669::FactoryLayoutProfile::Unknown;
}

template<class Transport>
bool ResolveFactoryProfile(Transport& s,
    aula_w669::DeviceInfo* info,
    aula_w669::FactoryLayoutProfile* profile,
    bool* firmwareIdentity)
{
    if (!info || !profile || !firmwareIdentity) return false;
    *info = {};
    *profile = aula_w669::FactoryLayoutProfile::Unknown;
    *firmwareIdentity = false;

    if (s.Send(aula_w669::BuildDeviceInfoRequest()))
    {
        const auto deadline = GetTickCount64() + kIdentityTimeoutMs;
        aula_w669::Report report{};
        while (GetTickCount64() < deadline)
        {
            if (!s.Read(&report, 80))
            {
                if (GetLastError() == WAIT_TIMEOUT) continue;
                break;
            }
            if (!aula_w669::DecodeDeviceInfo(
                    report.data(), report.size(), info))
                continue;
            *firmwareIdentity = true;
            *profile = aula_w669::FactoryProfileForProduct(
                info->product.data());
            DebugLog_Write(L"[aula.w669.identity] source=read_only_0x0D firmware_product=%hs profile=%ls",
                info->product.data(), ProfileName(*profile));
            return true;
        }
    }

    // Product text is only needed when firmware identity is unavailable.
    // Do not issue synchronous USB string requests during global enumeration.
    const auto product = s.Product();
    *profile = DescriptorFallbackProfile(product);
    DebugLog_Write(L"[aula.w669.identity] source=hid_product_fallback product=%ls profile=%ls firmware_identity_timeout=1",
        product.empty() ? L"-" : product.c_str(),
        ProfileName(*profile));
    return true;
}

template<class Transport>
bool ReceiveMap(Transport& s, aula_w669::FactoryLayoutProfile profile,
    aula_w669::PositionToHid* map)
{
    if (!map) return false;
    *map = aula_w669::FactoryMap(profile);
    if (!s.Send(aula_w669::BuildKeyMapRequest())) return false;
    std::array<bool, 10> received{}; const auto deadline = GetTickCount64() + kProofTimeoutMs;
    aula_w669::Report r{};
    while (GetTickCount64() < deadline)
    {
        if (!s.Read(&r, 100)) continue;
        aula_w669::DecodeKeyMapFragment(r.data(), r.size(), map, &received);
        if (std::all_of(received.begin(), received.end(), [](bool v) { return v; }))
            return aula_w669::MappedKeyCount(*map) >= 20;
    }
    return false;
}

template<class Transport>
bool PrepareMap(Transport& s, const Candidate& candidate, Proof& proof)
{
    if (proof.win68Physical)
    {
        proof.map = aula_w669::FactoryMap(proof.factoryProfile);
        LogAttempt(candidate, proof, "map", "win68_factory_physical");
        return true;
    }
    const bool ready = ReceiveMap(s, proof.factoryProfile, &proof.map);
    LogAttempt(candidate, proof, "map", ready ? "assignments_ready" : "assignments_unavailable");
    return ready;
}

template<class Transport>
void QueryPollRate(Transport& s)
{
    if (!s.Send(aula_w669::BuildPollRateQuery())) return;
    const auto deadline = GetTickCount64() + 500; aula_w669::Report r{};
    while (GetTickCount64() < deadline)
    {
        if (!s.Read(&r, 100)) continue;
        std::uint8_t code = 0; std::uint16_t hz = 0;
        if (aula_w669::DecodePollRate(r.data(), r.size(), &code, &hz))
        {
            if (hz)
                DebugLog_Write(L"[aula.w669.capability] configured_poll_code=%u nominal_poll_hz=%u source=read_only_0x21_0x0A",
                    code, hz);
            else
                DebugLog_Write(L"[aula.w669.capability] configured_poll_code=0 nominal_poll_hz=unspecified mode=firmware_default source=read_only_0x21_0x0A");
            return;
        }
    }
    DebugLog_Write(L"[aula.w669.capability] configured_poll_rate=unknown response_timeout=1 non_blocking=1");
}

template<class Transport>
bool ProveTransport(Transport& s, const Candidate& c, Proof& proof)
{
    if (!HasW669Shape(c.caps))
    {
        LogAttempt(c, proof, "collection", "incompatible_shape");
        return false;
    }
    if (!s.Open())
    {
        LogAttempt(c, proof, "open", "failed", GetLastError());
        return false;
    }
    LogAttempt(c, proof, "open", "ok");
    if (!ResolveFactoryProfile(s, &proof.deviceInfo, &proof.factoryProfile, &proof.firmwareIdentity))
    {
        LogAttempt(c, proof, "identity", "query_failed");
        return false;
    }
    LogAttempt(c, proof, "identity", proof.firmwareIdentity ? "firmware_reply" :
        proof.factoryProfile == aula_w669::FactoryLayoutProfile::Unknown ? "unresolved" : "usb_product_fallback");
    proof.win68Physical = UsesWin68PhysicalMap(c, proof);
    if (!ReceiveTravel(s, c, proof) || !PrepareMap(s, c, proof)) return false;
    proof.mapped = aula_w669::MappedKeyCount(proof.map);
    return true;
}

bool Prove(const Candidate& c, Proof* out)
{
    for (bool exclusive : { false, true }) for (bool control : { false, true })
    {
        Session s(c, exclusive, control);
        DebugLog_Write(L"[aula.w669.proof] begin path_hash=%016llX exclusive=%d write=%ls",
            static_cast<unsigned long long>(HashPath(c.path)), exclusive ? 1 : 0,
            control ? L"HidD_SetOutputReport" : L"WriteFile");
        Proof proof{}; proof.exclusive = exclusive; proof.useControlWrite = control;
        if (!ProveTransport(s, c, proof)) continue;
        DebugLog_Write(L"[aula.w669.proof] pass max=%u unit=%u format=%u mapped=%llu map_source=%ls identity_source=%ls",
            proof.travel.maximum, proof.travel.unitCode, proof.travel.formatCode,
            static_cast<unsigned long long>(proof.mapped),
            ProfileName(proof.factoryProfile),
            proof.firmwareIdentity ? L"firmware_0x0D" : L"hid_descriptor_fallback");
        if (out) *out = proof; return true;
    }
    return false;
}

void Publish(std::uint8_t row, std::uint8_t column, std::uint16_t travel,
    const Proof& proof, LONGLONG qpc)
{
    const std::size_t position = std::size_t(row) * aula_w669::kColumns + column;
    const std::uint8_t hid = proof.map[position];
    if (hid == 0) return;
    const bool changed = g_physical.PublishDepth(static_cast<std::uint8_t>(position+1),
        halljoy_depth_ratio(travel, proof.travel.maximum),GetTickCount64());
    const auto milli=g_physical.Read(hid,GetTickCount64(),~std::uint64_t{0}).milli;
    const auto old = g_milli[hid].exchange(milli, std::memory_order_relaxed);
    g_owned[hid].store(1, std::memory_order_relaxed);
    if ((old == 0) != (milli == 0))
    {
        if (milli) g_active.fetch_add(1, std::memory_order_relaxed);
        else g_active.fetch_sub(1, std::memory_order_relaxed);
    }
    g_updates.fetch_add(1, std::memory_order_relaxed); g_lastMs.store(GetTickCount64(), std::memory_order_relaxed);
    if (changed) RealtimeLoop_NotifyInputChangedAt(qpc);
}

void Clear()
{
    g_verifiedLayoutToken.store(0, std::memory_order_release);
    bool changed = g_physical.Clear();
    for (auto& v : g_milli) if (v.exchange(0, std::memory_order_relaxed)) changed = true;
    for (auto& v : g_owned) v.store(0, std::memory_order_relaxed);
    g_active.store(0, std::memory_order_relaxed);
    if (changed) RealtimeLoop_NotifyInputChanged();
}

std::uint64_t LayoutToken(const Proof& proof)
{
    if (proof.win68Physical)
        return halljoy::layout_identity::Token("aula-w669", "SI2828HEARGB");
    if (!proof.firmwareIdentity) return 0;
    if (proof.factoryProfile == aula_w669::FactoryLayoutProfile::K617Us) return 0x4B36313700000001ull;
    if (proof.factoryProfile == aula_w669::FactoryLayoutProfile::K617Br) return 0x4B36313700000002ull;
    return halljoy::layout_identity::Token("aula-w669", proof.deviceInfo.product.data());
}

template<class Transport>
bool RunSession(const Candidate& c, Proof proof, Transport& s)
{
    if (!s.Open())
    {
        LogAttempt(c, proof, "stream_open", "failed", GetLastError());
        return false;
    }
    aula_w669::DeviceInfo sessionInfo{};
    aula_w669::FactoryLayoutProfile sessionProfile{};
    bool sessionFirmwareIdentity = false;
    const bool resolved = ResolveFactoryProfile(s, &sessionInfo,
        &sessionProfile, &sessionFirmwareIdentity);
    const bool identityStable = resolved &&
        sessionProfile == proof.factoryProfile &&
        (!proof.firmwareIdentity ||
            (sessionFirmwareIdentity && std::strcmp(
                sessionInfo.product.data(), proof.deviceInfo.product.data()) == 0));
    if (!identityStable)
    {
        LogAttempt(c, proof, "stream_identity", "changed");
        DebugLog_Write(L"[aula.w669.session] identity_changed proof=%ls session=%ls",
            ProfileName(proof.factoryProfile), ProfileName(sessionProfile));
        return false;
    }
    proof.deviceInfo = sessionInfo;
    proof.firmwareIdentity = sessionFirmwareIdentity;
    proof.win68Physical = UsesWin68PhysicalMap(c, proof);
    if (!ReceiveTravel(s, c, proof) || !PrepareMap(s, c, proof)) return false;
    { std::lock_guard<std::mutex> lock(g_handleMutex); g_activeHandle = s.Native(); }
    // Unregister before `s` closes the handle on every return path, so Stop()
    // never cancels I/O on a closed or recycled handle.
    struct ActiveHandleRegistration
    {
        ~ActiveHandleRegistration()
        {
            std::lock_guard<std::mutex> lock(g_handleMutex);
            g_activeHandle = INVALID_HANDLE_VALUE;
        }
    } activeHandleRegistration;
    g_vid.store(c.attributes.VendorID); g_pid.store(c.attributes.ProductID); g_maxTravel.store(proof.travel.maximum);
    g_inputBytes.store(c.caps.InputReportByteLength); g_outputBytes.store(c.caps.OutputReportByteLength);
    g_mapped.store(static_cast<std::uint32_t>(aula_w669::MappedKeyCount(proof.map)));
    QueryPollRate(s);
#if !defined(HALLJOY_RUST_MAPPING)
    std::array<std::uint8_t, aula_w669::kColumns> mask{};
    for (std::size_t pos = 0; pos < proof.map.size(); ++pos)
        if (proof.map[pos]) mask[pos % aula_w669::kColumns] |= static_cast<std::uint8_t>(1u << (pos / aula_w669::kColumns));
#endif
    Clear();
    for(std::size_t pos=0;pos<proof.map.size();++pos)
    {
        if (proof.map[pos] && !g_physical.Bind(static_cast<std::uint8_t>(pos + 1), proof.map[pos]))
        {
            LogAttempt(c, proof, "physical_bind", "failed");
            return false;
        }
    }
    if (g_stop.load(std::memory_order_acquire))
    {
        LogAttempt(c, proof, "subscribe", "cancelled");
        return false;
    }
    const auto announce = [&]() {
        LogAttempt(c, proof, "subscribe", "enabled");
        if (proof.win68Physical)
        {
            LogAttempt(c, proof, "stream_read", "waiting_for_first_sample");
        }
        else
        {
            g_verifiedLayoutToken.store(LayoutToken(proof), std::memory_order_release);
            g_connected.store(true, std::memory_order_release);
        }
        DebugLog_Write(L"[aula.w669.session] subscribed vid=%04X pid=%04X firmware_product=%hs profile=%ls max=%u mapped=%u mode=%ls exclusive=%d strategy=live_subscription_only snapshot_publish=disabled",
            c.attributes.VendorID, c.attributes.ProductID,
            proof.deviceInfo.product.data(), ProfileName(proof.factoryProfile),
            proof.travel.maximum, g_mapped.load(),
            proof.useControlWrite ? L"control" : L"write", proof.exclusive ? 1 : 0);
        {
            char line[200]{};
            _snprintf_s(line, _TRUNCATE, "trace.session w669 vid=%04X pid=%04X product=%s profile=%ls max=%u floor=%u mapped=%u",
                c.attributes.VendorID, c.attributes.ProductID, proof.deviceInfo.product.data(),
                ProfileName(proof.factoryProfile), proof.travel.maximum, aula_w669::ReleaseFloor(proof.travel), g_mapped.load());
            SupportLog_Trace(line);
        }
    };
#if !defined(HALLJOY_RUST_MAPPING)
    if (!s.Send(aula_w669::BuildSubscriptionRequest(mask)))
    {
        LogAttempt(c, proof, "subscribe", "write_failed", GetLastError());
        return false;
    }
    announce();
#endif
    std::uint64_t previousUs = 0, intervalSum = 0, intervalCount = 0, maxInterval = 0;
    std::uint64_t lastRollup = GetTickCount64(), lastRollupLive = g_liveEvents.load();
    // Release evidence for the support log (aggregate counts only): presses
    // (0 -> positive) against releases (positive -> 0) and keys left with a
    // residual value after their last event.
    const std::uint16_t releaseFloor = aula_w669::ReleaseFloor(proof.travel);
    SupportLog_Event("w669.travel_config",
        (std::uint64_t{proof.travel.maximum} << 16) | (std::uint64_t{proof.travel.unitCode} << 8) |
        proof.travel.formatCode);
    std::array<std::uint16_t, aula_w669::kMatrixSlots> lastRaw{};
    std::array<std::uint64_t, aula_w669::kMatrixSlots> lastEventMs{};
    std::uint64_t pressEdges = 0, releaseEdges = 0, flooredEvents = 0, lastReleaseReport = 0;
    std::uint64_t lastReleaseLog = GetTickCount64();
    const auto reportRelease = [&](std::uint64_t now) {
        unsigned residualKeys = 0, residualMax = 0;
        for (std::size_t pos = 0; pos < lastRaw.size(); ++pos)
            if (lastRaw[pos] && now - lastEventMs[pos] >= 1000) {
                ++residualKeys;
                residualMax = std::max<unsigned>(residualMax, aula_w669::ToMilli(lastRaw[pos], proof.travel.maximum));
            }
        const std::uint64_t value =
            (std::min<std::uint64_t>(pressEdges, 0xfffff) << 44) |
            (std::min<std::uint64_t>(releaseEdges, 0xfffff) << 24) |
            (std::uint64_t{std::min(residualKeys, 255u)} << 16) |
            (std::uint64_t{std::min(residualMax, 1000u)} << 4) |
            std::min<std::uint64_t>(flooredEvents, 15);
        if (value == lastReleaseReport) return;
        lastReleaseReport = value;
        SupportLog_Event("w669.release", value);
    };
#if defined(HALLJOY_DIAGNOSTIC)
    std::array<std::uint64_t, 256> diagnosticEvents{};
    std::array<std::uint64_t, 256> diagnosticReleases{};
    std::array<std::uint16_t, 256> diagnosticMin{};
    std::array<std::uint16_t, 256> diagnosticMax{};
    diagnosticMin.fill(0xffff);
    std::uint64_t diagnosticPositiveEdges = 0, diagnosticZeroEdges = 0;
    std::uint32_t diagnosticUnique = 0, diagnosticPeakActive = 0;
    std::uint16_t diagnosticMinPositiveRaw = 0xffff, diagnosticMaxRaw = 0;
    const auto diagnosticStartedMs = GetTickCount64();
    const auto diagnosticStartedLive = g_liveEvents.load(std::memory_order_relaxed);
#endif
    bool sampled = false;
    bool invalidStreamLogged = false;
    unsigned peakActive = 0;
    const auto onSample = [&](const aula_w669::LiveEvent& event, std::uint16_t travel) {
        const auto nowUs = NowUs();
        if (previousUs && nowUs > previousUs) { const auto d = nowUs - previousUs; intervalSum += d; ++intervalCount; maxInterval = std::max(maxInterval, d); }
        previousUs = nowUs; LARGE_INTEGER qpc{}; QueryPerformanceCounter(&qpc);
#if defined(HALLJOY_DIAGNOSTIC)
        const std::size_t position = std::size_t(event.row) * aula_w669::kColumns + event.column;
        const std::uint8_t diagnosticHid = proof.map[position];
        const std::uint16_t diagnosticOld = diagnosticHid ?
            g_milli[diagnosticHid].load(std::memory_order_relaxed) : 0;
#endif
        const std::size_t eventPosition = std::size_t(event.row) * aula_w669::kColumns + event.column;
        if (travel != event.travel) ++flooredEvents;
        if (proof.map[eventPosition])
        {
            if (!lastRaw[eventPosition] && travel) ++pressEdges;
            const bool released = lastRaw[eventPosition] && !travel;
            if (released) ++releaseEdges;
            lastRaw[eventPosition] = travel;
            lastEventMs[eventPosition] = GetTickCount64();
            if (proof.win68Physical && released && releaseEdges <= 2)
                reportRelease(lastEventMs[eventPosition]);
        }
        Publish(event.row, event.column, travel, proof, qpc.QuadPart);
        if (!sampled && proof.map[eventPosition])
        {
            if (proof.win68Physical)
            {
                g_verifiedLayoutToken.store(LayoutToken(proof), std::memory_order_release);
                g_connected.store(true, std::memory_order_release);
                RealtimeLoop_NotifyInputChangedAt(qpc.QuadPart);
            }
            LogAttempt(c, proof, "stream_read", "first_valid_sample");
            sampled = true;
        }
        if (proof.win68Physical)
        {
            const auto active = g_active.load(std::memory_order_relaxed);
            if (active > peakActive)
            {
                peakActive = active;
                SupportLog_Event("w669.peak_simultaneous", peakActive);
            }
        }
        InputTrace_Source("w669", event.row, event.column, event.travel,
            aula_w669::ToMilli(travel, proof.travel.maximum), proof.map[eventPosition]);
        g_liveEvents.fetch_add(1, std::memory_order_relaxed);
#if defined(HALLJOY_DIAGNOSTIC)
        if (diagnosticHid)
        {
            const auto diagnosticMilli = aula_w669::ToMilli(event.travel, proof.travel.maximum);
            ++diagnosticEvents[diagnosticHid];
            if (event.travel && diagnosticMax[diagnosticHid] == 0) ++diagnosticUnique;
            diagnosticMin[diagnosticHid] = std::min(diagnosticMin[diagnosticHid], event.travel);
            diagnosticMax[diagnosticHid] = std::max(diagnosticMax[diagnosticHid], event.travel);
            diagnosticMaxRaw = std::max(diagnosticMaxRaw, event.travel);
            if (event.travel)
                diagnosticMinPositiveRaw = std::min(diagnosticMinPositiveRaw, event.travel);
            if (diagnosticOld == 0 && diagnosticMilli != 0) ++diagnosticPositiveEdges;
            if (diagnosticOld != 0 && diagnosticMilli == 0)
            {
                ++diagnosticZeroEdges;
                ++diagnosticReleases[diagnosticHid];
            }
            diagnosticPeakActive = std::max(diagnosticPeakActive, g_active.load(std::memory_order_relaxed));
        }
#endif
    };
    const auto onMalformed = [&]() {
        if (IsStandardUsb(c.attributes) && !invalidStreamLogged) {
            LogAttempt(c, proof, "stream_read", "malformed_live_report");
            invalidStreamLogged = true;
        }
    };
    const auto onTick = [&]() {
        const auto nowMs = GetTickCount64();
        if (nowMs - lastRollup >= 1000)
        {
            const auto total = g_updates.load(); const auto live = g_liveEvents.load();
            const auto delta = live - lastRollupLive;
            g_hz10.store(static_cast<std::uint32_t>(delta * 10000ull / std::max<ULONGLONG>(1, nowMs - lastRollup)));
            if (intervalCount) { g_avgUs.store(static_cast<std::uint32_t>(intervalSum / intervalCount)); g_maxUs.store(static_cast<std::uint32_t>(std::min<std::uint64_t>(maxInterval, 0xffffffffull))); }
            DebugLog_WriteBuffered(L"[aula.w669.telemetry] live_event_hz=%.1f live_events=%llu publications=%llu active=%u mapped=%u avg_event_interval_us=%u max_event_interval_us=%u failures=%llu last_age_ms=%llu",
                g_hz10.load() / 10.0, static_cast<unsigned long long>(live),
                static_cast<unsigned long long>(total), g_active.load(), g_mapped.load(),
                g_avgUs.load(), g_maxUs.load(), static_cast<unsigned long long>(g_failures.load()),
                static_cast<unsigned long long>(g_lastMs.load() ? nowMs - g_lastMs.load() : 0));
#if defined(HALLJOY_DIAGNOSTIC)
            DebugLog_WriteBuffered(L"[aula.w669.diagnostic] elapsed_ms=%llu unique_pressed_keys=%u peak_simultaneous=%u positive_edges=%llu release_to_zero_edges=%llu min_positive_raw=%u max_raw=%u active_now=%u",
                static_cast<unsigned long long>(nowMs - diagnosticStartedMs), diagnosticUnique,
                diagnosticPeakActive, static_cast<unsigned long long>(diagnosticPositiveEdges),
                static_cast<unsigned long long>(diagnosticZeroEdges),
                diagnosticMinPositiveRaw == 0xffff ? 0 : diagnosticMinPositiveRaw,
                diagnosticMaxRaw, g_active.load(std::memory_order_relaxed));
#endif
            lastRollup = nowMs; lastRollupLive = live;
        }
        if (nowMs - lastReleaseLog >= 10000)
        {
            reportRelease(nowMs);
            lastReleaseLog = nowMs;
        }
    };
#if defined(HALLJOY_RUST_MAPPING)
    struct Adapter {
        Transport* session;
        DWORD readError{}, writeError{}, unsubscribeError{};
        unsigned consecutive{};
    } state{ &s };
    W669Port port{
        &state,
        [] { return g_stop.load(std::memory_order_acquire); },
        [](void* opaque, const uint8_t* bytes) -> bool {
            auto& host = *static_cast<Adapter*>(opaque);
            aula_w669::Report command{};
            std::memcpy(command.data(), bytes, command.size());
            const bool sent = host.session->Send(command);
            auto& error = command[6] == 2 ? host.writeError : host.unsubscribeError;
            error = sent ? ERROR_SUCCESS : GetLastError();
            return sent;
        },
        [](void* opaque, uint8_t* bytes, uint32_t timeout) -> int32_t {
            auto& host = *static_cast<Adapter*>(opaque);
            aula_w669::Report reply{};
            if (host.session->Read(&reply, timeout)) {
                std::memcpy(bytes, reply.data(), reply.size());
                host.consecutive = 0;
                host.readError = 0;
                return 1;
            }
            const auto e = GetLastError();
            if (e == WAIT_TIMEOUT || g_stop.load(std::memory_order_acquire)) return 0;
            g_failures.fetch_add(1, std::memory_order_relaxed);
            host.readError = e;
            ++host.consecutive;
            return e == ERROR_DEVICE_NOT_CONNECTED || e == ERROR_INVALID_HANDLE ||
                e == ERROR_BAD_COMMAND || e == ERROR_GEN_FAILURE || e == ERROR_FILE_NOT_FOUND ||
                e == ERROR_OPERATION_ABORTED ? -2 : -1;
        }
    };
    bool enabled = false;
    auto observe = [&](uint32_t kind, const uint16_t* data) -> bool {
        switch (kind) {
        case 0:
            enabled = true;
            announce();
            return true;
        case 1:
            onSample({ static_cast<uint8_t>(data[0]), static_cast<uint8_t>(data[1]), data[2], 0 }, data[3]);
            break;
        case 2: onMalformed(); break;
        case 3: break;
        case 4:
            g_connected.store(false, std::memory_order_release);
            Clear();
            return true;
        default: return false;
        }
        onTick();
        return true;
    };
    const bool clean = halljoy_w669_stream_v1(&port, proof.map.data(), proof.win68Physical,
        releaseFloor, &observe, [](void* context, uint32_t kind, const uint16_t* data) -> bool {
            try { return (*static_cast<decltype(observe)*>(context))(kind, data); }
            catch (...) { return false; }
        });
    if (!enabled) LogAttempt(c, proof, "subscribe", "write_failed", state.writeError);
    if (!clean && state.readError) {
        LogAttempt(c, proof, "stream_read", "failed", state.readError);
        StabilityTrace_Write(L"WARN", L"aula-w669", L"session.read_failed",
            L"win32=%lu consecutive=%u action=reconnect", state.readError, state.consecutive);
    }
    LogAttempt(c, proof, "unsubscribe", state.unsubscribeError ? "write_failed" : "ok", state.unsubscribeError);
#else
    unsigned consecutiveReadFailures = 0;
    while (!g_stop.load(std::memory_order_acquire))
    {
        aula_w669::Report r{};
        const bool received = s.Read(&r, 100);
        if (!received)
        {
            const DWORD readError = GetLastError();
            const bool expectedStopCancellation =
                g_stop.load(std::memory_order_acquire) &&
                (readError == ERROR_OPERATION_ABORTED || readError == ERROR_INVALID_HANDLE);
            if (expectedStopCancellation)
            {
                StabilityTrace_Write(L"INFO", L"aula-w669", L"protocol.cancelled",
                    L"operation=read win32=%lu reason=stop", readError);
                break;
            }
            if (readError != WAIT_TIMEOUT)
            {
                g_failures.fetch_add(1, std::memory_order_relaxed);
                // A removed or broken device fails immediately and forever.
                // Leave the session so published depth is cleared and the
                // worker reconnects, instead of spinning with stale keys.
                const bool deviceGone = readError == ERROR_DEVICE_NOT_CONNECTED ||
                    readError == ERROR_INVALID_HANDLE || readError == ERROR_BAD_COMMAND ||
                    readError == ERROR_GEN_FAILURE || readError == ERROR_FILE_NOT_FOUND ||
                    readError == ERROR_OPERATION_ABORTED;
                if (deviceGone || ++consecutiveReadFailures >= 3)
                {
                    LogAttempt(c, proof, "stream_read", "failed", readError);
                    StabilityTrace_Write(L"WARN", L"aula-w669", L"session.read_failed",
                        L"win32=%lu consecutive=%u action=reconnect", readError, consecutiveReadFailures);
                    DebugLog_Write(L"[aula.w669.session] read failed win32=%lu; reconnecting", readError);
                    break;
                }
            }
        }
        else
        {
            consecutiveReadFailures = 0;
        }
        aula_w669::LiveEvent event{};
        if (received && aula_w669::DecodeLiveEvent(r.data(), r.size(), &event))
            onSample(event, aula_w669::ApplyReleaseFloor(event.travel, releaseFloor));
        else if (received && r[0] == 1 && r[1] == 0x21 && r[6] == 0x01)
            onMalformed();
        onTick();
    }
#endif
    reportRelease(GetTickCount64() + 1000);
#if defined(HALLJOY_DIAGNOSTIC)
    DebugLog_Write(L"[aula.w669.session_summary] duration_ms=%llu unique_pressed_keys=%u peak_simultaneous=%u positive_edges=%llu release_to_zero_edges=%llu min_positive_raw=%u max_raw=%u active_at_stop=%u session_live_events=%llu failures=%llu",
        static_cast<unsigned long long>(GetTickCount64() - diagnosticStartedMs),
        diagnosticUnique, diagnosticPeakActive,
        static_cast<unsigned long long>(diagnosticPositiveEdges),
        static_cast<unsigned long long>(diagnosticZeroEdges),
        diagnosticMinPositiveRaw == 0xffff ? 0 : diagnosticMinPositiveRaw,
        diagnosticMaxRaw, g_active.load(std::memory_order_relaxed),
        static_cast<unsigned long long>(g_liveEvents.load(std::memory_order_relaxed) - diagnosticStartedLive),
        static_cast<unsigned long long>(g_failures.load(std::memory_order_relaxed)));
    for (std::size_t hid = 0; hid < diagnosticEvents.size(); ++hid)
        if (diagnosticEvents[hid])
            DebugLog_Write(L"[aula.w669.coverage] hid=%02X events=%llu releases=%llu min_raw=%u max_raw=%u final_milli=%u",
                static_cast<unsigned>(hid),
                static_cast<unsigned long long>(diagnosticEvents[hid]),
                static_cast<unsigned long long>(diagnosticReleases[hid]),
                diagnosticMin[hid], diagnosticMax[hid],
                g_milli[hid].load(std::memory_order_relaxed));
#endif
#if defined(HALLJOY_RUST_MAPPING)
    return enabled;
#else
    const bool unsubscribed = s.Send(aula_w669::BuildUnsubscribeRequest(proof.win68Physical));
    LogAttempt(c, proof, "unsubscribe", unsubscribed ? "ok" : "write_failed",
        unsubscribed ? 0 : GetLastError());
    g_connected.store(false, std::memory_order_release);
    Clear();
    return true;
#endif
}

bool Claim(const Candidate& candidate, const Proof& proof)
{
    const bool claimed = NativeAnalogRouting_Claim(candidate.attributes.VendorID,
        candidate.attributes.ProductID, candidate.path.c_str(), NativeAnalogProtocol::AulaW669);
    LogAttempt(candidate, proof, "routing", claimed ? "claimed" : "collision");
    return claimed;
}

bool Run(const Candidate& c)
{
    Proof proof{};
    if (!Prove(c, &proof)) return false;
    Session session(c, proof.exclusive, proof.useControlWrite);
    return RunSession(c, proof, session);
}

std::uint32_t WorkerBody()
{
    while (!g_stop.load(std::memory_order_acquire))
    {
        const auto candidates = Enumerate(true, true); g_present.store(!candidates.empty());
        bool ran = false; for (const auto& c : candidates) if ((ran = Run(c))) break;
        g_connected.store(false); { std::lock_guard<std::mutex> lock(g_handleMutex); g_activeHandle = INVALID_HANDLE_VALUE; }
        Clear(); if (g_stop.load()) break;
        WaitForSingleObject(g_wake, ran ? 200 : kReconnectMs); ResetEvent(g_wake);
    }
    g_present.store(false); g_running.store(false); return 0;
}

void WorkerFault(const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_fault.store(record.kind, std::memory_order_release); g_stop.store(true);
    g_connected.store(false); g_present.store(false); Clear();
    StabilityTrace_WriteCritical(L"ERROR", L"aula-w669", L"worker.fault",
        L"kind=%u neutralized=1", static_cast<unsigned>(record.kind));
}

void WorkerComplete(const halljoy::worker::WorkerExceptionRecord& record) noexcept
{
    g_running.store(false);
    StabilityTrace_Write(record.kind == halljoy::worker::WorkerExceptionKind::None ? L"INFO" : L"ERROR",
        L"aula-w669", L"worker.exit", L"fault_kind=%u", static_cast<unsigned>(record.kind));
}

unsigned __stdcall Worker(void*) noexcept
{
    return static_cast<unsigned>(halljoy::worker::RunWorkerEntryBarrier(
        [] { return WorkerBody(); }, WorkerFault, WorkerComplete, 0xE0669001u));
}

bool Prepare()
{
    // Resume resets routing claims: reuse the result only while ours remains.
    if (g_prepared.load()) {
        if (!Enumerate(true, false).empty()) { std::lock_guard<std::mutex> lock(g_routeMutex); return !g_routedPids.empty(); }
        g_prepared.store(false);
    }
    auto candidates = Enumerate(false, true); std::vector<std::uint16_t> routed;
    for (const auto& c : candidates)
    {
        Proof proof{};
        if (!Prove(c, &proof)) continue;
        if (Claim(c, proof)) routed.push_back(c.attributes.ProductID);
    }
    g_present.store(!routed.empty(), std::memory_order_release);
    { std::lock_guard<std::mutex> lock(g_routeMutex); g_routedPids = std::move(routed); }
    g_prepared.store(true); return !g_routedPids.empty();
}

bool Start()
{
    std::lock_guard<std::mutex> lock(g_serviceMutex); if (!g_prepared.load()) Prepare();
    { std::lock_guard<std::mutex> route(g_routeMutex); if (g_routedPids.empty()) return false; }
    if (g_thread) return g_running.load(); g_stop.store(false); g_running.store(true);
    g_fault.store(halljoy::worker::WorkerExceptionKind::None, std::memory_order_release);
    { std::lock_guard<std::mutex> signal(g_signalMutex); g_wake = CreateEventW(nullptr, TRUE, FALSE, nullptr); }
    if (!g_wake) { g_running.store(false); return false; }
    unsigned id = 0; g_thread = reinterpret_cast<HANDLE>(_beginthreadex(nullptr, 0, Worker, nullptr, 0, &id));
    if (!g_thread) { std::lock_guard<std::mutex> signal(g_signalMutex); CloseHandle(g_wake); g_wake = nullptr; g_running.store(false); return false; }
    StabilityTrace_Write(L"INFO", L"aula-w669", L"start.ok", L"thread_id=%u", id); return true;
}

halljoy::lifecycle::StopResult Stop(halljoy::lifecycle::GenerationId generation)
{
    std::lock_guard<std::mutex> lock(g_serviceMutex); if (!g_thread) return NativeAnalogBackendStopJoined(generation);
    g_stop.store(true); if (g_wake) SetEvent(g_wake);
    { std::lock_guard<std::mutex> active(g_handleMutex); if (g_activeHandle != INVALID_HANDLE_VALUE) CancelIoEx(g_activeHandle, nullptr); }
    const DWORD wait = WaitForSingleObject(g_thread, kStopTimeoutMs);
    if (wait != WAIT_OBJECT_0) return halljoy::lifecycle::ObserveWorkerJoin(generation,
        wait == WAIT_TIMEOUT ? halljoy::lifecycle::JoinWaitStatus::TimedOut : halljoy::lifecycle::JoinWaitStatus::Failed,
        wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError());
    CloseHandle(g_thread); g_thread = nullptr;
    { std::lock_guard<std::mutex> signal(g_signalMutex); if (g_wake) CloseHandle(g_wake); g_wake = nullptr; }
    g_running.store(false); g_connected.store(false); Clear(); return NativeAnalogBackendStopJoined(generation);
}

void Notify() { std::lock_guard<std::mutex> lock(g_signalMutex); if (g_wake) SetEvent(g_wake); }
bool Present() { if (!g_prepared.load()) Prepare(); return g_present.load(); }
bool Connected() { return g_connected.load(); }
bool Owns(std::uint16_t hid) { return hid < g_owned.size() && g_connected.load() && g_owned[hid].load(); }
float GetDepth(std::uint16_t hid) {
    return Owns(hid) ? g_physical.ReadDepth(hid, GetTickCount64(), ~std::uint64_t{0}).value : 0.0f;
}
std::uint16_t Get(std::uint16_t hid) { return Owns(hid) ? g_milli[hid].load() : 0; }
void Telemetry(NativeAnalogBackendTelemetry* out)
{
    const auto identity = g_verifiedLayoutToken.load(std::memory_order_acquire);
    if (!out) return; *out = {}; out->present = g_present.load(); out->connected = g_connected.load();
    if (out->connected && identity == g_verifiedLayoutToken.load(std::memory_order_acquire))
        out->verifiedLayoutToken = identity;
    out->vendorId = g_vid.load(); out->productId = g_pid.load(); out->usagePage = kUsagePage; out->usage = kUsage;
    out->mappedKeys = g_mapped.load(); out->activeKeys = g_active.load(); out->nominalRawLevels = g_maxTravel.load() + 1u;
    out->inputReportBytes = g_inputBytes.load(); out->outputReportBytes = g_outputBytes.load(); out->updateHz10 = g_hz10.load();
    out->averageIntervalUs = g_avgUs.load(); out->maximumIntervalUs = g_maxUs.load(); out->successfulUpdates = g_updates.load(); out->failedUpdates = g_failures.load();
    const auto last = g_lastMs.load(), now = GetTickCount64(); out->lastUpdateAgeMs = last && now >= last ? static_cast<std::uint32_t>(std::min<std::uint64_t>(now-last, 0xffffffffull)) : 0;
    _snwprintf_s(out->status, _countof(out->status), _TRUNCATE, UiText(L"W669 adaptive stream, %u mapped, max=%u"), out->mappedKeys, g_maxTravel.load());
}

// Reconstructed reports. The support log contains HID metadata, without report bytes.
class Win68Replay
{
public:
    const char* product = "SI2828HEARGB";
    const wchar_t* descriptor = L"WIN 68 HE";
    std::uint16_t maximum = 1024;
    std::uint8_t travelReplyLength = 6;
    bool allowOpen = true;
    bool enableFails = false;
    bool queriedAssignments = false;
    bool subscribed = false;
    bool unsubscribed = false;
    bool validMask = false;
    bool samplesVerified = true;
    unsigned commands = 0;
    unsigned steps = 0;

    bool Open()
    {
        SetLastError(allowOpen ? ERROR_SUCCESS : ERROR_SHARING_VIOLATION);
        return allowOpen;
    }

    HANDLE Native() const { return INVALID_HANDLE_VALUE; }
    std::wstring Product() const { return descriptor; }

    bool Send(const aula_w669::Report& request)
    {
        ++commands;
        if (request == aula_w669::BuildDeviceInfoRequest())
        {
            if (!product) return false;
            const std::string csv = std::string("board,chip,variant,region,") + product + ",V3_17_08";
            reply = {};
            reply[0] = 1;
            reply[1] = 0x0d;
            reply[5] = static_cast<std::uint8_t>(5 + csv.size());
            std::memcpy(reply.data() + 6, csv.data(), csv.size());
            responsePending = true;
            return true;
        }
        if (request == aula_w669::BuildKeyMapRequest())
        {
            queriedAssignments = true;
            SetLastError(ERROR_NOT_SUPPORTED);
            return false;
        }
        if (request[1] == 0x21 && request[6] == 0x04)
        {
            const bool win68 = !product || std::strcmp(product, "SI2825HEARGB") != 0;
            if (request[5] != (win68 ? 0x18 : 0)) return false;
            reply = {};
            reply[0] = 1; reply[1] = 0x21; reply[5] = travelReplyLength; reply[6] = 4;
            reply[7] = static_cast<std::uint8_t>(maximum); reply[8] = 1;
            reply[10] = static_cast<std::uint8_t>(maximum >> 8); reply[11] = 8;
            responsePending = true;
            return true;
        }
        if (request == aula_w669::BuildPollRateQuery())
        {
            if (!maximum) return false;
            reply = {};
            reply[0] = 1; reply[1] = 0x21; reply[5] = 2; reply[6] = 9;
            responsePending = true;
            return true;
        }
        if (request[1] == 0x21 && request[6] == 0x02)
        {
            const auto factory = aula_w669::Win68FactoryMap();
            validMask = true;
            for (std::size_t p = 0; p < factory.size(); ++p)
            {
                const bool enabled = (request[7 + p % aula_w669::kColumns] &
                    (1u << (p / aula_w669::kColumns))) != 0;
                validMask &= enabled == (factory[p] != 0);
            }
            subscribed = !enableFails;
            SetLastError(subscribed ? ERROR_SUCCESS : ERROR_ACCESS_DENIED);
            return subscribed;
        }
        if (request[1] == 0x21 && request[6] == 0x03)
        {
            unsubscribed = request[5] == 0x18;
            return unsubscribed;
        }
        return false;
    }

    bool Read(aula_w669::Report* out, DWORD)
    {
        if (responsePending)
        {
            responsePending = false;
            *out = reply;
            return true;
        }
        if (!subscribed)
        {
            SetLastError(ERROR_NOT_SUPPORTED);
            return false;
        }
        const auto token = g_verifiedLayoutToken.load();
        const auto* preset = halljoy::layout_identity::Match(token);
        const auto factory = aula_w669::Win68FactoryMap();
        constexpr unsigned first = 2 * aula_w669::kColumns;
        constexpr unsigned second = first + 1;
        const auto position = steps == 2 || steps == 4 ? second : first;
        samplesVerified &= g_mapped.load() == 68;
        if (steps == 0)
            samplesVerified &= !g_connected.load() && !token;
        else
            samplesVerified &= preset && wcscmp(preset, L"Aula WIN 68 HE Standard ANSI") == 0 &&
                g_connected.load() && halljoy::keyboard_support::NativeNotice(
                    static_cast<unsigned>(NativeAnalogProtocol::AulaW669), token, true, g_pid.load()) == 0;
        std::uint16_t travel = 0;
        switch (steps++)
        {
        case 0: break; // First valid report is a release.
        case 1: samplesVerified &= Get(factory[first]) == 0; travel = maximum / 2; break;
        case 2: samplesVerified &= Get(factory[first]) == 500; travel = maximum; break;
        case 3: samplesVerified &= Get(factory[second]) == 1000 && g_active.load() == 2; break;
        case 4: samplesVerified &= Get(factory[first]) == 0 && g_active.load() == 1; break;
        default:
            samplesVerified &= !Get(factory[first]) && !Get(factory[second]) && !g_active.load();
            g_stop.store(true);
            SetLastError(ERROR_OPERATION_ABORTED);
            return false;
        }
        *out = {};
        (*out)[0] = 1; (*out)[1] = 0x21; (*out)[5] = 5; (*out)[6] = 1;
        (*out)[7] = static_cast<std::uint8_t>(position / aula_w669::kColumns);
        (*out)[8] = static_cast<std::uint8_t>(position % aula_w669::kColumns);
        (*out)[9] = static_cast<std::uint8_t>(travel);
        (*out)[10] = static_cast<std::uint8_t>(travel >> 8);
        return true;
    }

private:
    aula_w669::Report reply{};
    bool responsePending = false;
};
}

int AulaW669_TestWin68()
{
    Candidate candidate{};
    candidate.path = L"win68-self-test";
    candidate.attributes.VendorID = kKnownVendor;
    candidate.attributes.ProductID = kSharedStandardPid;
    candidate.caps.UsagePage = kUsagePage;
    candidate.caps.Usage = kUsage;
    candidate.caps.InputReportByteLength = candidate.caps.OutputReportByteLength = 64;

    int presetIndex = 0;
    for (; presetIndex < KeyboardLayout_GetPresetCount(); ++presetIndex)
        if (!wcscmp(KeyboardLayout_GetPresetName(presetIndex), L"Aula WIN 68 HE Standard ANSI")) break;
    if (presetIndex == KeyboardLayout_GetPresetCount()) return 1;

    const struct { const char* product; std::uint8_t length; } scenarios[] = {
        { "SI2828HEARGB", 6 }, { "SI2828KZHEARGB", 5 }, { nullptr, 0 },
    };
    Proof proof{};
    for (const auto& scenario : scenarios)
    {
        Win68Replay discovery;
        discovery.product = scenario.product;
        discovery.travelReplyLength = scenario.length;
        if (!ProveTransport(discovery, candidate, proof) || !proof.win68Physical ||
            proof.mapped != 68 || discovery.queriedAssignments || !Claim(candidate, proof)) return 2;
        Win68Replay active;
        active.product = scenario.product;
        active.travelReplyLength = scenario.length;
        g_stop.store(false);
        if (!RunSession(candidate, proof, active) || !active.subscribed || !active.unsubscribed ||
            !active.validMask || !active.samplesVerified || active.steps != 6 ||
            active.queriedAssignments || g_connected.load() || g_verifiedLayoutToken.load()) return 3;
    }
    g_stop.store(false);
    NativeAnalogRouting_Reset();
    if (!NativeAnalogRouting_Claim(kKnownVendor, kSharedStandardPid, candidate.path.c_str(),
            NativeAnalogProtocol::AulaWin60He) || Claim(candidate, proof)) return 4;
    NativeAnalogRouting_Reset();

    auto otherCollection = candidate;
    otherCollection.caps.Usage = 0x92;
    Win68Replay wrongShape;
    Proof rejected{};
    if (ProveTransport(wrongShape, otherCollection, rejected) || wrongShape.commands) return 5;
    Win68Replay wrongProduct;
    wrongProduct.product = "SI2825HEARGB";
    if (ProveTransport(wrongProduct, candidate, rejected) || !wrongProduct.queriedAssignments ||
        wrongProduct.subscribed || rejected.win68Physical) return 6;
    Win68Replay busy;
    busy.allowOpen = false;
    if (ProveTransport(busy, candidate, rejected) || busy.commands) return 7;
    Win68Replay badTravel;
    badTravel.maximum = 0;
    badTravel.travelReplyLength = 5;
    if (ProveTransport(badTravel, candidate, rejected) || badTravel.subscribed ||
        badTravel.queriedAssignments) return 8;
    Win68Replay changed;
    changed.product = "SI2825HEARGB";
    if (RunSession(candidate, proof, changed) || changed.subscribed || changed.commands != 1) return 9;
    Win68Replay cancelled;
    cancelled.product = nullptr;
    g_stop.store(true);
    if (RunSession(candidate, proof, cancelled) || cancelled.subscribed || cancelled.validMask) return 10;
    g_stop.store(false);
    Win68Replay enableError;
    enableError.product = nullptr;
    enableError.enableFails = true;
    if (RunSession(candidate, proof, enableError) || !enableError.validMask || g_connected.load()) return 11;
#if defined(HALLJOY_RUST_MAPPING)
    if (!enableError.unsubscribed) return 12;
#endif
    constexpr char receipt[] = "AULA_WIN68_SELF_TEST=PASS scenarios=3 negatives=8 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0 physical_channels=68 vendor_framing=1 short_descriptor_length=1 connected_after_sample=1\n";
    DWORD written = 0;
    return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), receipt, sizeof(receipt) - 1, &written, nullptr)
        && written == sizeof(receipt) - 1 ? 0 : 12;
}

const NativeAnalogBackendDescriptor& AulaW669_GetNativeBackendDescriptor()
{
    static const NativeAnalogBackendDescriptor d{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor), "aula-w669-adaptive",
        L"AULA W669 adaptive", NativeAnalogProtocol::AulaW669, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_StreamTransport | NativeAnalogBackendFlag_ReadOnlyProbe |
            NativeAnalogBackendFlag_ReversibleControlProbe | NativeAnalogBackendFlag_DynamicVidPid,
        &Prepare, &Start, &Stop, &Notify, &Present, &Connected, &Owns, &Get, &Telemetry , nullptr, +[](halljoy::observation::Sink sink) { g_physical.Observations(sink); }, nullptr, &GetDepth};
    return d;
}
