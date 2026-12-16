#pragma once
#include <cstdint>
#include "keychron_onboard_profile.h"
#include "bindings.h"

namespace halljoy::k4_onboard {
// Same physical 6x19 ANSI matrix as the maintained Keychron UAP layout.
// Fn and RGB retain their extended Soup codes; holes are never bound.
inline constexpr std::uint16_t kSlotHid[HJO_SLOTS] = {
#include "keychron_k4_slots.inc"
};
// Firmware-side Alt/Tab passthrough (hjo_alt_tab_slot) uses these positions.
static_assert(kSlotHid[38] == 0x02b && kSlotHid[97] == 0x0e2 && kSlotHid[105] == 0x0e6,
    "hjo_alt_tab_slot must match the Tab/LAlt/RAlt matrix slots");
inline int SlotForHid(std::uint16_t hid) noexcept {
    if (!hid) return HJO_UNBOUND;
    for (unsigned i=0;i<HJO_SLOTS;++i) if (kSlotHid[i]==hid) return static_cast<int>(i);
    return -1;
}
enum class ProfileResult { Ready, Busy, MultiplePads, Mouse, UnknownKey, Invalid, BindingCurveCapacity, MultipleTriggerKeys, CompoundStickKeys };
// Bounded configuration work only, never called from the keyboard sample path.
// Destination remains unchanged on failure; unknown bindings are not dropped.
ProfileResult CaptureProfile(hjo_profile& destination);
}
