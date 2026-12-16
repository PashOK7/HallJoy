#pragma once
#include "midi_output.h"
#include "custom_page_controls.h"
#include "gamepad_render.h"
#include "ui_theme.h"
#include "ui_language.h"
#include "win_util.h"
#include <algorithm>
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_tester_view.h"
#endif

inline int MidiTester_Height(HWND window, const MidiTelemetry& telemetry) {
#if defined(HALLJOY_RUST_MAPPING)
    RECT card{};
    GetClientRect(window, &card);
    InflateRect(&card, -WinUtil_ScalePx(window, 12), 0);
    return halljoy_tester_midi_v1(&card, WinUtil_GetDpiForWindowCompat(window), telemetry.generatedActive).height;
#else
    const int rows = std::min<unsigned>(8, telemetry.generatedActive);
    return WinUtil_ScalePx(window, 236 + std::max(1, rows) * 36);
#endif
}
inline void MidiTester_Draw(HWND window, HDC dc, const RECT& card, const MidiTelemetry& telemetry) {
    auto scale = [&](int px) { return WinUtil_ScalePx(window, px); };
    Gdiplus::Graphics graphics(dc);
    graphics.SetSmoothingMode(Gdiplus::SmoothingModeHighQuality);
    CustomPage_DrawRoundRect(graphics, card, UiTheme::Color_ControlBg(), UiTheme::Color_Border(), (float)scale(8));
#if defined(HALLJOY_RUST_MAPPING)
    const auto view = halljoy_tester_midi_v1(&card, WinUtil_GetDpiForWindowCompat(window), telemetry.generatedActive);
    unsigned lineIndex = 0;
    auto line = [&](const std::wstring& text, COLORREF color = UiTheme::Color_Text()) {
        RECT rect = lineIndex < _countof(view.lines) ? view.lines[lineIndex++] : view.footer;
        CustomPage_DrawText(dc, text.c_str(), rect, color, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    };
#else
    const int x = card.left + scale(10), right = card.right - scale(10);
    int y = card.top + scale(8);
    auto line = [&](const std::wstring& text, COLORREF color = UiTheme::Color_Text()) {
        RECT rect{x, y, right, y + scale(18)};
        CustomPage_DrawText(dc, text.c_str(), rect, color, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        y += scale(20);
    };
#endif
    line(UiText(L"MIDI Tester"));
    line(MidiOutput_Status(), UiTheme::Color_TextMuted());
    line(UiCompose(L"Active notes: {0} computed, {1} sent. Messages sent: {2}",
        {std::to_wstring(telemetry.generatedActive), std::to_wstring(telemetry.sentActive),
         std::to_wstring(telemetry.sentMessages)}));
    auto lastText = [](unsigned packed) {
        if (!(packed & 4095)) return std::wstring(UiText(L"No note"));
        const unsigned address = (packed & 4095) - 1;
        return UiCompose(L"{0} (#{1}, channel {2}), velocity {3}",
            {halljoy::midi::NoteName(address % 128), std::to_wstring(address % 128),
             std::to_wstring(address / 128 + 1), std::to_wstring(packed >> 12)});
    };
    line(UiCompose(L"Last computed: {0}", {lastText(telemetry.lastGenerated)}));
    line(UiCompose(L"Last sent: {0}", {lastText(telemetry.lastSent)}));
    line(UiCompose(L"Send errors: {0}, queue resets: {1}",
        {std::to_wstring(telemetry.sendErrors), std::to_wstring(telemetry.overflows + telemetry.queueExpirations)}),
        UiTheme::Color_TextMuted());
    const auto quality = telemetry.touch.quality;
    if (quality >= halljoy::midi::TouchQuality::SparseInterval) {
        line(UiCompose(L"Velocity {0}", {std::to_wstring(telemetry.touch.velocity)}), UiTheme::Color_TextMuted());
    } else {
        const wchar_t* qualityText = UiText(
            quality == halljoy::midi::TouchQuality::CapturedMotion ? L"captured motion" :
            quality == halljoy::midi::TouchQuality::SnapshotMotion ? L"snapshot motion" : L"no attack");
        line(UiCompose(L"Touch: {0}, speed {1} travels/s, interval {2} ms",
            {qualityText, std::to_wstring(telemetry.touch.speedMilli / 1000.0),
             std::to_wstring(telemetry.touch.intervalUs / 1000.0)}), UiTheme::Color_TextMuted());
    }
    line(UiCompose(L"Input history: {0} samples, {1} loss resets, {2} invalid",
        {std::to_wstring(telemetry.historySamples), std::to_wstring(telemetry.historyLosses),
         std::to_wstring(telemetry.invalidObservations)}), UiTheme::Color_TextMuted());
    line(UiCompose(L"MIDI queue: peak {0} ms, expired {1}, pressure updates merged {2}",
        {std::to_wstring(telemetry.maximumQueueAgeMs),std::to_wstring(telemetry.queueExpirations),
         std::to_wstring(telemetry.coalescedPressure)}), UiTheme::Color_TextMuted());
    unsigned shown = 0;
#if defined(HALLJOY_RUST_MAPPING)
    static_assert(sizeof(halljoy::midi::Note) == 2 && halljoy::midi::kAddressCount == 2048);
    const auto notes = halljoy_tester_notes_v1(telemetry.generated.data(), telemetry.sent.data(), telemetry.generatedActive);
    for (; shown < std::min<unsigned>(notes.count, _countof(notes.rows)); ++shown) {
        const auto& note = notes.rows[shown];
        const unsigned address = note.address;
        const bool sent = note.sent != 0;
        const auto& row = view.rows[shown];
        RECT label = row.label;
#else
    y += scale(6);
    for (unsigned address = 0; address < halljoy::midi::kAddressCount && shown < 8; ++address) {
        const auto note = telemetry.generated[address];
        if (!note.velocity) continue;
        const bool sent = telemetry.sent[address].velocity != 0;
        RECT label{x, y, x + scale(178), y + scale(18)};
#endif
        const auto text = UiCompose(L"{0}, ch. {1}, {2}",
            {halljoy::midi::NoteName(address % 128), std::to_wstring(address / 128 + 1),
             UiText(sent ? L"sent" : L"monitor / pending")});
        CustomPage_DrawText(dc, text.c_str(), label, UiTheme::Color_Text(), DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
#if defined(HALLJOY_RUST_MAPPING)
        GamepadRender_DrawTriggerBar01(dc, row.velocity, note.velocity_fill);
        GamepadRender_DrawTriggerBar01(dc, row.pressure, note.pressure_fill);
        RECT values = row.values;
#else
        const int left = std::min(right - scale(40), x + scale(180));
        const int width = std::max(scale(20), (right - left - scale(10)) / 2);
        RECT velocity{left, y, left + width, y + scale(14)};
        RECT pressure{left + width + scale(8), y, right, y + scale(14)};
        GamepadRender_DrawTriggerBar01(dc, velocity, static_cast<std::uint8_t>((note.velocity * 255u + 63) / 127));
        GamepadRender_DrawTriggerBar01(dc, pressure, static_cast<std::uint8_t>((note.pressure * 255u + 63) / 127));
        RECT values{left, y + scale(15), right, y + scale(32)};
#endif
        const auto numbers = UiCompose(L"Velocity {0}, depth / aftertouch {1}", {std::to_wstring(note.velocity), std::to_wstring(note.pressure)});
        CustomPage_DrawText(dc, numbers.c_str(), values, UiTheme::Color_TextMuted(), DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
#if !defined(HALLJOY_RUST_MAPPING)
        y += scale(36); ++shown;
#endif
    }
    if (!shown) line(UiText(L"Press a bound key to test notes, velocity and depth."), UiTheme::Color_TextMuted());
    if (telemetry.generatedActive > shown) line(UiCompose(L"Additional held notes: {0}", {std::to_wstring(telemetry.generatedActive - shown)}), UiTheme::Color_TextMuted());
}
