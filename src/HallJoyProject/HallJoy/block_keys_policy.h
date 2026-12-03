#pragma once
#include <array>
#include <cstdint>
#include "analog_key_codes.h"
#include "sayo_layout_state.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_system_input.h"
#include <type_traits>
#endif
namespace halljoy::block_keys {
constexpr bool ShouldBlock(bool paused, bool enabled, bool ownForeground,
    bool rescue, bool reserved, bool bound) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
    if (!std::is_constant_evaluated()) return system_input::halljoy_block_should_block_v1(
        paused, enabled, ownForeground, rescue, reserved, bound);
#endif
    return !paused && enabled && !ownForeground && !rescue && !reserved && bound;
}
// Windows cannot distinguish two switches that emit the same Space usage.
// Suppress that shared digital usage if either physical half is bound; analog
// channels remain independent. Custom device remaps require separate readback.
template<class IsBound>
bool IsWindowsKeyBound(std::uint16_t hid, IsBound isBound) noexcept {
    if (!hid) return false;
    if (isBound(hid) || halljoy::sayo::layout::IsWindowsBound(hid,isBound)) return true;
    return hid == 44 && (isBound(halljoy::wooting_physical::kLeftSpace) ||
        isBound(halljoy::wooting_physical::kRightSpace));
}
// The toggle shortcut itself is handled by the shared shortcut engine
// (input_shortcuts.h), which sees digital and analog presses.
constexpr bool IsAltOrTab(unsigned hid) noexcept { return hid == 43 || hid == 226 || hid == 230; }
// Validates the legacy virtual-key chord format (settings migration only).
constexpr bool ValidShortcut(unsigned chord) noexcept {
    if (!chord) return true;
    const unsigned vk = chord & 255, mods = chord >> 8;
    return mods <= 15 && vk >= 8 && vk < 255 && vk != 16 && vk != 17 && vk != 18 &&
        vk != 91 && vk != 92 && (vk < 160 || vk > 165);
}
// The first down decides the whole press, including repeats and its release.
// Changing settings/focus mid-press must never swallow an already delivered up.
#if defined(HALLJOY_RUST_MAPPING)
static_assert(halljoy::keycode::kCount == system_input::PressRouteCount);
class PressRoutes {
public:
    bool HasHeld() const noexcept { return state_.held != 0; }
    void Reset() noexcept { state_ = {}; }
    void SeedPassed(unsigned hid) noexcept { (void)Filter(hid, true, false); }
    bool Filter(unsigned hid, bool down, bool block) noexcept {
        return system_input::halljoy_block_filter_v1(&state_, hid, down, block);
    }
private:
    system_input::PressRoutes state_{};
};
#else
class PressRoutes {
    std::array<std::uint8_t, halljoy::keycode::kCount> routes_{};
    unsigned held_ = 0;
public:
    bool HasHeld() const noexcept { return held_ != 0; }
    void Reset() noexcept { routes_.fill(0); held_ = 0; }
    void SeedPassed(unsigned hid) noexcept {
        if (hid && hid < routes_.size() && !routes_[hid]) { routes_[hid] = 1; ++held_; }
    }
    bool Filter(unsigned hid, bool down, bool block) noexcept {
        if (!hid || hid >= routes_.size()) return false;
        auto& route = routes_[hid];
        if (down && !route) { route = block ? 2 : 1; ++held_; }
        const bool swallow = route == 2;
        if (!down && route) { route = 0; --held_; }
        return swallow;
    }
};
#endif
}
