#include "ui_language_win32.h"
#include "support_banner_session.h"
#include "perf_trace.h"
#include "ui_activity.h"
// keyboard_page_main.cpp
#ifndef _WIN32_IE
#define _WIN32_IE 0x0600
#endif

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include "test_thread_desktop.h"
#include "support_log.h"
#include "mchose_mix87_backend.h"
#include "engine_runtime_owner.h"
#include "community_links.h"
#include <commctrl.h>
#include <shellapi.h>

#include <cstdint>
#include <vector>
#include <array>
#include <algorithm>
#include <cmath>
#include <cstring>
#include <cstdio>
#include <utility>

#include "keyboard_ui.h"
#include "keyboard_ui_state.h"
#ifndef HALLJOY_DISABLE_MIDI
#include "midi_settings_page.h"
#include "midi_profile.h"
#endif
#include "keyboard_ui_internal.h"

#include "keyboard_layout.h"
#include "key_shape_win.h"
#include "analog_key_codes.h"
#include "keyboard_render.h"
#include "keyboard_canvas.h"
#include "backend.h"
#include "bindings.h"
#include "profile_ini.h"
#include "remap_panel.h"
#include "keyboard_keysettings_panel.h"
#include "keyboard_support_status.h"
#include "unsupported_keyboard_catalog.h"
#include "custom_page_controls.h"
#include "custom_page_surface.h"

#include "win_util.h"
#include "app_paths.h"
#include "ui_font.h"
#include "ui_theme.h"
#include "tab_dark.h"
#include "../../HallJoyRust/include/halljoy_keyboard_window_layout.h"
#include "profiles_page.h"
#include "game_profile_service.h"
#include "tab_transition.h"
#include "app.h"
#include <thread>
#include "debug_log.h"

#include "binding_actions.h"
#include "remap_icons.h"
#include "settings.h"
#include "key_settings.h" // NEW
#include "mouse_bind_codes.h"

#pragma comment(lib, "Comctl32.lib")

#if defined(HALLJOY_RUST_MAPPING)
static bool TestWrappedTabs()
{
    const HINSTANCE instance = GetModuleHandleW(nullptr);
    const HWND host = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
        0, 0, 1100, 300, nullptr, nullptr, instance, nullptr);
    if (!host) return false;
    const HWND tab = CreateWindowW(WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TabDark::LayoutStyle,
        0, 0, 1100, 300, host, nullptr, instance, nullptr);
    const HWND selector = tab ? ProfileSelector_Create(host, instance) : nullptr;
    if (!tab || !selector)
    {
        DestroyWindow(host);
        return false;
    }
    UiTheme::ApplyToControl(tab);
    TabDark::Apply(tab, true);
    const HFONT nativeFont = reinterpret_cast<HFONT>(SendMessageW(tab, WM_GETFONT, 0, 0));
    const auto previousLanguage = halljoy::ui_language::Get();
    const wchar_t* labels[] = {L"Remap", L"Configuration", L"Gamepad Tester", L"Global settings",
        L"Input Overlay", L"Profiles", L"MIDI settings"};
    bool ok = true;

    for (unsigned language = 0; language < halljoy::ui_language::count && ok; ++language)
    {
        halljoy::ui_language::Set(static_cast<halljoy::ui_language::Language>(language));
        UiApplyTabLocaleFont(tab, nativeFont, WinUtil_GetDpiForWindowCompat(tab));
        TabCtrl_DeleteAllItems(tab);
        for (const wchar_t* label : labels)
        {
            TCITEMW item{TCIF_TEXT};
            item.pszText = const_cast<LPWSTR>(UiText(label));
            ok &= TabCtrl_InsertItem(tab, TabCtrl_GetItemCount(tab), &item) >= 0;
        }
        for (const int width : {1400, 440, 240, 1400})
        {
            SetWindowPos(tab, nullptr, 0, 0, WinUtil_ScalePx(tab, width), 300, SWP_NOZORDER | SWP_NOACTIVATE);
            ProfileSelector_Place(selector, tab, true);
            const int rows = TabCtrl_GetRowCount(tab);
            ok &= width == 440 ? (rows == 1 || rows == 2) : rows == (width == 1400 ? 1 : 2);
            RECT client{}, profile{};
            GetClientRect(tab, &client);
            GetWindowRect(selector, &profile);
            MapWindowPoints(nullptr, tab, reinterpret_cast<POINT*>(&profile), 2);
            RECT page = client;
            TabCtrl_AdjustRect(tab, FALSE, &page);
            ok &= profile.left >= client.left && profile.right <= client.right && profile.bottom <= page.top;
            RECT previous{};
            for (int i = 0; i < static_cast<int>(_countof(labels)); ++i)
            {
                RECT item{}, overlap{};
                ok &= TabCtrl_GetItemRect(tab, i, &item) && !IsRectEmpty(&item);
                ok &= item.right <= client.right && item.bottom <= page.top &&
                    !IntersectRect(&overlap, &item, &profile) && item.top >= previous.top &&
                    (item.top > previous.top || item.left >= previous.right);
                const POINT point{(item.left + item.right) / 2, (item.top + item.bottom) / 2};
                TCHITTESTINFO hit{point};
                ok &= TabCtrl_HitTest(tab, &hit) == i;
                POINT screen = point;
                ClientToScreen(tab, &screen);
                ok &= SendMessageW(tab, WM_NCHITTEST, 0, MAKELPARAM(screen.x, screen.y)) == HTCLIENT;
                const HWND target = WindowFromPoint(screen);
                ok &= target == tab;
                if (target == tab)
                {
                    SendMessageW(target, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(point.x, point.y));
                    SendMessageW(target, WM_LBUTTONUP, 0, MAKELPARAM(point.x, point.y));
                }
                RECT clicked{};
                ok &= TabCtrl_GetCurSel(tab) == i && TabCtrl_GetItemRect(tab, i, &clicked) &&
                    EqualRect(&item, &clicked);
                previous = item;
            }
        }
        ok &= TabCtrl_DeleteItem(tab, _countof(labels) - 1) != FALSE;
        ProfileSelector_Place(selector, tab, true);
        ok &= TabCtrl_GetItemCount(tab) == _countof(labels) - 1 && TabCtrl_GetRowCount(tab) == 1;
    }

    halljoy::ui_language::Set(previousLanguage);
    DestroyWindow(host);
    std::printf("TAB_STRIP_WRAP=%s languages=%u\n", ok ? "PASS" : "FAIL", halljoy::ui_language::count);
    return ok;
}

bool KeyboardPageMain_TestRustTabStrip()
{
    halljoy_ui_compositor_set_enabled_v1(1);
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyTabStripPaint", [] {
        INITCOMMONCONTROLSEX controls{sizeof(controls), ICC_TAB_CLASSES};
        if (!InitCommonControlsEx(&controls)) return false;
        constexpr int width = 412, height = 145;
        const HWND tab = CreateWindowW(WC_TABCONTROLW, L"", WS_POPUP | TabDark::LayoutStyle,
            0, 0, width, height, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!tab) return false;

        TabDark::Apply(tab, true);
        struct Image {
            HDC dc = CreateCompatibleDC(nullptr);
            HBITMAP bitmap = nullptr;
            HGDIOBJ original = nullptr;
            DWORD* pixels = nullptr;
            Image() {
                BITMAPINFO info{};
                info.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB};
                void* bits = nullptr;
                if (dc) bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
                if (bitmap) original = SelectObject(dc, bitmap);
                if (original) pixels = static_cast<DWORD*>(bits);
            }
            ~Image() {
                if (original) SelectObject(dc, original);
                if (bitmap) DeleteObject(bitmap);
                if (dc) DeleteDC(dc);
            }
        };
        Image reference, rust;
        bool ok = reference.pixels && rust.pixels;
        const wchar_t* labels[] = {L"Layout test", L"\u0412\u043a\u043b\u0430\u0434\u043a\u0430", L"Third"};
        for (const wchar_t* label : labels) {
            TCITEMW item{};
            item.mask = TCIF_TEXT;
            item.pszText = const_cast<LPWSTR>(label);
            ok &= TabCtrl_InsertItem(tab, TabCtrl_GetItemCount(tab), &item) >= 0;
        }

        struct Shot { int selected; float camera; int width; RECT damage; };
        const RECT client{0, 0, width, height};
        const RECT narrow{0, 0, 166, height};
        const Shot shots[] = {
            {0, -1.f, width, client}, {1, 0.42f, width, client}, {2, 1.72f, width, {42, 3, 240, 33}},
            {-1, -1.f, width, client}, {0, 0.65f, width, {0, 22, width, height}},
            {2, 1.25f, narrow.right, narrow}, {2, 1.75f, narrow.right, narrow},
            {0, -1.f, narrow.right, narrow},
        };
        static float testCamera;
        const auto oldIndicator = TabDark::IndicatorSource;
        TabDark::IndicatorSource = [] { return testCamera; };
        if (ok) for (const Shot& shot : shots) {
            testCamera = shot.camera;
            SetWindowPos(tab, nullptr, 0, 0, shot.width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            TabCtrl_SetCurSel(tab, shot.selected);
            ok &= TabCtrl_GetRowCount(tab) == (shot.width == width ? 1 : 2);
            const auto background = static_cast<HBRUSH>(GetStockObject(WHITE_BRUSH));
            FillRect(reference.dc, &client, background);
            FillRect(rust.dc, &client, background);
            RECT page{0, 0, shot.width, height};
            TabCtrl_AdjustRect(tab, FALSE, &page);
            const int referenceState = SaveDC(reference.dc), rustState = SaveDC(rust.dc);
            if (!referenceState || !rustState) { ok = false; break; }
            // The visible page clips the parent tab window's paint DC.
            ExcludeClipRect(reference.dc, page.left, page.top, page.right, page.bottom);
            ExcludeClipRect(rust.dc, page.left, page.top, page.right, page.bottom);
            IntersectClipRect(reference.dc, shot.damage.left, shot.damage.top, shot.damage.right, shot.damage.bottom);
            TabDark::PaintTabControl(tab, reference.dc);
            ok &= TabDark::PaintTabControlRust(tab, rust.dc, shot.damage) && GdiFlush();
            RestoreDC(reference.dc, referenceState);
            RestoreDC(rust.dc, rustState);
            if (shot.selected == 0 && shot.camera < 0.f)
            {
                RECT last{};
                ok &= TabCtrl_GetItemRect(tab, TabCtrl_GetItemCount(tab) - 1, &last) != FALSE;
                const int x = (last.left + last.right) / 2, y = last.bottom - 1;
                ok &= GetPixel(rust.dc, x, y) == UiTheme::Color_Border() &&
                    GetPixel(reference.dc, x, y) == UiTheme::Color_Border();
            }
            for (int pixel = 0; pixel < width * height && ok; ++pixel)
                ok = (reference.pixels[pixel] & 0x00ffffff) == (rust.pixels[pixel] & 0x00ffffff);
        }
        TabDark::IndicatorSource = oldIndicator;
        DestroyWindow(tab);
        return ok && TestWrappedTabs();
    });
}
#endif

static constexpr UINT WM_APP_SYNC_MOUSE_SLOTS = WM_APP + 360;
static constexpr UINT WM_APP_ANALOG_SOURCE_STATUS_CHANGED = WM_APP + 361;
static constexpr int kSupportBannerHeightPx = 100;
static HFONT g_nativeSubTabFont = nullptr;
static bool Mad68LimitedVisible() { return (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::Mad68DualLimited) != 0; }
static bool Mix87LimitedVisible() { return (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::Mix87Limited) != 0; }
static bool CorsairLimitedVisible() { return (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::CorsairVanguard) != 0; }
static bool KnownLimitedVisible() { return Mad68LimitedVisible() || Mix87LimitedVisible(); }
static bool CommunicationWarningVisible() { return halljoy::keyboard_support::GetStatusSnapshot().communicationWarning; }
// A supported keyboard was found, but another program (for example its web
// driver in a browser tab) holds the interface HallJoy must open.
static bool KeyboardBusyVisible() { return (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::KeyboardBusy) != 0; }
static bool NuPhyVirtualGamepadVisible() { return (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::NuPhyVirtualGamepad) != 0; }
static bool AppConflictVisible() { return CommunicationWarningVisible() || KeyboardBusyVisible(); }
static bool ActionableSupportVisible() { return AppConflictVisible() || NuPhyVirtualGamepadVisible(); }
// Alumix 68 present but its firmware version was not recognized: the backend
// withholds the depth path and no analog source is connected.
static bool Alumix68Unverified() {
    const auto s = halljoy::keyboard_support::GetStatusSnapshot();
    return (s.frozenModels & halljoy::keyboard_support::RedSquareAlumix68) && !s.analogSourceConnected;
}
static bool FrozenSupportVisible() { return AppConflictVisible() || halljoy::keyboard_support::GetStatusSnapshot().frozenModels != 0; }
static bool ImplementedSupportVisible() { return ActionableSupportVisible() || (halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::ImplementedModels) != 0; }
// A keyboard from the red Sheet rows is connected and nothing else explains the
// missing analog source: say plainly that it will not be supported.
static bool UnsupportedVisible() {
    const auto s = halljoy::keyboard_support::GetStatusSnapshot();
    return s.unsupportedModel && !s.frozenModels && !s.communicationWarning && !s.analogSourceConnected &&
           halljoy::keyboard_support::UnsupportedName(s.unsupportedModel);
}
static std::wstring UnsupportedTitle() {
    const auto* name = halljoy::keyboard_support::UnsupportedName(
        halljoy::keyboard_support::GetStatusSnapshot().unsupportedModel);
    return UiCompose(L"{0}: not supported", {name ? name : L""});
}
static const wchar_t* UnsupportedBody() {
    const auto* name=halljoy::keyboard_support::UnsupportedName(halljoy::keyboard_support::GetStatusSnapshot().unsupportedModel);
    if(name && wcscmp(name,L"ASUS ROG Falcata")==0)
        return UiText(L"HallJoy does not support analog input on the reviewed stock firmware (8.00.24). The keyboard still works for normal typing.");
    if(name && wcscmp(name,L"AULA F75 HE")==0)
        return UiText(L"No usable analog input was found on the reviewed stock firmware. HallJoy support is unavailable; the keyboard keeps working normally. Research is preserved.");
    return UiText(L"HallJoy has checked this keyboard: its firmware does not provide analog key travel that HallJoy can use, so this keyboard will not be supported. It keeps working as a normal keyboard.");
}
static std::wstring FrozenSupportTitle() {
    if(Mix87LimitedVisible()) return UiCompose(L"{0}: limited analog", {L"MCHOSE Mix87 III"});
    if(Mad68LimitedVisible()) return UiCompose(L"{0}: low-quality firmware analog", {L"MAD 68 V2 Dual"});
    if(NuPhyVirtualGamepadVisible()) return UiText(L"NuPhy: Virtual Gamepad is on");
    if(KeyboardBusyVisible())return UiText(L"Keyboard HID interface is busy");
    if(CommunicationWarningVisible())return UiText(L"Keyboard communication is unstable");
    if(Alumix68Unverified()) return UiCompose(L"{0}: unrecognized firmware", {L"Red Square Alumix 68"});
    using namespace halljoy::keyboard_support;
    if(GetStatusSnapshot().frozenModels & WomierDepthPending) return UiCompose(L"{0}: waiting for key travel", {L"Womier M68 HE Pro"});
    if(GetStatusSnapshot().frozenModels & MchoseDepthPending) return UiCompose(L"{0}: waiting for key travel", {L"MCHOSE"});
    if(GetStatusSnapshot().frozenModels & UrxDepthPending) return UiCompose(L"{0}: waiting for key travel", {L"URX Core 75HE"});
    switch(GetStatusSnapshot().frozenModels) {
    case RedSquareAlumix68: return UiCompose(L"{0}: hardware testing incomplete", {L"Red Square Alumix 68"});
    case Alumix104Research: return UiCompose(L"{0}: analog research", {L"Alumix 104 Yotei"});
    case CorsairVanguard: return UiCompose(L"{0}: experimental analog", {L"CORSAIR VANGUARD PRO 96"});
    case CorsairVanguardPending: return UiCompose(L"{0}: analog not connected", {L"CORSAIR VANGUARD PRO 96"});
    case CorsairK70TklPending: return UiCompose(L"{0}: analog not connected", {L"CORSAIR K70 PRO TKL"});
    case FamilyCandidate: return UiText(L"Keyboard support is unverified");
    case NA87: return UiCompose(L"{0}: testing incomplete", {L"IROK NA87"});
    case NA87Pro: return UiCompose(L"{0}: support frozen", {L"IROK NA87 Pro"});
    case ND75: return UiCompose(L"{0}: support frozen", {L"IROK ND75"});
    case Hero84: return UiCompose(L"{0}: hardware testing incomplete", {L"AULA HERO"});
    case Mg75Pro: return UiCompose(L"{0}: hardware testing incomplete", {UiText(L"Keyboard")});
    case Slice75: return UiCompose(L"{0}: hardware testing incomplete", {L"Chilkey Slice75 HE"});
    case RongYuan: return UiCompose(L"{0}: hardware testing incomplete", {L"Akko / MonsGeek / EPOMAKER"});
    case TartarusPro: return UiCompose(L"{0}: hardware testing incomplete", {L"Tartarus Pro"});
    case SteelSeriesApex: return UiCompose(L"{0}: hardware testing incomplete", {L"SteelSeries Apex Pro"});
    case AtkHex80Family: return UiCompose(L"{0}: hardware testing incomplete", {L"ATK"});
    case MchoseFamily: return UiCompose(L"{0}: hardware testing incomplete", {L"MCHOSE"});
    case MadlionsNano68Pro: return UiCompose(L"{0}: experimental analog", {L"MADLIONS Nano 68 Pro"});
    case FuryCubeM30: return UiCompose(L"{0}: experimental analog", {L"FuryCube M30 HE"});
    case RoyalKludgeHe: return UiCompose(L"{0}: hardware testing incomplete", {L"Royal Kludge RK68 HE"});
    case LogitechRapid: return UiCompose(L"{0}: hardware testing incomplete", {L"Logitech G RAPID"});
    case MelGeekMade68Air: return UiCompose(L"{0}: hardware testing incomplete", {L"MelGeek MADE68 Air"});
    case GenericProtocol: return UiText(L"Keyboard not in the list: hardware testing incomplete");
    case Neo65: return UiCompose(L"{0}: hardware testing incomplete", {L"Neo65 SONIC HE+"});
    case SparkLinkV2: return UiCompose(L"{0}: hardware testing incomplete", {UiText(L"Keyboard")});
    case RongYuanStream: return UiCompose(L"{0}: hardware testing incomplete", {UiText(L"Keyboard")});
    case AulaRm: return UiCompose(L"{0}: hardware testing incomplete", {L"AULA"});
    case AulaWin68Standard: return UiCompose(L"{0}: experimental analog", {L"AULA WIN 68 HE"});
    case GravaStar: return UiCompose(L"{0}: hardware testing incomplete", {L"GravaStar"});
    case Ipi: return UiCompose(L"{0}: hardware testing incomplete", {L"IPI / QBZ"});
    case Redragon: return UiCompose(L"{0}: hardware testing incomplete", {L"Redragon"});
    case NuPhy: return UiCompose(L"{0}: compatibility review incomplete", {L"NuPhy"});
    case AttackShark: return UiCompose(L"{0}: testing incomplete", {L"ATTACK SHARK"});
    case Azoth96: return UiCompose(L"{0}: support frozen", {L"ROG Azoth 96 HE"});
    case X68: return UiCompose(L"{0}: support frozen", {L"Attack Shark X68 HE"});
    default: return UiText(L"Connected keyboards: support needs testing");
    }
}
static const wchar_t* FrozenSupportBody() {
    if(CorsairLimitedVisible()) return UiText(L"Stock firmware 2.8.171; 0.1 mm depth steps. Close CORSAIR WEB HUB and other keyboard apps. Do not recalibrate or change switches/settings while HallJoy is active; pause and resume afterwards. Typing latency and USB behavior still need hardware testing.");
    if(Mix87LimitedVisible()) return UiText(L"Very shallow presses are not reported by this firmware. Analog mode is saved in the keyboard and stays enabled after closing HallJoy.");
    if(Mad68LimitedVisible()) return UiText(L"This firmware has no suitable analog protocol. This is the best available method: shallow input is lost, small changes are delayed, and normal typing is blocked. Exit HallJoy to restore typing.");
    if(NuPhyVirtualGamepadVisible()) return UiText(L"HallJoy is not receiving analog key travel from this keyboard. Turn off Virtual Gamepad in NuPhy IO and reconnect the keyboard.");
    if(KeyboardBusyVisible())return UiText(L"Windows reported a sharing or lock violation on a keyboard HID interface. HallJoy will retry automatically. The log records where access failed.");
    if(CommunicationWarningVisible())return UiText(L"Another app may be interfering. Close keyboard configuration apps and browser configurator tabs, then try again. Keep software required for analog input running. If this continues, check the USB connection.");
    const auto models=halljoy::keyboard_support::GetStatusSnapshot().frozenModels;
    if(models & (halljoy::keyboard_support::WomierDepthPending | halljoy::keyboard_support::MchoseDepthPending | halljoy::keyboard_support::UrxDepthPending))
        return UiText(L"HallJoy identified your keyboard. Press a key to check analog input. If this message stays on screen, click Open log.");
    if(models & halljoy::keyboard_support::CorsairK70TklPending)
        return UiText(L"HallJoy found the keyboard. The analog check requires stock firmware 1.12.54 and ANSI, ISO or JIS. Open log and send HallJoy.log if it fails to connect.");
    if(models & halljoy::keyboard_support::CorsairVanguardPending)
        return UiText(L"HallJoy found the keyboard but has not validated its firmware, layout, calibration and live sensor data. Open log and send HallJoy.log. Only reviewed firmware 2.8.171 and ANSI/ISO/JIS layouts are admitted.");
    if(Alumix68Unverified())
        return UiText(L"Red Square Alumix 68 is connected, but this firmware version is not recognized. Analog input is not enabled to avoid reading the wrong data. Report the HallJoy.log on Discord so this version can be added.");
    if(models==halljoy::keyboard_support::Alumix104Research)
        return UiText(L"Keyboard detected. Analog input is not confirmed yet. Press the test keys. When the window title asks for the log, close HallJoy and send HallJoy.log.");
    if(models & halljoy::keyboard_support::MadlionsNano68Pro)
        return UiText(L"Tested firmware image: stock v1.08. Close FGG HUB before using HallJoy. Pause HallJoy before changing keyboard settings.");
    if(models & halljoy::keyboard_support::FuryCubeM30)
        return UiText(L"Requires the first keyboard profile and reviewed firmware 1.11. Pause HallJoy before changing keyboard settings.");
    if(models & halljoy::keyboard_support::AulaWin68Standard)
        return UiText(L"USB analog uses the factory key positions. Close the AULA web configurator before using HallJoy. This model still needs hardware testing.");
    if(models==halljoy::keyboard_support::TartarusPro)
        return UiText(L"Support is enabled; hardware testing is incomplete. Keep Razer Synapse running. HallJoy uses factory key positions; Synapse remaps are not imported.");
    if(models==halljoy::keyboard_support::GenericProtocol)
        return UiText(L"This keyboard is not in HallJoy's list, but it uses a supported protocol, so analog input is enabled. Key positions come from the keyboard itself; range and behavior are not verified. Report it on Discord with HallJoy.log so the model can be added.");
    if(models==halljoy::keyboard_support::NuPhy)
        return UiText(L"The analog report mapping for this firmware is not verified. This model is not yet listed as supported. Report problems on Discord.");
    if(models==halljoy::keyboard_support::FamilyCandidate)
        return UiText(L"This USB identity is shared by several keyboard models. Exact model support is unverified. Join Discord to help identify and test it.");
    constexpr auto available=halljoy::keyboard_support::ImplementedModels;
    if(models && !(models & ~available))
        return UiText(L"Support is implemented; hardware testing is incomplete. Analog range or behavior may need adjustment. Report problems on Discord.");
    if(models & available)
        return UiText(L"Some connected keyboards have unverified support and may not work reliably. Other frozen support is unavailable in this build. Join Discord to help test.");
    return UiText(L"Experimental support is frozen and unavailable in this build. Join Discord to help with testing and development.");
}
// Mouse settings currently work poorly and are disabled in the UI.
// Keep the implementation as a foundation for future fixes; do not delete it.
static constexpr bool kMouseSettingsPageEnabled = false;
// Game profiles v2 (docs/current/GAME_PROFILES_V2_2026-10-03.md).
static constexpr bool kProfilesPageEnabled = true;

static HWND g_hSupportBanner = nullptr;
static HWND g_hProfileSelector = nullptr;
static int g_shownSubTab = 0; // page actually displayed (end of a transition)
static bool g_profileVisualPending = false;
static HWND g_hPausePreview = nullptr;

// Scaling shortcut
static int S(HWND hwnd, int px) { return WinUtil_ScalePx(hwnd, px); }
static void SetSelectedHid(uint16_t hid);
static LRESULT CALLBACK KeyBtnSubclassProc(HWND hBtn, UINT msg, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR dwRefData);

static constexpr uint16_t kMouseSlotHids[] = {
    kMouseBindHidLButton,
    kMouseBindHidRButton,
    kMouseBindHidMButton,
    kMouseBindHidX1,
    kMouseBindHidX2,
    kMouseBindHidWheelUp,
    kMouseBindHidWheelDown
};
static std::vector<HWND> g_mouseButtons;
static bool g_mouseSlotsVisible = false;

// Direct2D canvas that renders the keyboard and the mouse panel in one pass.
// Key and mouse buttons below it only take input; their WM_PAINT asks for a
// canvas frame. Without a canvas (Direct2D unavailable) they owner-draw.
static HWND g_keyboardCanvas = nullptr;
static bool g_canvasOrderDirty = true;
// Per-key data the canvas needs every frame. It changes only with layout,
// labels, enable/visibility state, so it is cached instead of five window
// queries per key per frame; key-window events mark it dirty.
static bool g_canvasKeysDirty = true;
static bool g_rustWindowLayoutEnabled = false;
static bool g_haveKeyTransform = false;
static HallJoyKeyTransform g_keyTransform{};
static std::vector<RECT> g_appliedKeyBounds;
static std::shared_ptr<const KeyboardLayoutSnapshot> g_previewLayout;
static std::vector<HallJoyKeyboardHitRegion> g_keyHits;
static bool g_haveHitTransform = false;
static HallJoyKeyTransform g_hitTransform{};
static bool g_previewSizing = false;
static bool g_previewKeyWindowsHidden = false;
static void MarkCanvasKeysDirty() { g_canvasKeysDirty = true; }

static void RequestKeyboardCanvasFrame()
{
    if (g_keyboardCanvas) halljoy::keyboard_canvas::RequestFrame(g_keyboardCanvas);
}

extern "C" void KeyboardPageMain_RequestCanvasFrame()
{
    RequestKeyboardCanvasFrame();
}

bool KeyboardPageMain_HasSharedPreview()
{
    return g_rustWindowLayoutEnabled && g_keyboardCanvas;
}

bool KeyboardPageMain_UsesHitModel(HWND page)
{
    return page && KeyboardPageMain_HasSharedPreview() && g_haveHitTransform &&
        GetParent(g_keyboardCanvas) == page;
}

#if defined(HALLJOY_RUST_MAPPING)
static size_t PreviewHit(POINT point, int snapPx = -1, bool paletteDrop = false)
{
    return halljoy_keyboard_hit_test_v1(g_keyHits.data(), g_keyHits.size(),
        point.x, point.y, snapPx, paletteDrop ? 1u : 0u);
}
#endif

bool KeyboardPageMain_FindModelKey(HWND page, POINT screen, int snapPx, bool paletteDrop,
    uint16_t& hid, RECT& screenBounds)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (!KeyboardPageMain_UsesHitModel(page) || !IsWindowVisible(page)) return false;
    if (snapPx < 0)
    {
        const HWND window = WindowFromPoint(screen);
        if (window != page && window != g_keyboardCanvas &&
            std::find(g_keyButtons.begin(), g_keyButtons.end(), window) == g_keyButtons.end() &&
            std::find(g_mouseButtons.begin(), g_mouseButtons.end(), window) == g_mouseButtons.end())
            return false;
    }
    POINT point = screen;
    ScreenToClient(page, &point);
    const auto index = PreviewHit(point, snapPx, paletteDrop);
    if (index == g_keyHits.size() || g_keyHits[index].hid == 0) return false;
    hid = static_cast<uint16_t>(g_keyHits[index].hid);
    screenBounds = g_keyHits[index].bounds;
    MapWindowPoints(page, nullptr, reinterpret_cast<POINT*>(&screenBounds), 2);
    return true;
#else
    (void)page; (void)screen; (void)snapPx; (void)paletteDrop; (void)hid; (void)screenBounds;
    return false;
#endif
}

bool KeyboardPageMain_GetModelKeyBounds(HWND page, uint16_t hid, RECT& screenBounds)
{
    if (!hid || !KeyboardPageMain_UsesHitModel(page) || !IsWindowVisible(page)) return false;
    const auto key = std::find_if(g_keyHits.rbegin(), g_keyHits.rend(),
        [hid](const auto& region) { return region.hid == hid; });
    if (key == g_keyHits.rend()) return false;
    screenBounds = key->bounds;
    MapWindowPoints(page, nullptr, reinterpret_cast<POINT*>(&screenBounds), 2);
    return true;
}

static bool KeyDrawnByCanvas(HWND button)
{
    return g_keyboardCanvas && GetParent(button) == GetParent(g_keyboardCanvas);
}

static bool MouseSlotsShouldBeVisible()
{
    return Settings_GetMouseToStickEnabled();
}

static void ComputeMousePanelRect(HWND hWnd, RECT& outRc);

// Version 3 / EC-M QR for kDiscordInviteUrl; DrawSupportQr adds four quiet modules.
static constexpr const char* kDiscordQrRows[] = {
    "11111110100001110001101111111", "10000010101011001000001000001", "10111010010110001011001011101", "10111010111100110000101011101", "10111010011000101010001011101", "10000010001001011101101000001", "11111110101010101010101111111", "00000000101010011100000000000", "10110111001001010011101001011", "01110000011011110111011110001", "10101011001001001000111010110", "01111100100110001001010000001", "10011110001100110101100001100", "11000001101100101100011000111", "10011111000101011011101110111", "01110001001000101011111010010", "10110010101100111111110011010", "00110101011000101100000101110", "10011010011001111100100110100", "00011101101011100101000110100", "01111010010111101101111111100", "00000000101110011000100011111", "11111110110100110111101011010", "10000010111011110010100011011", "10111010001010000100111110101", "10111010111111000101000111010", "10111010100100001000000100101", "10000010000011110000101011010", "11111110111010000101101000010",
};
static void ResizeSubUi(HWND hWnd, bool tabSetChanged = false);
static halljoy::support_banner::Session g_supportBannerSession{GetTickCount64()};
static constexpr UINT_PTR kSupportDismissTimer = 3;
enum class SupportBannerAction { None, Join, Copy, Log, Mix87Mode, Dismiss };
static constexpr UINT_PTR kMix87ModeTimer = 2;
static std::uint64_t g_supportLogRequest = 0;
static ULONGLONG g_supportLogDeadline = 0;
static constexpr UINT_PTR kSupportLogTimer = 1;
struct SupportBannerLayout { RECT title{}, body{}, join{}, copy{}, log{}, qr{}, mode{}, close{}; int height = 0; };
enum class SupportBannerKind { Prompt, Details, LogOnly, ModeAndLog };
static SupportBannerAction g_supportBannerHot = SupportBannerAction::None;
static SupportBannerAction g_supportBannerPressed = SupportBannerAction::None;
static const wchar_t* SupportPrompt() { return UiText(L"Want to help add support for your analogue keyboard?"); }

static HFONT SupportBanner_Font(UINT dpi, bool heading)
{
    // Scalable counterpart of the MS Sans Serif GUI font used by HallJoy's
    // native controls. Do not introduce a separate Segoe UI family here.
    return CreateFontW(-MulDiv(heading ? 24 : 16, dpi, 96), 0, 0, 0,
        heading ? FW_BOLD : FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
        OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
        DEFAULT_PITCH | FF_DONTCARE, L"Microsoft Sans Serif");
}

static HFONT SupportBanner_Font(HWND hwnd, bool heading)
{
    return SupportBanner_Font(WinUtil_GetDpiForWindowCompat(hwnd), heading);
}

static int SupportBanner_TextWidth(HDC dc, const wchar_t* text)
{
    RECT measured{};
    DrawTextW(dc, text, -1, &measured, DT_SINGLELINE | DT_CALCRECT);
    return measured.right;
}

static SupportBannerLayout SupportBanner_Layout(HDC dc, int width, UINT dpi,
    SupportBannerKind kind, bool dismissible, bool showClose)
{
    const auto scale = [dpi](int px) { return MulDiv(px, dpi, 96); };
    const int pad = scale(16), gap = scale(10), qrSize = scale(94);
    const int buttonHeight = scale(32);
    const int closeWidth = dismissible ? scale(34) : 0;
    const bool prompt = kind == SupportBannerKind::Prompt;
    const bool hasInvite = prompt || kind == SupportBannerKind::Details;

    const auto deviceDpi = static_cast<unsigned>(GetDeviceCaps(dc, LOGPIXELSY));
    const HFONT heading = SupportBanner_Font(dpi, true);
    const HFONT body = SupportBanner_Font(dpi, false);
    const auto fallback = static_cast<HFONT>(GetStockObject(SYSTEM_FONT));
    const auto original = SelectObject(dc, UiLocaleFont(heading ? heading : fallback, deviceDpi));
    TEXTMETRICW metrics{};
    GetTextMetricsW(dc, &metrics);
    const int titleBottom = scale(9) + metrics.tmHeight + scale(4);

    // Measure with the same locale substitution and GDI flags as the renderer.
    SelectObject(dc, UiLocaleFont(body ? body : fallback, deviceDpi));
    const auto buttonWidth = [&](const wchar_t* title, int minimum) {
        return std::max(scale(minimum), SupportBanner_TextWidth(dc, title) + scale(24));
    };
    const int joinW = hasInvite ? buttonWidth(UiText(L"Join Discord"), 112) : 0;
    const int copyW = hasInvite ? buttonWidth(UiText(L"Copy link"), 88) : 0;
    const int logW = buttonWidth(UiText(L"Open log"), 96);
    const int modeW = kind == SupportBannerKind::ModeAndLog
        ? std::max(scale(220), SupportBanner_TextWidth(dc, UiText(L"Analog mode")) + scale(38)) : 0;
    const int promptW = prompt ? SupportBanner_TextWidth(dc, SupportPrompt()) : 0;
    SelectObject(dc, original);
    if (heading) DeleteObject(heading);
    if (body) DeleteObject(body);

    SupportBannerLayout result{};
    if (showClose)
        result.close = {width - scale(34), scale(10), width - scale(6), scale(38)};
    const int qrRight = width - closeWidth - scale(10);
    const bool showQr = hasInvite && qrRight - qrSize - 2 * pad >= std::max({joinW, copyW, logW});
    const int textRight = std::max(pad + 1, (showQr ? qrRight - qrSize : width - closeWidth) - pad);
    result.title = {pad, scale(9), textRight, titleBottom};

    const bool inlineButtons = prompt && pad + promptW + 3 * gap + joinW + copyW + logW <= textRight;
    int x = inlineButtons ? pad + promptW + gap : pad;
    int y = scale(114);
    if (prompt) {
        const int bodyTop = std::max(scale(inlineButtons ? 51 : 39), titleBottom);
        result.body = {pad, bodyTop, inlineButtons ? x - gap : textRight,
            bodyTop + (inlineButtons ? buttonHeight : scale(21))};
        y = inlineButtons ? bodyTop : std::max(scale(62), static_cast<int>(result.body.bottom) + scale(2));
    } else {
        result.body = {pad, titleBottom + scale(hasInvite ? 4 : 8), textRight, scale(108)};
    }

    const auto place = [&](RECT& rect, int size) {
        if (x != pad && x + size > textRight) {
            x = pad;
            y += buttonHeight + gap;
        }
        rect = {x, y, std::min(x + size, textRight), y + buttonHeight};
        x = rect.right + gap;
    };
    if (hasInvite) {
        place(result.join, joinW);
        place(result.copy, copyW);
    }
    if (modeW)
        place(result.mode, modeW);
    place(result.log, logW);
    result.height = std::max(scale(prompt ? kSupportBannerHeightPx : 154), static_cast<int>(result.log.bottom) + scale(6));
    if (showQr) {
        const int qrTop = (result.height - qrSize) / 2;
        result.qr = {qrRight - qrSize, qrTop, qrRight, qrTop + qrSize};
    }
    return result;
}

static SupportBannerLayout SupportBanner_GetLayout(HWND hwnd, int width)
{
    const auto kind = Mix87LimitedVisible() ? SupportBannerKind::ModeAndLog :
        (ActionableSupportVisible() || UnsupportedVisible()) ? SupportBannerKind::LogOnly :
        FrozenSupportVisible() ? SupportBannerKind::Details : SupportBannerKind::Prompt;
    const bool dismissible = halljoy::support_banner::Dismissible(halljoy::keyboard_support::GetStatusSnapshot());
    HDC dc = GetDC(hwnd);
    const auto result = SupportBanner_Layout(dc, width, WinUtil_GetDpiForWindowCompat(hwnd),
        kind, dismissible, dismissible && g_supportBannerSession.Ready(GetTickCount64()));
    ReleaseDC(hwnd, dc);
    return result;
}

bool KeyboardUI_TestSupportBannerButtonWidths()
{
    using namespace halljoy::ui_language;
    const auto previousLanguage = Get();
    HDC dc = CreateCompatibleDC(nullptr);
    if (!dc) return false;
    bool ok = true;
    for (unsigned language = 0; language < count; ++language) {
        Set(static_cast<Language>(language));
        for (const UINT dpi : {96u, 120u, 144u, 192u}) {
            HFONT font = SupportBanner_Font(dpi, false);
            if (!font) { ok = false; continue; }
            const auto previous = SelectObject(dc, UiLocaleFont(font, GetDeviceCaps(dc, LOGPIXELSY)));
            for (const int logicalWidth : {300, 420, 820, 1100}) {
                const int width = MulDiv(logicalWidth, dpi, 96);
                for (const auto kind : {SupportBannerKind::Prompt, SupportBannerKind::Details,
                        SupportBannerKind::LogOnly, SupportBannerKind::ModeAndLog}) {
                    const bool dismissible = kind == SupportBannerKind::Details;
                    const auto layout = SupportBanner_Layout(dc, width, dpi, kind, dismissible, dismissible);
                    const std::array buttons{std::pair{layout.join, UiText(L"Join Discord")},
                        std::pair{layout.copy, UiText(L"Copy link")},
                        std::pair{layout.log, UiText(L"Open log")},
                        std::pair{layout.mode, UiText(L"Analog mode")}};
                    const bool hasInvite = kind == SupportBannerKind::Prompt || kind == SupportBannerKind::Details;
                    ok &= !IsRectEmpty(&layout.log) && (!IsRectEmpty(&layout.join) == hasInvite) &&
                        (!IsRectEmpty(&layout.copy) == hasInvite) &&
                        (!IsRectEmpty(&layout.mode) == (kind == SupportBannerKind::ModeAndLog));
                    for (std::size_t i = 0; i < buttons.size(); ++i) {
                        const auto& [rect, label] = buttons[i];
                        if (IsRectEmpty(&rect)) continue;
                        const int padding = MulDiv(i == 3 ? 38 : 24, dpi, 96);
                        ok &= rect.right - rect.left >= SupportBanner_TextWidth(dc, label) + padding &&
                            rect.left >= 0 && rect.right <= width && rect.top >= 0 && rect.bottom < layout.height;
                        RECT overlap{};
                        ok &= !IntersectRect(&overlap, &rect, &layout.qr) && !IntersectRect(&overlap, &rect, &layout.close);
                        for (std::size_t j = 0; j < i; ++j)
                            ok &= !IntersectRect(&overlap, &rect, &buttons[j].first);
                    }
                }
            }
            SelectObject(dc, previous);
            DeleteObject(font);
        }
    }
    DeleteDC(dc);
    Set(previousLanguage);
    return ok;
}

static SupportBannerAction SupportBanner_HitTest(const SupportBannerLayout& layout, POINT point)
{
    if (PtInRect(&layout.close, point)) return SupportBannerAction::Dismiss;
    if (PtInRect(&layout.mode, point)) return SupportBannerAction::Mix87Mode;
    if (PtInRect(&layout.log, point)) return SupportBannerAction::Log;
    if (PtInRect(&layout.join, point)) return SupportBannerAction::Join;
    if (PtInRect(&layout.copy, point)) return SupportBannerAction::Copy;
    return SupportBannerAction::None;
}

static bool SupportBanner_CopyInvite(HWND hWnd)
{
    if (!OpenClipboard(hWnd)) return false;
    bool copied = false;
    if (EmptyClipboard())
    {
        HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, sizeof(kDiscordInviteUrl));
        if (memory)
        {
            void* destination = GlobalLock(memory);
            if (destination)
            {
                memcpy(destination, kDiscordInviteUrl, sizeof(kDiscordInviteUrl));
                GlobalUnlock(memory);
                if (SetClipboardData(CF_UNICODETEXT, memory)) { copied = true; memory = nullptr; }
            }
            if (memory) GlobalFree(memory);
        }
    }
    CloseClipboard();
    return copied;
}

static void DrawSupportQr(Gdiplus::Graphics& g, HWND hWnd, const RECT& tile)
{
    // Warm rose paper and burgundy ink match the card. Keep the required
    // quiet zone, without an extra decorative frame or padding.
    CustomPage_DrawRoundRect(g, tile, (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(250, 229, 186) : RGB(210, 215, 224)) : RGB(239, 209, 216), (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(250, 229, 186) : RGB(210, 215, 224)) : RGB(239, 209, 216), (float)S(hWnd, 5));
    constexpr int kModules = 29, kQuiet = 4;
    // Snap every boundary to a pixel instead of rounding the module size down:
    // the code fills its tile at every DPI, with no blur or gaps between cells.
    constexpr int total = kModules + kQuiet * 2;
    const int size = static_cast<int>(tile.right - tile.left);
    const auto edge = [size](int module) { return MulDiv(module, size, total); };
    Gdiplus::SolidBrush ink((FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? Gdiplus::Color(255, 62, 42, 12) : Gdiplus::Color(255, 38, 43, 52)) : Gdiplus::Color(255, 73, 31, 43));
    const auto smoothing = g.GetSmoothingMode();
    g.SetSmoothingMode(Gdiplus::SmoothingModeNone);
    for (int y = 0; y < kModules; ++y)
        for (int x = 0; x < kModules; ++x)
            if (kDiscordQrRows[y][x] == '1')
            {
                const int left = edge(x + kQuiet), top = edge(y + kQuiet);
                g.FillRectangle(&ink, static_cast<int>(tile.left) + left, static_cast<int>(tile.top) + top,
                    edge(x + kQuiet + 1) - left, edge(y + kQuiet + 1) - top);
            }
    g.SetSmoothingMode(smoothing);
}

static LRESULT CALLBACK SupportBannerProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (msg == WM_CREATE) {
        const auto now = GetTickCount64();
        const auto elapsed = now - g_supportBannerSession.startedAt;
        if (elapsed < halljoy::support_banner::Session::delayMs)
            SetTimer(hWnd, kSupportDismissTimer,
                static_cast<UINT>(halljoy::support_banner::Session::delayMs - elapsed), nullptr);
    }
    if (msg == WM_TIMER && wParam == kSupportDismissTimer) {
        KillTimer(hWnd, kSupportDismissTimer); // One wake-up, including while hidden.
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_TIMER && wParam == kSupportLogTimer) {
        const bool ready = SupportLog_CompletedSnapshot() >= g_supportLogRequest;
        if (!ready && GetTickCount64() < g_supportLogDeadline) return 0;
        KillTimer(hWnd, kSupportLogTimer);
        if (ready) {
            const auto argument = L"\"" + SupportLog_Directory() + L"\\HallJoy.log\"";
            wchar_t system[MAX_PATH]{};
            GetSystemDirectoryW(system, _countof(system));
            const auto editor = std::wstring(system) + L"\\notepad.exe";
            if (reinterpret_cast<INT_PTR>(ShellExecuteW(hWnd, L"open", editor.c_str(), argument.c_str(), nullptr, SW_SHOWNORMAL)) > 32) return 0;
            MessageBoxW(hWnd, UiText(L"Could not open the log in Notepad. Use Open HallJoy folder in Global settings."), L"HallJoy", MB_ICONWARNING);
        } else {
            wchar_t error[256]{};
            const DWORD errorCode = SupportLog_LastError();
            if (errorCode) swprintf_s(error, UiText(L"Could not save the support log. Windows error: %lu. Please try again."), errorCode);
            else wcscpy_s(error, UiText(L"Saving the support log timed out. Please try again."));
            MessageBoxW(hWnd, error, L"HallJoy", MB_ICONWARNING);
        }
        return 0;
    }
    if (msg == WM_TIMER && wParam == kMix87ModeTimer) {
        if(IsWindowVisible(hWnd) && !IsIconic(GetAncestor(hWnd,GA_ROOT)))InvalidateRect(hWnd,nullptr,FALSE);return 0;
    }
    if (msg == WM_SHOWWINDOW) {
        if(wParam && Mix87LimitedVisible())SetTimer(hWnd,kMix87ModeTimer,500,nullptr);
        else KillTimer(hWnd,kMix87ModeTimer);
    }
    if (msg == WM_DESTROY) { KillTimer(hWnd, kSupportLogTimer); KillTimer(hWnd,kMix87ModeTimer); KillTimer(hWnd,kSupportDismissTimer); }
    if (msg == WM_ERASEBKGND) return 1;
    if (msg == WM_SIZE)
    {
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_PAINT)
    {
        PAINTSTRUCT ps{};
        HDC screen = BeginPaint(hWnd, &ps);
        RECT rc{};
        GetClientRect(hWnd, &rc);
        // Compose the full card offscreen. Hover paints cannot expose the
        // cleared background between the QR and text drawing operations.
        HDC hdc = CreateCompatibleDC(screen);
        HBITMAP bitmap = CreateCompatibleBitmap(screen, std::max(1L, rc.right), std::max(1L, rc.bottom));
        if (!hdc || !bitmap)
        {
            if (bitmap) DeleteObject(bitmap);
            if (hdc) DeleteDC(hdc);
            EndPaint(hWnd, &ps);
            return 0;
        }
        HGDIOBJ oldBitmap = SelectObject(hdc, bitmap);
        {
        const SupportBannerLayout layout = SupportBanner_GetLayout(hWnd, rc.right);
        FillRect(hdc, &rc, UiTheme::Brush_PanelBg());
        const int saved = SaveDC(hdc);
        HFONT headingFont = SupportBanner_Font(hWnd, true);
        HFONT bodyFont = SupportBanner_Font(hWnd, false);
        SelectObject(hdc, headingFont ? headingFont : GetStockObject(SYSTEM_FONT));
        Gdiplus::Graphics g(hdc);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        CustomPage_DrawRoundRect(g, rc, (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(53, 42, 24) : RGB(35, 38, 44)) : RGB(51, 30, 35), (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(140, 102, 40) : RGB(100, 110, 125)) : RGB(118, 61, 72),
            (float)S(hWnd, 8));
        RECT accent{S(hWnd, 1), S(hWnd, 13), S(hWnd, 4), rc.bottom - S(hWnd, 13)};
        CustomPage_DrawRoundRect(g, accent, (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(239, 179, 70) : RGB(155, 166, 185)) : RGB(214, 103, 122), (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(239, 179, 70) : RGB(155, 166, 185)) : RGB(214, 103, 122), 1.0f);
        CustomPage_DrawText(hdc, FrozenSupportVisible() ? FrozenSupportTitle() : UnsupportedVisible() ? UnsupportedTitle() : std::wstring(UiText(L"No supported analogue keyboard detected")), layout.title,
            (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(255, 205, 112) : RGB(210, 218, 230)) : RGB(245, 164, 182), DT_LEFT | DT_TOP | DT_SINGLELINE | DT_END_ELLIPSIS);

        SelectObject(hdc, bodyFont ? bodyFont : GetStockObject(SYSTEM_FONT));
        CustomPage_DrawText(hdc, FrozenSupportVisible() ? FrozenSupportBody() : UnsupportedVisible() ? UnsupportedBody() : SupportPrompt(), layout.body, UiTheme::Color_Text(),
            FrozenSupportVisible() || UnsupportedVisible() ? DT_LEFT | DT_TOP | DT_WORDBREAK : DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        if(Mix87LimitedVisible()) {
            const auto mode=MchoseMix87_GetMode();
            const bool ready=mode.state==Mix87ModeState::Enabled || mode.state==Mix87ModeState::Disabled;
            CustomPage_DrawCheckbox(g,hdc,hWnd,layout.mode,UiText(L"Analog mode"),mode.state==Mix87ModeState::Enabled,ready);
        }
        CustomPage_DrawButton(g, hdc, layout.log, UiText(L"Open log"),
            g_supportBannerHot == SupportBannerAction::Log, g_supportBannerPressed == SupportBannerAction::Log, true);
        if (!ActionableSupportVisible() && !Mix87LimitedVisible() && !UnsupportedVisible()) {
        CustomPage_DrawButton(g, hdc, layout.join, UiText(L"Join Discord"),
            g_supportBannerHot == SupportBannerAction::Join, g_supportBannerPressed == SupportBannerAction::Join, true);
        CustomPage_DrawButton(g, hdc, layout.copy, UiText(L"Copy link"),
            g_supportBannerHot == SupportBannerAction::Copy, g_supportBannerPressed == SupportBannerAction::Copy, true);
        SelectObject(hdc, GetStockObject(SYSTEM_FONT));
        if (!IsRectEmpty(&layout.qr)) DrawSupportQr(g, hWnd, layout.qr);
        }
        if (!IsRectEmpty(&layout.close)) {
            const bool hot = g_supportBannerHot == SupportBannerAction::Dismiss;
            CustomPage_DrawRoundRect(g, layout.close, hot ? RGB(68,55,38) : RGB(53,42,24),
                hot ? UiTheme::Color_TextMuted() : RGB(140,102,40), static_cast<float>(S(hWnd,5)));
            Gdiplus::Pen pen(Gdiplus::Color(255,235,235,235), static_cast<float>(S(hWnd,2)));
            const int inset = S(hWnd,9);
            const int left=static_cast<int>(layout.close.left)+inset, right=static_cast<int>(layout.close.right)-inset;
            const int top=static_cast<int>(layout.close.top)+inset, bottom=static_cast<int>(layout.close.bottom)-inset;
            g.DrawLine(&pen,left,top,right,bottom);
            g.DrawLine(&pen,right,top,left,bottom);
        }
        RestoreDC(hdc, saved);
        if (headingFont) DeleteObject(headingFont);
        if (bodyFont) DeleteObject(bodyFont);
        }
        BitBlt(screen, ps.rcPaint.left, ps.rcPaint.top,
            ps.rcPaint.right - ps.rcPaint.left, ps.rcPaint.bottom - ps.rcPaint.top,
            hdc, ps.rcPaint.left, ps.rcPaint.top, SRCCOPY);
        SelectObject(hdc, oldBitmap);
        DeleteObject(bitmap);
        DeleteDC(hdc);
        EndPaint(hWnd, &ps);
        return 0;
    }
    if (msg == WM_MOUSEMOVE)
    {
        RECT rc{}; GetClientRect(hWnd, &rc);
        const POINT point{ static_cast<LONG>(static_cast<short>(LOWORD(lParam))),
            static_cast<LONG>(static_cast<short>(HIWORD(lParam))) };
        const auto hot = SupportBanner_HitTest(SupportBanner_GetLayout(hWnd, rc.right), point);
        if (hot != g_supportBannerHot) { g_supportBannerHot = hot; InvalidateRect(hWnd, nullptr, FALSE); }
        TRACKMOUSEEVENT track{ sizeof(track), TME_LEAVE, hWnd, 0 };
        TrackMouseEvent(&track);
        return 0;
    }
    if (msg == WM_CAPTURECHANGED || msg == WM_CANCELMODE || msg == WM_SHOWWINDOW)
    {
        g_supportBannerPressed = SupportBannerAction::None;
        g_supportBannerHot = SupportBannerAction::None;
        if (msg == WM_CANCELMODE && GetCapture() == hWnd) ReleaseCapture();
        InvalidateRect(hWnd, nullptr, FALSE);
    }
    if (msg == WM_MOUSELEAVE)
    {
        g_supportBannerHot = g_supportBannerPressed = SupportBannerAction::None;
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_SETCURSOR)
    {
        POINT point{}; GetCursorPos(&point); ScreenToClient(hWnd, &point);
        RECT rc{}; GetClientRect(hWnd, &rc);
        const auto hit = SupportBanner_HitTest(SupportBanner_GetLayout(hWnd, rc.right), point);
        SetCursor(LoadCursorW(nullptr, hit == SupportBannerAction::None ? IDC_ARROW : IDC_HAND));
        return TRUE;
    }
    if (msg == WM_LBUTTONDOWN)
    {
        RECT rc{}; GetClientRect(hWnd, &rc);
        g_supportBannerPressed = SupportBanner_HitTest(SupportBanner_GetLayout(hWnd, rc.right),
            { static_cast<LONG>(static_cast<short>(LOWORD(lParam))), static_cast<LONG>(static_cast<short>(HIWORD(lParam))) });
        if (g_supportBannerPressed != SupportBannerAction::None) { SetCapture(hWnd); InvalidateRect(hWnd, nullptr, FALSE); }
        return 0;
    }
    if (msg == WM_LBUTTONUP)
    {
        const auto pressed = g_supportBannerPressed;
        g_supportBannerPressed = SupportBannerAction::None;
        if (GetCapture() == hWnd) ReleaseCapture();
        RECT rc{}; GetClientRect(hWnd, &rc);
        const auto hit = SupportBanner_HitTest(SupportBanner_GetLayout(hWnd, rc.right),
            { static_cast<LONG>(static_cast<short>(LOWORD(lParam))), static_cast<LONG>(static_cast<short>(HIWORD(lParam))) });
        InvalidateRect(hWnd, nullptr, FALSE);
        if (pressed == hit && hit != SupportBannerAction::None)
        {
            if (hit == SupportBannerAction::Dismiss) {
                if (g_supportBannerSession.Dismiss(GetTickCount64(), halljoy::keyboard_support::GetStatusSnapshot())) {
                    ShowWindow(hWnd, SW_HIDE);
                    halljoy::tab_transition::InvalidateCache();
                    ResizeSubUi(GetParent(hWnd));
                    InvalidateRect(GetParent(hWnd), nullptr, FALSE);
                }
            }
            else if(hit==SupportBannerAction::Mix87Mode) {
                const auto mode=MchoseMix87_GetMode();
                (void)MchoseMix87_RequestMode(mode,mode.state!=Mix87ModeState::Enabled);
                SetTimer(hWnd,kMix87ModeTimer,500,nullptr);
            }
            else if (hit == SupportBannerAction::Log) {
                g_supportLogRequest = SupportLog_RequestSnapshot();
                g_supportLogDeadline = GetTickCount64() + 12000;
                if (!SetTimer(hWnd, kSupportLogTimer, 100, nullptr))
                    MessageBoxW(hWnd, UiText(L"Could not open the log. Please try again."), L"HallJoy", MB_ICONWARNING);
            }
            else if (hit == SupportBannerAction::Copy)
            {
                if (!SupportBanner_CopyInvite(hWnd))
                    MessageBoxW(hWnd, UiText(L"Could not copy the Discord invite. Please try again."), L"HallJoy", MB_ICONWARNING);
            }
            else if (reinterpret_cast<INT_PTR>(ShellExecuteW(hWnd, L"open", kDiscordInviteUrl,
                nullptr, nullptr, SW_SHOWNORMAL)) <= 32)
            {
                MessageBoxW(hWnd, UiText(L"Could not open the Discord invite. Please copy the link instead."), L"HallJoy", MB_ICONWARNING);
            }
        }
        return 0;
    }
    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

static void RefreshTrackedHids()
{
    std::vector<uint16_t> tracked;
    tracked.reserve(g_hids.size() + _countof(kMouseSlotHids));
    for (uint16_t hid : g_hids)
    {
        if (!halljoy::keycode::IsSupported(hid)) continue;
        if (MouseBind_IsPseudoHid(hid)) continue;
        tracked.push_back(hid);
    }
    if (g_mouseSlotsVisible)
    {
        for (uint16_t hid : kMouseSlotHids)
            tracked.push_back(hid);
    }
    BackendUI_SetTrackedHids(tracked.data(), (int)tracked.size());
}

struct KeyboardViewMetrics
{
    float scale = 1.0f;
    int offsetX = 0;
    int offsetY = 0;
    int scaledW = 0;
    int scaledH = 0;
};

static void ComputeKeyboardViewMetrics(HWND hWnd, KeyboardViewMetrics& out)
{
    const KeyDef* keys = g_previewLayout ? g_previewLayout->keys.data() : KeyboardLayout_Data();
    const int n = g_previewLayout ? static_cast<int>(g_previewLayout->keys.size()) : KeyboardLayout_Count();

    int maxX = 1;
    int maxBottom = KEYBOARD_KEY_H;
    for (int i = 0; i < n; ++i)
    {
        maxX = std::max(maxX, keys[i].x + std::max(KEYBOARD_KEY_MIN_DIM, keys[i].w));
        int bottom = KeyboardLayout_KeyY(keys[i]) + std::max(KEYBOARD_KEY_MIN_DIM, keys[i].h);
        if (bottom > maxBottom) maxBottom = bottom;
    }

    int modelW = KEYBOARD_MARGIN_X + maxX + KEYBOARD_MARGIN_X;
    int modelH = KEYBOARD_MARGIN_Y + maxBottom;

    int baseW = std::max(1, S(hWnd, modelW));
    int baseH = std::max(1, S(hWnd, modelH));

    RECT rc{};
    GetClientRect(hWnd, &rc);
    int cw = std::max(1, (int)(rc.right - rc.left));
    int ch = std::max(1, (int)(rc.bottom - rc.top));

    int leftPad = S(hWnd, 12);
    int rightPad = S(hWnd, 12);
    int topPad = S(hWnd, 8);
    int bottomPad = S(hWnd, 12);
    int minSubH = S(hWnd, 170);

    int reservedMouseW = MouseSlotsShouldBeVisible() ? S(hWnd, 176) : 0;
    int availW = std::max(1, cw - leftPad - rightPad - reservedMouseW);
    if (MouseSlotsShouldBeVisible())
        availW = std::max(1, availW);
    int availH = std::max(1, ch - topPad - bottomPad - minSubH);

    float sx = (float)availW / (float)baseW;
    float sy = (float)availH / (float)baseH;
    out.scale = std::min(1.0f, std::min(sx, sy));
    out.scale = std::clamp(out.scale, 0.01f, 1.0f);

    out.scaledW = std::max(1, (int)std::lround((double)baseW * out.scale));
    out.scaledH = std::max(1, (int)std::lround((double)baseH * out.scale));

    // Keep keyboard left-aligned; center mode caused overlap and awkward spacing
    // when right-side mouse panel is visible.
    out.offsetX = leftPad;
    out.offsetY = topPad;
    if (out.offsetY + out.scaledH > ch - bottomPad)
        out.offsetY = std::max(0, (ch - bottomPad) - out.scaledH);
}

static void ComputeMousePanelRect(HWND hWnd, RECT& outRc)
{
    RECT rc{};
    GetClientRect(hWnd, &rc);
    KeyboardViewMetrics m{};
    ComputeKeyboardViewMetrics(hWnd, m);
    int panelW = S(hWnd, 156);
    int rightPad = S(hWnd, 12);
    outRc.right = rc.right - rightPad;
    outRc.left = outRc.right - panelW;
    outRc.top = m.offsetY + S(hWnd, 10);
    outRc.bottom = outRc.top + std::max(S(hWnd, 190), m.scaledH - S(hWnd, 8));
    if (outRc.left < S(hWnd, 8))
        outRc.left = S(hWnd, 8);
}

// Covers the keyboard and the mouse panel. The input windows sit directly
// below it; every other sibling (tabs, banner, pause card) stays above.
static void LayoutKeyboardCanvas(HWND hWnd, const KeyboardViewMetrics& m)
{
    if (!g_keyboardCanvas) return;
    RECT client{};
    GetClientRect(hWnd, &client);
    RECT mouse{};
    if (g_mouseSlotsVisible && !g_mouseButtons.empty())
        ComputeMousePanelRect(hWnd, mouse);
    LONG bottom = std::max<LONG>(m.offsetY + m.scaledH, mouse.bottom);
    bottom = std::min<LONG>(client.bottom, bottom + S(hWnd, 4));
    RECT bounds{0, 0, client.right, bottom};
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled) {
        const RECT keys{m.offsetX, m.offsetY, m.offsetX + m.scaledW, m.offsetY + m.scaledH};
        halljoy_keyboard_canvas_bounds_v1(&client, &keys, &mouse, WinUtil_GetDpiForWindowCompat(hWnd), &bounds);
        RECT current{};
        if (!GetWindowRect(g_keyboardCanvas, &current))
            halljoy::keyboard_canvas::Place(g_keyboardCanvas, bounds);
        else {
            MapWindowPoints(nullptr, hWnd, reinterpret_cast<POINT*>(&current), 2);
            if (!EqualRect(&current, &bounds)) halljoy::keyboard_canvas::Place(g_keyboardCanvas, bounds);
        }
    }
    else
#endif
        halljoy::keyboard_canvas::Place(g_keyboardCanvas, bounds);
    if (g_canvasOrderDirty) {
        g_canvasOrderDirty = false;
        halljoy::keyboard_canvas::SendToBottom(g_keyboardCanvas);
        for (HWND b : g_keyButtons) halljoy::keyboard_canvas::KeepAbove(g_keyboardCanvas, b);
        for (HWND b : g_mouseButtons) halljoy::keyboard_canvas::KeepAbove(g_keyboardCanvas, b);
    }
}

static void DestroyKeyboardButtons()
{
    g_haveKeyTransform = false;
    g_haveHitTransform = false;
    g_previewKeyWindowsHidden = false;
    g_appliedKeyBounds.clear();
    g_keyHits.clear();
    g_previewLayout.reset();
    MarkCanvasKeysDirty();
    for (HWND b : g_keyButtons)
    {
        if (b && IsWindow(b))
            DestroyWindow(b);
    }
    g_keyButtons.clear();
    g_btnByHid.fill(nullptr);
    g_hids.clear();
}

static void DestroyMouseButtons()
{
    MarkCanvasKeysDirty();
    for (HWND b : g_mouseButtons)
    {
        if (b && IsWindow(b))
            DestroyWindow(b);
    }
    g_mouseButtons.clear();
    if (g_haveHitTransform) g_keyHits.resize(g_keyButtons.size());
    for (uint16_t hid : kMouseSlotHids)
    {
        if (halljoy::keycode::IsSupported(hid))
            g_btnByHid[hid] = nullptr;
    }
    g_mouseSlotsVisible = false;
}

static void EnsureMouseButtons(HWND hWnd)
{
    if (!MouseSlotsShouldBeVisible())
    {
        if (!g_mouseButtons.empty())
            DestroyMouseButtons();
        return;
    }

    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE);
    if (!g_mouseButtons.empty())
    {
        g_mouseSlotsVisible = true;
        return;
    }

    static const wchar_t* kLabels[] = { L"LMB", L"RMB", L"MMB", L"X1", L"X2", L"W+", L"W-" };
    for (int i = 0; i < (int)_countof(kMouseSlotHids); ++i)
    {
        uint16_t hid = kMouseSlotHids[i];
        HWND b = CreateWindowW(L"BUTTON", kLabels[i],
            WS_CHILD | WS_VISIBLE | BS_OWNERDRAW,
            0, 0, 10, 10,
            hWnd, nullptr, hInst, nullptr);
        SetWindowLongPtrW(b, GWLP_USERDATA, (LONG_PTR)hid);
        SetWindowSubclass(b, KeyBtnSubclassProc, 1, (DWORD_PTR)hid);
        g_mouseButtons.push_back(b);
        if (halljoy::keycode::IsSupported(hid))
            g_btnByHid[hid] = b;
    }
    g_mouseSlotsVisible = true;
    g_canvasOrderDirty = true;
    MarkCanvasKeysDirty();
}

static void LayoutMouseButtons(HWND hWnd)
{
    if (g_mouseButtons.empty()) return;
    MarkCanvasKeysDirty();

    RECT panel{};
    ComputeMousePanelRect(hWnd, panel);

    const int panelW = std::max<int>(1, (int)(panel.right - panel.left));
    const int panelH = std::max<int>(1, (int)(panel.bottom - panel.top));

    // Base design (used to derive proportional scaling on resize):
    // width=156, height=220, gap=8, slot=42x34.
    const float sx = (float)panelW / 156.0f;
    const float sy = (float)panelH / 220.0f;
    const float s = std::clamp(std::min(sx, sy), 0.60f, 1.45f);

    const int gap = std::max(3, (int)std::lround((double)S(hWnd, 8) * s));
    const int bw = std::max(std::max(20, S(hWnd, 24)), (int)std::lround((double)S(hWnd, 42) * s));
    const int bh = std::max(std::max(18, S(hWnd, 20)), (int)std::lround((double)S(hWnd, 34) * s));

    const int cx = (panel.left + panel.right) / 2;
    const int y0 = panel.top + std::max(10, (int)std::lround((double)S(hWnd, 24) * s));
    const int rowStep = bh + gap;

    RECT slots[7]{};
    slots[0] = RECT{ panel.left + gap, y0, panel.left + gap + bw, y0 + bh };                     // LMB
    slots[1] = RECT{ panel.right - gap - bw, y0, panel.right - gap, y0 + bh };                   // RMB
    slots[2] = RECT{ cx - bw / 2, y0 + rowStep, cx + bw / 2, y0 + rowStep + bh };                // MMB
    slots[3] = RECT{ panel.left + gap, y0 + rowStep * 2, panel.left + gap + bw, y0 + rowStep * 2 + bh }; // X1
    slots[4] = RECT{ panel.right - gap - bw, y0 + rowStep * 2, panel.right - gap, y0 + rowStep * 2 + bh }; // X2
    slots[5] = RECT{ cx - bw / 2, y0 + rowStep * 3, cx + bw / 2, y0 + rowStep * 3 + bh };        // W+
    slots[6] = RECT{ cx - bw / 2, y0 + rowStep * 4, cx + bw / 2, y0 + rowStep * 4 + bh };        // W-

    HDWP hdwp = BeginDeferWindowPos((int)g_mouseButtons.size());
    for (int i = 0; i < (int)g_mouseButtons.size() && i < 7; ++i)
    {
        HWND b = g_mouseButtons[i];
        if (!b || !IsWindow(b)) continue;
        RECT r = slots[i];
        if (hdwp)
            hdwp = DeferWindowPos(hdwp, b, nullptr, r.left, r.top, r.right - r.left, r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        else
            SetWindowPos(b, nullptr, r.left, r.top, r.right - r.left, r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
    if (hdwp) EndDeferWindowPos(hdwp);

    if (KeyboardPageMain_UsesHitModel(hWnd))
    {
        const size_t keyboardCount = g_keyButtons.size();
        g_keyHits.resize(keyboardCount + g_mouseButtons.size());
        for (size_t i = 0; i < g_mouseButtons.size(); ++i)
        {
            RECT actual{};
            auto& hit = g_keyHits[keyboardCount + i];
            hit = {};
            if (!GetWindowRect(g_mouseButtons[i], &actual)) continue;
            MapWindowPoints(nullptr, hWnd, reinterpret_cast<POINT*>(&actual), 2);
            hit.bounds = actual;
            hit.hid = kMouseSlotHids[i];
        }
    }
}

static bool SyncMouseButtonsVisibility(HWND hWnd)
{
    bool want = MouseSlotsShouldBeVisible();
    bool have = !g_mouseButtons.empty();
    if (want && !have)
    {
        EnsureMouseButtons(hWnd);
        RefreshTrackedHids();
        RequestKeyboardCanvasFrame();
        return true;
    }
    else if (!want && have)
    {
        DestroyMouseButtons();
        RefreshTrackedHids();
        RequestKeyboardCanvasFrame();
        return true;
    }
    else if (want && have)
    {
        // RebuildKeyboardButtons clears g_btnByHid; restore links to mouse slots.
        for (int i = 0; i < (int)g_mouseButtons.size() && i < (int)_countof(kMouseSlotHids); ++i)
        {
            uint16_t hid = kMouseSlotHids[i];
            if (halljoy::keycode::IsSupported(hid))
                g_btnByHid[hid] = g_mouseButtons[i];
        }
        g_mouseSlotsVisible = true;
    }
    return false;
}

static int KeyboardBottomPx(HWND hWnd)
{
    KeyboardViewMetrics m{};
    ComputeKeyboardViewMetrics(hWnd, m);
    return m.offsetY + m.scaledH;
}

struct PausePreviewState {
    halljoy::runtime_command::State state = halljoy::runtime_command::State::Active;
    bool shown = false, hot = false, pressed = false, pending = false, timer = false;
    ULONGLONG epoch = 0;
    HFONT heading = nullptr, body = nullptr;
};

static bool PausePreview_CanResume(const PausePreviewState& state) {
    return state.state == halljoy::runtime_command::State::Paused && !state.pending;
}
static RECT PausePreview_Button(HWND hwnd) {
    RECT rc{}; GetClientRect(hwnd, &rc);
    const int right = rc.right - S(hwnd, 18);
    const int width = std::min(S(hwnd, 104), std::max(0, (int)rc.right / 3));
    const int height = std::min(S(hwnd, 32), std::max(0, (int)rc.bottom - S(hwnd, 28)));
    return {right - width, (rc.bottom - height) / 2, right, (rc.bottom + height) / 2};
}
static void PausePreview_Timer(HWND hwnd, PausePreviewState& state) {
    const bool animate = state.shown && state.state == halljoy::runtime_command::State::Paused &&
        !state.pending && IsWindowVisible(hwnd) && !IsIconic(GetAncestor(hwnd, GA_ROOT));
    if (animate && !state.timer) {
        state.epoch = GetTickCount64();
        state.timer = SetTimer(hwnd, 1, 33, nullptr) != 0;
    } else if (!animate && state.timer) { KillTimer(hwnd, 1); state.timer = false; }
}
static void PausePreview_Apply(HWND hwnd, PausePreviewState& state,
    const halljoy::runtime_command::SnapshotV1& snapshot) {
    using halljoy::runtime_command::State;
    state.state = snapshot.state;
    if (snapshot.state == State::Active) state.shown = false;
    else if (snapshot.state == State::Paused && snapshot.commandGeneration > 0) state.shown = true;
    // Do not flash "Paused" during startup; retain an existing card through resume/fault.
    state.pending = false; state.pressed = false; state.hot = false;
    if (GetCapture() == hwnd) ReleaseCapture();
    ShowWindow(hwnd, state.shown ? SW_SHOWNOACTIVATE : SW_HIDE);
    PausePreview_Timer(hwnd, state);
    InvalidateRect(hwnd, nullptr, FALSE);
}
static LRESULT CALLBACK PausePreviewProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* state = reinterpret_cast<PausePreviewState*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_CREATE) {
        state = new PausePreviewState;
        state->heading = SupportBanner_Font(hwnd, true);
        state->body = SupportBanner_Font(hwnd, false);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(state));
        return 0;
    }
    if (!state) return DefWindowProcW(hwnd, msg, wp, lp);
    if (msg == WM_ERASEBKGND) return 1;
    if (msg == WM_SIZE) {
        RECT rc{}; GetClientRect(hwnd, &rc);
        HRGN region = CreateRoundRectRgn(0, 0, rc.right + 1, rc.bottom + 1, S(hwnd, 20), S(hwnd, 20));
        if (region && !SetWindowRgn(hwnd, region, FALSE)) DeleteObject(region);
        InvalidateRect(hwnd, nullptr, FALSE); return 0;
    }
    if (msg == WM_DPICHANGED_AFTERPARENT) {
        DeleteObject(state->heading); DeleteObject(state->body);
        state->heading = SupportBanner_Font(hwnd, true); state->body = SupportBanner_Font(hwnd, false);
        InvalidateRect(hwnd, nullptr, FALSE); return 0;
    }
    if (msg == WM_SHOWWINDOW) {
        if (!wp && state->timer) { KillTimer(hwnd, 1); state->timer = false; }
        else PausePreview_Timer(hwnd, *state);
    }
    if (msg == WM_TIMER && wp == 1) {
        if (!HallJoyUiVisible(hwnd)) return 0;
        PausePreview_Timer(hwnd, *state);
        if (state->timer) InvalidateRect(hwnd, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_PAINT) {
        PausePreview_Timer(hwnd, *state);
        PAINTSTRUCT ps{}; HDC screen = BeginPaint(hwnd, &ps);
        RECT rc{}; GetClientRect(hwnd, &rc);
        HDC dc = CreateCompatibleDC(screen);
        HBITMAP bitmap = CreateCompatibleBitmap(screen, std::max(1L, rc.right), std::max(1L, rc.bottom));
        if (!dc || !bitmap) {
            if (bitmap) DeleteObject(bitmap); if (dc) DeleteDC(dc);
            EndPaint(hwnd, &ps); return 0;
        }
        HGDIOBJ old = SelectObject(dc, bitmap);
        {
            Gdiplus::Graphics g(dc); g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
            g.Clear(Gdiplus::Color(255, 26, 26, 26));
            const double phase = (GetTickCount64() - state->epoch) % 2400 / 2400.0;
            const double pulse = state->timer ? (1.0 - std::cos(phase * 6.283185307179586)) * 0.5 : 0.0;
            const COLORREF accent = RGB(222, 167, 82);
            RECT panel = rc; InflateRect(&panel, -S(hwnd, 8), -S(hwnd, 8));
            for (int spread = 6; spread >= 1; --spread) {
                RECT halo = panel; InflateRect(&halo, S(hwnd, spread), S(hwnd, spread));
                CustomPage_DrawRoundRect(g, halo, accent, accent, (float)S(hwnd, 8 + spread),
                    (BYTE)(5 + pulse * (spread > 3 ? 8 : 15)));
            }
            CustomPage_DrawRoundRect(g, panel, RGB(40, 33, 24), accent, (float)S(hwnd, 8));
            const RECT button = PausePreview_Button(hwnd);
            const bool fault = state->state == halljoy::runtime_command::State::PauseFaulted;
            RECT title{ S(hwnd, 20), S(hwnd, 14), button.left - S(hwnd, 12), rc.bottom / 2 + S(hwnd, 6) };
            SelectObject(dc, state->heading ? state->heading : GetStockObject(SYSTEM_FONT));
            // A failed start is not a pause the user asked for: say so.
            const int startFailure = fault ? 0 : App_EngineStartFailure();
            CustomPage_DrawText(dc, fault ? UiText(L"Restart required") : !PausePreview_CanResume(*state) ? UiText(L"Resuming…") :
                startFailure ? UiText(L"Input could not start") : UiText(L"HallJoy is paused"),
                title, RGB(250, 219, 166), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            RECT detail{ title.left, title.bottom, title.right, rc.bottom - S(hwnd, 14) };
            SelectObject(dc, state->body ? state->body : GetStockObject(SYSTEM_FONT));
            CustomPage_DrawText(dc, fault ? UiText(L"Devices could not be restored") :
                startFailure == 1 ? UiText(L"Retrying automatically") : startFailure == 2 ? UiText(L"Click Resume to try again") :
                UiText(L"Input processing is stopped"), detail,
                UiTheme::Color_TextMuted(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            CustomPage_DrawButton(g, dc, button, UiText(L"Resume"), state->hot, state->pressed, PausePreview_CanResume(*state));
        }
        BitBlt(screen, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old); DeleteObject(bitmap); DeleteDC(dc); EndPaint(hwnd, &ps); return 0;
    }
    if (msg == WM_MOUSEMOVE || msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP) {
        const POINT p{(short)LOWORD(lp), (short)HIWORD(lp)};
        const RECT button = PausePreview_Button(hwnd);
        const bool hit = PausePreview_CanResume(*state) && PtInRect(&button, p);
        if (msg == WM_MOUSEMOVE) {
            if (state->hot != hit) { state->hot = hit; InvalidateRect(hwnd, nullptr, FALSE); }
            TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, hwnd, 0}; TrackMouseEvent(&track);
        } else if (msg == WM_LBUTTONDOWN && hit) {
            state->pressed = true; SetCapture(hwnd); InvalidateRect(hwnd, nullptr, FALSE);
        } else if (msg == WM_LBUTTONUP) {
            const bool activate = state->pressed && hit;
            state->pressed = false;
            if (GetCapture() == hwnd) ReleaseCapture();
            if (activate) state->pending = PostMessageW(GetAncestor(hwnd, GA_ROOT), WM_APP + 363, 0, 0) != FALSE;
            PausePreview_Timer(hwnd, *state); InvalidateRect(hwnd, nullptr, FALSE);
        }
        return 0;
    }
    if (msg == WM_MOUSELEAVE || msg == WM_CAPTURECHANGED || msg == WM_CANCELMODE) {
        state->hot = false; state->pressed = false; InvalidateRect(hwnd, nullptr, FALSE); return 0;
    }
    // No native button focus/default-key behaviour: Resume accepts mouse input only.
    if (msg == WM_KEYDOWN || msg == WM_KEYUP || msg == WM_CHAR || msg == WM_SYSKEYDOWN || msg == WM_SYSCHAR) return 0;
    if (msg == WM_NCDESTROY) {
        KillTimer(hwnd, 1); DeleteObject(state->heading); DeleteObject(state->body);
        delete state; SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}
static void SyncPausePreview(HWND parent, bool stateChanged = false) {
    if (!g_hPausePreview) {
        WNDCLASSW wc{}; wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpfnWndProc = PausePreviewProc; wc.lpszClassName = L"HallJoyPausePreview";
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassW(&wc);
        g_hPausePreview = CreateWindowExW(WS_EX_NOACTIVATE, wc.lpszClassName, L"", WS_CHILD | WS_CLIPSIBLINGS,
            0, 0, 1, 1, parent, nullptr, wc.hInstance, nullptr);
        stateChanged = true;
    }
    if (!g_hPausePreview) return;
    auto* state = reinterpret_cast<PausePreviewState*>(GetWindowLongPtrW(g_hPausePreview, GWLP_USERDATA));
    KeyboardViewMetrics m{}; ComputeKeyboardViewMetrics(parent, m);
    const int width = std::min(S(parent, 440), m.scaledW);
    const int height = std::min(S(parent, 96), m.scaledH);
    SetWindowPos(g_hPausePreview, HWND_TOP, m.offsetX + (m.scaledW - width) / 2,
        m.offsetY + (m.scaledH - height) / 2, width, height, SWP_NOACTIVATE);
    if (stateChanged) PausePreview_Apply(g_hPausePreview, *state, halljoy::engine_runtime::EngineRuntimeOwner_Snapshot());
    else PausePreview_Timer(g_hPausePreview, *state);
}

static bool SameKeyTransform(const HallJoyKeyTransform& a, const HallJoyKeyTransform& b)
{
    return a.dpi == b.dpi && a.scale == b.scale && a.x == b.x && a.y == b.y;
}

static RECT ComputeKeyBounds(HWND page, const KeyDef& key, const HallJoyKeyTransform& transform)
{
    const int x = KEYBOARD_MARGIN_X + key.x;
    const int y = KEYBOARD_MARGIN_Y + KeyboardLayout_KeyY(key);
    const int w = std::max(KEYBOARD_KEY_MIN_DIM, key.w);
    const int h = std::max(KEYBOARD_KEY_MIN_DIM, key.h);
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled)
    {
        RECT bounds{};
        halljoy_keyboard_key_rect_v1(&transform, x, y, w, h, &bounds);
        return bounds;
    }
#endif
    const auto scale = [&](int px) { return static_cast<int>(std::lround(double(S(page, px)) * transform.scale)); };
    const int left = transform.x + scale(x);
    const int top = transform.y + scale(y);
    return {left, top, left + std::max(8, scale(w)), top + std::max(8, scale(h))};
}

static bool UpdateHitModel(HWND page, const KeyDef* keys, int count, const HallJoyKeyTransform& transform)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (!KeyboardPageMain_HasSharedPreview() ||
        (g_haveHitTransform && SameKeyTransform(g_hitTransform, transform))) return false;
    g_keyHits.resize(count + g_mouseButtons.size());
    for (int i = 0; i < count; ++i)
    {
        const auto& key = keys[i];
        const RECT bounds = ComputeKeyBounds(page, key, transform);
        const uint32_t hid = halljoy::keycode::IsSupported(key.hid) ? key.hid : 0;
        halljoy_keyboard_hit_region_v1(&bounds, key.w, key.h, key.notchW, key.notchY, hid, &g_keyHits[i]);
    }
    g_hitTransform = transform;
    g_haveHitTransform = true;
    return true;
#else
    (void)page; (void)keys; (void)count; (void)transform;
    return false;
#endif
}

static void SetPreviewKeyWindowsHidden(bool hidden)
{
    if (g_previewKeyWindowsHidden == hidden) return;
    g_previewKeyWindowsHidden = hidden;
    MarkCanvasKeysDirty();
    const UINT flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW |
        (hidden ? SWP_HIDEWINDOW : SWP_SHOWWINDOW);
    for (HWND button : g_keyButtons)
        if (button) SetWindowPos(button, nullptr, 0, 0, 0, 0, flags);
}

static void LayoutKeyboardButtons(HWND hWnd)
{
    halljoy::perf::Scope scope("ui.page.layout_keyboard");
    const KeyDef* keys = g_previewLayout ? g_previewLayout->keys.data() : KeyboardLayout_Data();
    const int n = g_previewLayout ? static_cast<int>(g_previewLayout->keys.size()) : KeyboardLayout_Count();
    KeyboardViewMetrics m{};
    ComputeKeyboardViewMetrics(hWnd, m);
    if (!keys || n <= 0 || g_keyButtons.empty())
    {
        LayoutKeyboardCanvas(hWnd, m);
        return;
    }

    const HallJoyKeyTransform transform{WinUtil_GetDpiForWindowCompat(hWnd), m.scale, m.offsetX, m.offsetY};
    const int cnt = std::min(n, (int)g_keyButtons.size());
    const bool useCanvasLayout = KeyboardPageMain_HasSharedPreview();
    const bool hitModelChanged = UpdateHitModel(hWnd, keys, cnt, transform);
    const bool sameNative = g_haveKeyTransform && SameKeyTransform(g_keyTransform, transform);
    const bool deferNative = g_previewSizing && g_haveHitTransform;
    if (useCanvasLayout && g_haveKeyTransform && (sameNative || deferNative))
    {
        // The modal sizing loop owns the pointer. Park stale input windows
        // while the canvas and its Rust hit model follow the current width.
        if (deferNative && !sameNative) SetPreviewKeyWindowsHidden(true);
        LayoutKeyboardCanvas(hWnd, m);
        if (!deferNative) SetPreviewKeyWindowsHidden(false);
        SyncPausePreview(hWnd);
        if (hitModelChanged)
        {
            if (!sameNative) halljoy::perf::Mark("ui.page.key_windows_deferred");
            RequestKeyboardCanvasFrame();
        }
        return;
    }
    MarkCanvasKeysDirty();
    const bool haveBounds = useCanvasLayout && g_haveKeyTransform && g_appliedKeyBounds.size() == size_t(cnt);
    if (useCanvasLayout) g_appliedKeyBounds.resize(cnt);
    g_haveKeyTransform = false;
    const UINT positionFlags =
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS | SWP_NOREDRAW |
        (g_previewKeyWindowsHidden ? 0u : SWP_SHOWWINDOW);

    HDWP hdwp = BeginDeferWindowPos(std::max(1, cnt));
    unsigned buttonsMoved = 0;
    bool positioned = true;
    for (int i = 0; i < cnt; ++i)
    {
        HWND b = g_keyButtons[(size_t)i];
        if (!b || (!haveBounds && !IsWindow(b)))
        {
            positioned = false;
            continue;
        }

        const auto& k = keys[i];
        const RECT next = g_haveHitTransform ? g_keyHits[i].bounds : ComputeKeyBounds(hWnd, k, transform);
        const int px = next.left, py = next.top, pw = next.right - px, ph = next.bottom - py;
        RECT current{};
        if (haveBounds)
            current = g_appliedKeyBounds[i];
        else
        {
            if (!GetWindowRect(b, &current)) positioned = false;
            MapWindowPoints(nullptr, hWnd, reinterpret_cast<POINT*>(&current), 2);
        }
        // Rectangular key windows are created without an input region. The
        // notched keys still need their exact native region for hit testing.
        if (!useCanvasLayout || k.notchW)
            KeyShape_Set(b, k, pw, ph);
        if (useCanvasLayout) g_appliedKeyBounds[i] = next;
        if (EqualRect(&current, &next)) continue;

        ++buttonsMoved;
        if (hdwp)
        {
            hdwp = DeferWindowPos(
                hdwp, b, nullptr, px, py, pw, ph,
                positionFlags);
            if (!hdwp) positioned = false;
        }
        else
        {
            if (!SetWindowPos(
                b, nullptr, px, py, pw, ph,
                positionFlags))
                positioned = false;
        }
    }

    if (hdwp && !EndDeferWindowPos(hdwp)) positioned = false;
    g_haveKeyTransform = positioned;
    g_keyTransform = transform;

    LayoutKeyboardCanvas(hWnd, m);
    SetPreviewKeyWindowsHidden(false);
    SyncPausePreview(hWnd);

    if (buttonsMoved)
    {
        halljoy::perf::Mark("ui.page.key_windows_moved", buttonsMoved);
        if (useCanvasLayout)
            RequestKeyboardCanvasFrame();
        else
            RedrawWindow(hWnd, nullptr, nullptr, RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
    else if (hitModelChanged)
        RequestKeyboardCanvasFrame();
}

static void RebuildKeyboardButtons(HWND hWnd)
{
    uint16_t keepSelected = g_selectedHid;
    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE);

    DestroyKeyboardButtons();

    g_previewLayout = KeyboardLayout_GetSnapshot();
    const KeyDef* keys = g_previewLayout ? g_previewLayout->keys.data() : KeyboardLayout_Data();
    const int n = g_previewLayout ? static_cast<int>(g_previewLayout->keys.size()) : KeyboardLayout_Count();
    for (int i = 0; i < n; ++i)
    {
        const auto& k = keys[i];

        // Show the button only after subclassing and final placement.
        HWND b = CreateWindowW(L"BUTTON", k.label,
            WS_CHILD | BS_OWNERDRAW,
            0, 0, 0, 0,
            hWnd, nullptr, hInst, nullptr);

        SetWindowLongPtrW(b, GWLP_USERDATA, (LONG_PTR)k.hid);
        SetWindowSubclass(b, KeyBtnSubclassProc, 1, (DWORD_PTR)k.hid);
        if (k.generatedUnassignedLabel) UiLabel(b, L"Unassigned");
        g_keyButtons.push_back(b);
        g_canvasOrderDirty = true;

        if (halljoy::keycode::IsSupported(k.hid))
        {
            g_btnByHid[k.hid] = b;
            g_hids.push_back((uint16_t)k.hid);
        }
    }

    DebugLog_Write(L"[ui.keyboard] rebuild keys=%d tracked=%d", n, (int)g_hids.size());
    SyncMouseButtonsVisibility(hWnd);
    RefreshTrackedHids();
    LayoutKeyboardButtons(hWnd);
    if (!g_mouseButtons.empty())
        LayoutMouseButtons(hWnd);

    if (!halljoy::keycode::IsSupported(keepSelected) ||
        g_btnByHid[keepSelected] == nullptr)
        keepSelected = 0;
    SetSelectedHid(keepSelected);
}

static HWND GetBtnForHid(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) return nullptr;
    return g_btnByHid[hid];
}

static void InvalidateKeyByHid(uint16_t hid)
{
    if (!halljoy::keycode::IsSupported(hid)) return;
    if (HWND b = g_btnByHid[hid])
        InvalidateRect(b, nullptr, FALSE);
}

// The canvas is mouse-transparent but ChildWindowFromPointEx still returns
// its HWND. Recognise empty canvas space while respecting shaped key windows
// and foreground controls.
static bool IsKeyboardBackgroundClick(HWND page,POINT point) {
    const HWND child=ChildWindowFromPointEx(page,point,CWP_SKIPINVISIBLE);
#if defined(HALLJOY_RUST_MAPPING)
    if (KeyboardPageMain_UsesHitModel(page) && (!child || child == page || child == g_keyboardCanvas))
        return PreviewHit(point) == g_keyHits.size();
#endif
    if(!child || child==page)return true;
    if(child!=g_keyboardCanvas)return false;
    auto hitsInput=[&](HWND input) {
        if(!IsWindow(input) || !(GetWindowLongPtrW(input,GWL_STYLE)&WS_VISIBLE))return false;
        RECT bounds{};GetWindowRect(input,&bounds);MapWindowPoints(nullptr,page,reinterpret_cast<POINT*>(&bounds),2);
        if(!PtInRect(&bounds,point))return false;
        const auto notch=KeyShape_Get(input);
        return !notch.x || point.x-bounds.left>=notch.x || point.y-bounds.top<notch.y;
    };
    for(const auto key:g_keyButtons)if(hitsInput(key))return false;
    for(const auto key:g_mouseButtons)if(hitsInput(key))return false;
    return true;
}

static void SetSelectedHid(uint16_t hid)
{
    uint16_t old = g_selectedHid;
    g_selectedHid = hid;

    KeySettingsPanel_SetSelectedHid(hid);

    // NEW: tell renderer which HID is currently being edited/selected (for wow-spin)
    KeyboardRender_NotifySelectedHid(hid);

    if (HWND bOld = GetBtnForHid(old))
        InvalidateRect(bOld, nullptr, FALSE);
    if (HWND bNew = GetBtnForHid(g_selectedHid))
        InvalidateRect(bNew, nullptr, FALSE);
    RequestKeyboardCanvasFrame();
}

// Page window of a tab (nullptr when that tab has none).
static HWND SubPageWindow(int idx)
{
    switch (idx)
    {
    case 0: return g_hPageRemap;
    case 1: return g_hPageConfig;
    case 2: return g_hPageTester;
    case 3: return g_hPageGlobal;
    case 4: return g_hPageInputOverlay;
    default: break;
    }
    if (kProfilesPageEnabled && idx == 5) return ProfilesPage_Window();
    if (kMouseSettingsPageEnabled && idx == (kProfilesPageEnabled ? 6 : 5)) return g_hPageMouse;
#ifndef HALLJOY_DISABLE_MIDI
    if (idx == 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled)) return g_hPageMidi;
#endif
    return nullptr;
}

namespace
{
constexpr int kMaxSubPages = 8;
using LayoutPages = std::array<HWND, kMaxSubPages>;

RECT g_subPageBounds{};
bool g_haveSubPageBounds = false;

HallJoyKeyboardWindowLayout CalculateWindowLayout(const RECT& client, int keyboardBottom,
    int bannerHeight, UINT dpi, std::uint32_t displayedPages, bool rust)
{
    HallJoyKeyboardWindowLayout result{};
#if defined(HALLJOY_RUST_MAPPING)
    if (rust)
    {
        halljoy_keyboard_window_layout_v1(&client, keyboardBottom, bannerHeight, dpi, displayedPages, &result);
        return result;
    }
#else
    (void)rust;
#endif
    const auto scale = [dpi](int px) { return MulDiv(px, static_cast<int>(dpi), 96); };
    const int inset = scale(12);
    const int width = std::max<int>(10, client.right - client.left - scale(24));
    const int bannerTop = keyboardBottom + scale(8);
    const int bannerBottom = bannerTop + bannerHeight;
    const int tabTop = bannerHeight ? bannerBottom + scale(8) : keyboardBottom + inset;
    const int tabHeight = std::max<int>(10, client.bottom - client.top - tabTop - inset);
    result.banner = {inset, bannerTop, inset + width, bannerBottom};
    result.tabs = {inset, tabTop, inset + width, tabTop + tabHeight};
    result.resize_pages = ~std::uint32_t{0};
    (void)displayedPages;
    return result;
}

void PlaceLayoutWindow(HWND window, const RECT& rect, bool skipIfUnchanged)
{
    if (!window) return;
    if (skipIfUnchanged)
    {
        RECT current{};
        if (GetWindowRect(window, &current))
        {
            MapWindowPoints(nullptr, GetParent(window), reinterpret_cast<POINT*>(&current), 2);
            if (EqualRect(&rect, &current)) return;
        }
    }
    SetWindowPos(window, nullptr, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top,
        SWP_NOZORDER | SWP_NOACTIVATE);
}

void PlaceLayoutPages(const LayoutPages& pages, const RECT& bounds, std::uint32_t mask, bool skipIfUnchanged)
{
    for (int i = 0; i < kMaxSubPages; ++i)
        if (mask & (std::uint32_t{1} << i)) PlaceLayoutWindow(pages[i], bounds, skipIfUnchanged);
}

std::uint32_t DisplayedLayoutPages(const LayoutPages& pages)
{
    std::uint32_t mask = 0;
    for (int i = 0; i < kMaxSubPages; ++i)
        if (pages[i] && (GetWindowLongW(pages[i], GWL_STYLE) & WS_VISIBLE))
            mask |= std::uint32_t{1} << i;
    return mask;
}

void PrepareSubPageLayout(HWND page)
{
    if (g_rustWindowLayoutEnabled && g_haveSubPageBounds)
        PlaceLayoutWindow(page, g_subPageBounds, true);
}

#if defined(HALLJOY_RUST_MAPPING)
LRESULT CALLBACK CountLayoutSizes(HWND hwnd, UINT message, WPARAM wParam, LPARAM lParam,
    UINT_PTR subclass, DWORD_PTR data)
{
    if (message == WM_SIZE) ++*reinterpret_cast<unsigned*>(data);
    if (message == WM_NCDESTROY) RemoveWindowSubclass(hwnd, CountLayoutSizes, subclass);
    return DefSubclassProc(hwnd, message, wParam, lParam);
}
#endif
} // namespace

#if defined(HALLJOY_RUST_MAPPING)
void KeyboardPageMain_EnableRustLayout(bool enabled)
{
    g_rustWindowLayoutEnabled = enabled;
}

static bool TestPreviewBoundsDuringResize();

bool KeyboardPageMain_TestRustResize()
{
    for (const UINT dpi : {96u, 120u, 144u, 192u})
        for (const float ratio : {0.33f, 0.75f, 1.f})
        {
            const HallJoyKeyTransform metric{dpi, ratio, 12, 8};
            const auto px = [=](int value) {
                return static_cast<int>(std::lround(double(MulDiv(value, dpi, 96)) * ratio));
            };
            RECT key{};
            halljoy_keyboard_key_rect_v1(&metric, -8, 24, 44, 37, &key);
            const RECT expected{12 + px(-8), 8 + px(24),
                12 + px(-8) + std::max(8, px(44)), 8 + px(24) + std::max(8, px(37))};
            if (!EqualRect(&key, &expected)) return false;
        }
    for (const UINT dpi : {96u, 120u, 144u, 192u})
        for (const int bannerHeight : {0, 60})
            for (const RECT client : {RECT{0, 0, 450, 320}, RECT{0, 0, 1200, 900}})
            {
                const auto oldLayout = CalculateWindowLayout(client, 190, bannerHeight, dpi, 2, false);
                const auto rust = CalculateWindowLayout(client, 190, bannerHeight, dpi, 2, true);
                if (!EqualRect(&oldLayout.tabs, &rust.tabs) || !EqualRect(&oldLayout.banner, &rust.banner) ||
                    rust.resize_pages != 2) return false;
            }

    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyWindowLayout", [] {
        constexpr int count = 6, steps = 64;
        const HINSTANCE instance = GetModuleHandleW(nullptr);
        const HWND root = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_CLIPCHILDREN,
            0, 0, 1000, 500, nullptr, nullptr, instance, nullptr);
        if (!root) return false;
        LayoutPages pages{};
        unsigned messages[kMaxSubPages]{};
        unsigned delivered[2]{};
        uint64_t elapsedUs[2]{};
        bool ok = true;
        for (int i = 0; i < count; ++i)
        {
            const DWORD style = WS_CHILD | (i == 1 ? WS_VISIBLE : 0);
            pages[i] = CreateWindowW(L"STATIC", L"", style,
                0, 0, 100, 100, root, nullptr, instance, nullptr);
            if (!pages[i] || !SetWindowSubclass(pages[i], CountLayoutSizes, 1, reinterpret_cast<DWORD_PTR>(&messages[i])))
            {
                ok = false;
                break;
            }
        }

        RECT expected{};
        if (ok) for (int path = 0; path < 2; ++path)
        {
            const bool rust = path != 0;
            const RECT initial{4, 24, 500, 300};
            PlaceLayoutPages(pages, initial, ~std::uint32_t{0}, false);
            std::fill(std::begin(messages), std::end(messages), 0);
            const auto start = CustomPageSurface_QpcNow();
            for (int i = 0; i < steps; ++i)
            {
                const RECT client{0, 0, 650 + i, 450};
                const auto layout = CalculateWindowLayout(client, 160, 0, 96, DisplayedLayoutPages(pages), rust);
                expected = {4, 24, layout.tabs.right - layout.tabs.left - 4, 300};
                PlaceLayoutPages(pages, expected, layout.resize_pages, rust);
            }
            elapsedUs[path] = CustomPageSurface_QpcToUs(CustomPageSurface_QpcNow() - start);
            for (unsigned value : messages) delivered[path] += value;
        }
        ok &= delivered[0] == count * steps && delivered[1] == steps;

        if (ok)
        {
            // A hidden destination receives the latest bounds once, before
            // its show/capture path, including any geometry-dependent layout.
            RECT hidden{};
            GetClientRect(pages[4], &hidden);
            ok &= hidden.right == 496 && messages[4] == 0;
            PlaceLayoutWindow(pages[4], expected, true);
            PlaceLayoutWindow(pages[4], expected, true);
            GetClientRect(pages[4], &hidden);
            ok &= hidden.right == expected.right - expected.left && messages[4] == 1;
            ShowWindow(pages[1], SW_HIDE);
            ShowWindow(pages[4], SW_SHOWNA);
            ok &= DisplayedLayoutPages(pages) == (std::uint32_t{1} << 4);
        }
        DestroyWindow(root);
        std::printf("KEYBOARD_WINDOW_RESIZE=%s steps=%d pages=%d legacy_size_messages=%u rust_size_messages=%u "
            "legacy_us=%llu rust_us=%llu\n", ok ? "PASS" : "FAIL", steps, count, delivered[0], delivered[1],
            static_cast<unsigned long long>(elapsedUs[0]), static_cast<unsigned long long>(elapsedUs[1]));
        return ok && TestPreviewBoundsDuringResize();
    });
}
#endif

// Shows exactly the page of tab idx (instant switch, end of a transition).
static void ApplySubPageVisibility(int idx)
{
    g_shownSubTab = idx;
    PrepareSubPageLayout(SubPageWindow(idx));
    if (g_hPageRemap)  ShowWindow(g_hPageRemap, idx == 0 ? SW_SHOW : SW_HIDE);
    if (g_hPageConfig) ShowWindow(g_hPageConfig, idx == 1 ? SW_SHOW : SW_HIDE);
    if (g_hPageTester) ShowWindow(g_hPageTester, idx == 2 ? SW_SHOW : SW_HIDE);
    if (g_hPageGlobal) ShowWindow(g_hPageGlobal, idx == 3 ? SW_SHOW : SW_HIDE);
    if (g_hPageInputOverlay) ShowWindow(g_hPageInputOverlay, idx == 4 ? SW_SHOW : SW_HIDE);
    if (HWND profiles = ProfilesPage_Window()) ShowWindow(profiles, idx == 5 ? SW_SHOW : SW_HIDE);
    if (g_hPageMouse)  ShowWindow(g_hPageMouse, idx == (kProfilesPageEnabled ? 6 : 5) ? SW_SHOW : SW_HIDE);

#ifndef HALLJOY_DISABLE_MIDI
    if (g_hPageMidi) ShowWindow(g_hPageMidi, idx == 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled) ? SW_SHOW : SW_HIDE);
#endif
    if (g_hSubTab) InvalidateRect(g_hSubTab, nullptr, FALSE);
}

// Logical switch happens at once (selection, live-refresh gating); the
// visible change is animated by tab_transition when `animate` is set.
static void ShowSubPage(int idx, bool animate = false)
{
    const int shown = g_activeSubTab;
    g_activeSubTab = idx;

    // NEW: clear selection when leaving Configuration tab
    if (idx != 1 && g_selectedHid != 0)
        SetSelectedHid(0);

    if (!animate)
    {
        halljoy::tab_transition::JumpTo(idx);
        ApplySubPageVisibility(idx);
        return;
    }
    if (!halljoy::tab_transition::SwitchTo(shown, idx))
        ApplySubPageVisibility(idx);
    if (g_hSubTab) InvalidateRect(g_hSubTab, nullptr, FALSE);
}

static void ResizeSubUi(HWND hWnd, bool tabSetChanged)
{
    if (!g_hSubTab) return;

    RECT rc{};
    GetClientRect(hWnd, &rc);

    halljoy::perf::Scope resizeScope("ui.page.resize_subpages");
    const int kbBottom = KeyboardBottomPx(hWnd);
    const UINT dpi = WinUtil_GetDpiForWindowCompat(hWnd);
    const bool rust = g_rustWindowLayoutEnabled;
    LayoutPages pages{};
    for (int i = 0; i < kMaxSubPages; ++i) pages[i] = SubPageWindow(i);
    const auto displayedPages = rust ? DisplayedLayoutPages(pages) : ~std::uint32_t{0};
    auto layout = CalculateWindowLayout(rc, kbBottom, 0, dpi, displayedPages, rust);
    const auto supportStatus = halljoy::keyboard_support::GetStatusSnapshot();
    const bool showBanner = g_supportBannerSession.Visible(supportStatus);
    static bool previousBanner = false;
    if (showBanner && !previousBanner && halljoy::keyboard_support::ShouldAutoSaveSupportLog(supportStatus)) SupportLog_ReportMissingSource();
    previousBanner = showBanner;
    if (g_hSupportBanner)
    {
        halljoy::perf::Scope bannerScope("ui.page.resize_banner");
        if (!rust || showBanner != ((GetWindowLongW(g_hSupportBanner, GWL_STYLE) & WS_VISIBLE) != 0))
            ShowWindow(g_hSupportBanner, showBanner ? SW_SHOW : SW_HIDE);
        if (showBanner)
        {
            const int bannerWidth = layout.banner.right - layout.banner.left;
            const int bannerHeight = SupportBanner_GetLayout(g_hSupportBanner, bannerWidth).height;
            layout = CalculateWindowLayout(rc, kbBottom, bannerHeight, dpi, displayedPages, rust);
            PlaceLayoutWindow(g_hSupportBanner, layout.banner, rust);
        }
    }

    {
        halljoy::perf::Scope tabsScope("ui.page.resize_tab_window");
        PlaceLayoutWindow(g_hSubTab, layout.tabs, rust);
    }

    RECT tabRc{};
    GetClientRect(g_hSubTab, &tabRc);
    TabCtrl_AdjustRect(g_hSubTab, FALSE, &tabRc);

    g_subPageBounds = tabRc;
    g_haveSubPageBounds = true;
    {
        halljoy::perf::Scope pageScope("ui.page.resize_visible_content");
        PlaceLayoutPages(pages, tabRc, layout.resize_pages, rust);
    }
    {
        halljoy::perf::Scope profileScope("ui.page.resize_profile_selector");
        ProfileSelector_Place(g_hProfileSelector, g_hSubTab, tabSetChanged);
    }
    halljoy::tab_transition::OnLayout();
}

#ifndef HALLJOY_DISABLE_MIDI
// Appended only for explicitly enabled MIDI. Existing tab indices stay stable.
static void SyncMidiSettingsTab(HWND hWnd)
{
    const bool enabled = halljoy::midi::NeedsAnalog();
    const int index = 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled);
    if (enabled == (g_hPageMidi != nullptr)) {
        if (g_hPageMidi) SendMessageW(g_hPageMidi, WM_APP_MIDI_SETTINGS_CHANGED, 0, 0);
        return;
    }
    halljoy::tab_transition::JumpTo(g_activeSubTab);
    halljoy::tab_transition::Shutdown();
    if (enabled) {
        TCITEMW item{}; item.mask = TCIF_TEXT; item.pszText = const_cast<LPWSTR>(UiText(L"MIDI settings"));
        TabCtrl_InsertItem(g_hSubTab, index, &item);
        g_hPageMidi = MidiSettingsPage_Create(g_hSubTab, GetModuleHandleW(nullptr));
    } else {
        if (g_activeSubTab == index) { TabCtrl_SetCurSel(g_hSubTab, 0); ShowSubPage(0); }
        TabCtrl_DeleteItem(g_hSubTab, index);
        DestroyWindow(g_hPageMidi); g_hPageMidi = nullptr;
    }
    halljoy::tab_transition::Host host{};
    host.parent = hWnd; host.tab = g_hSubTab; host.count = TabCtrl_GetItemCount(g_hSubTab);
    host.page = SubPageWindow; host.prepare = PrepareSubPageLayout; host.commit = ApplySubPageVisibility;
    halljoy::tab_transition::Initialize(host);
    ResizeSubUi(hWnd, true);
    ApplySubPageVisibility(g_activeSubTab);
}

#endif
// ----- Right-click unbind on key button + drag bound icon (subclass) -----

static constexpr UINT_PTR KEYDRAG_TIMER_ID = 9101;
static constexpr UINT_PTR KEYSWAP_TIMER_ID = 9102;
static constexpr UINT_PTR KEYDELETE_TIMER_ID = 9103;
static constexpr UINT_PTR PERF_CURVE_SWEEP_TIMER_ID = 9190;

// Perf profiling only (--halljoy-perf-log): sweep the global curve's start
// point like a user dragging it on the Configuration tab (every key animates).
void KeySettingsPanel_PerfCurveBegin();
void KeySettingsPanel_PerfCurveStep(float y);
void KeySettingsPanel_PerfCurveEnd();
static ULONGLONG g_perfSweepStart = 0;
static DWORD g_perfSweepDurationMs = 0;
extern "C" UINT KeyboardPageMain_PerfCurveSweepMessage()
{
    static const UINT message = RegisterWindowMessageW(L"HallJoy.Perf.CurveSweep.v1");
    return message;
}

// -----------------------------------------------------------------------------
// Helpers for action type
// -----------------------------------------------------------------------------
static bool IsButtonAction(BindAction a)
{
    switch (a)
    {
    case BindAction::Btn_A: case BindAction::Btn_B: case BindAction::Btn_X: case BindAction::Btn_Y:
    case BindAction::Btn_LB: case BindAction::Btn_RB:
    case BindAction::Btn_Back: case BindAction::Btn_Start: case BindAction::Btn_Guide:
    case BindAction::Btn_LS: case BindAction::Btn_RS:
    case BindAction::Btn_DU: case BindAction::Btn_DD: case BindAction::Btn_DL: case BindAction::Btn_DR:
        return true;
    default:
        return false;
    }
}

static bool ActionToGameButton(BindAction a, GameButton& out)
{
    switch (a)
    {
    case BindAction::Btn_A: out = GameButton::A; return true;
    case BindAction::Btn_B: out = GameButton::B; return true;
    case BindAction::Btn_X: out = GameButton::X; return true;
    case BindAction::Btn_Y: out = GameButton::Y; return true;
    case BindAction::Btn_LB: out = GameButton::LB; return true;
    case BindAction::Btn_RB: out = GameButton::RB; return true;
    case BindAction::Btn_Back:  out = GameButton::Back;  return true;
    case BindAction::Btn_Start: out = GameButton::Start; return true;
    case BindAction::Btn_Guide: out = GameButton::Guide; return true;
    case BindAction::Btn_LS: out = GameButton::LS; return true;
    case BindAction::Btn_RS: out = GameButton::RS; return true;
    case BindAction::Btn_DU: out = GameButton::DpadUp; return true;
    case BindAction::Btn_DD: out = GameButton::DpadDown; return true;
    case BindAction::Btn_DL: out = GameButton::DpadLeft; return true;
    case BindAction::Btn_DR: out = GameButton::DpadRight; return true;
    default: return false;
    }
}

static int FindIconIdxForAction(BindAction a);

struct DisplayedKeyIconEntry
{
    BindAction action{};
    int padIndex = 0;
    int iconIdx = -1;
};

static int CollectDisplayedActionsByHid(uint16_t hid, DisplayedKeyIconEntry out[4])
{
    if (out)
    {
        for (int i = 0; i < 4; ++i) out[i] = DisplayedKeyIconEntry{};
    }
    if (!hid) return 0;

    int pads = Backend_GetVirtualGamepadsEnabled() ? std::clamp(Backend_GetVirtualGamepadCount(), 1, 4) : 0;
    int count = 0;
    for (int pad = 0; pad < pads; ++pad)
    {
        if (count >= 4) break;
        BindAction actions[4]{};
        int actionCount = BindingActions_CollectByHidForPad(pad, hid, actions, 4);
        for (int ai = 0; ai < actionCount && count < 4; ++ai)
        {
            BindAction act = actions[ai];
            int iconIdx = FindIconIdxForAction(act);
            if (iconIdx < 0) continue;
            if (out)
            {
                out[count].action = act;
                out[count].padIndex = std::clamp(pad, 0, 3);
                out[count].iconIdx = iconIdx;
            }
            ++count;
        }
    }
#ifndef HALLJOY_DISABLE_MIDI
    const auto midi = halljoy::midi::Get();
    const unsigned encoded = halljoy::keycode::IsSupported(hid) ? midi->keys[hid] : 0;
    if (midi->enabled && encoded && count < 4) {
        if (out) out[count] = {BindingAction_Midi(encoded - 1), 0,
            RemapIcons_Count() + static_cast<int>(encoded - 1)};
        ++count;
    }
#endif
    return count;
}

static bool FindDisplayedActionByHid(uint16_t hid, BindAction& outAction, int& outPadIndex)
{
    outPadIndex = 0;
    DisplayedKeyIconEntry e[4]{};
    int n = CollectDisplayedActionsByHid(hid, e);
    if (n <= 0) return false;
    outAction = e[0].action;
    outPadIndex = e[0].padIndex;
    return true;
}

static bool HitTestDisplayedIconOnButton(HWND hBtn, uint16_t hid, POINT ptClient, DisplayedKeyIconEntry& outEntry, RECT& outRect)
{
    outEntry = DisplayedKeyIconEntry{};
    outRect = RECT{};

    DisplayedKeyIconEntry entries[4]{};
    int count = CollectDisplayedActionsByHid(hid, entries);
    if (count <= 0) return false;

    RECT rects[4]{};
    RECT key{};
    if (!GetClientRect(hBtn, &key)) return false;
    const int rectCount = KeyboardRender_BoundIconHitRects(key, KeyShape_Get(hBtn),
        WinUtil_GetDpiForWindowCompat(hBtn), count, rects);
    if (rectCount <= 0) return false;

    for (int i = 0; i < rectCount && i < count; ++i)
    {
        if (PtInRect(&rects[i], ptClient))
        {
            outEntry = entries[i];
            outRect = rects[i];
            return true;
        }
    }

    return false;
}

static int GetRemapStyleVariantForPad(int padIndex)
{
    int totalPads = std::clamp(Backend_GetVirtualGamepadCount(), 1, 4);
    padIndex = std::clamp(padIndex, 0, 3);
    if (totalPads <= 1) return 0;
    return std::clamp(Bindings_GetPadStyleVariant(padIndex), 1, 4);
}

// -----------------------------------------------------------------------------
// Swap "fly back" animation (dst icon flies to src)
// -----------------------------------------------------------------------------
struct SwapFlyState
{
    bool running = false;

    HWND hPage = nullptr; // page main window for timer

    uint16_t srcHid = 0;
    uint16_t dstHid = 0;

    BindAction pendingAct{}; // the action that should end up on src
    bool pendingCompound = false;
    int pendingPadIndex = 0;
    int iconIdx = -1;

    DWORD startTick = 0;
    DWORD durationMs = 170;

    float x0 = 0, y0 = 0; // start top-left (screen)
    float x1 = 0, y1 = 0; // end top-left (screen)

    // ghost
    HWND hGhost = nullptr;
    int  size = 0;

    HDC     memDC = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    void* bits = nullptr;
};

static SwapFlyState g_swapfly;

static void SwapFly_FreeSurface()
{
    if (g_swapfly.memDC)
    {
        if (g_swapfly.oldBmp) SelectObject(g_swapfly.memDC, g_swapfly.oldBmp);
        g_swapfly.oldBmp = nullptr;
    }
    if (g_swapfly.bmp)
    {
        DeleteObject(g_swapfly.bmp);
        g_swapfly.bmp = nullptr;
    }
    if (g_swapfly.memDC)
    {
        DeleteDC(g_swapfly.memDC);
        g_swapfly.memDC = nullptr;
    }
    g_swapfly.bits = nullptr;
}

static void EnsureGhostClassRegistered(HINSTANCE hInst)
{
    static bool reg = false;
    if (reg) return;

    WNDCLASSW wc{};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = hInst;
    wc.lpszClassName = L"KeyboardBindGhostWindow";
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassW(&wc);

    reg = true;
}

static void SwapFly_EnsureGhostWindow(HINSTANCE hInst, HWND hOwnerTop)
{
    if (g_swapfly.hGhost) return;

    EnsureGhostClassRegistered(hInst);

    g_swapfly.hGhost = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        L"KeyboardBindGhostWindow",
        L"",
        WS_POPUP,
        0, 0, 1, 1,
        hOwnerTop, nullptr, hInst, nullptr);

    if (g_swapfly.hGhost)
        ShowWindow(g_swapfly.hGhost, SW_HIDE);
}

static bool SwapFly_EnsureSurface(HWND hwndForDpi)
{
    if (!g_swapfly.hGhost) return false;

    int want = (int)Settings_GetBoundKeyIconSizePx();
    int size = WinUtil_ScalePx(hwndForDpi, want);
    size = std::clamp(size, 12, 128);

    if (g_swapfly.size == size && g_swapfly.memDC && g_swapfly.bmp && g_swapfly.bits)
        return true;

    g_swapfly.size = size;
    SwapFly_FreeSurface();

    HDC screen = GetDC(nullptr);
    g_swapfly.memDC = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    g_swapfly.bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &g_swapfly.bits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!g_swapfly.memDC || !g_swapfly.bmp || !g_swapfly.bits)
    {
        SwapFly_FreeSurface();
        return false;
    }

    g_swapfly.oldBmp = SelectObject(g_swapfly.memDC, g_swapfly.bmp);
    return true;
}

static int FindIconIdxForAction(BindAction a)
{
    if (BindingAction_IsMidi(a)) return RemapIcons_Count() + BindingAction_MidiAddress(a);
    int n = RemapIcons_Count();
    for (int i = 0; i < n; ++i)
        if (RemapIcons_Get(i).action == a) return i;
    return -1;
}

static void SwapFly_RenderIcon()
{
    if (!g_swapfly.memDC || !g_swapfly.bits) return;
    int sz = g_swapfly.size;
    if (sz <= 0) return;

    std::memset(g_swapfly.bits, 0, (size_t)sz * (size_t)sz * 4);
    RECT rc{ 0,0,sz,sz };
    int styleVariant = GetRemapStyleVariantForPad(g_swapfly.pendingPadIndex);
    RemapIcons_DrawGlyphAA(g_swapfly.memDC, rc, g_swapfly.iconIdx, true, 0.075f, styleVariant);
}

static void SwapFly_UpdateLayered(int x, int y, BYTE alpha)
{
    if (!g_swapfly.hGhost || !g_swapfly.memDC) return;

    HDC screen = GetDC(nullptr);

    POINT ptPos{ x, y };
    SIZE  sz{ g_swapfly.size, g_swapfly.size };
    POINT ptSrc{ 0, 0 };

    BLENDFUNCTION bf{};
    bf.BlendOp = AC_SRC_OVER;
    bf.SourceConstantAlpha = alpha;
    bf.AlphaFormat = AC_SRC_ALPHA;

    UpdateLayeredWindow(g_swapfly.hGhost, screen, &ptPos, &sz, g_swapfly.memDC, &ptSrc, 0, &bf, ULW_ALPHA);
    ReleaseDC(nullptr, screen);

    ShowWindow(g_swapfly.hGhost, SW_SHOWNOACTIVATE);
}

static float EaseOutCubic01(float t)
{
    t = std::clamp(t, 0.0f, 1.0f);
    float inv = 1.0f - t;
    return 1.0f - inv * inv * inv;
}

static void SwapFly_Stop(bool commit)
{
    if (!g_swapfly.running) return;

    KillTimer(g_swapfly.hPage, KEYSWAP_TIMER_ID);

    if (g_swapfly.hGhost)
        ShowWindow(g_swapfly.hGhost, SW_HIDE);

    g_swapfly.running = false;

    if (commit)
    {
        if (g_swapfly.srcHid != 0)
        {
            BindingActions_AppendForPad(g_swapfly.pendingPadIndex, g_swapfly.pendingAct,
                g_swapfly.srcHid, g_swapfly.pendingCompound);
            KeyboardUI_SaveBindingsAfterUserChange(g_swapfly.hPage);
        }

        InvalidateKeyByHid(g_swapfly.srcHid);
        InvalidateKeyByHid(g_swapfly.dstHid);
    }

    g_swapfly.srcHid = 0;
    g_swapfly.dstHid = 0;
    g_swapfly.pendingAct = {};
    g_swapfly.pendingCompound = false;
    g_swapfly.pendingPadIndex = 0;
    g_swapfly.iconIdx = -1;
    g_swapfly.hPage = nullptr;
    g_swapfly.startTick = 0;
}

static void SwapFly_Tick()
{
    if (!g_swapfly.running) return;

    DWORD now = GetTickCount();
    DWORD dt = now - g_swapfly.startTick;

    float t = (g_swapfly.durationMs > 0) ? (float)dt / (float)g_swapfly.durationMs : 1.0f;
    t = std::clamp(t, 0.0f, 1.0f);
    float e = EaseOutCubic01(t);

    float x = g_swapfly.x0 + (g_swapfly.x1 - g_swapfly.x0) * e;
    float y = g_swapfly.y0 + (g_swapfly.y1 - g_swapfly.y0) * e;

    SwapFly_UpdateLayered((int)std::lround(x), (int)std::lround(y), 225);

    if (t >= 1.0f - 1e-4f)
        SwapFly_Stop(true);
}

static bool SwapFly_Start(HWND hPage, uint16_t srcHid, uint16_t dstHid, BindAction pendingAct, int pendingPadIndex, bool pendingCompound)
{
    if (!hPage) return false;
    if (!srcHid || !dstHid) return false;

    HWND hSrcBtn = GetBtnForHid(srcHid);
    HWND hDstBtn = GetBtnForHid(dstHid);
    if (!hSrcBtn || !hDstBtn) return false;

    int iconIdx = FindIconIdxForAction(pendingAct);
    if (iconIdx < 0) return false;

    if (g_swapfly.running)
        SwapFly_Stop(true);

    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hPage, GWLP_HINSTANCE);
    HWND ownerTop = GetAncestor(hPage, GA_ROOT);

    SwapFly_EnsureGhostWindow(hInst, ownerTop);
    if (!SwapFly_EnsureSurface(hPage))
        return false;

    g_swapfly.hPage = hPage;
    g_swapfly.running = true;
    g_swapfly.srcHid = srcHid;
    g_swapfly.dstHid = dstHid;
    g_swapfly.pendingAct = pendingAct;
    g_swapfly.pendingCompound = pendingCompound;
    g_swapfly.pendingPadIndex = std::clamp(pendingPadIndex, 0, 3);
    g_swapfly.iconIdx = iconIdx;
    g_swapfly.startTick = GetTickCount();
    g_swapfly.durationMs = 170;

    SwapFly_RenderIcon();

    RECT rcSrc{}, rcDst{};
    GetWindowRect(hSrcBtn, &rcSrc);
    GetWindowRect(hDstBtn, &rcDst);

    int cx0 = (rcDst.left + rcDst.right) / 2;
    int cy0 = (rcDst.top + rcDst.bottom) / 2;

    int cx1 = (rcSrc.left + rcSrc.right) / 2;
    int cy1 = (rcSrc.top + rcSrc.bottom) / 2;

    g_swapfly.x0 = (float)(cx0 - g_swapfly.size / 2);
    g_swapfly.y0 = (float)(cy0 - g_swapfly.size / 2);

    g_swapfly.x1 = (float)(cx1 - g_swapfly.size / 2);
    g_swapfly.y1 = (float)(cy1 - g_swapfly.size / 2);

    SwapFly_UpdateLayered((int)std::lround(g_swapfly.x0), (int)std::lround(g_swapfly.y0), 225);
    SetTimer(hPage, KEYSWAP_TIMER_ID, 15, nullptr);

    InvalidateKeyByHid(srcHid);
    return true;
}

// -----------------------------------------------------------------------------
// Delete shrink animation (RMB unbind): icon shrinks to zero on the key
// -----------------------------------------------------------------------------
struct KeyDeleteShrinkState
{
    bool running = false;
    HWND hPage = nullptr;

    HWND hGhost = nullptr;
    int  size = 0;

    HDC     memDC = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    void* bits = nullptr;

    int iconIdx = -1;
    int padIndex = 0;

    float x = 0.0f; // top-left screen
    float y = 0.0f;

    DWORD startTick = 0;
    DWORD durationMs = 140;
};

static KeyDeleteShrinkState g_kdel;

static void KeyDel_FreeSurface()
{
    if (g_kdel.memDC)
    {
        if (g_kdel.oldBmp) SelectObject(g_kdel.memDC, g_kdel.oldBmp);
        g_kdel.oldBmp = nullptr;
    }
    if (g_kdel.bmp)
    {
        DeleteObject(g_kdel.bmp);
        g_kdel.bmp = nullptr;
    }
    if (g_kdel.memDC)
    {
        DeleteDC(g_kdel.memDC);
        g_kdel.memDC = nullptr;
    }
    g_kdel.bits = nullptr;
    g_kdel.size = 0;
}

static void KeyDel_EnsureGhostWindow(HINSTANCE hInst, HWND hOwnerTop)
{
    if (g_kdel.hGhost) return;

    EnsureGhostClassRegistered(hInst);

    g_kdel.hGhost = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        L"KeyboardBindGhostWindow",
        L"",
        WS_POPUP,
        0, 0, 1, 1,
        hOwnerTop, nullptr, hInst, nullptr);

    if (g_kdel.hGhost)
        ShowWindow(g_kdel.hGhost, SW_HIDE);
}

static bool KeyDel_EnsureSurface(HWND hwndForDpi)
{
    if (!g_kdel.hGhost) return false;

    int want = (int)Settings_GetBoundKeyIconSizePx();
    int sz = WinUtil_ScalePx(hwndForDpi, want);
    sz = std::clamp(sz, 12, 128);

    if (g_kdel.size == sz && g_kdel.memDC && g_kdel.bmp && g_kdel.bits)
        return true;

    g_kdel.size = sz;
    KeyDel_FreeSurface();

    HDC screen = GetDC(nullptr);
    g_kdel.memDC = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = sz;
    bi.bmiHeader.biHeight = -sz;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    g_kdel.bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &g_kdel.bits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!g_kdel.memDC || !g_kdel.bmp || !g_kdel.bits)
    {
        KeyDel_FreeSurface();
        return false;
    }

    g_kdel.oldBmp = SelectObject(g_kdel.memDC, g_kdel.bmp);
    return true;
}

static void KeyDel_RenderScaled(float scale01)
{
    if (!g_kdel.memDC || !g_kdel.bits) return;
    int sz = g_kdel.size;
    if (sz <= 0) return;

    scale01 = std::clamp(scale01, 0.0f, 1.0f);

    std::memset(g_kdel.bits, 0, (size_t)sz * (size_t)sz * 4);

    int d = (int)std::lround((float)sz * scale01);

    // IMPORTANT: no 1px leftover
    if (d <= 1) return;

    d = std::clamp(d, 2, sz);

    int x = (sz - d) / 2;
    int y = (sz - d) / 2;
    RECT rc{ x, y, x + d, y + d };

    int styleVariant = GetRemapStyleVariantForPad(g_kdel.padIndex);
    RemapIcons_DrawGlyphAA(g_kdel.memDC, rc, g_kdel.iconIdx, true, 0.075f, styleVariant);
}

static void KeyDel_UpdateLayered(BYTE alpha = 225)
{
    if (!g_kdel.hGhost || !g_kdel.memDC) return;

    HDC screen = GetDC(nullptr);

    POINT ptPos{ (int)std::lround(g_kdel.x), (int)std::lround(g_kdel.y) };
    SIZE  sz{ g_kdel.size, g_kdel.size };
    POINT ptSrc{ 0, 0 };

    BLENDFUNCTION bf{};
    bf.BlendOp = AC_SRC_OVER;
    bf.SourceConstantAlpha = alpha;
    bf.AlphaFormat = AC_SRC_ALPHA;

    UpdateLayeredWindow(g_kdel.hGhost, screen, &ptPos, &sz, g_kdel.memDC, &ptSrc, 0, &bf, ULW_ALPHA);
    ReleaseDC(nullptr, screen);

    ShowWindow(g_kdel.hGhost, SW_SHOWNOACTIVATE);
}

static void KeyDel_Stop()
{
    if (!g_kdel.running) return;

    if (g_kdel.hPage)
        KillTimer(g_kdel.hPage, KEYDELETE_TIMER_ID);

    if (g_kdel.hGhost)
        ShowWindow(g_kdel.hGhost, SW_HIDE);

    g_kdel.running = false;
    g_kdel.hPage = nullptr;
    g_kdel.iconIdx = -1;
    g_kdel.padIndex = 0;
    g_kdel.startTick = 0;
}

static bool KeyDel_Start(HWND hPage, HWND hBtn, int iconIdx, int padIndex)
{
    if (!hPage || !hBtn) return false;
    if (iconIdx < 0) return false;

    if (g_kdel.running)
        KeyDel_Stop();

    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hPage, GWLP_HINSTANCE);
    HWND ownerTop = GetAncestor(hPage, GA_ROOT);

    KeyDel_EnsureGhostWindow(hInst, ownerTop);
    if (!KeyDel_EnsureSurface(hBtn))
        return false;

    RECT rcBtn{};
    GetWindowRect(hBtn, &rcBtn);

    int cx = (rcBtn.left + rcBtn.right) / 2;
    int cy = (rcBtn.top + rcBtn.bottom) / 2;

    g_kdel.hPage = hPage;
    g_kdel.running = true;
    g_kdel.iconIdx = iconIdx;
    g_kdel.padIndex = std::clamp(padIndex, 0, 3);

    g_kdel.x = (float)(cx - g_kdel.size / 2);
    g_kdel.y = (float)(cy - g_kdel.size / 2);

    g_kdel.startTick = GetTickCount();
    g_kdel.durationMs = 140;

    KeyDel_RenderScaled(1.0f);
    KeyDel_UpdateLayered(225);

    SetTimer(hPage, KEYDELETE_TIMER_ID, 15, nullptr);
    return true;
}

static void KeyDel_Tick()
{
    if (!g_kdel.running) return;

    DWORD now = GetTickCount();
    DWORD dt = now - g_kdel.startTick;

    float t = (g_kdel.durationMs > 0) ? (float)dt / (float)g_kdel.durationMs : 1.0f;
    t = std::clamp(t, 0.0f, 1.0f);

    float e = EaseOutCubic01(t);
    float scale = 1.0f - e;

    if (t >= 1.0f - 1e-4f)
        scale = 0.0f;

    KeyDel_RenderScaled(scale);
    KeyDel_UpdateLayered(225);

    if (t >= 1.0f - 1e-4f)
        KeyDel_Stop();
}

// -----------------------------------------------------------------------------
// Dragging state (existing)
// -----------------------------------------------------------------------------
struct KeyIconDragState
{
    bool dragging = false;
    bool growing = false;

    uint16_t srcHid = 0;
    uint16_t hoverHid = 0;
    int srcPadIndex = 0;

    BindAction action{};
    int iconIdx = -1;

    HWND hPage = nullptr;

    HWND hGhost = nullptr;
    int ghostW = 0;
    int ghostH = 0;

    HDC     memDC = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    void* bits = nullptr;

    float gx = 0.0f, gy = 0.0f;
    float tx = 0.0f, ty = 0.0f;
    DWORD lastTick = 0;
    DWORD growStartTick = 0;
    DWORD growDurationMs = 0;
    float growFromScale = 1.0f;

    // NEW: shrink-out animation when dropping to empty (unbind)
    bool shrinking = false;
    DWORD shrinkStartTick = 0;
    DWORD shrinkDurationMs = 140;
};

static KeyIconDragState g_kdrag;

static void KeyDrag_FreeSurface()
{
    if (g_kdrag.memDC)
    {
        if (g_kdrag.oldBmp) SelectObject(g_kdrag.memDC, g_kdrag.oldBmp);
        g_kdrag.oldBmp = nullptr;
    }
    if (g_kdrag.bmp)
    {
        DeleteObject(g_kdrag.bmp);
        g_kdrag.bmp = nullptr;
    }
    if (g_kdrag.memDC)
    {
        DeleteDC(g_kdrag.memDC);
        g_kdrag.memDC = nullptr;
    }
    g_kdrag.bits = nullptr;
}

static bool KeyDrag_EnsureSurface()
{
    if (!g_kdrag.hGhost) return false;
    if (g_kdrag.ghostW <= 0 || g_kdrag.ghostH <= 0) return false;

    KeyDrag_FreeSurface();

    HDC screen = GetDC(nullptr);
    g_kdrag.memDC = CreateCompatibleDC(screen);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = g_kdrag.ghostW;
    bi.bmiHeader.biHeight = -g_kdrag.ghostH;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    g_kdrag.bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &g_kdrag.bits, nullptr, 0);
    ReleaseDC(nullptr, screen);

    if (!g_kdrag.memDC || !g_kdrag.bmp || !g_kdrag.bits)
    {
        KeyDrag_FreeSurface();
        return false;
    }

    g_kdrag.oldBmp = SelectObject(g_kdrag.memDC, g_kdrag.bmp);
    return true;
}

static void KeyDrag_EnsureGhostWindow(HINSTANCE hInst, HWND hOwnerTop)
{
    if (g_kdrag.hGhost) return;

    EnsureGhostClassRegistered(hInst);

    g_kdrag.hGhost = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        L"KeyboardBindGhostWindow",
        L"",
        WS_POPUP,
        0, 0, 1, 1,
        hOwnerTop, nullptr, hInst, nullptr);

    if (g_kdrag.hGhost)
        ShowWindow(g_kdrag.hGhost, SW_HIDE);
}

static void KeyDrag_UpdateLayered(int x, int y)
{
    if (!g_kdrag.hGhost || !g_kdrag.memDC) return;

    BYTE alpha = 255;

    HDC screen = GetDC(nullptr);

    POINT ptPos{ x, y };
    SIZE  sz{ g_kdrag.ghostW, g_kdrag.ghostH };
    POINT ptSrc{ 0, 0 };

    BLENDFUNCTION bf{};
    bf.BlendOp = AC_SRC_OVER;
    bf.SourceConstantAlpha = alpha;
    bf.AlphaFormat = AC_SRC_ALPHA;

    UpdateLayeredWindow(g_kdrag.hGhost, screen, &ptPos, &sz, g_kdrag.memDC, &ptSrc, 0, &bf, ULW_ALPHA);
    ReleaseDC(nullptr, screen);

    ShowWindow(g_kdrag.hGhost, SW_SHOWNOACTIVATE);
}

static void KeyDrag_Hide()
{
    if (g_kdrag.hGhost)
        ShowWindow(g_kdrag.hGhost, SW_HIDE);
}

static void KeyDrag_Stop()
{
    if (!g_kdrag.dragging && !g_kdrag.shrinking) return;

    uint16_t oldSrc = g_kdrag.srcHid;

    g_kdrag.dragging = false;
    g_kdrag.growing = false;
    g_kdrag.shrinking = false;

    if (g_kdrag.hPage)
    {
        KillTimer(g_kdrag.hPage, KEYDRAG_TIMER_ID);
        if (GetCapture() == g_kdrag.hPage)
            ReleaseCapture();
    }

    KeyboardUI_SetDragHoverHid(0);
    KeyDrag_Hide();

    g_kdrag.srcHid = 0;
    g_kdrag.hoverHid = 0;
    g_kdrag.srcPadIndex = 0;
    g_kdrag.action = {};
    g_kdrag.iconIdx = -1;
    g_kdrag.lastTick = 0;
    g_kdrag.growStartTick = 0;
    g_kdrag.growDurationMs = 0;
    g_kdrag.growFromScale = 1.0f;
    g_kdrag.hPage = nullptr;

    InvalidateKeyByHid(oldSrc);
}

static bool KeyDrag_TryPickTargetKey(HWND hPage, POINT ptScreen, uint16_t& outHid, RECT& outRc)
{
    outHid = 0;
    outRc = RECT{};
    if (KeyboardPageMain_UsesHitModel(hPage))
        return KeyboardPageMain_FindModelKey(hPage, ptScreen, -1, false, outHid, outRc) ||
            KeyboardPageMain_FindModelKey(hPage, ptScreen, S(hPage, 42), false, outHid, outRc);

    HWND w = WindowFromPoint(ptScreen);
    if (w)
    {
        for (HWND cur = w; cur; cur = GetParent(cur))
        {
            if (GetParent(cur) == hPage)
            {
                uint16_t hid = (uint16_t)GetWindowLongPtrW(cur, GWLP_USERDATA);
                if (hid != 0 && KeyboardUI_HasHid(hid))
                {
                    GetWindowRect(cur, &outRc);
                    outHid = hid;
                    return true;
                }
                break;
            }
            if (cur == hPage) break;
        }
    }

    int thr = S(hPage, 42);
    int thr2 = thr * thr;

    int best = INT_MAX;
    uint16_t bestHid = 0;
    RECT bestRc{};

    for (uint16_t hid : g_hids)
    {
        HWND btn = g_btnByHid[hid];
        if (!btn || !IsWindowVisible(btn)) continue;

        RECT rc{};
        GetWindowRect(btn, &rc);

        int dx = 0;
        if (ptScreen.x < rc.left) dx = rc.left - ptScreen.x;
        else if (ptScreen.x > rc.right) dx = ptScreen.x - rc.right;

        int dy = 0;
        if (ptScreen.y < rc.top) dy = rc.top - ptScreen.y;
        else if (ptScreen.y > rc.bottom) dy = ptScreen.y - rc.bottom;

        int d2 = dx * dx + dy * dy;
        if (d2 < best)
        {
            best = d2;
            bestHid = hid;
            bestRc = rc;
        }
    }

    if (g_mouseSlotsVisible)
    {
        for (uint16_t hid : kMouseSlotHids)
        {
            HWND btn = g_btnByHid[hid];
            if (!btn || !IsWindowVisible(btn)) continue;

            RECT rc{};
            GetWindowRect(btn, &rc);

            int dx = 0;
            if (ptScreen.x < rc.left) dx = rc.left - ptScreen.x;
            else if (ptScreen.x > rc.right) dx = ptScreen.x - rc.right;

            int dy = 0;
            if (ptScreen.y < rc.top) dy = rc.top - ptScreen.y;
            else if (ptScreen.y > rc.bottom) dy = ptScreen.y - rc.bottom;

            int d2 = dx * dx + dy * dy;
            if (d2 < best)
            {
                best = d2;
                bestHid = hid;
                bestRc = rc;
            }
        }
    }

    if (bestHid != 0 && best <= thr2)
    {
        outHid = bestHid;
        outRc = bestRc;
        return true;
    }

    return false;
}

static void KeyDrag_RenderGlyphToSurfaceScaled(float scale01)
{
    if (!g_kdrag.memDC || !g_kdrag.bits) return;

    int sz = g_kdrag.ghostW;
    if (sz <= 0 || g_kdrag.ghostH != sz) return;

    scale01 = std::clamp(scale01, 0.0f, 1.0f);

    std::memset(g_kdrag.bits, 0, (size_t)sz * (size_t)sz * 4);

    int d = (int)std::lround((float)sz * scale01);

    // IMPORTANT: avoid 1px artifact
    if (d <= 1) return;

    d = std::clamp(d, 2, sz);

    int x = (sz - d) / 2;
    int y = (sz - d) / 2;
    RECT rc{ x, y, x + d, y + d };

    int styleVariant = GetRemapStyleVariantForPad(g_kdrag.srcPadIndex);
    RemapIcons_DrawGlyphAA(g_kdrag.memDC, rc, g_kdrag.iconIdx, true, 0.135f, styleVariant);
}

static void KeyDrag_BeginShrinkOut()
{
    if (!g_kdrag.hPage) return;
    if (!g_kdrag.hGhost) return;

    g_kdrag.dragging = false;
    g_kdrag.growing = false;
    g_kdrag.shrinking = true;
    g_kdrag.shrinkStartTick = GetTickCount();
    g_kdrag.shrinkDurationMs = 140;

    g_kdrag.hoverHid = 0;
    KeyboardUI_SetDragHoverHid(0);

    // release capture so UI returns to normal
    if (GetCapture() == g_kdrag.hPage)
        ReleaseCapture();

    // keep timer running (reuse same timer id)
    UINT tickMs = std::clamp(Settings_GetUIRefreshMs(), 1u, 50u);
    SetTimer(g_kdrag.hPage, KEYDRAG_TIMER_ID, tickMs, nullptr);
}

static void KeyDrag_ShrinkTick()
{
    if (!g_kdrag.shrinking || !g_kdrag.hPage) return;

    DWORD now = GetTickCount();
    DWORD dt = now - g_kdrag.shrinkStartTick;

    float t = (g_kdrag.shrinkDurationMs > 0) ? (float)dt / (float)g_kdrag.shrinkDurationMs : 1.0f;
    t = std::clamp(t, 0.0f, 1.0f);

    float e = EaseOutCubic01(t);
    float scale = 1.0f - e;

    if (t >= 1.0f - 1e-4f)
        scale = 0.0f;

    KeyDrag_RenderGlyphToSurfaceScaled(scale);
    KeyDrag_UpdateLayered((int)lroundf(g_kdrag.gx), (int)lroundf(g_kdrag.gy));

    if (t >= 1.0f - 1e-4f)
    {
        g_kdrag.shrinking = false;
        KeyDrag_Hide();

        KillTimer(g_kdrag.hPage, KEYDRAG_TIMER_ID);

        // fully reset state
        g_kdrag.srcHid = 0;
        g_kdrag.hoverHid = 0;
        g_kdrag.srcPadIndex = 0;
        g_kdrag.action = {};
        g_kdrag.iconIdx = -1;
        g_kdrag.lastTick = 0;
        g_kdrag.growing = false;
        g_kdrag.growStartTick = 0;
        g_kdrag.growDurationMs = 0;
        g_kdrag.growFromScale = 1.0f;
        g_kdrag.hPage = nullptr;
    }
}

static void KeyDrag_Tick()
{
    if (!g_kdrag.hPage) return;

    if (g_kdrag.shrinking)
    {
        KeyDrag_ShrinkTick();
        return;
    }

    if (!g_kdrag.dragging) return;

    POINT pt{};
    GetCursorPos(&pt);

    uint16_t hid = 0;
    RECT rcKey{};
    KeyDrag_TryPickTargetKey(g_kdrag.hPage, pt, hid, rcKey);

    g_kdrag.hoverHid = hid;
    KeyboardUI_SetDragHoverHid(hid);

    if (hid != 0)
    {
        int cx = (rcKey.left + rcKey.right) / 2;
        int cy = (rcKey.top + rcKey.bottom) / 2;
        g_kdrag.tx = (float)(cx - g_kdrag.ghostW / 2);
        g_kdrag.ty = (float)(cy - g_kdrag.ghostH / 2);
    }
    else
    {
        g_kdrag.tx = (float)(pt.x - g_kdrag.ghostW / 2);
        g_kdrag.ty = (float)(pt.y - g_kdrag.ghostH / 2);
    }

    DWORD now = GetTickCount();
    float dt = 0.016f;
    if (g_kdrag.lastTick != 0)
    {
        dt = (float)(now - g_kdrag.lastTick) / 1000.0f;
        dt = std::clamp(dt, 0.001f, 0.050f);
    }
    g_kdrag.lastTick = now;

    const float lambda = (hid != 0) ? 24.0f : 18.0f;
    float a = 1.0f - expf(-lambda * dt);

    g_kdrag.gx += (g_kdrag.tx - g_kdrag.gx) * a;
    g_kdrag.gy += (g_kdrag.ty - g_kdrag.gy) * a;

    float renderScale = 1.0f;
    if (g_kdrag.growing)
    {
        DWORD growDt = now - g_kdrag.growStartTick;
        float gt = (g_kdrag.growDurationMs > 0) ? (float)growDt / (float)g_kdrag.growDurationMs : 1.0f;
        gt = std::clamp(gt, 0.0f, 1.0f);
        float ge = EaseOutCubic01(gt);
        renderScale = g_kdrag.growFromScale + (1.0f - g_kdrag.growFromScale) * ge;
        if (gt >= 1.0f - 1e-4f)
        {
            g_kdrag.growing = false;
            renderScale = 1.0f;
        }
    }

    KeyDrag_RenderGlyphToSurfaceScaled(renderScale);
    KeyDrag_UpdateLayered((int)lroundf(g_kdrag.gx), (int)lroundf(g_kdrag.gy));
}

static bool HitTestGearMarker(HWND hBtn, POINT ptClient)
{
    if (!hBtn) return false;

    RECT rc{};
    GetClientRect(hBtn, &rc);

    RECT inner = rc;
    InflateRect(&inner, -3, -3);

    // MUST match DrawOverrideGearMarkerAA() geometry in keyboard_render.cpp
    int d = WinUtil_ScalePx(hBtn, 11);
    d = std::clamp(d, 7, 24);

    int pad = WinUtil_ScalePx(hBtn, 0);
    pad = std::clamp(pad, 0, 24);

    int x = inner.right - pad - d;
    int y = inner.top + pad;

    if (x < inner.left + 1) x = inner.left + 1;
    if (y < inner.top + 1) y = inner.top + 1;

    RECT r{ x, y, x + d, y + d };

    return (ptClient.x >= r.left && ptClient.x < r.right &&
        ptClient.y >= r.top && ptClient.y < r.bottom);
}

static bool StartKeyDragFromButton(HWND hBtn, uint16_t hid, POINT ptClient)
{
    if (g_activeSubTab != 0) return false;

    if (g_swapfly.running)
        SwapFly_Stop(true);

    if (!hid) return false;
    DisplayedKeyIconEntry picked{};
    RECT pickedRc{};
    if (!HitTestDisplayedIconOnButton(hBtn, hid, ptClient, picked, pickedRc))
        return false;

    BindAction act = picked.action;
    int srcPadIndex = picked.padIndex;
    int iconIdx = picked.iconIdx;
    if (iconIdx < 0)
        return false;

    HWND hPage = GetParent(hBtn);
    if (!hPage) return false;

    HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hPage, GWLP_HINSTANCE);
    HWND ownerTop = GetAncestor(hPage, GA_ROOT);

    KeyDrag_Stop();

    g_kdrag.dragging = true;
    g_kdrag.growing = false;
    g_kdrag.shrinking = false;
    g_kdrag.srcHid = hid;
    g_kdrag.hoverHid = 0;
    g_kdrag.srcPadIndex = srcPadIndex;
    g_kdrag.action = act;
    g_kdrag.iconIdx = iconIdx;
    g_kdrag.hPage = hPage;

    g_kdrag.ghostW = WinUtil_ScalePx(hBtn, (int)Settings_GetDragIconSizePx());
    g_kdrag.ghostH = g_kdrag.ghostW;

    KeyDrag_EnsureGhostWindow(hInst, ownerTop);
    if (!KeyDrag_EnsureSurface())
        return false;

    POINT iconCenter{
        (pickedRc.left + pickedRc.right) / 2,
        (pickedRc.top + pickedRc.bottom) / 2 };
    ClientToScreen(hBtn, &iconCenter);

    g_kdrag.gx = (float)(iconCenter.x - g_kdrag.ghostW / 2);
    g_kdrag.gy = (float)(iconCenter.y - g_kdrag.ghostH / 2);
    g_kdrag.tx = g_kdrag.gx;
    g_kdrag.ty = g_kdrag.gy;
    g_kdrag.lastTick = 0;
    int miniW = std::max<int>(1, (int)(pickedRc.right - pickedRc.left));
    g_kdrag.growFromScale = std::clamp((float)miniW / (float)std::max<int>(1, g_kdrag.ghostW), 0.20f, 1.0f);
    g_kdrag.growStartTick = GetTickCount();
    g_kdrag.growDurationMs = 120;
    g_kdrag.growing = (g_kdrag.growFromScale < 0.995f);

    SetFocus(hPage);
    SetCapture(hPage);

    UINT tickMs = std::clamp(Settings_GetUIRefreshMs(), 1u, 50u);
    SetTimer(hPage, KEYDRAG_TIMER_ID, tickMs, nullptr);

    KeyboardUI_SetDragHoverHid(0);
    InvalidateRect(hBtn, nullptr, FALSE);
    UpdateWindow(hBtn);

    KeyDrag_RenderGlyphToSurfaceScaled(g_kdrag.growing ? g_kdrag.growFromScale : 1.0f);
    KeyDrag_UpdateLayered((int)lroundf(g_kdrag.gx), (int)lroundf(g_kdrag.gy));

    return true;
}

static LRESULT CALLBACK KeyBtnSubclassProc(HWND hBtn, UINT msg, WPARAM wParam, LPARAM lParam,
    UINT_PTR, DWORD_PTR dwRefData)
{
    uint16_t hid = (uint16_t)dwRefData;

    // Own the complete paint lifecycle. Native owner-draw BUTTON still clears
    // its rectangular background before WM_DRAWITEM (notably WM_PRINTCLIENT).
    // That destroys neighbour pixels before the compound renderer can clip.
    // Retain native input/capture semantics, but never invoke its paint path.
    if (msg == WM_ERASEBKGND) return 1;
    if (KeyDrawnByCanvas(hBtn)) {
        if (msg == WM_PAINT) {
            ValidateRect(hBtn, nullptr);
            RequestKeyboardCanvasFrame();
            return 0;
        }
        if (msg == WM_WINDOWPOSCHANGED || msg == WM_SHOWWINDOW || msg == WM_ENABLE || msg == WM_SETTEXT ||
            msg == BM_SETSTATE)
        {
            if (msg != BM_SETSTATE) MarkCanvasKeysDirty();
            RequestKeyboardCanvasFrame();
        }
    }
    if (msg == WM_PAINT || msg == WM_PRINTCLIENT) {
        PAINTSTRUCT ps{};
        HDC dc = msg == WM_PAINT ? BeginPaint(hBtn,&ps) : reinterpret_cast<HDC>(wParam);
        if (dc) {
            DRAWITEMSTRUCT item{};
            item.CtlType=ODT_BUTTON; item.CtlID=GetDlgCtrlID(hBtn);
            item.itemAction=ODA_DRAWENTIRE; item.hwndItem=hBtn; item.hDC=dc;
            GetClientRect(hBtn,&item.rcItem);
            if (!IsWindowEnabled(hBtn)) item.itemState|=ODS_DISABLED;
            if (SendMessageW(hBtn,BM_GETSTATE,0,0)&BST_PUSHED) item.itemState|=ODS_SELECTED;
            SendMessageW(GetParent(hBtn),WM_DRAWITEM,item.CtlID,reinterpret_cast<LPARAM>(&item));
        }
        if (msg == WM_PAINT) EndPaint(hBtn,&ps);
        return 0;
    }

    // Premium UX: hand cursor over the gear marker (override indicator)
    if (msg == WM_SETCURSOR)
    {
        if (g_activeSubTab == 1 && halljoy::keycode::IsSupported(hid) &&
            !MouseBind_IsPseudoHid(hid))
        {
            if (KeySettings_GetUseUnique(hid))
            {
                POINT pt{};
                GetCursorPos(&pt);
                ScreenToClient(hBtn, &pt);

                // Show hand only when really over the gear marker
                if (HitTestGearMarker(hBtn, pt))
                {
                    SetCursor(LoadCursorW(nullptr, IDC_HAND));
                    return TRUE;
                }
            }
        }
        // else fall through
    }

    if (msg == WM_RBUTTONUP)
    {
        if (hid != 0 && g_activeSubTab == 0)
        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            DisplayedKeyIconEntry picked{};
            RECT pickedRc{};
            bool pickedSpecific = HitTestDisplayedIconOnButton(hBtn, hid, pt, picked, pickedRc);

            // If key has a bound icon, play shrink animation on top of the key.
            BindAction act{};
            int padIndex = 0;
            int iconIdx = -1;
            if (pickedSpecific)
            {
                act = picked.action;
                padIndex = picked.padIndex;
                iconIdx = picked.iconIdx;
            }
            else if (FindDisplayedActionByHid(hid, act, padIndex))
            {
                iconIdx = FindIconIdxForAction(act);
            }

            if (iconIdx >= 0)
            {
                HWND hPage = GetParent(hBtn);
                KeyDel_Start(hPage, hBtn, iconIdx, padIndex);

                // Logical unbind happens immediately (visual is handled by overlay ghost)
                if (pickedSpecific || BindingAction_IsMidi(act))
                    BindingActions_RemoveFromPad(padIndex, act, hid);
                else
                    Bindings_ClearHidForPad(padIndex, hid);
                KeyboardUI_SaveBindingsAfterUserChange(hBtn);
                InvalidateRect(hBtn, nullptr, FALSE);
            }
        }
        return 0;
    }

    if (msg == WM_LBUTTONUP && g_activeSubTab == 0 && !MouseBind_IsPseudoHid(hid))
    {
        // The native button must release capture before the visual-only hint starts.
        const LRESULT result = DefSubclassProc(hBtn, msg, wParam, lParam);
        RECT client{};
        GetClientRect(hBtn, &client);
        const POINT releasedAt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
        if (PtInRect(&client, releasedAt))
            RemapPanel_ShowBindingHint(g_hPageRemap);
        return result;
    }

    if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK)
    {
        POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };

        // Remap tab: allow dragging bound icon as before
        if (StartKeyDragFromButton(hBtn, hid, pt))
            return 0;

        // Configuration tab (premium): if Override is enabled for this key,
        // ANY click on the key reliably triggers wow-spin.
        // This removes the "sometimes works" feeling caused by tiny gear hitbox.
        if (g_activeSubTab == 1 && halljoy::keycode::IsSupported(hid))
        {
            if (!MouseBind_IsPseudoHid(hid) && KeySettings_GetUseUnique(hid))
            {
                SetSelectedHid(hid);
                KeyboardRender_OnGearClicked(hid);

                // Ensure keyboard shortcuts go to config page (Ctrl+Z/Ctrl+S etc.)
                if (g_hPageConfig) SetFocus(g_hPageConfig);

                InvalidateRect(hBtn, nullptr, FALSE);
                return 0; // swallow click (we already selected + triggered spin)
            }
        }

        return DefSubclassProc(hBtn, msg, wParam, lParam);
    }

    return DefSubclassProc(hBtn, msg, wParam, lParam);
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeyboardUI_TestSupportDismissal()
{
    using namespace halljoy::keyboard_support;
    const auto savedStatus = GetStatusSnapshot();
    const auto savedSession = g_supportBannerSession;
    SetSearchObservation(true, true, GenericProtocol);
    WNDCLASSW wc{}; wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpfnWndProc = SupportBannerProc; wc.lpszClassName = L"HallJoySupportDismissTest";
    RegisterClassW(&wc);
    HWND host = CreateWindowW(L"STATIC", L"", WS_POPUP, 0,0,900,300,nullptr,nullptr,wc.hInstance,nullptr);
    HWND card = CreateWindowW(wc.lpszClassName,L"",WS_CHILD|WS_VISIBLE,0,0,850,154,host,nullptr,wc.hInstance,nullptr);
    bool ok = host && card;
    RECT rc{}; GetClientRect(card,&rc);
    g_supportBannerSession = {GetTickCount64()};
    auto layout = SupportBanner_GetLayout(card,rc.right);
    ok &= IsRectEmpty(&layout.close) != FALSE;
    g_supportBannerSession.startedAt = GetTickCount64()-60000;
    layout = SupportBanner_GetLayout(card,rc.right);
    ok &= !IsRectEmpty(&layout.close) && layout.close.left > layout.qr.right && layout.close.right <= rc.right;
    const auto center = MAKELPARAM((layout.close.left+layout.close.right)/2,(layout.close.top+layout.close.bottom)/2);
    SendMessageW(card,WM_LBUTTONDOWN,MK_LBUTTON,center);
    SendMessageW(card,WM_CANCELMODE,0,0);
    SendMessageW(card,WM_LBUTTONUP,0,center);
    ok &= !g_supportBannerSession.dismissed;
    SendMessageW(card,WM_LBUTTONDOWN,MK_LBUTTON,center);
    SendMessageW(card,WM_LBUTTONUP,0,center);
    ok &= g_supportBannerSession.dismissed && !(GetWindowLongW(card,GWL_STYLE)&WS_VISIBLE);
    DestroyWindow(host);
    g_supportBannerSession = savedSession;
    g_supportBannerHot = g_supportBannerPressed = SupportBannerAction::None;
    SetSearchObservation(savedStatus.searchCompleted,savedStatus.analogSourceConnected,savedStatus.frozenModels,
        savedStatus.communicationWarning,savedStatus.unsupportedModel);
    return ok;
}

bool KeyboardUI_TestPausePreview()
{
    // Called from the existing private-desktop suite, never the user's desktop.
    WNDCLASSW wc{}; wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpfnWndProc = PausePreviewProc; wc.lpszClassName = L"HallJoyPausePreview";
    RegisterClassW(&wc);
    HWND host = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 500, 250, nullptr, nullptr, wc.hInstance, nullptr);
    HWND card = CreateWindowW(wc.lpszClassName, L"", WS_CHILD, 0, 0, 440, 96, host, nullptr, wc.hInstance, nullptr);
    if (!host || !card) { if (host) DestroyWindow(host); return false; }
    auto* state = reinterpret_cast<PausePreviewState*>(GetWindowLongPtrW(card, GWLP_USERDATA));
    using halljoy::runtime_command::State;
    halljoy::runtime_command::SnapshotV1 snapshot{};
    PausePreview_Apply(card, *state, snapshot);
    bool ok = !state->shown && !state->timer; // Initial owner Paused is not a user pause.
    ShowWindow(host, SW_SHOWNOACTIVATE);
    snapshot.commandGeneration = 2; snapshot.state = State::Paused;
    PausePreview_Apply(card, *state, snapshot); UpdateWindow(card);
    ok &= state->shown && state->timer && PausePreview_CanResume(*state);
    SendMessageW(card, WM_KEYDOWN, VK_RETURN, 0); SendMessageW(card, WM_CHAR, VK_SPACE, 0);
    MSG message{}; ok &= !PeekMessageW(&message, host, WM_APP + 363, WM_APP + 363, PM_REMOVE);
    const RECT button = PausePreview_Button(card);
    const LPARAM center = MAKELPARAM((button.left + button.right) / 2, (button.top + button.bottom) / 2);
    SendMessageW(card, WM_LBUTTONDOWN, MK_LBUTTON, center);
    SendMessageW(card, WM_CANCELMODE, 0, 0);
    SendMessageW(card, WM_LBUTTONUP, 0, center);
    ok &= !state->pending;
    for (int i = 0; i < 2; ++i) {
        SendMessageW(card, WM_LBUTTONDOWN, MK_LBUTTON, center);
        SendMessageW(card, WM_LBUTTONUP, 0, center);
    }
    ok &= state->pending && !state->timer && !PausePreview_CanResume(*state);
    ok &= PeekMessageW(&message, host, WM_APP + 363, WM_APP + 363, PM_REMOVE) != FALSE;
    ok &= !PeekMessageW(&message, host, WM_APP + 363, WM_APP + 363, PM_REMOVE);
    snapshot.state = State::ResumeRequested; PausePreview_Apply(card, *state, snapshot);
    ok &= state->shown && !state->timer && !PausePreview_CanResume(*state);
    snapshot.state = State::PauseFaulted; PausePreview_Apply(card, *state, snapshot);
    ok &= state->shown && !PausePreview_CanResume(*state);
    snapshot.state = State::Active; PausePreview_Apply(card, *state, snapshot);
    ok &= !state->shown && !state->timer && !IsWindowVisible(card);
    ShowWindow(host, SW_HIDE); snapshot.state = State::Paused; PausePreview_Apply(card, *state, snapshot);
    ok &= !state->timer;
    DestroyWindow(host);
    return ok;
}

bool KeyboardUI_TestCompoundButtonPaint()
{
    WNDCLASSW wc{}; wc.hInstance=GetModuleHandleW(nullptr);
    wc.lpszClassName=L"HallJoyCompoundPaintTest";
    wc.lpfnWndProc=[](HWND w,UINT m,WPARAM a,LPARAM b)->LRESULT {
        if (m==WM_DRAWITEM) {
            auto* item=reinterpret_cast<DRAWITEMSTRUCT*>(b);
            KeyboardRender_DrawKey(item,40,false,0.0f); return TRUE;
        }
        return DefWindowProcW(w,m,a,b);
    };
    RegisterClassW(&wc);
    HWND host=CreateWindowW(wc.lpszClassName,L"",WS_OVERLAPPED,0,0,300,300,nullptr,nullptr,wc.hInstance,nullptr);
    HWND key=CreateWindowW(L"BUTTON",L"Enter",WS_CHILD|BS_OWNERDRAW,0,0,10,10,host,nullptr,wc.hInstance,nullptr);
    SetWindowLongPtrW(key,GWLP_USERDATA,40);
    SetWindowSubclass(key,KeyBtnSubclassProc,1,40);
    HDC screen=GetDC(host), dc=CreateCompatibleDC(screen);
    HBITMAP bitmap=CreateCompatibleBitmap(screen,264,344);
    auto old=SelectObject(dc,bitmap); ReleaseDC(host,screen);
    HBRUSH sentinel=CreateSolidBrush(RGB(217,23,171));
    KeyDef definition{}; definition.w=66;definition.h=86;definition.notchW=12;definition.notchY=40;
    bool ok=host&&key&&dc&&bitmap;
    for (int scale : {1,4,2,1}) {
        KeyDef rectangular=definition; rectangular.notchW=rectangular.notchY=0;
        KeyShape_Set(key,rectangular,66*scale,86*scale);
        KeyShape_Set(key,definition,66*scale,86*scale);
        SetWindowPos(key,nullptr,0,0,66*scale,86*scale,SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOREDRAW);
        RECT all{0,0,264,344}; FillRect(dc,&all,sentinel);
        SendMessageW(key,WM_ERASEBKGND,(WPARAM)dc,0);
        SendMessageW(key,WM_PRINTCLIENT,(WPARAM)dc,PRF_CLIENT|PRF_ERASEBKGND);
        for(int y=40*scale;y<86*scale;++y) for(int x=0;x<12*scale;++x)
            ok &= GetPixel(dc,x,y)==RGB(217,23,171);
        ok &= GetPixel(dc,30*scale,20*scale)!=RGB(217,23,171);
    }
    DeleteObject(sentinel);SelectObject(dc,old);DeleteObject(bitmap);DeleteDC(dc);
    DestroyWindow(host);UnregisterClassW(wc.lpszClassName,wc.hInstance);
    return ok;
}
#endif

static HPEN PenDropHover()
{
    static HPEN p = CreatePen(PS_SOLID, 3, RGB(60, 200, 120));
    return p;
}

static void DrawDropHoverOutline(const DRAWITEMSTRUCT* dis)
{
    RECT rc = dis->rcItem;
    const POINT notch=KeyShape_Get(dis->hwndItem);
    const int inset=notch.x ? std::min(2,KeyShape_InnerInset(rc,notch)) : 2;
    InflateRect(&rc, -inset, -inset);

    HDC hdc = dis->hDC;
    HGDIOBJ oldPen = SelectObject(hdc, PenDropHover());
    HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));

    if (notch.x) {
        const auto points=KeyShape_Points(rc,POINT{notch.x,notch.y-2*inset});
        const int saved=SaveDC(hdc);
        if (saved) {
            ExcludeClipRect(hdc,dis->rcItem.left,dis->rcItem.top+notch.y,
                dis->rcItem.left+notch.x,dis->rcItem.bottom);
            Polygon(hdc,points.data(),(int)points.size());
            RestoreDC(hdc,saved);
        }
    } else Rectangle(hdc, rc.left, rc.top, rc.right, rc.bottom);

    SelectObject(hdc, oldBrush);
    SelectObject(hdc, oldPen);
}

struct CanvasKey
{
    HWND button = nullptr;
    int modelIndex = -1;
    RECT rc{};          // page coordinates
    POINT notch{};
    UINT dpi = 96;
    uint16_t hid = 0;
    bool enabled = true;
    wchar_t label[64]{};
};
static std::vector<CanvasKey> g_canvasKeys;
// Live animation: while displayed key values keep changing, the canvas draws at
// display rate and samples fresh values every frame instead of waiting for the
// UI timer (~15.6 ms Windows timer granularity made a sweep of every key judder).
static std::array<uint16_t, halljoy::keycode::kCount> g_canvasDrawnMilli = [] {
    std::array<uint16_t, halljoy::keycode::kCount> values{};
    values.fill(0xFFFF);
    return values;
}();
static DWORD g_canvasLastValueChange = 0;
static constexpr DWORD kCanvasLiveHoldMs = 150;

static void RefreshCanvasKeys(HWND page)
{
    if (!g_canvasKeysDirty) return;
    g_canvasKeysDirty = false;
    g_canvasKeys.clear();
    g_canvasKeys.reserve(g_keyButtons.size() + g_mouseButtons.size());
    const auto add = [&](HWND button, int modelIndex) {
        // Own WS_VISIBLE only: the canvas is not drawn while the page is hidden.
        const bool drawsFromModel = modelIndex >= 0 && g_previewKeyWindowsHidden;
        if (!button || !IsWindow(button) ||
            (!drawsFromModel && !(GetWindowLongPtrW(button, GWL_STYLE) & WS_VISIBLE))) return;
        CanvasKey key{};
        key.button = button;
        key.modelIndex = modelIndex;
        if (modelIndex < 0)
        {
            GetWindowRect(button, &key.rc);
            MapWindowPoints(nullptr, page, reinterpret_cast<POINT*>(&key.rc), 2);
            key.notch = KeyShape_Get(button);
        }
        key.dpi = WinUtil_GetDpiForWindowCompat(button);
        key.hid = (uint16_t)GetWindowLongPtrW(button, GWLP_USERDATA);
        key.enabled = IsWindowEnabled(button) != FALSE;
        GetWindowTextW(button, key.label, 63);
        g_canvasKeys.push_back(key);
    };
    const bool haveModel = KeyboardPageMain_UsesHitModel(page);
    for (size_t i = 0; i < g_keyButtons.size(); ++i)
        add(g_keyButtons[i], haveModel && i < g_keyHits.size() ? static_cast<int>(i) : -1);
    for (HWND b : g_mouseButtons) add(b, -1);
}

#if defined(HALLJOY_RUST_MAPPING)
static bool TestPreviewBoundsDuringResize()
{
    const HINSTANCE instance = GetModuleHandleW(nullptr);
    const HWND host = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
        0, 0, 1100, 720, nullptr, nullptr, instance, nullptr);
    if (!host) return false;

    const bool previousRustLayout = std::exchange(g_rustWindowLayoutEnabled, true);
    auto layout = std::make_shared<KeyboardLayoutSnapshot>();
    layout->keys = {{L"A", 4, 0, 0, 40}, {L"Enter", 40, 4, 900, 70, 90, -1, 25, 45}};
    g_previewLayout = layout;
    g_keyboardCanvas = halljoy::keyboard_canvas::Create(host, nullptr, nullptr);
    for (const KeyDef& key : layout->keys)
        g_keyButtons.push_back(CreateWindowW(L"BUTTON", key.label, WS_CHILD | BS_OWNERDRAW,
            0, 0, 0, 0, host, nullptr, instance, nullptr));
    g_canvasOrderDirty = true;

    const auto setWidth = [&](int width) {
        SetWindowPos(host, nullptr, 0, 0, width, 720, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        LayoutKeyboardButtons(host);
    };
    const auto bounds = [host](HWND window) {
        RECT rect{};
        GetWindowRect(window, &rect);
        MapWindowPoints(nullptr, host, reinterpret_cast<POINT*>(&rect), 2);
        return rect;
    };
    const HWND enter = g_keyButtons.back();
    bool ok = g_keyboardCanvas && g_keyButtons.front() && enter;
    if (ok)
    {
        setWidth(600);
        const RECT narrowCanvas = bounds(g_keyboardCanvas);
        const RECT narrowKey = bounds(enter);
        setWidth(1100);
        const RECT wideKey = bounds(enter);
        ok &= wideKey.bottom > narrowCanvas.bottom;

        g_previewSizing = true;
        setWidth(600);
        const RECT liveCanvas = bounds(g_keyboardCanvas);
        const RECT liveKey = bounds(enter);
        RECT client{};
        GetClientRect(host, &client);
        const auto pageLayout = CalculateWindowLayout(
            client, KeyboardBottomPx(host), 0, WinUtil_GetDpiForWindowCompat(host), 0, true);
        ok &= EqualRect(&liveCanvas, &narrowCanvas) && liveCanvas.bottom <= pageLayout.tabs.top;
        ok &= EqualRect(&liveKey, &wideKey) && !IsWindowVisible(enter);
        RefreshCanvasKeys(host);
        ok &= g_canvasKeys.size() == layout->keys.size();

        // Returning to the original width also has to restore native input.
        setWidth(1100);
        g_previewSizing = false;
        LayoutKeyboardButtons(host);
        const RECT restoredKey = bounds(enter);
        ok &= IsWindowVisible(enter) && EqualRect(&restoredKey, &wideKey);

        g_previewSizing = true;
        setWidth(600);
        g_previewSizing = false;
        LayoutKeyboardButtons(host);
        const RECT committedKey = bounds(enter);
        ok &= IsWindowVisible(enter) && EqualRect(&committedKey, &narrowKey);
    }

    DestroyKeyboardButtons();
    DestroyWindow(host);
    g_keyboardCanvas = nullptr;
    g_hPausePreview = nullptr;
    g_canvasKeys.clear();
    g_canvasOrderDirty = true;
    g_rustWindowLayoutEnabled = previousRustLayout;
    std::printf("KEYBOARD_PREVIEW_RESIZE_BOUNDS=%s\n", ok ? "PASS" : "FAIL");
    return ok;
}
#endif

// Returns true when the key's displayed analog value changed since it was last drawn.
static bool DrawCanvasButton(ID2D1RenderTarget* rt, const CanvasKey& cached, DWORD now)
{
    const uint16_t hid = cached.hid;
    const uint16_t milli = halljoy::keycode::IsSupported(hid) ? BackendUI_GetAnalogMilli(hid) : 0;
    bool valueChanged = false;
    if (halljoy::keycode::IsSupported(hid) && g_canvasDrawnMilli[hid] != milli)
    {
        valueChanged = g_canvasDrawnMilli[hid] != 0xFFFF;
        g_canvasDrawnMilli[hid] = milli;
    }
    bool suppressDraggedMiniIcon = false;
    if (g_kdrag.dragging && hid != 0 && hid == g_kdrag.srcHid)
    {
        bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
        suppressDraggedMiniIcon = !(ctrl && IsButtonAction(g_kdrag.action));
    }
    KeyboardRender_ClearSuppressedBinding();
    if (suppressDraggedMiniIcon)
        KeyboardRender_SetSuppressedBinding(g_kdrag.srcHid, g_kdrag.srcPadIndex, g_kdrag.action);

    KeyboardRenderKey key{};
    key.dpiWindow = cached.button;
    key.dpi = cached.dpi;
    key.rc = cached.rc;
    key.notch = cached.notch;
    if (cached.modelIndex >= 0)
    {
        const auto& region = g_keyHits[static_cast<size_t>(cached.modelIndex)];
        key.rc = region.bounds;
        key.notch = {region.notch_x, region.notch_y};
        key.dpi = g_hitTransform.dpi;
    }
    key.hid = hid;
    key.actualHid = hid;
    key.label = cached.label;
    // Selection highlight only in Configuration tab
    key.selected = g_activeSubTab == 1 && hid != 0 && hid == g_selectedHid;
    key.disabled = !cached.enabled;
    key.dropHover = hid != 0 && hid == g_dragHoverHid;
    key.v01 = hid != 0 ? static_cast<float>(milli) / 1000.0f : 0.0f; // same value as KeyboardRender_ReadAnalog01
    KeyboardRender_DrawKeyD2D(rt, key, now);
    if (suppressDraggedMiniIcon) KeyboardRender_ClearSuppressedBinding();
    return valueChanged;
}

// Whole keyboard view in page coordinates: background, mouse panel, keys.
static bool PaintKeyboardCanvas(HWND canvas, ID2D1RenderTarget* rt, void*)
{
    const DWORD now = KeyboardRender_AnimationTick();
    HWND page = GetParent(canvas);
    RECT bounds{};
    GetWindowRect(canvas, &bounds);
    MapWindowPoints(nullptr, page, reinterpret_cast<POINT*>(&bounds), 2);
    rt->SetTransform(D2D1::Matrix3x2F::Translation((float)-bounds.left, (float)-bounds.top));
    const COLORREF bg = UiTheme::Color_PanelBg();
    rt->Clear(D2D1::ColorF(GetRValue(bg) / 255.0f, GetGValue(bg) / 255.0f, GetBValue(bg) / 255.0f));

    if (g_mouseSlotsVisible && !g_mouseButtons.empty())
    {
        RECT mr{};
        ComputeMousePanelRect(page, mr);
        ID2D1SolidColorBrush* brush = nullptr;
        const COLORREF border = UiTheme::Color_Border();
        if (SUCCEEDED(rt->CreateSolidColorBrush(D2D1::ColorF(GetRValue(border) / 255.0f,
                GetGValue(border) / 255.0f, GetBValue(border) / 255.0f), &brush))) {
            const float radius = S(page, 26) * 0.5f;
            rt->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(mr.left + 0.5f, mr.top + 0.5f,
                mr.right - 0.5f, mr.bottom - 0.5f), radius, radius), brush, 1.0f);
            brush->Release();
        }
        RECT tr = mr;
        tr.top += S(page, 6);
        tr.bottom = tr.top + S(page, 18);
        KeyboardRender_DrawTextD2D(rt, UiText(L"Mouse Bindings"), tr, UiTheme::Color_TextMuted(), (float)S(page, 12));
    }

    {
        halljoy::perf::Scope keysScope("canvas.keys");
        RefreshCanvasKeys(page);
        bool valuesChanged = false;
        for (const auto& key : g_canvasKeys) valuesChanged |= DrawCanvasButton(rt, key, now);
        if (valuesChanged) g_canvasLastValueChange = now;
    }
    rt->SetTransform(D2D1::Matrix3x2F::Identity());
    // Keep drawing at display rate while values move (and shortly after, so a
    // pause between two mouse moves does not drop back to timer pacing).
    const bool liveValues = g_canvasLastValueChange != 0 &&
        now - g_canvasLastValueChange < kCanvasLiveHoldMs;
    return KeyboardRender_AnyAnimationActive(now) || liveValues;
}

static LRESULT CALLBACK PageMainProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
{
    if (halljoy::perf::Enabled() && msg == KeyboardPageMain_PerfCurveSweepMessage())
    {
        if (g_hSubTab) TabCtrl_SetCurSel(g_hSubTab, 1);
        ShowSubPage(1);
        KeySettingsPanel_PerfCurveBegin();
        g_perfSweepStart = GetTickCount64();
        g_perfSweepDurationMs = wParam ? static_cast<DWORD>(wParam) : 5000u;
        halljoy::perf::Mark("perf.curve_sweep.begin");
        SetTimer(hWnd, PERF_CURVE_SWEEP_TIMER_ID, 8, nullptr);
        return 0;
    }
    if (msg == TabDark::MsgSelChanged())
    {
        HWND hTab = (HWND)wParam;
        if (hTab && hTab == g_hSubTab)
        {
            int idx = TabCtrl_GetCurSel(g_hSubTab);
            if (idx < 0) idx = 0;
            ShowSubPage(idx, true);

            if (g_activeSubTab == 2 && g_hPageTester)
                InvalidateRect(g_hPageTester, nullptr, FALSE);
        }
        return 0;
    }

    if (msg == UiLanguageChangedMessage()) {
        const wchar_t* captions[] = {L"Remap", L"Configuration", L"Gamepad Tester", L"Global settings",
            L"Input Overlay", kProfilesPageEnabled ? L"Profiles" : L"Mouse settings", L"Mouse settings"};
        UiApplyTabLocaleFont(g_hSubTab, g_nativeSubTabFont, WinUtil_GetDpiForWindowCompat(g_hSubTab));
        for (int i = 0; g_hSubTab && i < TabCtrl_GetItemCount(g_hSubTab) &&
             i < 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled); ++i) {
            TCITEMW item{}; item.mask = TCIF_TEXT;
            item.pszText = const_cast<wchar_t*>(UiText(captions[i]));
            TabCtrl_SetItem(g_hSubTab, i, &item);
        }
#ifndef HALLJOY_DISABLE_MIDI
        if (g_hSubTab && g_hPageMidi) {
            TCITEMW item{};
            item.mask = TCIF_TEXT;
            item.pszText = const_cast<LPWSTR>(UiText(L"MIDI settings"));
            TabCtrl_SetItem(g_hSubTab, 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled), &item);
        }
#endif
        halljoy::tab_transition::InvalidateCache();
        if (g_hSupportBanner) InvalidateRect(g_hSupportBanner, nullptr, FALSE);
        ResizeSubUi(hWnd);
        RequestKeyboardCanvasFrame();
        return 0;
    }
    switch (msg)
    {
    case WM_ERASEBKGND: return 1;

    case WM_PAINT:
    {
        PAINTSTRUCT ps;
        HDC hdc = BeginPaint(hWnd, &ps);
        RECT rc{};
        GetClientRect(hWnd, &rc);
        FillRect(hdc, &rc, UiTheme::Brush_PanelBg());
        // The Rust-paced canvas owns its paint and content invalidation.
        // Repainting the parent background does not change canvas pixels.
        if (!halljoy::keyboard_canvas::UsesRustPacing(g_keyboardCanvas))
            RequestKeyboardCanvasFrame();
        if (!g_keyboardCanvas && g_mouseSlotsVisible && !g_mouseButtons.empty())
        {
            RECT mr{};
            ComputeMousePanelRect(hWnd, mr);

            HGDIOBJ oldPen = SelectObject(hdc, GetStockObject(DC_PEN));
            HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            SetDCPenColor(hdc, UiTheme::Color_Border());
            RoundRect(hdc, mr.left, mr.top, mr.right, mr.bottom, S(hWnd, 26), S(hWnd, 26));
            SelectObject(hdc, oldBrush);
            SelectObject(hdc, oldPen);

            RECT tr = mr;
            tr.top += S(hWnd, 6);
            tr.bottom = tr.top + S(hWnd, 18);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, UiTheme::Color_TextMuted());
            DrawTextW(hdc, UiText(L"Mouse Bindings"), -1, &tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        EndPaint(hWnd, &ps);
        return 0;
    }

    case WM_CREATE:
    {
        HINSTANCE hInst = (HINSTANCE)GetWindowLongPtrW(hWnd, GWLP_HINSTANCE);

        Profile_LoadIni(AppPaths_ActiveBindingsIni().c_str());

        halljoy::perf::Mark("ui.page.canvas.begin");
        // Perf A/B only: --halljoy-perf-no-canvas keeps the owner-draw path.
        const bool perfNoCanvas = halljoy::perf::Enabled() && wcsstr(GetCommandLineW(), L"--halljoy-perf-no-canvas");
        g_keyboardCanvas = perfNoCanvas ? nullptr : halljoy::keyboard_canvas::Create(
            hWnd, PaintKeyboardCanvas, nullptr, KeyboardUI_OnGamepadTesterFrame, g_rustWindowLayoutEnabled);
        halljoy::perf::Mark("ui.page.keys.begin");
        g_canvasOrderDirty = true;
        DebugLog_Write(L"[ui.keyboard] canvas=%ls", g_keyboardCanvas ? L"direct2d" : L"owner-draw fallback");
        RebuildKeyboardButtons(hWnd);

        static bool supportBannerRegistered = false;
        if (!supportBannerRegistered)
        {
            WNDCLASSW wc{};
            wc.lpfnWndProc = SupportBannerProc;
            wc.hInstance = hInst;
            wc.lpszClassName = L"HallJoyKeyboardSupportBanner";
            wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
            wc.hbrBackground = nullptr;
            RegisterClassW(&wc);
            supportBannerRegistered = true;
        }
        g_hSupportBanner = CreateWindowW(L"HallJoyKeyboardSupportBanner", L"",
            WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 100, 100, hWnd, nullptr, hInst, nullptr);

        halljoy::perf::Mark("ui.page.subtabs.begin");
        g_hSubTab = CreateWindowW(WC_TABCONTROLW, L"",
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | TabDark::LayoutStyle,
            0, 0, 100, 100,
            hWnd, (HMENU)9001, hInst, nullptr);

        UiTheme::ApplyToControl(g_hSubTab);
        TabDark::Apply(g_hSubTab, kProfilesPageEnabled);
        g_nativeSubTabFont = reinterpret_cast<HFONT>(SendMessageW(g_hSubTab, WM_GETFONT, 0, 0));
        UiApplyTabLocaleFont(g_hSubTab, g_nativeSubTabFont, WinUtil_GetDpiForWindowCompat(g_hSubTab));

        TCITEMW tie{};
        tie.mask = TCIF_TEXT;

        tie.pszText = const_cast<LPWSTR>(UiText(L"Remap"));
        TabCtrl_InsertItem(g_hSubTab, 0, &tie);

        tie.pszText = const_cast<LPWSTR>(UiText(L"Configuration"));
        TabCtrl_InsertItem(g_hSubTab, 1, &tie);

        tie.pszText = const_cast<LPWSTR>(UiText(L"Gamepad Tester"));
        TabCtrl_InsertItem(g_hSubTab, 2, &tie);

        tie.pszText = const_cast<LPWSTR>(UiText(L"Global settings"));
        TabCtrl_InsertItem(g_hSubTab, 3, &tie);

        tie.pszText = const_cast<LPWSTR>(UiText(L"Input Overlay"));
        TabCtrl_InsertItem(g_hSubTab, 4, &tie);

        if (kProfilesPageEnabled)
        {
            tie.pszText = const_cast<LPWSTR>(UiText(L"Profiles"));
            TabCtrl_InsertItem(g_hSubTab, 5, &tie);
            ProfilesPage_Create(g_hSubTab, hInst);
            g_hProfileSelector = ProfileSelector_Create(hWnd, hInst);
            // Profile changes made by the service (automatic, shortcut, user)
            // refresh the other pages; rebuilding waits while HallJoy is hidden.
            halljoy::profiles::service::onChanged = [hWnd](bool runtime) {
                if (runtime) { g_profileVisualPending = true; halljoy::tab_transition::InvalidateCache(); }
                ProfilesUi_Refresh();
                PostMessageW(hWnd, WM_APP_PROFILES_RESUME_VISUAL, 0, 0);
            };
            halljoy::profiles::service::Start(GetAncestor(hWnd, GA_ROOT));
        }

        if (kMouseSettingsPageEnabled)
        {
            tie.pszText = const_cast<LPWSTR>(UiText(L"Mouse settings"));
            TabCtrl_InsertItem(g_hSubTab, kProfilesPageEnabled ? 6 : 5, &tie);
        }

        halljoy::perf::Mark("ui.page.remap.begin");
        g_hPageRemap = RemapPanel_Create(g_hSubTab, hInst, hWnd);

        static bool cfgReg = false;
        if (!cfgReg)
        {
            WNDCLASSW wc{};
            wc.lpfnWndProc = KeyboardSubpages_ConfigPageProc;
            wc.hInstance = hInst;
            wc.lpszClassName = L"KeyboardSubConfigPage";
            wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
            wc.hbrBackground = nullptr;
            RegisterClassW(&wc);
            cfgReg = true;
        }
        halljoy::perf::Mark("ui.page.config.begin");
        g_hPageConfig = CreateWindowW(L"KeyboardSubConfigPage", L"",
            WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, g_hSubTab, nullptr, hInst, nullptr);

        static bool tstReg = false;
        if (!tstReg)
        {
            WNDCLASSW wc{};
            wc.lpfnWndProc = KeyboardSubpages_TesterPageProc;
            wc.hInstance = hInst;
            wc.lpszClassName = L"KeyboardSubTesterPage";
            wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
            wc.hbrBackground = nullptr;
            RegisterClassW(&wc);
            tstReg = true;
        }
        halljoy::perf::Mark("ui.page.tester.begin");
        g_hPageTester = CreateWindowW(L"KeyboardSubTesterPage", L"",
            WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, g_hSubTab, nullptr, hInst, nullptr);

        static bool glbReg = false;
        if (!glbReg)
        {
            WNDCLASSW wc{};
            wc.lpfnWndProc = KeyboardSubpages_GlobalSettingsPageProc;
            wc.hInstance = hInst;
            wc.lpszClassName = L"KeyboardSubGlobalSettingsPage";
            wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
            wc.hbrBackground = nullptr;
            RegisterClassW(&wc);
            glbReg = true;
        }
        halljoy::perf::Mark("ui.page.global.begin");
        g_hPageGlobal = CreateWindowW(L"KeyboardSubGlobalSettingsPage", L"",
            WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, g_hSubTab, nullptr, hInst, nullptr);

        static bool overlayReg = false;
        if (!overlayReg)
        {
            WNDCLASSW wc{};
            wc.lpfnWndProc = KeyboardSubpages_InputOverlayPageProc;
            wc.hInstance = hInst;
            wc.lpszClassName = L"KeyboardSubInputOverlayPage";
            wc.style = CS_DBLCLKS;
            wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
            wc.hbrBackground = nullptr;
            RegisterClassW(&wc);
            overlayReg = true;
        }
        halljoy::perf::Mark("ui.page.overlay.begin");
        g_hPageInputOverlay = CreateWindowW(L"KeyboardSubInputOverlayPage", L"",
            WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, g_hSubTab, nullptr, hInst, nullptr);

        if (kMouseSettingsPageEnabled)
        {
            static bool mouseReg = false;
            if (!mouseReg)
            {
                WNDCLASSW wc{};
                wc.lpfnWndProc = KeyboardSubpages_MouseSettingsPageProc;
                wc.hInstance = hInst;
                wc.lpszClassName = L"KeyboardSubMouseSettingsPage";
                wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
                wc.hbrBackground = nullptr;
                RegisterClassW(&wc);
                mouseReg = true;
            }
            g_hPageMouse = CreateWindowW(L"KeyboardSubMouseSettingsPage", L"",
                WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, g_hSubTab, nullptr, hInst, nullptr);
        }

        halljoy::perf::Mark("ui.page.layout.begin");
        ResizeSubUi(hWnd);
        TabCtrl_SetCurSel(g_hSubTab, 0);
        ShowSubPage(0);
        {
            halljoy::tab_transition::Host host{};
            host.parent = hWnd;
            host.tab = g_hSubTab;
            host.count = TabCtrl_GetItemCount(g_hSubTab);
            host.page = SubPageWindow;
            host.prepare = PrepareSubPageLayout;
            host.commit = ApplySubPageVisibility;
            halljoy::tab_transition::Initialize(host);
            // The highlight shows the page that is actually displayed (or the
            // camera), never the tab control's own selection: the control
            // selects and may repaint before HallJoy hears of the click,
            // which would flash the new tab for one frame.
            TabDark::IndicatorSource = []() -> float {
                const float camera = halljoy::tab_transition::IndicatorPosition();
                return camera >= 0.f ? camera : (float)g_shownSubTab;
            };
        }
#ifndef HALLJOY_DISABLE_MIDI
        SyncMidiSettingsTab(hWnd);
#endif
        halljoy::perf::Mark("ui.page.layout.end");

        for (uint16_t hid2 : g_hids)
            InvalidateRect(g_btnByHid[hid2], nullptr, FALSE);
        return 0;
    }

    case WM_ENTERSIZEMOVE:
        g_previewSizing = KeyboardPageMain_HasSharedPreview();
        return 0;

    case WM_THEMECHANGED:
    case WM_SYSCOLORCHANGE:
        RequestKeyboardCanvasFrame();
        break;

    case WM_EXITSIZEMOVE:
        if (std::exchange(g_previewSizing, false) && g_previewKeyWindowsHidden)
            LayoutKeyboardButtons(hWnd);
        return 0;

    case WM_SIZE:
    {
        bool mouseChanged = SyncMouseButtonsVisibility(hWnd);
        LayoutKeyboardButtons(hWnd);
        if (!g_mouseButtons.empty())
            LayoutMouseButtons(hWnd);
        if (mouseChanged)
            RefreshTrackedHids();
        ResizeSubUi(hWnd);
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;
    }

    case WM_APP_SYNC_MOUSE_SLOTS:
    {
        if (SyncMouseButtonsVisibility(hWnd))
        {
            LayoutKeyboardButtons(hWnd);
            if (!g_mouseButtons.empty())
                LayoutMouseButtons(hWnd);
            ResizeSubUi(hWnd);
            InvalidateRect(hWnd, nullptr, FALSE);
        }
        return 0;
    }

    case WM_APP + 362:
        SyncPausePreview(hWnd, true);
        return 0;

#ifndef HALLJOY_DISABLE_MIDI
    case WM_APP_MIDI_SETTINGS_CHANGED:
        SyncMidiSettingsTab(hWnd);
        return 0;

    case WM_APP_OPEN_MIDI_SETTINGS:
        SyncMidiSettingsTab(hWnd);
        if (g_hPageMidi) {
            const int index = 5 + int(kProfilesPageEnabled) + int(kMouseSettingsPageEnabled);
            TabCtrl_SetCurSel(g_hSubTab, index); ShowSubPage(index, true);
        }
        return 0;

#endif
    case WM_APP_REVEAL_BLOCK_KEYS:
        if (g_hSubTab && g_hPageConfig) {
            // Prepare the destination before it calculates the scroll target.
            PrepareSubPageLayout(g_hPageConfig);
            SendMessageW(g_hPageConfig, WM_APP_REVEAL_BLOCK_KEYS, 0, 0);
            TabCtrl_SetCurSel(g_hSubTab, 1);
            ShowSubPage(1, true);
        }
        return 0;

    case WM_APP_ANALOG_SOURCE_STATUS_CHANGED:
        if (g_hSupportBanner) InvalidateRect(g_hSupportBanner, nullptr, FALSE);
        ResizeSubUi(hWnd);
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;

    case WM_NOTIFY:
        if (g_hSubTab && ((LPNMHDR)lParam)->hwndFrom == g_hSubTab && ((LPNMHDR)lParam)->code == TCN_SELCHANGE)
        {
            int idx = TabCtrl_GetCurSel(g_hSubTab);
            if (idx < 0) idx = 0;
            ShowSubPage(idx, true);
            if (g_activeSubTab == 2 && g_hPageTester)
                InvalidateRect(g_hPageTester, nullptr, FALSE);
            return 0;
        }
        return 0;

    case WM_TIMER:
        if (wParam == PERF_CURVE_SWEEP_TIMER_ID)
        {
            const ULONGLONG elapsed = GetTickCount64() - g_perfSweepStart;
            if (elapsed >= g_perfSweepDurationMs)
            {
                KillTimer(hWnd, PERF_CURVE_SWEEP_TIMER_ID);
                KeySettingsPanel_PerfCurveEnd();
                halljoy::perf::Mark("perf.curve_sweep.end");
            }
            else
            {
                const float phase = static_cast<float>(elapsed % 1200) / 1200.0f;
                KeySettingsPanel_PerfCurveStep(0.5f + 0.45f * std::sin(phase * 6.2831853f));
            }
            RECT graph{};
            if (g_hPageConfig && KeySettingsPanel_GetGraphRect(g_hPageConfig, &graph))
                InvalidateRect(g_hPageConfig, &graph, FALSE);
            return 0;
        }
        if (!HallJoyUiVisible(hWnd)) return 0;
        if (wParam == KEYDRAG_TIMER_ID)
        {
            KeyDrag_Tick();
            return 0;
        }
        if (wParam == KEYDELETE_TIMER_ID)
        {
            KeyDel_Tick();
            return 0;
        }
        if (wParam == KEYSWAP_TIMER_ID)
        {
            SwapFly_Tick();
            return 0;
        }
        return 0;

    case WM_LBUTTONUP:
        if (g_kdrag.dragging)
        {
            uint16_t src = g_kdrag.srcHid;
            uint16_t dst = g_kdrag.hoverHid;
            int srcPadIndex = std::clamp(g_kdrag.srcPadIndex, 0, 3);
            BindAction srcAct = g_kdrag.action;

            const bool copy = (wParam & MK_CONTROL) != 0;
            const bool appendDrop = (wParam & MK_SHIFT) != 0;
            const bool stick = BindingAction_IsStickDirection(srcAct);
            const bool sourceCompound = BindingActions_IsCompoundForPad(srcPadIndex, srcAct, src);

            BindAction dstAct{};
            bool dstHasAction = false;
#ifndef HALLJOY_DISABLE_MIDI
            if (BindingAction_IsMidi(srcAct)) {
                const unsigned encoded = halljoy::midi::Binding(dst);
                dstHasAction = encoded != 0;
                if (encoded) dstAct = BindingAction_Midi(encoded - 1);
            } else
#endif
                dstHasAction = (dst != 0) && BindingActions_TryGetByHidForPad(srcPadIndex, dst, dstAct);

            // Drop to empty:
            if (dst == 0)
            {
                if (!copy)
                {
                    // Unbind immediately
                    BindingActions_RemoveFromPad(srcPadIndex, srcAct, src);
                    KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                    InvalidateKeyByHid(src);

                    // Visual: shrink dragged ghost to zero (instead of instant hide)
                    KeyDrag_BeginShrinkOut();
                    return 0;
                }

                // copy-mode: behave as before (instant stop)
                KeyDrag_Stop();
                InvalidateKeyByHid(src);
                return 0;
            }

            // Normal drop to a key: stop drag right away.
            KeyDrag_Stop();

            if (dst == src)
            {
                InvalidateKeyByHid(src);
                return 0;
            }

            if (dst != 0)
            {
                if (appendDrop)
                {
                    if (!copy && stick)
                        BindingActions_MoveStickForPad(srcPadIndex, srcAct, src, dst);
                    else
                    {
                        if (!copy)
                            BindingActions_RemoveFromPad(srcPadIndex, srcAct, src);
                        BindingActions_AppendForPad(srcPadIndex, srcAct, dst, sourceCompound);
                    }
                    KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                    InvalidateKeyByHid(src);
                    InvalidateKeyByHid(dst);
                    return 0;
                }

                if (!copy && dstHasAction && dstAct != srcAct)
                {
                    const bool destinationCompound = BindingActions_IsCompoundForPad(srcPadIndex, dstAct, dst);
                    BindingActions_RemoveFromPad(srcPadIndex, dstAct, dst);

                    if (stick)
                        BindingActions_MoveStickForPad(srcPadIndex, srcAct, src, dst);
                    else
                    {
                        BindingActions_RemoveFromPad(srcPadIndex, srcAct, src);
                        BindingActions_AppendForPad(srcPadIndex, srcAct, dst);
                    }
                    InvalidateKeyByHid(dst);

                    if (!SwapFly_Start(hWnd, src, dst, dstAct, srcPadIndex, destinationCompound))
                    {
                        BindingActions_AppendForPad(srcPadIndex, dstAct, src, destinationCompound);
                        KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                        InvalidateKeyByHid(src);
                        InvalidateKeyByHid(dst);
                    }
                    else
                    {
                        InvalidateKeyByHid(src);
                    }
                    return 0;
                }

                if (!copy && dstHasAction && dstAct == srcAct && IsButtonAction(srcAct))
                {
                    GameButton gb{};
                    if (ActionToGameButton(srcAct, gb))
                    {
                        Bindings_RemoveButtonHidForPad(srcPadIndex, gb, src);
                        KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                        InvalidateKeyByHid(src);
                        InvalidateKeyByHid(dst);
                        return 0;
                    }
                }

                if (IsButtonAction(srcAct))
                {
                    GameButton gb{};
                    if (ActionToGameButton(srcAct, gb))
                    {
                        if (!copy)
                            Bindings_RemoveButtonHidForPad(srcPadIndex, gb, src);

                        if (copy)
                            BindingActions_AppendForPad(srcPadIndex, srcAct, dst);
                        else
                            BindingActions_ApplyForPad(srcPadIndex, srcAct, dst);
                        KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                    }
                }
                else if (srcAct == BindAction::Trigger_LT || srcAct == BindAction::Trigger_RT)
                {
                    if (!copy)
                    {
                        BindingActions_RemoveFromPad(srcPadIndex, srcAct, src);
                        Bindings_ClearHidForPad(srcPadIndex, dst);
                    }
                    BindingActions_AppendForPad(srcPadIndex, srcAct, dst);
                    KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                }
                else if (stick)
                {
                    if (copy)
                        BindingActions_AppendForPad(srcPadIndex, srcAct, dst, sourceCompound);
                    else
                        BindingActions_MoveStickForPad(srcPadIndex, srcAct, src, dst);
                    KeyboardUI_SaveBindingsAfterUserChange(hWnd);
                }

                InvalidateKeyByHid(src);
                InvalidateKeyByHid(dst);
                return 0;
            }

            // unreachable because dst==0 handled above
            return 0;
        }
        return 0;

    case WM_CAPTURECHANGED:
        // IMPORTANT: do not stop if we are shrinking (we release capture intentionally)
        if (g_kdrag.dragging)
            KeyDrag_Stop();
        return 0;

    case WM_KEYDOWN:
        if (wParam == VK_ESCAPE)
        {
            // cancel any drag or shrink
            KeyDrag_Stop();
            if (g_swapfly.running)
                SwapFly_Stop(true);
            if (g_kdel.running)
                KeyDel_Stop();
            return 0;
        }
        return 0;

    case WM_LBUTTONDOWN:
    {
        // Selection clear works only in Configuration tab
        if (g_activeSubTab == 1 && g_selectedHid && !g_kdrag.dragging && !g_kdrag.shrinking)
        {
            POINT pt{ (short)LOWORD(lParam), (short)HIWORD(lParam) };
            if (IsKeyboardBackgroundClick(hWnd,pt)) SetSelectedHid(0);
        }
        return 0;
    }

    case WM_COMMAND:
        if (HIWORD(wParam) == BN_CLICKED)
        {
            HWND btn = (HWND)lParam;
            if (btn && GetParent(btn) == hWnd)
            {
                // Selection works only in Configuration tab
                if (g_activeSubTab == 1)
                {
                    uint16_t hid = (uint16_t)GetWindowLongPtrW(btn, GWLP_USERDATA);
                    if (!MouseBind_IsPseudoHid(hid))
                        SetSelectedHid(hid);
                }
                return 0;
            }
        }
        return 0;

    case WM_APP_PROFILES_RESUME_VISUAL:
        if (g_profileVisualPending) {
            const HWND root = GetAncestor(hWnd, GA_ROOT);
            if (IsWindowVisible(root) && !IsIconic(root)) {
                g_profileVisualPending = false;
                if (g_hPageConfig) PostMessageW(g_hPageConfig, WM_APP + 121, 0, 0);
                if (g_hPageGlobal) PostMessageW(g_hPageGlobal, WM_APP + 122, 0, 0);
                PostMessageW(hWnd, WM_APP_KEYBOARD_LAYOUT_CHANGED, 0, 0);
                ProfilesUi_Refresh();
            }
        }
        return 0;

    case WM_APP_PROFILES_OPEN_TAB:
        if (g_hSubTab && kProfilesPageEnabled) {
            TabCtrl_SetCurSel(g_hSubTab, 5);
            ShowSubPage(5, true);
        }
        return 0;

    case WM_APP_KEYBOARD_LAYOUT_CHANGED:
        halljoy::tab_transition::InvalidateCache();
        if (g_hPageGlobal) PostMessageW(g_hPageGlobal, WM_APP_KEYBOARD_LAYOUT_CHANGED, 0, 0);
        if (wParam==KeyboardLayoutChange_StatusOnly) return 0;
        // Rebuild visible keyboard immediately when layout preset changes from subpages.
        KeyDrag_Stop();
        if (g_kdel.running) KeyDel_Stop();
        if (g_swapfly.running) SwapFly_Stop(true);
        KeyboardUI_SetDragHoverHid(0);

        RebuildKeyboardButtons(hWnd);
        ResizeSubUi(hWnd);
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;

    case WM_DRAWITEM:
    {
        const DRAWITEMSTRUCT* dis = (const DRAWITEMSTRUCT*)lParam;
        if (dis && dis->CtlType == ODT_BUTTON)
        {
            if (GetParent(dis->hwndItem) == hWnd)
            {
                uint16_t hid = (uint16_t)GetWindowLongPtrW(dis->hwndItem, GWLP_USERDATA);
                uint16_t renderHid = hid;

                bool suppressDraggedMiniIcon = false;
                if (g_kdrag.dragging && hid != 0 && hid == g_kdrag.srcHid)
                {
                    bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
                    bool copyMode = ctrl && IsButtonAction(g_kdrag.action);
                    suppressDraggedMiniIcon = !copyMode;
                }

                KeyboardRender_ClearSuppressedBinding();
                if (suppressDraggedMiniIcon)
                {
                    KeyboardRender_SetSuppressedBinding(
                        g_kdrag.srcHid,
                        g_kdrag.srcPadIndex,
                        g_kdrag.action);
                }

                // Selection highlight only in Configuration tab
                bool sel = (g_activeSubTab == 1 && hid != 0 && hid == g_selectedHid);
                KeyboardRender_DrawKey(dis, renderHid, sel, -1.0f);
                KeyboardRender_ClearSuppressedBinding();

                if (hid != 0 && hid == g_dragHoverHid)
                    DrawDropHoverOutline(dis);

                return TRUE;
            }
        }
        return FALSE;
    }

    case WM_DESTROY:
        g_previewSizing = false;
        g_haveSubPageBounds = false;
        TabDark::IndicatorSource = nullptr;
        g_nativeSubTabFont = nullptr;
        halljoy::tab_transition::Shutdown();
        halljoy::profiles::service::onChanged = nullptr;
        halljoy::profiles::service::Stop();
        g_hProfileSelector = nullptr;
#ifndef HALLJOY_DISABLE_MIDI
        g_hPageMidi = nullptr;
#endif
        g_keyboardCanvas = nullptr; // destroyed with the page as its child
        g_hSupportBanner = nullptr;
        g_hPausePreview = nullptr; // The child destroys its timer/fonts with the parent.
        KeyDrag_Stop();
        DestroyMouseButtons();
        DestroyKeyboardButtons();
        if (g_kdrag.hGhost)
        {
            DestroyWindow(g_kdrag.hGhost);
            g_kdrag.hGhost = nullptr;
        }
        KeyDrag_FreeSurface();

        if (g_kdel.running)
            KeyDel_Stop();
        if (g_kdel.hGhost)
        {
            DestroyWindow(g_kdel.hGhost);
            g_kdel.hGhost = nullptr;
        }
        KeyDel_FreeSurface();

        if (g_swapfly.running)
            SwapFly_Stop(true);

        if (g_swapfly.hGhost)
        {
            DestroyWindow(g_swapfly.hGhost);
            g_swapfly.hGhost = nullptr;
        }
        SwapFly_FreeSurface();

        return 0;
    }

    return DefWindowProcW(hWnd, msg, wParam, lParam);
}

extern "C" HWND KeyboardPageMain_CreatePage(HWND hParent, HINSTANCE hInst)
{
    static bool registered = false;
    if (!registered)
    {
        WNDCLASSW wc{};
        wc.lpfnWndProc = PageMainProc;
        wc.hInstance = hInst;
        wc.lpszClassName = L"PageMainClass";
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = nullptr;
        RegisterClassW(&wc);
        registered = true;
    }

    return CreateWindowExW(0, L"PageMainClass", L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
        0, 0, 100, 100, hParent, nullptr, hInst, nullptr);
}



#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeyboardUI_TestPreviewDeselection() {
    const auto selected=g_selectedHid;extern uint16_t g_kspSelectedHid;
    const auto panelSelected=g_kspSelectedHid;const int tab=g_activeSubTab;
    const auto canvas=g_keyboardCanvas;const auto keys=g_keyButtons,mouse=g_mouseButtons;
    const auto button=g_btnByHid[4];const bool dragging=g_kdrag.dragging,shrinking=g_kdrag.shrinking;
    const auto instance=GetModuleHandleW(nullptr);
    HWND host=CreateWindowW(L"STATIC",L"",WS_POPUP,0,0,500,300,nullptr,nullptr,instance,nullptr);
    HWND key=CreateWindowW(L"BUTTON",L"A",WS_CHILD|WS_VISIBLE,20,20,66,86,host,nullptr,instance,nullptr);
    HWND foreground=CreateWindowW(L"STATIC",L"Other control",WS_CHILD|WS_VISIBLE,0,190,150,30,host,nullptr,instance,nullptr);
    HWND surface=CreateWindowW(L"STATIC",L"Preview",WS_CHILD|WS_VISIBLE,0,0,400,180,host,nullptr,instance,nullptr);
    if(!host || !key || !foreground || !surface){if(host)DestroyWindow(host);return false;}
    KeyDef shape{};shape.w=66;shape.h=86;shape.notchW=12;shape.notchY=40;KeyShape_Set(key,shape,66,86);
    SetWindowLongPtrW(key,GWLP_USERDATA,4);
    const auto original=reinterpret_cast<WNDPROC>(SetWindowLongPtrW(host,GWLP_WNDPROC,reinterpret_cast<LONG_PTR>(PageMainProc)));
    g_keyboardCanvas=surface;g_keyButtons={key};g_mouseButtons.clear();g_btnByHid[4]=key;
    g_activeSubTab=1;g_kdrag.dragging=g_kdrag.shrinking=false;
    bool ok=true;
    auto click=[&](int x,int y){SendMessageW(host,WM_LBUTTONDOWN,MK_LBUTTON,MAKELPARAM(x,y));};
    SetSelectedHid(4);click(5,5);ok &= g_selectedHid==0 && g_kspSelectedHid==0;
    SendMessageW(host,WM_COMMAND,MAKEWPARAM(0,BN_CLICKED),reinterpret_cast<LPARAM>(key));
    ok &= g_selectedHid==4 && g_kspSelectedHid==4;
    click(50,40);ok &= g_selectedHid==4; // Canvas overlays a real key.
    click(25,90);ok &= g_selectedHid==0; // Empty ISO-style notch.
    SetSelectedHid(4);click(10,200);ok &= g_selectedHid==4;
    g_activeSubTab=0;click(5,5);ok &= g_selectedHid==4;g_activeSubTab=1;
    g_kdrag.dragging=true;click(5,5);ok &= g_selectedHid==4;g_kdrag.dragging=false;
    ShowWindow(surface,SW_HIDE);g_keyboardCanvas=nullptr;click(5,5);ok &= g_selectedHid==0;
    g_keyboardCanvas=canvas;g_keyButtons=keys;g_mouseButtons=mouse;g_btnByHid[4]=button;
    g_activeSubTab=tab;g_kdrag.dragging=dragging;g_kdrag.shrinking=shrinking;
    SetSelectedHid(selected);KeySettingsPanel_SetSelectedHid(panelSelected);
    SetWindowLongPtrW(host,GWLP_WNDPROC,reinterpret_cast<LONG_PTR>(original));DestroyWindow(host);
    return ok;
}
#endif
