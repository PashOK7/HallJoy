#pragma once

#include <array>
#include <cstdint>
#include <vector>

#include "configured_xusb_builder.h"
#include "input_curve.h"
#include "linux_config.h"
#include "virtual_controller_frame.h"

namespace halljoy::linux_port
{
// Turns raw analog key values into gamepad frames using the same report
// builder as the Windows backend (configured_xusb::BuildReport). It owns no
// I/O, so it is unit-tested directly.
class MappingEngine final
{
public:
    // Captures the current Bindings/KeySettings stores and the config.
    void Configure(const LinuxConfig& config);

    int PadCount() const noexcept { return padCount_; }
    const std::vector<std::uint16_t>& BoundKeys() const noexcept { return bound_; }

    // `codes`/`values` hold every key the keyboard currently reports (values 0..1);
    // keys not listed are released. Produces one frame per configured pad.
    void Tick(const std::uint16_t* codes, const float* values, int count,
        std::array<controller::VirtualControllerFrameV1, BINDINGS_MAX_GAMEPADS>& frames) noexcept;

private:
    int padCount_ = 1;
    InputCurves curves_{};
    std::array<configured_xusb::PadConfiguration, BINDINGS_MAX_GAMEPADS> pads_{};
    std::array<configured_xusb::BuilderState, BINDINGS_MAX_GAMEPADS> states_{};
    configured_xusb::InputValues input_{};
    std::array<float, keycode::kCount> raw_{};
    std::vector<std::uint16_t> bound_;
    std::vector<std::uint16_t> lastPressed_;
};
}
