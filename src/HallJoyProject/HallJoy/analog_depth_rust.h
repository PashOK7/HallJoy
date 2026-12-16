#pragma once
#include <cstdint>

#if defined(HALLJOY_RUST_MAPPING)
extern "C" float halljoy_depth_ratio(std::uint32_t raw, std::uint32_t full);
extern "C" float calibrated_depth(std::uint32_t raw, std::uint16_t low, std::uint16_t high);
#else
#include <algorithm>
inline float halljoy_depth_ratio(std::uint32_t raw, std::uint32_t full) noexcept {
    return full ? static_cast<float>(std::min(raw, full)) / static_cast<float>(full) : 0.0f;
}
inline float calibrated_depth(std::uint32_t raw, std::uint16_t low, std::uint16_t high) noexcept {
    return high > low && raw > low ? halljoy_depth_ratio(raw - low, high - low) : 0.0f;
}
#endif
