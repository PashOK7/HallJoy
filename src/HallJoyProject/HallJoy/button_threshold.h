#pragma once
#include <algorithm>
#include <cmath>
namespace halljoy::buttons {
inline constexpr float kDefaultThreshold=0.10f;
inline float NormalizeThreshold(float value) noexcept {
    return std::isfinite(value)?std::clamp(value,0.001f,1.0f):kDefaultThreshold;
}
inline bool Pressed(float output,float threshold) noexcept {
    return std::isfinite(output) && output>=NormalizeThreshold(threshold);
}
}
