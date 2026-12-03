#include "ui_language.h"
#include <cassert>
#include <cwchar>
#include <iostream>
#include <set>
#include <string>
#include <vector>

static std::vector<std::wstring> Formats(const wchar_t* text) {
    std::vector<std::wstring> result;
    for (const wchar_t* p = text; *p; ++p) {
        if (*p != L'%') continue;
        const wchar_t* start = p++;
        if (*p == L'%') continue;
        while (*p && !std::wcschr(L"diuoxXfFeEgGaAcspn", *p)) ++p;
        assert(*p && *p != L'n');
        result.emplace_back(start, p + 1);
    }
    return result;
}
int main() {
    using namespace halljoy::ui_language;
    assert(Get() == Language::English && std::wstring(Code()) == L"en");
    const wchar_t* expected[] = {L"en", L"ko", L"ja", L"ru", L"es", L"it", L"fr", L"de", L"zh-CN"};
    static_assert(count == 9);
    for (unsigned i = 0; i < count; ++i) {
        assert(Parse(expected[i]) == static_cast<Language>(i));
        assert(Set(Parse(expected[i])) && std::wstring(Code()) == expected[i]);
        assert(languages[i].name && *languages[i].name);
        const wchar_t* identity = L"GamaKay TK75 HE V2 ISO UK";
        assert(UiText(identity) == identity); // Unknown text is preserved verbatim.
        assert(std::wstring(UiText(nullptr)).empty());
    }
    const wchar_t* fallback = L"When no game is in focus";
    Set(Language::English);
    const UiMessage existingError(
        L"Could not read profile '{0}'. The previous profile is still active.", L"Default {1}");
    const auto englishError = existingError.Resolve();
    const UiMessage clipboardError(L"Clipboard is busy. Please try again.");
    const auto englishClipboardError = clipboardError.Resolve();
    constexpr const wchar_t* localizedLabels[] = {
        L"Choose brand", L"Choose model", L"Same as main layout", L"+ Create New Layout...",
        L"Save changes to this layout?", L"ViGEmBus is required for the virtual Xbox controller",
        L"HallJoy - Paused", L"Saving the support log timed out. Please try again."
    };
    for (unsigned n = 1; n < count; ++n) {
        Set(static_cast<Language>(n));
        assert(std::wstring_view(UiText(fallback)) != fallback);
        for (const auto* label : localizedLabels)
            assert(std::wstring_view(UiText(label)) != label);
        assert(clipboardError.Resolve() != englishClipboardError);
        auto formatted = UiCompose(L"Window title contains “{0}”", {L"User title {1}"});
        assert(formatted.find(L"User title {1}") != std::wstring::npos);
        assert(formatted.find(L"{0}") == std::wstring::npos);
        const auto missingProfile = existingError.Resolve();
        assert(missingProfile != englishError);
        assert(missingProfile.find(L"Default {1}") != std::wstring::npos);
        assert(missingProfile.find(L"{0}") == std::wstring::npos);
        assert(missingProfile.find(L"The previous profile is still active.") == std::wstring::npos);
        assert(std::wstring_view(UiText(L"Default")) == L"Default");
        assert(std::wstring_view(UiText(L"Port is already in use")) != L"Port is already in use");
        const std::wstring_view nativeStatus = UiText(
            L"Apex Pro Mini Wireless: waiting for USB firmware 3.24.1 and live sensors");
        assert(nativeStatus.find(L"Apex Pro Mini Wireless") == 0);
        assert(nativeStatus.find(L"3.24.1") != std::wstring_view::npos);
        assert(nativeStatus.find(L"waiting for USB firmware") == std::wstring_view::npos);
        assert(std::wstring_view(UiText(L"Analog input: no analog source connected")) !=
            L"Analog input: no analog source connected");
    }
    Set(Language::Russian);
    assert(std::wstring(UiText(L"Language")) == L"Язык");
    assert(std::wstring(UiText(L"Global settings")) == L"Общие настройки");
    assert(std::wstring(UiText(L"Help.Curve")).find(L"глубина") != std::wstring::npos);
    Set(Language::Japanese);
    assert(std::wstring(UiText(L"Language")) == L"言語");
    Set(Language::English);
    const auto before = revision.load();
    assert(Set(Language::English) && revision.load() == before);
    assert(!Set(static_cast<Language>(999)) && Get() == Language::English);
    assert(Parse(L"unknown") == Language::English && Parse(L"") == Language::English);
    assert(std::wstring(UiText(L"Global settings")) == L"Global settings");
    std::set<std::wstring> keys;
    for (const auto& row : catalog) {
        assert(row.text[0] && *row.text[0] && keys.insert(row.text[0]).second);
        const auto expectedFormats = Formats(row.text[0]);
        for (unsigned i = 1; i < count; ++i) {
            assert(row.text[i] && *row.text[i]);
            assert(Formats(row.text[i]) == expectedFormats);
        }
    }
    std::cout << "ui language: nine locales, fallback, refresh revision, catalog completeness and format contracts passed ("
              << keys.size() << " messages)\n";
}
