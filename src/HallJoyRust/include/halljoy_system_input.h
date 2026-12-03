#pragma once

#include <cstddef>
#include <cstdint>

namespace halljoy::system_input {
struct InputPredicate {
    void* context;
    bool (*test)(void*, std::uint32_t);
};

struct InputReader {
    void* context;
    std::uint32_t (*read)(void*, std::uint32_t);
};

struct Shortcuts {
    std::uint8_t digital[256], analog[256], route[256], consumed[256], stale[256], latched[256];
    std::uint32_t capturing, result, pendingModifier;
};
static_assert(sizeof(Shortcuts) == 1548);

inline constexpr std::size_t ShortcutActions = 19;
inline constexpr std::size_t AnalogKeyCapacity = 228;
inline constexpr std::size_t FiredCapacity = 4;
enum class ShortcutControl : std::uint32_t { Seed = 1, ResetAnalog, BeginCapture, CancelCapture, TakeCapture };
extern "C" std::uint32_t halljoy_shortcut_control_v1(Shortcuts*, std::uint32_t, std::uint32_t) noexcept;
extern "C" std::uint32_t halljoy_shortcut_digital_v1(Shortcuts*, std::uint32_t, bool,
    const std::uint32_t*, InputPredicate, InputPredicate) noexcept;
extern "C" std::uint32_t halljoy_shortcut_analog_v1(Shortcuts*, std::uint32_t, std::uint32_t,
    const std::uint32_t*, InputPredicate, InputPredicate) noexcept;
extern "C" bool halljoy_shortcut_focus_resume_v1(Shortcuts*, std::uint32_t, std::uint32_t,
    InputPredicate, InputPredicate) noexcept;
extern "C" std::uint32_t halljoy_shortcut_resume_observation_v1(const Shortcuts*,
    std::uint32_t, bool, InputPredicate) noexcept;
extern "C" std::size_t halljoy_shortcut_analog_keys_v1(const Shortcuts*, const std::uint32_t*,
    std::uint8_t (*)[AnalogKeyCapacity]) noexcept;
extern "C" std::size_t halljoy_shortcut_poll_v1(Shortcuts*, const std::uint32_t*, InputPredicate,
    InputPredicate, InputReader, std::uint8_t (*)[FiredCapacity]) noexcept;

inline constexpr std::size_t PressRouteCount = 0x484;
struct PressRoutes {
    std::uint8_t routes[PressRouteCount];
    std::uint32_t held;
};
static_assert(sizeof(PressRoutes) == PressRouteCount + sizeof(std::uint32_t));
extern "C" bool halljoy_block_filter_v1(PressRoutes*, std::uint32_t, bool, bool) noexcept;
extern "C" bool halljoy_block_should_block_v1(bool, bool, bool, bool, bool, bool) noexcept;
extern "C" bool halljoy_raw_contains_payload_v1(std::size_t, std::size_t,
    std::size_t, std::size_t) noexcept;
extern "C" std::uint16_t halljoy_keyboard_scan_hid_v1(std::uint32_t, bool, std::uint32_t) noexcept;
extern "C" bool halljoy_keyboard_synthetic_shift_v1(std::uint32_t, bool) noexcept;
}
