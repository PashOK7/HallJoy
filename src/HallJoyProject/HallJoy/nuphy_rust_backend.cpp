#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "backend.h"
#include "support_notice_catalog.h"
#include "keyboard_support_status.h"
#include "first_run_layout.h"
#include "halljoy_nuphy.h"
#include "keyboard_layout.h"
#include "nuphy_rust_backend.h"
#include "generated/layout_pipeline/identities.h"
#include "polled_hid_route.h"
#include "proven_hid_stream.h"

namespace halljoy::nuphy_rust {
namespace {
using namespace rust_hid_stream;
constexpr std::uint16_t kVid = nuphy_gamepad::VendorId;
constexpr std::uint16_t kWinmix = 0x6131;

constexpr std::uint16_t kCritHit = 0x9054;
constexpr auto kCritHitLayout = layout_identity::Token("crithit-a0", "C-LAVA81-PRO-19F5-9054");
static_assert(kCritHitLayout);
constexpr auto kOtiimUs = layout_identity::Token("redragon-otiim", "K729RGB-M-19F5-FB3A");
constexpr auto kOtiimBr = layout_identity::Token("redragon-otiim", "K729RGB-M-19F5-FB52");
static_assert(kOtiimUs && kOtiimBr && kOtiimUs != kOtiimBr);

constexpr std::uint64_t OtiimToken(unsigned pid) {
    return pid == 0xfb3a ? kOtiimUs : pid == 0xfb52 ? kOtiimBr : 0;
}

bool A0Path(std::wstring_view path) {
    if (path.find(L"vid_19f5&pid_") == path.npos) return false;
    if (path.find(L"vid_19f5&pid_9054") != path.npos ||
        path.find(L"vid_19f5&pid_fb3a") != path.npos ||
        path.find(L"vid_19f5&pid_fb52") != path.npos)
        return path.find(L"&mi_01") != path.npos;
    return true;
}

bool MatchesA0Collection(const HIDD_ATTRIBUTES& attributes, const HIDP_CAPS& caps) {
    if (caps.UsagePage != 1 || caps.Usage != 0 ||
        !halljoy_nuphy_scale_v1(attributes.VendorID, attributes.ProductID)) return false;
    if (attributes.ProductID == kCritHit) return caps.InputReportByteLength >= 17;
    if (OtiimToken(attributes.ProductID))
        return caps.InputReportByteLength == 65 && caps.OutputReportByteLength == 65;
    if (attributes.ProductID == kWinmix)
        return attributes.VersionNumber == 0x0106 && caps.InputReportByteLength == 65;
    return caps.InputReportByteLength >= 8;
}
constexpr std::uint64_t kA75UltraLayout = 0x4e5052480000fb3eull;
static_assert(sizeof(HallJoyNuPhyDepthDeltaV2) == 8);

struct A0Stream {
    struct Sample { HallJoyNuPhyDepthDeltaV2 delta{}; bool reset = false; };
    struct Session {
        std::array<std::uint8_t, keycode::kCount> slot{};
        unsigned size = 0;
        unsigned active = 0;
        bool critHit = false, chordLogged = false, releaseLogged = false;
    };

    static constexpr auto protocol = NativeAnalogProtocol::NuPhyStream;
    static constexpr auto id = "nuphy-a0-rust";
    static constexpr auto name = L"NuPhy / DrunkDeer";
    static constexpr DWORD proofWindowMs = 100;
    static constexpr DWORD prerequisitePeriodMs = 0;
    static constexpr auto prepareLog = "nuphy.rust.prepare";
    static constexpr auto streamLog = "nuphy.rust.stream";
    static constexpr auto faultLog = "nuphy.rust.worker_fault";

    static std::vector<Target> Discover() {
        return rust_hid_stream::Discover([](const std::wstring& path) {
            return A0Path(path);
        }, [](const HIDD_ATTRIBUTES& attributes, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
            const bool admitted = MatchesA0Collection(attributes, caps);
            if (attributes.VendorID == kVid && attributes.ProductID == kCritHit) {
                SupportLog_Event(admitted ? "crithit.caps.accept" : "crithit.caps.reject", attributes.VersionNumber,
                    SupportLog_Data((unsigned(caps.InputReportByteLength) << 16) | caps.OutputReportByteLength));
                SupportLog_Event("crithit.usage", caps.UsagePage, SupportLog_Data(caps.Usage));
            }
            if (attributes.VendorID == kVid && OtiimToken(attributes.ProductID)) {
                SupportLog_Event(admitted ? "otiim.caps.accept" : "otiim.caps.reject", attributes.ProductID,
                    SupportLog_Data((unsigned(caps.InputReportByteLength) << 16) | caps.OutputReportByteLength));
                SupportLog_Event("otiim.usage", attributes.VersionNumber,
                    SupportLog_Data((unsigned(caps.UsagePage) << 16) | caps.Usage));
            }
            if (!admitted && attributes.ProductID == kWinmix && caps.UsagePage == 1 && caps.Usage == 0)
                SupportLog_Event("nuphy.rust.winmix_caps", attributes.VersionNumber,
                    SupportLog_Data(caps.InputReportByteLength));
            return admitted;
        });
    }

    static Packet Parse(const Target& source, const Report& report, DWORD bytes, Sample& sample) noexcept {
        const auto result = halljoy_nuphy_decode_depth_v2(source.vid, source.pid, report.data(), bytes, &sample.delta);
        if (result == HALLJOY_NUPHY_INVALID && source.pid == kCritHit) {
            static thread_local bool reported = false;
            if (!reported) {
                reported = true;
                SupportLog_Event("crithit.invalid_frame", source.pid, SupportLog_Data(bytes));
            }
            // Discard this delta. An invalid sample is not a transport failure.
            return Packet::Ignore;
        }
        if (result == HALLJOY_NUPHY_INVALID && OtiimToken(source.pid)) {
            // One bounded diagnostic per reader, without recording key codes or depths.
            static thread_local bool reported = false;
            if (!reported) {
                reported = true;
                const char* reason = bytes != 65 || report[0] != 0 ? "otiim.frame_size_or_id" :
                    (report[15] > 1 || !(report[15] | report[16])) ? "otiim.invalid_scale" :
                    "otiim.invalid_position";
                SupportLog_Event(reason, source.pid, SupportLog_Data(bytes));
            }
        }
        sample.reset = result == HALLJOY_NUPHY_RESET;
        switch (result) {
        case HALLJOY_NUPHY_TRAVEL: return Packet::Travel;
        case HALLJOY_NUPHY_RESET: return Packet::Control;
        case HALLJOY_NUPHY_INVALID: return Packet::Invalid;
        default: return Packet::Ignore;
        }
    }

    static Session Bind(physical_analog::Publication& publication, const Target& source) {
        Codes codes{};
        codes.size = halljoy_nuphy_codes_v1(source.vid, source.pid,
            codes.code.data(), static_cast<unsigned>(codes.code.size()));
        codes.Bind(publication);
        Session session{};
        session.size = codes.size;
        session.critHit = source.pid == kCritHit;
        for (unsigned i = 0; i < codes.size; ++i)
            session.slot[codes.code[i]] = static_cast<std::uint8_t>(i + 1);
        return session;
    }

    static Published Update(physical_analog::Publication& publication, Session& session,
        const Sample& sample, std::uint64_t now) {
        if (sample.reset) {
            const bool changed = session.active != 0;
            for (unsigned i = 1; i <= session.size; ++i) {
                const auto slot = static_cast<std::uint8_t>(i);
                if (publication.PhysicalDepth(slot)) publication.PublishDepth(slot, 0, now, true);
            }
            session.active = 0;
            return {changed, 0};
        }
        const auto slot = session.slot[sample.delta.code];
        const bool wasDown = publication.PhysicalDepth(slot) != 0;
        const bool down = sample.delta.depth != 0;
        session.active = session.active - unsigned(wasDown) + unsigned(down);
        if (session.critHit && wasDown != down) {
            if (session.active > 1 && !session.chordLogged) {
                session.chordLogged = true;
                SupportLog_Event("crithit.multikey", kCritHit, SupportLog_Data(session.active));
            }
            if (!down && !session.releaseLogged) {
                session.releaseLogged = true;
                SupportLog_Event("crithit.release", kCritHit, SupportLog_Data(session.active));
            }
        }
        return {publication.PublishDepth(slot, sample.delta.depth, now, true), session.active};
    }

    static void FirstSample(const Target& source) {
        if (source.pid == kCritHit) {
            SupportLog_Event("crithit.first_travel", source.pid, SupportLog_Data(source.reportSize));
            return;
        }
        SupportLog_Event(OtiimToken(source.pid) ? "otiim.first_travel" : "nuphy.rust.first_travel", source.pid,
            SupportLog_Data(halljoy_nuphy_scale_v1(source.vid, source.pid)));
    }
    static void Describe(const Target& source, NativeAnalogBackendTelemetry& out) {
        out.nominalRawLevels = halljoy_nuphy_scale_v1(source.vid, source.pid) + 1u;
        wcsncpy_s(out.deviceName, source.productName.c_str(), _TRUNCATE);
        out.genericProtocol = out.connected && source.pid == kWinmix;
        if (source.vid == kVid && source.pid == kCritHit) {
            out.nominalRawLevels = 0;
            wcsncpy_s(out.deviceName, L"CritHit C-LAVA 81 PRO", _TRUNCATE);
            out.verifiedLayoutToken = out.connected ? kCritHitLayout : 0;
        }
        if (source.vid == kVid && OtiimToken(source.pid)) {
            wcsncpy_s(out.deviceName, L"Redragon Otiim Magnetic K729RGB-M", _TRUNCATE);
            out.outputReportBytes = 65;
            if (out.connected) out.verifiedLayoutToken = OtiimToken(source.pid);
        }
        if (out.connected && source.pid == 0xfb3e) out.verifiedLayoutToken = kA75UltraLayout;
    }
};
}

const wchar_t* MatchLayout(std::uint64_t token) {
    return token == kA75UltraLayout ? layout_selection::MatchDrunkDeer(kVid, 0xfb3e, 0, 0, false, {}) : nullptr;
}

nuphy_gamepad::Mask GamepadTravelMask() {
    nuphy_gamepad::Mask mask = 0;
    route<A0Stream>.VisitProductsWithTravel([&](std::uint16_t pid) {
        const auto index = nuphy_gamepad::Index(kVid, pid);
        if (index < nuphy_gamepad::Models.size()) mask |= nuphy_gamepad::Bit(index);
    });
    return mask;
}

int SelfTest() {
    constexpr struct { std::uint16_t pid, scale; } devices[] = {
        {0xfee0, 1600}, {0xfe70, 800}, {0xfe71, 800},
        {0xfb3e, 400}, {0xfb5e, 400}, {0xfb5c, 400}, {0xfb63, 400},
        {0xfb50, 400}, {0xfb42, 400}, {0xfb7b, 400},
        {0x6112, 800}, {0x6113, 800}, {0x6130, 800}, {0x6132, 800},
        {0x6135, 800}, {0xa011, 800}, {0x6139, 800},
    };
    if (halljoy_nuphy_scale_v1(kVid, 0xffff) || halljoy_nuphy_scale_v1(kVid, 0xfb28) ||
        halljoy_nuphy_scale_v1(0x352d, 0xfb3e)) return 1;
    for (const auto& [pid, scale] : devices) {
        const bool drunkDeer = scale == 400;
        if (halljoy_nuphy_scale_v1(kVid, pid) != scale) return 2;
        const Target source{{}, {}, kVid, pid};
        physical_analog::Publication publication;
        auto session = A0Stream::Bind(publication, source);
        if (session.size != (drunkDeer ? 121u : 120u) || !publication.Owns(0x409) ||
            publication.Owns(0x403) != drunkDeer) return 3;
        Report report{0, 0xa0, 16, 0, 4};
        const unsigned depthOffset = drunkDeer ? 7 : 5;
        report[depthOffset] = static_cast<std::uint8_t>(scale / 2 >> 8);
        report[depthOffset + 1] = static_cast<std::uint8_t>(scale / 2);
        report[drunkDeer ? 5 : 7] = 0xff; // Bytes from the other format must be ignored.
        A0Stream::Sample sample{};
        if (A0Stream::Parse(source, report, 9, sample) != Packet::Travel ||
            A0Stream::Update(publication, session, sample, 100).active != 1 ||
            publication.Read(4, 100).milli != 500) return 4;
        report[4] = 26;
        if (A0Stream::Parse(source, report, 9, sample) != Packet::Travel ||
            A0Stream::Update(publication, session, sample, 200).active != 2 ||
            publication.Read(4, 1000, 500, true).milli != 500) return 5;
        report[depthOffset] = report[depthOffset + 1] = 0;
        if (A0Stream::Parse(source, report, 9, sample) != Packet::Travel ||
            A0Stream::Update(publication, session, sample, 1100).active != 1 ||
            publication.Read(26, 1100).milli || !publication.Read(4, 1100, 500, true).milli) return 6;
        report[1] = 0xa1;
        const auto control = A0Stream::Parse(source, report, 9, sample);
        if (control != (drunkDeer ? Packet::Control : Packet::Ignore)) return 7;
        if (drunkDeer && (A0Stream::Update(publication, session, sample, 1200).active ||
            publication.Read(4, 1200, 500, true).milli || !publication.Owns(4))) return 8;
        publication.Clear();
        if (publication.Owns(4)) return 9;
    }
    // Air75 HE's published release has 7 in the older field and zero in
    // calibrated travel. Exercise the normal publication path with two keys.
    constexpr std::uint16_t airPid = 0x6120;
    HIDD_ATTRIBUTES airAttributes{};
    airAttributes.VendorID = kVid;
    airAttributes.ProductID = airPid;
    HIDP_CAPS airCaps{};
    airCaps.UsagePage = 1;
    airCaps.InputReportByteLength = 65;
    if (!MatchesA0Collection(airAttributes, airCaps) ||
        halljoy_nuphy_scale_v1(kVid, airPid) != 330) return 17;
    const Target air{{}, {}, kVid, airPid, 1, 0, 65};
    physical_analog::Publication airValues;
    auto airSession = A0Stream::Bind(airValues, air);
    A0Stream::Sample airSample{};
    const auto publishAir = [&](std::uint8_t key, std::uint16_t travel,
        std::uint16_t maximum, std::uint64_t time) {
        Report report{0, 0xa0, 0x10, 0, key, 0, 7,
            static_cast<std::uint8_t>(travel >> 8), static_cast<std::uint8_t>(travel)};
        report[15] = static_cast<std::uint8_t>(maximum >> 8);
        report[16] = static_cast<std::uint8_t>(maximum);
        if (A0Stream::Parse(air, report, 65, airSample) != Packet::Travel)
            return static_cast<unsigned>(-1);
        return A0Stream::Update(airValues, airSession, airSample, time).active;
    };
    if (publishAir(0x2c, 330, 330, 100) != 1 || airValues.Read(0x2c, 100).milli != 1000 ||
        publishAir(4, 200, 400, 130) != 2 || airValues.Read(4, 130).milli != 500 ||
        publishAir(0x2c, 0, 330, 160) != 1 || airValues.Read(0x2c, 160).milli != 0 ||
        airValues.Read(4, 160).milli != 500 || !airValues.Clear() || airValues.Owns(4)) return 18;

    HIDD_ATTRIBUTES winmixAttributes{};
    winmixAttributes.VendorID = kVid;
    winmixAttributes.ProductID = kWinmix;
    winmixAttributes.VersionNumber = 0x0106;
    HIDP_CAPS winmixCaps{};
    winmixCaps.UsagePage = 1;
    winmixCaps.InputReportByteLength = 65;
    if (!MatchesA0Collection(winmixAttributes, winmixCaps) ||
        halljoy_nuphy_scale_v1(kVid, kWinmix) != 341) return 11;
    ++winmixAttributes.VersionNumber;
    if (MatchesA0Collection(winmixAttributes, winmixCaps)) return 12;

    // First eight bytes from the WINMIX v106 firmware's A0 producer replay.
    // Remaining sensor and profile bytes are irrelevant to travel.
    constexpr std::array<std::uint8_t, 8> records[] = {
        {0xa0,0x10,0,4,0x17,0xd4,0,100},
        {0xa0,0x10,0,22,0x15,0x7c,0,200},
        {0xa0,0x10,0,4,0x07,0xd0,0,0},
        {0xa0,0x10,0,22,0,0,0,0},
        {0xa0,0x10,0,13,0x1b,0x58,0x01,0x55},
    };
    constexpr unsigned activeCounts[] = {1, 2, 1, 0, 1};
    constexpr unsigned expectedValues[] = {293, 587, 0, 0, 1000};
    const Target winmix{{}, {}, kVid, kWinmix, 1, 0, 65};
    physical_analog::Publication winmixValues;
    auto winmixSession = A0Stream::Bind(winmixValues, winmix);
    A0Stream::Sample winmixSample{};
    Report winmixReport{};
    for (unsigned i = 0; i < std::size(records); ++i) {
        std::copy(records[i].begin(), records[i].end(), winmixReport.begin() + 1);
        if (A0Stream::Parse(winmix, winmixReport, 65, winmixSample) != Packet::Travel ||
            A0Stream::Update(winmixValues, winmixSession, winmixSample, 100 + i).active != activeCounts[i] ||
            winmixValues.Read(records[i][3], 100 + i).milli != expectedValues[i]) return 13;
    }
    if (A0Stream::Parse(winmix, winmixReport, 12, winmixSample) != Packet::Invalid) return 14;
    winmixReport[2] = 0xe0;
    if (A0Stream::Parse(winmix, winmixReport, 65, winmixSample) != Packet::Ignore) return 15;
    winmixValues.Clear();
    if (winmixValues.Owns(4)) return 16;

    BackendAnalogTelemetry input{};
    input.nativeIdentityDeviceCount = 1;
    input.nativeProtocolCount = 1;
    input.nativeProtocols[0].connected = input.nativeProtocols[0].present = true;
    input.nativeProtocols[0].verifiedLayoutToken = kA75UltraLayout;
    KeyboardLayout_SetAutomatic(true);
    KeyboardLayout_UpdateAutomatic(true, input);
    if (!KeyboardLayout_IsAutomaticLocked() ||
        std::wstring_view(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex())) !=
            L"DrunkDeer A75 ANSI") return 10;
    return 0;
}
}

#include "otiim_test.inc"
#include "crithit_test.inc"

const NativeAnalogBackendDescriptor& NuPhyRust_GetNativeBackendDescriptor() {
    return halljoy::rust_hid_stream::DescribeRoute<halljoy::nuphy_rust::A0Stream>();
}

namespace halljoy::nuphy_rust {
namespace {
constexpr auto kOpenProtocol = NativeAnalogProtocol::OpenAir75;
constexpr std::uint16_t kAir75Pid = 0x6120;
constexpr wchar_t kOpenProduct[] = L"Air75 HE (open-air75he)";
constexpr auto kOpenLayout = halljoy::layout_identity::Token("open-air75he", "AIR75-HE-19F5-6120-ANSI");
static_assert(kOpenLayout != 0);
constexpr DWORD kPayload = HALLJOY_OPEN_AIR75_PACKET_BYTES;
constexpr DWORD kWireSize = kPayload + 1;
constexpr DWORD kTimeout = 80;
constexpr DWORD kMinRoundMs = 4;
using IoPacket = std::array<std::uint8_t, kWireSize>;

bool OpenAirCollection(const HIDD_ATTRIBUTES& attrs, const HIDP_CAPS& caps) noexcept {
    return attrs.VendorID == kVid && attrs.ProductID == kAir75Pid &&
        caps.UsagePage == 0xff60 && caps.Usage == 0x61 &&
        caps.InputReportByteLength == kWireSize && caps.OutputReportByteLength == kWireSize;
}

bool OpenAirProduct(const wchar_t* name) noexcept {
    return wcscmp(name, kOpenProduct) == 0;
}

bool Cancelled(HANDLE cancel) noexcept {
    return cancel && WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT;
}

void OpenAirLog(const char* stage, DWORD error) noexcept {
    SupportLog_Event(stage, kAir75Pid, SupportLog_Win32(error));
}

class OpenAirChannel {
public:
    explicit OpenAirChannel(const Target& source)
        : device_(Open(source, GENERIC_READ | GENERIC_WRITE)),
          error_(device_.Valid() ? ERROR_SUCCESS : GetLastError()),
          event_(device_.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr) {
        if (!event_.Valid() && !error_) error_ = GetLastError();
        if (error_) return;
        HIDD_ATTRIBUTES attrs{};
        attrs.Size = sizeof(attrs);
        HIDP_CAPS caps{};
        PHIDP_PREPARSED_DATA prepared = nullptr;
        bool matched = false;
        if (HidD_GetAttributes(device_.value, &attrs) && HidD_GetPreparsedData(device_.value, &prepared)) {
            matched = HidP_GetCaps(prepared, &caps) == HIDP_STATUS_SUCCESS && OpenAirCollection(attrs, caps);
            HidD_FreePreparsedData(prepared);
        }
        wchar_t name[96]{};
        if (!matched || !HidD_GetProductString(device_.value, name, sizeof(name)) || !OpenAirProduct(name))
            error_ = ERROR_INVALID_DATA;
    }

    DWORD OpenError() const noexcept { return error_; }

    DWORD Exchange(const std::uint8_t* request, std::uint8_t* reply, HANDLE cancel) noexcept {
        if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
        if (!HidD_FlushQueue(device_.value)) return GetLastError();
        IoPacket packet{};
        std::copy_n(request, kPayload, packet.begin() + 1);
        DWORD transferred = 0;
        const auto error = TransferPacket(device_.value, event_.value, cancel, packet.data(),
            kWireSize, kTimeout, transferred, true);
        if (error) return error;
        if (transferred != kWireSize) return ERROR_BAD_LENGTH;

        const auto deadline = GetTickCount64() + kTimeout;
        for (auto now = GetTickCount64(); now < deadline; now = GetTickCount64()) {
            if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
            const auto read = TransferPacket(device_.value, event_.value, cancel, packet.data(),
                kWireSize, static_cast<DWORD>(deadline - now), transferred, false);
            if (read) return read;
            if (transferred != kWireSize || packet[0] != 0) return ERROR_BAD_LENGTH;
            if (packet[1] != request[0] || (request[0] == 0x44 && packet[2] != request[1])) continue;
            std::copy_n(packet.begin() + 1, kPayload, reply);
            return ERROR_SUCCESS;
        }
        return ERROR_TIMEOUT;
    }

private:
    Handle device_;
    DWORD error_;
    Handle event_;
};

template<typename Channel>
struct OpenAirIo {
    Channel& channel;
    HANDLE cancel;
    DWORD error = ERROR_SUCCESS;

    static std::uint32_t Exchange(void* context, const std::uint8_t* request, std::uint8_t* reply) noexcept {
        auto& self = *static_cast<OpenAirIo*>(context);
        self.error = self.channel.Exchange(request, reply, self.cancel);
        return self.error == ERROR_SUCCESS;
    }

    DWORD Result(std::uint32_t result, const char* stage) const {
        if (result == HALLJOY_OPEN_AIR75_OK) return ERROR_SUCCESS;
        const auto failure = result == HALLJOY_OPEN_AIR75_TRANSPORT && error ? error : ERROR_INVALID_DATA;
        if (failure != ERROR_OPERATION_ABORTED)
            SupportLog_Event(stage, result, SupportLog_Win32(failure));
        return failure;
    }

    DWORD Prove() {
        return Result(halljoy_open_air75_prove_v1(Exchange, this), "open_air75.protocol_proof");
    }
    DWORD Frame(DepthFrame& frame) {
        return Result(halljoy_open_air75_frame_v1(Exchange, this, frame.data()), "open_air75.depth_round");
    }
};

Codes OpenAirCodes() {
    Codes codes{};
    codes.size = HALLJOY_OPEN_AIR75_KEYS;
    for (unsigned i = 0; i < codes.size; ++i) codes.code[i] = halljoy_open_air75_key_v1(i);
    return codes;
}

struct OpenAirProof {
    std::shared_ptr<const Target> source;
    std::unique_ptr<OpenAirChannel> channel;
    DepthFrame initial{};
};

struct OpenAirDriver {
    using Target = rust_hid_stream::Target;
    using Proof = OpenAirProof;
    static constexpr auto protocol = kOpenProtocol;
    static constexpr auto routeLog = "open_air75.route";

    static std::vector<Target> Discover() {
        return rust_hid_stream::Discover([](const std::wstring& path) {
            return path.find(L"vid_19f5&pid_6120&mi_01") != std::wstring::npos;
        }, [](const HIDD_ATTRIBUTES& attrs, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
            return OpenAirCollection(attrs, caps);
        });
    }

    static std::unique_ptr<Proof> Probe(Target candidate) {
        if (!OpenAirProduct(candidate.productName.c_str())) return {};
        auto proof = std::make_unique<Proof>();
        proof->source = std::make_shared<Target>(std::move(candidate));
        proof->channel = std::make_unique<OpenAirChannel>(*proof->source);
        if (const auto error = proof->channel->OpenError()) {
            OpenAirLog("open_air75.open_or_identity", error);
            return {};
        }
        OpenAirIo io{*proof->channel, nullptr};
        if (io.Prove() || io.Frame(proof->initial)) return {};
        OpenAirLog("open_air75.ready", ERROR_SUCCESS);
        return proof;
    }

    DWORD ReadSession(const Target& source, std::unique_ptr<Proof> proof, HANDLE cancel) {
        auto channel = proof ? std::move(proof->channel) : std::make_unique<OpenAirChannel>(source);
        if (const auto error = channel->OpenError()) {
            SetPresence(true, NativeAnalog_IsAccessBusyError(error));
            OpenAirLog("open_air75.open_or_identity", error);
            if (error == ERROR_INVALID_DATA) WaitForSingleObject(cancel, INFINITE);
            return error;
        }
        OpenAirIo io{*channel, cancel};
        if (!proof) {
            if (const auto error = io.Prove()) {
                if (error == ERROR_INVALID_DATA) WaitForSingleObject(cancel, INFINITE);
                return error;
            }
        }
        SetPresence(true, false);
        const auto codes = OpenAirCodes();
        codes.Bind(values_);
        unsigned peak = 0, previous = 0;
        bool release = false;
        const auto submit = [&](const DepthFrame& frame, std::uint64_t time) {
            const auto published = rust_hid_stream::Publish(values_, codes, frame, time);
            active_.store(published.active);
            last_.store(time);
            updates_.fetch_add(1);
            const bool first = !connected_.exchange(true);
            if (first) SupportLog_Event("open_air75.first_sample", codes.size);
            if (published.active > peak) {
                peak = published.active;
                SupportLog_Event("open_air75.maximum_held", peak);
            }
            if (!release && published.active < previous) {
                release = true;
                SupportLog_Event("open_air75.first_release", published.active);
            }
            previous = published.active;
            if (first || published.changed) RealtimeLoop_NotifyInputChanged();
        };
        if (proof && !Cancelled(cancel)) submit(proof->initial, GetTickCount64());
        DepthFrame frame{};
        while (!Cancelled(cancel)) {
            const auto started = GetTickCount64();
            if (const auto failure = io.Frame(frame)) return failure;
            if (Cancelled(cancel)) break;
            const auto now = GetTickCount64();
            submit(frame, now);
            if (now - started < kMinRoundMs)
                WaitForSingleObject(cancel, static_cast<DWORD>(kMinRoundMs - (now - started)));
        }
        return ERROR_OPERATION_ABORTED;
    }

    void Clear() noexcept {
        const auto connected = connected_.exchange(false);
        active_.store(0);
        last_.store(0);
        if (values_.Clear() || connected) {
            SupportLog_Event("open_air75.cleanup", kAir75Pid);
            RealtimeLoop_NotifyInputChanged();
        }
    }

    void SetPresence(bool present, bool busy) { present_.store(present); busy_.store(busy); }
    void Recovering(const Target&, DWORD error, bool changed) {
        failures_.fetch_add(1);
        if (changed) OpenAirLog("open_air75.reconnect", error);
    }
    void WorkerFault() noexcept { SupportLog_Event("open_air75.worker_fault", kAir75Pid); }
    bool Present() const { return present_.load(); }
    bool Connected() const { return connected_.load(); }
    bool Owns(std::uint16_t code) const { return values_.Owns(code); }
    std::uint16_t Get(std::uint16_t code) const { return values_.Read(code, GetTickCount64(), 250).milli; }
    float GetDepth(std::uint16_t code) const { return values_.ReadDepth(code, GetTickCount64(), 250).value; }
    void Observe(observation::Sink sink) const { values_.Observations(sink); }

    void Telemetry(const Target& source, NativeAnalogBackendTelemetry& out) const {
        out.present = Present();
        out.connected = Connected();
        out.accessBusy = busy_.load();
        out.vendorId = source.vid;
        out.productId = source.pid;
        out.usagePage = source.page;
        out.usage = source.usage;
        out.inputReportBytes = out.outputReportBytes = kWireSize;
        out.nominalRawLevels = 251;
        out.mappedKeys = out.connected ? HALLJOY_OPEN_AIR75_KEYS : 0;
        out.verifiedLayoutToken = out.connected ? kOpenLayout : 0;
        out.activeKeys = active_.load();
        out.successfulUpdates = updates_.load();
        out.failedUpdates = failures_.load();
        const auto last = last_.load(), now = GetTickCount64();
        if (last && last <= now) out.lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
        wcscpy_s(out.deviceName, kOpenProduct);
    }

private:
    physical_analog::Publication values_;
    std::atomic<bool> present_{false}, connected_{false}, busy_{false};
    std::atomic<unsigned> active_{0};
    std::atomic<std::uint64_t> last_{0}, updates_{0}, failures_{0};
};

PolledHidRoutes<OpenAirDriver> openAirRoute;
}

int OpenAirSelfTest() {
    HIDD_ATTRIBUTES attrs{};
    attrs.VendorID = kVid;
    attrs.ProductID = kAir75Pid;
    HIDP_CAPS caps{};
    caps.UsagePage = 0xff60;
    caps.Usage = 0x61;
    caps.InputReportByteLength = caps.OutputReportByteLength = kWireSize;
    if (!OpenAirCollection(attrs, caps) || !OpenAirProduct(kOpenProduct) ||
        OpenAirProduct(L"NuPhy Air75 HE") || OpenAirProduct(L"Air75 HE")) return 1;
    caps.OutputReportByteLength--;
    if (OpenAirCollection(attrs, caps)) return 2;
    caps.OutputReportByteLength++;
    attrs.ProductID = 0x6f10; // Bootloader.
    if (OpenAirCollection(attrs, caps)) return 3;

    struct Replay {
        unsigned calls = 0, pages = 0;
        unsigned active = 0;
        std::uint8_t version = 3;
        bool badPage = false, fail = false;
        DWORD Exchange(const std::uint8_t* request, std::uint8_t* reply, HANDLE cancel) noexcept {
            if (Cancelled(cancel)) return ERROR_OPERATION_ABORTED;
            ++calls;
            if (fail) return ERROR_SHARING_VIOLATION;
            reply[0] = request[0];
            if (request[0] == 0x40) {
                reply[1] = version;
                return ERROR_SUCCESS; // Metadata remains optional.
            }
            constexpr std::uint8_t offsets[] = {0, 30, 60};
            constexpr std::uint8_t sizes[] = {30, 30, 24};
            const auto page = pages++ % 3;
            if (request[0] != 0x44 || request[1] != offsets[page] || request[2] != sizes[page])
                return ERROR_INVALID_PARAMETER;
            reply[1] = request[1];
            reply[2] = badPage && page == 2 ? 23 : request[2];
            for (unsigned i = 0; i < request[2]; ++i) {
                const auto key = halljoy_open_air75_key_v1(request[1] + i);
                const std::uint16_t raw = active && key == 70 ? 1000 : active == 2 && key == 4 ? 4 : 0;
                reply[3 + i * 2] = static_cast<std::uint8_t>(raw);
                reply[4 + i * 2] = static_cast<std::uint8_t>(raw >> 8);
            }
            return ERROR_SUCCESS;
        }
    } wire;
    OpenAirIo io{wire, nullptr};
    if (io.Prove() || wire.calls != 1) return 4;
    DepthFrame frame{};
    auto codes = OpenAirCodes();
    physical_analog::Publication values;
    codes.Bind(values);
    if (!values.Owns(70) || !values.Owns(0x409) || io.Frame(frame) ||
        rust_hid_stream::Publish(values, codes, frame, 100).active != 0) return 5;
    wire.active = 2;
    if (io.Frame(frame) || rust_hid_stream::Publish(values, codes, frame, 110).active != 2 ||
        values.Read(4, 110).milli != 4 || values.Read(70, 110).milli != 1000) return 6;
    wire.active = 1;
    if (io.Frame(frame) || rust_hid_stream::Publish(values, codes, frame, 120).active != 1 ||
        values.Read(4, 120).milli != 0 || values.Read(70, 120).milli != 1000) return 7;
    wire.active = 0;
    wire.badPage = true;
    if (io.Frame(frame) != ERROR_INVALID_DATA || frame[70] != 1.0f ||
        !values.Clear() || values.Owns(70)) return 8;
    wire.version = 2;
    if (io.Prove() != ERROR_INVALID_DATA) return 9;
    wire.fail = true;
    if (io.Prove() != ERROR_SHARING_VIOLATION) return 10;
    Handle cancel(CreateEventW(nullptr, TRUE, TRUE, nullptr));
    if (!cancel.Valid()) return 11;
    io.cancel = cancel.value;
    const auto calls = wire.calls;
    if (io.Prove() != ERROR_OPERATION_ABORTED || wire.calls != calls) return 12;

    BackendAnalogTelemetry input{};
    input.nativeIdentityDeviceCount = input.nativeProtocolCount = 1;
    input.nativeProtocols[0].connected = input.nativeProtocols[0].present = true;
    input.nativeProtocols[0].verifiedLayoutToken = kOpenLayout;
    KeyboardLayout_SetAutomatic(true);
    KeyboardLayout_UpdateAutomatic(true, input);
    if (!KeyboardLayout_IsAutomaticLocked() ||
        std::wstring_view(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex())) !=
            L"NuPhy Air75 HE ANSI") return 13;
    return 0;
}
}

const NativeAnalogBackendDescriptor& OpenAir75_GetNativeBackendDescriptor() {
    using namespace halljoy::nuphy_rust;
    static const NativeAnalogBackendDescriptor descriptor{
        kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
        "open-air75he", kOpenProduct, kOpenProtocol, NativeAnalogStartPhase::BeforeUap,
        NativeAnalogBackendFlag_PolledTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
        +[] { return openAirRoute.Prepare(); },
        +[] { return openAirRoute.Start(); },
        +[](halljoy::lifecycle::GenerationId generation) { return openAirRoute.Stop(generation); },
        nullptr,
        +[] { return openAirRoute.Present(); },
        +[] { return openAirRoute.Connected(); },
        +[](std::uint16_t hid) { return openAirRoute.Owns(hid); },
        +[](std::uint16_t hid) { return openAirRoute.Get(hid); },
        +[](NativeAnalogBackendTelemetry* out) { openAirRoute.Telemetry(out); },
        nullptr,
        +[](halljoy::observation::Sink sink) { openAirRoute.Observe(sink); },
        +[](std::span<const std::string> paths) { openAirRoute.ReprobeBeforeUapRestart(paths); },
        +[](std::uint16_t hid) { return openAirRoute.GetDepth(hid); }
    };
    return descriptor;
}
