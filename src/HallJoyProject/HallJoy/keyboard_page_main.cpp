#include "display_pacer.h"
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

#include <bit>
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
#include "../../HallJoyRust/include/halljoy_curve_graph.h"
#include "../../HallJoyRust/include/halljoy_support_banner_layout.h"
#include "profiles_page.h"
#include "game_profile_service.h"
#include "tab_transition.h"
#include "app.h"
#include <thread>
#include "debug_log.h"

#include "binding_actions.h"
#include "profile_runtime_gate.h"
#include "../../HallJoyRust/include/halljoy_remap_drop.h"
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
    const wchar_t* labels[] = {L"Remap", L"Keyboard", L"Mouse", L"MIDI", L"Gamepad Tester", L"Global settings",
        L"Input Overlay", L"Profiles"};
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
    if(halljoy::keyboard_support::GetStatusSnapshot().frozenModels & halljoy::keyboard_support::KeychronStock)
        return UiCompose(L"{0}: low-quality firmware analog", {L"Keychron"});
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
    case FirePhoenixBkX68: return UiCompose(L"{0}: hardware testing incomplete", {L"Fire Phoenix BK-X68"});
    case EpomakerHe80: return UiCompose(L"{0}: hardware testing incomplete", {L"EPOMAKER HE80"});
    case CritHit: return UiCompose(L"{0}: hardware testing incomplete", {L"CritHit C-LAVA 81 PRO"});
    case DarkProjectGamma: return UiCompose(L"{0}: hardware testing incomplete", {L"Dark Project ALU87B Gamma"});
    case EpomakerMagcore87: return UiCompose(L"{0}: hardware testing incomplete", {L"EPOMAKER Magcore 87"});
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
    if(models & halljoy::keyboard_support::KeychronStock)
        return UiText(L"Stock firmware reports one key at a time. Analog updates can slow down when several keys are held. Close Keychron Launcher while using HallJoy.");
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
#if defined(HALLJOY_RUST_MAPPING)
static constexpr bool kMouseSettingsPageEnabled = true;
#else
static constexpr bool kMouseSettingsPageEnabled = false;
#endif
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
static RECT g_previewKeyExtent{};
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
    return Settings_GetMouseBindingsPreview();
}

static void ComputeMousePanelRect(HWND hWnd, RECT& outRc);
static void LayoutKeyboardButtons(HWND hWnd);

#if defined(HALLJOY_RUST_MAPPING)
static HallJoyKeyboardPreviewSurface g_previewSurface{};
static HallJoyPreviewGlowState g_previewGlow{};
static void RetargetPreviewGlow();
static halljoy::display_pacer::FrameTimer g_mousePreviewFrames;
static struct MousePreviewViewport {
    int anchorBottom = -1;
    int shownBottom = -1;
    POINT tabs{};
    POINT banner{};
    POINT profile{};
} g_mousePreviewViewport;
static constexpr UINT_PTR kMousePreviewTimer = 9104;
// Shared with mouse_preview::Visibility. Only the displayed position is
// used by layout, drawing, hit testing and the Mouse settings viewport.
struct MouseVisibility {
    uint32_t last, elapsed;
    float from, progress;
    bool target;
};
static_assert(sizeof(MouseVisibility) == 20);
extern "C" bool halljoy_mouse_visibility_v1(MouseVisibility*, uint32_t, bool, bool);
static MouseVisibility g_mouseMotion{};
static bool& g_mousePreviewTarget = g_mouseMotion.target;
static float& g_mousePreviewProgress = g_mouseMotion.progress;
#endif

static bool MousePreviewUsesShell()
{
#if defined(HALLJOY_RUST_MAPPING)
    return g_rustWindowLayoutEnabled && g_keyboardCanvas;
#else
    return false;
#endif
}

// Version 3 / EC-M QR for kDiscordInviteUrl; DrawSupportQr adds four quiet modules.
static constexpr const char* kDiscordQrRows[] = {
    "11111110100001110001101111111", "10000010101011001000001000001", "10111010010110001011001011101", "10111010111100110000101011101", "10111010011000101010001011101", "10000010001001011101101000001", "11111110101010101010101111111", "00000000101010011100000000000", "10110111001001010011101001011", "01110000011011110111011110001", "10101011001001001000111010110", "01111100100110001001010000001", "10011110001100110101100001100", "11000001101100101100011000111", "10011111000101011011101110111", "01110001001000101011111010010", "10110010101100111111110011010", "00110101011000101100000101110", "10011010011001111100100110100", "00011101101011100101000110100", "01111010010111101101111111100", "00000000101110011000100011111", "11111110110100110111101011010", "10000010111011110010100011011", "10111010001010000100111110101", "10111010111111000101000111010", "10111010100100001000000100101", "10000010000011110000101011010", "11111110111010000101101000010",
};
static void ResizeSubUi(HWND hWnd, bool tabSetChanged = false, int reserveAt = -1);
#if defined(HALLJOY_RUST_MAPPING)
static void MoveMousePreviewViewport(HWND hWnd);
#endif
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
    SupportBannerKind kind, bool dismissible, bool showClose,
    const wchar_t* title, const wchar_t* bodyText, bool useRust = g_rustWindowLayoutEnabled)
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
    const auto original = SelectObject(dc, UiLocaleFont(body ? body : fallback, deviceDpi));
#if defined(HALLJOY_RUST_MAPPING)
    if (useRust) {
        const HallJoySupportBannerMetrics metrics{width, dpi, static_cast<uint32_t>(kind),
            dismissible, showClose, true,
            hasInvite ? SupportBanner_TextWidth(dc, UiText(L"Join Discord")) : 0,
            hasInvite ? SupportBanner_TextWidth(dc, UiText(L"Copy link")) : 0,
            SupportBanner_TextWidth(dc, UiText(L"Open log")),
            kind == SupportBannerKind::ModeAndLog ? SupportBanner_TextWidth(dc, UiText(L"Analog mode")) : 0,
            prompt ? SupportBanner_TextWidth(dc, SupportPrompt()) : 0};
        struct Measurement {
            HDC dc;
            HFONT heading, body;
            const wchar_t *title, *message;
        };
        Measurement input{dc, UiLocaleFont(heading ? heading : fallback, deviceDpi),
            UiLocaleFont(body ? body : fallback, deviceDpi), title, bodyText};
        const auto measure = [](void* data, bool heading, int32_t available) -> int32_t {
            const auto& input = *static_cast<const Measurement*>(data);
            SelectObject(input.dc, heading ? input.heading : input.body);
            RECT area{0, 0, std::max<int32_t>(1, available), 0};
            DrawTextW(input.dc, heading ? input.title : input.message, -1, &area,
                DT_TOP | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
            return area.bottom;
        };
        const auto rust = halljoy_support_banner_layout_v1(&metrics, measure, &input);
        SelectObject(dc, original);
        if (heading) DeleteObject(heading);
        if (body) DeleteObject(body);
        return {rust.title, rust.body, rust.join, rust.copy, rust.log, rust.qr, rust.mode, rust.close, rust.height};
    }
#endif
    const auto buttonWidth = [&](const wchar_t* title, int minimum) {
        return std::max(scale(minimum), SupportBanner_TextWidth(dc, title) + scale(24));
    };
    const int joinW = hasInvite ? buttonWidth(UiText(L"Join Discord"), 112) : 0;
    const int copyW = hasInvite ? buttonWidth(UiText(L"Copy link"), 88) : 0;
    const int logW = buttonWidth(UiText(L"Open log"), 96);
    const int modeW = kind == SupportBannerKind::ModeAndLog
        ? std::max(scale(220), SupportBanner_TextWidth(dc, UiText(L"Analog mode")) + scale(38)) : 0;
    const int promptW = prompt ? SupportBanner_TextWidth(dc, SupportPrompt()) : 0;
    SupportBannerLayout result{};
    if (showClose)
        result.close = {width - scale(34), scale(10), width - scale(6), scale(38)};
    const int qrRight = width - closeWidth - scale(10);
    const bool showQr = hasInvite && qrRight - qrSize - 2 * pad >= std::max({joinW, copyW, logW});
    const int textRight = std::max(pad + 1, (showQr ? qrRight - qrSize : width - closeWidth) - pad);
    const auto wrappedHeight = [&](const wchar_t* text, int available) {
        RECT area{0, 0, std::max(1, available), 0};
        DrawTextW(dc, text, -1, &area, DT_TOP | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
        return static_cast<int>(area.bottom);
    };
    SelectObject(dc, UiLocaleFont(heading ? heading : fallback, deviceDpi));
    const int titleBottom = scale(9) + wrappedHeight(title, textRight - pad) + scale(4);
    result.title = {pad, scale(9), textRight, titleBottom};
    SelectObject(dc, UiLocaleFont(body ? body : fallback, deviceDpi));

    const bool inlineButtons = prompt && pad + promptW + 3 * gap + joinW + copyW + logW <= textRight;
    int x = inlineButtons ? pad + promptW + gap : pad;
    int y = scale(114);
    if (prompt) {
        const int bodyTop = std::max(scale(inlineButtons ? 51 : 39), titleBottom);
        result.body = {pad, bodyTop, inlineButtons ? x - gap : textRight,
            bodyTop + (inlineButtons ? buttonHeight : std::max(scale(21), wrappedHeight(bodyText, textRight - pad)))};
        y = inlineButtons ? bodyTop : std::max(scale(62), static_cast<int>(result.body.bottom) + scale(2));
    } else {
        const int bodyTop = titleBottom + scale(hasInvite ? 4 : 8);
        result.body = {pad, bodyTop, textRight,
            std::max(scale(108), bodyTop + wrappedHeight(bodyText, textRight - pad))};
        y = std::max(y, static_cast<int>(result.body.bottom) + scale(6));
    }
    SelectObject(dc, original);
    if (heading) DeleteObject(heading);
    if (body) DeleteObject(body);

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
    const auto title = FrozenSupportVisible() ? FrozenSupportTitle() : UnsupportedVisible() ? UnsupportedTitle() :
        std::wstring(UiText(L"No supported analogue keyboard detected"));
    const auto* body = FrozenSupportVisible() ? FrozenSupportBody() : UnsupportedVisible() ? UnsupportedBody() : SupportPrompt();
    HDC dc = GetDC(hwnd);
    const auto result = SupportBanner_Layout(dc, width, WinUtil_GetDpiForWindowCompat(hwnd),
        kind, dismissible, dismissible && g_supportBannerSession.Ready(GetTickCount64()), title.c_str(), body);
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
                    const auto layout = SupportBanner_Layout(dc, width, dpi, kind, dismissible, dismissible,
                        UiText(L"No supported analogue keyboard detected"), SupportPrompt(), true);
#if defined(HALLJOY_RUST_MAPPING)
                    const auto reference = SupportBanner_Layout(dc, width, dpi, kind, dismissible, dismissible,
                        UiText(L"No supported analogue keyboard detected"), SupportPrompt(), false);
                    ok &= layout.height == reference.height &&
                        EqualRect(&layout.title, &reference.title) && EqualRect(&layout.body, &reference.body) &&
                        EqualRect(&layout.join, &reference.join) && EqualRect(&layout.copy, &reference.copy) &&
                        EqualRect(&layout.log, &reference.log) && EqualRect(&layout.qr, &reference.qr) &&
                        EqualRect(&layout.mode, &reference.mode) && EqualRect(&layout.close, &reference.close);
#endif
                    ok &= layout.title.bottom <= layout.body.top;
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
            (FrozenSupportVisible() && !KnownLimitedVisible()) ? (ImplementedSupportVisible() ? RGB(255, 205, 112) : RGB(210, 218, 230)) : RGB(245, 164, 182), DT_LEFT | DT_TOP | DT_WORDBREAK);

        SelectObject(hdc, bodyFont ? bodyFont : GetStockObject(SYSTEM_FONT));
        CustomPage_DrawText(hdc, FrozenSupportVisible() ? FrozenSupportBody() : UnsupportedVisible() ? UnsupportedBody() : SupportPrompt(), layout.body, UiTheme::Color_Text(),
            DT_LEFT | DT_TOP | DT_WORDBREAK);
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
    POINT keyOrigin{};
#if defined(HALLJOY_RUST_MAPPING)
    HallJoyKeyboardPreviewSurface surface{};
#endif
};

static RECT KeyboardExtent(const KeyDef* keys, int count)
{
    RECT extent{0, 0, 1, KEYBOARD_KEY_H};
    if (count > 0) {
        extent.left = keys[0].x;
        extent.top = KeyboardLayout_KeyY(keys[0]);
    }
    for (int i = 0; i < count; ++i) {
        const auto& key = keys[i];
        const int y = KeyboardLayout_KeyY(key);
        extent.left = std::min<LONG>(extent.left, key.x);
        extent.top = std::min<LONG>(extent.top, y);
        extent.right = std::max<LONG>(extent.right, key.x + std::max(KEYBOARD_KEY_MIN_DIM, key.w));
        extent.bottom = std::max<LONG>(extent.bottom, y + std::max(KEYBOARD_KEY_MIN_DIM, key.h));
    }
    return extent;
}

static void SetPreviewLayout(std::shared_ptr<const KeyboardLayoutSnapshot> layout)
{
    g_previewKeyExtent = layout ? KeyboardExtent(layout->keys.data(), static_cast<int>(layout->keys.size())) : RECT{};
    g_previewLayout = std::move(layout);
}

static void ComputeKeyboardViewMetrics(HWND hWnd, KeyboardViewMetrics& out)
{
    const int n = g_previewLayout ? static_cast<int>(g_previewLayout->keys.size()) : KeyboardLayout_Count();
    const RECT extent = g_previewLayout ? g_previewKeyExtent : KeyboardExtent(KeyboardLayout_Data(), n);
    const int maxX = extent.right, maxBottom = extent.bottom;

#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled) {
        RECT client{};
        GetClientRect(hWnd, &client);
        const UINT dpi = WinUtil_GetDpiForWindowCompat(hWnd);
        HallJoyKeyboardPreviewSurface surface{};
        const float progress = MousePreviewUsesShell() ? g_mousePreviewProgress :
            (MouseSlotsShouldBeVisible() ? 1.0f : 0.0f);
        halljoy_keyboard_preview_surface_v1(&client, dpi, &extent, progress, &surface);
        if (n <= 0) surface.housing = {};
        const auto& plan = surface.metrics;
        out = {plan.transform.scale, plan.transform.x, plan.transform.y, plan.width, plan.height,
            POINT{extent.left, extent.top}, surface};
        return;
    }
#endif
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
#if defined(HALLJOY_RUST_MAPPING)
    if (MousePreviewUsesShell()) {
        g_previewSurface = m.surface;
        mouse = g_previewSurface.mouse.body;
    } else
#endif
    if (g_mouseSlotsVisible && !g_mouseButtons.empty())
        ComputeMousePanelRect(hWnd, mouse);
    LONG bottom = std::max<LONG>(m.offsetY + m.scaledH, mouse.bottom);
    bottom = std::min<LONG>(client.bottom, bottom + S(hWnd, 4));
    RECT bounds{0, 0, client.right, bottom};
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled) {
        RECT keys{m.surface.housing.left, m.surface.housing.top,
            m.surface.housing.right, m.surface.bottom};
        if (g_mousePreviewFrames.Running()) {
            // Reserve one drawable area (including the halo) for the motion.
            // Resizing the render target on every frame reallocates the swap chain.
            keys.right = client.right;
            keys.bottom = g_previewSurface.maximum_bottom;
        }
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
    SetPreviewLayout(nullptr);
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
        // Subclass before first show. A visible placeholder can paint at the
        // page origin before the canvas takes over and moves it without redraw.
        HWND b = CreateWindowW(L"BUTTON", kLabels[i],
            WS_CHILD | BS_OWNERDRAW,
            0, 0, 0, 0,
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
    const bool haveModel = KeyboardPageMain_UsesHitModel(hWnd);
    if (!haveModel) MarkCanvasKeysDirty();

    RECT legacySlots[std::size(kMouseSlotHids)]{};
    const RECT* slots = legacySlots;
#if defined(HALLJOY_RUST_MAPPING)
    if (MousePreviewUsesShell()) {
        slots = g_previewSurface.mouse.slots;
    } else
#endif
    {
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

        legacySlots[0] = RECT{ panel.left + gap, y0, panel.left + gap + bw, y0 + bh };                     // LMB
        legacySlots[1] = RECT{ panel.right - gap - bw, y0, panel.right - gap, y0 + bh };                   // RMB
        legacySlots[2] = RECT{ cx - bw / 2, y0 + rowStep, cx + bw / 2, y0 + rowStep + bh };                // MMB
        legacySlots[3] = RECT{ panel.left + gap, y0 + rowStep * 2, panel.left + gap + bw, y0 + rowStep * 2 + bh }; // X1
        legacySlots[4] = RECT{ panel.right - gap - bw, y0 + rowStep * 2, panel.right - gap, y0 + rowStep * 2 + bh }; // X2
        legacySlots[5] = RECT{ cx - bw / 2, y0 + rowStep * 3, cx + bw / 2, y0 + rowStep * 3 + bh };        // W+
        legacySlots[6] = RECT{ cx - bw / 2, y0 + rowStep * 4, cx + bw / 2, y0 + rowStep * 4 + bh };        // W-
    }

    HDWP hdwp = BeginDeferWindowPos((int)g_mouseButtons.size());
    for (size_t i = 0; i < g_mouseButtons.size() && i < std::size(legacySlots); ++i)
    {
        HWND b = g_mouseButtons[i];
        if (!b || !IsWindow(b)) continue;
        const RECT r = slots[i];
        const size_t index = g_keyButtons.size() + i;
        const bool visible = !IsRectEmpty(&r);
        const bool cached = haveModel && index < g_keyHits.size();
        const bool wasVisible = cached && g_keyHits[index].hid == kMouseSlotHids[i];
        const bool changeVisibility = !cached || visible != wasVisible;
        if (!changeVisibility && EqualRect(&r, &g_keyHits[index].bounds)) continue;
        // A slot may round to zero during either direction of the reveal.
        // Commit its visibility and bounds in the same window operation.
        if (changeVisibility) MarkCanvasKeysDirty();
        const UINT flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER |
            (changeVisibility ? (visible ? SWP_SHOWWINDOW : SWP_HIDEWINDOW) : 0u) |
            (MousePreviewUsesShell() ? SWP_NOREDRAW | SWP_NOCOPYBITS : 0u);
        if (hdwp)
            hdwp = DeferWindowPos(hdwp, b, nullptr, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
        if (!hdwp)
            SetWindowPos(b, nullptr, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    }
    if (hdwp) EndDeferWindowPos(hdwp);

    if (haveModel)
    {
        const size_t keyboardCount = g_keyButtons.size();
        g_keyHits.resize(keyboardCount + g_mouseButtons.size());
        for (size_t i = 0; i < g_mouseButtons.size(); ++i)
        {
            auto& hit = g_keyHits[keyboardCount + i];
            hit = {};
            hit.bounds = slots[i];
            hit.hid = IsRectEmpty(&slots[i]) ? 0u : kMouseSlotHids[i];
        }
    }
}

static bool SyncMouseButtonsVisibility(HWND hWnd)
{
    bool want = MouseSlotsShouldBeVisible();
#if defined(HALLJOY_RUST_MAPPING)
    if (MousePreviewUsesShell())
        want = g_mousePreviewTarget || g_mousePreviewProgress > 0.0f;
#endif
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
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled) return m.surface.bottom;
#endif
    return m.offsetY + m.scaledH;
}

#if defined(HALLJOY_RUST_MAPPING)
static void LayoutMousePreviewFrame(HWND hWnd)
{
    const int previousBottom = g_previewSurface.bottom;
    SyncMouseButtonsVisibility(hWnd);
    LayoutKeyboardButtons(hWnd);
    LayoutMouseButtons(hWnd);
    if (g_mousePreviewFrames.Running()) {
        MoveMousePreviewViewport(hWnd);
    } else if (g_mousePreviewViewport.anchorBottom >= 0 || previousBottom != g_previewSurface.bottom) {
        ResizeSubUi(hWnd);
    }
}

static void UpdateMousePreviewTarget(HWND hWnd)
{
    const bool want = MouseSlotsShouldBeVisible();
    if (want == g_mousePreviewTarget) return;
    const auto now = static_cast<uint32_t>(halljoy::display_pacer::AnimationMilliseconds());
    if (!halljoy_mouse_visibility_v1(&g_mouseMotion, now, want, !HallJoyUiVisible(hWnd)) ||
        (!g_mousePreviewFrames.Running() && !g_mousePreviewFrames.Start(hWnd, kMousePreviewTimer, 15))) {
        g_mousePreviewFrames.Stop();
        halljoy_mouse_visibility_v1(&g_mouseMotion, now, want, true);
    }
    halljoy::keyboard_canvas::SetExternalDisplayFrames(g_keyboardCanvas, g_mousePreviewFrames.Running());
    RetargetPreviewGlow();
    // Existing frames own both layout and painting from the next refresh onward.
    if (!g_mousePreviewFrames.Running()) {
        LayoutMousePreviewFrame(hWnd);
        RequestKeyboardCanvasFrame();
    }
}

bool KeyboardPageMain_SyncMousePreview(HWND page, float& progress)
{
    if (!page || page != g_hPageMouse || !g_hSubTab || !MousePreviewUsesShell()) return false;
    // Start from the click itself. The posted settings notification may
    // arrive later, after hooks or other pending input have been processed.
    UpdateMousePreviewTarget(GetParent(g_hSubTab));
    progress = g_mousePreviewProgress;
    return true;
}

static void TickMousePreview(HWND hWnd)
{
    if (!g_mousePreviewFrames.Running()) return;
    const auto now = static_cast<uint32_t>(halljoy::display_pacer::AnimationMilliseconds());
    const bool moving = halljoy_mouse_visibility_v1(
        &g_mouseMotion, now, g_mousePreviewTarget, !HallJoyUiVisible(hWnd));
    if (!moving) g_mousePreviewFrames.Stop();
    LayoutMousePreviewFrame(hWnd);
    KeyboardSubpages_MousePreviewFrame(g_hPageMouse, g_mousePreviewTarget, g_mousePreviewProgress, moving);
    halljoy::keyboard_canvas::SetExternalDisplayFrames(g_keyboardCanvas, moving);
    halljoy::keyboard_canvas::PaintDisplayFrame(g_keyboardCanvas);
}
#endif

struct PausePreviewState {
    halljoy::runtime_command::State state = halljoy::runtime_command::State::Active;
    bool shown = false, hot = false, pressed = false, pending = false, timer = false;
    halljoy::display_pacer::FrameTimer pulseFrames;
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
        state.epoch = halljoy::display_pacer::AnimationMilliseconds();
        state.timer = state.pulseFrames.Start(hwnd, 1, 33);
    } else if (!animate && state.timer) { state.pulseFrames.Stop(); state.timer = false; }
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
        if (!wp && state->timer) { state->pulseFrames.Stop(); state->timer = false; }
        else PausePreview_Timer(hwnd, *state);
    }
    if (msg == WM_TIMER && wp == 1) {
        PausePreview_Timer(hwnd, *state);
        if (state->timer) InvalidateRect(hwnd, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_PAINT) {
        PausePreview_Timer(hwnd, *state);
        CustomPagePaintScope paint(hwnd, msg, wp);
        HDC dc = paint.Dc();
        if (!dc) return 0;
        RECT rc{}; GetClientRect(hwnd, &rc);
        {
            Gdiplus::Graphics g(dc); g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
            g.Clear(Gdiplus::Color(255, 26, 26, 26));
            const double phase = (halljoy::display_pacer::AnimationMilliseconds() - state->epoch) % 2400 / 2400.0;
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
        return 0;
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
        state->pulseFrames.Stop();
        DeleteObject(state->heading); DeleteObject(state->body);
        delete state; SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}
static void SyncPausePreview(HWND parent, bool stateChanged = false, const KeyboardViewMetrics* view = nullptr) {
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
    if (stateChanged) PausePreview_Apply(g_hPausePreview, *state, halljoy::engine_runtime::EngineRuntimeOwner_Snapshot());
    else PausePreview_Timer(g_hPausePreview, *state);
    if (!state->shown) return;
    KeyboardViewMetrics m{};
    if (view) m = *view;
    else ComputeKeyboardViewMetrics(parent, m);
    RECT preview{m.offsetX, m.offsetY, m.offsetX + m.scaledW, m.offsetY + m.scaledH};
#if defined(HALLJOY_RUST_MAPPING)
    if (!IsRectEmpty(&m.surface.housing)) preview = m.surface.housing;
#endif
    const int width = std::min<int>(S(parent, 440), preview.right - preview.left);
    const int height = std::min<int>(S(parent, 96), preview.bottom - preview.top);
    SetWindowPos(g_hPausePreview, HWND_TOP, (preview.left + preview.right - width) / 2,
        (preview.top + preview.bottom - height) / 2, width, height, SWP_NOACTIVATE);
}

static bool SameKeyTransform(const HallJoyKeyTransform& a, const HallJoyKeyTransform& b)
{
    return a.dpi == b.dpi && a.scale == b.scale && a.x == b.x && a.y == b.y;
}

static RECT ComputeKeyBounds(HWND page, const KeyDef& key, const HallJoyKeyTransform& transform, POINT origin)
{
    const int x = KEYBOARD_MARGIN_X + key.x;
    const int y = KEYBOARD_MARGIN_Y + KeyboardLayout_KeyY(key);
    const int w = std::max(KEYBOARD_KEY_MIN_DIM, key.w);
    const int h = std::max(KEYBOARD_KEY_MIN_DIM, key.h);
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustWindowLayoutEnabled)
    {
        RECT bounds{};
        halljoy_keyboard_surface_key_rect_v1(&transform, key.x - origin.x, KeyboardLayout_KeyY(key) - origin.y,
            w, h, &bounds);
        return bounds;
    }
#endif
    const auto scale = [&](int px) { return static_cast<int>(std::lround(double(S(page, px)) * transform.scale)); };
    const int left = transform.x + scale(x);
    const int top = transform.y + scale(y);
    return {left, top, left + std::max(8, scale(w)), top + std::max(8, scale(h))};
}

static bool UpdateHitModel(HWND page, const KeyDef* keys, int count, const HallJoyKeyTransform& transform, POINT origin)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (!KeyboardPageMain_HasSharedPreview() ||
        (g_haveHitTransform && SameKeyTransform(g_hitTransform, transform))) return false;
    g_keyHits.resize(count + g_mouseButtons.size());
    for (int i = 0; i < count; ++i)
    {
        const auto& key = keys[i];
        const RECT bounds = ComputeKeyBounds(page, key, transform, origin);
        const uint32_t hid = halljoy::keycode::IsSupported(key.hid) ? key.hid : 0;
        halljoy_keyboard_hit_region_v1(&bounds, key.w, key.h, key.notchW, key.notchY, hid, &g_keyHits[i]);
    }
    g_hitTransform = transform;
    g_haveHitTransform = true;
    return true;
#else
    (void)page; (void)keys; (void)count; (void)transform; (void)origin;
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
    const bool hitModelChanged = UpdateHitModel(hWnd, keys, cnt, transform, m.keyOrigin);
    const bool sameNative = g_haveKeyTransform && SameKeyTransform(g_keyTransform, transform);
    bool deferNative = g_previewSizing && g_haveHitTransform;
#if defined(HALLJOY_RUST_MAPPING)
    if (!deferNative && g_haveHitTransform && g_mousePreviewFrames.Running()) {
        // Keep exact native clicks if the pointer is over the keyboard. In the
        // normal case it stays on the switch, so only the Rust model moves.
        POINT pointer{};
        if (GetCursorPos(&pointer) && ScreenToClient(hWnd, &pointer)) {
            const HWND capture = GetCapture();
            const bool keyHasCapture = capture &&
                std::find(g_keyButtons.begin(), g_keyButtons.end(), capture) != g_keyButtons.end();
            deferNative = !keyHasCapture && !PtInRect(&m.surface.housing, pointer) &&
                !PtInRect(&g_previewSurface.housing, pointer);
        }
    }
#endif
    if (useCanvasLayout && g_haveKeyTransform && (sameNative || deferNative))
    {
        // Park stale keyboard input windows while the Rust hit model follows
        // the current width. Commit their geometry when native input needs it.
        if (deferNative && !sameNative) SetPreviewKeyWindowsHidden(true);
        LayoutKeyboardCanvas(hWnd, m);
        if (!deferNative) SetPreviewKeyWindowsHidden(false);
        SyncPausePreview(hWnd, false, &m);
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
        const RECT next = g_haveHitTransform ? g_keyHits[i].bounds : ComputeKeyBounds(hWnd, k, transform, m.keyOrigin);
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
    SyncPausePreview(hWnd, false, &m);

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

    SetPreviewLayout(KeyboardLayout_GetSnapshot());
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

// Page IDs are shared with the keyboard canvas and live-refresh routing.
enum class SubPage { Remap, Keyboard, Tester, Global, Overlay, Profiles, Mouse, Midi };

#if defined(HALLJOY_RUST_MAPPING)
static void RetargetPreviewGlow()
{
    const auto selected = static_cast<SubPage>(g_activeSubTab);
    const auto target = selected == SubPage::Keyboard ? HallJoyPreviewGlowKeyboard
        : selected == SubPage::Mouse && g_mousePreviewTarget ? HallJoyPreviewGlowMouse
        : HallJoyPreviewGlowNone;
    if (halljoy_preview_glow_select_v1(&g_previewGlow, target, KeyboardRender_AnimationTick()))
        RequestKeyboardCanvasFrame();
}
#endif
struct SubPageTab { SubPage page; const wchar_t* caption; };
constexpr SubPageTab kSubPageTabs[] = {
    {SubPage::Remap, L"Remap"},
    {SubPage::Keyboard, L"Keyboard"},
    {SubPage::Mouse, L"Mouse"},
    {SubPage::Midi, L"MIDI"},
    {SubPage::Tester, L"Gamepad Tester"},
    {SubPage::Global, L"Global settings"},
    {SubPage::Overlay, L"Input Overlay"},
    {SubPage::Profiles, L"Profiles"},
};

static bool HasMidiTab()
{
#ifndef HALLJOY_DISABLE_MIDI
    return g_hPageMidi != nullptr;
#else
    return false;
#endif
}

static constexpr bool SubPageHasTab(SubPage page, bool midi)
{
    if (page == SubPage::Mouse) return kMouseSettingsPageEnabled;
    if (page == SubPage::Midi) return midi;
    if (page == SubPage::Profiles) return kProfilesPageEnabled;
    return true;
}

static constexpr int SubPageTabIndex(SubPage page, bool midi)
{
    int index = 0;
    for (const auto& entry : kSubPageTabs) {
        if (!SubPageHasTab(entry.page, midi)) continue;
        if (entry.page == page) return index;
        ++index;
    }
    return -1;
}

static int SubPageTabIndex(SubPage page)
{
    return SubPageTabIndex(page, HasMidiTab());
}

static_assert(SubPageTabIndex(SubPage::Keyboard, true) == 1);
static_assert(SubPageTabIndex(SubPage::Midi, true) + 1 == SubPageTabIndex(SubPage::Tester, true));
static_assert(SubPageTabIndex(SubPage::Tester, false) + 1 == SubPageTabIndex(SubPage::Tester, true));

static const SubPageTab* SubPageTabAt(int index)
{
    const bool midi = HasMidiTab();
    for (const auto& entry : kSubPageTabs)
        if (SubPageHasTab(entry.page, midi) && index-- == 0) return &entry;
    return nullptr;
}

static HWND SubPageWindowFor(SubPage page)
{
    switch (page) {
    case SubPage::Remap: return g_hPageRemap;
    case SubPage::Keyboard: return g_hPageConfig;
    case SubPage::Tester: return g_hPageTester;
    case SubPage::Global: return g_hPageGlobal;
    case SubPage::Overlay: return g_hPageInputOverlay;
    case SubPage::Profiles: return ProfilesPage_Window();
    case SubPage::Mouse: return g_hPageMouse;
#ifndef HALLJOY_DISABLE_MIDI
    case SubPage::Midi: return g_hPageMidi;
#else
    case SubPage::Midi: return nullptr;
#endif
    }
    return nullptr;
}

static HWND SubPageWindow(int index)
{
    const auto* entry = SubPageTabAt(index);
    return entry ? SubPageWindowFor(entry->page) : nullptr;
}

static TCITEMW SubPageTabItem(const SubPageTab& entry)
{
    TCITEMW item{};
    item.mask = TCIF_TEXT;
    item.pszText = const_cast<LPWSTR>(UiText(entry.caption));
    return item;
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
        bool previewMatches = true;
        const bool previousLayout = std::exchange(g_rustWindowLayoutEnabled, true);
        for (const SIZE size : {SIZE{360, 240}, SIZE{600, 450}, SIZE{1000, 500}, SIZE{1100, 200}}) {
            SetWindowPos(root, nullptr, 0, 0, size.cx, size.cy, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            KeyboardViewMetrics rust{};
            ComputeKeyboardViewMetrics(root, rust);
            const auto& housing = rust.surface.housing;
            previewMatches &= housing.left >= 0 && housing.right <= size.cx &&
                housing.top >= 0 && housing.bottom <= size.cy;
            previewMatches &= housing.bottom == rust.surface.bottom;
        }
        g_rustWindowLayoutEnabled = previousLayout;
        LayoutPages pages{};
        unsigned messages[kMaxSubPages]{};
        unsigned delivered[2]{};
        uint64_t elapsedUs[2]{};
        bool ok = previewMatches;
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
    const HWND selected = SubPageWindow(idx);
    PrepareSubPageLayout(selected);
    for (const auto& entry : kSubPageTabs)
        if (HWND page = SubPageWindowFor(entry.page))
            ShowWindow(page, page == selected ? SW_SHOW : SW_HIDE);
    if (g_hSubTab) InvalidateRect(g_hSubTab, nullptr, FALSE);
}

// Logical switch happens at once (selection, live-refresh gating); the
// visible change is animated by tab_transition when `animate` is set.
static void ShowSubPage(int idx, bool animate = false)
{
    const auto* entry = SubPageTabAt(idx);
    if (!entry) return;
    const int shown = SubPageTabIndex(static_cast<SubPage>(g_activeSubTab));
    g_activeSubTab = static_cast<int>(entry->page);
#if defined(HALLJOY_RUST_MAPPING)
    RetargetPreviewGlow();
#endif

    if (entry->page != SubPage::Keyboard && g_selectedHid != 0)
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

static void ResizeSubUi(HWND hWnd, bool tabSetChanged, int reserveAt)
{
    if (!g_hSubTab) return;
#if defined(HALLJOY_RUST_MAPPING)
    g_mousePreviewViewport.anchorBottom = -1;
#endif

    RECT rc{};
    GetClientRect(hWnd, &rc);

    halljoy::perf::Scope resizeScope("ui.page.resize_subpages");
#if defined(HALLJOY_RUST_MAPPING)
    const int shownBottom = reserveAt >= 0 ? g_previewSurface.bottom : KeyboardBottomPx(hWnd);
#else
    const int shownBottom = KeyboardBottomPx(hWnd);
#endif
    const int kbBottom = reserveAt >= 0 ? reserveAt : shownBottom;
    const int offset = shownBottom - kbBottom;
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
            OffsetRect(&layout.banner, 0, offset);
            PlaceLayoutWindow(g_hSupportBanner, layout.banner, rust);
        }
    }

    {
        halljoy::perf::Scope tabsScope("ui.page.resize_tab_window");
        OffsetRect(&layout.tabs, 0, offset);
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

#if defined(HALLJOY_RUST_MAPPING)
static void MoveMousePreviewViewport(HWND hWnd)
{
    if (!g_hSubTab) return;
    auto& viewport = g_mousePreviewViewport;
    const int bottom = g_previewSurface.bottom;
    const auto position = [hWnd](HWND window) {
        RECT rect{};
        if (window && GetWindowRect(window, &rect))
            MapWindowPoints(nullptr, hWnd, reinterpret_cast<POINT*>(&rect), 2);
        return POINT{rect.left, rect.top};
    };
    if (viewport.anchorBottom < 0) {
        ResizeSubUi(hWnd, false, g_previewSurface.minimum_bottom);
        viewport = {bottom, bottom, position(g_hSubTab), position(g_hSupportBanner), position(g_hProfileSelector)};
    }
    if (bottom == viewport.shownBottom) return;

    // The selector is a sibling of the tab; move both together with the banner.
    const int delta = bottom - viewport.anchorBottom;
    const UINT flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    const struct { HWND window; POINT origin; } positions[] = {
        {g_hSubTab, viewport.tabs}, {g_hSupportBanner, viewport.banner}, {g_hProfileSelector, viewport.profile},
    };
    HDWP batch = BeginDeferWindowPos(static_cast<int>(std::size(positions)));
    for (const auto& entry : positions) {
        if (batch && entry.window && (GetWindowLongW(entry.window, GWL_STYLE) & WS_VISIBLE)) {
            batch = DeferWindowPos(batch, entry.window, nullptr, entry.origin.x, entry.origin.y + delta, 0, 0, flags);
        }
    }
    if (!batch || !EndDeferWindowPos(batch)) {
        for (const auto& entry : positions) {
            if (entry.window && (GetWindowLongW(entry.window, GWL_STYLE) & WS_VISIBLE))
                SetWindowPos(entry.window, nullptr, entry.origin.x, entry.origin.y + delta, 0, 0, flags);
        }
    }
    halljoy::tab_transition::OnHostMoved();
    viewport.shownBottom = bottom;
}
#endif

#ifndef HALLJOY_DISABLE_MIDI
// MIDI is inserted before Tester without changing the selected page.
static void SyncMidiSettingsTab(HWND hWnd)
{
    const bool enabled = halljoy::midi::NeedsAnalog();
    if (enabled == HasMidiTab()) {
        if (g_hPageMidi) SendMessageW(g_hPageMidi, WM_APP_MIDI_SETTINGS_CHANGED, 0, 0);
        return;
    }

    auto selected = static_cast<SubPage>(g_activeSubTab);
    halljoy::tab_transition::JumpTo(SubPageTabIndex(selected));
    halljoy::tab_transition::Shutdown();
    const int index = SubPageTabIndex(SubPage::Midi, true);
    if (enabled) {
        g_hPageMidi = MidiSettingsPage_Create(g_hSubTab, GetModuleHandleW(nullptr));
        if (g_hPageMidi) {
            auto item = SubPageTabItem(*SubPageTabAt(index));
            if (TabCtrl_InsertItem(g_hSubTab, index, &item) < 0) {
                DestroyWindow(g_hPageMidi);
                g_hPageMidi = nullptr;
            }
        }
    } else {
        TabCtrl_DeleteItem(g_hSubTab, index);
        DestroyWindow(g_hPageMidi);
        g_hPageMidi = nullptr;
        if (selected == SubPage::Midi) selected = SubPage::Remap;
    }
    halljoy::tab_transition::Host host{};
    host.parent = hWnd; host.tab = g_hSubTab; host.count = TabCtrl_GetItemCount(g_hSubTab);
    host.page = SubPageWindow; host.prepare = PrepareSubPageLayout; host.commit = ApplySubPageVisibility;
    halljoy::tab_transition::Initialize(host);
    ResizeSubUi(hWnd, true);
    const int selectedIndex = SubPageTabIndex(selected);
    TabCtrl_SetCurSel(g_hSubTab, selectedIndex);
    ShowSubPage(selectedIndex);
}

#endif
// ----- Right-click unbind on key button + drag bound icon (subclass) -----

static halljoy::display_pacer::FrameTimer g_keyDragFrames, g_keyDeleteFrames;
static constexpr UINT_PTR KEYDRAG_TIMER_ID = 9101;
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

static HallJoyRemapDropPlan PlanKeyBindingDrop(uint16_t src, uint16_t dst, int pad,
    BindAction action, bool copy, bool append, BindAction& targetAction)
{
    bool occupied = false;
    if (dst) {
#ifndef HALLJOY_DISABLE_MIDI
        if (BindingAction_IsMidi(action)) {
            const unsigned encoded = halljoy::midi::Binding(dst);
            occupied = encoded != 0;
            if (occupied) targetAction = BindingAction_Midi(encoded - 1);
        } else
#endif
            occupied = BindingActions_TryGetByHidForPad(pad, dst, targetAction);
    }
    return halljoy_remap_key_drop(src, dst, copy, append, IsButtonAction(action),
        action == BindAction::Trigger_LT || action == BindAction::Trigger_RT,
        occupied, targetAction == action);
}

static bool GetKeyBadgeRect(HWND page, uint16_t hid, const RECT& keyBounds, int count, int slot, RECT& icon)
{
    RECT bounds = keyBounds;
    MapWindowPoints(nullptr, page, reinterpret_cast<POINT*>(&bounds), 2);
    POINT notch{};
    UINT dpi = WinUtil_GetDpiForWindowCompat(page);
#if defined(HALLJOY_RUST_MAPPING)
    if (KeyboardPageMain_UsesHitModel(page)) {
        const auto match = std::find_if(g_keyHits.begin(), g_keyHits.end(), [&](const auto& region) {
            return region.hid == hid && EqualRect(&region.bounds, &bounds);
        });
        if (match != g_keyHits.end()) notch = {match->notch_x, match->notch_y};
        dpi = g_hitTransform.dpi;
    } else
#endif
    if (const HWND button = GetBtnForHid(hid)) {
        notch = KeyShape_Get(button);
        dpi = WinUtil_GetDpiForWindowCompat(button);
    }

    RECT rects[4]{};
    if (slot >= KeyboardRender_BoundIconHitRects(bounds, notch, dpi, count, rects)) return false;
    icon = rects[slot];
    MapWindowPoints(page, nullptr, reinterpret_cast<POINT*>(&icon), 2);
    return !IsRectEmpty(&icon);
}

bool BindingDragTarget::Update(HWND page, uint16_t sourceHid, uint16_t targetHid,
    const RECT& keyBounds, int pad, BindAction action, bool copyHeld, bool appendHeld)
{
    if (hid == targetHid && copy == copyHeld && append == appendHeld && EqualRect(&key, &keyBounds))
        return !IsRectEmpty(&icon);

    hid = targetHid;
    key = keyBounds;
    copy = copyHeld;
    append = appendHeld;
    icon = {};
    if (!halljoy::keycode::IsSupported(hid)) return false;

    using Drop = HallJoyRemapDropOperation;
    BindAction other{};
    const auto operation = sourceHid
        ? PlanKeyBindingDrop(sourceHid, hid, pad, action, copy, append, other).operation
        : (append ? Drop::Append : Drop::Replace);
    const bool midiAction = BindingAction_IsMidi(action);
    bool midi = false;
#ifndef HALLJOY_DISABLE_MIDI
    const auto midiProfile = halljoy::midi::Get();
    midi = midiProfile->enabled && (midiAction || midiProfile->keys[hid] != 0);
#endif
    const int pads = Backend_GetVirtualGamepadsEnabled() ? std::clamp(Backend_GetVirtualGamepadCount(), 1, 4) : 0;
    uint32_t masks[4]{};
    for (int p = 0; p < pads; ++p) {
#if defined(HALLJOY_RUST_MAPPING)
        masks[p] = Bindings_ActionMaskForPad(p, hid);
#else
        // Action ordinals follow the keyboard's badge order.
        BindAction existing[static_cast<unsigned>(BindAction::Btn_DR) + 1]{};
        const int n = BindingActions_CollectByHidForPad(p, hid, existing, static_cast<int>(std::size(existing)));
        for (int i = 0; i < n; ++i) masks[p] |= 1u << static_cast<unsigned>(existing[i]);
#endif
    }

    bool fullAppend = false;
    const auto ordinal = static_cast<unsigned>(action);
    if (!midiAction && pad >= 0 && pad < pads && operation == Drop::Append &&
        (!sourceHid || copy) && action <= BindAction::Trigger_RT && !(masks[pad] & (1u << ordinal))) {
        const auto axis = static_cast<Axis>(ordinal / 2);
        const auto keys = action >= BindAction::Trigger_LT
            ? Bindings_GetTriggerKeysForPad(pad, action == BindAction::Trigger_LT ? Trigger::LT : Trigger::RT)
            : ((ordinal & 1u) ? Bindings_GetAxisForPad(pad, axis).plusHids
                              : Bindings_GetAxisForPad(pad, axis).minusHids);
        fullAppend = keys.back() != 0;
    }
#if defined(HALLJOY_RUST_MAPPING)
    const auto [count, slot] = halljoy_remap_badge_slot(masks, pads, pad, ordinal,
        static_cast<unsigned>(other), operation, fullAppend, midi, midiAction);
#else
    if (fullAppend) return false;
    int count = 0, slot = -1;
    for (int p = 0; p < pads && count < 4; ++p) {
        uint32_t mask = masks[p];

        if (!midiAction && p == pad) {
            const uint32_t incoming = 1u << static_cast<unsigned>(action);
            switch (operation) {
            case Drop::Replace:
            case Drop::ClearAndAppend: mask = incoming; break;
            case Drop::Append: mask |= incoming; break;
            case Drop::Swap: mask = (mask & ~(1u << static_cast<unsigned>(other))) | incoming; break;
            default: break;
            }
            if (mask & incoming) slot = count + std::popcount(mask & (incoming - 1u));
        }
        count += std::popcount(mask);
    }
    if (midi && count < 4) {
        if (midiAction) slot = count;
        ++count;
    }

    // A fifth binding has no visible badge. Keep following the pointer in that case.
    count = std::min(count, 4);
#endif
    if (slot < 0 || slot >= count) return false;

    return GetKeyBadgeRect(page, hid, keyBounds, count, slot, icon);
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
    DisplayedBinding visible[4]{};
    const int actions = BindingActions_Visible(hid, pads, -1, {}, visible);
    int count = 0;
    for (int i = 0; i < actions; ++i) {
        const auto [pad, action] = visible[i];
        const int icon = FindIconIdxForAction(action);
        if (icon < 0) continue;
        if (out) out[count] = {action, pad, icon};
        ++count;
    }
    return count;
}

static bool GetBoundBadgePose(HWND page, uint16_t hid, int pad, BindAction action,
    int surfaceSize, HallJoyRemapDragPose& pose)
{
    if (!page || surfaceSize <= 0) return false;
    RECT key{};
    if (!KeyboardPageMain_GetModelKeyBounds(page, hid, key)) {
        const HWND button = GetBtnForHid(hid);
        if (!button || !IsWindowVisible(button) || !GetWindowRect(button, &key)) return false;
    }
    DisplayedKeyIconEntry entries[4]{};
    const int count = CollectDisplayedActionsByHid(hid, entries);
    const auto* entry = std::find_if(entries, entries + count, [=](const auto& candidate) {
        return candidate.padIndex == pad && candidate.action == action;
    });
    RECT slot{};
    if (entry == entries + count || !GetKeyBadgeRect(page, hid, key, count, static_cast<int>(entry - entries), slot))
        return false;
    const int size = slot.right - slot.left;
    if (size <= 1 || size > surfaceSize) return false;
    pose = halljoy_remap_drag_target(slot.left, slot.top, size, surfaceSize, surfaceSize);
    return true;
}

bool BindingLanding::Start(BindingLandingOwner owner, HWND page, uint16_t target, int padIndex,
    BindAction binding, const HallJoyRemapDragPose& current, int surfaceSize)
{
    Finish(owner);
    HallJoyRemapDragPose destination{};
    if (!GetBoundBadgePose(page, target, padIndex, binding, surfaceSize, destination) ||
        halljoy_remap_drag_landed(current, destination))
        return false;
    hid = target;
    pad = padIndex;
    action = binding;
    revision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
    KeyboardRender_SetLandingBinding(owner, hid, pad, action);
    InvalidateKeyByHid(hid);
    RequestKeyboardCanvasFrame();
    return true;
}

bool BindingLanding::Advance(HWND page, int surfaceSize, float elapsed, HallJoyRemapDragPose& pose) const
{
    HallJoyRemapDragPose target{};
    if (!hid || revision != halljoy::profile_runtime::revision.load(std::memory_order_acquire) ||
        !GetBoundBadgePose(page, hid, pad, action, surfaceSize, target))
        return true;
    pose = halljoy_remap_step_drag(pose, target, elapsed, true);
    return halljoy_remap_drag_landed(pose, target);
}

void BindingLanding::Finish(BindingLandingOwner owner)
{
    if (!hid) return;
    const uint16_t ended = std::exchange(hid, uint16_t{});
    KeyboardRender_SetLandingBinding(owner, 0, 0, {});
    InvalidateKeyByHid(ended);
    RequestKeyboardCanvasFrame();
}

// Drag must hit an actual icon. For removal, a click beside the icons
// targets the first visible pad. Resolve both from one binding snapshot.
static bool HitTestDisplayedIconOnButton(HWND hBtn, uint16_t hid, POINT ptClient,
    DisplayedKeyIconEntry& outEntry, RECT& outRect, bool* clearPad = nullptr)
{
    outEntry = {};
    outRect = {};
    if (clearPad) *clearPad = false;
    DisplayedKeyIconEntry entries[4]{};
    const int count = CollectDisplayedActionsByHid(hid, entries);
    if (!count) return false;

    RECT rects[4]{}, key{};
    if (!GetClientRect(hBtn, &key)) return false;
    const int drawn = KeyboardRender_BoundIconHitRects(key, KeyShape_Get(hBtn),
        WinUtil_GetDpiForWindowCompat(hBtn), count, rects);
#if defined(HALLJOY_RUST_MAPPING)
    static_assert(sizeof(RECT) == 4 * sizeof(std::int32_t));
    const bool midi = BindingAction_IsMidi(entries[count - 1].action);
    const auto pick = halljoy_remap_pick_v1(rects, drawn, count - int(midi), midi,
        ptClient.x, ptClient.y, clearPad != nullptr);
    const int slot = pick.slot;
    if (clearPad) *clearPad = pick.clear_pad;
#else
    int slot = -1;
    for (int i = 0; i < drawn && i < count; ++i) {
        if (PtInRect(&rects[i], ptClient)) { slot = i; break; }
    }
    if (slot < 0 && clearPad) {
        slot = 0;
        *clearPad = !BindingAction_IsMidi(entries[0].action);
    }
#endif
    if (slot < 0 || slot >= count) return false;
    outEntry = entries[slot];
    outRect = rects[slot];
    return true;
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
    BindingLanding landing;
    HallJoyRemapDragPose pose{};
    HWND page = nullptr;
    int iconIdx = -1;
    int paintedSize = -1;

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

static bool SwapFly_EnsureSurface(int size)
{
    if (!g_swapfly.hGhost || size <= 1) return false;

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

static void UpdateBindingGhostLayer(HWND ghost, HDC surface, int size, int x, int y)
{
    if (!ghost || !surface) return;
    HDC screen = GetDC(nullptr);
    POINT position{x, y}, source{};
    SIZE bounds{size, size};
    BLENDFUNCTION blend{AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    UpdateLayeredWindow(ghost, screen, &position, &bounds, surface, &source, 0, &blend, ULW_ALPHA);
    ReleaseDC(nullptr, screen);
    ShowWindow(ghost, SW_SHOWNOACTIVATE);
}

static void SwapFly_Draw()
{
    const auto& pose = g_swapfly.pose;
    const int surface = g_swapfly.size;
    const int size = std::clamp(static_cast<int>(std::lround(pose.size)), 2, surface);
    if (size != g_swapfly.paintedSize) {
        g_swapfly.paintedSize = size;
        std::memset(g_swapfly.bits, 0, static_cast<size_t>(surface) * surface * 4);
        const int inset = (surface - size) / 2;
        const RECT glyph{inset, inset, inset + size, inset + size};
        const auto& landing = g_swapfly.landing;
        const int style = BindingAction_IsMidi(landing.action) ? 0 : GetRemapStyleVariantForPad(landing.pad);
        RemapIcons_DrawGlyphAA(g_swapfly.memDC, glyph, g_swapfly.iconIdx, false, pose.padding, style);
    }
    UpdateBindingGhostLayer(g_swapfly.hGhost, g_swapfly.memDC, surface,
        static_cast<int>(std::lround(pose.x)), static_cast<int>(std::lround(pose.y)));
}

static float EaseOutCubic01(float t)
{
    t = std::clamp(t, 0.0f, 1.0f);
    float inv = 1.0f - t;
    return 1.0f - inv * inv * inv;
}

static void StopBindingFramesIfIdle();

static void SwapFly_Stop()
{
    if (!g_swapfly.landing.hid) return;
    ShowWindow(g_swapfly.hGhost, SW_HIDE);
    g_swapfly.landing.Finish(BindingLandingOwner::Swap);
    g_swapfly.page = nullptr;
    StopBindingFramesIfIdle();
}

#if defined(HALLJOY_RUST_MAPPING)
extern "C" float halljoy_animation_ease_out_v1(uint32_t elapsed, uint32_t duration);
#endif

static float SampleKeyIconMotion(DWORD elapsed, DWORD duration, float fraction)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (duration && halljoy::display_pacer::FrameTimersEnabled())
        return halljoy_animation_ease_out_v1(elapsed, duration);
#endif
    return EaseOutCubic01(fraction);
}

static void SwapFly_Tick(float elapsed)
{
    if (!g_swapfly.landing.hid) return;
    if (g_swapfly.landing.Advance(g_swapfly.page, g_swapfly.size, elapsed, g_swapfly.pose)) {
        SwapFly_Stop();
        return;
    }
    SwapFly_Draw();
}

static void SwapFly_Start(HWND page, uint16_t destination, BindAction action, int pad,
    const HallJoyRemapDragPose& origin, int size)
{
    SwapFly_Stop();
    const int iconIdx = FindIconIdxForAction(action);
    if (iconIdx < 0) return;

    const auto instance = reinterpret_cast<HINSTANCE>(GetWindowLongPtrW(page, GWLP_HINSTANCE));
    SwapFly_EnsureGhostWindow(instance, GetAncestor(page, GA_ROOT));
    if (!SwapFly_EnsureSurface(size) ||
        !g_swapfly.landing.Start(BindingLandingOwner::Swap, page, destination, pad, action, origin, size))
        return;

    g_swapfly.page = page;
    g_swapfly.iconIdx = iconIdx;
    g_swapfly.pose = origin;
    g_swapfly.paintedSize = -1;
    const UINT tickMs = std::clamp(Settings_GetUIRefreshMs(), 1u, 50u);
    if (g_keyDragFrames.Start(page, KEYDRAG_TIMER_ID, tickMs))
        SwapFly_Draw();
    else
        SwapFly_Stop();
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
    int lastDiameter = 0;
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
    g_kdel.size = sz;
    return true;
}

static void KeyDel_RenderScaled(int d)
{
    const int sz = g_kdel.size;
    if (!g_kdel.memDC || !g_kdel.bits || d <= 1 || d > sz) return;
    g_kdel.lastDiameter = d;
    std::memset(g_kdel.bits, 0, (size_t)sz * (size_t)sz * 4);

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
        g_keyDeleteFrames.Stop();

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

    g_kdel.startTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    KeyDel_RenderScaled(g_kdel.size);
    KeyDel_UpdateLayered(225);

    g_keyDeleteFrames.Start(hPage, KEYDELETE_TIMER_ID, 15);
    return true;
}

static void KeyDel_Tick()
{
    if (!g_kdel.running) return;

    DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    DWORD dt = now - g_kdel.startTick;

#if defined(HALLJOY_RUST_MAPPING)
    const int diameter = halljoy_remap_remove_size_v1(g_kdel.size, dt);
#else
    const auto t = std::min(1.0f, dt / 140.0f);
    const int diameter = (int)std::lround(g_kdel.size * (1.0f - EaseOutCubic01(t)));
#endif
    if (diameter <= 1) {
        KeyDel_Stop();
        return;
    }
    if (diameter == g_kdel.lastDiameter) return;
    KeyDel_RenderScaled(diameter);
    KeyDel_UpdateLayered(225);
}

// -----------------------------------------------------------------------------
// Dragging state (existing)
// -----------------------------------------------------------------------------
struct KeyIconDragState
{
    bool dragging = false;

    uint16_t srcHid = 0;
    int srcPadIndex = 0;
    std::uint64_t profileRevision = 0;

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
    double lastFrameTime = 0.0;
    float glyphSize = 0.0f, glyphPadding = kDragGlyphPadding;
    int paintedSize = -1, paintedPadding = -1;
    BindingDragTarget destination;
    BindingLanding landing;

    // NEW: shrink-out animation when dropping to empty (unbind)
    bool shrinking = false;
    DWORD shrinkStartTick = 0;
    DWORD shrinkDurationMs = 140;
};

static KeyIconDragState g_kdrag;

static void StopBindingFramesIfIdle()
{
    if (g_kdrag.dragging || g_kdrag.shrinking || g_kdrag.landing.hid || g_swapfly.landing.hid) return;
    g_kdrag.lastFrameTime = 0.0;
    g_keyDragFrames.Stop();
}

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
    UpdateBindingGhostLayer(g_kdrag.hGhost, g_kdrag.memDC, g_kdrag.ghostW, x, y);
}

static void KeyDrag_Hide()
{
    if (g_kdrag.hGhost)
        ShowWindow(g_kdrag.hGhost, SW_HIDE);
}

static void KeyDrag_Stop()
{
    if (!g_kdrag.dragging && !g_kdrag.shrinking && !g_kdrag.landing.hid) return;

    const bool wasDragging = g_kdrag.dragging;
    uint16_t oldSrc = g_kdrag.srcHid;

    g_kdrag.dragging = false;
    g_kdrag.shrinking = false;

    if (g_kdrag.hPage && GetCapture() == g_kdrag.hPage)
        ReleaseCapture();

    if (wasDragging) KeyboardUI_SetDragHoverHid(0);
    KeyDrag_Hide();
    g_kdrag.landing.Finish(BindingLandingOwner::Key);

    g_kdrag.srcHid = 0;
    g_kdrag.srcPadIndex = 0;
    g_kdrag.action = {};
    g_kdrag.iconIdx = -1;
    g_kdrag.destination = {};
    g_kdrag.hPage = nullptr;

    StopBindingFramesIfIdle();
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

static void KeyDrag_RenderGlyph(float size, float padding)
{
    if (!g_kdrag.memDC || !g_kdrag.bits) return;

    int sz = g_kdrag.ghostW;
    if (sz <= 0 || g_kdrag.ghostH != sz) return;

    const int d = std::clamp(static_cast<int>(std::lround(size)), 0, sz);
    const int pad = d > 1 ? static_cast<int>(std::lround(d * padding)) : 0;
    if (d == g_kdrag.paintedSize && pad == g_kdrag.paintedPadding) return;
    g_kdrag.paintedSize = d;
    g_kdrag.paintedPadding = pad;
    std::memset(g_kdrag.bits, 0, static_cast<size_t>(sz) * sz * 4);
    if (d <= 1) return;

    const int x = (sz - d) / 2;
    const RECT rc{x, x, x + d, x + d};
    const int style = BindingAction_IsMidi(g_kdrag.action) ? 0 : GetRemapStyleVariantForPad(g_kdrag.srcPadIndex);
    RemapIcons_DrawGlyphAA(g_kdrag.memDC, rc, g_kdrag.iconIdx, true, padding, style);
}

static void KeyDrag_BeginShrinkOut()
{
    if (!g_kdrag.hPage) return;
    if (!g_kdrag.hGhost) return;

    g_kdrag.dragging = false;
    g_kdrag.shrinking = true;
    g_kdrag.shrinkStartTick = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    g_kdrag.shrinkDurationMs = 140;

    KeyboardUI_SetDragHoverHid(0);

    // release capture so UI returns to normal
    if (GetCapture() == g_kdrag.hPage)
        ReleaseCapture();

    // keep timer running (reuse same timer id)
    UINT tickMs = std::clamp(Settings_GetUIRefreshMs(), 1u, 50u);
    g_keyDragFrames.Start(g_kdrag.hPage, KEYDRAG_TIMER_ID, tickMs);
}

static void KeyDrag_ShrinkTick()
{
    if (!g_kdrag.shrinking || !g_kdrag.hPage) return;

    DWORD now = static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds());
    DWORD dt = now - g_kdrag.shrinkStartTick;

    float t = (g_kdrag.shrinkDurationMs > 0) ? (float)dt / (float)g_kdrag.shrinkDurationMs : 1.0f;
    t = std::clamp(t, 0.0f, 1.0f);

    float e = SampleKeyIconMotion(dt, g_kdrag.shrinkDurationMs, t);
    float scale = 1.0f - e;

    if (t >= 1.0f - 1e-4f)
        scale = 0.0f;

    KeyDrag_RenderGlyph(g_kdrag.glyphSize * scale, g_kdrag.glyphPadding);
    KeyDrag_UpdateLayered((int)lroundf(g_kdrag.gx), (int)lroundf(g_kdrag.gy));

    if (t >= 1.0f - 1e-4f)
        KeyDrag_Stop();
}

static float KeyDrag_FrameElapsed()
{
    const double now = halljoy::display_pacer::NowSeconds();
    const float dt = g_kdrag.lastFrameTime > 0.0 ? static_cast<float>(now - g_kdrag.lastFrameTime) : 0.016f;
    g_kdrag.lastFrameTime = now;
    return dt;
}

static void KeyDrag_Tick()
{
    const float dt = KeyDrag_FrameElapsed();
    SwapFly_Tick(dt);
    if (!g_kdrag.hPage) return;

    if (g_kdrag.shrinking)
    {
        KeyDrag_ShrinkTick();
        return;
    }

    if (g_kdrag.landing.hid) {
        HallJoyRemapDragPose pose{g_kdrag.gx, g_kdrag.gy, g_kdrag.glyphSize, g_kdrag.glyphPadding};
        if (g_kdrag.landing.Advance(g_kdrag.hPage, g_kdrag.ghostW, dt, pose)) {
            KeyDrag_Stop();
            return;
        }
        KeyDrag_RenderGlyph(pose.size, pose.padding);
        KeyDrag_UpdateLayered(static_cast<int>(std::lround(pose.x)), static_cast<int>(std::lround(pose.y)));
        g_kdrag.gx = pose.x;
        g_kdrag.gy = pose.y;
        g_kdrag.glyphSize = pose.size;
        g_kdrag.glyphPadding = pose.padding;
        return;
    }

    if (!g_kdrag.dragging) return;
    if (g_kdrag.profileRevision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))
    {
        KeyDrag_Stop();
        return;
    }

    POINT pt{};
    GetCursorPos(&pt);

    uint16_t hid = 0;
    RECT rcKey{};
    KeyDrag_TryPickTargetKey(g_kdrag.hPage, pt, hid, rcKey);

    KeyboardUI_SetDragHoverHid(hid);

    const bool snapped = g_kdrag.destination.Update(g_kdrag.hPage, g_kdrag.srcHid, hid, rcKey,
        g_kdrag.srcPadIndex, g_kdrag.action, (GetKeyState(VK_CONTROL) & 0x8000) != 0,
        (GetKeyState(VK_SHIFT) & 0x8000) != 0);
    const RECT& slot = g_kdrag.destination.icon;
    const auto target = halljoy_remap_drag_target(snapped ? slot.left : pt.x, snapped ? slot.top : pt.y,
        snapped ? slot.right - slot.left : 0, g_kdrag.ghostW, g_kdrag.ghostH);
    const auto pose = halljoy_remap_step_drag(
        {g_kdrag.gx, g_kdrag.gy, g_kdrag.glyphSize, g_kdrag.glyphPadding}, target, dt, snapped);
    g_kdrag.gx = pose.x;
    g_kdrag.gy = pose.y;
    g_kdrag.glyphSize = pose.size;
    g_kdrag.glyphPadding = pose.padding;
    KeyDrag_RenderGlyph(pose.size, pose.padding);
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

    SwapFly_Stop();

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
    g_kdrag.shrinking = false;
    g_kdrag.srcHid = hid;
    g_kdrag.srcPadIndex = srcPadIndex;
    g_kdrag.action = act;
    g_kdrag.profileRevision = halljoy::profile_runtime::revision.load(std::memory_order_acquire);
    g_kdrag.iconIdx = iconIdx;
    g_kdrag.hPage = hPage;

    g_kdrag.ghostW = WinUtil_ScalePx(hBtn, (int)Settings_GetDragIconSizePx());
    g_kdrag.ghostH = g_kdrag.ghostW;

    KeyDrag_EnsureGhostWindow(hInst, ownerTop);
    if (!KeyDrag_EnsureSurface())
    {
        KeyDrag_Stop();
        return false;
    }

    POINT iconOrigin{pickedRc.left, pickedRc.top};
    ClientToScreen(hBtn, &iconOrigin);
    const int miniSize = pickedRc.right - pickedRc.left;
    g_kdrag.gx = static_cast<float>(iconOrigin.x - (g_kdrag.ghostW - miniSize) / 2);
    g_kdrag.gy = static_cast<float>(iconOrigin.y - (g_kdrag.ghostH - miniSize) / 2);
    g_kdrag.lastFrameTime = 0.0;
    g_kdrag.glyphSize = static_cast<float>(miniSize);
    g_kdrag.glyphPadding = kBoundGlyphPadding;
    g_kdrag.paintedSize = -1;
    g_kdrag.destination = {};

    SetFocus(hPage);
    SetCapture(hPage);

    UINT tickMs = std::clamp(Settings_GetUIRefreshMs(), 1u, 50u);
    g_keyDragFrames.Start(hPage, KEYDRAG_TIMER_ID, tickMs);

    KeyboardUI_SetDragHoverHid(0);
    InvalidateRect(hBtn, nullptr, FALSE);
    UpdateWindow(hBtn);

    KeyDrag_RenderGlyph(g_kdrag.glyphSize, g_kdrag.glyphPadding);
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
            // The canvas reads positions from the hit model. Moving those
            // HWNDs leaves their cached labels, DPI and enable state intact.
            const bool modelMove = msg == WM_WINDOWPOSCHANGED &&
                KeyboardPageMain_UsesHitModel(GetParent(hBtn));
            if (msg != BM_SETSTATE && !modelMove) MarkCanvasKeysDirty();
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
            bool clearPad = false;
            if (HitTestDisplayedIconOnButton(hBtn, hid, pt, picked, pickedRc, &clearPad))
            {
                KeyDel_Start(GetParent(hBtn), hBtn, picked.iconIdx, picked.padIndex);
#if defined(HALLJOY_RUST_MAPPING)
                if (!BindingActions_CommitDrop(picked.padIndex, picked.action, hid, 0, false, false, clearPad))
                    return 0;
#else
                if (clearPad)
                    Bindings_ClearHidForPad(picked.padIndex, hid);
                else
                    BindingActions_RemoveFromPad(picked.padIndex, picked.action, hid);
#endif
                KeyboardUI_QueueBindingSave(hBtn);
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
static size_t g_canvasKeyboardKeyCount = 0;
// Live animation: while displayed key values keep changing, the canvas draws at
// display rate and samples fresh values every frame instead of waiting for the
// UI timer (~15.6 ms Windows timer granularity made a sweep of every key judder).
static std::array<float, halljoy::keycode::kCount> g_canvasDrawnDepth = [] {
    std::array<float, halljoy::keycode::kCount> values{};
    values.fill(-1.0f);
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
        const bool drawsFromModel = g_previewKeyWindowsHidden && modelIndex >= 0 &&
            static_cast<size_t>(modelIndex) < g_keyButtons.size();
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
    g_canvasKeyboardKeyCount = g_canvasKeys.size();
    for (size_t i = 0; i < g_mouseButtons.size(); ++i) {
        const size_t index = g_keyButtons.size() + i;
        add(g_mouseButtons[i], haveModel && index < g_keyHits.size() ? static_cast<int>(index) : -1);
    }
}

#if defined(HALLJOY_RUST_MAPPING)
static bool TestSwapBadgeSlots(HWND page)
{
    constexpr uint16_t src = 4, dst = 40;
    const int size = S(page, static_cast<int>(Settings_GetDragIconSizePx()));
    BindingsSnapshot saved{};
    Bindings_Capture(saved);
    Bindings_Apply({});
    const bool padsEnabled = Backend_GetVirtualGamepadsEnabled();
    Backend_SetVirtualGamepadsEnabled(true);
    Bindings_AddButtonHidForPad(0, GameButton::B, src);
    Bindings_AddButtonHidForPad(0, GameButton::A, dst);
    Bindings_AddButtonHidForPad(0, GameButton::Y, dst);
    HallJoyRemapDragPose first{}, second{}, firstEnd{}, secondEnd{};
    bool ok = GetBoundBadgePose(page, src, 0, BindAction::Btn_B, size, first) &&
        GetBoundBadgePose(page, dst, 0, BindAction::Btn_A, size, second);
    // A hit on the second icon removes that action only. A gap targets
    // the first pad, and never starts a drag.
    if (const HWND key = GetBtnForHid(dst)) {
        RECT client{}, slots[4]{}, pickedRect{};
        GetClientRect(key, &client);
        DisplayedKeyIconEntry picked{};
        bool clearPad = false;
        const int drawn = KeyboardRender_BoundIconHitRects(client, KeyShape_Get(key),
            WinUtil_GetDpiForWindowCompat(key), 2, slots);
        if (drawn == 2) {
            const POINT secondIcon{slots[1].left, slots[1].top};
            ok &= HitTestDisplayedIconOnButton(key, dst, secondIcon, picked, pickedRect, &clearPad)
                && !clearPad && picked.action == BindAction::Btn_Y && EqualRect(&pickedRect, &slots[1]);
        }
        ok &= !HitTestDisplayedIconOnButton(key, dst, {}, picked, pickedRect);
        ok &= HitTestDisplayedIconOnButton(key, dst, {}, picked, pickedRect, &clearPad)
            && clearPad && picked.action == BindAction::Btn_A;
        ok &= halljoy_remap_remove_size_v1(40, 70) == 5;
    }
    ok &= BindingActions_CommitDrop(0, BindAction::Btn_B, src, dst, false, false);
    ok &= GetBoundBadgePose(page, dst, 0, BindAction::Btn_B, size, firstEnd) &&
        GetBoundBadgePose(page, src, 0, BindAction::Btn_A, size, secondEnd);
    ok &= first.size > firstEnd.size && second.size < secondEnd.size;
    BindingLanding forward, reverse;
    ok &= forward.Start(BindingLandingOwner::Key, page, dst, 0, BindAction::Btn_B, first, size);
    ok &= reverse.Start(BindingLandingOwner::Swap, page, src, 0, BindAction::Btn_A, second, size);
    ok &= !forward.Advance(page, size, 0.016f, first) && !reverse.Advance(page, size, 0.016f, second);
    for (int i = 0; i < 28; ++i) {
        forward.Advance(page, size, 0.016f, first);
        reverse.Advance(page, size, 0.016f, second);
    }
    ok &= halljoy_remap_drag_landed(first, firstEnd) && halljoy_remap_drag_landed(second, secondEnd);
    forward.Finish(BindingLandingOwner::Key);
    reverse.Finish(BindingLandingOwner::Swap);
    Bindings_Apply(saved);
    Backend_SetVirtualGamepadsEnabled(padsEnabled);
    std::printf("SWAP_BADGE_SLOTS=%s\n", ok ? "PASS" : "FAIL");
    return ok;
}

static bool TestPreviewBoundsDuringResize()
{
    const HINSTANCE instance = GetModuleHandleW(nullptr);
    const HWND host = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
        0, 0, 1100, 720, nullptr, nullptr, instance, nullptr);
    if (!host) return false;

    const bool previousRustLayout = std::exchange(g_rustWindowLayoutEnabled, true);
    auto layout = std::make_shared<KeyboardLayoutSnapshot>();
    layout->keys = {{L"A", 4, 0, 0, 40}, {L"Enter", 40, 4, 900, 70, 90, -1, 25, 45}};
    SetPreviewLayout(layout);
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
    if (ok) {
        const int previousTab = g_activeSubTab;
        const bool previousMouse = g_mousePreviewTarget;
        const auto previousGlow = g_previewGlow;
        g_previewGlow = {};
        g_activeSubTab = static_cast<int>(SubPage::Mouse);
        g_mousePreviewTarget = false;
        RetargetPreviewGlow();
        ok &= g_previewGlow.target == HallJoyPreviewGlowNone;
        g_mousePreviewTarget = true;
        RetargetPreviewGlow();
        ok &= g_previewGlow.target == HallJoyPreviewGlowMouse;
        g_activeSubTab = static_cast<int>(SubPage::Keyboard);
        RetargetPreviewGlow();
        ok &= g_previewGlow.target == HallJoyPreviewGlowKeyboard;
        g_activeSubTab = previousTab;
        g_mousePreviewTarget = previousMouse;
        g_previewGlow = previousGlow;
    }
    if (ok)
    {
        setWidth(600);
        const RECT narrowCanvas = bounds(g_keyboardCanvas);
        const RECT narrowKey = bounds(enter);
        const RECT firstHousing = g_previewSurface.housing;
        ok &= firstHousing.left < narrowKey.left && firstHousing.right > narrowKey.right &&
            firstHousing.top < narrowKey.top && firstHousing.bottom > narrowKey.bottom;
        setWidth(1100);
        const RECT wideKey = bounds(enter);
        ok &= wideKey.bottom > narrowCanvas.bottom;
        ok &= TestSwapBadgeSlots(host);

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

    if (ok)
    {
        g_hSubTab = CreateWindowW(WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE,
            0, 0, 100, 100, host, nullptr, instance, nullptr);
        g_hProfileSelector = CreateWindowW(L"STATIC", L"", WS_CHILD,
            0, 0, 10, 10, host, nullptr, instance, nullptr);
        TCITEMW item{};
        item.mask = TCIF_TEXT;
        wchar_t label[] = L"Mouse";
        item.pszText = label;
        ok &= g_hSubTab && g_hProfileSelector && TabCtrl_InsertItem(g_hSubTab, 0, &item) == 0;
        unsigned tabSizes = 0;
        ok &= g_hSubTab && SetWindowSubclass(g_hSubTab, CountLayoutSizes, 1,
            reinterpret_cast<DWORD_PTR>(&tabSizes));
        ok &= g_mousePreviewFrames.Start(host, kMousePreviewTimer, 15);
        g_mousePreviewTarget = true;
        ok &= SyncMouseButtonsVisibility(host);
        ok &= g_mouseButtons.size() == std::size(kMouseSlotHids);
        for (HWND button : g_mouseButtons) {
            const RECT initial = bounds(button);
            ok &= button && !(GetWindowLongPtrW(button, GWL_STYLE) & WS_VISIBLE) && IsRectEmpty(&initial);
        }
        const auto checkCollapsedSlots = [&]() {
            g_mousePreviewProgress = 0.0f;
            LayoutMousePreviewFrame(host);
            RefreshCanvasKeys(host);
            ok &= g_canvasKeys.size() == g_canvasKeyboardKeyCount;
            ok &= g_mouseButtons.size() == std::size(kMouseSlotHids);
            for (size_t i = 0; i < g_mouseButtons.size(); ++i) {
                const size_t index = g_keyButtons.size() + i;
                ok &= !IsWindowVisible(g_mouseButtons[i]) && index < g_keyHits.size() && !g_keyHits[index].hid;
            }
        };
        checkCollapsedSlots();
        RECT firstTab{}, firstCanvas{}, firstProfile{};
        int firstBottom = 0;
        for (const float progress : {0.35f, 0.75f, 1.0f, 0.35f}) {
            g_mousePreviewProgress = progress;
            LayoutMousePreviewFrame(host);
            const auto body = g_previewSurface.mouse.body;
            const auto housing = g_previewSurface.housing;
            const auto view = bounds(g_keyboardCanvas);
            const auto tab = bounds(g_hSubTab);
            const auto profile = bounds(g_hProfileSelector);
            const int bottom = g_previewSurface.bottom;
            if (firstBottom == 0) {
                firstBottom = bottom;
                firstTab = tab;
                firstCanvas = view;
                firstProfile = profile;
                tabSizes = 0;
            } else {
                ok &= tab.top - firstTab.top == bottom - firstBottom;
                ok &= profile.top - firstProfile.top == tab.top - firstTab.top;
                ok &= tab.bottom - firstTab.bottom == tab.top - firstTab.top;
                ok &= tabSizes == 0 && EqualRect(&view, &firstCanvas);
            }
            ok &= IsWindowVisible(g_hProfileSelector) && tab.top > bottom;
            ok &= g_mouseButtons.size() == std::size(kMouseSlotHids);
            ok &= body.left > housing.right && body.bottom <= view.bottom && body.right <= view.right;
            ok &= !IsRectEmpty(&body);
            if (g_keyHits.size() != g_keyButtons.size() + g_mouseButtons.size()) {
                ok = false;
                break;
            }
            RefreshCanvasKeys(host);
            ok &= g_canvasKeys.size() == g_canvasKeyboardKeyCount + std::size(kMouseSlotHids);
            for (size_t i = 0; i < g_mouseButtons.size(); ++i) {
                const RECT button = bounds(g_mouseButtons[i]);
                ok &= IsWindowVisible(g_mouseButtons[i]) && !IsRectEmpty(&button);
                ok &= g_keyHits[g_keyButtons.size() + i].hid == kMouseSlotHids[i];
                ok &= EqualRect(&button, &g_previewSurface.mouse.slots[i]) != FALSE;
                ok &= EqualRect(&button, &g_keyHits[g_keyButtons.size() + i].bounds) != FALSE;
            }
        }
        checkCollapsedSlots();
        g_mousePreviewFrames.Stop();
        g_mousePreviewTarget = false;
        g_mousePreviewProgress = 0.0f;
        LayoutMousePreviewFrame(host);
        ok &= g_mouseButtons.empty() && g_keyHits.size() == g_keyButtons.size();
        ok &= IsRectEmpty(&g_previewSurface.mouse.body) != FALSE;
        const auto finalTab = bounds(g_hSubTab);
        const auto finalProfile = bounds(g_hProfileSelector);
        ok &= finalTab.top - firstTab.top == g_previewSurface.bottom - firstBottom;
        ok &= finalProfile.top - firstProfile.top == finalTab.top - firstTab.top;
        g_hProfileSelector = nullptr;
        g_hSubTab = nullptr;
        g_haveSubPageBounds = false;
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

static void SuppressAnimatingBinding(uint16_t hid)
{
    KeyboardRender_ClearSuppressedBinding();
    if (!hid) return;
    if (g_kdrag.dragging && hid == g_kdrag.srcHid)
    {
        const bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
#if defined(HALLJOY_RUST_MAPPING)
        if (halljoy_remap_hide_source_v1(static_cast<unsigned>(g_kdrag.action), ctrl))
#else
        if (!(ctrl && IsButtonAction(g_kdrag.action)))
#endif
            KeyboardRender_SetSuppressedBinding(hid, g_kdrag.srcPadIndex, g_kdrag.action);
    }
}

// Returns true when the key's displayed analog value changed since it was last drawn.
static bool DrawCanvasButton(ID2D1RenderTarget* rt, const CanvasKey& cached, DWORD now)
{
    const uint16_t hid = cached.hid;
    const auto depth = BackendUI_GetAnalogDepth(hid);
    bool valueChanged = false;
    if (halljoy::keycode::IsSupported(hid) && g_canvasDrawnDepth[hid] != depth)
    {
        valueChanged = g_canvasDrawnDepth[hid] >= 0.0f;
        g_canvasDrawnDepth[hid] = depth;
    }
    SuppressAnimatingBinding(hid);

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
    key.dropHover = KeyboardRender_DropHoverAlpha(hid, now);
    key.mouseSlot = MousePreviewUsesShell() && MouseBind_IsPseudoHid(hid);
    key.v01 = depth;
    KeyboardRender_DrawKeyD2D(rt, key, now);
    KeyboardRender_ClearSuppressedBinding();
    return valueChanged;
}

// Whole keyboard view in page coordinates: background, mouse panel, keys.
static bool PaintKeyboardCanvas(HWND canvas, ID2D1RenderTarget* rt, void*)
{
    const DWORD now = KeyboardRender_AnimationTick();
    HWND page = GetParent(canvas);
    // LayoutKeyboardCanvas anchors this canvas to the page origin.
    const COLORREF bg = UiTheme::Color_PanelBg();
    rt->Clear(D2D1::ColorF(GetRValue(bg) / 255.0f, GetGValue(bg) / 255.0f, GetBValue(bg) / 255.0f));

    const bool shared = MousePreviewUsesShell();
    bool glowAnimating = false;
#if defined(HALLJOY_RUST_MAPPING)
    const auto glow = halljoy_preview_glow_sample_v1(&g_previewGlow, now);
    if (shared) {
        glowAnimating = glow.animating &&
            (!IsRectEmpty(&g_previewSurface.housing) || !IsRectEmpty(&g_previewSurface.mouse.body));
        KeyboardRender_DrawHousingD2D(rt, g_previewSurface.housing,
            static_cast<float>(S(page, 5)) * g_previewSurface.metrics.transform.scale, glow.keyboard);
    }
#endif
    if (!shared && g_mouseSlotsVisible && !g_mouseButtons.empty())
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
        const auto mouseKeys = shared ? g_canvasKeys.begin() + g_canvasKeyboardKeyCount : g_canvasKeys.end();
        for (auto key = g_canvasKeys.begin(); key != mouseKeys; ++key)
            valuesChanged |= DrawCanvasButton(rt, *key, now);
#if defined(HALLJOY_RUST_MAPPING)
        if (shared && g_mousePreviewProgress > 0.0f && !IsRectEmpty(&g_previewSurface.mouse.body)) {
            const bool layered = g_mousePreviewProgress < 1.0f && KeyboardRender_PushMouseLayerD2D(
                rt, g_previewSurface.mouse.body, g_mousePreviewProgress, glow.mouse > 0.0f);
            if (layered || g_mousePreviewProgress >= 0.5f) {
                KeyboardRender_DrawMouseShellD2D(rt, g_previewSurface.mouse.body, glow.mouse);
                for (auto key = mouseKeys; key != g_canvasKeys.end(); ++key)
                    valuesChanged |= DrawCanvasButton(rt, *key, now);
            }
            if (layered) rt->PopLayer();
        }
#endif
        if (valuesChanged) g_canvasLastValueChange = now;
    }
    // Keep drawing at display rate while values move (and shortly after, so a
    // pause between two mouse moves does not drop back to timer pacing).
    const bool liveValues = g_canvasLastValueChange != 0 &&
        now - g_canvasLastValueChange < kCanvasLiveHoldMs;
    return glowAnimating || KeyboardRender_AnyAnimationActive(now) || liveValues;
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
        UiApplyTabLocaleFont(g_hSubTab, g_nativeSubTabFont, WinUtil_GetDpiForWindowCompat(g_hSubTab));
        for (int i = 0; g_hSubTab && i < TabCtrl_GetItemCount(g_hSubTab); ++i) {
            if (const auto* entry = SubPageTabAt(i)) {
                auto item = SubPageTabItem(*entry);
                TabCtrl_SetItem(g_hSubTab, i, &item);
            }
        }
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
#if defined(HALLJOY_RUST_MAPPING)
        if (!g_keyboardCanvas && g_rustWindowLayoutEnabled) {
            KeyboardViewMetrics metrics{};
            ComputeKeyboardViewMetrics(hWnd, metrics);
            const RECT box = metrics.surface.housing;
            if (!IsRectEmpty(&box)) {
                HGDIOBJ oldPen = SelectObject(hdc, GetStockObject(DC_PEN));
                HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                SetDCPenColor(hdc, UiTheme::Color_Border());
                const int radius = std::max(1, static_cast<int>(std::lround(S(hWnd, 10) * metrics.scale)));
                RoundRect(hdc, box.left, box.top, box.right, box.bottom, radius, radius);
                SelectObject(hdc, oldBrush);
                SelectObject(hdc, oldPen);
            }
        }
#endif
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
#if defined(HALLJOY_RUST_MAPPING)
        g_previewGlow = {};
        halljoy_mouse_visibility_v1(&g_mouseMotion, 0, MouseSlotsShouldBeVisible(), true);
#endif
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

        for (const auto& entry : kSubPageTabs) {
            if (!SubPageHasTab(entry.page, false)) continue;
            auto item = SubPageTabItem(entry);
            TabCtrl_InsertItem(g_hSubTab, TabCtrl_GetItemCount(g_hSubTab), &item);
        }

        if (kProfilesPageEnabled)
        {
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

    case WM_SHOWWINDOW:
        if (wParam) RequestKeyboardCanvasFrame();
        break;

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
#if defined(HALLJOY_RUST_MAPPING)
        if (g_mousePreviewFrames.Running()) {
            g_mousePreviewViewport.anchorBottom = -1;
            MoveMousePreviewViewport(hWnd);
        } else
#endif
            ResizeSubUi(hWnd);
        RequestKeyboardCanvasFrame();
        InvalidateRect(hWnd, nullptr, FALSE);
        return 0;
    }

    case WM_APP_MOUSE_SETTINGS_CHANGED:
    case WM_APP_SYNC_MOUSE_SLOTS:
    {
#if defined(HALLJOY_RUST_MAPPING)
        if (MousePreviewUsesShell()) {
            UpdateMousePreviewTarget(hWnd);
        } else
#endif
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
            const int index = SubPageTabIndex(SubPage::Midi);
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
#if defined(HALLJOY_RUST_MAPPING)
        if (wParam == kMousePreviewTimer) {
            TickMousePreview(hWnd);
            return 0;
        }
#endif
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
        if (!HallJoyUiVisible(hWnd)) {
            if (wParam == KEYDRAG_TIMER_ID) {
                SwapFly_Stop();
                KeyDrag_Stop();
            }
            if (wParam == KEYDELETE_TIMER_ID) KeyDel_Stop();
            return 0;
        }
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
        return 0;

    case WM_LBUTTONUP:
        if (g_kdrag.dragging)
        {
            if (g_kdrag.profileRevision != halljoy::profile_runtime::revision.load(std::memory_order_acquire))
            {
                KeyDrag_Stop();
                return 0;
            }

            POINT point{static_cast<short>(LOWORD(lParam)), static_cast<short>(HIWORD(lParam))};
            if (!ClientToScreen(hWnd, &point))
            {
                KeyDrag_Stop();
                return 0;
            }
            uint16_t dst = 0;
            RECT targetRect{};
            KeyDrag_TryPickTargetKey(hWnd, point, dst, targetRect);

            const uint16_t src = g_kdrag.srcHid;
            const int pad = std::clamp(g_kdrag.srcPadIndex, 0, 3);
            const BindAction action = g_kdrag.action;
            const bool copy = (wParam & MK_CONTROL) != 0;
            const bool append = (wParam & MK_SHIFT) != 0;

            BindAction targetAction{};
            using Drop = HallJoyRemapDropOperation;
            const auto plan = PlanKeyBindingDrop(src, dst, pad, action, copy, append, targetAction);

            if (plan.operation == Drop::Cancel)
            {
                KeyDrag_Stop();
                return 0;
            }
            // Capture the replaced badge before the assignments are exchanged.
            HallJoyRemapDragPose swapOrigin{};
            const bool hasSwapOrigin = plan.operation == Drop::Swap &&
                GetBoundBadgePose(hWnd, dst, pad, targetAction, g_kdrag.ghostW, swapOrigin);
#if defined(HALLJOY_RUST_MAPPING)
            if (!BindingActions_CommitDrop(pad, action, src, dst, copy, append)) {
                KeyDrag_Stop();
                return 0;
            }
#else
            if (plan.remove_source)
                BindingActions_RemoveFromPad(pad, action, src);
            switch (plan.operation)
            {
            case Drop::Replace:
                BindingActions_ApplyForPad(pad, action, dst);
                break;
            case Drop::ClearAndAppend:
                Bindings_ClearHidForPad(pad, dst);
                [[fallthrough]];
            case Drop::Append:
                BindingActions_AppendForPad(pad, action, dst);
                break;
            case Drop::Swap:
                BindingActions_RemoveFromPad(pad, targetAction, dst);
                BindingActions_AppendForPad(pad, action, dst);
                BindingActions_AppendForPad(pad, targetAction, src);
                break;
            default:
                break;
            }

#endif
            // The assignment takes effect on release. The moving glyph owns its badge until arrival.
            const HallJoyRemapDragPose released{g_kdrag.gx, g_kdrag.gy, g_kdrag.glyphSize, g_kdrag.glyphPadding};
            const bool landing = dst && plan.operation != Drop::Remove &&
                g_kdrag.landing.Start(BindingLandingOwner::Key, hWnd, dst, pad, action, released, g_kdrag.ghostW);
            if (hasSwapOrigin)
                SwapFly_Start(hWnd, src, targetAction, pad, swapOrigin, g_kdrag.ghostW);
            if (landing || g_swapfly.landing.hid)
                g_kdrag.lastFrameTime = halljoy::display_pacer::NowSeconds();
            if (!dst) {
                KeyDrag_BeginShrinkOut();
            } else if (landing) {
                g_kdrag.dragging = false;
                KeyboardUI_SetDragHoverHid(0);
                if (GetCapture() == hWnd) ReleaseCapture();
            } else {
                KeyDrag_Stop();
            }
            InvalidateKeyByHid(src);
            InvalidateKeyByHid(dst);
            KeyboardUI_QueueBindingSave(hWnd);
        }
        return 0;

    case WM_CANCELMODE:
    case WM_CAPTURECHANGED:
        // Capture is deliberately released for the shrink animation.
        if (g_kdrag.dragging)
            KeyDrag_Stop();
        return 0;

    case WM_KEYDOWN:
        if (wParam == VK_ESCAPE)
        {
            // cancel any drag or shrink
            KeyDrag_Stop();
            SwapFly_Stop();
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
        RequestKeyboardCanvasFrame();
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
            const int index = SubPageTabIndex(SubPage::Profiles);
            TabCtrl_SetCurSel(g_hSubTab, index);
            ShowSubPage(index, true);
        }
        return 0;

    case WM_APP_KEYBOARD_LAYOUT_CHANGED:
        halljoy::tab_transition::InvalidateCache();
        if (g_hPageGlobal) PostMessageW(g_hPageGlobal, WM_APP_KEYBOARD_LAYOUT_CHANGED, 0, 0);
        if (wParam==KeyboardLayoutChange_StatusOnly) return 0;
        // Rebuild visible keyboard immediately when layout preset changes from subpages.
        KeyDrag_Stop();
        if (g_kdel.running) KeyDel_Stop();
        SwapFly_Stop();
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

                SuppressAnimatingBinding(hid);

                // Selection highlight only in Configuration tab
                bool sel = (g_activeSubTab == 1 && hid != 0 && hid == g_selectedHid);
                KeyboardRender_DrawKey(dis, renderHid, sel, -1.0f);
                KeyboardRender_ClearSuppressedBinding();

                return TRUE;
            }
        }
        return FALSE;
    }

    case WM_DESTROY:
#if defined(HALLJOY_RUST_MAPPING)
        g_mousePreviewFrames.Stop();
        g_mousePreviewViewport = {};
        g_previewSurface = {};
        g_previewGlow = {};
#endif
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

        SwapFly_Stop();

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
