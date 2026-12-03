#pragma once

#include <cstddef>
#include <cstdint>

namespace halljoy::hid_claims {
enum class Operation : std::uint32_t { Claim = 1, Replace, Release };
extern "C" void halljoy_hid_claims_reset_v1() noexcept;
extern "C" std::uint8_t halljoy_hid_claims_owner_v1(const wchar_t*, std::size_t) noexcept;
extern "C" bool halljoy_hid_claims_has_v1(std::uint8_t) noexcept;
extern "C" bool halljoy_hid_claims_update_v1(
    std::uint32_t, std::uint8_t, const wchar_t*, std::size_t, const wchar_t*, std::size_t) noexcept;
}
