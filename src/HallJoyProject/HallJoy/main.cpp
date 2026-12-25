#define WIN32_LEAN_AND_MEAN
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include "ui_language.h"
#include <windows.h>
#include <shellapi.h>
#include "perf_trace.h"
#include "keyboard_canvas.h"
#include "display_pacer.h"
#include "keyboard_ui.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_ui_compositor.h"
#include "profiles_page.h"
#include "tab_transition.h"
#include "keyboard_layout.h"
#include "overlay_server.h"
extern "C" int halljoy_rust_ui_run_v1(uint32_t verifyOnly);
#endif
#include "support_log.h"
#include "irok_na87_diagnostic.h"
#include "aula_mini60_diagnostic.h"
#include "drunkdeer_nuphy_probe.h"
#include "redsquare_code_probe.h"
#include "aula_hero84he_backend.h"
#include "attackshark_pro_diagnostic.h"
#include "irok_na87_backend.h"
#include "rongyuan_snapshot_backend.h"
#include "rongyuan_stream_backend.h"
#include "mchose_mix87_backend.h"
#include "aula_f75_backend.h"
#include "aula_w669_backend.h"
#include "mchose_gt75_backend.h"
#include "native_analog_backend_registry.h"
#include "addressed_analog_backend.h"
#include "steelseries_apex_backend.h"
#include "backend.h"
#include "keyboard_tester_session_cases.h"
#include <algorithm>
#include <objidl.h>
#include <gdiplus.h>
#include <strsafe.h>
#include <string>
#include <cwchar>
#include <exception>

#include "vigem_output_process_host.h"
#include "vigem_output_self_host_test.h"
#include "embedded_analog_stack.h"
#include "instance_guard.h"
#include "tray_window.h"
#include "windows_startup.h"

#include "app.h"
#include "win_util.h"
#include "Resource.h"
#include "debug_log.h"
#include "stability_trace.h"
#include "analog_host_client.h"
#include "keychron_onboard_backend.h"
#include "hex80_backend.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "alumix104_protocol.h"
#include "aula_win60he_protocol.h"
#include "corsair_k70_tkl_protocol.h"
#include "corsair_vanguard_protocol.h"
#include "drunkdeer_rust_backend.h"
#include "halljoy_keychron_depth.h"
#include "hex80_protocol.h"
#include "irok_nd75_protocol.h"
#include "keychron_far_backend.h"
#include "keychron_onboard_compact.h"
#include "keychron_onboard_identity.h"
#include "keychron_onboard_sparse.h"
#include "logitech_rapid_protocol.h"
#include "mad68_dual_trial_protocol.h"
#include "mad68pr_protocol.h"
#include "madlions_rust_backend.h"
#include "melgeek_made68air_protocol.h"
#include "mg75_pro_protocol.h"
#include "neo65_protocol.h"
#include "nuphy_rust_backend.h"
#include "razer_rust_backend.h"
#include "sayo_o3c_protocol.h"
#include "tartarus_protocol.h"
#include "wooting_rust_backend.h"
#endif
#include "app_deps.h"
#include "provider_v2_controller_shadow.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "rust_mapping_runtime.h"
#if !defined(HALLJOY_DISABLE_MIDI)
#include "midi_output.h"
#include "midi_observation_engine.h"
#include "midi_performance.h"
#include "midi_settings_page.h"
#include "profile_ini.h"
#include "bindings.h"
#include "remap_icons.h"
#include "ui_language.h"
#endif
#endif
#include "provider_v2_qualification_report.h"

#pragma comment(lib, "gdiplus.lib")

static constexpr int kDebugLogSchemaVersion = 17;

#if defined(HALLJOY_RUST_MAPPING)
#if !defined(HALLJOY_DISABLE_MIDI)
static int TestMidiRust()
{
    using namespace halljoy::midi;
    Profile config;
    config.enabled=true;
    config.keys[4]=61;
    Engine engine;
    std::array<std::uint32_t,3> messages{};
    unsigned count=0;
    for (unsigned i=0; i<4; ++i) {
        constexpr int depths[]={0,100,200,0};
        engine.Tick(config,1000+i*5000,
            [&](std::uint16_t) { return Input{depths[i],true}; },
            [&](std::uint32_t message) { if (count<messages.size()) messages[count]=message; ++count; });
    }
    if (count!=3 || engine.Touch().speedMilli!=20000 ||
        messages!=std::array<std::uint32_t,3>{Message(0x90,60,36),Message(0xA0,60,25),Message(0x80,60,0)})
        return ERROR_INVALID_DATA;
    // Use a private test INI: exercise the same snapshot writer/loader as exports.
    wchar_t temporaryDirectory[MAX_PATH]{}, temporaryFile[MAX_PATH]{};
    const DWORD directoryLength=GetTempPathW(MAX_PATH, temporaryDirectory);
    if (!directoryLength || directoryLength >= MAX_PATH ||
        !GetTempFileNameW(temporaryDirectory, L"hjm", 0, temporaryFile)) return ERROR_OPEN_FAILED;
    const bool headerWritten=
        WritePrivateProfileStringW(L"HallJoyPersistence", L"SchemaVersion", L"1", temporaryFile) &&
        WritePrivateProfileStringW(L"HallJoyPersistence", L"Kind", L"ProfileSettings", temporaryFile);
    BindingsSnapshot saved, restored;
    auto piano=std::make_shared<Profile>(config);
    piano->paletteChannel=6;
    VirtualPianoPreset(*piano);
    const bool defaultsOk = piano->keys[44]==SustainBinding(6) && piano->keys[225]==kShiftBinding &&
        piano->keys[224]==kControlBinding;
    const auto previous = Get();
    Apply(*piano);
    const auto pedal = BindingAction_Midi(SustainBinding(6)-1);
    BindingActions_RemoveFromPad(0,pedal,44);
    BindingActions_ApplyForPad(0,pedal,58);
    const bool movable = !Binding(44) && Binding(58)==SustainBinding(6) &&
        RemapIcons_Get(RemapIcons_Count()+Binding(58)-1).action==pedal;
    *piano = *Get();
    Publish(previous);
    saved.midi=piano;
    const bool roundTrip=defaultsOk && movable && headerWritten && Profile_WriteBindingsSnapshot(temporaryFile,saved) &&
        Profile_PrepareIni(temporaryFile,restored) && SamePerformance(*saved.midi,*restored.midi) &&
        NoteForModifiers(*restored.midi,13,Control)==6*128+109 &&
        NoteForModifiers(*restored.midi,26,Shift)==6*128+57 &&
        NoteForModifiers(*restored.midi,21,Shift)==6*128+60 &&
        NoteForModifiers(*restored.midi,24,Shift)==6*128+65 &&
        !restored.midi->keys[44] && restored.midi->keys[58]==SustainBinding(6);
    BindingsSnapshot legacy;
    const bool migration=roundTrip &&
        WritePrivateProfileStringW(L"Midi", L"ControlBindings", nullptr, temporaryFile) &&
        WritePrivateProfileStringW(L"Midi", L"ShiftK21", std::to_wstring(kSilentLayer).c_str(), temporaryFile) &&
        WritePrivateProfileStringW(L"Midi", L"ShiftK24", std::to_wstring(kSilentLayer).c_str(), temporaryFile) &&
        Profile_PrepareIni(temporaryFile,legacy) &&
        legacy.midi->keys[44]==SustainBinding(6) && legacy.midi->keys[225]==kShiftBinding &&
        legacy.midi->keys[224]==kControlBinding && !legacy.midi->keys[58] &&
        NoteForModifiers(*legacy.midi,26,Shift)==6*128+57 &&
        NoteForModifiers(*legacy.midi,21,Shift)==6*128+60 &&
        NoteForModifiers(*legacy.midi,24,Shift)==6*128+65;
    DeleteFileW(temporaryFile);
    if (!migration) return ERROR_INVALID_DATA;

    ControlState controls;
    const auto on = controls.Apply(44, SustainBinding(6), true, 1);
    controls.Apply(225, kShiftBinding, true, 2);
    const auto layered = controls.Apply(224, kControlBinding, true, 3);
    const auto pedalChannels = controls.Release(4);
    OutputLedger ledger;
    CleanupMessages cleanup{};
    if (on.message != SustainMessage(6, true) || layered.modifiers != (Shift | Control) ||
        pedalChannels != (1u << 6) || !ledger.Prepare(on.message) ||
        ledger.Clear(cleanup) != 1 || cleanup[0] != SustainMessage(6, false))
        return ERROR_INVALID_DATA;

    ObservationEngine observed;
    config.depthPressure=true;
    using halljoy::observation::Kind;
    halljoy::observation::Event first{};
    first.source=1;first.connection=1;first.physical=1;first.hid=4;
    first.kind=Kind::Baseline;
    auto second=first;second.source=2;
    unsigned edges=0;
    std::uint32_t lastEdge=0;
    auto send=[&](std::uint32_t value) {++edges;lastEdge=value;};
    observed.BeginFrame(config);
    observed.Route(first,config,send);
    observed.Route(second,config,send);
    observed.EndFrame(config,send);
    observed.BeginFrame(config);
    observed.Route(first,config,send);
    observed.Route(second,config,send);
    first.kind=second.kind=Kind::Sample;
    first.timeUs=second.timeUs=1000;
    first.milli=850;second.milli=700;
    observed.Replay(first,config,send);
    observed.Replay(second,config,send);
    first.kind=Kind::Disconnect;
    observed.Replay(first,config,send);
    const bool sustained=edges==3 && observed.Notes()[60].velocity!=0 &&
        lastEdge==Message(0xa0,60,89);
    second.kind=Kind::Disconnect;
    observed.Replay(second,config,send);
    observed.EndFrame(config,send);
    if (!sustained || edges!=4 || lastEdge!=Message(0x80,60,0)) return ERROR_INVALID_DATA;

    using namespace halljoy::ui_language;
    const auto englishStatus = MidiOutput_Status();
    bool localized = true;
    for (unsigned i=1; i<halljoy::ui_language::count; ++i) {
        Set(static_cast<Language>(i));
        localized &= MidiOutput_Status()!=englishStatus &&
            std::wstring_view(UiText(L"MIDI settings"))!=L"MIDI settings" &&
            !std::wstring_view(UiText(L"Chromatic piano")).empty() &&
            !std::wstring_view(UiText(L"Virtual Piano (88 notes)")).empty() &&
            UiCompose(L"{0} (unavailable)", {L"Device-123"}).find(L"Device-123")!=std::wstring::npos;
    }
    Set(Language::English);
    if (!localized) return ERROR_INVALID_DATA;
    return MidiSettingsPage_TestLayout() ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
}
#endif
static int TestSayoRust()
{
    using namespace halljoy::sayo::o3c;
    constexpr std::array<std::uint8_t, 8> expectedRequest{0x22, 0x13, 0x36, 0x15, 4, 0, 0x10, 2};
    const auto request = Read(0x10, 2);
    if (!std::equal(expectedRequest.begin(), expectedRequest.end(), request.begin())) return 1;

    Frame frame{};
    // Two independently held switches, followed by release of the first.
    constexpr std::array<std::uint8_t, 14> held{0x22, 0x12, 0xa1, 0x1c, 10, 0, 0x15, 1, 0xd0, 7, 0x90, 1, 0, 0};
    auto packet = held;
    auto updateChecksum = [](auto& bytes) {
        std::uint16_t sum = 0;
        for (std::size_t offset = 0; offset < bytes.size(); offset += 2)
            if (offset != 2) sum = static_cast<std::uint16_t>(sum + U16(bytes.data() + offset));
        bytes[2] = static_cast<std::uint8_t>(sum);
        bytes[3] = static_cast<std::uint8_t>(sum >> 8);
    };
    std::array<std::uint16_t, 3> raw{};
    if (!Parse(packet.data(), packet.size(), frame) || !Depth(frame, raw)) return 2;
    if (Normalize(raw[0]) != 500 || Normalize(raw[1]) != 100 || Normalize(raw[2]) != 0) return 3;
    packet[8] = packet[9] = 0;
    updateChecksum(packet);
    if (!Parse(packet.data(), packet.size(), frame) || !Depth(frame, raw)) return 4;
    if (Normalize(raw[0]) != 0 || Normalize(raw[1]) != 100) return 5;
    packet[2] ^= 1;
    return Parse(packet.data(), packet.size(), frame) ? 6 : 0;
}

static int TestRustMatrixFrames()
{
    namespace win = aula_win60he;
    std::array<std::uint8_t, 132> frame{0x5c, 128, 0x92, 0xa3, 0, 2, 0xd0, 7};
    frame[130] = 0xff;
    win::FrameView reply{};
    win::TravelHalf half{};
    if (!win::ParseResponseFrame(frame.data(), frame.size(), win::kCommandMatrix6x21, &reply) ||
        !win::DecodeTravelHalf(reply, &half)) return 1;
    if (win::NormalizeTravelToMilli(half[0][0], 4000) != 500 || half[2][20] != 255) return 2;
    frame[6] = frame[7] = 0;
    if (!win::DecodeTravelHalf(reply, &half) || half[0][0] != 0 || half[2][20] != 255) return 3;
    if (win::ParseResponseFrame(frame.data(), frame.size() - 1, win::kCommandMatrix6x21, &reply)) return 4;

    irok_nd75::Report irok{1, 0x21, 0, 0, 0, 3, 1, 5, 21, 20, 0xff};
    irok_nd75::LiveEvent event{};
    if (!irok_nd75::DecodeLiveEvent(irok.data(), irok.size(), &event) ||
        event.row != 5 || event.column != 21 || irok_nd75::ToMilli(event.travel) != 500) return 5;
    irok[8] = 22;
    if (irok_nd75::DecodeLiveEvent(irok.data(), irok.size(), &event)) return 6;

    std::array<std::uint8_t, 22> tartarus{6, 128};
    tartarus[20] = 255;
    tartarus[21] = 0xff;
    halljoy::tartarus::Values samples{};
    if (!halljoy::tartarus::Parse(tartarus.data(), tartarus.size(), samples) ||
        samples[0] != 502 || samples[1] != 0 || samples[19] != 1000) return 7;
    tartarus[0] = 5;
    if (halljoy::tartarus::Parse(tartarus.data(), tartarus.size(), samples) || samples[0] != 502) return 8;
    return 0;
}

static int TestRustTravelReports()
{
    const std::array<std::uint8_t, 19> hex{0, 2, 0x96, 0x1c, 0, 0, 0, 12, 2, 1, 0, 0x06, 0x79, 3, 2, 0, 0, 0, 4};
    std::array<hex80::TravelEntry, hex80::kChunkSize> samples{};
    std::size_t count = 0;
    if (!hex80::DecodeTravelChunk(hex.data(), hex.size(), 12, 2, 3300, samples, count) ||
        count != 2 || samples[0].milli != 501 || samples[1].milli != 0) return 1;
    if (hex80::DecodeTravelChunk(hex.data(), hex.size() - 1, 12, 2, 3300, samples, count) || count) return 2;

    namespace neo = halljoy::neo65;
    neo::Report neoReport{0, 0xd0, 0xaa, 77, 3, 1, 0x0f, 0xcd, 0, 0, 0, 200, 1, 0x2c};
    neo::Ranges ranges{};
    if (!neo::ParseRanges(neoReport, 77, 3, 9, ranges) ||
        neo::Normalize(1950, ranges[77]) != 500 || ranges[78].high != 0) return 3;
    neoReport = {0, 0xd0, 0xa6, 79, 1, 7, 0xd0};
    neo::Matrix depth{};
    if (!neo::ParseDepth(neoReport, 79, 1, depth) || depth[79] != 2000) return 4;
    neoReport[5] = 0xff;
    if (neo::ParseDepth(neoReport, 79, 1, depth) || depth[79] != 2000) return 5;

    namespace logi = halljoy::logitech_rapid;
    std::array<std::uint8_t, 20> v2{0x11, 0xff, 5, 0, 0, 7, 0, 100, 8, 0, 200,
                                    0xff, 0, 0, 0xff, 0, 0, 0xff, 0, 0};
    logi::V2FrameAssembler assembler;
    using Result = logi::V2FrameAssembler::Result;
    if (assembler.Feed(5, 400, v2.data(), v2.size()) != Result::Frame || assembler.frame().count != 2)
        return 6;
    logi::V2KeyState state;
    auto ignoreChange = [](auto, auto) {};
    state.Apply(assembler.frame(), ignoreChange);
    v2[5] = v2[8] = 0xff;
    v2[7] = v2[10] = 0;
    for (unsigned retry = 0; retry < 2; ++retry) {
        if (assembler.Feed(5, 400, v2.data(), v2.size()) != Result::Frame || assembler.frame().count != 0)
            return 7;
        state.Apply(assembler.frame(), ignoreChange);
    }
    return state.depth[7] || state.depth[8] ? 8 : 0;
}

static int TestRustStreamReports()
{
    namespace mg = halljoy::mg75pro;
    mg::Frame mgReport{};
    mgReport.received = mgReport.size = 132;
    mgReport.bytes[2] = 0x92;
    mgReport.bytes[5] = 2;
    mgReport.bytes[6] = 0xd0;
    mgReport.bytes[7] = 7;
    mg::Values depths{};
    if (!mg::ParseTravel(mgReport, depths) || depths[0] != 2000 || depths[1] != 0) return 1;
    mgReport.bytes[7] = 0xff;
    if (mg::ParseTravel(mgReport, depths) || depths[0] != 2000) return 2;

    std::array<std::uint8_t, 20> mad{0xa0, 0x10, 0, 0x14, 3, 0x20};
    mad68pr::KeySample sample{};
    if (!mad68pr::DecodeKeySample(mad.data(), mad.size(), sample) ||
        sample.hid != 0x14 || sample.milli != 500) return 3;
    mad[4] = mad[5] = 0;
    if (!mad68pr::DecodeKeySample(mad.data(), mad.size(), sample) || sample.milli != 0) return 4;
    halljoy::mad68_dual_trial::Decoder decoder;
    const std::uint8_t partial[]{7, 4, 0x40};
    std::uint8_t key = 0;
    std::uint16_t raw = 1;
    if (decoder.Push(partial, 3, 10, key, raw) || !decoder.Push(partial, 3, 11, key, raw) ||
        key != 4 || raw != 0) return 5;

    namespace mel = halljoy::melgeek_made68air;
    std::array<std::uint8_t, 16> packet{8, 9, 8, 0, 0, 0, 0, 0, 5, 23, 10, 0, 6, 0, 20, 0};
    const auto crc = mel::Crc16(packet.data() + 8, 8);
    packet[6] = static_cast<std::uint8_t>(crc);
    packet[7] = static_cast<std::uint8_t>(crc >> 8);
    mel::KeyReading readings[mel::kMaxEntries]{};
    if (mel::DecodeStreamFrame(packet.data(), packet.size(), readings) != 2 ||
        readings[0].position != 23 || readings[1].position != 0) return 6;
    packet[6] ^= 1;
    if (mel::DecodeStreamFrame(packet.data(), packet.size(), readings) != -1) return 7;
    if (!halljoy::alumix104::SelfTest()) return 8;

    namespace k70 = halljoy::corsair_k70;
    k70::Frame snapshot{};
    snapshot[k70::kDataOffset] = 1;
    snapshot[k70::kDataOffset + 1] = 8;
    k70::Samples words{};
    const auto& layout = k70::kLayouts[0];
    if (!k70::ReadWords(snapshot, layout, words) || words[0] != 2049) return 9;
    auto invalid = snapshot;
    invalid.back() = 1;
    if (k70::ReadWords(invalid, layout, words)) return 10;

    namespace vanguard = halljoy::corsair_vanguard;
    const vanguard::Calibration calibration{2500, 500, 20, 0};
    if (vanguard::Normalize(2500, calibration) != 0 || !vanguard::Normalize(1800, calibration)) return 11;
    return 0;
}

static int TestRustKeychronOnboardFrames()
{
    constexpr std::uint32_t session = 7;
    std::array<std::uint16_t, HJK4_SLOTS> values{};
    std::array<std::uint8_t, HJK4_COMPACT_BYTES> compact{};
    std::array<std::uint8_t, HJK4_SLOTS> travel{};
    travel[0] = 120;
    travel.back() = 240;
    hjk4_compact_encode(compact.data(), session, 10, 100, HJK4_CALIBRATED, travel.data());
    std::uint32_t sequence = 0, missing = 0;
    std::uint8_t haveSequence = 0;
    const auto decode = [&](const auto& frame) {
        return halljoy_k4_onboard_frame_v1(frame.data(), frame.size(), session,
            &sequence, &missing, &haveSequence, values.data()) != 0;
    };
    if (!decode(compact) || !haveSequence || sequence != 10 ||
        values[0] != 32767 || values.back() != 65535) return 1;
    if (decode(compact)) return 2;

    std::array<std::uint8_t, HJK4_FRAME_BYTES> dense{};
    std::array<std::uint16_t, HJK4_SLOTS> independent{};
    independent.back() = 6000;
    if (!hjk4_encode(dense.data(), dense.size(), HJK4_DEPTH_FRAME, session, 12, 0,
            100, HJK4_CALIBRATED, independent.data()) ||
        !decode(dense) || missing != 1 || sequence != 12 || values != independent) return 3;
    dense[25] ^= 1;
    if (decode(dense) || values != independent || sequence != 12) return 4;

    HallJoyK4SparseV1 sparse{};
    std::array<std::uint8_t, HALLJOY_K4_DEPTH_PACKET_BYTES> packet{};
    independent[1] = 1234;
    unsigned cursor = 0;
    hjk4_sparse_encode(packet.data(), independent.data(), &cursor, 0, session, 33, 1);
    if (halljoy_k4_sparse_append_v1(&sparse, packet.data()) != 1 ||
        sparse.session != session || sparse.sequence != 33 || sparse.depth[1] != 1234 ||
        sparse.depth[0] != 0 || sparse.depth[HJK4_SLOTS - 1] != 6000) return 5;
    return halljoy_k4_sparse_append_v1(&sparse, packet.data()) < 0 ? 0 : 6;
}

static int TestRustK4DepthSession()
{
    using Packet = std::array<std::uint8_t, HALLJOY_K4_DEPTH_PACKET_BYTES>;
    using Travel = std::array<std::uint16_t, HALLJOY_K4_DEPTH_SLOTS>;
    enum class Action { Flush, Status, Snapshot, Next };
    struct Step {
        Action action;
        Packet packet{};
        unsigned elapsed = 0;
        bool cancel = false;
    };
    struct Replay {
        std::span<const Step> script;
        std::size_t next = 0;
        std::uint64_t clock = 0;
        bool cancelled = false;
        bool unexpected = false;

        std::uint32_t Run(Action action, std::uint8_t* output = nullptr) {
            if (next >= script.size() || script[next].action != action) {
                unexpected = true;
                return 0;
            }
            const auto& step = script[next++];
            clock += step.elapsed;
            cancelled = step.cancel;
            if (output) std::copy(step.packet.begin(), step.packet.end(), output);
            return 1;
        }

        HallJoyK4DepthPortV1 Port() {
            return {this,
                +[](void* context) { return static_cast<Replay*>(context)->clock; },
                +[](void* context) -> std::uint32_t { return static_cast<Replay*>(context)->cancelled; },
                +[](void* context) { return static_cast<Replay*>(context)->Run(Action::Flush); },
                +[](void* context, const std::uint8_t* command, std::uint8_t* reply) -> std::uint32_t {
                    auto& replay = *static_cast<Replay*>(context);
                    if (command[0] != 0xa9 || (command[1] != 0x70 && command[1] != 0x7e) ||
                        std::any_of(command + 2, command + HALLJOY_K4_DEPTH_PACKET_BYTES,
                            [](std::uint8_t byte) { return byte != 0; })) {
                        replay.unexpected = true;
                        return 0;
                    }
                    return replay.Run(command[1] == 0x70 ? Action::Status : Action::Snapshot, reply);
                },
                +[](void* context, std::uint8_t* reply) { return static_cast<Replay*>(context)->Run(Action::Next, reply); }};
        }
    };

    // Reconstruct reports with the same encoder as HJO1. Two pages carry
    // independent held keys, and a later snapshot omits the released key.
    Packet status{0xa9, 0x70};
    std::copy_n("HJO1", 4, status.begin() + 8);
    Travel raw{};
    std::fill_n(raw.begin(), 4, std::uint16_t{1000});
    raw[40] = 32768;
    raw[58] = 65535;
    Packet first{}, last{}, released{}, idle{};
    unsigned cursor = 0;
    hjk4_sparse_encode(first.data(), raw.data(), &cursor, 0, 7, 11, 1);
    hjk4_sparse_encode(last.data(), raw.data(), &cursor, 1, 7, 11, 1);
    raw.fill(0);
    raw[58] = 65535;
    cursor = 0;
    hjk4_sparse_encode(released.data(), raw.data(), &cursor, 0, 7, 12, 1);
    raw.fill(0);
    cursor = 0;
    hjk4_sparse_encode(idle.data(), raw.data(), &cursor, 0, 7, 13, 1);

    const Step script[] = {{Action::Flush}, {Action::Status, status},
        {Action::Flush}, {Action::Snapshot, first}, {Action::Next, last, 200},
        {Action::Flush}, {Action::Snapshot, released}, {Action::Flush}, {Action::Snapshot, idle}};
    Replay replay{script};
    auto port = replay.Port();
    HallJoyK4DepthSessionV1 session{};
    Travel depth{};
    if (halljoy_k4_session_read_v1(&session, &port, depth.data()) != HALLJOY_K4_DEPTH_UNVERIFIED ||
        replay.next || halljoy_k4_session_prove_v1(&session, &port) != HALLJOY_K4_DEPTH_OK) return 1;
    if (halljoy_k4_session_read_v1(&session, &port, depth.data()) != HALLJOY_K4_DEPTH_OK ||
        depth[40] != 500 || depth[58] != 1000) return 2;
    if (halljoy_k4_session_read_v1(&session, &port, depth.data()) != HALLJOY_K4_DEPTH_OK ||
        depth[40] || depth[58] != 1000) return 3;
    if (halljoy_k4_session_read_v1(&session, &port, depth.data()) != HALLJOY_K4_DEPTH_OK ||
        depth != Travel{} || replay.unexpected || replay.next != std::size(script)) return 4;

    auto torn = last;
    torn[8] ^= 1;
    hjk4_put16(torn.data() + 30, hjk4_sparse_crc(torn.data()));
    const Step badLast[] = {{Action::Next, torn}, {Action::Next, last, 201}, {Action::Next, last, 0, true}};
    const std::uint32_t failures[] = {HALLJOY_K4_DEPTH_INVALID_FRAME, HALLJOY_K4_DEPTH_FRAME_DEADLINE,
        HALLJOY_K4_DEPTH_CANCELLED};
    for (unsigned i = 0; i < std::size(badLast); ++i) {
        const Step invalid[] = {{Action::Flush}, {Action::Status, status},
            {Action::Flush}, {Action::Snapshot, first}, badLast[i]};
        Replay retry{invalid};
        auto retryPort = retry.Port();
        HallJoyK4DepthSessionV1 retrySession{};
        depth.fill(123);
        const auto previous = depth;
        if (halljoy_k4_session_prove_v1(&retrySession, &retryPort) ||
            halljoy_k4_session_read_v1(&retrySession, &retryPort, depth.data()) != failures[i] ||
            depth != previous ||
            halljoy_k4_session_read_v1(&retrySession, &retryPort, depth.data()) != HALLJOY_K4_DEPTH_UNVERIFIED ||
            retry.unexpected || retry.next != std::size(invalid)) return 5 + i;
    }

    auto onboard = status;
    onboard[16] = 1;
    const Step activePad[] = {{Action::Flush}, {Action::Status, onboard}};
    Replay rejected{activePad};
    auto rejectedPort = rejected.Port();
    HallJoyK4DepthSessionV1 rejectedSession{};
    if (halljoy_k4_session_prove_v1(&rejectedSession, &rejectedPort) != HALLJOY_K4_DEPTH_STATUS ||
        halljoy_k4_session_read_v1(&rejectedSession, &rejectedPort, depth.data()) != HALLJOY_K4_DEPTH_UNVERIFIED ||
        rejected.unexpected || rejected.next != std::size(activePad)) return 8;

    if (!KeyboardLayout_InitOverlayTestPresets()) return 9;
    KeyboardLayout_SetAutomatic(true);
    BackendAnalogTelemetry t{};
    t.deviceCount = t.nativeProtocolCount = t.nativeIdentityDeviceCount = 1;
    t.nativeProtocols[0].connected = true;
    t.nativeProtocols[0].verifiedLayoutToken = halljoy::k4_onboard::kLayoutToken;
    KeyboardLayout_UpdateAutomatic(true, t);
    if (!KeyboardLayout_IsAutomaticLocked() || KeyboardLayout_Count() != 100 ||
        wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()),
            halljoy::k4_onboard::kPreset)) return 10;

    constexpr char result[] = "K4_DEPTH_SESSION_SELF_TEST=PASS proof=1 coherent_pages=1 independent_release=1 "
        "idle=1 invalid_frame=1 deadline=1 cancel=1 automatic_layout=1 hardware_opened=0\n";
    DWORD bytes = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), result, sizeof(result) - 1, &bytes, nullptr);
    return 0;
}
#endif

static void InitDpiAwareness()
{
    HMODULE u32 = GetModuleHandleW(L"user32.dll");
    if (!u32)
        return;

    using SetCtxFn = BOOL(WINAPI*)(DPI_AWARENESS_CONTEXT);
    auto setCtx = (SetCtxFn)GetProcAddress(u32, "SetProcessDpiAwarenessContext");
    if (setCtx)
    {
        // system-aware: scales correctly at startup, without needing WM_DPICHANGED relayout
        setCtx(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        return;
    }

    // fallback (older Windows)
    using SetAwareFn = BOOL(WINAPI*)();
    auto setAware = (SetAwareFn)GetProcAddress(u32, "SetProcessDPIAware");
    if (setAware) setAware();
}

static bool ShutdownDebugLogSafely()
{
    if (!SupportLog_Stop()) {
        TerminateProcess(GetCurrentProcess(), 3);
        return false;
    }
    const auto logStop = DebugLog_Shutdown();
    if (logStop.RestartSafe())
        return true;

    constexpr int logPoisonedExitCode = 3;
    StabilityTrace_WriteCritical(L"ERROR", L"main", L"process_exit.log_poisoned",
        L"state=%u generation=%llu error=%u native_error=%lu exit_code=%d crt_cleanup_skipped=1",
        static_cast<unsigned>(logStop.state),
        static_cast<unsigned long long>(logStop.generation.Value()),
        static_cast<unsigned>(logStop.error.code),
        static_cast<unsigned long>(logStop.error.native_error),
        logPoisonedExitCode);
    StabilityTrace_Shutdown(logPoisonedExitCode);
    TerminateProcess(GetCurrentProcess(), logPoisonedExitCode);
    return false;
}

int WINAPI wWinMain(
    _In_ HINSTANCE hInst,
    _In_opt_ HINSTANCE,
    _In_ PWSTR,
    _In_ int nCmdShow)
{
    halljoy::perf::ConfigureFromCommandLine(GetCommandLineW());
    halljoy::perf::Mark("main.entry");
    // The output service and its exact-image test must branch before every
    // installer, logger, UI, GDI+, analogue-provider and backend action.
    int vigemOutputHostExit = 0;
    if (VigemOutputHost_TryRunCommand(vigemOutputHostExit))
        return vigemOutputHostExit;

    int vigemOutputSelfTestExit = 0;
    if (VigemOutputSelfHostTest_TryRunCommand(vigemOutputSelfTestExit))
        return vigemOutputSelfTestExit;

    int embeddedVigemVerificationExit = 0;
    if (AppDeps_TryRunEmbeddedInstallerVerificationCommand(
            hInst, embeddedVigemVerificationExit))
        return embeddedVigemVerificationExit;

    int embeddedInstallerExit = 0;
    if (EmbeddedAnalogStack_TryRunInstallerCommand(hInst, embeddedInstallerExit))
        return embeddedInstallerExit;

    // The crash-isolated analog host uses the same executable. It must branch
    // before the main diagnostic logger/watchdog and before any UI startup.
    int analogHostExit = 0;
    if (AnalogHost_TryRunCommand(analogHostExit))
        return analogHostExit;

    // The diagnostic watchdog uses the same executable but must not initialise
    // the app or overwrite HallJoyDiagnostic.log.
    if (DebugLog_TryRunExitWatchdogCommand())
        return 0;

#if defined(HALLJOY_RUST_MAPPING)
    // Includes early returns from headless UI checks and normal/relaunch exits.
    // DLL_PROCESS_DETACH is too late for Rust TLS to release GDI objects.
    struct UiThreadCleanup final {
        ~UiThreadCleanup() noexcept { halljoy_ui_compositor_release_thread_v1(); }
    } uiThreadCleanup;
#endif
    int supportArgc=0;
    auto supportArgv=CommandLineToArgvW(GetCommandLineW(), &supportArgc);
    const bool supportTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1], L"--halljoy-support-self-test")==0;
    const bool k4CatalogTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-require-k4-onboard")==0;
    const bool midiRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-midi-rust") == 0;
    const bool requireNoUap = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-require-no-uap") == 0;
    const bool fullCatalogTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-require-full-catalog")==0;
    const bool hatorTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-hator-ultima-self-test")==0;
    const bool gtTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-ace68gt-self-test")==0;
    const bool ace68IIItest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-ace68iii-self-test")==0;
    const bool ace60Test=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-ace60-self-test")==0;
    const bool nano68Test=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-madlions-nano68-self-test")==0;
    const bool m30Test=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-furycube-m30he-self-test")==0;
    const bool su75Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-spark-su75-self-test")==0;
    const bool keydousRfTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-keydous-rf-trace-self-test")==0;
    const bool he108RfTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-he108-rf-self-test")==0;
    const bool fun60MaxRfTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-fun60-max-rf-self-test")==0;
    const bool gamaKayTk75RfTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-gamakay-tk75-tmr-rf-self-test")==0;
    const bool jedelTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-jedel-kl166-self-test")==0;
    const bool womierTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-womier-m68-self-test")==0;
    const bool akko5075Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-akko-5075-v5-self-test")==0;
    const bool akko5075V3Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-akko-5075-v3-self-test")==0;
    const bool fun60UltraHeTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-fun60-ultra-he-self-test")==0;
    const bool m1V5TmrTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-m1-v5-tmr-self-test")==0;
    const bool atkRs6V2Test = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-atk-rs6-v2-self-test") == 0;
    const bool roninTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-ronin-hs65-self-test")==0;
    const bool gamakayTk75TmrTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-gamakay-tk75-tmr-self-test")==0;
    const bool urxCore75Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-urx-core75he-self-test")==0;
    const bool fun60MaxTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-fun60-max-self-test")==0;
    const bool hator65WiredTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-hator65-wired-self-test")==0;
    const bool fun87HeTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-fun87-he-self-test")==0;
    const bool tac75Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-akko-tac75-self-test")==0;
    const bool apexMiniTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-apex-mini-usb-self-test")==0;
    const bool apexMiniRadioTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-apex-mini-radio-self-test")==0;
    const bool apexGen3Test=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-apex-gen3-usb-self-test")==0;
    const bool windowsStartup = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], halljoy::windows_startup::Argument) == 0;
#if defined(HALLJOY_RUST_MAPPING)
    const bool rustMappingTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-rust-mapping-self-test") == 0;
    const bool keychronFarTest = supportArgv && supportArgc == 2 &&
        (wcscmp(supportArgv[1], L"--halljoy-test-keychron-far") == 0 ||
         wcscmp(supportArgv[1], L"--halljoy-keychron-stock-self-test") == 0);
    const bool wootingRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-wooting-rust") == 0;
    const bool drunkDeerRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-drunkdeer-rust") == 0;
    const bool razerRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-razer-rust") == 0;
    const bool nuphyRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-nuphy-rust") == 0;
    const bool openAir75Test = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-open-air75-self-test") == 0;
    const bool madlionsRustTest = supportArgv && supportArgc == 2 &&
        (wcscmp(supportArgv[1], L"--halljoy-test-madlions-rust") == 0 ||
         wcscmp(supportArgv[1], L"--halljoy-mad68he-lightless-self-test") == 0);
    const bool sayoRustTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-sayo-rust") == 0;
    const bool rustMatrixFramesTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-matrix-frames") == 0;
    const bool rustTravelReportsTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-travel-reports") == 0;
    const bool rustStreamReportsTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-stream-reports") == 0;
    const bool keychronOnboardFramesTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-keychron-onboard-frames") == 0;
    const bool keychronDepthSessionTest = supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-k4-depth-session-self-test") == 0;
#endif
#if defined(HALLJOY_RUST_MAPPING)
    extern bool CustomPageSurface_TestRetainedCache();
    extern bool KeyboardPageMain_TestRustResize();
    if (supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-resize") == 0) {
        LocalFree(supportArgv);
        return KeyboardPageMain_TestRustResize() ? ERROR_SUCCESS : ERROR_INVALID_DATA;
    }
    if (supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-page-cache") == 0) {
        LocalFree(supportArgv);
        return CustomPageSurface_TestRetainedCache() ? ERROR_SUCCESS : ERROR_INVALID_DATA;
    }
    if (supportArgv && supportArgc == 2 &&
        wcscmp(supportArgv[1], L"--halljoy-test-rust-ui") == 0) {
        LocalFree(supportArgv);
        extern bool KeyboardPageMain_TestRustTabStrip();
        extern bool CustomPageSurface_TestRustScroll();
        extern bool CustomPage_TestRustControls();
        extern bool PremiumCombo_TestRustPopup();
        extern bool PremiumCombo_TestRustFace();
        extern bool KeyboardSubpages_TestConfigComboFace();
        extern bool KeySettingsPanel_TestRustGraph();
        extern bool OverlayCustom_TestRustPalette();
        extern bool KeyboardRender_TestLivePreviewResize();
        extern bool RemapPanel_TestRustLayout();
        extern bool SettingsIni_TestAutosave();
        extern bool RemapIcons_TestRustPaint();
        extern bool OverlayCustom_TestViewportCache();
        extern bool App_TestRawMouseSubscription();
        extern bool KeyboardSubpages_TestMouseCurveEdit();
        extern bool Backend_TestMouseWheelBindings();
        if (!SettingsIni_TestAutosave() || !App_TestRawMouseSubscription() || !Backend_TestMouseWheelBindings() || !KeyboardSubpages_TestMouseCurveEdit() || !halljoy::display_pacer::TestFrameTimers() || !halljoy_ui_compositor_verify_v1() || !ProfileSelector_TestReflow() ||
            !KeyboardPageMain_TestRustTabStrip() || !halljoy::tab_transition::TestRustAnimation() ||
            !CustomPageSurface_TestRustScroll() || !CustomPageSurface_TestRetainedCache() || !CustomPage_TestRustControls() ||
            !PremiumCombo_TestRustPopup() || !PremiumCombo_TestRustFace() || !KeyboardSubpages_TestConfigComboFace() ||
            !KeySettingsPanel_TestRustGraph() || !KeyboardPageMain_TestRustResize() || !OverlayCustom_TestRustPalette() ||
            !halljoy::keyboard_canvas::TestFramePacer() ||
            !KeyboardRender_TestLivePreviewResize() || !RemapPanel_TestRustLayout() || !RemapIcons_TestRustPaint() ||
            !OverlayCustom_TestViewportCache())
            return ERROR_INVALID_DATA;
        return halljoy_rust_ui_run_v1(1u);
    }
#if defined(HALLJOY_RUST_UI_DEFAULT)
    const bool legacyUi = supportArgv && supportArgc > 1 &&
        std::any_of(supportArgv + 1, supportArgv + supportArgc,
            [](const wchar_t* arg) { return wcscmp(arg, L"--legacy-ui") == 0; });
    halljoy_ui_compositor_set_enabled_v1(legacyUi ? 0u : 1u);
    halljoy::display_pacer::EnableFrameTimers(!legacyUi);
    halljoy::tab_transition::EnableRustAnimation(!legacyUi);
    extern void CustomPageSurface_EnableRustScroll(bool enabled);
    CustomPageSurface_EnableRustScroll(!legacyUi);
    extern void CustomPageSurface_EnableRustCache(bool enabled);
    CustomPageSurface_EnableRustCache(!legacyUi);
    extern void KeyboardPageMain_EnableRustLayout(bool enabled);
    KeyboardPageMain_EnableRustLayout(!legacyUi);
    extern void KeyboardRender_EnableRustPaint(bool enabled);
    KeyboardRender_EnableRustPaint(!legacyUi);
    extern void RemapIcons_EnableRustPaint(bool enabled);
    RemapIcons_EnableRustPaint(!legacyUi);
    extern void RemapPanel_EnableRustHeader(bool enabled);
    RemapPanel_EnableRustHeader(!legacyUi);
    extern void CustomPage_EnableRustControls(bool enable);
    CustomPage_EnableRustControls(!legacyUi);
    extern void KeySettingsPanel_EnableRustGraph(bool enabled);
    KeySettingsPanel_EnableRustGraph(!legacyUi);
    extern void PremiumCombo_EnableRustPopup(bool enabled);
    PremiumCombo_EnableRustPopup(!legacyUi);
    const auto perfOption = [&](const wchar_t* name) {
        return halljoy::perf::Enabled() && supportArgv && supportArgc > 1 &&
            std::any_of(supportArgv + 1, supportArgv + supportArgc,
                [name](const wchar_t* arg) { return wcscmp(arg, name) == 0; });
    };
    halljoy::keyboard_canvas::EnableRustPacing(!legacyUi && !perfOption(L"--halljoy-perf-legacy-canvas-pacer"));
    extern void OverlayCustom_EnableRustPalette(bool enabled);
    OverlayCustom_EnableRustPalette(!legacyUi && !perfOption(L"--halljoy-perf-legacy-overlay-palette"));
    extern void OverlayCustom_EnableViewportCache(bool enabled);
    OverlayCustom_EnableViewportCache(!legacyUi && !perfOption(L"--halljoy-perf-full-overlay-cache"));
    extern void App_EnableResizeVisibilityDeduplication(bool enabled);
    App_EnableResizeVisibilityDeduplication(!legacyUi && !perfOption(L"--halljoy-perf-legacy-resize-visibility"));
#endif
    if (supportArgv && supportArgc == 3 && wcscmp(supportArgv[1], L"--halljoy-test-rust-overlay-server") == 0) {
        wchar_t* end = nullptr;
        const auto port = wcstoul(supportArgv[2], &end, 10);
        const bool valid = end != supportArgv[2] && !*end && port && port <= UINT16_MAX;
        LocalFree(supportArgv);
        const auto control = GetStdHandle(STD_INPUT_HANDLE);
        if (!valid || GetFileType(control) != FILE_TYPE_PIPE) return ERROR_INVALID_PARAMETER;
        if (!KeyboardLayout_InitOverlayTestPresets()) return ERROR_INVALID_DATA;
        if (!OverlayServer_Start(static_cast<uint16_t>(port))) return ERROR_OPEN_FAILED;
        char received{};
        DWORD bytes = 0;
        ReadFile(control, &received, 1, &bytes, nullptr);
        return OverlayServer_Stop().RestartSafe() ? ERROR_SUCCESS : ERROR_TIMEOUT;
    }
#endif
#if defined(HALLJOY_RUST_MAPPING)
    if (supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-cloud98-self-test")==0) {
        LocalFree(supportArgv);
        extern int Cloud98_Test();
        return Cloud98_Test();
    }
#endif
    if(supportArgv)LocalFree(supportArgv);
    if (midiRustTest) {
#if defined(HALLJOY_RUST_MAPPING) && !defined(HALLJOY_DISABLE_MIDI)
        return TestMidiRust();
#else
        return ERROR_NOT_SUPPORTED;
#endif
    }
    if (requireNoUap)
    {
        if (!AnalogHostClient_NativeOnly() ||
            FindResourceW(hInst, MAKEINTRESOURCEW(IDR_UAP_ABIV1), RT_RCDATA))
            return ERROR_INVALID_DATA;
        return FindResourceW(hInst, MAKEINTRESOURCEW(IDR_VIGEMBUS_INSTALLER), RT_RCDATA)
            ? ERROR_SUCCESS : ERROR_RESOURCE_NAME_NOT_FOUND;
    }
#if defined(HALLJOY_RUST_MAPPING)
    if (rustMappingTest) return halljoy::rust_mapping_runtime::SelfTest();
    if (keychronFarTest) {
        const int result = halljoy::keychron_far::SelfTest();
        if (result == 0)
            wprintf(L"KEYCHRON_STOCK_SELF_TEST=PASS scenarios=3 negatives=3 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1 identities=11\n");
        return result;
    }
    if (wootingRustTest) return halljoy::wooting_rust::SelfTest();
    if (drunkDeerRustTest) return halljoy::drunkdeer_rust::SelfTest();
    if (razerRustTest) return halljoy::razer_rust::SelfTest();
    if (openAir75Test) {
        const auto result = halljoy::nuphy_rust::OpenAirSelfTest();
        if (result == 0)
            wprintf(L"OPEN_AIR75_SELF_TEST=PASS scenarios=3 negatives=7 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1 physical_channels=84\n");
        return result;
    }
    if (nuphyRustTest) {
        if (const auto result = halljoy::nuphy_rust::SelfTest()) return result;
        return KeyboardUI_TestNativeSupportNotices() ? 0 : 11;
    }
    if (madlionsRustTest) return halljoy::madlions_rust::SelfTest();
    if (sayoRustTest) return TestSayoRust();
    if (rustMatrixFramesTest) return TestRustMatrixFrames();
    if (rustTravelReportsTest) return TestRustTravelReports();
    if (rustStreamReportsTest) return TestRustStreamReports();
    if (keychronOnboardFramesTest) return TestRustKeychronOnboardFrames();
    if (keychronDepthSessionTest) return TestRustK4DepthSession();
#endif
    if(apexGen3Test)return SteelSeriesApex_TestGen3();
    if(apexMiniTest)return SteelSeriesApex_TestMini();
    if(apexMiniRadioTest)return SteelSeriesApex_TestMiniRadio();
    if(tac75Test)return AddressedAnalog_TestTac75();
    if(akko5075Test || akko5075V3Test)return RongYuanStream_TestAkko5075(akko5075V3Test);
    if(m1V5TmrTest)return RongYuanStream_TestM1V5Tmr();
    if (atkRs6V2Test) return Hex80_TestRs6V2();
    if(roninTest)return RongYuanStream_TestRoninHS65();
    if(gamakayTk75TmrTest)return RongYuanStream_TestGamaKayTk75Tmr4226();
    if(fun60UltraHeTest)return RongYuanStream_TestFun60UltraHe();
    if(urxCore75Test)return RongYuanStream_TestUrxCore75He();
    if(fun60MaxTest)return RongYuanStream_TestFun60Max();
    if(hator65WiredTest)return RongYuanStream_TestHator65Wired();
    if(fun87HeTest)return RongYuanStream_TestFun87He();
    if(jedelTest)return RongYuanStream_TestJedelKl166();
    if(womierTest)return RongYuanStream_TestWomier();
    if(he108RfTest)return halljoy::tester_cases::He108Rf();
    if(fun60MaxRfTest)return halljoy::tester_cases::Fun60MaxRf();
    if(gamaKayTk75RfTest)return halljoy::tester_cases::GamaKayTk75Rf();
    if(su75Test)return Backend_TestSparkSu75()?0:10;
    if(keydousRfTest)return halljoy::tester_cases::KeydousRf();
    if(hatorTest)return halljoy::tester_cases::Hator();
    if(gtTest)return halljoy::tester_cases::Ace68Gt();
    if(ace68IIItest)return MchoseMix87_TestAce68III();
    if(ace60Test)return halljoy::tester_cases::Ace60();
    if(m30Test)return halljoy::tester_cases::FuryCubeM30();
    if(nano68Test)return halljoy::tester_cases::MadlionsNano68();
    if(fullCatalogTest) {
        if(!NativeAnalogBackends_CatalogIsValid())return 92;
        // Independent release expectation, not generated from the compiled catalog.
        constexpr NativeAnalogProtocol required[]={
#if defined(HALLJOY_RUST_MAPPING) && defined(HALLJOY_KEYCHRON_ONBOARD_EXPERIMENTAL)
            NativeAnalogProtocol::KeychronDepth,
#endif
#if defined(HALLJOY_RUST_MAPPING)
            NativeAnalogProtocol::KeychronTravel,
            NativeAnalogProtocol::WootingStream,
            NativeAnalogProtocol::DrunkDeerMatrixB6,
            NativeAnalogProtocol::RazerHuntsmanStream,
            NativeAnalogProtocol::NuPhyStream,
            NativeAnalogProtocol::OpenAir75,
            NativeAnalogProtocol::MadlionsTravel,
            NativeAnalogProtocol::EpomakerHe80,
            NativeAnalogProtocol::FirePhoenixBkX68,
            NativeAnalogProtocol::EpomakerMagcore87,
#endif
            NativeAnalogProtocol::Mad68A0, NativeAnalogProtocol::Hex80,
            NativeAnalogProtocol::Addressed09402, NativeAnalogProtocol::SparkLink,
            NativeAnalogProtocol::SayoDepth, NativeAnalogProtocol::AulaWin60He,
            NativeAnalogProtocol::AulaW669, NativeAnalogProtocol::AulaHero84He,
            NativeAnalogProtocol::IrokNa87M484, NativeAnalogProtocol::AulaMini60HePro,
            NativeAnalogProtocol::AttackSharkX65Pro, NativeAnalogProtocol::IrokMg75Pro,
            NativeAnalogProtocol::KeychronOnboard, NativeAnalogProtocol::ChilkeySlice75,
            NativeAnalogProtocol::RongYuanSnapshot, NativeAnalogProtocol::RongYuanStream,
            NativeAnalogProtocol::TartarusPro, NativeAnalogProtocol::Neo65,
            NativeAnalogProtocol::SteelSeriesApex, NativeAnalogProtocol::Mad68DualTrial,
            NativeAnalogProtocol::MchoseMix87,
            NativeAnalogProtocol::Alumix104Yotei, NativeAnalogProtocol::MchoseJet75,
            NativeAnalogProtocol::LogitechRapid, NativeAnalogProtocol::RedSquareAlumix68,
            NativeAnalogProtocol::MelGeekMade68Air, NativeAnalogProtocol::CorsairVanguard,
            NativeAnalogProtocol::CorsairK70Tkl, NativeAnalogProtocol::AulaF75, NativeAnalogProtocol::MchoseGt75};
        for(const auto protocol:required){
            bool found=false;
            for(std::size_t i=0;i<NativeAnalogBackends_Count();++i){
                const auto* d=NativeAnalogBackends_Descriptor(i);
                if(d && d->protocol==protocol) {
                    found=true;
                    if(!d->getObservations) return 200+static_cast<int>(protocol);
                }
            }
            if(!found)return 100+static_cast<int>(protocol);
        }
        return 0;
    }
    if(k4CatalogTest) {
        if(!NativeAnalogBackends_CatalogIsValid()) return 90;
        for(std::size_t i=0;i<NativeAnalogBackends_Count();++i) {
            const auto* descriptor=NativeAnalogBackends_Descriptor(i);
            if(descriptor && descriptor->protocol==NativeAnalogProtocol::KeychronOnboard) return 0;
        }
        return 91;
    }
#if defined(HALLJOY_RUST_MAPPING)
    if (wcsstr(GetCommandLineW(), L"--halljoy-crithit-self-test")) {
        extern int CritHit_Test();
        return CritHit_Test();
    }
    if (wcsstr(GetCommandLineW(), L"--halljoy-otiim-self-test")) {
        extern int Otiim_Test();
        return Otiim_Test();
    }
    if (wcsstr(GetCommandLineW(), L"--halljoy-dark-project-gamma-self-test")) {
        extern int DarkProjectGamma_Test();
        return DarkProjectGamma_Test();
    }
    if (wcsstr(GetCommandLineW(), L"--halljoy-magcore87-self-test")) {
        extern int EpomakerMagcore87_Test();
        return EpomakerMagcore87_Test();
    }
    if (wcsstr(GetCommandLineW(), L"--halljoy-bkx68-self-test")) {
        extern int FirePhoenixBkX68_Test();
        return FirePhoenixBkX68_Test();
    }
    if (wcsstr(GetCommandLineW(), L"--halljoy-he80-self-test")) {
        extern int EpomakerHe80_Test();
        return EpomakerHe80_Test();
    }
#endif
    if(supportTest) {
        if (!KeyboardUI_TestNativeSupportNotices()) return 203;
        extern bool KeyboardUI_TestSupportBannerButtonWidths();
        if (!KeyboardUI_TestSupportBannerButtonWidths()) return 204;
        int line=0; return AulaHero84He_TestPublication(&line) ? 0 : (line % 200 + 1);
    }
    int na87Exit = 0;
    if (halljoy::redsquare_probe::TryRun(na87Exit)) return na87Exit;
    if (SharkDiagnostic_TryRunCommand(na87Exit)) return na87Exit;
    if (Mini60Diagnostic_TryRunCommand(na87Exit)) return na87Exit;
    if (Na87Diagnostic_TryRunCommand(na87Exit)) return na87Exit;
    if (IrokNa87_TryRunSelfTest(na87Exit)) return na87Exit;
    if (RongYuanSnapshot_TryRunSelfTest(na87Exit)) return na87Exit;
    if (AulaF75_TryRunSelfTest(na87Exit)) return na87Exit;
    if (wcsstr(GetCommandLineW(), L"--halljoy-aula-win68-self-test")) return AulaW669_TestWin68();
    if (MchoseGt75_TryRunSelfTest(na87Exit)) return na87Exit;

    // This is deliberately after every same-image child-role branch above,
    // but before a provider, data root, logger or qualification report can be
    // opened. The per-user global namespace also covers concurrent sessions
    // of one Windows account without blocking other users.
#if defined(HALLJOY_ANALOG_SIMULATOR)
    if (wcsstr(GetCommandLineW(), L"--halljoy-test-layout-storage"))
    {
        extern int KeyboardLayout_RunStorageBenchmark();
        // The optional control-event suite renders on a private test desktop.
        // It needs GDI+, but no application window, logger or device services.
        Gdiplus::GdiplusStartupInput testGdiInput;
        ULONG_PTR testGdiToken = 0;
        if (wcsstr(GetCommandLineW(), L"--profile-storage-verify") &&
            Gdiplus::GdiplusStartup(&testGdiToken, &testGdiInput, nullptr) != Gdiplus::Ok) return 75;
        const int testResult = KeyboardLayout_RunStorageBenchmark();
        if (testGdiToken) Gdiplus::GdiplusShutdown(testGdiToken);
        return testResult;
    }
#endif
    halljoy::instance_guard::Guard instanceGuard;
    const auto instanceResult = instanceGuard.AcquireForCurrentUser();
    if (instanceResult != halljoy::instance_guard::AcquireResult::Acquired)
    {
        const bool conflict = instanceResult == halljoy::instance_guard::AcquireResult::Conflicted;
        wchar_t message[512]{};
        if (conflict && (windowsStartup || halljoy::tray::ShowExisting())) return 0;
        if (conflict)
        {
            StringCchCopyW(message, sizeof(message) / sizeof(message[0]),
                L"Another HallJoy window is already running for this Windows user.\n\n"
                L"Close it before starting another HallJoy instance.");
        }
        else
        {
            StringCchPrintfW(message, sizeof(message) / sizeof(message[0]),
                L"HallJoy could not safely reserve its per-user runtime ownership.\n\n"
                L"Windows error: %lu", static_cast<unsigned long>(instanceGuard.LastError()));
        }
        MessageBoxW(nullptr, message, L"HallJoy", MB_ICONWARNING | MB_OK);
        return conflict ? 0 : 66;
    }

    halljoy::perf::Mark("main.instance_ready");
    // App_Run starts the canvas warm-up for real UI runs; every return joins
    // it here, so process exit never races a driver load.
    struct WarmUpJoin { ~WarmUpJoin() { halljoy::keyboard_canvas::JoinWarmUp(); } } warmUpJoin;
    StabilityTrace_Init();
    StabilityTrace_Write(L"INFO", L"main", L"build", L"stage=S02V1 target=HallJoy");
    halljoy::perf::Mark("main.trace_ready");
    DebugLog_Init();
    halljoy::perf::Mark("main.debug_log_ready");
    SupportLog_Start();
    halljoy::perf::Mark("main.support_log_started");
    AnalogHostClient_ResetDiagnosticFiles();
    halljoy::perf::Mark("main.host_diagnostics_reset");
    DebugLog_InstallCrashHandler();
    DebugLog_StartExitWatchdog();
    halljoy::perf::Mark("main.crash_handlers_ready");
    if (!ProviderV2QualificationReport_Begin())
    {
        constexpr int qualificationStartFailure = 64;
        DebugLog_Write(L"[provider_v2.qualification] failed to create the initial fail-closed report");
        if (!ShutdownDebugLogSafely())
            return 3;
        StabilityTrace_Shutdown(qualificationStartFailure);
        App_DisarmShutdownWatchdog();
        return qualificationStartFailure;
    }
    DebugLog_Write(L"[build] log_schema=%d compiled=%S %S", kDebugLogSchemaVersion, __DATE__, __TIME__);
    DebugLog_Write(L"[build] diagnostic=%d", DebugLog_IsDiagnosticBuild() ? 1 : 0);
    DebugLog_Write(L"[main] wWinMain start hInst=%p cmdShow=%d", hInst, nCmdShow);
#if defined(HALLJOY_DRUNKDEER_DIAGNOSTIC)
    if (wcsstr(GetCommandLineW(), L"--halljoy-test-drunkdeer-log-growth"))
    {
        static constexpr wchar_t growthLine[] =
            L"[drunkdeer.log_growth_test] payload=0123456789abcdef0123456789abcdef"
            L"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            L"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        for (unsigned index = 0; index < 16000; ++index)
            StabilityTrace_AppendPlain(growthLine);
        StabilityTrace_WriteCritical(L"INFO", L"trace",
            L"trace.growth_test.complete", L"lines=16000 hard_cap=0");
        if (!ShutdownDebugLogSafely()) return 3;
        StabilityTrace_Shutdown(0);
        return 0;
    }
#endif
#if defined(HALLJOY_DIAGNOSTIC)
    if (wcsstr(GetCommandLineW(), L"--diagnostic-crash-test"))
    {
        DebugLog_SetCheckpoint(L"diagnostic: intentional crash self-test");
        DebugLog_Write(L"[diagnostic] intentional crash self-test begin");
        RaiseException(0xE0424242u, EXCEPTION_NONCONTINUABLE, 0, nullptr);
    }
#endif

    halljoy::perf::Mark("main.logs_ready");
    InitDpiAwareness();
    DebugLog_Write(L"[main] dpi awareness configured");

    // Init GDI+ once for the entire application lifetime
    Gdiplus::GdiplusStartupInput gdiInput;
    ULONG_PTR gdiToken = 0;
    Gdiplus::Status gdiStatus = Gdiplus::GdiplusStartup(&gdiToken, &gdiInput, nullptr);
    DebugLog_Write(L"[main] Gdiplus startup status=%d token=%p", (int)gdiStatus, (void*)gdiToken);

    int result = 1;
    try
    {
        halljoy::perf::Mark("main.app_run.begin");
        result = App_Run(hInst, nCmdShow, windowsStartup);
        halljoy::perf::Mark("main.app_run.end");
        StabilityTrace_Write(result == 0 ? L"INFO" : L"WARN", L"main", L"app.exit", L"result=%d", result);
        DebugLog_Write(L"[main] App_Run returned=%d", result);
    }
    catch (const std::exception& ex)
    {
        StabilityTrace_WriteCritical(L"ERROR", L"main", L"app.exception", L"kind=std_exception");
        DebugLog_Write(L"[main] App_Run exception what=%S", ex.what());
    }
    catch (...)
    {
        StabilityTrace_WriteCritical(L"ERROR", L"main", L"app.exception", L"kind=unknown");
        DebugLog_Write(L"[main] App_Run unknown exception");
    }
    SharkDiagnostic_Stop();
    Mini60Diagnostic_Stop();
    DrunkDeerNuphyProbe_Stop();
    Na87Diagnostic_Stop();
    StabilityTrace_Write(L"INFO", L"main", L"final_shutdown.begin");
    {
        halljoy::perf::Scope finalShutdown("main.final_shutdown");
        App_ForceFinalShutdown();
    }
    StabilityTrace_Write(L"INFO", L"main", L"final_shutdown.end");
    const bool relaunchRequested = App_TakeRelaunchRequest();

    if (App_RequiresImmediateProcessExit())
    {
        constexpr int poisonedExitCode = 2;
        StabilityTrace_WriteCritical(L"ERROR", L"main", L"process_exit.poisoned",
            L"exit_code=%d crt_cleanup_skipped=1", poisonedExitCode);
        StabilityTrace_Shutdown(poisonedExitCode);
        TerminateProcess(GetCurrentProcess(), poisonedExitCode);
        return poisonedExitCode;
    }

    if (gdiStatus == Gdiplus::Ok && gdiToken != 0)
        Gdiplus::GdiplusShutdown(gdiToken);
    DebugLog_Write(L"[main] exit");
    if (!ShutdownDebugLogSafely())
        return 3;
    if (!ProviderV2QualificationReport_Finalize(result))
        result = 65;
    StabilityTrace_Shutdown(result);
    // Keep the watchdog armed through logger and stability-trace teardown. It
    // is safe to release only after every explicit shutdown stage completed.
    App_DisarmShutdownWatchdog();
    halljoy::keyboard_canvas::JoinWarmUp();
#if defined(HALLJOY_RUST_MAPPING)
    halljoy::rust_mapping_runtime::RecordPerfSummary();
#endif
    halljoy::perf::Mark("main.exit");
    halljoy::perf::Flush();

    // Every service is stopped. Release per-user ownership before starting the
    // successor, otherwise it can observe our mutex and exit as a duplicate.
    if (relaunchRequested)
        instanceGuard.Release();
    if (relaunchRequested && !App_RelaunchSelf())
    {
        MessageBoxW(nullptr,
            UiText(L"HallJoy closed safely, but Windows could not restart it automatically.\n\n"
            L"Start HallJoy again to finish the factory reset."),
            UiText(L"HallJoy factory reset"),
            MB_ICONWARNING | MB_OK);
    }

    return result;
}
