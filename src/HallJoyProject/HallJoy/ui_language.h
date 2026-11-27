#pragma once
#include <atomic>
#include <cstddef>
#include <initializer_list>
#include <optional>
#include <string>
#include <string_view>

// Presentation only. Never translate persistence keys, device identities,
// filenames, key legends or user-created names through this catalog.
namespace halljoy::ui_language {
enum class Language : unsigned { English, Korean, Japanese, Russian, Spanish, Italian, French, German, Chinese, Count };
struct LanguageInfo { const wchar_t* code; const wchar_t* name; };
inline constexpr LanguageInfo languages[] = {
    {L"en", L"English"}, {L"ko", L"한국어"}, {L"ja", L"日本語"},
    {L"ru", L"Русский"}, {L"es", L"Español"}, {L"it", L"Italiano"},
    {L"fr", L"Français"}, {L"de", L"Deutsch"}, {L"zh-CN", L"简体中文"}
};
inline constexpr unsigned count = static_cast<unsigned>(Language::Count);
static_assert(sizeof(languages) / sizeof(languages[0]) == count);
struct Translation { const wchar_t* text[count]; };
inline constexpr Translation catalog[] = {
#include "ui_translations.inc"
};
inline std::atomic<unsigned> current{0};
inline std::atomic<unsigned> revision{0};
inline Language Get() noexcept { return static_cast<Language>(current.load()); }
inline Language Parse(std::wstring_view code) noexcept {
    for (unsigned i = 0; i < count; ++i) if (code == languages[i].code) return static_cast<Language>(i);
    return Language::English;
}
inline const wchar_t* Code() noexcept { return languages[static_cast<unsigned>(Get())].code; }
inline bool Set(Language language) noexcept {
    const auto index = static_cast<unsigned>(language);
    if (index >= count) return false;
    if (current.exchange(index) != index) ++revision;
    return true;
}
inline const wchar_t* Text(const wchar_t* english) noexcept {
    if (!english) return L"";
    const auto index = static_cast<unsigned>(Get());
    if (index == 0 || !*english) return english;
    for (const auto& row : catalog)
        if (std::wstring_view(row.text[0]) == english)
            return row.text[index] && *row.text[index] ? row.text[index] : english;
    return english;
}
} // namespace halljoy::ui_language

inline const wchar_t* UiText(const wchar_t* english) noexcept {
    return halljoy::ui_language::Text(english);
}

inline std::wstring UiCompose(const wchar_t* english, std::initializer_list<std::wstring_view> values) {
    const std::wstring_view pattern = UiText(english);
    std::wstring result;
    for (std::size_t pos = 0; pos < pattern.size(); ++pos) {
        if (pattern[pos] == L'{' && pos + 2 < pattern.size() && pattern[pos + 2] == L'}' &&
            pattern[pos + 1] >= L'0' && pattern[pos + 1] <= L'9') {
            const auto index = static_cast<std::size_t>(pattern[pos + 1] - L'0');
            if (index < values.size()) {
                result.append(values.begin()[index]);
                pos += 2;
                continue;
            }
        }
        result.push_back(pattern[pos]);
    }
    return result;
}

// Store a message key and its original value when feedback survives a repaint.
class UiMessage {
public:
    UiMessage() = default;
    explicit UiMessage(const wchar_t* key) : key_(key) {}
    UiMessage(const wchar_t* key, std::wstring_view value)
        : key_(key), value_(value) {}

    bool empty() const noexcept { return !key_ || !*key_; }

    std::wstring Resolve() const {
        return value_ ? UiCompose(key_, {*value_}) : std::wstring(UiText(key_));
    }

private:
    const wchar_t* key_ = nullptr;
    std::optional<std::wstring> value_;
};
