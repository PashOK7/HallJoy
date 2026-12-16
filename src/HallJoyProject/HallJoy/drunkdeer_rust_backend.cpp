#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include "drunkdeer_rust_backend.h"
#include "backend.h"
#include "first_run_layout.h"
#include "hid_io_operation.h"
#include "keyboard_layout.h"
#include "native_analog_backend.h"
#include "physical_analog_state.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "support_log.h"
#include "../../../third_party/UniversalAnalogPluginFixed/halljoy_drunkdeer_maps.h"

#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cwchar>
#include <cwctype>
#include <memory>
#include <string>
#include <thread>
#include <vector>

extern "C" std::uint8_t halljoy_drunkdeer_decode_depth_v2(std::uint8_t,
    const void*, std::size_t, float*);

namespace halljoy::drunkdeer_rust {
namespace {
namespace dd = halljoy::drunkdeer_identity;
using Report = std::array<std::uint8_t, 64>;
using Matrix = std::array<std::uint16_t, 126>;
using Travel = std::array<float, 126>;
constexpr auto kProtocol = NativeAnalogProtocol::DrunkDeerMatrixB6;
constexpr std::uint16_t kVendor = 0x352d;
constexpr std::uint64_t kTokenPrefix = 0x4444525300000000ull;
constexpr DWORD kTimeoutMs = 100;
constexpr DWORD kMaxOutputBytes = 4096;

// Antler's FD handler indexes the preview's physical offsets. Master has
// F13 at 15 and does not have the Home key at 36 used by the Ultra.
constexpr Matrix kA75MasterMap = {
    41,0,58,59,60,61,62,63,64,65,66,67,68,69,76,104,0,0,0,0,0,
    53,30,31,32,33,34,35,36,37,38,39,45,46,42,0,0,0,0,0,0,0,
    43,20,26,8,21,23,28,24,12,18,19,47,48,49,0,75,0,0,0,0,0,
    57,4,22,7,9,10,11,13,14,15,51,52,0,40,0,78,0,0,0,0,0,
    225,0,29,27,6,25,5,17,16,54,55,56,0,229,82,77,0,0,0,0,0,
    224,227,226,0,0,0,44,0,0,0,230,1033,1027,0,80,81,79,0,0,0,0,
};

struct AntlerRevision {
    std::uint16_t pid;
    std::array<std::uint8_t, 3> signature;
    dd::Model map;
    const wchar_t* name;
    dd::Tracking mode = dd::Tracking::HighPrecision;
    const Matrix* mapOverride = nullptr;
};

// Verified USB IDs, identity replies, and physical maps from the Antler driver.
constexpr AntlerRevision kAntlerRevisions[] = {
    {0x2390, {11, 2, 3}, dd::Model::G65, L"DrunkDeer G65 M1"},
    {0x23b4, {11, 16, 1}, dd::Model::G65, L"DrunkDeer G65 M2"},
    {0x23b5, {11, 18, 1}, dd::Model::G65, L"DrunkDeer G65 M3"},
    {0x2394, {11, 3, 3}, dd::Model::G60, L"DrunkDeer G60 M1"},
    {0x23b3, {11, 19, 1}, dd::Model::G60, L"DrunkDeer G60 M2"},
    {0x23b6, {11, 21, 1}, dd::Model::G60, L"DrunkDeer G60 M3"},
    {0x2387, {11, 4, 4}, dd::Model::A75Ansi, L"DrunkDeer A75 Ultra", dd::Tracking::Wide},
    {0x2387, {11, 5, 4}, dd::Model::A75Ansi, L"DrunkDeer A75 Master", dd::Tracking::Wide, &kA75MasterMap},
    {0x238f, {11, 5, 4}, dd::Model::A75Ansi, L"DrunkDeer A75 Master", dd::Tracking::Wide, &kA75MasterMap},
    {0x238f, {11, 2, 5}, dd::Model::G65, L"DrunkDeer G65 Lite", dd::Tracking::Legacy},
    {0x2382, {11, 2, 5}, dd::Model::G65, L"DrunkDeer G65 Lite", dd::Tracking::Legacy},
};

constexpr bool AntlerProduct(std::uint16_t pid) {
    for (const auto& revision : kAntlerRevisions)
        if (revision.pid == pid) return true;
    return false;
}

constexpr const AntlerRevision* AntlerRevisionFor(std::uint16_t pid,
    const std::array<std::uint8_t, 3>& signature) {
    for (const auto& revision : kAntlerRevisions)
        if (revision.pid == pid && revision.signature == signature) return &revision;
    return nullptr;
}

bool IdentityMatches(std::uint16_t pid, const dd::Identity& identity) {
    return AntlerRevisionFor(pid, identity.signature) || dd::MatchesProduct(identity.model, pid) ||
        // The vendor filters 238F and then dispatches by the live identity.
        (pid == 0x238f && identity.model != dd::Model::Unknown);
}

constexpr DWORD OutputWireBytes(DWORD outputBytes) {
    if (!outputBytes || outputBytes > kMaxOutputBytes) return 0;
    return (std::max)(outputBytes, static_cast<DWORD>(Report{}.size()));
}
enum class DecodeResult : std::uint8_t { Incomplete, Invalid, Ready };
static_assert(static_cast<unsigned>(dd::Tracking::Legacy) == 0 &&
    static_cast<unsigned>(dd::Tracking::HighPrecision) == 1 &&
    static_cast<unsigned>(dd::Tracking::Wide) == 2);

struct Handle {
    HANDLE value;
    explicit Handle(HANDLE handle) : value(handle) {}
    ~Handle() { if (Valid()) CloseHandle(value); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    bool Valid() const { return value && value != INVALID_HANDLE_VALUE; }
};

struct Target {
    static constexpr auto vid = kVendor;
    std::wstring path;
    std::uint16_t pid = 0, page = 0, usage = 0;
    dd::Identity identity{};
    DWORD wireOutputBytes = static_cast<DWORD>(Report{}.size());

    const AntlerRevision* Revision() const { return AntlerRevisionFor(pid, identity.signature); }

    dd::Tracking Mode() const {
        const auto* revision = Revision();
        return revision ? revision->mode : dd::TrackingMode(identity.model, identity.firmware);
    }

    const Matrix& DepthMap() const;
};

std::uint64_t LayoutToken(dd::Model model) {
    return model >= dd::Model::A75Ansi && model <= dd::Model::G75Jis
        ? kTokenPrefix | static_cast<std::uint8_t>(model) : 0;
}

bool KnownProduct(std::uint16_t pid) {
    return pid == dd::Product(dd::Model::G65) || pid == dd::Product(dd::Model::A75Ansi) ||
        pid == dd::Product(dd::Model::G60) || pid == dd::Product(dd::Model::G75Ansi) ||
        pid == dd::Product(dd::Model::G75Jis);
}

// Discovery and Probe run serially under this protocol's route-set lock.
std::vector<std::string> rejectedAntlerPaths;

std::vector<Target> Discover() {
    GUID hid{};
    HidD_GetHidGuid(&hid);
    const auto set = SetupDiGetClassDevsW(&hid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) return {};
    struct Guard { HDEVINFO set; ~Guard() { SetupDiDestroyDeviceInfoList(set); } } guard{set};
    std::vector<Target> result;
    std::vector<std::string> presentPaths;
    bool complete = false;
    bool pathsReadable = true;
    for (DWORD i = 0; i < 512; ++i) {
        SP_DEVICE_INTERFACE_DATA iface{};
        iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(set, nullptr, &hid, i, &iface)) {
            complete = GetLastError() == ERROR_NO_MORE_ITEMS;
            break;
        }
        DWORD needed = 0;
        SetupDiGetDeviceInterfaceDetailW(set, &iface, nullptr, 0, &needed, nullptr);
        if (needed < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W) || needed > 4096) {
            pathsReadable = false;
            continue;
        }
        std::vector<std::uint8_t> data(needed);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(data.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, needed, nullptr, nullptr)) {
            pathsReadable = false;
            continue;
        }
        std::wstring path = detail->DevicePath;
        for (auto& ch : path) ch = static_cast<wchar_t>(towlower(ch));
        if (path.find(L"vid_352d&pid_") == std::wstring::npos) continue;
        if (!rejectedAntlerPaths.empty()) {
            auto token = native_hid::MakeInterfaceClaimToken(detail->DevicePath);
            const bool rejected = std::find(rejectedAntlerPaths.begin(), rejectedAntlerPaths.end(), token)
                != rejectedAntlerPaths.end();
            if (rejected) {
                presentPaths.push_back(std::move(token));
                continue;
            }
        }
        if (NativeAnalogRouting_IsClaimed(detail->DevicePath)) continue;
        Handle handle(halljoy::hid::OpenDevice(detail->DevicePath, 0,
            FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL));
        if (!handle.Valid()) continue;
        HIDD_ATTRIBUTES attributes{};
        attributes.Size = sizeof(attributes);
        if (!HidD_GetAttributes(handle.value, &attributes) || attributes.VendorID != kVendor) continue;
        const bool legacyProduct = KnownProduct(attributes.ProductID);
        const bool antlerOnly = !legacyProduct && AntlerProduct(attributes.ProductID);
        if (!legacyProduct && !antlerOnly) continue;
        PHIDP_PREPARSED_DATA prepared = nullptr;
        if (!HidD_GetPreparsedData(handle.value, &prepared)) continue;
        HIDP_CAPS caps{};
        const bool capsValid = HidP_GetCaps(prepared, &caps) == HIDP_STATUS_SUCCESS;
        std::array<std::uint8_t, kMaxOutputBytes> probe{};
        const auto wireOutputBytes = OutputWireBytes(caps.OutputReportByteLength);
        const bool collectionMatches = !antlerOnly || (caps.UsagePage == 0xff00 && caps.Usage == 0);
        const bool compatible = capsValid && collectionMatches && wireOutputBytes &&
            caps.InputReportByteLength == Report{}.size() &&
            (HidP_InitializeReportForID(HidP_Input, 4, prepared, reinterpret_cast<PCHAR>(probe.data()),
                caps.InputReportByteLength) == HIDP_STATUS_SUCCESS ||
             (legacyProduct && HidP_InitializeReportForID(HidP_Output, 4, prepared,
                reinterpret_cast<PCHAR>(probe.data()), caps.OutputReportByteLength) == HIDP_STATUS_SUCCESS));
        HidD_FreePreparsedData(prepared);
        if (!compatible) {
            if (antlerOnly && capsValid && collectionMatches)
                SupportLog_Event("drunkdeer.rust.report_caps", attributes.ProductID,
                    SupportLog_Data((std::uint32_t(caps.InputReportByteLength) << 16) | caps.OutputReportByteLength));
            continue;
        }
        result.push_back({detail->DevicePath, attributes.ProductID, caps.UsagePage, caps.Usage, {}, wireOutputBytes});
    }
    if (complete && pathsReadable) {
        std::erase_if(rejectedAntlerPaths, [&](const auto& token) {
            return std::find(presentPaths.begin(), presentPaths.end(), token) == presentPaths.end();
        });
    }
    return result;
}

class CommandLock {
public:
    CommandLock(HANDLE mutex, HANDLE cancel) : mutex_(mutex) {
        const HANDLE waits[] = {mutex, cancel};
        const auto result = WaitForMultipleObjects(cancel ? 2 : 1, waits, FALSE, kTimeoutMs);
        acquired_ = result == WAIT_OBJECT_0 || result == WAIT_ABANDONED_0;
        error = acquired_ ? ERROR_SUCCESS : result == WAIT_TIMEOUT ? ERROR_TIMEOUT :
            result == WAIT_OBJECT_0 + 1 ? ERROR_OPERATION_ABORTED : GetLastError();
    }
    ~CommandLock() { if (acquired_) ReleaseMutex(mutex_); }
    CommandLock(const CommandLock&) = delete;
    CommandLock& operator=(const CommandLock&) = delete;
    DWORD error = ERROR_SUCCESS;
private:
    HANDLE mutex_;
    bool acquired_ = false;
};

DecodeResult Decode(dd::Tracking mode, const Report* reports, std::size_t count, Travel& depths) {
    return static_cast<DecodeResult>(halljoy_drunkdeer_decode_depth_v2(
        static_cast<std::uint8_t>(mode), reports, count, depths.data()));
}

class Session {
public:
    explicit Session(const Target& source)
        : device_(halljoy::hid::OpenDevice(source.path.c_str(), GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED)),
          openError_(device_.Valid() ? ERROR_SUCCESS : GetLastError()),
          event_(device_.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr),
          mutex_(event_.Valid() ? CreateMutexW(nullptr, FALSE, L"DrunkDeerMtx") : nullptr),
          wireOutputBytes_(source.wireOutputBytes) {
        if (!mutex_.Valid() && !openError_) openError_ = GetLastError();
    }

    DWORD Identify(std::uint16_t pid, HANDLE cancel, dd::Identity& identity) {
        if (openError_) return openError_;
        CommandLock lock(mutex_.value, cancel);
        if (lock.error) return lock.error;
        HidD_FlushQueue(device_.value);
        auto request = dd::Request();
        if (const auto error = Transfer(request, true, cancel, kTimeoutMs)) return error;
        Report reply{};
        if (const auto error = Transfer(reply, false, cancel, kTimeoutMs)) return error;
        identity = dd::Parse(reply.data(), reply.size());
        return IdentityMatches(pid, identity) ? ERROR_SUCCESS : ERROR_INVALID_DATA;
    }

    DWORD Read(dd::Tracking mode, HANDLE cancel, Travel& depths) {
        if (openError_) return openError_;
        CommandLock lock(mutex_.value, cancel);
        if (lock.error) return lock.error;
        HidD_FlushQueue(device_.value);
        const bool wide = mode == dd::Tracking::Wide;
        auto request = wide ? dd::WideTrackingRequest() : Report{4, 0xb6, 3, 1};
        if (const auto error = Transfer(request, true, cancel, kTimeoutMs)) return error;
        std::array<Report, 8> reports{};
        const auto deadline = GetTickCount64() + kTimeoutMs;
        const std::size_t limit = wide ? reports.size() : 3;
        for (std::size_t index = 0; index < limit; ++index) {
            const auto now = GetTickCount64();
            if (now >= deadline) return ERROR_TIMEOUT;
            if (const auto error = Transfer(reports[index], false, cancel,
                static_cast<DWORD>(deadline - now))) return error;
            const auto result = Decode(mode, reports.data(), index + 1, depths);
            if (result == DecodeResult::Ready) return ERROR_SUCCESS;
            if (result == DecodeResult::Invalid) return ERROR_INVALID_DATA;
        }
        return ERROR_INVALID_DATA;
    }

private:
    DWORD Transfer(Report& report, bool write, HANDLE cancel, DWORD timeout) {
        if (cancel && WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT) return ERROR_OPERATION_ABORTED;
        HidIoOperation io(device_.value, event_.value);
        DWORD error = ERROR_SUCCESS, bytes = 0;
        const auto packetBytes = static_cast<DWORD>(report.size());
        const auto bytesExpected = write ? wireOutputBytes_ : packetBytes;
        auto* data = report.data();
        if (write && bytesExpected > packetBytes) {
            std::copy(report.begin(), report.end(), paddedOutput_.begin());
            data = paddedOutput_.data();
        }
        const auto start = write ? io.StartWrite(data, bytesExpected, &error) :
            io.StartRead(data, bytesExpected, &error);
        if (start == HidIoOperation::StartResult::Failed) return error;
        if (start == HidIoOperation::StartResult::Pending) {
            const HANDLE waits[] = {event_.value, cancel};
            const auto result = WaitForMultipleObjects(cancel ? 2 : 1, waits, FALSE, timeout);
            if (result == WAIT_TIMEOUT) return ERROR_TIMEOUT;
            if (result == WAIT_OBJECT_0 + 1) return ERROR_OPERATION_ABORTED;
            if (result != WAIT_OBJECT_0) return GetLastError();
        }
        if (!io.Finish(&bytes, &error, false)) return error;
        return bytes == bytesExpected ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
    }

    Handle device_;
    DWORD openError_;
    Handle event_, mutex_;
    DWORD wireOutputBytes_;
    std::array<std::uint8_t, kMaxOutputBytes> paddedOutput_{};
};

const auto& Map(dd::Model model) {
    // The deployed B7 compatibility matrix is the A75 ANSI matrix. Unknown
    // identity keeps the layout token unset even when the frame is valid.
    if (model == dd::Model::Unknown) return dd::kA75Ansi;
    return *dd::TrackingMap(dd::TrackingSource(model));
}

const Matrix& Target::DepthMap() const {
    if (const auto* revision = Revision())
        return revision->mapOverride ? *revision->mapOverride : Map(revision->map);
    return Map(identity.model);
}

unsigned Bind(physical_analog::Publication& publication, const Matrix& map) {
    unsigned count = 0;
    for (std::size_t i = 0; i < map.size(); ++i)
        if (map[i] && publication.Bind(static_cast<std::uint8_t>(i + 1), map[i])) ++count;
    return count;
}

struct Published { bool changed = false; unsigned active = 0; };
Published Publish(physical_analog::Publication& publication, const Matrix& map,
    const Travel& depths, std::uint64_t now) {
    Published result{};
    for (std::size_t i = 0; i < map.size(); ++i) {
        if (!map[i]) continue;
        result.changed |= publication.PublishDepth(static_cast<std::uint8_t>(i + 1), depths[i], now);
        if (depths[i]) ++result.active;
    }
    return result;
}

struct PreparedPoll {
    std::shared_ptr<const Target> source;
    std::unique_ptr<Session> session;
    Travel initial{};
};

bool CanTryCompatibilityB7(const dd::Identity& identity, DWORD error) {
    return identity.model == dd::Model::Unknown &&
        (error == ERROR_TIMEOUT || error == ERROR_INVALID_DATA || error == ERROR_BAD_LENGTH);
}

template<typename Transport>
DWORD ReadInitial(Target& source, Transport& session, Travel& initial) {
    const auto error = session.Identify(source.pid, nullptr, source.identity);
    SupportLog_Event("drunkdeer.rust.identity", source.pid, SupportLog_Win32(error));
    if (error && (!KnownProduct(source.pid) || !CanTryCompatibilityB7(source.identity, error)))
        return error;
    if (!error) SupportLog_Event("drunkdeer.rust.firmware", source.identity.firmware);
    const auto read = session.Read(source.Mode(), nullptr, initial);
    SupportLog_Event("drunkdeer.rust.proof", static_cast<unsigned>(source.Mode()), SupportLog_Win32(read));
    return read;
}

std::unique_ptr<PreparedPoll> Probe(Target candidate) {
    auto found = std::make_shared<Target>(std::move(candidate));
    auto session = std::make_unique<Session>(*found);
    auto proof = std::make_unique<PreparedPoll>();
    if (const auto error = ReadInitial(*found, *session, proof->initial)) {
        if (!KnownProduct(found->pid) && error == ERROR_INVALID_DATA)
            rejectedAntlerPaths.push_back(native_hid::MakeInterfaceClaimToken(found->path));
        return {};
    }
    if (found->Revision() || !KnownProduct(found->pid))
        SupportLog_Event("drunkdeer.rust.antler_revision", found->pid);
    else if (found->identity.model == dd::Model::Unknown)
        SupportLog_Event("drunkdeer.rust.compat_b7", found->pid);
    proof->source = std::move(found);
    proof->session = std::move(session);
    return proof;
}

struct RouteDriver {
    using Target = drunkdeer_rust::Target;
    using Proof = PreparedPoll;
    static constexpr auto protocol = kProtocol;
    static constexpr auto routeLog = "drunkdeer.rust.route";
    static std::vector<Target> Discover() { return drunkdeer_rust::Discover(); }
    static std::unique_ptr<Proof> Probe(Target candidate) { return drunkdeer_rust::Probe(std::move(candidate)); }

    void SetPresence(bool found, bool busy) { present.store(found); accessBusy.store(busy); }
    void Recovering(const Target&, DWORD error, bool changed) {
        failureCount.fetch_add(1);
        SetPresence(error != ERROR_FILE_NOT_FOUND && error != ERROR_DEVICE_NOT_CONNECTED,
            NativeAnalog_IsAccessBusyError(error));
        if (changed) SupportLog_Event("drunkdeer.rust.read", 0, SupportLog_Win32(error));
    }
    void WorkerFault() noexcept {
        failureCount.fetch_add(1);
        SupportLog_Event("drunkdeer.rust.worker_fault", 1);
    }
    bool Present() const { return present.load(); }
    bool Connected() const { return connected.load(); }
    bool Owns(std::uint16_t code) const { return values.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return values.Read(code, GetTickCount64()).milli; }
    float GetDepth(std::uint16_t code) const { return values.ReadDepth(code, GetTickCount64()).value; }
    void Observe(halljoy::observation::Sink sink) const { values.Observations(sink); }

    void Clear() noexcept {
        const bool wasConnected = connected.exchange(false);
        mapped.store(0);
        active.store(0);
        lastFrame.store(0);
        if (values.Clear() || wasConnected) RealtimeLoop_NotifyInputChanged();
    }

    void PublishFrame(const Target& source, const Travel& depths) {
        const auto now = GetTickCount64();
        const auto result = Publish(values, source.DepthMap(), depths, now);
        active.store(result.active);
        lastFrame.store(now);
        successCount.fetch_add(1);
        const bool first = !connected.exchange(true);
        if (first || result.changed) RealtimeLoop_NotifyInputChanged();
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<PreparedPoll> proof, HANDLE cancel) {
        Travel depths{};
        std::unique_ptr<Session> session;
        if (proof) {
            depths = proof->initial;
            session = std::move(proof->session);
        } else {
            session = std::make_unique<Session>(source);
            Target reopened{source};
            reopened.identity = {};
            const auto error = session->Identify(source.pid, cancel, reopened.identity);
            if (error && (!KnownProduct(source.pid) || source.Revision() || source.identity.model != dd::Model::Unknown ||
                !CanTryCompatibilityB7(reopened.identity, error))) return error;
            if (reopened.identity.model != source.identity.model || reopened.Revision() != source.Revision() ||
                reopened.Mode() != source.Mode())
                return ERROR_INVALID_DATA;
            if (const auto readError = session->Read(source.Mode(), cancel, depths)) return readError;
        }
        if (WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT) return ERROR_OPERATION_ABORTED;
        present.store(true);
        accessBusy.store(false);
        mapped.store(Bind(values, source.DepthMap()));
        PublishFrame(source, depths);
        while (WaitForSingleObject(cancel, 0) == WAIT_TIMEOUT) {
            const auto next = std::chrono::steady_clock::now() + std::chrono::milliseconds(1);
            if (const auto error = session->Read(source.Mode(), cancel, depths)) return error;
            if (WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT) break;
            PublishFrame(source, depths);
            std::this_thread::sleep_until(next);
        }
        return ERROR_OPERATION_ABORTED;
    }

    void Telemetry(const Target& source, NativeAnalogBackendTelemetry& result) const {
        auto* out = &result;
        out->present = Present();
        out->connected = Connected();
        out->accessBusy = accessBusy.load();
        out->vendorId = kVendor;
        out->productId = source.pid;
        out->usagePage = source.page;
        out->usage = source.usage;
        out->inputReportBytes = static_cast<std::uint32_t>(Report{}.size());
        out->outputReportBytes = source.wireOutputBytes;
        out->mappedKeys = mapped.load();
        out->activeKeys = active.load();
        out->nominalRawLevels = dd::FullScale(source.Mode()) + 1;
        out->successfulUpdates = successCount.load();
        out->failedUpdates = failureCount.load();
        const auto last = lastFrame.load();
        const auto now = GetTickCount64();
        if (last && last <= now) out->lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
        const auto token = KnownProduct(source.pid) && !source.Revision() ? LayoutToken(source.identity.model) : 0;
        if (out->connected) out->verifiedLayoutToken = token;
        out->genericProtocol = out->connected && (source.pid == 0x2387 || source.pid == 0x238f);
        if (const auto* name = MatchLayout(token))
            wcsncpy_s(out->deviceName, name, _TRUNCATE);
        else if (const auto* revision = source.Revision())
            wcsncpy_s(out->deviceName, revision->name, _TRUNCATE);
        else if (const auto* modelName = dd::Name(source.identity.model))
            swprintf_s(out->deviceName, L"%hs", modelName);
        else
            wcsncpy_s(out->deviceName, L"DrunkDeer (B7 compatibility)", _TRUNCATE);
    }

private:
    physical_analog::Publication values;
    std::atomic<bool> connected{false}, present{false}, accessBusy{false};
    std::atomic<unsigned> mapped{0}, active{0};
    std::atomic<std::uint64_t> successCount{0}, failureCount{0}, lastFrame{0};
};

rust_hid_stream::PolledHidRoutes<RouteDriver> route;


}

const wchar_t* MatchLayout(std::uint64_t token) {
    const auto model = static_cast<dd::Model>(token & 0xff);
    if (!token || token != LayoutToken(model)) return nullptr;
    return layout_selection::MatchDrunkDeer(kVendor, dd::Product(model), 6, 21, true, dd::Name(model));
}

int SelfTest() {
    struct AntlerReplay {
        Report identity{};
        std::array<Report, 5> frames{};
        std::size_t chunks = 0;
        unsigned reads = 0;

        DWORD Identify(std::uint16_t pid, HANDLE, dd::Identity& result) {
            result = dd::Parse(identity.data(), identity.size());
            return IdentityMatches(pid, result) ? ERROR_SUCCESS : ERROR_INVALID_DATA;
        }

        DWORD Read(dd::Tracking mode, HANDLE, Travel& output) {
            ++reads;
            return Decode(mode, frames.data(), chunks, output) == DecodeResult::Ready
                ? ERROR_SUCCESS : ERROR_INVALID_DATA;
        }
    };
    if (OutputWireBytes(0) || OutputWireBytes(kMaxOutputBytes + 1) ||
        OutputWireBytes(60) != 64 || OutputWireBytes(64) != 64 || OutputWireBytes(65) != 65 ||
        AntlerProduct(0x2388)) return 14;
    for (const auto& revision : kAntlerRevisions) {
        Target source{{}, revision.pid};
        AntlerReplay replay;
        replay.identity = {4, 0xa0, 2, 0};
        std::copy(revision.signature.begin(), revision.signature.end(), replay.identity.begin() + 5);
        Travel depths{};
        const bool wide = revision.mode == dd::Tracking::Wide;
        const auto scale = dd::FullScale(revision.mode);
        const unsigned esc = wide ? 0 : 21;
        const unsigned secondKey = wide ? 2 : 22;
        const auto firstByte = wide ? 4 + esc * 2 : 5 + esc;
        const auto secondByte = wide ? 4 + secondKey * 2 : 5 + secondKey;
        replay.chunks = wide ? 5 : 3;
        for (unsigned index = 0; index < replay.chunks; ++index)
            replay.frames[index] = wide ? Report{4, 0xfd, 6, static_cast<std::uint8_t>(index)} :
                Report{4, 0xb7, 0, 0, static_cast<std::uint8_t>(index)};
        replay.frames[0][firstByte] = static_cast<std::uint8_t>(scale / 2);
        if (wide) replay.frames[0][firstByte + 1] = static_cast<std::uint8_t>((scale / 2) >> 8);
        replay.frames[0][secondByte] = static_cast<std::uint8_t>(scale / 4);
        if (ReadInitial(source, replay, depths) || replay.reads != 1 ||
            depths[esc] != 0.5f || depths[secondKey] != 0.25f || source.Revision() != &revision) return 15;
        physical_analog::Publication values;
        const auto secondHid = static_cast<std::uint16_t>(wide ? 0x3a : 0x1e);
        const unsigned mappedKeys = wide ? 82u : revision.map == dd::Model::G60 ? 61u : 68u;
        if (Bind(values, source.DepthMap()) != mappedKeys ||
            Publish(values, source.DepthMap(), depths, 100).active != 2 ||
            values.Read(0x29, 100).milli != 500 || values.Read(secondHid, 100).milli != 250 ||
            (wide && values.Owns(104) != (revision.mapOverride != nullptr))) return 16;
        replay.frames[0][firstByte] = 0;
        if (wide) replay.frames[0][firstByte + 1] = 0;
        if (replay.Read(source.Mode(), nullptr, depths) ||
            Publish(values, source.DepthMap(), depths, 101).active != 1 ||
            values.Read(0x29, 101).milli || values.Read(secondHid, 101).milli != 250) return 17;
        if (!KnownProduct(source.pid)) {
            const auto signature = replay.identity;
            replay.identity[5] = 127;
            if (ReadInitial(source, replay, depths) != ERROR_INVALID_DATA || replay.reads != 2) return 18;
            replay.identity = signature;
        }
        replay.frames[2][wide ? 3 : 4] = 1; // Duplicate chunk never completes a frame.
        if (ReadInitial(source, replay, depths) != ERROR_INVALID_DATA || replay.reads != 3) return 19;
    }
    for (const auto mode : {dd::Tracking::Legacy, dd::Tracking::HighPrecision, dd::Tracking::Wide}) {
        const bool wide = mode == dd::Tracking::Wide;
        const unsigned chunks = wide ? 5 : 3;
        const unsigned limit = wide ? 700 : 255;
        for (unsigned raw = 0; raw <= limit; ++raw) {
            std::array<Report, 5> reports{};
            for (unsigned index = 0; index < chunks; ++index) {
                auto& report = reports[chunks - index - 1];
                report = wide ? Report{4, 0xfd, 6, static_cast<std::uint8_t>(index)} :
                    Report{4, 0xb7, 0, 0, static_cast<std::uint8_t>(index)};
                for (unsigned byte = wide ? 4 : 5; byte < report.size(); ++byte) {
                    report[byte] = static_cast<std::uint8_t>(raw);
                    if (wide) report[++byte] = static_cast<std::uint8_t>(raw >> 8);
                }
            }
            Travel depths{};
            if (Decode(mode, reports.data(), chunks, depths) != DecodeResult::Ready) return 1;
            const auto expected = dd::Travel(mode, raw);
            for (const auto depth : depths) if (std::abs(depth - expected) > 0.000001f) return 2;
        }
    }

    physical_analog::Publication publication;
    for (unsigned index = 1; index <= static_cast<unsigned>(dd::Model::A75Ultra); ++index) {
        const auto model = static_cast<dd::Model>(index);
        const auto token = LayoutToken(model);
        const auto* name = MatchLayout(token);
        if (model != dd::Model::A75Ultra) {
            BackendAnalogTelemetry input{};
            input.nativeIdentityDeviceCount = 1;
            input.nativeProtocolCount = 1;
            input.nativeProtocols[0].connected = true;
            input.nativeProtocols[0].present = true;
            input.nativeProtocols[0].verifiedLayoutToken = token;
            KeyboardLayout_SetAutomatic(true);
            KeyboardLayout_UpdateAutomatic(true, input);
            if (!name || !KeyboardLayout_IsAutomaticLocked() ||
                std::wstring_view(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex())) != name) return 3;
        } else if (name) return 4;
        if (!Bind(publication, Map(model))) return 5;
        const auto& map = Map(model);
        for (std::size_t pos = 0; pos < map.size(); ++pos) {
            Travel depths{};
            depths[pos] = 0.25f;
            const auto result = Publish(publication, Map(model), depths, 10 + pos);
            if (result.active != (map[pos] ? 1u : 0u) ||
                (map[pos] && publication.Read(map[pos], 10 + pos).milli != 250)) return 6;
        }
        if (Publish(publication, Map(model), {}, 200).active != 0) return 7;
        for (const auto code : map)
            if (code && (!publication.Owns(code) || publication.Read(code, 200).milli)) return 8;
        publication.Clear();
        for (const auto code : map) if (publication.Owns(code)) return 9;
    }
    constexpr dd::Identity unknown{};
    dd::Identity mismatch{};
    mismatch.model = dd::Model::A75Ansi;
    if (!CanTryCompatibilityB7(unknown, ERROR_TIMEOUT) ||
        !CanTryCompatibilityB7(unknown, ERROR_INVALID_DATA) ||
        CanTryCompatibilityB7(unknown, ERROR_DEVICE_NOT_CONNECTED) ||
        CanTryCompatibilityB7(mismatch, ERROR_INVALID_DATA) ||
        LayoutToken(unknown.model) || Map(unknown.model) != dd::kA75Ansi) return 10;
    if (!Bind(publication, Map(unknown.model))) return 11;
    std::array<Report, 3> reports{Report{4, 0xb7}, Report{4, 0xb7}, Report{4, 0xb7}};
    reports[1][4] = 1;
    reports[2][4] = 2;
    reports[0][5] = 20;
    Travel depths{};
    if (Decode(dd::Tracking::Legacy, reports.data(), reports.size(), depths) != DecodeResult::Ready ||
        Publish(publication, Map(unknown.model), depths, 300).active != 1 ||
        publication.Read(0x29, 300).milli != 500) return 12;
    reports[0][5] = 0;
    if (Decode(dd::Tracking::Legacy, reports.data(), reports.size(), depths) != DecodeResult::Ready ||
        Publish(publication, Map(unknown.model), depths, 301).active ||
        publication.Read(0x29, 301).milli) return 13;
    return 0;
}
}

const NativeAnalogBackendDescriptor& DrunkDeerRust_GetNativeBackendDescriptor() {
    using namespace halljoy::drunkdeer_rust;
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "drunkdeer-matrix-rust", L"DrunkDeer", kProtocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route.Prepare(); },
        +[] { return route.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return route.Stop(generation); },
        nullptr, +[] { return route.Present(); }, +[] { return route.Connected(); },
        +[](std::uint16_t code) { return route.Owns(code); },
        +[](std::uint16_t code) { return route.Get(code); },
        +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
        nullptr, +[](halljoy::observation::Sink sink) { route.Observe(sink); },
        +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); },
        +[](std::uint16_t hid) { return route.GetDepth(hid); }
    };
    return descriptor;
}
