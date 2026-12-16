#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "halljoy_wooting.h"
#include "proven_hid_stream.h"
#include "wooting_rust_backend.h"

#include <array>

namespace halljoy::wooting_rust {
namespace {
constexpr auto kProtocol = NativeAnalogProtocol::WootingStream;
using namespace rust_hid_stream;
using Frame = DepthFrame;
static_assert(Frame{}.size() == HALLJOY_WOOTING_KEY_COUNT);

std::vector<Target> Discover() {
    return rust_hid_stream::Discover([](const std::wstring& path) {
        return path.find(L"vid_31e3&pid_") != std::wstring::npos ||
            path.find(L"vid_03eb&pid_ff01") != std::wstring::npos ||
            path.find(L"vid_03eb&pid_ff02") != std::wstring::npos;
    }, [](const HIDD_ATTRIBUTES& attributes, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
        return caps.InputReportByteLength >= 3 &&
            halljoy_wooting_protocol_v1(attributes.VendorID, attributes.ProductID, caps.UsagePage);
    });
}

bool Decode(const Target& target, const Report& report, Frame& frame) {
    return halljoy_wooting_decode_depth_v2(target.vid, target.pid, target.page,
        report.data(), target.reportSize, frame.data()) != 0;
}

Codes Bind(physical_analog::Publication& publication, const Target& target) {
    Codes codes{};
    codes.size = halljoy_wooting_codes_v1(target.vid, target.pid, target.page,
        codes.code.data(), static_cast<unsigned>(codes.code.size()));
    codes.Bind(publication);
    return codes;
}

struct WootingStream {
    using Sample = Frame;
    using Session = Codes;
    static constexpr auto protocol = kProtocol;
    static constexpr auto id = "wooting-stream-rust";
    static constexpr auto name = L"Wooting";
    static constexpr DWORD proofWindowMs = 80;
    static constexpr DWORD prerequisitePeriodMs = 0;
    static constexpr auto prepareLog = "wooting.rust.route_prepare";
    static constexpr auto streamLog = "wooting.rust.stream";
    static constexpr auto faultLog = "wooting.rust.worker_fault";

    static std::vector<Target> Discover() { return wooting_rust::Discover(); }
    static Packet Parse(const Target& source, const Report& report, DWORD bytes, Frame& frame) noexcept {
        return bytes == source.reportSize && Decode(source, report, frame) ? Packet::Travel : Packet::Invalid;
    }
    static Session Bind(physical_analog::Publication& publication, const Target& source) {
        return wooting_rust::Bind(publication, source);
    }
    static Published Update(physical_analog::Publication& publication, Session& codes,
        const Frame& frame, std::uint64_t now) {
        return Publish(publication, codes, frame, now);
    }
    static void FirstSample(const Target& source) {
        SupportLog_Event("wooting.rust.first_frame", halljoy_wooting_protocol_v1(source.vid, source.pid, source.page));
    }
    static void Describe(const Target& source, NativeAnalogBackendTelemetry& out) {
        out.nominalRawLevels = source.page == 0xff54 ? 256 : 1024;
    }
};

// Script transport only for the existing Wooting self-test. The production
// route still owns worker synchronization, Rust proof, claims and publication.
constexpr wchar_t kOldTestPath[] = LR"(\\?\hid#vid_03eb&pid_ff02#rebind_first)";
constexpr wchar_t kNewTestPath[] = LR"(\\?\hid#vid_03eb&pid_ff02#rebind_second)";
constexpr wchar_t kLateTestPath[] = LR"(\\?\hid#vid_03eb&pid_ff02#rebind_late)";
constexpr wchar_t kSiblingTestPath[] = LR"(\\?\hid#vid_03eb&pid_ff02#rebind_sibling)";

struct RebindStream : WootingStream {
    static constexpr auto protocol = NativeAnalogProtocol::Simulator;
    static inline std::vector<Target> devices;
    static std::vector<Target> Discover() { return devices; }
};

struct RebindTransport {
    static inline HANDLE unplugOld = nullptr;
    static inline HANDLE releaseOld = nullptr;
    static inline HANDLE lateFrame = nullptr;

    static HANDLE Open(const Target& source) {
        if (source.path == kOldTestPath && WaitForSingleObject(unplugOld, 0) == WAIT_OBJECT_0) {
            SetLastError(ERROR_DEVICE_NOT_CONNECTED);
            return INVALID_HANDLE_VALUE;
        }
        return CreateEventW(nullptr, TRUE, FALSE, nullptr);
    }

    static DWORD Read(const Target& source, HANDLE, HANDLE, HANDLE stop, Report& report,
        DWORD timeout, DWORD& transferred) {
        const bool oldPath = source.path == kOldTestPath;
        if (source.path == kLateTestPath) {
            if (!stop) return ERROR_TIMEOUT;
            const HANDLE waits[] = {stop, lateFrame};
            const auto result = WaitForMultipleObjects(2, waits, FALSE, timeout);
            if (result == WAIT_OBJECT_0) return ERROR_OPERATION_ABORTED;
            if (result != WAIT_OBJECT_0 + 1) return ERROR_TIMEOUT;
            ResetEvent(lateFrame);
            report = {0, 0, 5, 153};
            transferred = source.reportSize;
            return ERROR_SUCCESS;
        }
        if (!stop) {
            const auto depth = static_cast<std::uint8_t>(oldPath ? 102 : 51);
            report = {0, 0, 4, depth};
            const bool malformed = source.path == kSiblingTestPath;
            transferred = malformed ? 1 : source.reportSize;
            if (malformed) Sleep(1);
            return ERROR_SUCCESS;
        }
        const HANDLE waits[] = {stop, unplugOld, releaseOld};
        const auto result = WaitForMultipleObjects(oldPath ? 3 : 1, waits, FALSE, timeout);
        if (result == WAIT_OBJECT_0) return ERROR_OPERATION_ABORTED;
        if (result == WAIT_OBJECT_0 + 1) return ERROR_DEVICE_NOT_CONNECTED;
        if (result == WAIT_OBJECT_0 + 2) {
            ResetEvent(releaseOld);
            report = {};
            transferred = source.reportSize;
            return ERROR_SUCCESS;
        }
        return ERROR_TIMEOUT;
    }
};

bool TestMultiplePaths() {
    using native_hid::MakeInterfaceClaimToken;
    Handle unplugOld(CreateEventW(nullptr, TRUE, FALSE, nullptr));
    Handle releaseOld(CreateEventW(nullptr, TRUE, FALSE, nullptr));
    Handle lateFrame(CreateEventW(nullptr, TRUE, FALSE, nullptr));
    if (!unplugOld.Valid() || !releaseOld.Valid() || !lateFrame.Valid()) return false;
    RebindTransport::lateFrame = lateFrame.value;
    RebindTransport::unplugOld = unplugOld.value;
    RebindTransport::releaseOld = releaseOld.value;
    const Target old{kOldTestPath, {}, 0x03eb, 0xff02, 0xff54, 0, 13};
    const Target next{kNewTestPath, {}, 0x03eb, 0xff02, 0xff54, 0, 13};
    const Target malformed{kSiblingTestPath, {}, 0x03eb, 0xff02, 0xff54, 0, 13};
    const Target late{kLateTestPath, {}, 0x03eb, 0xff02, 0xff54, 0, 13};
    RebindStream::devices = {old, next, malformed, late};
    ProvenStreams<RebindStream, RebindTransport> test;
    auto await = [](auto condition) {
        for (const auto deadline = GetTickCount64() + 1500; GetTickCount64() < deadline; Sleep(1))
            if (condition()) return true;
        return condition();
    };
    const auto owned = [](const Target& source) {
        return NativeAnalogRouting_IsClaimedBy(source.path.c_str(), RebindStream::protocol);
    };
    const auto run = [&] {
        if (!test.Prepare() || !test.Start() || !await([&] { return test.Owns(4) && test.Get(4) == 400; }))
            return false;
        if (!owned(old) || !owned(next) || owned(malformed) || !owned(late) || test.Get(5))
            return false;
        SetEvent(lateFrame.value);
        if (!await([&] { return test.Get(5) == 600; })) return false;
        SetEvent(releaseOld.value);
        if (!await([&] { return test.Connected() && test.Get(4) == 200; })) return false;

        SetEvent(unplugOld.value);
        RebindStream::devices = {next, malformed, late};
        std::array paths{MakeInterfaceClaimToken(next.path), MakeInterfaceClaimToken(malformed.path),
            MakeInterfaceClaimToken(late.path)};
        std::sort(paths.begin(), paths.end());
        test.ReprobeBeforeUapRestart(paths);
        return !owned(old) && owned(next) && !owned(malformed) && test.Connected() && test.Get(4) == 200;
    };
    const bool passed = run();
    const auto stopped = test.Stop(halljoy::lifecycle::GenerationId{1});
    test.ReprobeBeforeUapRestart({});
    const bool released = !owned(next) && !owned(late);
    NativeAnalogRouting_Reset();
    return passed && stopped.Completed() && released && !test.Connected() &&
        test.Get(4) == 0 && test.Get(5) == 0;
}
}

int SelfTest() {
    using namespace halljoy::wooting_physical;
    if (halljoy_wooting_protocol_v1(0x03eb, 0xff01, 0xff54) != HALLJOY_WOOTING_V1 ||
        halljoy_wooting_protocol_v1(0x03eb, 0xff02, 0xff54) != HALLJOY_WOOTING_V1 ||
        halljoy_wooting_protocol_v1(0x03eb, 0xff01, 0xff53) ||
        halljoy_wooting_protocol_v1(0x31e3, 0x1340, 0x01)) return 1;
    Report report{0, 0, 4, 255, 0, 4, 51, 0, 0, 0, 0, 5, 255};
    Frame frame{};
    Target legacy{{}, {}, 0x03eb, 0xff02, 0xff54, 0, 13};
    physical_analog::Publication publication;
    auto codes = Bind(publication, legacy);
    if (!Decode(legacy, report, frame) || !Publish(publication, codes, frame, 100).changed ||
        publication.Read(4, 100).milli != 200 || publication.Read(5, 100).milli != 0 ||
        publication.Owns(kLeftSpace) || !publication.Clear()) return 2;
    for (const auto pid : std::array<std::uint16_t, 3>{0x1340, 0x1410, 0x1320}) {
        Target modern{{}, {}, 0x31e3, pid, 0xff53, 0, 5};
        codes = Bind(publication, modern);
        for (unsigned pos = 0; pos < 256; ++pos) {
            report = {0, static_cast<std::uint8_t>(pos), 44, 0x40, 0x81};
            if (!Decode(modern, report, frame)) return 3;
            const auto physical = Slot(modern.vid, modern.pid, static_cast<std::uint8_t>(pos));
            const auto result = Publish(publication, codes, frame, 100 + pos);
            if (publication.Read(44, 700 + pos, 500, true).milli != 505 ||
                result.active != (physical >= 0 ? 2u : 1u)) return 4;
            for (unsigned i = 0; i < 4; ++i)
                if (publication.Read(Code(i), 100 + pos).milli != (int(i) == physical ? 505 : 0)) return 5;
        }
        report = {};
        if (!Decode(modern, report, frame) || Publish(publication, codes, frame, 400).active != 0 ||
            !publication.Owns(44) || publication.Read(44, 400).milli != 0) return 6;
        publication.Clear();
        if (publication.Owns(44)) return 7;
    }
    struct Replay {
        const Target& source;
        const Report& report;
        Frame& frame;
        unsigned reads = 0;
        bool stopped = false;
        bool stopOnRead = false;
    };
    report = {0, 0, 4, 255, 0, 4, 51, 0, 0, 0, 0, 5, 255};
    Replay replay{legacy, report, frame};
    const HallJoyHidPortV1 port{
        &replay,
        +[](void* context) -> std::uint64_t { return 100 + 10 * static_cast<Replay*>(context)->reads; },
        +[](void* context) -> std::uint32_t { return static_cast<Replay*>(context)->stopped; },
        +[](void* context, std::uint32_t timeout, std::uint32_t* error) -> std::uint32_t {
            auto& script = *static_cast<Replay*>(context);
            if (timeout != 80 - 10 * script.reads) return HALLJOY_HID_INVALID;
            if (!script.reads++) return HALLJOY_HID_CONTROL;
            if (script.reads == 3 && !script.stopOnRead) {
                *error = ERROR_OPERATION_ABORTED;
                return HALLJOY_HID_IO_ERROR;
            }
            if (script.stopOnRead) script.stopped = true;
            return static_cast<std::uint32_t>(
                WootingStream::Parse(script.source, script.report, script.source.reportSize, script.frame));
        }
    };
    std::uint32_t error = 0;
    if (halljoy_hid_read_sample_v1(&port, 180, false, &error) != HALLJOY_HID_SAMPLE ||
        replay.reads != 2 || frame[4] != 0.2f || error) return 8;
    if (halljoy_hid_read_sample_v1(&port, 180, true, &error) != HALLJOY_HID_TRANSPORT_ERROR ||
        error != ERROR_OPERATION_ABORTED) return 9;
    replay.stopOnRead = true;
    if (halljoy_hid_read_sample_v1(&port, 180, true, &error) != HALLJOY_HID_STOPPED || error) return 10;
    if (!TestMultiplePaths()) return 11;
    return 0;
}
}

const NativeAnalogBackendDescriptor& WootingRust_GetNativeBackendDescriptor() {
    return halljoy::rust_hid_stream::DescribeRoute<halljoy::wooting_rust::WootingStream>();
}
