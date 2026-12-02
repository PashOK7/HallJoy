#define WIN32_LEAN_AND_MEAN
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include "ui_language.h"
#include <windows.h>
#include <shellapi.h>
#include "perf_trace.h"
#include "keyboard_canvas.h"
#include "keyboard_ui.h"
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
#include "app_deps.h"
#include "provider_v2_controller_shadow.h"
#include "provider_v2_qualification_report.h"

#pragma comment(lib, "gdiplus.lib")

static constexpr int kDebugLogSchemaVersion = 17;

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

static int RunUapProviderV2DualCaptureSelfTest()
{
    constexpr int kInitFailure = 61;
    constexpr int kCaptureFailure = 62;
    constexpr int kStopFailure = 63;

    const int initialised = AnalogHostClient_Initialise();
    bool captured = false;
    if (initialised >= 0)
    {
        const ULONGLONG deadline = GetTickCount64() + 5000;
        do
        {
            halljoy::uap_parent_snapshot::SnapshotV1 snapshot{};
            halljoy::analog_provider_v2::AnalogSnapshotHeaderV2
                providerPlaneHeader{};
            halljoy::provider_v2_shadow::RawInputMapV1 providerRaw{};
            AnalogHostTelemetry telemetry{};
            const bool denseCaptured =
                AnalogHostClient_CaptureTickSnapshot(&snapshot);
            auto providerLease =
                AnalogHostClient_AcquireProviderV2Snapshot();
            const bool brokerCaptured = denseCaptured && providerLease &&
                halljoy::provider_v2_shadow::MatchesCapturedPublication(
                    providerLease.Metadata(), snapshot) &&
                halljoy::provider_v2_shadow::ProjectCapturedSnapshot(
                    providerLease.Header(), providerLease.Devices(),
                    providerLease.DeviceCount(), providerLease.Samples(),
                    providerLease.SampleCount(), &providerRaw) ==
                    halljoy::provider_v2_shadow::ProjectionError::None;
            captured = brokerCaptured &&
                AnalogHostClient_CaptureProviderV2PlaneHeader(
                    &providerPlaneHeader) &&
                AnalogHostClient_GetTelemetry(&telemetry) &&
                telemetry.ready &&
                telemetry.providerV2PlaneAvailable &&
                telemetry.providerV2PlaneDualCoherent &&
                telemetry.providerV2PlaneParentReadOnly &&
                telemetry.providerV2PlaneGeneration != 0 &&
                telemetry.providerV2PlaneMappingBytes != 0 &&
                telemetry.providerV2PlaneTransactionToken != 0 &&
                telemetry.providerV2PlaneRequiredDeviceCount > 0 &&
                telemetry.providerV2PlaneRequiredSampleCount > 0 &&
                telemetry.providerV2PlaneDeviceCapacity >=
                    telemetry.providerV2PlaneRequiredDeviceCount &&
                telemetry.providerV2PlaneSampleCapacity >=
                    telemetry.providerV2PlaneRequiredSampleCount &&
                telemetry.restartCount >= 1 &&
                snapshot.providerV2PlaneDualCoherent &&
                snapshot.providerV2PlaneGeneration ==
                    providerLease.Metadata().planeGeneration &&
                snapshot.providerV2PlaneTransactionToken ==
                    providerLease.Metadata().transactionToken &&
                halljoy::analog_provider_v2::IsAuthoritative(
                    providerLease.Header()) &&
                halljoy::analog_provider_v2::IsAuthoritative(
                    providerPlaneHeader) &&
                providerLease.Header().sampleGeneration ==
                    providerPlaneHeader.sampleGeneration &&
                providerLease.DeviceCount() > 0 &&
                providerLease.SampleCount() > 0 &&
                providerRaw.mappedSampleCount + providerRaw.ignoredSampleCount ==
                    providerLease.SampleCount() &&
                providerPlaneHeader.deviceCount > 0 &&
                providerPlaneHeader.sampleCount > 0;
            if (captured)
                break;
            Sleep(5);
        } while (GetTickCount64() < deadline);
    }

    const WootingAnalogResult stopped = AnalogHostClient_Uninitialise();
    if (stopped != WootingAnalogResult_Ok)
        return kStopFailure;
    if (initialised < 0)
        return kInitFailure;
    return captured ? 0 : kCaptureFailure;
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

    int supportArgc=0;
    auto supportArgv=CommandLineToArgvW(GetCommandLineW(), &supportArgc);
    const bool supportTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1], L"--halljoy-support-self-test")==0;
    const bool k4CatalogTest=supportArgv && supportArgc==2 &&
        wcscmp(supportArgv[1],L"--halljoy-require-k4-onboard")==0;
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
    const bool jedelTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-jedel-kl166-self-test")==0;
    const bool womierTest=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-womier-m68-self-test")==0;
    const bool akko5075Test=supportArgv && supportArgc==2 && wcscmp(supportArgv[1],L"--halljoy-akko-5075-v5-self-test")==0;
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
    if(supportArgv)LocalFree(supportArgv);
    if(apexGen3Test)return SteelSeriesApex_TestGen3();
    if(apexMiniTest)return SteelSeriesApex_TestMini();
    if(apexMiniRadioTest)return SteelSeriesApex_TestMiniRadio();
    if(tac75Test)return AddressedAnalog_TestTac75();
    if(akko5075Test)return RongYuanStream_TestAkko5075();
    if(urxCore75Test)return RongYuanStream_TestUrxCore75He();
    if(fun60MaxTest)return RongYuanStream_TestFun60Max();
    if(hator65WiredTest)return RongYuanStream_TestHator65Wired();
    if(fun87HeTest)return RongYuanStream_TestFun87He();
    if(jedelTest)return RongYuanStream_TestJedelKl166();
    if(womierTest)return RongYuanStream_TestWomier();
    if(he108RfTest)return halljoy::tester_cases::He108Rf();
    if(fun60MaxRfTest)return halljoy::tester_cases::Fun60MaxRf();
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
    const auto embeddedPrepareStart = halljoy::perf::Now();
    const bool embeddedAnalogReady = EmbeddedAnalogStack_Prepare(hInst);
    halljoy::perf::Span("main.embedded_uap_prepare", 0, embeddedPrepareStart);
    StabilityTrace_Write(embeddedAnalogReady ? L"INFO" : L"WARN", L"main", L"embedded_stack.prepare",
        L"ready=%d location=%s error=%lu system_sdk_required=0",
        embeddedAnalogReady ? 1 : 0, EmbeddedAnalogStack_RuntimeLocationName(),
        EmbeddedAnalogStack_LastError());
    if (!embeddedAnalogReady)
    {
        DebugLog_Write(L"[main] embedded analog stack preparation failed");
#if defined(HALLJOY_MAD68PR_NATIVE)
        // The universal native target can still discover and run independent HID
        // protocol backends (MAD68 A0, Hex80 0x96, Addressed 09/94/02, SparkLink
        // and Sayo) even when the optional crash-isolated UAP could not be prepared.
        // Capability classification in App_Run/Backend_Init remains authoritative;
        // unsupported devices are not claimed and no blind vendor probing is added.
        DebugLog_Write(L"[main] universal native continuation enabled; UAP unavailable for this run; capability classification will determine available native routes");
#else
        MessageBoxW(nullptr,
            UiText(L"Failed to prepare the private crash-isolated Universal Analog Plugin."),
            L"HallJoy",
            MB_ICONERROR | MB_OK);
        if (!ShutdownDebugLogSafely())
            return 3;
        StabilityTrace_Shutdown(1);
        return 1;
#endif
    }
    else
    {
        DebugLog_Write(L"[main] private ABI1 plugin ready; all plugin/Soup execution is isolated in child process");
        DebugLog_Write(L"[main] isolation=enabled sdk_layer=bypassed direct_abi1=enabled host=self --halljoy-analog-host external_debug_capture=enabled auto_restart=enabled");
    }

    // Local release gate: exercise the exact production image, real child
    // boundary and parent seqlock capture without starting UI or ViGEm output.
    // It intentionally requires a real UAP device and is therefore not a
    // universal build-machine gate.
    if (wcsstr(GetCommandLineW(), L"--halljoy-test-uap-provider-v2-dual-capture"))
    {
        const int selfTestResult = embeddedAnalogReady
            ? RunUapProviderV2DualCaptureSelfTest() : 60;
        if (!ShutdownDebugLogSafely())
            return 3;
        StabilityTrace_Shutdown(selfTestResult);
        App_DisarmShutdownWatchdog();
        return selfTestResult;
    }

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
