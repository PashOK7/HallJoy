#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "backend.h"
#include "configured_xusb_builder.h"
#include "generated/layout_pipeline/identities.h"
#include "halljoy_magcore87.h"
#include "keyboard_layout.h"
#include "keyboard_support_status.h"
#include "support_notice_catalog.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "rust_hid_stream.h"
#include "support_log.h"

namespace {
using namespace halljoy::rust_hid_stream;

constexpr auto kProtocol = NativeAnalogProtocol::EpomakerMagcore87;
constexpr auto kLayout = halljoy::layout_identity::Token("iton-magcore87", "MAGCORE87-369B-00B0");
constexpr wchar_t kName[] = L"EPOMAKER Magcore 87";
constexpr std::uint16_t kVid = 0x369b, kPid = 0x00b0, kPage = 0xff60, kUsage = 0x0061;
constexpr unsigned kKeys = 88;
constexpr DWORD kReportBytes = 33, kWaitMs = 32, kFreshMs = 500;
using Packet = std::array<std::uint8_t, kReportBytes>;
static_assert(kLayout != 0);

bool Named(const wchar_t* name) noexcept {
    return _wcsicmp(name, kName) == 0;
}

bool Collection(unsigned vid, unsigned pid, const HIDP_CAPS& caps) noexcept {
    return vid == kVid && pid == kPid && caps.UsagePage == kPage && caps.Usage == kUsage &&
        caps.InputReportByteLength == kReportBytes && caps.OutputReportByteLength == kReportBytes;
}

bool Cancelled(HANDLE cancel) noexcept {
    return cancel && WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT;
}

void Status(const char* stage, DWORD failure) noexcept {
    SupportLog_Event(stage, kPid, SupportLog_Win32(failure));
}

class Channel {
public:
    explicit Channel(const Target& source)
        : device_(Open(source, GENERIC_READ | GENERIC_WRITE)),
          error_(device_.Valid() ? ERROR_SUCCESS : GetLastError()),
          event_(device_.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr) {
        if (!event_.Valid() && !error_) error_ = GetLastError();
        if (error_) return;
        wchar_t name[96]{};
        if (!HidD_GetProductString(device_.value, name, sizeof(name)) || !Named(name))
            error_ = ERROR_INVALID_DATA;
    }

    DWORD OpenError() const noexcept { return error_; }
    std::uint64_t Now() const noexcept { return GetTickCount64(); }

    DWORD Send(Packet& packet, HANDLE cancel) noexcept {
        DWORD written = 0;
        const auto failure = TransferPacket(device_.value, event_.value, cancel, packet.data(),
            kReportBytes, kWaitMs, written, true);
        return failure ? failure : written == kReportBytes ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
    }

    DWORD Receive(Packet& packet, DWORD& size, DWORD wait, HANDLE cancel) noexcept {
        return TransferPacket(device_.value, event_.value, cancel, packet.data(), kReportBytes,
            wait, size, false);
    }

private:
    Handle device_;
    DWORD error_;
    Handle event_;
};

template<typename Io>
DWORD ReadKey(Io& io, unsigned slot, HANDLE cancel, float& depth, bool& unexpected) {
    if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
    Packet packet{};
    if (!halljoy_magcore87_request_v1(slot, packet.data())) return ERROR_INVALID_PARAMETER;
    const auto sent = io.Send(packet, cancel);
    if (sent) return sent;
    const auto deadline = io.Now() + kWaitMs;
    for (auto now = io.Now(); now < deadline; now = io.Now()) {
        DWORD size = 0;
        packet.fill(0);
        const auto failure = io.Receive(packet, size, static_cast<DWORD>(deadline - now), cancel);
        if (failure) return failure;
        if (halljoy_magcore87_sample_v1(slot, packet.data(), size, &depth)) return ERROR_SUCCESS;
        if (!std::exchange(unexpected, true))
            SupportLog_Event("magcore87.unexpected_report", size,
                SupportLog_Data((unsigned(packet[0]) << 16) | (unsigned(packet[1]) << 8) | packet[2]));
    }
    return ERROR_TIMEOUT;
}

template<typename Io, typename Publish, typename IsStopped>
DWORD Scan(Io& io, HANDLE cancel, Publish publish, IsStopped stopped) {
    bool firstSweep = true, unexpected = false;
    while (!stopped()) {
        for (unsigned slot = 0; slot < kKeys; ++slot) {
            if (stopped()) return ERROR_OPERATION_ABORTED;
            float depth = 0;
            const auto failure = ReadKey(io, slot, cancel, depth, unexpected);
            if (failure) return failure;
            publish(slot, depth, io.Now(), !firstSweep || slot + 1 == kKeys);
        }
        firstSweep = false;
    }
    return ERROR_OPERATION_ABORTED;
}

struct Proof {
    std::shared_ptr<const Target> source;
    std::unique_ptr<Channel> channel;
};

struct Driver {
    using Target = halljoy::rust_hid_stream::Target;
    using Proof = ::Proof;
    static constexpr auto protocol = kProtocol;
    static constexpr auto routeLog = "magcore87.route";

    static std::vector<Target> Discover() {
        return halljoy::rust_hid_stream::Discover([](const std::wstring& path) {
            return path.find(L"vid_369b&pid_00b0") != std::wstring::npos;
        }, [](const HIDD_ATTRIBUTES& attrs, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
            if (Collection(attrs.VendorID, attrs.ProductID, caps)) return true;
            if (caps.UsagePage >= 0xff00)
                SupportLog_Event("magcore87.incompatible_collection", (unsigned(caps.UsagePage) << 16) | caps.Usage,
                    SupportLog_Data((unsigned(caps.InputReportByteLength) << 16) | caps.OutputReportByteLength));
            return false;
        });
    }

    static std::unique_ptr<Proof> Probe(Target candidate) {
        if (!Named(candidate.productName.c_str())) {
            Status("magcore87.wrong_product", ERROR_INVALID_DATA);
            return {};
        }
        auto proof = std::make_unique<Proof>();
        proof->source = std::make_shared<Target>(std::move(candidate));
        proof->channel = std::make_unique<Channel>(*proof->source);
        if (const auto failure = proof->channel->OpenError()) {
            Status("magcore87.open", failure);
            return {};
        }
        bool unexpected = false;
        float depth = 0;
        Status("magcore87.depth_probe", ERROR_SUCCESS);
        const auto failure = ReadKey(*proof->channel, 0, nullptr, depth, unexpected);
        Status(failure ? "magcore87.depth_proof_failed" : "magcore87.depth_proved", failure);
        return failure ? nullptr : std::move(proof);
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<Proof> proof, HANDLE cancel) {
        auto channel = proof ? std::move(proof->channel) : std::make_unique<Channel>(source);
        if (const auto failure = channel->OpenError()) {
            const bool busy = NativeAnalog_IsAccessBusyError(failure);
            SetPresence(busy || failure == ERROR_ACCESS_DENIED, busy);
            return failure;
        }
        SetPresence(true, false);
        for (unsigned slot = 0; slot < kKeys; ++slot)
            values_.Bind(static_cast<std::uint8_t>(slot + 1), halljoy_magcore87_key_v1(slot));

        std::array<float, kKeys> previous{};
        unsigned active = 0, maximum = 0;
        bool firstRelease = true;
        const auto scanStarted = channel->Now();
        const auto failure = Scan(*channel, cancel,
            [&](unsigned slot, float depth, std::uint64_t now, bool complete) {
                const bool held = previous[slot] != 0, down = depth != 0;
                active = active - unsigned(held) + unsigned(down);
                previous[slot] = depth;
                if (active > maximum) {
                    maximum = active;
                    SupportLog_Event("magcore87.maximum_held", maximum);
                }
                if (held && !down && std::exchange(firstRelease, false))
                    SupportLog_Event("magcore87.first_release", active);
                const bool changed = values_.PublishDepth(static_cast<std::uint8_t>(slot + 1), depth, now);
                active_.store(active);
                if (slot + 1 == kKeys) updates_.fetch_add(1);
                last_.store(now);
                if (complete) {
                    const bool first = !connected_.exchange(true);
                    if (first) SupportLog_Event("magcore87.first_complete_sweep", kKeys,
                        SupportLog_Data(static_cast<std::uint32_t>(now - scanStarted)));
                    if (first || changed) RealtimeLoop_NotifyInputChanged();
                }
            }, [&] { return Cancelled(cancel); });
        Status("magcore87.session_end", failure);
        return failure;
    }

    void Clear() noexcept {
        const bool connected = connected_.exchange(false);
        active_.store(0);
        last_.store(0);
        if (values_.Clear() || connected) RealtimeLoop_NotifyInputChanged();
    }

    void Recovering(const Target&, DWORD failure, bool changed) {
        failures_.fetch_add(1);
        if (changed) Status("magcore87.reconnecting", failure);
    }
    void WorkerFault() noexcept { SupportLog_Event("magcore87.worker_fault", 1); }
    void SetPresence(bool present, bool busy) { present_.store(present); busy_.store(busy); }
    bool Present() const { return present_.load(); }
    bool Connected() const { return connected_.load(); }
    bool Owns(std::uint16_t key) const { return values_.Owns(key); }
    std::uint16_t Get(std::uint16_t key) const { return values_.Read(key, GetTickCount64(), kFreshMs).milli; }
    float GetDepth(std::uint16_t key) const { return values_.ReadDepth(key, GetTickCount64(), kFreshMs).value; }
    void Observe(halljoy::observation::Sink sink) const { values_.Observations(sink); }

    void Telemetry(const Target& source, NativeAnalogBackendTelemetry& out) const {
        out.present = Present();
        out.connected = Connected();
        out.accessBusy = busy_.load();
        out.vendorId = source.vid;
        out.productId = source.pid;
        out.usagePage = source.page;
        out.usage = source.usage;
        out.inputReportBytes = out.outputReportBytes = kReportBytes;
        out.mappedKeys = out.connected ? kKeys : 0;
        out.verifiedLayoutToken = out.connected ? kLayout : 0;
        out.activeKeys = active_.load();
        out.successfulUpdates = updates_.load();
        out.failedUpdates = failures_.load();
        const auto last = last_.load(), now = GetTickCount64();
        if (last && last <= now) out.lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
        wcscpy_s(out.deviceName, kName);
    }

private:
    halljoy::physical_analog::Publication values_;
    std::atomic<bool> present_{false}, connected_{false}, busy_{false};
    std::atomic<unsigned> active_{0};
    std::atomic<std::uint64_t> last_{0}, updates_{0}, failures_{0};
};

PolledHidRoutes<Driver> route;

struct Replay {
    Packet request{};
    unsigned writes = 0, reads = 0;
    bool echo = false;
    std::uint64_t clock = 0;

    std::uint64_t Now() const noexcept { return clock; }
    DWORD Send(Packet& packet, HANDLE) {
        if (packet[0] || packet[1] != 0xf4 || packet[2] != 3 || packet[3] || packet[6] != 0xff)
            return ERROR_INVALID_DATA;
        request = packet;
        ++writes;
        return ERROR_SUCCESS;
    }
    DWORD Receive(Packet& packet, DWORD& size, DWORD, HANDLE) {
        ++clock;
        if (reads == writes) return ERROR_TIMEOUT;
        ++reads;
        packet = request;
        size = kReportBytes;
        if (!echo) {
            packet[6] = 0;
            const bool a = packet[4] == 2 && packet[5] == 14;
            const bool d = packet[4] == 3 && packet[5] == 6;
            // Values reconstructed from the stock firmware replay.
            if (a && writes <= kKeys) packet[7] = 73;
            if (d && writes <= kKeys * 2) packet[7] = 156;
        }
        return ERROR_SUCCESS;
    }
};
} // namespace

const NativeAnalogBackendDescriptor& EpomakerMagcore87_GetNativeBackendDescriptor() {
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "epomaker-magcore87", kName, kProtocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route.Prepare(); },
        +[] { return route.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return route.Stop(generation); },
        nullptr,
        +[] { return route.Present(); },
        +[] { return route.Connected(); },
        +[](std::uint16_t key) { return route.Owns(key); },
        +[](std::uint16_t key) { return route.Get(key); },
        +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
        nullptr,
        +[](halljoy::observation::Sink sink) { route.Observe(sink); },
        +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); },
        +[](std::uint16_t key) { return route.GetDepth(key); }
    };
    return descriptor;
}

int EpomakerMagcore87_Test() {
    HIDP_CAPS caps{};
    caps.UsagePage = kPage;
    caps.Usage = kUsage;
    caps.InputReportByteLength = caps.OutputReportByteLength = kReportBytes;
    if (!Collection(kVid, kPid, caps) || Collection(kVid, 0xb1, caps) ||
        Named(L"EPOMAKER Magcore 65") || !Named(kName)) return 1;
    caps.OutputReportByteLength = 65;
    if (Collection(kVid, kPid, caps)) return 2;

    Replay proof;
    bool unexpected = false;
    float depth = 1.0f;
    if (ReadKey(proof, 0, nullptr, depth, unexpected) != ERROR_SUCCESS ||
        unexpected || depth != 0.0f || proof.writes != 1) return 3;

    Replay replay;
    halljoy::physical_analog::Publication frame;
    for (unsigned slot = 0; slot < kKeys; ++slot)
        if (!frame.Bind(static_cast<std::uint8_t>(slot + 1), halljoy_magcore87_key_v1(slot))) return 3;
    std::array<std::array<float, 2>, 3> sweeps{};
    unsigned completed = 0;
    halljoy::configured_xusb::PadConfiguration config{};
    config.axes[0] = AxisBinding::Single(4, 0);
    config.axes[1] = AxisBinding::Single(0, 7);
    halljoy::configured_xusb::BuilderState padState{};
    std::array<std::array<std::int16_t, 2>, 3> stick{};
    const auto result = Scan(replay, nullptr,
        [&](unsigned slot, float sample, std::uint64_t now, bool complete) {
            frame.PublishDepth(static_cast<std::uint8_t>(slot + 1), sample, now);
            if (complete && slot + 1 == kKeys) {
                sweeps[completed] = {frame.ReadDepth(4, now, kFreshMs).value,
                    frame.ReadDepth(7, now, kFreshMs).value};
                halljoy::configured_xusb::InputValues input{};
                input.filtered[4] = sweeps[completed][0];
                input.filtered[7] = sweeps[completed][1];
                const auto pad = halljoy::configured_xusb::BuildReport(config, input, padState);
                stick[completed++] = {pad.leftStickX, pad.leftStickY};
            }
        }, [&] { return completed == sweeps.size(); });
    if (result != ERROR_OPERATION_ABORTED || replay.writes != kKeys * 3 || completed != 3 ||
        sweeps[0][0] != 73.0f / 255.0f || sweeps[0][1] != 156.0f / 255.0f ||
        sweeps[1][0] != 0.0f || sweeps[1][1] != sweeps[0][1] ||
        sweeps[2][0] != 0.0f || sweeps[2][1] != 0.0f ||
        stick[0][0] >= 0 || stick[0][1] <= 0 ||
        stick[1][0] != 0 || stick[1][1] != stick[0][1] ||
        stick[2][0] != 0 || stick[2][1] != 0) return 3;

    Replay echo;
    echo.echo = true;
    depth = 1.0f;
    if (ReadKey(echo, 0, nullptr, depth, unexpected) != ERROR_TIMEOUT ||
        !unexpected || depth != 1.0f) return 4;

    Replay lost;
    unsigned completedFrames = 0;
    const auto disconnected = Scan(lost, nullptr,
        [&](unsigned slot, float value, std::uint64_t now, bool complete) {
            frame.PublishDepth(static_cast<std::uint8_t>(slot + 1), value, now);
            if (complete && slot + 1 == kKeys) {
                ++completedFrames;
                lost.echo = true;
            }
        }, [] { return false; });
    if (disconnected != ERROR_TIMEOUT || completedFrames != 1 ||
        frame.ReadDepth(7, lost.Now(), kFreshMs).value == 0.0f ||
        !frame.Clear() || frame.Owns(7) || frame.ReadDepth(7, lost.Now(), kFreshMs).value != 0.0f)
        return 5;

    Handle stop(CreateEventW(nullptr, TRUE, TRUE, nullptr));
    Replay cancelled;
    if (!stop.Valid() || ReadKey(cancelled, 0, stop.value, depth, unexpected) != ERROR_OPERATION_ABORTED ||
        cancelled.writes != 0) return 6;

    if (!KeyboardLayout_InitOverlayTestPresets()) return 7;
    KeyboardLayout_SetAutomatic(true);
    BackendAnalogTelemetry telemetry{};
    telemetry.deviceCount = telemetry.nativeProtocolCount = telemetry.nativeIdentityDeviceCount = 1;
    auto& native = telemetry.nativeProtocols[0];
    native.protocol = static_cast<std::uint16_t>(kProtocol);
    native.connected = true;
    native.vendorId = kVid;
    native.productId = kPid;
    KeyboardLayout_UpdateAutomatic(true, telemetry);
    if (KeyboardLayout_IsAutomaticLocked()) return 8;
    native.verifiedLayoutToken = kLayout;
    KeyboardLayout_UpdateAutomatic(true, telemetry);
    if (!KeyboardLayout_IsAutomaticLocked() || KeyboardLayout_Count() != kKeys ||
        wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()), L"EPOMAKER Magcore 87 ANSI"))
        return 9;
    std::array<bool, halljoy::keycode::kCount> mapped{};
    for (unsigned slot = 0; slot < kKeys; ++slot)
        mapped[halljoy_magcore87_key_v1(slot)] = true;
    for (int i = 0; i < KeyboardLayout_Count(); ++i)
        if (!mapped[KeyboardLayout_Data()[i].hid]) return 10;
    using namespace halljoy::keyboard_support;
    if (NativeNotice(native.protocol, kLayout, true, kPid) ||
        NativeNotice(native.protocol, 0, true, kPid)) return 11;

    constexpr char receipt[] = "MAGCORE87_SELF_TEST=PASS scenarios=2 negatives=4 proof_to_subscribe=1 "
        "first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n";
    DWORD bytes = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), receipt, sizeof(receipt) - 1, &bytes, nullptr);
    return 0;
}
