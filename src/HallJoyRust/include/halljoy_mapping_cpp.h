#pragma once

#include <algorithm>
#include <bit>

#include "configured_xusb_builder.h"
#include "halljoy_mapping.h"

namespace halljoy::rust_mapping
{
using configured_xusb::BuilderState;
using configured_xusb::InputValues;
using configured_xusb::PadConfiguration;

static_assert(configured_xusb::kAxisCount == HALLJOY_MAPPING_AXES);
static_assert(configured_xusb::kAxisCount * 2 + configured_xusb::kTriggerCount == HALLJOY_MAPPING_SIDES);
static_assert(configured_xusb::kButtonCount == HALLJOY_MAPPING_BUTTONS);
static_assert(keycode::kCount == HALLJOY_MAPPING_KEY_COUNT);
static_assert(keycode::kMaskChunkCount == HALLJOY_MAPPING_MASK_CHUNKS);
static_assert(BINDINGS_MAX_AXIS_KEYS == HALLJOY_MAPPING_SIDE_CAPACITY);
static_assert(std::tuple_size_v<decltype(InputValues::actionFiltered)> == HALLJOY_MAPPING_ACTIONS);

inline bool TryBuild(const PadConfiguration& configuration, const InputValues& input,
    BuilderState& state, controller::VirtualControllerFrameV1& output) noexcept
{
    HallJoyMappingConfigV1 config{};
    const auto copySide = [](const AxisKeys& keys, std::uint8_t compound, auto& side) {
        std::ranges::copy(keys, side);
        if (!AxisBinding::IsCompoundGroup(compound)) return;
        for (std::size_t i = 0; i < keys.size(); ++i)
            if ((compound & (1u << i)) && keycode::IsSupported(keys[i]))
                side[i] |= HALLJOY_MAPPING_COMPOUND_KEY;
    };
    for (std::size_t axis = 0; axis < configured_xusb::kAxisCount; ++axis) {
        const auto& binding = configuration.axes[axis];
        copySide(binding.minusHids, binding.minusCompound, config.sides[axis * 2]);
        copySide(binding.plusHids, binding.plusCompound, config.sides[axis * 2 + 1]);
    }
    for (std::size_t trigger = 0; trigger < configured_xusb::kTriggerCount; ++trigger)
        copySide(configuration.triggers[trigger], configuration.triggerCompound[trigger],
            config.sides[configured_xusb::kAxisCount * 2 + trigger]);
    for (std::size_t button = 0; button < configured_xusb::kButtonCount; ++button)
        std::ranges::copy(configuration.buttonMasks[button], config.button_masks[button]);
    config.snappy_joystick = configuration.snappyJoystick;
    config.last_key_priority = configuration.lastKeyPriority;
    config.sensitivity = configuration.lastKeyPrioritySensitivity;

    HallJoyMappingInputV1 view{input.filtered.data(), input.buttonThresholds.data(), {},
        {input.mouseX, input.mouseY}, input.mouseEnabled, input.mouseTarget};
    std::ranges::copy(input.actionFiltered, view.action_filtered);
    HallJoyMappingStateV1 next{};
    std::ranges::copy(state.minusValley, next.minus_valley);
    std::ranges::copy(state.plusValley, next.plus_valley);
    std::ranges::copy(state.previousMinusDown, next.previous_minus);
    std::ranges::copy(state.previousPlusDown, next.previous_plus);
    std::ranges::copy(state.lastDirection, next.last_direction);
    HallJoyMappingFrameV1 frame{};
    if (halljoy_rust_build_frame_v1(&config, &view, &next, &frame) != 1)
        return false;

    std::ranges::copy(next.minus_valley, state.minusValley.begin());
    std::ranges::copy(next.plus_valley, state.plusValley.begin());
    std::ranges::copy(next.previous_minus, state.previousMinusDown.begin());
    std::ranges::copy(next.previous_plus, state.previousPlusDown.begin());
    std::ranges::copy(next.last_direction, state.lastDirection.begin());
    output = {frame.buttons, frame.triggers[0], frame.triggers[1],
        frame.axes[0], frame.axes[1], frame.axes[2], frame.axes[3]};
    return true;
}

inline bool StatesEqual(const BuilderState& first, const BuilderState& second) noexcept
{
    using ValleyBits = std::array<std::uint32_t, configured_xusb::kAxisCount>;
    return first.lastDirection == second.lastDirection &&
        first.previousMinusDown == second.previousMinusDown &&
        first.previousPlusDown == second.previousPlusDown &&
        std::bit_cast<ValleyBits>(first.minusValley) == std::bit_cast<ValleyBits>(second.minusValley) &&
        std::bit_cast<ValleyBits>(first.plusValley) == std::bit_cast<ValleyBits>(second.plusValley);
}
}
