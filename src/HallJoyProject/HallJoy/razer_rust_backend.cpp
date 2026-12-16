#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "halljoy_razer.h"
#include "proven_hid_stream.h"
#include "razer_rust_backend.h"
#include "razer_synapse.h"

#include <algorithm>
#include <iterator>

namespace halljoy::razer_rust {
namespace {
using namespace rust_hid_stream;
using Frame = DepthFrame;
constexpr auto kProtocol = NativeAnalogProtocol::RazerHuntsmanStream;
static_assert(Frame{}.size() == HALLJOY_RAZER_KEY_COUNT);

struct Model {
    std::uint16_t pid;
    const wchar_t* pathIdentity;
    const wchar_t* name;
};
constexpr Model kModels[] = {
    {0x0266, L"vid_1532&pid_0266", L"Razer Huntsman V2 Analog"},
    {0x0282, L"vid_1532&pid_0282", L"Razer Huntsman Mini Analog"},
    {0x02a6, L"vid_1532&pid_02a6", L"Razer Huntsman V3 Pro"},
    {0x02a7, L"vid_1532&pid_02a7", L"Razer Huntsman V3 Pro Tenkeyless"},
    {0x02b0, L"vid_1532&pid_02b0", L"Razer Huntsman V3 Pro Mini"},
};

std::vector<Target> Discover() {
    return rust_hid_stream::Discover([](const std::wstring& path) {
        return std::any_of(std::begin(kModels), std::end(kModels), [&](const Model& model) {
            return path.find(model.pathIdentity) != std::wstring::npos;
        });
    }, [](const HIDD_ATTRIBUTES& attributes, PHIDP_PREPARSED_DATA prepared, const HIDP_CAPS& caps) {
        const auto rid = halljoy_razer_report_id_v1(attributes.VendorID, attributes.ProductID);
        Report scratch{};
        return rid && caps.InputReportByteLength >= 2 &&
            HidP_InitializeReportForID(HidP_Input, rid, prepared,
                reinterpret_cast<PCHAR>(scratch.data()), caps.InputReportByteLength) == HIDP_STATUS_SUCCESS;
    });
}

bool Decode(const Target& source, const Report& report, DWORD bytes, Frame& frame) {
    return halljoy_razer_decode_depth_v2(source.vid, source.pid, report.data(), bytes, frame.data()) != 0;
}

Codes Bind(physical_analog::Publication& publication) {
    Codes codes{};
    codes.size = halljoy_razer_codes_v1(codes.code.data(), static_cast<unsigned>(codes.code.size()));
    codes.Bind(publication);
    return codes;
}

struct HuntsmanStream {
    using Sample = Frame;
    using Session = Codes;
    static constexpr auto protocol = kProtocol;
    static constexpr auto id = "razer-huntsman-rust";
    static constexpr auto name = L"Razer Huntsman";
    static constexpr DWORD proofWindowMs = 100;
    static constexpr DWORD prerequisitePeriodMs = 1000;
    static constexpr auto prepareLog = "razer.rust.prepare";
    static constexpr auto streamLog = "razer.rust.stream";
    static constexpr auto faultLog = "razer.rust.worker_fault";

    static std::vector<Target> Discover() { return razer_rust::Discover(); }
    static bool Prerequisite() { return razer::SynapseRunning(); }
    static Packet Parse(const Target& source, const Report& report, DWORD bytes, Frame& frame) noexcept {
        return Decode(source, report, bytes, frame) ? Packet::Travel : Packet::Ignore;
    }
    static Session Bind(physical_analog::Publication& publication, const Target&) {
        return razer_rust::Bind(publication);
    }
    static Published Update(physical_analog::Publication& publication, Session& codes,
        const Frame& frame, std::uint64_t now) {
        return Publish(publication, codes, frame, now);
    }
    static void FirstSample(const Target& source) {
        SupportLog_Event("razer.rust.first_frame", source.pid,
            SupportLog_Data(halljoy_razer_report_id_v1(source.vid, source.pid)));
    }
    static void Describe(const Target& source, NativeAnalogBackendTelemetry& out) {
        out.nominalRawLevels = 256;
        for (const auto& model : kModels)
            if (model.pid == source.pid) wcsncpy_s(out.deviceName, model.name, _TRUNCATE);
    }
};
}

int SelfTest() {
    constexpr std::uint8_t scans[] = {0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
        0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0f};
    physical_analog::Publication publication;
    const auto codes = Bind(publication);
    if (codes.size != 104 || !publication.Owns(0x409) || publication.Owns(0x65)) return 1;
    if (halljoy_razer_report_id_v1(0x1532, 0x0244) || halljoy_razer_report_id_v1(0x1532, 0x02cf)) return 2;
    for (const auto& model : kModels) {
        const Target source{{}, {}, 0x1532, model.pid};
        const auto rid = halljoy_razer_report_id_v1(source.vid, source.pid);
        const bool v2 = model.pid == 0x0266 || model.pid == 0x0282;
        const unsigned stride = v2 ? 2 : 3;
        const unsigned count = v2 ? 11 : 15;
        if (rid != (v2 ? 7 : 11)) return 3;
        Report report{rid};
        for (unsigned index = 0; index < count; ++index) {
            report[1 + stride * index] = index + 1 == count ? std::uint8_t{0x3b} : scans[index];
            report[2 + stride * index] = 127;
        }
        Frame frame{};
        if (!Decode(source, report, 1 + stride * count, frame) ||
            Publish(publication, codes, frame, 100).active != count ||
            publication.Read(0x35, 100).milli != 498 || publication.Read(0x409, 100).milli != 498) return 4;
        const auto previous = frame;
        report[0] = 1;
        if (Decode(source, report, 1 + stride * count, frame) || frame != previous ||
            publication.Read(0x35, 1000, 500, true).milli != 498) return 5;
        report = {rid, 0x3b, 255, 0};
        if (!Decode(source, report, 1 + stride, frame) ||
            Publish(publication, codes, frame, 200).active != 1 ||
            publication.Read(0x35, 200).milli || publication.Read(0x409, 200).milli != 1000) return 6;
        report[1] = 0;
        if (!Decode(source, report, 2, frame) || Publish(publication, codes, frame, 300).active ||
            publication.Read(0x409, 300).milli) return 7;
    }
    publication.Clear();
    if (publication.Owns(0x409)) return 8;
    return 0;
}
}

const NativeAnalogBackendDescriptor& RazerRust_GetNativeBackendDescriptor() {
    return halljoy::rust_hid_stream::DescribeRoute<halljoy::razer_rust::HuntsmanStream>();
}
