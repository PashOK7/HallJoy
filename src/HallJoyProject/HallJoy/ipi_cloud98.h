#pragma once
#include <string_view>
namespace halljoy::cloud98 {
inline constexpr bool Exact(unsigned vid, unsigned pid, std::wstring_view uppercase) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
    return vid==0x1c4f && pid==0xee88 && uppercase==L"CLOUD98 KEYBOARD";
#else
    return false;
#endif
}
}
