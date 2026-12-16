#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "keychron_onboard_channel.h"
#include "keychron_onboard_host_profile.h"
#include "keychron_onboard_identity.h"

#include "keychron_travel_port.h"
#include "native_analog_backend.h"
#include "perf_trace.h"
#include "physical_analog_state.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "settings.h"
#include "support_log.h"
#include "win_util.h"

#include <algorithm>
#include <atomic>
#include <iterator>

namespace halljoy::k4_onboard {
bool DepthRouteSelected() noexcept {
    const int preference = Settings_GetK4OnboardPreference();
    if (preference >= 0) return preference == 0;
    static const bool selected = []() noexcept {
        try {
            const auto directory = WinUtil_GetExeDir();
            if (directory.empty()) return true;
            const DWORD attributes = GetFileAttributesW((directory + L"HallJoy.k4-onboard").c_str());
            return attributes == INVALID_FILE_ATTRIBUTES || (attributes & FILE_ATTRIBUTE_DIRECTORY);
        } catch (...) {
            return true;
        }
    }();
    return selected;
}
}

namespace {
using namespace halljoy::k4_onboard;
constexpr auto kProtocol = NativeAnalogProtocol::KeychronDepth;
static_assert(HJO_SLOTS == HALLJOY_K4_DEPTH_SLOTS);
static_assert(std::tuple_size_v<Packet> == HALLJOY_K4_DEPTH_PACKET_BYTES);
constexpr auto kMappedKeys = std::count_if(std::begin(kSlotHid), std::end(kSlotHid),
    [](std::uint16_t hid) { return hid != 0; });
using Travel = std::array<float, HALLJOY_K4_DEPTH_SLOTS>;

struct Target : Device {
    static constexpr std::uint16_t vid = 0x3434;
    static constexpr std::uint16_t pid = 0x0e40;
};

struct PreparedSource {
    std::shared_ptr<const Target> source;
};

enum class Stage : unsigned { Ready, Open = 3, Status, Frame };

class PassiveSession {
public:
    explicit PassiveSession(WindowsChannel& channel) noexcept
        : port_(TravelPort(channel)) {}

    std::uint32_t Prove() noexcept { return halljoy_k4_session_prove_v1(&session_, &port_); }
    template<class Publish>
    std::uint32_t Pump(Publish& publish) noexcept {
        return halljoy_k4_pump_v1(&session_, &port_, &publish,
            +[](void* context, const float* depths) noexcept { (*static_cast<Publish*>(context))(depths); });
    }
    std::uint32_t Read(Travel& travel) noexcept { return halljoy_k4_session_read_depth_v2(&session_, &port_, travel.data()); }

private:
    HallJoyK4DepthSessionV1 session_{};
    HallJoyK4DepthPortV1 port_;
};

void ReportFailure(Stage stage, std::uint32_t result) noexcept {
    if (result != HALLJOY_K4_DEPTH_CANCELLED)
        SupportLog_Event("k4.native.protocol", static_cast<unsigned>(stage), SupportLog_Protocol(result));
}

std::vector<Target> Discover() {
    std::vector<Target> targets;
    if (DepthRouteSelected()) {
        for (auto& device : EnumerateDevices(true))
            targets.push_back(Target{std::move(device)});
    }
    return targets;
}

std::unique_ptr<PreparedSource> Probe(Target candidate) {
    WindowsChannel channel(candidate);
    Travel travel{};
    Stage stage = Stage::Ready;
    DWORD error = ERROR_SUCCESS;
    if (!channel.Connect()) {
        stage = Stage::Open;
        error = channel.LastOpenError();
    } else {
        PassiveSession session(channel);
        if (const auto status = session.Prove(); status != HALLJOY_K4_DEPTH_OK) {
            stage = Stage::Status;
            ReportFailure(stage, status);
        } else if (const auto frame = session.Read(travel); frame != HALLJOY_K4_DEPTH_OK) {
            stage = Stage::Frame;
            ReportFailure(stage, frame);
        }
    }
    SupportLog_Event("k4.native.prepare", static_cast<unsigned>(stage), SupportLog_Win32(error));
    halljoy::perf::Mark("k4.native.prepare", static_cast<unsigned>(stage));
    if (stage != Stage::Ready) return {};
    auto source = std::make_shared<Target>(std::move(candidate));
    return std::make_unique<PreparedSource>(PreparedSource{std::move(source)});
}

struct RouteDriver {
    using Target = ::Target;
    using Proof = PreparedSource;
    static constexpr auto protocol = kProtocol;
    static constexpr auto routeLog = "k4.native.route";
    static std::vector<Target> Discover() { return ::Discover(); }
    static std::unique_ptr<Proof> Probe(Target candidate) { return ::Probe(std::move(candidate)); }

    void SetPresence(bool found, bool busy) { present.store(found); accessBusy.store(busy); }
    void Recovering(const Target&, DWORD error, bool changed) {
        failures.fetch_add(1);
        present.store(K4UsbDevicePresent());
        if (changed) SupportLog_Event("k4.native.session", 0, SupportLog_Win32(error));
    }
    void WorkerFault() noexcept {
        failures.fetch_add(1);
        SupportLog_Event("k4.native.worker_fault", 1);
    }
    bool Present() const { return present.load(); }
    bool Connected() const { return connected.load(); }
    bool Owns(std::uint16_t code) const { return values.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return values.Read(code, GetTickCount64(), 250).milli; }
    float GetDepth(std::uint16_t code) const { return values.ReadDepth(code, GetTickCount64(), 250).value; }
    void Observe(halljoy::observation::Sink sink) const { values.Observations(sink); }

    void Clear() noexcept {
        const bool wasConnected = connected.exchange(false);
        lastFrame.store(0);
        rateHz10.store(0);
        if (values.Clear() || wasConnected) RealtimeLoop_NotifyInputChanged();
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<PreparedSource>, HANDLE cancel) {
        WindowsChannel channel(source, cancel);
        if (!channel.Connect()) {
            const auto error = channel.LastOpenError();
            accessBusy.store(NativeAnalog_IsAccessBusyError(error));
            if (!channel.Cancelled()) SupportLog_Event("k4.native.open", 0, SupportLog_Win32(error));
            return channel.Cancelled() ? ERROR_OPERATION_ABORTED : error;
        }
        accessBusy.store(false);
        present.store(true);
        PassiveSession session(channel);
        if (const auto status = session.Prove(); status != HALLJOY_K4_DEPTH_OK) {
            ReportFailure(Stage::Status, status);
            return status == HALLJOY_K4_DEPTH_CANCELLED ? ERROR_OPERATION_ABORTED : ERROR_INVALID_DATA;
        }
        for (unsigned i = 0; i < HJO_SLOTS; ++i) {
            if (kSlotHid[i]) values.Bind(static_cast<std::uint8_t>(i + 1), kSlotHid[i]);
        }
        std::uint64_t rateStart = GetTickCount64();
        std::uint32_t count = 0;
        halljoy::observation::FullFrameClock frameClock;
        auto publish = [&](const float* travel) noexcept {
            const auto now = GetTickCount64();
            if (channel.Cancelled()) return;
            const auto frame = frameClock.Sample();
            bool changed = false;
            for (unsigned i = 0; i < HJO_SLOTS; ++i) {
                if (kSlotHid[i]) changed |= values.PublishDepth(static_cast<std::uint8_t>(i + 1), travel[i], now, frame);
            }
            ++count;
            if (now - rateStart >= 1000) {
                rateHz10.store(static_cast<std::uint32_t>(count * 10000ull / (now - rateStart)));
                rateStart = now;
                count = 0;
            }
            lastFrame.store(now);
            updates.fetch_add(1);
            const bool start = !connected.exchange(true);
            if (start) {
                SupportLog_Event("k4.native.first_frame", 1);
                halljoy::perf::Mark("k4.native.first_frame");
            }
            if (start || changed) RealtimeLoop_NotifyInputChanged();
        };
        const auto frameResult = session.Pump(publish);
        if (channel.Cancelled() || frameResult == HALLJOY_K4_DEPTH_CANCELLED) return ERROR_OPERATION_ABORTED;
        ReportFailure(Stage::Frame, frameResult);
        return ERROR_READ_FAULT;
    }

    void Telemetry(const Target&, NativeAnalogBackendTelemetry& result) const {
        auto* out = &result;
        out->present = Present();
        out->connected = Connected();
        out->accessBusy = accessBusy.load();
        if (out->connected) out->verifiedLayoutToken = kLayoutToken;
        out->vendorId = 0x3434;
        out->productId = 0x0e40;
        out->usagePage = 0xff60;
        out->usage = 0x61;
        out->mappedKeys = static_cast<std::uint32_t>(kMappedKeys);
        out->activeKeys = values.Active(GetTickCount64());
        out->inputReportBytes = out->outputReportBytes = HALLJOY_K4_DEPTH_PACKET_BYTES + 1;
        out->updateHz10 = rateHz10.load();
        out->successfulUpdates = updates.load();
        out->failedUpdates = failures.load();
        const auto last = lastFrame.load();
        if (last) out->lastUpdateAgeMs = static_cast<std::uint32_t>(GetTickCount64() - last);
    }

private:
    halljoy::physical_analog::Publication values;
    std::atomic<bool> present{false}, connected{false}, accessBusy{false};
    std::atomic<std::uint64_t> updates{0}, failures{0}, lastFrame{0};
    std::atomic<std::uint32_t> rateHz10{0};
};

halljoy::rust_hid_stream::PolledHidRoutes<RouteDriver> route;

halljoy::lifecycle::StopResult Stop(halljoy::lifecycle::GenerationId generation) {
    NativeAnalogBackendTelemetry telemetry{};
    route.Telemetry(&telemetry);
    const auto result = route.Stop(generation);
    if (telemetry.present && result.Completed())
        halljoy::perf::Mark("k4.native.joined", telemetry.successfulUpdates);
    return result;
}

}

const NativeAnalogBackendDescriptor& KeychronDepth_GetNativeBackendDescriptor() {
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "keychron-k4-depth-rust", L"Keychron K4 HE (Rust)", kProtocol,
        NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return route.Prepare(); },
        +[] { return route.Start(); },
        Stop, nullptr, +[] { return route.Present(); }, +[] { return route.Connected(); },
        +[](std::uint16_t code) { return route.Owns(code); },
        +[](std::uint16_t code) { return route.Get(code); },
        +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
        nullptr, +[](halljoy::observation::Sink sink) { route.Observe(sink); },
        +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); },
        +[](std::uint16_t code) { return route.GetDepth(code); }
    };
    return descriptor;
}

bool halljoy::k4_onboard::DepthRoutePreparedFor(const wchar_t* path) noexcept {
    return route.Tracks(path);
}
