// Hardware-isolated replay through the normal Windows transport contract,
// shared Rust round decoder, layout auto-selection and publication path.
#include "backend.h"
#include "keyboard_layout.h"
#include "support_notice_catalog.h"

int DarkProjectGamma_Test()
{
    namespace rm = aula_win60he;
    constexpr auto token = halljoy::layout_identity::Token("aula-rm6x21", "02040101");
    static_assert(token != 0);
    static_assert(rm::PathContainsKnownUsbIdentity(L"hid#vid_1ca4&pid_0101&mi_02"));
    Session session;
    auto& c = session.candidate;
    c.attributes.VendorID = 0x1ca4;
    c.attributes.ProductID = 0x0102;
    c.caps.UsagePage = 0xffa0;
    c.caps.Usage = 1;
    c.caps.InputReportByteLength = c.caps.OutputReportByteLength = 65;
    if (IsFingerprint(c)) return 1;
    c.attributes.ProductID = 0x0101;
    c.caps.UsagePage = 1;
    if (IsFingerprint(c)) return 2;
    c.caps.UsagePage = 0xffa0;
    c.caps.OutputReportByteLength = 64;
    if (IsFingerprint(c)) return 3;
    c.caps.OutputReportByteLength = 65;
    if (!IsFingerprint(c)) return 4;

    struct Wire final : rm::ReportTransport {
        rm::ResponseStream reply{};
        unsigned next = 0, available = 0, frame = 0, writes = 0, scenario = 0;
        enum Fault { Good, Board, Scale, Factory, Truncated, Checksum, Cancelled, Range } fault = Good;
        bool FlushInput() override { return next == available && fault != Cancelled; }
        std::uint64_t NowMilliseconds() const noexcept override { return 1; }
        bool ReadReport(std::uint32_t, rm::Report* out) override {
            if (next == available) return false;
            std::copy_n(reply.data() + next++ * 64, 64, out->data());
            return true;
        }
        bool WriteReport(const rm::Report& q) override {
            ++writes;
            reply.fill(0);
            auto* p = reply.data() + 4;
            if (q[0] != 92 || q[1] > 60 || q[3] != rm::ComputeChecksum(q[1], q[2], q.data()+4)) return false;
            reply[0] = 92;
            reply[2] = q[2] | 128;
            switch (q[2]) {
            case 1:
                reply[1] = 60;
                p[1] = fault == Board ? 2 : 1;
                p[2] = 1; p[3] = 4; p[4] = 2;
                p[8] = p[25] = p[42] = 16;
                if (scenario < 2) {
                    std::memcpy(p+26, scenario ? "App V1.0.6" : "App V1.0.7", 10);
                    std::memcpy(p+43, scenario ? "Dec  4 " : "Dec  7 ", 7);
                }
                p[59] = 255;
                break;
            case 0:
                if (q[4] != 37) return false;
                reply[1] = 7;
                p[1] = 37; p[2] = p[3] = 100;
                if (fault != Scale) { p[5] = 116; p[6] = 14; }
                break;
            case 0x2b: {
                // GK8440 v1.0.6 and v1.0.7, command 2B row pairs.
                constexpr unsigned char rows[6][21] = {
                    {41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0, 70, 71, 72, 0, 0, 0, 0},
                    {53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 0, 0, 0, 0},
                    {43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 0, 0, 0, 0},
                    {57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 0, 0, 0, 0, 0, 0, 0},
                    {225, 0, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 0, 82, 0, 0, 0, 0, 0},
                    {224, 227, 226, 0, 0, 0, 44, 0, 0, 0, 230, 1, 101, 228, 80, 81, 79, 0, 0, 0, 0},
                };
                if (q[5] > 4 || q[6] != q[5]+1) return false;
                reply[1] = 45;
                p[1] = q[5]; p[23] = q[6];
                std::copy_n(rows[q[5]], 21, p+2);
                std::copy_n(rows[q[6]], 21, p+24);
                if (fault == Factory) p[23] = 255;
                break;
            }
            case 0x23:
                if (q[4] || q[1] != 57) return false;
                reply[1] = 57;
                for (int i = 1; i < 57; i += 4) {
                    p[i] = q[i+4];
                    unsigned key = p[i] == 1 ? 0xf001 : p[i];
                    if (scenario == 1) key = 0;
                    if (scenario == 2) key = 4;
                    if (scenario == 3 && key == 26) key = 7;
                    p[i+2] = static_cast<unsigned char>(key);
                    p[i+3] = static_cast<unsigned char>(key >> 8);
                }
                break;
            case 0x12:
                if (q[4] != 2 || q[5] < 1 || q[5] > 2) return false;
                reply[1] = 128;
                p[1] = 2;
                if (q[5] == 1) ++frame;
                for (int j = 0; j < 63; ++j) {
                    const int i = j + 63*(q[5]-1);
                    const unsigned value = fault == Range && i == 44 ? 60000 :
                        frame == 2 && i == 44 ? 100 :
                        (frame == 2 || frame == 3) && i == 66 ? 1850 :
                        frame == 2 && (i == 111 || i == 116 || i == 121) ? 3700 : 0;
                    p[2+j*2] = static_cast<unsigned char>(value);
                    p[3+j*2] = static_cast<unsigned char>(value >> 8);
                }
                break;
            default: return false;
            }
            reply[3] = rm::ComputeChecksum(reply[1],reply[2],p);
            if (fault == Checksum && q[2] == 18) reply[3] ^= 1;
            next = 0;
            available = (reply[1]+67)/64;
            if (fault == Truncated && q[2] == 18 && q[5] == 2) --available;
            return true;
        }
    };
    const auto policy = ProbePolicyForSession(session);
    using Stage = rm::FailureStage;
    for (auto [fault, expected] : std::initializer_list<std::pair<Wire::Fault,Stage>>{
        {Wire::Board,Stage::UnexpectedFirmware}, {Wire::Scale,Stage::DecodePrecision},
        {Wire::Factory,Stage::ReadFirst}, {Wire::Truncated,Stage::ReadContinuation},
        {Wire::Checksum,Stage::ParseFrame}, {Wire::Cancelled,Stage::FlushInput},
        {Wire::Range,Stage::ImplausibleTravel}}) {
        Wire wire;
        wire.fault = fault;
        rm::Client client(wire);
        rm::CapabilityProof proof{};
        rm::Failure error{};
        if (client.Probe(&proof,&error,policy) || error.stage != expected ||
            (fault == Wire::Board && wire.writes != 1) || (fault == Wire::Cancelled && wire.writes))
            return 10 + fault;
    }
    if (!KeyboardLayout_InitOverlayTestPresets()) return 20;
    KeyboardLayout_SetAutomatic(true);
    BackendAnalogTelemetry telemetry{};
    telemetry.deviceCount = telemetry.nativeProtocolCount = telemetry.nativeIdentityDeviceCount = 1;
    auto& native = telemetry.nativeProtocols[0];
    native.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::AulaWin60He);
    native.connected = true;
    native.vendorId = 0x1ca4; native.productId = 0x0101;
    KeyboardLayout_UpdateAutomatic(true, telemetry);
    if (KeyboardLayout_IsAutomaticLocked()) return 21;
    for (unsigned scenario = 0; scenario < 4; ++scenario) {
        Wire wire;
        wire.scenario = scenario;
        rm::Client client(wire);
        rm::CapabilityProof proof{};
        rm::Failure error{};
        ProbeResult result{};
        if (!client.Probe(&proof,&error,policy) || wire.frame != 1 ||
            !BuildProbeResult(session,proof,&result)) return 30 + scenario;
        PublishProof(result);
        if (g_verifiedLayoutToken.load() != token) return 35;
        native.verifiedLayoutToken = token;
        KeyboardLayout_UpdateAutomatic(true, telemetry);
        if (!KeyboardLayout_IsAutomaticLocked() || KeyboardLayout_Count() != 87 ||
            wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()), L"Dark Project ALU87B Gamma ANSI"))
            return 36;
        using namespace halljoy::keyboard_support;
        if (NativeNotice(native.protocol,token,true,0x0101) != 0) return 37;
        const auto map = halljoy::sparkplayjoy_layout::Factory(proof.defaultKeyMap);
        if (!scenario) {
            for (const auto& row : map) for (auto key : row) if (key) {
                bool found = false;
                for (int i=0; i<87; ++i) found |= KeyboardLayout_Data()[i].hid == key;
                if (!found) return 38;
            }
        }
        if (scenario == 3 && proof.keyMap[2][2] != 7) return 39;
        rm::TravelMatrix matrix{};
        for (int frame = 2; frame <= 4; ++frame) {
            if (!client.ReadTravelMatrix(proof,&matrix,&error)) return 40;
            PublishMatrix(map,matrix,proof.precision.maximumTravelUm);
            if (g_depth[26].load() != (frame == 2 ? halljoy_depth_ratio(100,3700) : 0.0f) ||
                g_depth[7].load() != (frame < 4 ? .5f : 0.0f) ||
                g_depth[44].load() != (frame == 2 ? 1.0f : 0.0f) ||
                g_depth[79].load() != g_depth[44].load() || g_depth[0x409].load() != g_depth[44].load())
                return 41;
        }
#if defined(HALLJOY_RUST_MAPPING) && !defined(HALLJOY_AULA_AGGRESSIVE_TRACE)
        if (!scenario) {
            if (!client.DirectPoll(policy.expectedBoardId, proof.defaultKeyMap) ||
                client.DirectPoll(0, proof.defaultKeyMap)) return 43;
            wire.scenario = 3;
            rm::ActiveMapSnapshot updated{};
            for (int batch = 0; batch < 14; ++batch) {
                const auto before = wire.writes;
                const auto step = client.RefreshActiveMap(
                    proof.defaultKeyMap, policy.expectedBoardId, &updated, &error);
                if (wire.writes != before + 1) return 44;
                if (batch < 13) {
                    if (step != rm::Client::RefreshStep::Pending || updated.mappedKeys) return 45;
                } else if (step != rm::Client::RefreshStep::Ready || updated.keyMap[2][2] != 7) return 46;
                if (!client.ReadTravelMatrix(proof,&matrix,&error) || wire.writes != before + 3) return 47;
            }
        }
#endif
        matrix[2][2] = 3700;
        PublishMatrix(map,matrix,3700);
        ClearPublishedValues(true);
        if (g_verifiedLayoutToken.load() || g_owned[26].load() || g_depth[26].load()) return 42;
    }
    constexpr char receipt[] = "DARK_PROJECT_GAMMA_SELF_TEST=PASS scenarios=4 negatives=10 proof_to_subscribe=1 "
        "first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n";
    DWORD bytes = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), receipt, sizeof(receipt)-1, &bytes, nullptr);
    return 0;
}
