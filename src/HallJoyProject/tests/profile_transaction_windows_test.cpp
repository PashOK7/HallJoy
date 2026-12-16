// Runs only inside the simulator with an explicitly isolated data root.
#include "../HallJoy/app_paths.h"
#include "../HallJoy/global_profiles.h"
#include "../HallJoy/settings_ini.h"
#include "../HallJoy/settings.h"
#include "../HallJoy/profile_ini.h"
#include "../HallJoy/binding_actions.h"
#include "../HallJoy/key_settings.h"
#include "../HallJoy/keyboard_layout.h"
#include "../HallJoy/analog_host_client.h"
#include "../HallJoy/aula_hero84he_backend.h"
#include "../HallJoy/mg75_pro_backend.h"
#include "../HallJoy/bounded_ini.h"
#include "../HallJoy/ini_util.h"
#include "../HallJoy/profile_runtime_gate.h"
#include "../HallJoy/backend.h"
#include "../HallJoy/keyboard_profiles.h"
#include "../HallJoy/file_name_policy.h"
#include "tray_window_test.h"
#include "../HallJoy/windows_startup.h"
#include "game_profiles_test.h"
extern bool ProfilesPage_Test();
extern bool CustomPage_TestPrintTree();
#include <cmath>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <stdexcept>
#include <thread>

namespace fs = std::filesystem;
extern bool KeyboardSubpages_TestOverlayTextEditing();
extern int KeyboardSubpages_TestCurvePresetCreation();
extern bool KeyboardSubpages_TestLayoutEditor();
extern bool KeyboardSubpages_TestLayoutPicker();
extern bool KeyboardLayout_TestCatalogInventory();
extern bool KeySettingsPanel_TestHiddenControls();
extern bool KeyboardUI_TestPreviewDeselection();
extern bool KeyboardSubpages_TestGamepadTesterFrameSync();
#ifdef HALLJOY_DISABLE_MIDI
extern bool RemapPanel_TestGamepadOnly();
#else
extern bool MidiSettingsPage_TestInteractions(int& failedLine);
#endif
namespace {
void Check(bool value, const char* reason) { if (!value) throw std::runtime_error(reason); }
void Write(const fs::path& path, const std::string& value) {
    std::ofstream f(path, std::ios::binary | std::ios::trunc); f << value; f.close();
    Check(!f.fail(), "fixture write failed");
}
std::string Bytes(const fs::path& path) {
    std::ifstream f(path, std::ios::binary);
    Check(f.good(), "fixture read failed");
    return {std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>()};
}
}
bool HallJoy_RunProfileTransactionTests() {
    if (AppPaths_Mode() != AppDataMode::SimulatorOverride) return false;
    const fs::path root(AppPaths_DataRoot());
    std::ofstream result(root / "profile-test-result.txt");
    result << std::unitbuf;
    try {
        Check(!fs::exists(AppPaths_SettingsIni()) && !fs::exists(AppPaths_BindingsIni()), "test root is not fresh");
        fs::create_directories(AppPaths_LayoutsDir());
        Write(fs::path(AppPaths_LayoutsDir()) / "Oversized.ini", "[LayoutPreset]\nCount=2147483647\n");
        Write(fs::path(AppPaths_LayoutsDir()) / "Valid.ini", "[LayoutPreset]\nCount=1\nK0=7|0|0|42|40|D\n");
        const auto preciseFixture = root / "precise-layout.ini";
        Write(preciseFixture, "[LayoutPreset]\nCount=1\nK0=7|2|0|42|40|D\nY0=115\n");
        int exactY = -1;
        Check(KeyboardLayout_TestReadPresetY(preciseFixture.c_str(), 0, &exactY) && exactY == 115,
            "half-row precision layout did not load");
        Write(preciseFixture, "[LayoutPreset]\nCount=1\nK0=7|2|0|42|40|D\nY0=115junk\n");
        Check(!KeyboardLayout_TestReadPresetY(preciseFixture.c_str(), 0, &exactY), "invalid exact Y accepted");
        Write(preciseFixture, "[LayoutPreset]\nCount=1\nK0=7|2|0|42|40|D\n");
        Check(KeyboardLayout_TestReadPresetY(preciseFixture.c_str(), 0, &exactY) && exactY == 92,
            "legacy row coordinates changed");
        bool validLayout = false;
        for (int i=0; i<KeyboardLayout_GetPresetCount(); ++i) {
            const std::wstring name = KeyboardLayout_GetPresetName(i);
            Check(name != L"Oversized", "oversized layout accepted");
            validLayout |= name == L"Valid";
        }
        Check(validLayout, "valid layout lost alongside invalid file");
        result << "layout_bounds=PASS\n";

        const auto fixture = root / "fixture.ini";
        Bindings_SetAxisPlus(Axis::LX, 26);
        for (const auto& invalid : {std::string(), std::string("unrelated"), std::string("[Pad1_Axes]\nUnrelated=7\n"),
             std::string("[Pad1_Axes]\nLX_Plus=65543\n"),
             std::string("[Pad1_Axes]\nLX_Plus=-1\n"),
             std::string("[Pad1_Axes]\nLX_Plus=7junk\n"),
             std::string("[HallJoyPersistence]\nSchemaVersion=9\nKind=Bindings\n[Pad1_Axes]\nLX_Plus=7\n")}) {
            Write(fixture, invalid);
            Check(!Profile_LoadIni(fixture.c_str()), "invalid profile accepted");
            Check(Bindings_GetAxis(Axis::LX).plusHid() == 26, "failed load changed bindings");
        }
        std::string full = "[Pad1_Buttons]\nA=";
        for (unsigned i=1; i<halljoy::keycode::kCount; ++i) full += (i==1 ? "" : ",") + std::to_string(i);
        Write(fixture, full + "\n");
        Check(Profile_LoadIni(fixture.c_str()), "complete CSV rejected");
        for (unsigned i=1; i<halljoy::keycode::kCount; ++i)
            Check(Bindings_ButtonHasHid(GameButton::A, static_cast<uint16_t>(i)), "CSV truncated");
        result << "malformed_no_mutation=PASS csv_full_domain=PASS\n";

        Write(AppPaths_SettingsIni(), "[Main]\nPollingMs=20\nUIRefreshMs=200\nSparkRowLimit=3\nActiveGlobalProfile=Default\n");
        Write(AppPaths_BindingsIni(), "[Pad1_Axes]\nLX_Plus=7\n");
        const auto legacyBindings = Bytes(AppPaths_BindingsIni());
        Check(GlobalProfiles_Load(L"Default"), "legacy pair did not load");
        Check(Settings_GetSparkRowLimit()==3 && Bindings_GetAxis(Axis::LX).plusHid()==7, "legacy pair wrong");
        // Extra axis keys: kept in order, duplicates and out-of-range slots ignored.
        Write(AppPaths_BindingsIni(), "[Pad1_Axes]\nLX_Plus=7\nLX_Plus2=26\nLX_Plus3=7\nLX_Plus9=5\n");
        Check(GlobalProfiles_Load(L"Default"), "extra axis keys did not load");
        {
            const auto plus = Bindings_GetAxis(Axis::LX).plusHids;
            Check(plus[0]==7 && plus[1]==26 && plus[2]==0, "extra axis keys wrong order or duplicate kept");
        }
        Write(AppPaths_BindingsIni(), "[Pad1_Axes]\nLX_Plus=7\n");
        Check(GlobalProfiles_Load(L"Default"), "legacy pair reload failed");
        Check(Settings_GetPollingMs()==1 && Settings_GetUIRefreshMs()==1, "legacy timing still controls runtime");
        Settings_SetPollingMs(20); Settings_SetUIRefreshMs(200);
        Check(Settings_GetPollingMs()==1 && Settings_GetUIRefreshMs()==1, "timing setters still change cadence");
        Check(GlobalProfiles_Save(L"Default"), "bundle save failed");
        Check(Bytes(AppPaths_SettingsIni()).find("PollingMs=")==std::string::npos &&
            Bytes(AppPaths_SettingsIni()).find("UIRefreshMs=")==std::string::npos, "obsolete timing persisted");
        // Obsolete malformed values must not trigger recovery or reject a profile.
        Check(WritePrivateProfileStringW(L"Main",L"PollingMs",L"garbage",AppPaths_SettingsIni().c_str())!=FALSE,"obsolete fixture");
        Check(WritePrivateProfileStringW(L"Main",L"UIRefreshMs",L"-900",AppPaths_SettingsIni().c_str())!=FALSE,"obsolete fixture");
        Check(GlobalProfiles_Load(L"Default") && Settings_GetPollingMs()==1 && Settings_GetUIRefreshMs()==1,
            "obsolete malformed timing affected loading");
        result << "obsolete_timing_ignored=PASS legacy_and_bundle_and_setters\n";

        // Threshold-only keys survive bundles independently of their curve flag.
        Settings_SetButtonPressThreshold(.725f);
        KeyDeadzone thresholdOnly{};thresholdOnly.useUniqueButtonThreshold=true;
        thresholdOnly.buttonPressThreshold=.375f;
        KeySettings_Set(7,thresholdOnly);
        Check(GlobalProfiles_Save(L"ButtonThresholdFixture"),"threshold fixture save");
        Settings_SetButtonPressThreshold(.8f);KeySettings_ClearAll();
        Check(GlobalProfiles_Load(L"ButtonThresholdFixture"),"threshold fixture load");
        Check(Settings_GetButtonPressThreshold()==.725f &&
            !KeySettings_Get(7).useUnique && KeySettings_Get(7).useUniqueButtonThreshold &&
            KeySettings_Get(7).buttonPressThreshold==.375f,"threshold values or independent flag lost");
        const auto thresholdPath=GlobalProfiles_GetSettingsPath(L"ButtonThresholdFixture");
        Check(WritePrivateProfileStringW(L"Input",L"ButtonPressThreshold",L"junk",thresholdPath.c_str())!=FALSE,"bad threshold fixture");
        Check(!GlobalProfiles_Load(L"ButtonThresholdFixture") && Settings_GetButtonPressThreshold()==.725f &&
            KeySettings_Get(7).buttonPressThreshold==.375f,"bad threshold partially applied");
        Check(GlobalProfiles_Load(L"Default"),"restore default after threshold");
        Check(Settings_GetButtonPressThreshold()==.1f && !KeySettings_Get(7).useUniqueButtonThreshold,
            "legacy profile inherited prior threshold");
        Check(GlobalProfiles_Delete(L"ButtonThresholdFixture"),"threshold fixture cleanup");
        result << "button_threshold_bundle_independent_legacy_atomic=PASS\n";

        // Per-action curves keep stable action/pad identities and inactive data.
        auto splitKey=KeyDeadzone{};splitKey.useUnique=true;splitKey.separateBindingCurves=true;KeySettings_Set(4,splitKey);
        auto actionA=KeyDeadzone{};actionA.outputCap=.375f;
        auto actionB=KeyDeadzone{};actionB.outputCap=.875f;actionB.invert=true;
        KeySettings_SetBindingCurve(4,0,10,actionA);KeySettings_SetBindingCurve(4,1,10,actionB);
        Check(GlobalProfiles_Save(L"BindingCurveFixture"),"binding curve fixture save");
        KeySettings_ClearAll();Check(GlobalProfiles_Load(L"BindingCurveFixture"),"binding curve fixture load");
        KeyDeadzone loaded{};
        Check(KeySettings_Get(4).separateBindingCurves && KeySettings_GetBindingCurve(4,0,10,loaded) && loaded.outputCap==.375f,
            "binding curve first action lost");
        Check(KeySettings_GetBindingCurve(4,1,10,loaded) && loaded.outputCap==.875f && loaded.invert,
            "binding curve pad identity lost");
        const auto bindingCurvePath=GlobalProfiles_GetSettingsPath(L"BindingCurveFixture");
        Check(WritePrivateProfileStringW(L"BindingCurves",L"4_1_25",L"0,1,80,900,0,1000,380,330,680,660,1000,1000",bindingCurvePath.c_str())!=FALSE,"bad action fixture");
        Check(!GlobalProfiles_Load(L"BindingCurveFixture") && KeySettings_GetBindingCurve(4,1,10,loaded) && loaded.outputCap==.875f,
            "invalid binding identity partially applied");
        Check(GlobalProfiles_Load(L"Default") && KeySettings_CaptureBindingCurves()->empty() && !KeySettings_Get(4).separateBindingCurves,
            "legacy profile retained action curves");
        Check(GlobalProfiles_Delete(L"BindingCurveFixture"),"binding fixture cleanup");
        result << "binding_curves_bundle_identity_legacy_atomic=PASS\n";

        Check(halljoy::ini::HasBundle(AppPaths_SettingsIni().c_str()), "bundle marker missing");
        Check(Bytes(AppPaths_BindingsIni())==legacyBindings, "legacy bindings changed");
        Check(fs::exists(AppPaths_SettingsIni()+L".pre-bundle.bak"), "legacy settings backup missing");
        Check(GlobalProfiles_Save(L"A"), "A save failed");
        Settings_SetSparkRowLimit(7); Bindings_SetAxisPlus(Axis::LX, 26);
        KeyDeadzone unique{}; unique.useUnique=true; unique.low=0.2f;
        KeySettings_Set(halljoy::keycode::kFn, unique);
        Check(GlobalProfiles_Save(L"B"), "B save failed");
        Check(GlobalProfiles_Load(L"Default"), "bundle reload failed");
        Check(Settings_GetSparkRowLimit()==3 && Bindings_GetAxis(Axis::LX).plusHid()==7, "bundle reload mixed");
        Check(GlobalProfiles_Switch(L"A"), "switch A failed");
        Write(GlobalProfiles_GetSettingsPath(L"Missing"), "[Main]\nPollingMs=5\n");
        Check(!GlobalProfiles_Switch(L"Missing"), "incomplete profile switched");
        Write(GlobalProfiles_GetSettingsPath(L"InvalidSettings"), "[Main]\nPollingMs=3\nVirtualGamepads=garbage\n");
        Write(GlobalProfiles_GetBindingsPath(L"InvalidSettings"), "[Pad1_Axes]\nLX_Plus=7\n");
        Check(!GlobalProfiles_Switch(L"InvalidSettings"), "malformed numeric settings switched");
        Check(GlobalProfiles_GetActiveName()==L"A" && Settings_GetSparkRowLimit()==3, "failed switch changed active state");
        Check(!GlobalProfiles_Delete(L"A"), "active profile deleted");
        HANDLE locked = CreateFileW(AppPaths_SettingsIni().c_str(), GENERIC_READ, FILE_SHARE_READ,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        Check(locked!=INVALID_HANDLE_VALUE, "lock fixture failed");
        const bool switchedWhileLocked = GlobalProfiles_Switch(L"B");
        CloseHandle(locked);
        Check(!switchedWhileLocked && GlobalProfiles_GetActiveName()==L"A", "marker failure switched profile");
        Check(!GlobalProfiles_Delete(L"A"), "active profile deleted after failed switch");
        Check(GlobalProfiles_Switch(L"B"), "switch B failed");
        Check(Settings_GetSparkRowLimit()==7 && Bindings_GetAxis(Axis::LX).plusHid()==26 &&
            KeySettings_Get(halljoy::keycode::kFn).useUnique, "B not applied completely");
        result << "legacy_migration=PASS switch_failure=PASS delete_guard=PASS\n";

        std::atomic<bool> stop{false}, mixed{false};
        std::atomic<unsigned> reads{0};
        std::thread reader([&] {
            while (!stop.load()) {
                halljoy::profile_runtime::ReadLease lease;
                if (!lease) continue;
                const auto poll = Settings_GetSparkRowLimit();
                const auto key = Bindings_GetAxis(Axis::LX).plusHid();
                if (!((poll==3 && key==7) || (poll==7 && key==26))) mixed = true;
                ++reads;
            }
        });
        bool loadsOk = true;
        for (int i=0; i<100; ++i) loadsOk &= GlobalProfiles_Load(i%2 ? L"B" : L"A");
        stop = true; reader.join();
        Check(loadsOk && !mixed && reads>0, "concurrent consumer observed a partial profile");
        result << "concurrent_profile_loads=100 mixed=0 PASS\n";
        const auto committed = Bytes(GlobalProfiles_GetSettingsPath(L"B"));
        for (const auto stage : {HallJoyPersistence::SaveStage::Prepare, HallJoyPersistence::SaveStage::Write,
             HallJoyPersistence::SaveStage::Flush, HallJoyPersistence::SaveStage::Validate, HallJoyPersistence::SaveStage::Replace}) {
            Settings_SetSparkRowLimit(2); Bindings_SetAxisPlus(Axis::LX, 4);
            IniUtil_TestSetFailureStage(stage);
            const bool saved = GlobalProfiles_Save(L"B");
            IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::None);
            Check(!saved && Bytes(GlobalProfiles_GetSettingsPath(L"B"))==committed, "failed save changed bundle");
            Check(GlobalProfiles_Load(L"B"), "reload after fault failed");
            Check(Settings_GetSparkRowLimit()==7 && Bindings_GetAxis(Axis::LX).plusHid()==26, "pair mixed after fault");
        }
        for (const auto& entry : fs::recursive_directory_iterator(root))
            Check(entry.path().filename().wstring().find(L".halljoy-new-")==std::wstring::npos, "temporary file survived");
        Check(Backend_FileOnlyTestForbiddenInitAttempts() == 0,
            "file-only profile test reached Backend_Init");
        // Real production serializers + loaders, with values deliberately
        // different from defaults. A successful write alone proves nothing.
        struct FloatField { void (*set)(float); float (*get)(); float value; };
        const FloatField floats[] = {
            {Settings_SetInputDeadzoneLow, Settings_GetInputDeadzoneLow, .15f},
            {Settings_SetInputDeadzoneHigh, Settings_GetInputDeadzoneHigh, .85f},
            {Settings_SetInputAntiDeadzone, Settings_GetInputAntiDeadzone, .12f},
            {Settings_SetInputOutputCap, Settings_GetInputOutputCap, .88f},
            {Settings_SetInputBezierCp1X, Settings_GetInputBezierCp1X, .31f},
            {Settings_SetInputBezierCp1Y, Settings_GetInputBezierCp1Y, .24f},
            {Settings_SetInputBezierCp2X, Settings_GetInputBezierCp2X, .72f},
            {Settings_SetInputBezierCp2Y, Settings_GetInputBezierCp2Y, .79f},
            {Settings_SetInputBezierCp1W, Settings_GetInputBezierCp1W, .43f},
            {Settings_SetInputBezierCp2W, Settings_GetInputBezierCp2W, .67f},
            {Settings_SetLastKeyPrioritySensitivity, Settings_GetLastKeyPrioritySensitivity, .29f},
        };
        for (const auto& field : floats) field.set(field.value);
        Settings_SetSnappyJoystick(true); Settings_SetLastKeyPriority(true);
        Settings_SetBlockBoundKeys(true); Settings_SetInputInvert(true);
        Settings_SetInputCurveMode(0); Settings_SetSparkPollMode(2); Settings_SetSparkRowLimit(7);
        KeyDeadzone perKey{};
        perKey.useUnique = true; perKey.invert = true; perKey.curveMode = 1;
        perKey.low = .17f; perKey.high = .83f; perKey.antiDeadzone = .11f; perKey.outputCap = .89f;
        perKey.cp1_x = .30f; perKey.cp1_y = .27f; perKey.cp2_x = .69f; perKey.cp2_y = .74f;
        perKey.cp1_w = .36f; perKey.cp2_w = .64f;
        KeySettings_Set(4, perKey); KeySettings_Set(halljoy::keycode::kFn, perKey);
        KeySettings_Set(halljoy::wooting_physical::kRightFn, perKey);
        Bindings_SetTriggerForPad(3,Trigger::LT,halljoy::wooting_physical::kLeftSpace);
        Bindings_SetTriggerForPad(3,Trigger::RT,halljoy::wooting_physical::kRightSpace);
        BindingActions_AppendForPad(3, BindAction::Trigger_LT, 5);
        BindingActions_AppendForPad(3, BindAction::Trigger_RT, 6);
        BindAction copiedTrigger{};
        Check(BindingActions_TryGetByHidForPad(3, 5, copiedTrigger) && copiedTrigger == BindAction::Trigger_LT,
            "appended trigger not visible to action lookup");
        Check(GlobalProfiles_Save(L"ConfigurationRoundtrip"), "configuration write failed");
        Settings_SetDiagnosticLogging(true);
        Check(GlobalProfiles_Load(L"A"), "reset before roundtrip failed");
        Check(Settings_GetDiagnosticLogging(), "gameplay profile changed diagnostic preference");
        const auto obsoleteFallback = root / "obsolete-fallback.ini";
        Check(SettingsIni_Save(obsoleteFallback.c_str()), "settings without digital fallback did not save");
        for (const auto* value : {L"1", L"invalid"}) {
            Check(WritePrivateProfileStringW(L"Main", L"DigitalFallbackInput", value,
                obsoleteFallback.c_str()) != 0, "obsolete setting fixture failed");
            Check(SettingsIni_Load(obsoleteFallback.c_str()), "obsolete emulation setting was not ignored");
        }
        result << "obsolete_digital_emulation_setting_ignored=PASS\n";

        const auto loggingSettings = (root / L"logging-settings.ini").wstring();
        Check(SettingsIni_Save(loggingSettings.c_str()), "logging preference save failed");
        Settings_SetDiagnosticLogging(false);
        Check(SettingsIni_Load(loggingSettings.c_str()) && Settings_GetDiagnosticLogging(), "logging preference true did not roundtrip");
        Settings_SetDiagnosticLogging(false);
        Check(SettingsIni_Save(loggingSettings.c_str()), "logging disabled save failed");
        Settings_SetDiagnosticLogging(true);
        Check(SettingsIni_Load(loggingSettings.c_str()) && !Settings_GetDiagnosticLogging(), "logging preference false did not roundtrip");
        Check(WritePrivateProfileStringW(L"Main",L"DiagnosticLogging",nullptr,loggingSettings.c_str()) != 0, "remove optional preference failed");
        Settings_SetDiagnosticLogging(true);
        Check(SettingsIni_Load(loggingSettings.c_str()) && !Settings_GetDiagnosticLogging(), "pre-upgrade settings must load with logging off");
        Check(WritePrivateProfileStringW(L"Main",L"DiagnosticLogging",L"invalid",loggingSettings.c_str()) != 0, "invalid preference fixture failed");
        Check(!SettingsIni_Load(loggingSettings.c_str()), "invalid optional preference accepted");
        const auto blockSettings = (root / L"block-shortcut-settings.ini").wstring();
        const UINT shortcut = ((MOD_CONTROL | MOD_SHIFT) << 8) | 65u; // Ctrl+Shift+F8 (HID usage)
        Settings_SetBlockKeysAllowAltTab(false); Settings_SetBlockKeysHotkey(shortcut);
        Check(GlobalProfiles_Load(L"A"), "block preference profile fixture failed");
        Check(!Settings_GetBlockKeysAllowAltTab() && Settings_GetBlockKeysHotkey() == shortcut,
            "gameplay profile overwrote global block preferences");
        Check(SettingsIni_Save(blockSettings.c_str()), "block preferences save failed");
        const UINT midiShortcut = (MOD_CONTROL << 8) | 66u; // Ctrl+F9 (HID usage)
        halljoy::midi::blockKeysAllowAltTab.store(false);
        halljoy::midi::blockKeysShortcut.store(midiShortcut);
        Check(SettingsIni_SaveWindow(blockSettings.c_str()), "MIDI block preferences window save failed");
        halljoy::midi::blockKeysAllowAltTab.store(true);
        halljoy::midi::blockKeysShortcut.store(0);
        Settings_SetBlockKeysAllowAltTab(true); Settings_SetBlockKeysHotkey(0);
        Check(SettingsIni_Load(blockSettings.c_str()) && !Settings_GetBlockKeysAllowAltTab() &&
            Settings_GetBlockKeysHotkey() == shortcut, "block preferences failed roundtrip");
        Check(!halljoy::midi::blockKeysAllowAltTab.load() &&
              halljoy::midi::blockKeysShortcut.load() == midiShortcut, "MIDI preferences failed roundtrip");
        Check(WritePrivateProfileStringW(L"Window", L"MidiBlockKeysAllowAltTab", nullptr, blockSettings.c_str()) != 0 &&
              WritePrivateProfileStringW(L"Window", L"MidiBlockKeysShortcut", nullptr, blockSettings.c_str()) != 0,
              "remove MIDI preferences failed");
        Check(WritePrivateProfileStringW(L"Main", L"BlockKeysAllowAltTab", nullptr, blockSettings.c_str()) != 0, "remove Alt preference failed");
        Check(WritePrivateProfileStringW(L"Main", L"BlockKeysShortcut", nullptr, blockSettings.c_str()) != 0, "remove shortcut preference failed");
        Check(SettingsIni_Load(blockSettings.c_str()) && Settings_GetBlockKeysAllowAltTab() &&
            !Settings_GetBlockKeysHotkey(), "legacy block defaults failed");
        Check(halljoy::midi::blockKeysAllowAltTab.load() && !halljoy::midi::blockKeysShortcut.load(),
            "legacy MIDI block preferences did not get defaults");
        // Pre-update settings stored a virtual-key chord; it migrates to the
        // same physical key (VK_F8 -> HID F8) with the same modifiers.
        Check(WritePrivateProfileStringW(L"Main", L"BlockKeysHotkey",
            std::to_wstring(((MOD_CONTROL | MOD_SHIFT) << 8) | VK_F8).c_str(), blockSettings.c_str()) != 0,
            "legacy shortcut fixture failed");
        Check(SettingsIni_Load(blockSettings.c_str()) && Settings_GetBlockKeysHotkey() == shortcut,
            "legacy virtual-key shortcut did not migrate");
        Check(WritePrivateProfileStringW(L"Main", L"BlockKeysHotkey", nullptr, blockSettings.c_str()) != 0, "remove legacy shortcut failed");
        for (const wchar_t* invalid : {L"3", L"4096", L"invalid", L"1248"}) {
            Check(WritePrivateProfileStringW(L"Main", L"BlockKeysShortcut", invalid, blockSettings.c_str()) != 0, "invalid shortcut fixture failed");
            Settings_SetBlockKeysHotkey(shortcut);
            Check(!SettingsIni_Load(blockSettings.c_str()) && Settings_GetBlockKeysHotkey() == shortcut,
                "invalid shortcut accepted or changed settings");
        }
        Settings_SetBlockKeysHotkey(0);
        Check(GlobalProfiles_Load(L"ConfigurationRoundtrip"), "configuration read failed");
        for (const auto& field : floats)
            Check(std::fabs(field.get() - field.value) < .0006f, "configuration numeric field lost");
        Check(Settings_GetSnappyJoystick() && Settings_GetLastKeyPriority() && Settings_GetBlockBoundKeys() &&
            Settings_GetInputInvert() && Settings_GetInputCurveMode() == 0 &&
            Settings_GetSparkPollMode() == 2 && Settings_GetSparkRowLimit() == 7, "configuration toggle/mode lost");
        const auto checkCurve = [&](const KeyDeadzone& value) {
            Check(value.useUnique == perKey.useUnique && value.invert == perKey.invert && value.curveMode == perKey.curveMode,
                "curve flags lost");
            for (auto member : {&KeyDeadzone::low, &KeyDeadzone::high, &KeyDeadzone::antiDeadzone,
                &KeyDeadzone::outputCap, &KeyDeadzone::cp1_x, &KeyDeadzone::cp1_y, &KeyDeadzone::cp2_x,
                &KeyDeadzone::cp2_y, &KeyDeadzone::cp1_w, &KeyDeadzone::cp2_w})
                Check(std::fabs(value.*member - perKey.*member) < .0006f, "curve numeric field lost");
        };
        checkCurve(KeySettings_Get(4)); checkCurve(KeySettings_Get(halljoy::keycode::kFn));
        checkCurve(KeySettings_Get(halljoy::wooting_physical::kRightFn));
        const AxisKeys savedLeft{halljoy::wooting_physical::kLeftSpace, 5};
        const AxisKeys savedRight{halljoy::wooting_physical::kRightSpace, 6};
        Check(Bindings_GetTriggerKeysForPad(3, Trigger::LT) == savedLeft &&
            Bindings_GetTriggerKeysForPad(3, Trigger::RT) == savedRight,
            "multiple trigger bindings did not survive profile roundtrip");

        BindingsSnapshot triggerSnapshot{}, preparedTriggers{};
        Bindings_Capture(triggerSnapshot);
        const auto triggerExport = root / L"trigger-bindings-export.ini";
        Check(SettingsIni_Save(triggerExport.c_str()) &&
            Profile_WriteBindingsSnapshot(triggerExport.c_str(), triggerSnapshot) &&
            Profile_PrepareIni(triggerExport.c_str(), preparedTriggers) &&
            preparedTriggers.triggers[3][0] == savedLeft && preparedTriggers.triggers[3][1] == savedRight,
            "multiple trigger bindings did not survive export roundtrip");
        Check(WritePrivateProfileStringW(L"Pad4_Triggers", L"LT2", L"invalid", triggerExport.c_str()) &&
            !Profile_PrepareIni(triggerExport.c_str(), preparedTriggers) &&
            preparedTriggers.triggers[3][0] == savedLeft,
            "malformed added trigger binding accepted or changed the snapshot");

        const auto appBindings = root / L"trigger-bindings.ini";
        Check(Profile_SaveIni(appBindings.c_str()) &&
            Profile_PrepareIni(appBindings.c_str(), preparedTriggers) &&
            preparedTriggers.triggers[3][0] == savedLeft && preparedTriggers.triggers[3][1] == savedRight,
            "multiple trigger bindings did not survive application bindings save");

        BindingActions_RemoveFromPad(3, BindAction::Trigger_LT, 5);
        BindingActions_ApplyForPad(3, BindAction::Trigger_RT, 7);
        Check(Bindings_GetTriggerKeysForPad(3, Trigger::LT) == AxisKeys{savedLeft[0]} &&
            Bindings_GetTriggerKeysForPad(3, Trigger::RT) == AxisKeys{7},
            "trigger single removal or replacement affected the wrong keys");
        const auto legacyTriggers = root / L"legacy-triggers.ini";
        Write(legacyTriggers, "[Pad4_Triggers]\nLT=4\nRT=8\n");
        Check(Profile_PrepareIni(legacyTriggers.c_str(), preparedTriggers) &&
            preparedTriggers.triggers[3][0] == AxisKeys{4} && preparedTriggers.triggers[3][1] == AxisKeys{8},
            "legacy trigger profile did not load as single-key bindings");
        Bindings_Apply(triggerSnapshot);
        result << "trigger_multikey_append_replace_remove_persistence=PASS\n";

        const auto rx = BindAction::Axis_RX_Plus;
        BindingActions_ApplyForPad(3, rx, 7);
        BindingActions_AppendForPad(3, rx, 9, true);
        BindingActions_AppendForPad(3, rx, 10);
        BindingActions_AppendForPad(3, rx, 11, true);
        const auto ry = BindAction::Axis_RY_Plus;
        Bindings_SetAxisPlusForPad(3, Axis::RY, 0);
        BindingActions_AppendForPad(3, ry, 14); // Explicit standalone key, no Ctrl seed.
        const auto checkCompound = [&](const BindingsSnapshot& restored) {
            const auto& binding = restored.axes[3][static_cast<unsigned>(Axis::RX)];
            const auto& standalone = restored.axes[3][static_cast<unsigned>(Axis::RY)];
            return binding.plusHids == AxisKeys{7, 9, 10, 11} && binding.plusCompound == 0b1011 &&
                standalone.plusHids == AxisKeys{14} && standalone.plusCompound == 0;
        };
        BindingsSnapshot compoundSnapshot{}, restoredCompound{};
        Bindings_Capture(compoundSnapshot);
        const auto compoundExport = root / L"compound-export.ini";
        Check(SettingsIni_Save(compoundExport.c_str()) &&
            Profile_WriteBindingsSnapshot(compoundExport.c_str(), compoundSnapshot) &&
            Profile_PrepareIni(compoundExport.c_str(), restoredCompound) && checkCompound(restoredCompound),
            "compound stick membership did not survive profile export");
        Check(WritePrivateProfileStringW(L"Pad4_Axes", L"RX_Plus_Compound", L"16", compoundExport.c_str()) &&
            !Profile_PrepareIni(compoundExport.c_str(), restoredCompound) && checkCompound(restoredCompound),
            "compound mask referencing an empty slot was accepted or changed the snapshot");
        const auto compoundBindings = root / L"compound-bindings.ini";
        Check(Profile_SaveIni(compoundBindings.c_str()) &&
            Profile_PrepareIni(compoundBindings.c_str(), restoredCompound) && checkCompound(restoredCompound),
            "compound stick membership did not survive application bindings save");
        Bindings_Apply(triggerSnapshot);
        result << "compound_stick_profile_roundtrip=PASS\n";
        const auto curvePath = fs::path(AppPaths_CurvePresetsDir()) / L"Roundtrip.ini";
        fs::create_directories(curvePath.parent_path());
        Check(KeyboardProfiles::SavePreset(curvePath.wstring(), perKey), "curve preset write failed");
        KeyDeadzone reloadedCurve{};
        Check(KeyboardProfiles::LoadPreset(curvePath.wstring(), reloadedCurve), "curve preset read failed");
        checkCurve(reloadedCurve);
        Check(KeyboardProfiles::CreatePreset(L"Curve Creation Probe", perKey), "curve preset create failed");
        Check(KeyboardProfiles::CreatePreset(L"Curve Creation Probe", perKey), "curve preset duplicate-name create failed");
        std::wstring aliasedName = L"Curve Alias Probe";
        std::wstring aliasedPath;
        Check(FileNamePolicy_MakeUniqueChildPath(AppPaths_CurvePresetsDir(), aliasedName,
            L".ini", aliasedName, aliasedPath) && aliasedName == L"Curve Alias Probe" &&
            fs::path(aliasedPath).stem() == aliasedName,
            "curve preset filename selection erased its aliased input");
        std::vector<KeyboardProfiles::ProfileInfo> createdCurves;
        KeyboardProfiles::RefreshList(createdCurves);
        Check(std::any_of(createdCurves.begin(), createdCurves.end(), [](const auto& preset) {
            return preset.name == L"Curve Creation Probe";
        }) && std::any_of(createdCurves.begin(), createdCurves.end(), [](const auto& preset) {
            return preset.name == L"Curve Creation Probe (1)";
        }), "curve preset unique-name selection failed");
        for (const auto& created : createdCurves) {
            if (created.name == L"Curve Creation Probe" || created.name == L"Curve Creation Probe (1)") {
                KeyDeadzone stored{};
                Check(KeyboardProfiles::LoadPreset(created.path, stored), "new curve preset could not be reloaded");
                checkCurve(stored);
            }
        }
        result << "curve_preset_create_collision_alias=PASS\n";
        result << "configuration_nondefault_roundtrip=PASS per_key_and_extended=PASS curve_preset=PASS\n";
        const auto windowFile = root / "window-roundtrip.ini";
        Check(SettingsIni_Save(windowFile.c_str()), "window base fixture failed");
        const auto nonWindow = [&]() {
            std::wstring contents;
            wchar_t sections[32768]{};
            Check(GetPrivateProfileSectionNamesW(sections, 32768, windowFile.c_str()) < 32766, "sections truncated");
            for (const wchar_t* section = sections; *section; section += wcslen(section) + 1) {
                if (_wcsicmp(section, L"Window") == 0) continue;
                wchar_t values[32768]{};
                DWORD size = GetPrivateProfileSectionW(section, values, 32768, windowFile.c_str());
                Check(size < 32766, "section truncated");
                contents.append(section).push_back(L'\0');
                contents.append(values, size);
            }
            return contents;
        };
        const auto unrelated = nonWindow();
        Settings_SetSparkRowLimit(6); // Different active profile values must not leak.
        Settings_SetMainWindowWidthPx(920); Settings_SetMainWindowHeightPx(710);
        Settings_SetMainWindowPosXPx(-1400); Settings_SetMainWindowPosYPx(-750);
        Settings_SetMainWindowPlacementMeta(2, 144, true);
        Settings_SetMinimizeToTray(true); Settings_SetCloseToTray(true);
        const unsigned pauseChord = (MOD_CONTROL << 8) | 26u;
        Settings_SetPauseSeparate(true); Settings_SetPauseShortcut(1, pauseChord); Settings_SetPauseShortcut(2, 27);
        Check(SettingsIni_SaveWindow(windowFile.c_str()), "window-only save failed");
        Check(nonWindow() == unrelated, "window-only update changed profile/layout/logging sections");
        Settings_SetMainWindowPlacementMeta(0, 0, false);
        Settings_SetMinimizeToTray(false); Settings_SetCloseToTray(false);
        Settings_SetMainWindowPosXPx(0);
        Settings_SetPauseSeparate(false); Settings_SetPauseShortcut(1, 0); Settings_SetPauseShortcut(2, 0);
        Check(SettingsIni_Load(windowFile.c_str()), "window roundtrip load failed");
        Check(Settings_GetMinimizeToTray() && Settings_GetCloseToTray(), "tray preferences did not roundtrip");
        Check(Settings_GetPauseSeparate() && Settings_GetPauseShortcut(1) == pauseChord &&
            Settings_GetPauseShortcut(2) == 27, "pause shortcuts did not roundtrip");
        // Pre-update single-key value (three bytes + separate flag) migrates.
        {
            const auto legacyFile = root / "pause-legacy.ini";
            Check(SettingsIni_Save(legacyFile.c_str()), "legacy pause fixture failed");
            for (const wchar_t* key : {L"PauseShortcutToggle", L"PauseShortcutPause", L"PauseShortcutResume", L"PauseSeparate"})
                Check(WritePrivateProfileStringW(L"Window", key, nullptr, legacyFile.c_str()) != 0, "remove pause key failed");
            Check(WritePrivateProfileStringW(L"Window", L"PauseHotkeys",
                std::to_wstring((1u<<24)|(26u<<8)|(27u<<16)).c_str(), legacyFile.c_str()) != 0, "legacy pause value failed");
            Check(SettingsIni_Load(legacyFile.c_str()) && Settings_GetPauseSeparate() &&
                Settings_GetPauseShortcut(1) == 26 && Settings_GetPauseShortcut(2) == 27 &&
                Settings_GetPauseShortcut(0) == 0, "legacy pause shortcuts did not migrate");
            Check(SettingsIni_Load(windowFile.c_str()), "window reload failed");
        }
        Settings_SetPauseShortcut(1, 30);
        Settings_SetMinimizeToTray(false); Settings_SetCloseToTray(false);
        Check(Settings_GetMainWindowWidthPx() == 920 && Settings_GetMainWindowHeightPx() == 710 &&
            Settings_GetMainWindowPosXPx() == -1400 && Settings_GetMainWindowPosYPx() == -750 &&
            Settings_GetMainWindowPlacementVersion() == 2 && Settings_GetMainWindowDpi() == 144 &&
            Settings_GetMainWindowMaximized(), "window fields did not roundtrip");
        Check(SettingsIni_LoadProfile(windowFile.c_str()) && Settings_GetMainWindowPosXPx() == -1400 &&
            Settings_GetMainWindowMaximized(), "profile load changed global window geometry");
        Check(!Settings_GetMinimizeToTray() && !Settings_GetCloseToTray(), "input profile changed application tray preferences");
        Check(Settings_GetPauseShortcut(1)==30, "input profile changed global pause shortcuts");
        const auto windowBeforeFault = Bytes(windowFile);
        Settings_SetMainWindowPosXPx(-1300);
        IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::Replace);
        Check(!SettingsIni_SaveWindow(windowFile.c_str()), "window commit fault accepted");
        IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::None);
        Check(Bytes(windowFile) == windowBeforeFault, "failed window save damaged base file");
        const auto missingWindow = root / "missing-window.ini";
        Check(!SettingsIni_SaveWindow(missingWindow.c_str()) && !fs::exists(missingWindow), "window-only save created an incomplete base");
        // Layout-only save (named profile active): only [KeyboardLayout] changes
        // and "Automatic layout" survives a reload of the base file.
        {
            const auto sectionsExcept = [&](const wchar_t* skip) {
                std::wstring contents;
                wchar_t sections[32768]{};
                GetPrivateProfileSectionNamesW(sections, 32768, windowFile.c_str());
                for (const wchar_t* section = sections; *section; section += wcslen(section) + 1) {
                    if (_wcsicmp(section, skip) == 0) continue;
                    wchar_t values[32768]{};
                    const DWORD size = GetPrivateProfileSectionW(section, values, 32768, windowFile.c_str());
                    contents.append(section).push_back(L'\0');
                    contents.append(values, size);
                }
                return contents;
            };
            const bool automaticBefore = KeyboardLayout_GetAutomatic();
            KeyboardLayout_SetAutomatic(false);
            Check(SettingsIni_SaveLayout(windowFile.c_str()), "layout-only save (off) failed");
            const auto otherSections = sectionsExcept(L"KeyboardLayout");
            KeyboardLayout_SetAutomatic(true);
            Check(SettingsIni_SaveLayout(windowFile.c_str()), "layout-only save (on) failed");
            Check(sectionsExcept(L"KeyboardLayout") == otherSections, "layout-only update changed other sections");
            wchar_t automatic[8]{};
            GetPrivateProfileStringW(L"KeyboardLayout", L"Automatic", L"", automatic, 8, windowFile.c_str());
            Check(wcscmp(automatic, L"1") == 0, "automatic layout flag not written");
            KeyboardLayout_SetAutomatic(false);
            Check(KeyboardLayout_LoadFromIni(windowFile.c_str()) && KeyboardLayout_GetAutomatic(),
                "automatic layout did not survive a reload");
            const auto layoutBeforeFault = Bytes(windowFile);
            KeyboardLayout_SetAutomatic(false);
            IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::Replace);
            Check(!SettingsIni_SaveLayout(windowFile.c_str()), "layout commit fault accepted");
            IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::None);
            Check(Bytes(windowFile) == layoutBeforeFault, "failed layout save damaged base file");
            const auto missingLayout = root / "missing-layout.ini";
            Check(!SettingsIni_SaveLayout(missingLayout.c_str()) && !fs::exists(missingLayout),
                "layout-only save created an incomplete base");
            KeyboardLayout_SetAutomatic(automaticBefore);
        }
        result << "window_roundtrip_and_profile_isolation=PASS window_atomic_failure=PASS layout_base_save=PASS\n";
        Check(halljoy::tray::test::Run(), "tray lifecycle failed");
        result << "tray_lifecycle=PASS shell_failure_restart_restore_maximized private_desktop=PASS\n";
        {
            using namespace halljoy::windows_startup;
            const auto tempKey = L"Software\\HallJoyStartupTest-" +
                std::to_wstring(GetCurrentProcessId()) + L"-" + std::to_wstring(GetTickCount64());
            struct TestRegistry {
                const std::wstring& name;
                HKEY root = nullptr;
                ~TestRegistry() {
                    if (root) { RegCloseKey(root); RegDeleteTreeW(HKEY_CURRENT_USER, name.c_str()); }
                }
            } isolated{tempKey};
            Check(RegCreateKeyExW(HKEY_CURRENT_USER, tempKey.c_str(), 0, nullptr, 0,
                KEY_READ | KEY_WRITE, nullptr, &isolated.root, nullptr) == ERROR_SUCCESS, "isolated autorun key");
            const auto command = Command(L"C:\\Program Files\\HallJoy\\HallJoy.exe");
            const auto other = Command(L"D:\\Portable HallJoy\\HallJoy.exe");
            Check(command == LR"("C:\Program Files\HallJoy\HallJoy.exe" --windows-startup)",
                "autorun command quoting");
            Check(!Registered(isolated.root, command) && Command(std::wstring(260, L'a')).empty(),
                "autorun defaults or length check");
            Check(Set(isolated.root, command, true) == ERROR_SUCCESS && Registered(isolated.root, command),
                "enable autorun");
            Check(Set(isolated.root, other, false) == ERROR_SUCCESS && Registered(isolated.root, command),
                "another copy removed autorun");
            Check(Set(isolated.root, other, true) == ERROR_SUCCESS &&
                Registered(isolated.root, other) && !Registered(isolated.root, command), "retarget autorun");
            Check(Set(isolated.root, other, false) == ERROR_SUCCESS && !Registered(isolated.root, other),
                "disable autorun");
        }
        result << "windows_startup_registration=PASS quoted_path enable retarget disable isolated_registry=1\n";
        Check(KeyboardSubpages_TestOverlayTextEditing(), "overlay edit production event test failed");
        result << "overlay_edit_production_events=PASS private_desktop=PASS\n";
        const int curvePresetStage = KeyboardSubpages_TestCurvePresetCreation();
        result << "curve_preset_ui_stage=" << curvePresetStage << "\n";
        Check(curvePresetStage == 0, "curve preset create UI event test failed");
        result << "curve_preset_creation_ui=PASS\n";
        KeyboardLayout_SetPresetIndex(0);
        KeyboardLayout_SetOverlayPresetIndex(-1);
        Check(KeyboardLayout_GetOverlaySnapshot() == KeyboardLayout_GetSnapshot(), "overlay default does not follow main");
        KeyboardLayout_SetPresetIndex(1);
        Check(KeyboardLayout_GetOverlaySnapshot() == KeyboardLayout_GetSnapshot(), "follow did not track layout change");
        int disposable = -1, selected = -1;
        Check(KeyboardLayout_CreatePreset(L"Overlay Test A", &disposable), "test layout A failed");
        Check(KeyboardLayout_CreatePreset(L"Overlay Test B", &selected), "test layout B failed");
        KeyboardLayout_SetPresetIndex(0);
        const auto mainLayout = KeyboardLayout_GetSnapshot();
        KeyboardLayout_SetOverlayPresetIndex(selected);
        const auto originalOverlay = KeyboardLayout_GetOverlaySnapshot();
        Check(originalOverlay != mainLayout, "independent overlay snapshot missing");
        std::vector<KeyDef> layoutKeys; std::vector<std::wstring> layoutLabels;
        bool uniform = false; int uniformGap = 0;
        Check(KeyboardLayout_GetPresetSnapshot(selected, layoutKeys, layoutLabels, &uniform, &uniformGap), "snapshot read failed");
        layoutLabels[0] = L"Overlay-only label";
        layoutKeys[0].x += 3;
        layoutKeys[0].y = KeyboardLayout_KeyY(layoutKeys[0]) + 23;
        Check(KeyboardLayout_StorePresetSnapshot(selected, layoutKeys, layoutLabels, true, true, 11), "overlay layout save failed");
        const auto changedOverlay = KeyboardLayout_GetOverlaySnapshot();
        Check(changedOverlay != originalOverlay && std::wstring(changedOverlay->keys[0].label) == L"Overlay-only label" &&
            std::wstring(originalOverlay->keys[0].label) != L"Overlay-only label" &&
            KeyboardLayout_GetSnapshot() == mainLayout, "overlay edit changed main or invalidated held snapshot");
        const auto overlayFile = root / "overlay-layout-roundtrip.ini";
        KeyboardLayout_SetPresetIndex(selected);
        const auto samePreset = KeyboardLayout_GetSnapshot();
        const auto savedPixelFile = root / "saved-pixel-layout.ini";
        Check(KeyboardLayout_TestSaveActivePresetToPath(savedPixelFile.c_str()) &&
            KeyboardLayout_TestReadPresetY(savedPixelFile.c_str(), 0, &exactY) && exactY == layoutKeys[0].y,
            "exact Y was lost after disk roundtrip");
        Check(samePreset->keys.size() == changedOverlay->keys.size(), "shared render count differs");
        for (size_t i = 0; i < samePreset->keys.size(); ++i)
            Check(samePreset->keys[i].x == changedOverlay->keys[i].x &&
                KeyboardLayout_KeyY(samePreset->keys[i]) == KeyboardLayout_KeyY(changedOverlay->keys[i]) &&
                samePreset->keys[i].w == changedOverlay->keys[i].w &&
                std::wstring(samePreset->keys[i].label) == changedOverlay->keys[i].label,
                "overlay uniform spacing differs from the main renderer");
        KeyboardLayout_SetPresetIndex(0);
        std::atomic<bool> overlayStop{false}, overlayInvalid{false};
        std::atomic<unsigned> overlayReads{0};
        std::thread overlayReader([&] {
            while (!overlayStop.load()) {
                const auto snapshot = KeyboardLayout_GetOverlaySnapshot();
                if (!snapshot || snapshot->keys.size() != snapshot->labels.size()) overlayInvalid = true;
                else for (size_t i = 0; i < snapshot->keys.size(); ++i)
                    if (snapshot->keys[i].label != snapshot->labels[i].c_str()) overlayInvalid = true;
                ++overlayReads;
            }
        });
        while (!overlayReads.load()) std::this_thread::yield();
        for (int i = 0; i < 2000; ++i) KeyboardLayout_SetOverlayPresetIndex(i % 2 ? selected : -1);
        overlayStop = true;
        overlayReader.join();
        Check(!overlayInvalid && overlayReads > 0, "concurrent overlay snapshot ownership failed");
        Check(SettingsIni_Save(overlayFile.c_str()), "overlay selection save failed");
        KeyboardLayout_SetOverlayPresetIndex(-1);
        Check(SettingsIni_Load(overlayFile.c_str()) && KeyboardLayout_GetOverlayPresetIndex() == selected,
            "overlay selection roundtrip failed");
        KeyboardLayout_SetOverlayPresetIndex(-1);
        Check(SettingsIni_LoadProfile(overlayFile.c_str()) && KeyboardLayout_GetOverlayPresetIndex() == -1,
            "profile load changed global overlay selection");
        KeyboardLayout_SetOverlayPresetIndex(selected);
        Check(KeyboardLayout_DeletePreset(disposable) && KeyboardLayout_GetOverlayPresetIndex() == selected - 1 &&
            std::wstring(KeyboardLayout_GetOverlayPresetName()) == L"Overlay Test B", "catalog deletion shifted overlay choice");
        Check(KeyboardLayout_DeletePreset(selected - 1) && KeyboardLayout_GetOverlayPresetIndex() == -1 &&
            KeyboardLayout_GetOverlaySnapshot() == KeyboardLayout_GetSnapshot(), "deleted selection did not fall back to follow");
        KeyboardLayout_SetOverlayPresetName(L"Missing layout");
        Check(KeyboardLayout_GetOverlayPresetIndex() == -1, "missing layout selected an unrelated preset");
        KeyboardLayout_SetPresetIndex(0);
        Check(KeyboardSubpages_TestLayoutEditor(), "layout editor production event test failed");
        Check(KeyboardSubpages_TestLayoutPicker(), "brand/model picker production event test failed");
        Check(Backend_TestSparkFnPublication(), "Spark Fn real publication regression");
        result << "spark_fn_depth_alias_release_stale=PASS\n";
        int mgFailure=0;
        Check(Mg75Pro_TestPublication(&mgFailure), "MG75 Pro production publication regression");
        result << "mg75_pro_depth_remap_alias_fn_release_stale=PASS\n";
        int heroFailure=0;
        const bool heroPassed=AulaHero84He_TestPublication(&heroFailure);
        if (!heroPassed) result << "hero84_failure_line=" << heroFailure << "\n";
        Check(heroPassed, "HERO84 production publication regression");
        result << "hero84_publication_alias_release_freshness=PASS\n";
        AnalogHostTelemetry retiredTelemetry{};
        retiredTelemetry.available = true;
        retiredTelemetry.deviceCount = 1;
        Check(AnalogHostClient_NativeOnly() && !AnalogHostClient_GetTelemetry(&retiredTelemetry) &&
            !retiredTelemetry.available && retiredTelemetry.deviceCount == 0,
            "retired provider must clear stale telemetry without initializing a backend");
        result << "retired_provider_telemetry_absent=PASS\n";
        Check(KeyboardLayout_TestAutomatic(), "automatic layout transitions/remapping/persistence failed");
        Check(KeyboardLayout_TestCatalogInventory(), "built-in catalog has unresolved model names");
        result << "automatic_layout_transitions_remapping_persistence=PASS\n";
        result << "layout_brand_model_production_events=PASS metadata_roundtrip=PASS\n";
        result << "overlay_layout_selection_and_persistence=PASS layout_editor_production_events=PASS\n";
        Check(KeySettingsPanel_TestHiddenControls(), "configuration sync exposed hidden backing controls");
        result << "configuration_hidden_controls_layout_selection_resize=PASS\n";
        Check(KeyboardUI_TestPreviewDeselection(),"keyboard preview blank-click selection routing failed");
        result << "configuration_preview_deselect_background_key_notch_foreground_fallback=PASS\n";
        Check(KeyboardSubpages_TestGamepadTesterFrameSync(), "gamepad tester did not paint changed visible reports on frame");
        result << "gamepad_tester_frame_sync=PASS\n";
#ifdef HALLJOY_DISABLE_MIDI
        BindingsSnapshot beforeMidiTest;
        Bindings_Capture(beforeMidiTest);
        const auto midiProfile = root / "prior-midi-profile.ini";
        Write(midiProfile, "[Pad1_Axes]\nLX_Plus=26\n[Midi]\nEnabled=1\n"
            "TouchVersion=2\nPortUtf16=0058\nK4=61\n");
        Check(Profile_LoadIni(midiProfile.c_str()), "prior MIDI profile failed to load");
        Check(!halljoy::midi::NeedsAnalog() && !Bindings_IsHidBound(4) &&
              Bindings_GetAxis(Axis::LX).plusHid() == 26, "MIDI leaked into active bindings");
        Check(!halljoy::midi::Get()->blockBoundKeys, "legacy MIDI profile opted into blocking");
        halljoy::midi::Edit([](auto& midi) { midi.blockBoundKeys = true; });
        Bindings_ClearHid(4);
        Check(RemapPanel_TestGamepadOnly(), "gamepad-only Remap hit testing failed");
        BindingsSnapshot saved;
        Bindings_Capture(saved);
        const auto savedProfile = root / "saved-midi-compat.ini";
        Write(savedProfile, "[HallJoyPersistence]\nSchemaVersion=1\nKind=ProfileSettings\n");
        BindingsSnapshot reopened;
        Check(Profile_WriteBindingsSnapshot(savedProfile.c_str(), saved) &&
              Profile_PrepareIni(savedProfile.c_str(), reopened), "compatibility round trip failed");
        Check(reopened.midi->enabled && reopened.midi->blockBoundKeys && reopened.midi->keys[4] == 61 &&
              reopened.midi->port == L"X", "dormant MIDI profile data was lost");
        Bindings_Apply(beforeMidiTest);
        result << "gamepad_only_remap_and_dormant_profile_roundtrip=PASS\n";
#else
        const auto previousMidi = halljoy::midi::Get();
        const bool previousPads = Settings_GetVirtualGamepadsEnabled();
        halljoy::midi::Profile midiOnly;
        midiOnly.enabled = true;
        midiOnly.port = L"Test output";
        midiOnly.keys[4] = 61;
        halljoy::midi::Apply(midiOnly);
        Settings_SetVirtualGamepadsEnabled(false);
        Check(GlobalProfiles_Save(L"MidiOnly"), "MIDI-only bundle save failed");
        halljoy::midi::Apply(halljoy::midi::Profile{});
        Settings_SetVirtualGamepadsEnabled(true);
        Check(GlobalProfiles_Load(L"MidiOnly") && !Settings_GetVirtualGamepadsEnabled() &&
              halljoy::midi::Get()->enabled && halljoy::midi::Get()->keys[4] == 61 &&
              halljoy::midi::Get()->port == midiOnly.port, "MIDI-only bundle roundtrip failed");
        halljoy::midi::Apply(*previousMidi);
        Settings_SetVirtualGamepadsEnabled(previousPads);
        result << "midi_only_profile_roundtrip=PASS\n";
        int failedMidiLine = 0;
        if (!MidiSettingsPage_TestInteractions(failedMidiLine))
            throw std::runtime_error("MIDI settings interaction failed at midi_settings_page.cpp line " +
                std::to_string(failedMidiLine));
        result << "midi_settings_curve_thresholds_scroll_cache_preserves_routes=PASS\n";
#endif
        Check(halljoy::profiles::test::Run(), "game profile catalog/activation/recovery tests failed");
        Check(ProfilesPage_Test(), "profiles page browse/scroll/selection tests failed");
        Check(CustomPage_TestPrintTree(), "page snapshot (print tree) tests failed");
        result << "game_profiles_management_foreground_policy_atomic_failure_undo=PASS\n";
        result << "bundle_failure_stages=5 PASS backend_init_attempts=0\nPROFILE_TRANSACTION_WINDOWS_TEST=PASS\n";
        return true;
    } catch (const std::exception& e) {
        IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::None);
        result << "PROFILE_TRANSACTION_WINDOWS_TEST=FAIL " << e.what() << "\n";
        return false;
    }
}
