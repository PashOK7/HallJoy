#include "rust_mapping_runtime.h"
#include "game_profile_rules.h"

#include "halljoy_mapping_cpp.h"
#include "bounded_ini.h"
#include "ini_util.h"
#include "native_analog_routing.h"
#include "halljoy_windows_host.h"
#include "hid_io_operation.h"
#include "windows_startup.h"
#include "block_keys_policy.h"
#include "keyboard_scan_hid.h"
#include "raw_input_packet_size.h"
#include "vigem_output_producer_lease.h"
#include "vigem_output_scheduler.h"
#include "xusb_output_adapter.h"
#include "perf_trace.h"
#include "runtime_command_state.h"

namespace halljoy::rust_mapping_runtime
{
namespace
{

bool CheckHidIo()
{
    struct Handle {
        HANDLE value;
        ~Handle() { if (Valid()) CloseHandle(value); }
        bool Valid() const { return value && value != INVALID_HANDLE_VALUE; }
    };
    const auto path = LR"(\\.\pipe\HallJoy.HidIoSelfTest.)" + std::to_wstring(GetCurrentProcessId());
    Handle server{CreateNamedPipeW(path.c_str(),
        PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
        1, 64, 64, 0, nullptr)};
    if (!server.Valid()) return false;
    Handle client{hid::OpenDevice(path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, FILE_FLAG_OVERLAPPED)};
    Handle event{CreateEventW(nullptr, TRUE, FALSE, nullptr)};
    Handle stop{CreateEventW(nullptr, TRUE, FALSE, nullptr)};
    if (!client.Valid() || !event.Valid() || !stop.Valid()) return false;
    OVERLAPPED link{};
    link.hEvent = event.value;
    if (!ConnectNamedPipe(server.value, &link)) {
        const auto error = GetLastError();
        if (error == ERROR_IO_PENDING) {
            CancelIoEx(server.value, &link);
            DWORD ignored = 0;
            GetOverlappedResult(server.value, &link, &ignored, TRUE);
        }
        if (error != ERROR_PIPE_CONNECTED) return false;
    }

    BYTE received = 0, sent = 0x5A;
    DWORD error = ERROR_SUCCESS, bytes = 0;
    using Started = HidIoOperation::StartResult;
    {
        HidIoOperation read(server.value, event.value);
        if (read.StartRead(&received, 1, &error) != Started::Pending ||
            read.Wait(0) != WAIT_TIMEOUT ||
            read.Finish(&bytes, &error, false) || error != ERROR_IO_INCOMPLETE ||
            read.StartRead(&received, 1, &error) != Started::Failed ||
            error != ERROR_INVALID_PARAMETER ||
            !SetEvent(stop.value) || read.Wait(500, stop.value) != WAIT_OBJECT_0 + 1 ||
            !read.CancelAndDrain(&bytes, &error) || error != ERROR_OPERATION_ABORTED || bytes != 0 ||
            read.Wait(0) != WAIT_FAILED)
            return false;
        if (read.StartRead(&received, 1, &error) != Started::Pending)
            return false;
        // The wrapper must drain this read on scope exit as well.
    }

    HidIoOperation write(client.value);
    const auto started = write.StartWrite(&sent, 1, &error);
    if (started == Started::Failed ||
        (started == Started::Pending && write.Wait(500) != WAIT_OBJECT_0) ||
        !write.Finish(&bytes, &error, false) || bytes != 1)
        return false;

    HidIoOperation read(server.value, event.value);
    const auto reading = read.StartRead(&received, 1, &error);
    return reading != Started::Failed &&
        (reading != Started::Pending || read.Wait(500) == WAIT_OBJECT_0) &&
        read.CancelAndDrain(&bytes, &error) && error == ERROR_SUCCESS && bytes == 1 &&
        received == sent;
}

// Only the realtime owner writes this during the app run. The main thread
// reads it once the owner has shut down, or runs the isolated self-test.
struct Counts {
    std::uint64_t frames = 0;
    std::uint64_t abiErrors = 0;
};

Counts summary{};

bool CheckVigemDelivery()
{
    using namespace vigem_output;
    controller::VirtualControllerFrameV1 frame{};
    frame.buttons = controller::ButtonMask(controller::ButtonV1::South) |
        controller::ButtonMask(controller::ButtonV1::DpadRight) | (std::uint64_t{1} << 63);
    frame.leftTrigger = 91;
    frame.rightStickY = -32768;
    const auto report = xusb_output::ToReport(frame);
    if (report.buttons != 0x1008 || report.leftTrigger != 91 || report.thumbRY != -32768)
        return false;

    VigemOutputScheduler scheduler;
    using Decision = VigemOutputScheduler::Decision;
    scheduler.Configure(8);
    scheduler.MarkSent(100);
    if (scheduler.Evaluate(true, 101) != Decision::DeferUntilDeadline || scheduler.DueTick() != 108 ||
        scheduler.Evaluate(false, 107) != Decision::NoChange || scheduler.HasDeferred() ||
        scheduler.Evaluate(true, 108) != Decision::SendNow)
        return false;

    const ProducerLeaseViewV1 lease{3, 10, 1000};
    const auto fresh = EvaluateProducerLease(1200, 3, lease, 999);
    const auto expired = EvaluateProducerLease(1201, 3, lease, 999);
    return SnapshotLeaseMayApply(fresh, 10, lease.sequence, 9) &&
        !SnapshotLeaseMayApply(fresh, 9, lease.sequence, 9) &&
        !SnapshotLeaseMayApply(expired, 10, lease.sequence, 9);
}

bool CheckSystemInput()
{
    using namespace shortcuts;
    constexpr unsigned key = 96, modifier = 224;
    Engine engine;
    Bindings bindings{};
    bindings[BindingIndex(Action::Resume)] = Make(key, kCtrl);
    auto applicable = [](Action action) { return action == Action::Resume; };
    auto bound = [](unsigned) { return false; };
    auto held = [](unsigned hid) { return hid == modifier; };
    unsigned commands = 0;
    auto emit = [&](Action) { ++commands; };
    if (!engine.LatchFocusedResume(bindings[BindingIndex(Action::Resume)], key, held, bound))
        return false;
    engine.SeedDigital(modifier);
    engine.PollAnalog(bindings, applicable, bound,
        [&](unsigned hid) { return hid == key ? 900u : 0u; }, emit);
    if (commands != 0) return false;
    engine.PollAnalog(bindings, applicable, bound, [](unsigned) { return 0u; }, emit);
    if (!engine.Digital(key, true, bindings, applicable, bound, emit) ||
        !engine.Digital(key, true, bindings, applicable, bound, emit) ||
        !engine.Digital(key, false, bindings, applicable, bound, emit) || commands != 1)
        return false;

    block_keys::PressRoutes routes;
    if (routes.Filter(26, true, false) || routes.Filter(26, false, true) ||
        !routes.Filter(22, true, true) || !routes.Filter(22, false, false) || routes.HasHeld())
        return false;
    if (!engine.Pressed(modifier) || HidFromKeyboardScanCode(0x48, false, VK_UP) != key ||
        HidFromKeyboardScanCode(0x48, true, VK_UP) != 82 || !IsSyntheticNumpadShift(0x2a, true))
        return false;
    return raw_input::ContainsTypedPayload(40, 40, 24, 16) &&
        !raw_input::ContainsTypedPayload(39, 40, 24, 16);
}

bool CheckWindowsHost()
{
    using namespace windows_host;
    wchar_t currentUser[256]{};
    if (halljoy_instance_name_v1(&currentUser) != ERROR_SUCCESS ||
        !std::wstring_view(currentUser).starts_with(L"Global" L"\\" L"HallJoy.InstanceGuard.v1.S-"))
        return false;
    const auto name = L"Local" L"\\" L"HallJoy.InstanceSelfTest." + std::to_wstring(GetCurrentProcessId());
    struct Instance {
        void* handle = nullptr;
        ~Instance() { halljoy_instance_release_v1(handle); }
    } first, second;
    std::uint32_t error = ERROR_SUCCESS;
    if (halljoy_instance_acquire_v1(name.c_str(), &first.handle, &error) != 0 ||
        error != ERROR_SUCCESS || !first.handle ||
        halljoy_instance_acquire_v1(name.c_str(), &second.handle, &error) != 1 ||
        error != ERROR_ALREADY_EXISTS || second.handle)
        return false;
    halljoy_instance_release_v1(first.handle);
    first.handle = nullptr;
    if (halljoy_instance_acquire_v1(name.c_str(), &second.handle, &error) != 0 ||
        error != ERROR_SUCCESS || !second.handle)
        return false;

    const auto image = LR"(C:\Hall Joy\HallJoy.exe)";
    if (windows_startup::Command(image) != LR"("C:\Hall Joy\HallJoy.exe" --windows-startup)" ||
        !windows_startup::Command(std::wstring(260, L'x')).empty())
        return false;

    TrayState tray{};
    Apply(tray, TrayEvent::IconAdded, true);
    Apply(tray, TrayEvent::Hide, true);
    if (!tray.hidden || Apply(tray, TrayEvent::ShellRestarted) != TrayAction::Add)
        return false;
    Apply(tray, TrayEvent::IconAdded, false);
    return Apply(tray, TrayEvent::Restore) == TrayAction::ShowMaximized && !tray.hidden &&
        Apply(tray, TrayEvent::Remove) == TrayAction::None;
}

bool CheckProfilePersistence()
{
    wchar_t directory[MAX_PATH]{};
    const DWORD length = GetTempPathW(_countof(directory), directory);
    if (!length || length >= _countof(directory)) return false;
    struct TemporaryIni {
        wchar_t path[MAX_PATH]{};
        ~TemporaryIni() { if (*path) DeleteFileW(path); }
    } file;
    if (!GetTempFileNameW(directory, L"HJp", 0, file.path)) return false;

    const auto write = [](const wchar_t* path, void* context, DWORD*) {
        return WritePrivateProfileStringW(L"Pad1_Axes", L"LX_Plus",
            static_cast<const wchar_t*>(context), path) != FALSE;
    };
    const auto validate = [](const wchar_t* path, void*, DWORD* error) {
        std::uint32_t value = 0;
        if (ini::ReadUnsigned(path, L"Pad1_Axes", L"LX_Plus", 10u, 0u, value) && value == 7u)
            return true;
        *error = ERROR_INVALID_DATA;
        return false;
    };
    wchar_t legacy[] = L"0x07";
    const auto saved = IniUtil_SaveAtomic(file.path, write, validate, legacy);
    if (!saved.Succeeded()) return false;
    wchar_t invalid[] = L"65543";
    const auto rejected = IniUtil_SaveAtomic(file.path, write, validate, invalid);
    DWORD error = ERROR_SUCCESS;
    return rejected.stage == HallJoyPersistence::SaveStage::Validate &&
        rejected.nativeError == ERROR_INVALID_DATA && validate(file.path, nullptr, &error);
}
}

controller::VirtualControllerFrameV1 BuildReport(
    const configured_xusb::PadConfiguration& configuration,
    const configured_xusb::InputValues& input,
    configured_xusb::BuilderState& state) noexcept
{
    controller::VirtualControllerFrameV1 frame{};
    if (rust_mapping::TryBuild(configuration, input, state, frame)) {
        ++summary.frames;
        return frame;
    }
    ++summary.abiErrors;
    state = {};
    return {};
}

void RecordPerfSummary() noexcept
{
    perf::Mark("rust.mapping.frames", summary.frames);
    perf::Mark("rust.mapping.abi_errors", summary.abiErrors);
}

int SelfTest() noexcept
{
    using namespace configured_xusb;
    PadConfiguration config{};
    config.axes[0] = AxisBinding::Single(4, 7);
    config.triggers[0] = AxisKeys{8};
    config.buttonMasks[0][0] = std::uint64_t{1} << 7;
    config.snappyJoystick = true;
    config.lastKeyPriority = true;
    InputValues input{};
    BuilderState state{};
    std::array<float, keycode::kCount> triggerCurve{};
    input.actionFiltered[8] = triggerCurve.data();
    input.buttonThresholds[7] = 0.75f;
    const auto before = summary;
    if (!controller::FramesEqual(rust_mapping_runtime::BuildReport(config, input, state), {})) return 1;

    input.filtered[4] = 0.7f;
    input.filtered[8] = 1.0f;
    triggerCurve[8] = 0.5f;
    auto frame = rust_mapping_runtime::BuildReport(config, input, state);
    if (frame.leftStickX >= 0 || frame.leftTrigger != 128 || frame.buttons != 0) return 2;

    input.filtered[7] = 0.8f;
    frame = rust_mapping_runtime::BuildReport(config, input, state);
    if (frame.leftStickX <= 0 || frame.buttons != 1 || state.lastDirection[0] != 1) return 3;

    input = {};
    if (!controller::FramesEqual(rust_mapping_runtime::BuildReport(config, input, state), {})) return 4;
    if (summary.frames != before.frames + 4 || summary.abiErrors != before.abiErrors)
        return 5;

    using runtime_command::RequestStatus;
    using runtime_command::State;
    runtime_command::Controller runtime;
    if (runtime.RequestResume() != RequestStatus::Accepted) return 6;
    for (unsigned i = 0; i < 3; ++i)
        if (!runtime.AdvanceResume()) return 6;
    if (runtime.Snapshot().state != State::PublishingNeutralGeneration ||
        !runtime.AbortResume(42u) || runtime.Snapshot().state != State::Paused ||
        runtime.Snapshot().lastNativeError != 42u || runtime.Snapshot().opensAdmitted ||
        runtime.RequestResume() != RequestStatus::Accepted) return 7;
    for (unsigned i = 0; i < 4; ++i)
        if (!runtime.AdvanceResume()) return 8;
    if (!runtime.ConfirmAdmissionOpen() || !runtime.Snapshot().opensAdmitted ||
        runtime.RequestPause() != RequestStatus::Accepted || runtime.Snapshot().opensAdmitted) return 9;
    for (unsigned i = 0; i < 4; ++i)
        if (!runtime.AdvancePause()) return 10;
    const auto paused = runtime.Snapshot();
    if (paused.state != State::Paused || paused.commandGeneration != 3 || paused.opensAdmitted) return 11;

    try {
        profiles::Catalog catalog;
        catalog.automatic = true;
        catalog.games = {{L"emu.exe", L"", L"Launcher"}, {L"emu.exe", L"Game", L"Emulator"}};
        profiles::Policy policy;
        const profiles::Focus game{false, L"C:/Apps/EMU.EXE", L"Loaded Game", 10};
        const profiles::Focus desktop{false, L"explorer.exe", L"", 20};
        if (policy.OnFocus(catalog, game, false) != L"Emulator" || policy.GamePid() != 10 ||
            !policy.OnFocus(catalog, desktop, false).empty() ||
            policy.OnGameExit(catalog, 10, false) != profiles::kDefaultProfile)
            return 12;
        policy.ManualSelection(game);
        if (policy.ResumeAfterManual(catalog, game) || policy.ResumeAfterManual(catalog, desktop) ||
            !policy.ResumeAfterManual(catalog, game))
            return 13;
        if (!CheckProfilePersistence()) return 15;
        if (!CheckHidIo()) return 39;

        const auto wooting = NativeAnalogProtocol::WootingStream;
        const auto razer = NativeAnalogProtocol::RazerHuntsmanStream;
        constexpr auto original = LR"(\\?\HID#EXAMPLE&COL01)";
        constexpr auto alias = L"//?/hid#example&col01";
        constexpr auto sibling = LR"(\\?\HID#EXAMPLE&COL02)";
        constexpr auto reconnected = LR"(\\?\HID#OTHER&COL01)";
        if (!NativeAnalogRouting_Claim(0x31E3, 0x1340, original, wooting) ||
            !NativeAnalogRouting_IsClaimedBy(alias, wooting) ||
            NativeAnalogRouting_Claim(0x31E3, 0x1340, alias, razer) ||
            !NativeAnalogRouting_Claim(0x31E3, 0x1340, sibling, razer) ||
            NativeAnalogRouting_ReplaceClaim(0x31E3, 0x1340, alias, sibling, wooting) ||
            !NativeAnalogRouting_ReplaceClaim(0x31E3, 0x1340, alias, reconnected, wooting) ||
            NativeAnalogRouting_IsClaimed(original) ||
            !NativeAnalogRouting_IsClaimedBy(sibling, razer) ||
            !NativeAnalogRouting_ReleaseClaim(reconnected, wooting) ||
            NativeAnalogRouting_ProtocolHasClaims(wooting))
            return 16;
        NativeAnalogRouting_Reset();
        if (NativeAnalogRouting_ProtocolHasClaims(razer)) return 16;
        if (!CheckWindowsHost()) return 17;
        if (!CheckSystemInput()) return 18;
        if (!CheckVigemDelivery()) return 19;
    } catch (...) {
        return 14;
    }
    return 0;
}
}
