#include "input_shortcuts_runtime.h"
#include "pause_hotkeys.h"
#include <cassert>
#include <iostream>
#include <vector>

// Settings/bindings stubs: this test links only the header-only runtime.
static unsigned g_block = 0, g_pause[3]{};
static bool g_separate = false;
UINT Settings_GetMouseBlockShortcut() { return 0; }
UINT Settings_GetBlockKeysHotkey() { return g_block; }
unsigned Settings_GetPauseShortcut(unsigned slot) { return slot < 3 ? g_pause[slot] : 0; }
bool Settings_GetPauseSeparate() { return g_separate; }
bool Bindings_IsHidBound(uint16_t hid) { return hid == 225; }

using namespace halljoy::shortcuts;
static std::vector<Action> g_fired;
static bool g_allow = true;

static void CheckDeferredResume() {
    namespace pause = halljoy::pause_hotkey;
    using RuntimeState = halljoy::runtime_command::State;
    halljoy::runtime_command::SnapshotV1 snapshot{RuntimeState::PauseRequested, 7};
    pause::DeferredResume pending;
    g_fired.clear();
    g_separate = true;
    g_pause[2] = 67;
    pause::state.store(pause::FromRuntimeState(snapshot.state));
    applicable.store([](Action action) {
        if (action == Action::Resume) return pause::CanResume(pause::state.load());
        if (action == Action::PauseToggle) return pause::CanToggle(pause::state.load());
        return false;
    });

    // A digital press during cleanup is accepted once, even while held.
    assert(Digital(67, true) && g_fired.size() == 1 && g_fired.back() == Action::Resume);
    assert(!pending.Request(snapshot));
    for (auto phase : {RuntimeState::Neutralizing, RuntimeState::StoppingProviders, RuntimeState::ReleasingLeases}) {
        snapshot.state = phase;
        assert(pause::FromRuntimeState(phase) == pause::State::Pausing);
        assert(!pending.TakeWhenPaused(snapshot));
    }
    snapshot.state = RuntimeState::Paused;
    pause::state.store(pause::FromRuntimeState(snapshot.state));
    assert(pending.TakeWhenPaused(snapshot));
    assert(!pending.TakeWhenPaused(snapshot));
    assert(Digital(67, true) && g_fired.size() == 1);
    assert(Digital(67, false));
    assert(pending.Request(snapshot));

    // Pending commands are discarded on a failed cleanup or a different generation.
    snapshot.state = RuntimeState::ReleasingLeases;
    assert(!pending.Request(snapshot));
    snapshot.state = RuntimeState::PauseFaulted;
    assert(!pending.TakeWhenPaused(snapshot));
    snapshot.state = RuntimeState::Paused;
    assert(!pending.TakeWhenPaused(snapshot));
    snapshot.state = RuntimeState::ReleasingLeases;
    assert(!pending.Request(snapshot));
    snapshot.state = RuntimeState::Paused;
    ++snapshot.commandGeneration;
    assert(!pending.TakeWhenPaused(snapshot));

    // The common toggle stays inactive while transitioning in either direction.
    g_separate = false;
    g_pause[0] = 68;
    for (auto phase : {RuntimeState::StoppingProviders, RuntimeState::ResumeRequested}) {
        pause::state.store(pause::FromRuntimeState(phase));
        assert(!Digital(68, true));
        assert(!Digital(68, false));
    }
    assert(g_fired.size() == 1);
}

static void CheckFocusedResume(HWND hwnd) {
    applicable.store([](Action) { return g_allow; });
    g_separate = true;
    g_pause[2] = Make(67, kCtrl);
    const auto noModifiers = [](unsigned) { return false; };
    const auto ctrl = [](unsigned hid) { return hid == 228; };
    const auto ctrlAndBoundShift = [](unsigned hid) { return hid == 228 || hid == 225; };
    const auto ctrlAndAlt = [](unsigned hid) { return hid == 228 || hid == 226; };
    g_allow = false;
    assert(!AcceptFocusedResume(67, false, ctrl));
    g_allow = true;
    assert(!AcceptFocusedResume(68, false, ctrl));
    assert(!AcceptFocusedResume(67, true, ctrl));
    assert(!AcceptFocusedResume(67, false, noModifiers));
    assert(!AcceptFocusedResume(67, false, ctrlAndAlt));
    BeginCapture(hwnd);
    assert(!AcceptFocusedResume(67, false, ctrl));
    CancelCapture();
    assert(AcceptFocusedResume(67, false, ctrlAndBoundShift));

    g_separate = false;
    g_pause[0] = 68;
    assert(AcceptFocusedResume(68, false, noModifiers));
    // The analog tail of the same press cannot toggle back to Pause.
    g_fired.clear();
    Analog([](unsigned hid) { return hid == 68 ? 900 : 0; });
    assert(g_fired.empty());
    Analog([](unsigned) { return 0; });
    Analog([](unsigned hid) { return hid == 68 ? 900 : 0; });
    assert(g_fired.size() == 1 && g_fired.back() == Action::PauseToggle);
    Analog([](unsigned) { return 0; });
}

int main() {
    const auto hwnd = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, GetModuleHandleW(nullptr), nullptr);
    assert(hwnd);
    applicable.store([](Action) { return g_allow; });
    dispatch.store([](Action a) { g_fired.push_back(a); });

    // Nothing assigned: no analog reads, nothing swallowed.
    unsigned reads = 0;
    Analog([&](unsigned) { ++reads; return 0; });
    assert(reads == 0 && !NeedsAnalog());
    assert(!Digital(26, true) && !Digital(26, false) && g_fired.empty());

    // Block toggle on a gamepad-bound letter: analog press works although the
    // digital event never arrives (blocked by HallJoy or keyboard firmware).
    g_block = 26;
    assert(NeedsAnalog());
    Analog([](unsigned hid) { return hid == 26 ? 900 : 0; });
    assert(g_fired.size() == 1 && g_fired[0] == Action::BlockToggle);
    Analog([](unsigned) { return 0; });

    // Pause toggle and Block toggle on different keys in one engine.
    g_pause[0] = Make(65, kCtrl);
    assert(!Digital(224, true));
    assert(Digital(65, true));
    assert(g_fired.size() == 2 && g_fired[1] == Action::PauseToggle);
    assert(Digital(65, false) && !Digital(224, false));

    // Separate mode ignores the toggle slot.
    g_separate = true; g_pause[1] = 66; g_pause[2] = 67;
    assert(!Digital(224, true) && !Digital(65, true) && g_fired.size() == 2);
    assert(!Digital(65, false) && !Digital(224, false));
    assert(Digital(66, true) && g_fired.back() == Action::Pause);
    assert(Digital(66, false));

    // Not applicable (e.g. engine in transition): passes through, no command.
    g_allow = false;
    assert(!Digital(67, true) && !Digital(67, false));
    g_allow = true;

    // Explicit capture is reported to the owner window, analog included.
    BeginCapture(hwnd);
    assert(Capturing());
    Analog([](unsigned hid) { return hid == 20 ? 700 : 0; });
    MSG msg{};
    assert(PeekMessageW(&msg, hwnd, kCaptureMessage, kCaptureMessage, PM_REMOVE));
    assert(static_cast<unsigned>(msg.lParam) == 20 && !Capturing());
    Analog([](unsigned) { return 0; });
    BeginCapture(hwnd);
    assert(!Digital(41, true) && !Digital(41, false));
    assert(PeekMessageW(&msg, hwnd, kCaptureMessage, kCaptureMessage, PM_REMOVE));
    assert(static_cast<unsigned>(msg.lParam) == kCaptureCancelled);
    BeginCapture(hwnd); CancelCapture();
    assert(!Capturing() && !PeekMessageW(&msg, hwnd, kCaptureMessage, kCaptureMessage, PM_REMOVE));

    CheckDeferredResume();

    // Diagnostics classify only the configured Resume key and preserve dispatch.
    g_separate = true;
    g_pause[2] = Make(67, kCtrl);
    halljoy::pause_hotkey::state.store(halljoy::pause_hotkey::State::Paused);
    auto resume = ResumeKeyObservation::None;
    assert(!Digital(69, true, &resume) && resume == ResumeKeyObservation::None);
    assert(!Digital(69, false));
    assert(!Digital(67, true, &resume) && resume == ResumeKeyObservation::WrongModifiers);
    assert(!Digital(67, true, &resume) && resume == ResumeKeyObservation::AlreadyPressed);
    assert(!Digital(67, false));
    BeginCapture(hwnd);
    assert(!Digital(67, true, &resume) && resume == ResumeKeyObservation::Capture);
    assert(!Digital(67, false));
    CancelCapture();
    assert(!Digital(224, true));
    assert(Digital(67, true, &resume) && resume == ResumeKeyObservation::Matched);
    assert(Digital(67, false) && !Digital(224, false));
    halljoy::pause_hotkey::state.store(halljoy::pause_hotkey::State::Active);
    assert(!Digital(224, true));
    assert(!Digital(67, true, &resume) && resume == ResumeKeyObservation::NotApplicable);
    assert(!Digital(67, false) && !Digital(224, false));

    CheckFocusedResume(hwnd);
    applicable.store(nullptr); dispatch.store(nullptr);
    DestroyWindow(hwnd);
    std::cout << "SHORTCUTS_WINDOWS=PASS analog block toggle, chords, separate pause, applicability, capture messages, deferred Resume, focused Resume fallback\n";
    return 0;
}
