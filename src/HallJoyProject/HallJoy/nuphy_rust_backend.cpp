#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "backend.h"
#include "first_run_layout.h"
#include "halljoy_nuphy.h"
#include "keyboard_layout.h"
#include "nuphy_rust_backend.h"
#include "proven_hid_stream.h"

namespace halljoy::nuphy_rust {
namespace {
using namespace rust_hid_stream;
constexpr std::uint16_t kVid = nuphy_gamepad::VendorId;
constexpr std::uint16_t kWinmix = 0x6131;

bool MatchesA0Collection(const HIDD_ATTRIBUTES& attributes, const HIDP_CAPS& caps) {
    if (caps.UsagePage != 1 || caps.Usage != 0 ||
        !halljoy_nuphy_scale_v1(attributes.VendorID, attributes.ProductID)) return false;
    if (attributes.ProductID == kWinmix)
        return attributes.VersionNumber == 0x0106 && caps.InputReportByteLength == 65;
    return caps.InputReportByteLength >= 8;
}
constexpr std::uint64_t kA75UltraLayout = 0x4e5052480000fb3eull;
static_assert(sizeof(HallJoyNuPhyDeltaV1) == 4);

struct A0Stream {
    struct Sample { HallJoyNuPhyDeltaV1 delta{}; bool reset = false; };
    struct Session {
        std::array<std::uint8_t, keycode::kCount> slot{};
        unsigned size = 0;
        unsigned active = 0;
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
            return path.find(L"vid_19f5&pid_") != std::wstring::npos;
        }, [](const HIDD_ATTRIBUTES& attributes, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
            const bool admitted = MatchesA0Collection(attributes, caps);
            if (!admitted && attributes.ProductID == kWinmix && caps.UsagePage == 1 && caps.Usage == 0)
                SupportLog_Event("nuphy.rust.winmix_caps", attributes.VersionNumber,
                    SupportLog_Data(caps.InputReportByteLength));
            return admitted;
        });
    }

    static Packet Parse(const Target& source, const Report& report, DWORD bytes, Sample& sample) noexcept {
        const auto result = halljoy_nuphy_decode_v1(source.vid, source.pid, report.data(), bytes, &sample.delta);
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
                if (publication.PhysicalMilli(slot)) publication.Publish(slot, 0, now, true);
            }
            session.active = 0;
            return {changed, 0};
        }
        const auto slot = session.slot[sample.delta.code];
        const bool wasDown = publication.PhysicalMilli(slot) != 0;
        const bool down = sample.delta.milli != 0;
        session.active = session.active - unsigned(wasDown) + unsigned(down);
        return {publication.Publish(slot, sample.delta.milli, now, true), session.active};
    }

    static void FirstSample(const Target& source) {
        SupportLog_Event("nuphy.rust.first_travel", source.pid,
            SupportLog_Data(halljoy_nuphy_scale_v1(source.vid, source.pid)));
    }
    static void Describe(const Target& source, NativeAnalogBackendTelemetry& out) {
        out.nominalRawLevels = halljoy_nuphy_scale_v1(source.vid, source.pid) + 1u;
        wcsncpy_s(out.deviceName, source.productName.c_str(), _TRUNCATE);
        out.genericProtocol = out.connected && source.pid == kWinmix;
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
        {0x6120, 1600}, {0xfee0, 1600}, {0xfe70, 800}, {0xfe71, 800},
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

const NativeAnalogBackendDescriptor& NuPhyRust_GetNativeBackendDescriptor() {
    return halljoy::rust_hid_stream::DescribeRoute<halljoy::nuphy_rust::A0Stream>();
}
