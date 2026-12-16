#pragma once
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <algorithm>
#include <array>
#include <map>
#include <mutex>
#include <tuple>
#include "ui_language.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_ui_caption.h"

struct UiCaptionFont {
    int32_t em = 0;
    int32_t weight = 0;

    explicit operator bool() const { return em != 0; }
};

// Keep the actual Windows fallback for bitmap, linked, or explicitly styled fonts.
inline UiCaptionFont UiRustCaptionFont(HDC dc) {
    LOGFONTW spec{};
    const auto selected = GetCurrentObject(dc, OBJ_FONT);
    if (!selected || !GetObjectW(selected, sizeof(spec), &spec) ||
        spec.lfHeight >= 0 || spec.lfWidth != 0 || spec.lfItalic || spec.lfUnderline ||
        spec.lfStrikeOut || spec.lfEscapement != 0 || spec.lfOrientation != 0 ||
        (spec.lfWeight != FW_NORMAL && spec.lfWeight != FW_BOLD)) return {};
    wchar_t family[LF_FACESIZE]{};
    if (!GetTextFaceW(dc, ARRAYSIZE(family), family) || wcscmp(family, L"Segoe UI") != 0)
        return {};
    return {-spec.lfHeight, spec.lfWeight};
}
#endif

// Only request system-installed fonts by name. Never embed, copy or download
// Windows font files. See docs/development/INTERFACE_LANGUAGES.md.
inline bool UiUsesLocaleFont() {
    using namespace halljoy::ui_language;
    const auto language = Get();
    return language == Language::Russian || language == Language::Korean ||
        language == Language::Japanese || language == Language::Chinese;
}
inline const wchar_t* UiFontFamily() {
    using namespace halljoy::ui_language;
    if (Get() == Language::Russian) return L"Segoe UI";
    static const wchar_t* names[] = {L"Malgun Gothic", L"Yu Gothic UI", L"Microsoft YaHei UI"};
    static const auto installed = [] {
        std::array<bool, 3> found{};
        HDC dc = GetDC(nullptr);
        if (!dc) return found;
        for (unsigned i = 0; i < found.size(); ++i) {
            LOGFONTW query{}; query.lfCharSet = DEFAULT_CHARSET;
            wcscpy_s(query.lfFaceName, names[i]);
            bool exists = false;
            EnumFontFamiliesExW(dc, &query, [](const LOGFONTW*, const TEXTMETRICW*, DWORD, LPARAM p) -> int {
                *reinterpret_cast<bool*>(p) = true; return 0;
            }, reinterpret_cast<LPARAM>(&exists), 0);
            found[i] = exists;
        }
        ReleaseDC(nullptr, dc);
        return found;
    }();
    const int i = Get() == Language::Korean ? 0 : Get() == Language::Japanese ? 1 : Get() == Language::Chinese ? 2 : -1;
    return i >= 0 && installed[i] ? names[i] : L"Segoe UI";
}
inline HFONT UiLocaleFont(HFONT original, unsigned dpi = 96) {
    if (!original) original = static_cast<HFONT>(GetStockObject(SYSTEM_FONT));
    if (!UiUsesLocaleFont()) return original;
    LOGFONTW font{};
    if (!GetObjectW(original, sizeof(font), &font)) return original;
    // Positive stock-font heights include internal leading; use a readable
    // 13-pixel character height at 96 DPI. Preserve explicit heading sizes.
    const int height = font.lfHeight < 0 ? std::max(static_cast<int>(-font.lfHeight), MulDiv(13, dpi, 96)) : MulDiv(13, dpi, 96);
    using Key = std::tuple<int, LONG, BYTE, unsigned>;
    struct Cache {
        std::mutex mutex;
        std::map<Key, HFONT> fonts;
        ~Cache() { for (auto& entry : fonts) DeleteObject(entry.second); }
    };
    static Cache cache;
    std::lock_guard<std::mutex> guard(cache.mutex);
    const Key key{height, font.lfWeight, font.lfItalic, static_cast<unsigned>(halljoy::ui_language::Get())};
    if (auto it = cache.fonts.find(key); it != cache.fonts.end()) return it->second;
    HFONT result = CreateFontW(-height, 0, 0, 0, font.lfWeight, font.lfItalic, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
        DEFAULT_PITCH | FF_DONTCARE, UiFontFamily());
    if (!result) return original;
    cache.fonts.emplace(key, result);
    return result;
}

inline void UiApplyTabLocaleFont(HWND tab, HFONT nativeFont, unsigned dpi) {
    if (!tab) return;
    const HFONT font = UiUsesLocaleFont() ? UiLocaleFont(nullptr, dpi) : nativeFont;
    const auto current = reinterpret_cast<HFONT>(SendMessageW(tab, WM_GETFONT, 0, 0));
    if (font != current)
        SendMessageW(tab, WM_SETFONT, reinterpret_cast<WPARAM>(font), FALSE);
}
