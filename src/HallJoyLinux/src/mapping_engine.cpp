#include "mapping_engine.h"

#include <algorithm>
#include <cmath>

namespace halljoy::linux_port
{
void MappingEngine::Configure(const LinuxConfig& config)
{
    padCount_ = std::clamp(config.virtualGamepads, 1, BINDINGS_MAX_GAMEPADS);
    curves_.Build(config.curve);

    BindingsSnapshot snapshot{};
    Bindings_Capture(snapshot);

    std::array<bool, keycode::kCount> isBound{};
    const auto mark = [&](std::uint16_t hid)
    {
        if (keycode::IsSupported(hid)) isBound[hid] = true;
    };
    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
    {
        configured_xusb::PadConfiguration& pc = pads_[pad];
        pc = {};
        for (std::size_t axis = 0; axis < configured_xusb::kAxisCount; ++axis)
        {
            pc.axes[axis] = snapshot.axes[pad][axis];
            for (std::uint16_t hid : pc.axes[axis].minusHids)
                mark(hid);
            for (std::uint16_t hid : pc.axes[axis].plusHids)
                mark(hid);
        }
        for (std::size_t trigger = 0; trigger < configured_xusb::kTriggerCount; ++trigger)
        {
            pc.triggers[trigger] = snapshot.triggers[pad][trigger];
            for (std::uint16_t hid : pc.triggers[trigger])
                mark(hid);
        }
        for (std::size_t button = 0; button < configured_xusb::kButtonCount; ++button)
        {
            pc.buttonMasks[button] = snapshot.buttons[pad][button];
            for (std::size_t chunk = 0; chunk < keycode::kMaskChunkCount; ++chunk)
                for (std::size_t bit = 0; bit < 64; ++bit)
                    if (pc.buttonMasks[button][chunk] & (std::uint64_t{1} << bit))
                        mark(static_cast<std::uint16_t>(chunk * 64 + bit));
        }
        pc.snappyJoystick = config.snappyJoystick;
        pc.lastKeyPriority = config.lastKeyPriority;
        pc.lastKeyPrioritySensitivity = config.lastKeyPrioritySensitivity;
        states_[pad] = {};
    }

    bound_.clear();
    for (std::size_t hid = 1; hid < keycode::kCount; ++hid)
        if (isBound[hid]) bound_.push_back(static_cast<std::uint16_t>(hid));

    input_ = {};
    input_.buttonThresholds = curves_.ButtonThresholds();
    raw_.fill(0.0f);
    lastPressed_.clear();
    lastPressed_.reserve(keycode::kCount); // Tick never allocates
}

void MappingEngine::Tick(const std::uint16_t* codes, const float* values, int count,
    std::array<controller::VirtualControllerFrameV1, BINDINGS_MAX_GAMEPADS>& frames) noexcept
{
    for (std::uint16_t hid : lastPressed_)
        raw_[hid] = 0.0f;
    lastPressed_.clear();
    for (int i = 0; i < count; ++i)
    {
        const std::uint16_t hid = codes[i];
        if (!keycode::IsSupported(hid) || lastPressed_.size() >= keycode::kCount) continue;
        const float value = values[i];
        raw_[hid] = std::isfinite(value) ? std::clamp(value, 0.0f, 1.0f) : 0.0f;
        lastPressed_.push_back(hid);
    }
    // Every bound key is re-evaluated each tick: inverted keys and
    // anti-deadzones produce output even when the key is not reported.
    for (std::uint16_t hid : bound_)
        input_.filtered[hid] = curves_.Apply(hid, raw_[hid]);

    frames.fill({});
    for (int pad = 0; pad < padCount_; ++pad)
        frames[pad] = configured_xusb::BuildReport(pads_[pad], input_, states_[pad]);
}
}
