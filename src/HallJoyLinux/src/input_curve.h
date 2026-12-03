#pragma once

#include <array>
#include <cstdint>

#include "analog_key_codes.h"
#include "linux_config.h"

namespace halljoy::linux_port
{
// Precomputed per-key response curves. Mirrors BackendCurve on Windows
// (backend_curve.cpp): the global [Input] curve, or a key's own curve when
// [KeyDeadzone] <hid>_Use=1, evaluated with the shared CurveMath code.
class InputCurves final
{
public:
    void Build(const GlobalCurve& global);
    float Apply(std::uint16_t hid, float raw01) const noexcept;
    float ButtonThreshold(std::uint16_t hid) const noexcept;
    const std::array<float, keycode::kCount>& ButtonThresholds() const noexcept { return thresholds_; }

    struct Definition
    {
        float x0 = 0.0f, y0 = 0.0f, x1 = 0.0f, y1 = 0.0f;
        float x2 = 0.0f, y2 = 0.0f, x3 = 1.0f, y3 = 1.0f;
        float w1 = 1.0f, w2 = 1.0f;
        unsigned mode = 1;
        bool invert = false;
    };
    static float Evaluate(const Definition& curve, float raw01) noexcept;
    static Definition Normalize(Definition curve) noexcept;

private:
    Definition global_{};
    std::array<std::uint8_t, keycode::kCount> hasOwn_{};
    std::array<Definition, keycode::kCount> own_{};
    std::array<float, keycode::kCount> thresholds_{};
};
}
