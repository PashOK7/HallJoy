// keyboard_ui.cpp
#ifndef _WIN32_IE
#define _WIN32_IE 0x0600
#endif

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <cstdint>
#include <array>
#include <vector>
#include <algorithm>

#if defined(_MSC_VER)
#include <intrin.h>
#endif

#include "keyboard_ui.h"
#include "keyboard_layout.h"
#include "analog_key_codes.h"
#include "backend.h"
#ifndef HALLJOY_DISABLE_MIDI
#include "midi_output.h"
#include "midi_settings_page.h"
#endif
#include "keyboard_ui_internal.h"
#include "keyboard_ui_state.h"
#include "keyboard_support_status.h"
#include "rongyuan_stream_backend.h"
#include "mchose_mix87_backend.h"
#include "mchose_jet75_backend.h"
#include "support_log.h"
#include "support_notice_catalog.h"
#include "generated/layout_pipeline/identities.h"
#include "aula_rm_family.h"
#include "attackshark_pro_layout_identity.h"
#include "native_layout_devices.h"
#include "nuphy_gamepad_mode.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "nuphy_rust_backend.h"
#endif
#include "native_analog_routing.h"
#include "irok_na87_identity.h"
#include "settings.h"
#include "profile_ini.h"
#include "app_paths.h"
#include "global_profiles.h"

// NEW: for premium partial invalidation of graph (live marker updates)
#include "keyboard_keysettings_panel.h"

// NEW: gear animation invalidation
#include "keyboard_render.h"
#include "ui_paint_audit.h"
#include "perf_trace.h"

// created in keyboard_page_main.cpp
extern "C" HWND KeyboardPageMain_CreatePage(HWND hParent, HINSTANCE hInst);
// One Direct2D frame for the whole keyboard view (no-op without the canvas).
extern "C" void KeyboardPageMain_RequestCanvasFrame();
static constexpr UINT WM_APP_SYNC_MOUSE_SLOTS = WM_APP + 360;
static constexpr UINT WM_APP_ANALOG_SOURCE_STATUS_CHANGED = WM_APP + 361;

// ---------- shared state (defined here) ----------
std::array<HWND, halljoy::keycode::kCount> g_btnByHid{};
std::vector<uint16_t> g_hids;
std::vector<HWND> g_keyButtons;

uint16_t g_selectedHid = 0;
uint16_t g_dragHoverHid = 0;

HWND g_hSubTab = nullptr;
HWND g_hPageRemap = nullptr;
HWND g_hPageConfig = nullptr;
HWND g_hPageLayout = nullptr;
HWND g_hPageTester = nullptr;
HWND g_hPageGlobal = nullptr;
HWND g_hPageInputOverlay = nullptr;
HWND g_hPageMouse = nullptr;
#ifndef HALLJOY_DISABLE_MIDI
HWND g_hPageMidi = nullptr;
#endif
int  g_activeSubTab = 0;

void KeyboardUI_OnEngineStateChanged()
{
    if (g_hPageConfig)
        PostMessageW(g_hPageConfig, WM_APP + 362, 0, 0);
    if (g_hPageGlobal)
        SendMessageW(g_hPageGlobal, WM_APP + 362, 0, 0);
    if (g_hSubTab)
        SendMessageW(GetParent(g_hSubTab), WM_APP + 362, 0, 0);
}

// expose selected HID to subpages module
uint16_t KeyboardUI_Internal_GetSelectedHid()
{
    return g_selectedHid;
}

void KeyboardUI_SetDragHoverHid(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) hid = 0;

    if (hid == g_dragHoverHid) return;

    uint16_t old = g_dragHoverHid;
    g_dragHoverHid = hid;
    const DWORD now = KeyboardRender_AnimationTick();
    KeyboardRender_RetargetDropHover(old, false, now);
    KeyboardRender_RetargetDropHover(hid, true, now);

    if (halljoy::keycode::IsSupported(old) && g_btnByHid[old])
        InvalidateRect(g_btnByHid[old], nullptr, FALSE);
    if (halljoy::keycode::IsSupported(hid) && g_btnByHid[hid])
        InvalidateRect(g_btnByHid[hid], nullptr, FALSE);
    KeyboardPageMain_RequestCanvasFrame();
}

bool KeyboardUI_HasHid(uint16_t hid)
{
    if (hid == 0) return false;
    if (halljoy::keycode::IsSupported(hid)) return g_btnByHid[hid] != nullptr;
    return false;
}

HWND KeyboardUI_CreatePage(HWND hParent, HINSTANCE hInst)
{
    return KeyboardPageMain_CreatePage(hParent, hInst);
}

// ---- helper: iterate set bits in uint64_t efficiently (MSVC-friendly) ----
static void InvalidateDirtyBits(uint64_t bits, int chunk)
{
#if defined(_MSC_VER) && (defined(_M_X64) || defined(_M_ARM64))
    while (bits)
    {
        unsigned long idx = 0;
        _BitScanForward64(&idx, bits);
        bits &= (bits - 1);

        uint16_t hid = (uint16_t)(chunk * 64 + (int)idx);
        if (halljoy::keycode::IsSupported(hid) && g_btnByHid[hid])
        {
            UiAuditTraceInvalidation(L"remap_key", L"backend_dirty_bit");
            InvalidateRect(g_btnByHid[hid], nullptr, FALSE);
        }
    }
#else
    for (int b = 0; b < 64; ++b)
    {
        if (bits & (1ULL << b))
        {
            uint16_t hid = (uint16_t)(chunk * 64 + b);
            if (halljoy::keycode::IsSupported(hid) && g_btnByHid[hid])
            {
                UiAuditTraceInvalidation(L"remap_key", L"backend_dirty_bit");
                InvalidateRect(g_btnByHid[hid], nullptr, FALSE);
            }
        }
    }
#endif
}

// NEW: live marker updates (invalidate ONLY the graph region on Config page)
static void TickConfigLiveMarker()
{
    if (g_activeSubTab != 1) return;      // Configuration tab
    if (!g_hPageConfig) return;

    static KeySettingsPanel_MarkerSample lastSample{};
    const auto sample = KeySettingsPanel_GetMarkerSample();
    if (sample == lastSample) return;
    lastSample = sample;

    RECT gr{};
    if (KeySettingsPanel_GetGraphRect(g_hPageConfig, &gr))
        InvalidateRect(g_hPageConfig, &gr, FALSE);
    else
        InvalidateRect(g_hPageConfig, nullptr, FALSE);
}

// NEW: gear animation invalidation
static void TickOverrideGearAnim()
{
    uint16_t hids[halljoy::keycode::kCount]{};
    int n = KeyboardRender_GetAnimatingHids(hids,
        static_cast<int>(halljoy::keycode::kCount));
    if (!n) return;
    if (!KeyboardPageMain_HasSharedPreview())
    {
        for (int i = 0; i < n; ++i)
        {
            uint16_t hid = hids[i];
            if (halljoy::keycode::IsSupported(hid) && g_btnByHid[hid])
                InvalidateRect(g_btnByHid[hid], nullptr, FALSE);
        }
    }
    KeyboardPageMain_RequestCanvasFrame();
}

static uint32_t HashGamepadReports()
{
    const int pads = Backend_GetVirtualGamepadsEnabled() ? std::clamp(Backend_GetVirtualGamepadCount(), 1, 4) : 0;
    uint32_t h = 2166136261u ^ (uint32_t)pads;
    for (int i = 0; i < pads; ++i)
    {
        XUSB_REPORT r = Backend_GetLastReportForPad(i);
        auto mix = [&](uint32_t v) {
            h ^= v;
            h *= 16777619u;
            };
        mix((uint32_t)(uint16_t)r.wButtons);
        mix((uint32_t)(uint16_t)r.sThumbLX);
        mix((uint32_t)(uint16_t)r.sThumbLY);
        mix((uint32_t)(uint16_t)r.sThumbRX);
        mix((uint32_t)(uint16_t)r.sThumbRY);
        mix((uint32_t)r.bLeftTrigger | ((uint32_t)r.bRightTrigger << 8));
    }
    return h;
}

void KeyboardUI_OnGamepadTesterFrame()
{
    const HWND tester = g_hPageTester;
    if (g_activeSubTab != 2 || !tester || !IsWindowVisible(tester) || IsIconic(GetAncestor(tester, GA_ROOT)))
        return;

    static HWND lastTester = nullptr;
    static uint32_t lastHash = 0;
#ifndef HALLJOY_DISABLE_MIDI
    static std::uint64_t lastMidiGeneration = 0;
    const auto midiGeneration = MidiOutput_Generation();
#endif
    const auto hash = HashGamepadReports();
    if (lastTester == tester && hash == lastHash
#ifndef HALLJOY_DISABLE_MIDI
        && midiGeneration == lastMidiGeneration
#endif
        )
        return;

    lastTester = tester;
    lastHash = hash;
#ifndef HALLJOY_DISABLE_MIDI
    lastMidiGeneration = midiGeneration;
#endif
    SendMessageW(tester, WM_APP_TESTER_LIVE_REFRESH, 0, 0);
}

void KeyboardUI_QueueBindingSave(HWND sourceWindow)
{
    KeyboardPageMain_RequestCanvasFrame();
    GlobalProfiles_SetDirty(true);
    if (g_hPageGlobal && IsWindow(g_hPageGlobal))
        PostMessageW(g_hPageGlobal, WM_APP_KEYBOARD_GLOBAL_PROFILE_DIRTY, 0, 0);

    HWND root = sourceWindow ? GetAncestor(sourceWindow, GA_ROOT) : nullptr;
    if (root)
        PostMessageW(root, WM_APP + 1, 0, 0);
}


static uint64_t HashAnalogTelemetry(const BackendAnalogTelemetry& telemetry)
{
    // Reuse this UI tick's value-initialized snapshot. Collecting it again
    // repeats backend/IPC work and can compare a different inventory generation.
    // A changed hash means that at least one published telemetry byte changed.
    const auto* bytes = reinterpret_cast<const unsigned char*>(&telemetry);
    uint64_t hash = 1469598103934665603ull;
    for (size_t i = 0; i < sizeof(telemetry); ++i)
    {
        hash ^= bytes[i];
        hash *= 1099511628211ull;
    }
    return hash;
}

static bool HasSupportedAnalogSource(const BackendAnalogTelemetry& telemetry)
{
    return telemetry.deviceCount > 0 || telemetry.mad68Connected ||
        telemetry.hex80Connected || telemetry.addressedConnected || telemetry.sayoConnected ||
        telemetry.sparkConnected ||
        (telemetry.pluginHostReady && telemetry.pluginHostDenseDeviceCount > 0);
}

static bool ObserveCommunication(const BackendAnalogTelemetry& t,bool running) {
    using namespace halljoy::keyboard_support;
    static std::array<CommunicationHealth,256> health{};
    static std::array<unsigned,256> seen{};
    static int previousRestarts=0,previousInvalid=0;
    // Planned host restarts (provider plane resize, device refresh) happen
    // during normal startup and are not evidence of unstable communication.
    const int unplannedRestarts=t.pluginHostUnplannedRestartCount;
    if(!running){health={};for(unsigned i=0;i<256;++i)seen[i]=CommunicationAnomalySequence(i);
        previousRestarts=unplannedRestarts;previousInvalid=t.pluginHostInvalidSnapshots;return false;}
    const auto now=GetTickCount64();bool warning=false;
    std::array<bool,256> present{},connected{};
    for(int i=0;i<std::clamp(t.nativeProtocolCount,0,kBackendMaxNativeProtocols);++i){
        const auto& d=t.nativeProtocols[i];if(d.protocol>=254)continue;
        present[d.protocol]=present[d.protocol]||d.present;connected[d.protocol]=connected[d.protocol]||d.connected;
    }
    // Aggregate fallback covers SDK routes without a native descriptor.
    connected[254]=HasSupportedAnalogSource(t);present[254]=connected[254];
    connected[255]=t.pluginHostReady && t.pluginHostDenseDeviceCount>0;present[255]=connected[255];
    const bool hostFault=health[255].established && (unplannedRestarts>previousRestarts || t.pluginHostInvalidSnapshots>previousInvalid);
    previousRestarts=unplannedRestarts;previousInvalid=t.pluginHostInvalidSnapshots;
    for(unsigned i=1;i<256;++i){const unsigned seq=CommunicationAnomalySequence(i);
        const bool fault=seq!=seen[i] || (i==255 && hostFault);seen[i]=seq;
        warning=health[i].Observe(now,present[i],connected[i],fault)||warning;
    }
    return warning;
}

void KeyboardUI_OnAnalogPreview()
{
    halljoy::perf::Scope perfScope("ui.analog_preview_tick");
    if (!g_hPageRemap) return;
    const HWND root=GetAncestor(g_hPageRemap,GA_ROOT);
    if (!root || !IsWindowVisible(root) || IsIconic(root)) return;
    const bool sharedPreview = KeyboardPageMain_HasSharedPreview();
    bool anyDirty = false;
    for (int chunk = 0;
        chunk < static_cast<int>(halljoy::keycode::kMaskChunkCount); ++chunk)
    {
        uint64_t bits = BackendUI_ConsumeDirtyChunk(chunk);
        if (!bits) continue;

        // The shared canvas reads the latest depth on its scheduled frame.
        // Only the owner-draw path needs to paint the individual key windows.
        if (!sharedPreview) InvalidateDirtyBits(bits, chunk);
        anyDirty = true;
        halljoy::perf::Mark("ui.dirty_keys", static_cast<std::uint64_t>(__popcnt64(bits)));
    }
    // All dirty keys of this tick share one canvas frame.
    if (anyDirty) KeyboardPageMain_RequestCanvasFrame();

    TickConfigLiveMarker();
    extern void KeyboardSubpages_RefreshLiveControls(HWND mousePage);
    KeyboardSubpages_RefreshLiveControls(g_hPageMouse);
#ifndef HALLJOY_DISABLE_MIDI
    if (g_hPageMidi) MidiSettingsPage_Tick(g_hPageMidi);
#endif
    KeyboardUI_OnGamepadTesterFrame();
}

#ifdef _MSC_VER
__declspec(noinline)
#endif
static halljoy::keyboard_support::NoticeMask NativeSupportNotices(const BackendAnalogTelemetry& telemetry) noexcept
{
    halljoy::keyboard_support::NoticeMask notices = 0;
    // An indirect call enforces the standard x64 ABI across incremental LTCG.
    // A reused caller held the research notice in R11 across a regenerated predicate.
    const auto volatile nativeNotice = &halljoy::keyboard_support::NativeNotice;
    for (int i=0;i<std::clamp(telemetry.nativeProtocolCount,0,kBackendMaxNativeProtocols);++i) {
        const auto& device=telemetry.nativeProtocols[i];
        const auto research=halljoy::keyboard_support::ResearchNotice(device.protocol, device.vendorId, device.productId, device.present, device.connected, device.accessBusy,device.name);
        notices |= nativeNotice(device.protocol, device.verifiedLayoutToken, device.connected, device.productId) &
            halljoy::keyboard_support::NativeBoardNoticeMask(device.protocol,device.vendorId,device.productId,device.verifiedBoardId);
        notices |= research;
        notices |= halljoy::keyboard_support::GenericNotice(device.connected, device.genericProtocol);
        notices |= halljoy::keyboard_support::BusyNotice(device.present, device.connected, device.accessBusy);
        if (device.lowQualityStock) notices |= halljoy::keyboard_support::KeychronStock;
    }
    return notices;
}

static halljoy::keyboard_support::NoticeMask NuPhyGamepadWarning(const BackendAnalogTelemetry& telemetry,
    NativeNuPhyGamepadObservation observation, halljoy::nuphy_gamepad::Mask nativeTravel = 0) noexcept
{
    using namespace halljoy::nuphy_gamepad;
    if (!observation.modes) return 0;
    const bool uapReady = telemetry.pluginHostReady && telemetry.pluginDeviceSnapshotValid;
    Mask sources=0, travel=0;
    if (uapReady) {
        for (int i=0;i<std::clamp(telemetry.pluginDeviceCount,0,kBackendMaxAnalogDevices);++i) {
            const auto& device=telemetry.pluginDevices[i];
            const auto model=Index(device.vendorId,device.productId);
            if(model>=Models.size()) continue;
            sources |= Bit(model);
            if(device.activeKeys!=0 || device.observedDistinctLevels>1) travel |= Bit(model);
        }
    }
    Mask nativeSources=0;
    for (int i=0;i<std::clamp(telemetry.nativeProtocolCount,0,kBackendMaxNativeProtocols);++i) {
        const auto& device=telemetry.nativeProtocols[i];
        if (!device.connected || device.protocol != static_cast<std::uint16_t>(NativeAnalogProtocol::NuPhyStream))
            continue;
        const auto model=Index(device.vendorId,device.productId);
        if(model>=Models.size()) continue;
        nativeSources |= Bit(model);
        if(device.activeKeys) travel |= Bit(model);
    }
    sources |= nativeSources;
    travel |= nativeTravel & nativeSources;
    for(std::size_t i=0;i<Models.size();++i) {
        const auto bit=observation.modes & Bit(i);
        if(bit && (uapReady || (nativeSources & bit)) &&
            MissingTravel(sources & bit,travel & bit,observation.pressed & bit))
            return halljoy::keyboard_support::NuPhyVirtualGamepad;
    }
    return 0;
}

bool KeyboardUI_TestNativeSupportNotices() noexcept
{
    using namespace halljoy::keyboard_support;
    BackendAnalogTelemetry telemetry{};
    telemetry.nativeProtocolCount = 2;
    auto& akko = telemetry.nativeProtocols[0];
    akko.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::RongYuanStream);
    akko.vendorId = 0x38ee;
    akko.productId = 1;
    akko.present = akko.connected = true;
    akko.verifiedLayoutToken = halljoy::layout_identity::Token("rongyuan-stream","RY1B-3951");
    auto& other = telemetry.nativeProtocols[1];
    other.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::Mad68DualTrial);
    other.vendorId = 0x28e9;
    other.productId = 0x3265;
    if (!akko.verifiedLayoutToken || NativeSupportNotices(telemetry) != RongYuanStream)
        return false; // Unknown board must keep its yellow notice.
    akko.verifiedBoardId = 3951;
    if (NativeSupportNotices(telemetry) != 0) return false;
    akko.verifiedBoardId = 3779; // Same USB ID and ANSI layout as 3951.
    if (NativeSupportNotices(telemetry) != RongYuanStream) return false;

    other.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::CorsairK70Tkl);
    other.vendorId = 0x1b1c;
    other.productId = 0x2b14;
    other.present = true;
    if (NativeSupportNotices(telemetry) != (RongYuanStream | CorsairK70TklPending))
        return false;

    akko.connected = false;
    if (NativeSupportNotices(telemetry) != CorsairK70TklPending) return false;

    BackendAnalogTelemetry aulaTelemetry{};
    aulaTelemetry.nativeProtocolCount = 1;
    auto& aula = aulaTelemetry.nativeProtocols[0];
    aula.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::AulaHero84He);
    aula.vendorId = 0x372e;
    aula.productId = 0x103e;
    aula.present = aula.connected = true;
    aula.verifiedLayoutToken = halljoy::layout_identity::Token("aula-hero84", "110000000005");
    if (!aula.verifiedLayoutToken || NativeSupportNotices(aulaTelemetry) != 0) return false;
    aula.productId = 0x103f;
    if (NativeSupportNotices(aulaTelemetry) != Hero84) return false;
    aula.productId = 0x103e;
    aula.connected = false;
    aula.accessBusy = true;
    if (NativeSupportNotices(aulaTelemetry) != KeyboardBusy) return false;
    aula.connected = true;
    aula.accessBusy = false;
    aula.verifiedLayoutToken = 0x4845110000000003ull; // HERO 68 HE shares the USB identity.
    if (NativeSupportNotices(aulaTelemetry) != Hero84) return false;

    using namespace halljoy::nuphy_gamepad;
    if (NuPhyGamepadWarning(telemetry,{Bit(0),Bit(0)})) return false; // UAP still starting.
    telemetry.pluginHostReady = telemetry.pluginDeviceSnapshotValid = true;
    telemetry.pluginDeviceCount = 1;
    auto& otherKeyboard=telemetry.pluginDevices[0];
    otherKeyboard.vendorId=VendorId;
    otherKeyboard.productId=0x6112;
    otherKeyboard.observedDistinctLevels=20;
    if (NuPhyGamepadWarning(telemetry,{0,Bit(0)})) return false;
    telemetry.pluginDeviceCount = 2;
    auto& tested=telemetry.pluginDevices[1];
    tested.vendorId=VendorId;
    for(std::size_t i=0;i<Models.size();++i) {
        const auto bit=Bit(i);
        tested.productId=0;
        tested.observedDistinctLevels=0;
        if (NuPhyGamepadWarning(telemetry,{bit,0})!=NuPhyVirtualGamepad) return false;
        tested.productId=Models[i].pid;
        if (NuPhyGamepadWarning(telemetry,{bit,0}) ||
            NuPhyGamepadWarning(telemetry,{bit,bit})!=NuPhyVirtualGamepad) return false;
        tested.observedDistinctLevels=4; // A working stream dismisses the warning even when idle.
        if (NuPhyGamepadWarning(telemetry,{bit,bit}) ||
            NuPhyGamepadWarning(telemetry,{bit|Bit((i+1)%Models.size()),bit})!=NuPhyVirtualGamepad) return false;
    }
    telemetry.pluginHostReady = false;
    auto& field = telemetry.nativeProtocols[0];
    field.protocol = static_cast<std::uint16_t>(NativeAnalogProtocol::NuPhyStream);
    field.vendorId = VendorId;
    field.productId = 0xfe71;
    field.present = field.connected = true;
    const auto fieldBit = Bit(Index(VendorId, field.productId));
    if (NuPhyGamepadWarning(telemetry,{fieldBit,0}) ||
        NuPhyGamepadWarning(telemetry,{fieldBit,fieldBit}) != NuPhyVirtualGamepad ||
        NuPhyGamepadWarning(telemetry,{fieldBit,fieldBit},fieldBit)) return false;
    telemetry.pluginHostReady = true;
    telemetry.pluginDeviceCount = 0;
    const auto haloBit = Bit(Index(VendorId, 0x6113));
    if (NuPhyGamepadWarning(telemetry,{fieldBit|haloBit,fieldBit},fieldBit) != NuPhyVirtualGamepad)
        return false;
    return true;
}

void KeyboardUI_OnTimerTick(HWND)
{
    halljoy::perf::Scope perfScope("ui.timer_tick");
    HWND root = nullptr;
    if (g_hPageRemap) root = GetAncestor(g_hPageRemap, GA_ROOT);
    BackendAnalogTelemetry telemetry{};
    Backend_GetAnalogTelemetry(&telemetry);
    // The engine owner opens admission only after its startup generation has
    // completed: native routing, UAP initialisation, and runtime dependents
    // have all reached a coherent state. Before that point an empty telemetry
    // snapshot means "still starting", not "no supported keyboard".
    const bool searchCompleted = Backend_IsRuntimeAdmissionOpen();
    const bool visible=root && IsWindowVisible(root) && !IsIconic(root);
    static bool pendingLayoutRefresh=false;
    static bool pendingGeometryRefresh=false;
    const auto previousLayout=KeyboardLayout_GetSnapshot();
    if (KeyboardLayout_UpdateAutomatic(searchCompleted, telemetry))
    {
        pendingLayoutRefresh=true;
        pendingGeometryRefresh=pendingGeometryRefresh || previousLayout!=KeyboardLayout_GetSnapshot();
    }
    if (visible && pendingLayoutRefresh) {
        if (g_hSubTab) {
            PostMessageW(GetParent(g_hSubTab), WM_APP_KEYBOARD_LAYOUT_CHANGED,
                pendingGeometryRefresh ? 0 : KeyboardLayoutChange_StatusOnly, 0);
            pendingLayoutRefresh=pendingGeometryRefresh=false;
        }
        // Automatic selection never replaces the saved manual preset.
    }
    const bool communicationWarning=ObserveCommunication(telemetry,searchCompleted);
    if (!root || !IsWindowVisible(root) || IsIconic(root)) return;
    const bool analogSourceConnected = HasSupportedAnalogSource(telemetry);
    const bool publishedAnalogSourceConnected = searchCompleted && analogSourceConnected;
    using halljoy::keyboard_support::NuPhyVirtualGamepad;
    auto frozenModels = NativeLayoutDevices_QueryFrozen();
    if (searchCompleted) {
        const auto observation = NativeLayoutDevices_QueryNuPhyGamepads(GetTickCount64());
#if defined(HALLJOY_RUST_MAPPING)
        frozenModels |= NuPhyGamepadWarning(telemetry, observation, halljoy::nuphy_rust::GamepadTravelMask());
#else
        frozenModels |= NuPhyGamepadWarning(telemetry, observation);
#endif
    }
    if (!analogSourceConnected && RongYuanStream_WomierWaitingForDepth())
        frozenModels |= halljoy::keyboard_support::WomierDepthPending;
    if (!analogSourceConnected && RongYuanStream_UrxWaitingForDepth())
        frozenModels |= halljoy::keyboard_support::UrxDepthPending;
    if (!analogSourceConnected && (MchoseMix87_GetMode().state == Mix87ModeState::Enabled ||
                                    MchoseJet75_IsWaitingForDepth()))
        frozenModels |= halljoy::keyboard_support::MchoseDepthPending;
    frozenModels |= NativeSupportNotices(telemetry);
    // An ambiguous USB family is advisory only when no working source exists.
    // It must not mark a verified active sibling model as frozen.
    if(analogSourceConnected || (frozenModels & ~halljoy::keyboard_support::FamilyCandidate))
        frozenModels &= ~halljoy::keyboard_support::FamilyCandidate;
    if(!searchCompleted) frozenModels=0;
    // A red-row keyboard (HallJoy will not support it) explains a missing analog
    // source; with a working source it is not mentioned.
    const unsigned unsupportedModel = searchCompleted && !analogSourceConnected ? NativeLayoutDevices_QueryUnsupported() : 0;
    const auto previousObservation = halljoy::keyboard_support::GetStatusSnapshot();
    if (searchCompleted != previousObservation.searchCompleted ||
        publishedAnalogSourceConnected != previousObservation.analogSourceConnected ||
        frozenModels != previousObservation.frozenModels ||
        communicationWarning != previousObservation.communicationWarning ||
        unsupportedModel != previousObservation.unsupportedModel)
    {
        if ((frozenModels & halljoy::keyboard_support::Alumix104Research) !=
            (previousObservation.frozenModels & halljoy::keyboard_support::Alumix104Research))
            SupportLog_Event("support.alumix104_research", (frozenModels & halljoy::keyboard_support::Alumix104Research) ? 1 : 0);
        if ((frozenModels ^ previousObservation.frozenModels) & NuPhyVirtualGamepad)
            SupportLog_Event("support.nuphy_virtual_gamepad", (frozenModels & NuPhyVirtualGamepad) != 0);
        if(communicationWarning!=previousObservation.communicationWarning)
            SupportLog_Event("keyboard.communication_warning",communicationWarning?1:0);
        if(unsupportedModel!=previousObservation.unsupportedModel)
            SupportLog_Event("support.unsupported_keyboard",unsupportedModel);
        halljoy::keyboard_support::SetSearchObservation(searchCompleted, analogSourceConnected, frozenModels, communicationWarning, unsupportedModel);
        if (g_hSubTab)
        {
            HWND hMainPage = GetParent(g_hSubTab);
            if (hMainPage)
                PostMessageW(hMainPage, WM_APP_ANALOG_SOURCE_STATUS_CHANGED, 0, 0);
        }
    }

    static bool s_lastMouseSlotsState = false;
    bool mouseSlotsState = Settings_GetMouseBindingsPreview();
    if (mouseSlotsState != s_lastMouseSlotsState)
    {
        s_lastMouseSlotsState = mouseSlotsState;
        if (g_hSubTab)
        {
            HWND hMainPage = GetParent(g_hSubTab);
            if (hMainPage)
                PostMessageW(hMainPage, WM_APP_SYNC_MOUSE_SLOTS, 0, 0);
        }
    }

    KeyboardUI_OnAnalogPreview();

    // NEW: gear anim redraw for keys with override toggle animation
    TickOverrideGearAnim();

    static ULONGLONG s_nextLiveSampleAt = 0;
    static uint64_t s_lastAnalogHash = 0;
#ifndef HALLJOY_DISABLE_MIDI
    static std::uint64_t s_lastMidiStatus = ~std::uint64_t{0};
#endif
    const ULONGLONG now = GetTickCount64();
    if ((g_activeSubTab == 1 || g_activeSubTab == 2) && now >= s_nextLiveSampleAt)
    {
        s_nextLiveSampleAt = now + 100;
        const uint64_t analogHash = HashAnalogTelemetry(telemetry);
        if (analogHash != s_lastAnalogHash)
        {
            s_lastAnalogHash = analogHash;
            if (g_activeSubTab == 1 && g_hPageConfig)
                PostMessageW(g_hPageConfig, WM_APP_CONFIG_TELEMETRY_REFRESH, 0, 0);
            else if (g_activeSubTab == 2 && g_hPageTester)
                PostMessageW(g_hPageTester, WM_APP_TESTER_LIVE_REFRESH,
                    TESTER_REFRESH_DIAGNOSTICS, 0);
        }

    }

#ifndef HALLJOY_DISABLE_MIDI
    const auto midiStatus = MidiOutput_StatusToken();
    if (midiStatus != s_lastMidiStatus) {
        s_lastMidiStatus = midiStatus;
        if (g_hPageRemap) PostMessageW(g_hPageRemap, WM_APP + 43, 0, 0);
    }
#endif

}
