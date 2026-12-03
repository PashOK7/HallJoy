#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include "backend.h"
#include "first_run_layout.h"
#include "halljoy_keychron_far.h"
#include "hid_io_operation.h"
#include "keychron_far_backend.h"
#include "keychron_far_maps.h"
#include "keychron_layout_identities.h"
#include "keychron_onboard_channel.h"
#include "native_analog_backend.h"
#include "physical_analog_state.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "support_log.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cwchar>
#include <cwctype>
#include <iterator>
#include <string_view>
#include <utility>
#include <vector>

namespace halljoy::keychron_far {
namespace {
using k4_onboard::Channel;
using k4_onboard::Device;
using k4_onboard::Packet;
using k4_onboard::WindowsChannel;
using Travel = std::array<std::uint16_t, HALLJOY_KEYCHRON_FAR_MAX_SLOTS>;
using LegacySlots = std::array<std::uint8_t, HALLJOY_KEYCHRON_FAR_MAX_SLOTS>;
constexpr auto kProtocol = NativeAnalogProtocol::KeychronTravel;
constexpr std::uint16_t kUsagePage = 0xff60;
constexpr std::uint16_t kUsage = 0x61;
constexpr std::uint64_t kTokenPrefix = 0x4b43545200000000ull;
static_assert(Packet{}.size() == HALLJOY_KEYCHRON_FAR_PACKET_BYTES);

struct Reader {
    std::uint32_t protocol = 0;
    std::uint8_t version = 0;
    unsigned group = 0;
    LegacySlots raw{};
};

std::uint64_t LayoutToken(std::uint16_t vid, std::uint16_t pid) {
    return kTokenPrefix | (std::uint64_t{vid} << 16) | pid;
}

struct Handle {
    HANDLE value = nullptr;
    ~Handle() { if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    explicit Handle(HANDLE handle) : value(handle) {}
};

struct Target : Device {
    const Model* model = nullptr;
    std::uint16_t vid = 0, pid = 0;
};

struct PreparedSource {
    std::shared_ptr<const Target> source;
};

// Coexist with the current UAP reader on other Keychron interfaces.
class CommandLock {
    HANDLE mutex_;
    bool acquired_ = false;
public:
    CommandLock(HANDLE mutex, HANDLE cancellation) : mutex_(mutex) {
        if (!mutex) return;
        const HANDLE handles[] = {mutex, cancellation};
        const auto result = WaitForMultipleObjects(cancellation ? 2 : 1, handles, FALSE, 120);
        acquired_ = result == WAIT_OBJECT_0 || result == WAIT_ABANDONED_0;
    }
    ~CommandLock() { if (acquired_) ReleaseMutex(mutex_); }
    CommandLock(const CommandLock&) = delete;
    CommandLock& operator=(const CommandLock&) = delete;
    explicit operator bool() const { return acquired_; }
};

std::vector<Target> Discover() {
    GUID hid{};
    HidD_GetHidGuid(&hid);
    const auto set = SetupDiGetClassDevsW(&hid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) return {};
    struct Guard { HDEVINFO set; ~Guard() { SetupDiDestroyDeviceInfoList(set); } } guard{set};
    std::vector<Target> targets;
    for (DWORD i = 0; i < 512; ++i) {
        SP_DEVICE_INTERFACE_DATA iface{};
        iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(set, nullptr, &hid, i, &iface)) break;
        DWORD needed = 0;
        SetupDiGetDeviceInterfaceDetailW(set, &iface, nullptr, 0, &needed, nullptr);
        if (needed < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W) || needed > 4096) continue;
        std::vector<std::uint8_t> data(needed);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(data.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, needed, nullptr, nullptr)) continue;
        std::wstring path = detail->DevicePath;
        for (auto& ch : path) ch = static_cast<wchar_t>(towlower(ch));
        if (path.find(L"vid_3434&pid_") == std::wstring::npos &&
            path.find(L"vid_362d&pid_") == std::wstring::npos) continue;
        const Model* candidate = nullptr;
        for (const auto& model : models) {
            wchar_t identity[32]{};
            swprintf_s(identity, L"vid_%04x&pid_%04x", unsigned(model.vid), unsigned(model.pid));
            const auto at = path.find(identity);
            if (at == std::wstring::npos) continue;
            const auto end = at + std::wcslen(identity);
            if (end < path.size() && (path[end] == L'&' || path[end] == L'#')) {
                candidate = &model;
                break;
            }
        }
        if (!candidate || NativeAnalogRouting_IsClaimed(detail->DevicePath)) continue;

        Handle handle(halljoy::hid::OpenDevice(detail->DevicePath, 0,
            FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL));
        if (handle.value == INVALID_HANDLE_VALUE) continue;
        HIDD_ATTRIBUTES attributes{};
        attributes.Size = sizeof(attributes);
        if (!HidD_GetAttributes(handle.value, &attributes) || attributes.VendorID != candidate->vid ||
            attributes.ProductID != candidate->pid) continue;
        if (candidate->vid == 0x3434 && candidate->pid == 0x0e40) {
            if (attributes.VersionNumber == 0x1213) continue; // Firmware owns the onboard session.
            if (attributes.VersionNumber == 0x1212) {
#if defined(HALLJOY_RUST_MAPPING) && defined(HALLJOY_KEYCHRON_ONBOARD_EXPERIMENTAL)
                // HJO1 has priority. The read-only FAR/legacy probe is the
                // compatibility path only if that exact source was not prepared.
                if (!k4_onboard::DepthRouteSelected() || k4_onboard::DepthRoutePreparedFor(detail->DevicePath)) continue;
#else
                continue;
#endif
            }
        }
        PHIDP_PREPARSED_DATA prepared = nullptr;
        if (!HidD_GetPreparsedData(handle.value, &prepared)) continue;
        HIDP_CAPS caps{};
        const auto status = HidP_GetCaps(prepared, &caps);
        HidD_FreePreparsedData(prepared);
        if (status != HIDP_STATUS_SUCCESS || caps.UsagePage != kUsagePage || caps.Usage != kUsage ||
            caps.InputReportByteLength != Packet{}.size() + 1 ||
            caps.OutputReportByteLength != Packet{}.size() + 1) continue;
        targets.push_back({{detail->DevicePath, {}, attributes.VersionNumber}, candidate,
            attributes.VendorID, attributes.ProductID});
    }
    return targets;
}

bool MatchReply(Channel& channel, const Packet& request, Packet& reply, std::uint64_t started) {
    // The vendor interface can carry other replies as well. A bounded skip
    // preserves UAP's command matching without waiting on unbounded traffic.
    for (unsigned skipped = 0; ; ++skipped) {
        if (channel.Cancelled() || channel.NowMs() - started > 200) return false;
        if (reply[0] == request[0] && reply[1] == request[1]) return true;
        if (skipped == 7 || !channel.Read(reply)) return false;
    }
}

bool ReadVersion(Channel& channel, const Model& model, Reader& reader) {
    Packet command{}, reply{};
    const auto started = channel.NowMs();
    if (!halljoy_keychron_far_request_v1(0, command.data()) ||
        !channel.Exchange(command, reply) || !MatchReply(channel, command, reply, started)) return false;
    reader = {};
    reader.protocol = halljoy_keychron_version_v1(reply.data(), &reader.version);
    return reader.protocol == HALLJOY_KEYCHRON_VERSION_FAR ||
        (!model.farOnly && reader.protocol == HALLJOY_KEYCHRON_VERSION_LEGACY);
}

unsigned Slots(const Model& model) { return unsigned(model.rows) * model.columns; }

bool ReadFarFrame(Channel& channel, const Model& model, Travel& travel) {
    Packet command{}, reply{};
    std::uint8_t packets[HALLJOY_KEYCHRON_FAR_MAX_PAGES][HALLJOY_KEYCHRON_FAR_PACKET_BYTES];
    const unsigned slots = Slots(model);
    const unsigned count = slots / HALLJOY_KEYCHRON_FAR_PAGE_BYTES + 1;
    if (!slots || slots > travel.size() || count > std::size(packets)) return false;
    const auto started = channel.NowMs();
    if (!halljoy_keychron_far_request_v1(1, command.data()) || !channel.Exchange(command, reply)) return false;
    for (unsigned i = 0; i < count; ++i) {
        if ((i && !channel.Read(reply)) || !MatchReply(channel, command, reply, started)) return false;
        std::copy(reply.begin(), reply.end(), packets[i]);
    }
    return halljoy_keychron_far_decode_v1(model.rows, model.columns, packets, count, travel.data(), slots) != 0;
}

template<class Wire>
bool ReadRound(Wire& channel, const Model& model, Reader& reader, Travel& travel, const LegacySlots& down) {
    if (reader.protocol == HALLJOY_KEYCHRON_VERSION_FAR)
        return channel.FlushReadQueue() && ReadFarFrame(channel, model, travel);
    if (reader.protocol != HALLJOY_KEYCHRON_VERSION_LEGACY) return false;

    LegacySlots due{};
    const unsigned slots = Slots(model);
    const auto count = halljoy_keychron_legacy_schedule_v1(slots, reader.group,
        model.hids, down.data(), reader.raw.data(), due.data());
    auto depth = travel;
    auto raw = reader.raw;
    for (unsigned i = 0; i < count; ++i) {
        const auto slot = due[i];
        Packet command{}, reply{};
        const auto started = channel.NowMs();
        if (!halljoy_keychron_legacy_request_v1(model.rows, model.columns, slot, command.data()) ||
            !channel.FlushReadQueue() || !channel.Exchange(command, reply) ||
            !MatchReply(channel, command, reply, started) ||
            !halljoy_keychron_legacy_reply_v1(reply.data(), reader.version, &raw[slot], &depth[slot])) return false;
    }
    travel = depth;
    reader.raw = raw;
    reader.group = reader.group == slots / 4 ? 0 : reader.group + 1;
    return true;
}

void Bind(physical_analog::Publication& publication, const Model& model) {
    for (unsigned slot = 0; slot < Slots(model); ++slot)
        if (model.hids[slot]) publication.Bind(static_cast<std::uint8_t>(slot + 1), model.hids[slot]);
}

bool Publish(physical_analog::Publication& publication, const Model& model, const Travel& travel,
    std::uint64_t now) {
    bool changed = false;
    for (unsigned slot = 0; slot < Slots(model); ++slot)
        if (model.hids[slot]) changed |= publication.Publish(static_cast<std::uint8_t>(slot + 1), travel[slot], now);
    return changed;
}

enum class Stage : unsigned { Ready, Open = 2, Version, Frame, CommandLock = 6 };

template<typename Wire>
Stage CheckProbe(Wire& channel, const Model& model) {
    Reader reader{};
    if (!channel.FlushReadQueue() || !ReadVersion(channel, model, reader)) return Stage::Version;
    Travel travel{};
    return ReadRound(channel, model, reader, travel, {}) ? Stage::Ready : Stage::Frame;
}

std::unique_ptr<PreparedSource> Probe(Target next) {
    WindowsChannel channel(next);
    Handle mutex(CreateMutexW(nullptr, FALSE, L"KeychronMtx"));
    const CommandLock command(mutex.value, nullptr);
    const auto stage = !command ? Stage::CommandLock : !channel.Connect() ? Stage::Open :
        CheckProbe(channel, *next.model);
    SupportLog_Event("keychron.travel.prepare", static_cast<unsigned>(stage), SupportLog_Win32(channel.LastOpenError()));
    if (stage != Stage::Ready) return {};
    return std::make_unique<PreparedSource>(PreparedSource{std::make_shared<Target>(std::move(next))});
}

struct RouteDriver {
    using Target = keychron_far::Target;
    using Proof = PreparedSource;
    static constexpr auto protocol = kProtocol;
    static constexpr auto routeLog = "keychron.travel.route";
    static std::vector<Target> Discover() { return keychron_far::Discover(); }
    static std::unique_ptr<Proof> Probe(Target candidate) { return keychron_far::Probe(std::move(candidate)); }

    void SetPresence(bool found, bool busy) { present.store(found); accessBusy.store(busy); }
    void Recovering(const Target& source, DWORD error, bool changed) {
        failures.fetch_add(1);
        if (changed) SupportLog_Event("keychron.travel.session", source.pid, SupportLog_Win32(error));
    }
    void WorkerFault() noexcept {
        failures.fetch_add(1);
        SupportLog_Event("keychron.travel.worker_fault", 1);
    }
    bool Present() const { return present.load(); }
    bool Connected() const { return connected.load(); }
    bool Owns(std::uint16_t code) const { return values.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return values.Read(code, GetTickCount64(), 250).milli; }
    void Observe(halljoy::observation::Sink sink) const { values.Observations(sink); }

    void Clear() noexcept {
        const bool wasConnected = connected.exchange(false);
        lastFrame.store(0);
        if (values.Clear() || wasConnected) RealtimeLoop_NotifyInputChanged();
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<PreparedSource>, HANDLE cancel) {
        WindowsChannel channel(source, cancel);
        Handle mutex(CreateMutexW(nullptr, FALSE, L"KeychronMtx"));
        if (!channel.Connect()) {
            const auto error = channel.LastOpenError();
            const bool busy = NativeAnalog_IsAccessBusyError(error);
            present.store(busy || error == ERROR_ACCESS_DENIED);
            accessBusy.store(busy);
            return channel.Cancelled() ? ERROR_OPERATION_ABORTED : error;
        }
        present.store(true);
        accessBusy.store(false);
        const auto& model = *source.model;
        Reader reader{};
        {
            const CommandLock command(mutex.value, cancel);
            if (!command) return ERROR_BUSY;
            if (!channel.FlushReadQueue() || !ReadVersion(channel, model, reader)) return ERROR_INVALID_DATA;
        }
        Bind(values, model);
        Travel travel{};
        while (!channel.Cancelled()) {
            const auto started = std::chrono::steady_clock::now();
            LegacySlots down{};
            if (reader.protocol == HALLJOY_KEYCHRON_VERSION_LEGACY)
                for (unsigned slot = 0; slot < Slots(model); ++slot)
                    down[slot] = model.hids[slot] && Backend_IsPhysicalKeyDown(model.hids[slot]);
            {
                const CommandLock command(mutex.value, cancel);
                if (!command) return ERROR_BUSY;
                if (!ReadRound(channel, model, reader, travel, down)) return ERROR_READ_FAULT;
            }
            if (channel.Cancelled()) break;
            const auto now = channel.NowMs();
            const bool changed = Publish(values, model, travel, now);
            updates.fetch_add(1);
            lastFrame.store(now);
            const bool first = !connected.exchange(true);
            if (first) SupportLog_Event("keychron.travel.first_frame", reader.protocol);
            if (first || changed) RealtimeLoop_NotifyInputChanged();
            if (std::chrono::steady_clock::now() - started < std::chrono::milliseconds(1) &&
                WaitForSingleObject(cancel, 1) != WAIT_TIMEOUT) break;
        }
        return ERROR_OPERATION_ABORTED;
    }

    void Telemetry(const Target& source, NativeAnalogBackendTelemetry& result) const {
        auto* out = &result;
        const auto* model = source.model;
        out->present = Present();
        out->connected = Connected();
        out->accessBusy = accessBusy.load();
        out->vendorId = model->vid;
        out->productId = model->pid;
        out->usagePage = kUsagePage;
        out->usage = kUsage;
        const auto token = LayoutToken(model->vid, model->pid);
        if (out->connected) out->verifiedLayoutToken = token;
        if (const auto* name = MatchLayout(token)) wcsncpy_s(out->deviceName, name, _TRUNCATE);
        out->mappedKeys = static_cast<unsigned>(std::count_if(model->hids, model->hids + Slots(*model),
            [](std::uint16_t hid) { return hid != 0; }));
        const auto now = GetTickCount64();
        out->activeKeys = values.Active(now);
        out->inputReportBytes = out->outputReportBytes = HALLJOY_KEYCHRON_FAR_PACKET_BYTES + 1;
        out->nominalRawLevels = 236;
        out->successfulUpdates = updates.load();
        out->failedUpdates = failures.load();
        const auto last = lastFrame.load();
        if (last && last <= now) out->lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
    }

private:
    physical_analog::Publication values;
    std::atomic<bool> present{false}, connected{false}, accessBusy{false};
    std::atomic<std::uint64_t> updates{0}, failures{0}, lastFrame{0};
};

rust_hid_stream::PolledHidRoutes<RouteDriver> route;



struct Replay final : Channel {
    std::vector<Packet> pages;
    LegacySlots legacyRaw{}, legacyReads{};
    unsigned page = 0;
    unsigned columns = 0;
    unsigned failSlot = HALLJOY_KEYCHRON_FAR_MAX_SLOTS;
    std::uint8_t legacyVersion = 4;
    bool farVersion = true;
    bool cancelled = false;
    std::uint64_t now = 100;
    bool Exchange(const Packet& request, Packet& reply) override {
        if (request[0] != 0xa9) return false;
        if (request[1] == 0x01) {
            reply = {0xa9, 0x01, legacyVersion};
            if (farVersion) reply.back() = 0x45;
            return true;
        }
        if (request[1] == 0x30 && !farVersion && columns && request[3] < columns) {
            const auto slot = request[2] * columns + request[3];
            if (slot >= legacyRaw.size() || slot == failSlot) return false;
            ++legacyReads[slot];
            // Distinct values fail the test if a decoder reads the wrong field.
            reply = {0xa9, 0x30, 0, 235, 0, 0, 235};
            reply[legacyVersion >= 4 ? 6 : 3] = legacyRaw[slot];
            ++now;
            return true;
        }
        if (request[1] != 0x31) return false;
        page = 0;
        return Read(reply);
    }
    bool Read(Packet& reply) override {
        if (page == pages.size()) return false;
        reply = pages[page++];
        ++now;
        return true;
    }
    bool Reconnect(std::uint16_t) override { return false; }
    bool FlushReadQueue() { return !cancelled; }
    std::uint64_t NowMs() const override { return now; }
    bool Cancelled() const override { return cancelled; }
};
}

const wchar_t* MatchLayout(std::uint64_t token) noexcept {
    for (const auto& model : models) {
        if (token == LayoutToken(model.vid, model.pid))
            return layout_selection::Match(model.vid, model.pid, kUsagePage, kUsage, model.rows, model.columns);
    }
    return nullptr;
}

int SelfTest() {
    struct Identity { std::uint16_t vid, pid; const wchar_t* preset; bool farOnly; };
    constexpr Identity identities[] = {
        {0x3434, 0x0e60, L"Keychron K6 HE ANSI", true},
        {0x3434, 0x0b20, L"Keychron Q2 HE ANSI", true},
        {0x3434, 0x0b40, L"Keychron Q4 HE ANSI", true},
        {0x3434, 0x0b10, L"Keychron Q1 HE ANSI - Imported", false},
        {0x3434, 0x0b11, L"Keychron Q1 HE ISO", false},
        {0x3434, 0x0b12, L"Keychron Q1 HE JIS", false},
        {0x3434, 0x0b30, L"Keychron Q3 HE ANSI", false},
        {0x3434, 0x0b50, L"Keychron Q5 HE ANSI", false},
        {0x3434, 0x0e20, L"Keychron K2 HE ANSI", false},
        {0x3434, 0x0e21, L"Keychron K2 HE ISO", false},
        {0x3434, 0x0e22, L"Keychron K2 HE JIS", false},
        {0x3434, 0x0e40, L"Keychron K4 HE ANSI - Imported", false},
        {0x362d, 0x0610, L"Lemokey P1 HE ANSI", false},
        {0x362d, 0x0611, L"Lemokey P1 HE ISO", false},
    };
    if (std::size(models) != 41 || MatchLayout(LayoutToken(0x3434, 0x0610))) return 1;
    for (const auto& [vid, pid, preset, farOnly] : identities) {
        const auto model = std::find_if(std::begin(models), std::end(models),
            [vid, pid](const Model& item) { return vid == item.vid && pid == item.pid; });
        const auto layout = MatchLayout(LayoutToken(vid, pid));
        if (model == std::end(models) || !layout || std::wstring_view(layout) != preset ||
            model->farOnly != farOnly) return 2;
        const auto* end = model->hids + Slots(*model);
        const std::uint16_t firstKey = farOnly ? 0x409 : 0x029;
        const std::uint16_t secondKey = farOnly ? 0x408 : 0x409;
        const auto* first = std::find(model->hids, end, firstKey);
        const auto* second = std::find(model->hids, end, secondKey);
        if (first == end || second == end) return 3;
        const auto firstSlot = static_cast<unsigned>(first - model->hids);
        const auto secondSlot = static_cast<unsigned>(second - model->hids);

        Replay replay;
        Reader reader{};
        Travel travel{};
        physical_analog::Publication publication;
        Bind(publication, *model);
        replay.pages.assign(Slots(*model) / 30 + 1, Packet{0xa9, 0x31});
        replay.pages[firstSlot / 30][2 + firstSlot % 30] = 235;
        replay.pages[secondSlot / 30][2 + secondSlot % 30] = 47;
        replay.pages.insert(replay.pages.begin() + 1, Packet{0xa9, 0x01});
        if (CheckProbe(replay, *model) != Stage::Ready) return 17;
        if (!ReadVersion(replay, *model, reader) || !ReadRound(replay, *model, reader, travel, {}) ||
            !Publish(publication, *model, travel, replay.now) ||
            publication.Read(firstKey, replay.now).milli != 1000 ||
            publication.Read(secondKey, replay.now).milli != 200) return 4;
        replay.pages[firstSlot / 30 + (firstSlot >= 30)][2 + firstSlot % 30] = 0;
        if (!ReadRound(replay, *model, reader, travel, {}) ||
            !Publish(publication, *model, travel, replay.now) ||
            publication.Read(firstKey, replay.now).milli != 0 ||
            publication.Read(secondKey, replay.now).milli != 200) return 5;
        const auto previous = travel;
        replay.pages.pop_back();
        if (ReadRound(replay, *model, reader, travel, {}) || travel != previous) return 6;
        if (CheckProbe(replay, *model) != Stage::Frame) return 18;
        replay.cancelled = true;
        if (ReadRound(replay, *model, reader, travel, {})) return 7;
        replay.cancelled = false;
        replay.farVersion = false;
        if (ReadVersion(replay, *model, reader) == farOnly ||
            !publication.Clear() || publication.Owns(secondKey)) return 8;
        if (farOnly) {
            if (CheckProbe(replay, *model) != Stage::Version) return 19;
            continue;
        }

        for (const auto version : std::array<std::uint8_t, 2>{3, 4}) {
            Replay legacy;
            legacy.farVersion = false;
            legacy.legacyVersion = version;
            legacy.columns = model->columns;
            Bind(publication, *model);
            travel = {};
            if (!ReadVersion(legacy, *model, reader)) return 9;
            LegacySlots down{};
            down[secondSlot] = 1;
            legacy.legacyRaw[firstSlot] = 118;
            legacy.legacyRaw[secondSlot] = 47;
            auto probe = legacy;
            if (CheckProbe(probe, *model) != Stage::Ready) return 20;
            if (!ReadRound(legacy, *model, reader, travel, down) ||
                !Publish(publication, *model, travel, legacy.now) ||
                publication.Read(firstKey, legacy.now).milli != 502 ||
                publication.Read(secondKey, legacy.now).milli != 200) return 10;

            down[secondSlot] = 0;
            legacy.legacyRaw[secondSlot] = 4;
            if (!ReadRound(legacy, *model, reader, travel, down) ||
                !Publish(publication, *model, travel, legacy.now) ||
                publication.Read(firstKey, legacy.now).milli != 502 ||
                publication.Read(secondKey, legacy.now).milli != 0 ||
                legacy.legacyReads[secondSlot] != 2) return 11;
            legacy.legacyRaw[secondSlot] = 0;
            if (!ReadRound(legacy, *model, reader, travel, down) ||
                legacy.legacyReads[secondSlot] != 3) return 12;

            // No digital events or cached samples are needed for the full sweep.
            for (unsigned round = 0; round < Slots(*model) / 4 + 1; ++round)
                if (!ReadRound(legacy, *model, reader, travel, down)) return 13;
            for (unsigned i = 0; i < Slots(*model); ++i)
                if ((model->hids[i] != 0) != (legacy.legacyReads[i] != 0)) return 14;
            const auto before = travel;
            const auto group = reader.group;
            const auto raw = reader.raw;
            down[secondSlot] = 1;
            legacy.legacyRaw[firstSlot] = 235;
            legacy.failSlot = secondSlot;
            if (ReadRound(legacy, *model, reader, travel, down) || travel != before ||
                reader.group != group || reader.raw != raw) return 15;
            if (!publication.Clear() || publication.Owns(firstKey)) return 16;
        }
    }
    unsigned additional = 0;
    for (const auto& model : models) {
        const auto covered = std::find_if(std::begin(identities), std::end(identities), [&](const auto& known) {
            return known.vid == model.vid && known.pid == model.pid;
        });
        if (covered != std::end(identities)) continue;
        const auto match = std::find_if(std::begin(layout_selection::kKeychronLayouts),
            std::end(layout_selection::kKeychronLayouts), [&](const auto& known) { return known.pid == model.pid; });
        const auto* name = MatchLayout(LayoutToken(model.vid, model.pid));
        if (model.vid != 0x3434 || !model.farOnly || !name ||
            match == std::end(layout_selection::kKeychronLayouts) ||
            model.rows != match->rows || model.columns != match->columns ||
            std::wstring_view(name) != match->name) return 21;
        const auto slotCount = Slots(model);
        if (!slotCount || slotCount > HALLJOY_KEYCHRON_FAR_MAX_SLOTS) return 22;
        Replay replay;
        replay.pages.assign(slotCount / HALLJOY_KEYCHRON_FAR_PAGE_BYTES + 1, Packet{0xa9, 0x31});
        for (auto& page : replay.pages) page[2] = 235;
        if (CheckProbe(replay, model) != Stage::Ready) return 23;
        replay.farVersion = false;
        if (CheckProbe(replay, model) != Stage::Version) return 24;
        ++additional;
    }
    return additional == 27 ? 0 : 25;
}
}

const NativeAnalogBackendDescriptor& KeychronFar_GetNativeBackendDescriptor() {
    using namespace halljoy::keychron_far;
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "keychron-travel-rust", L"Keychron / Lemokey", kProtocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route.Prepare(); },
        +[] { return route.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return route.Stop(generation); },
        nullptr, +[] { return route.Present(); }, +[] { return route.Connected(); },
        +[](std::uint16_t code) { return route.Owns(code); },
        +[](std::uint16_t code) { return route.Get(code); },
        +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
        nullptr, +[](halljoy::observation::Sink sink) { route.Observe(sink); },
        +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); }
    };
    return descriptor;
}
