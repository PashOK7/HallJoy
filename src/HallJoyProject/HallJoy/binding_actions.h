#pragma once
#include <cstddef>
#include <cstdint>
#include "midi_profile.h"

// Single source of truth: how a UI "action" maps to Bindings_* storage.
// Used by multiple UI panels (combo bind panel, drag&drop remap panel).

enum class BindAction : uint32_t
{
    Axis_LX_Minus, Axis_LX_Plus,
    Axis_LY_Minus, Axis_LY_Plus,
    Axis_RX_Minus, Axis_RX_Plus,
    Axis_RY_Minus, Axis_RY_Plus,

    Trigger_LT, Trigger_RT,

    Btn_A, Btn_B, Btn_X, Btn_Y,
    Btn_LB, Btn_RB,
    Btn_Back, Btn_Start,
    Btn_Guide,
    Btn_LS, Btn_RS,
    Btn_DU, Btn_DD, Btn_DL, Btn_DR,
};

constexpr bool BindingAction_IsStickDirection(BindAction action) noexcept {
    return action <= BindAction::Axis_RY_Plus;
}

constexpr bool BindingAction_IsAnalog(BindAction action) noexcept {
    return action <= BindAction::Trigger_RT;
}

// MIDI actions occupy a separate domain and coexist with gamepad bindings.
constexpr bool BindingAction_IsMidi(BindAction action) noexcept {
    return static_cast<uint32_t>(action) >= 0x1000 && static_cast<uint32_t>(action) < 0x1000 + halljoy::midi::kLastBinding;
}
constexpr BindAction BindingAction_Midi(unsigned address) noexcept {
    return static_cast<BindAction>(0x1000 + address);
}
constexpr unsigned BindingAction_MidiAddress(BindAction action) noexcept {
    return static_cast<unsigned>(action) - 0x1000;
}

// Clears existing usage of this HID, then applies the binding.
void BindingActions_Apply(BindAction a, uint16_t hid);
#if defined(HALLJOY_RUST_MAPPING)
bool BindingActions_CommitDrop(int pad, BindAction action, uint16_t source, uint16_t target,
    bool copy, bool append, bool clearPad = false);
#endif
void BindingActions_ApplyForPad(int padIndex, BindAction a, uint16_t hid);

// Applies the binding without clearing other actions already assigned to this HID.
// Used for intentional same-key multi-action binds on one gamepad.
void BindingActions_AppendForPad(int padIndex, BindAction a, uint16_t hid, bool compound = false);
bool BindingActions_IsCompoundForPad(int padIndex, BindAction a, uint16_t hid);
void BindingActions_MoveAnalogForPad(int padIndex, BindAction a, uint16_t from, uint16_t to);

// Removes this exact action from this HID on one gamepad.
void BindingActions_RemoveFromPad(int padIndex, BindAction a, uint16_t hid);

struct DisplayedBinding {
    int pad;
    BindAction action;
};

// The hit tester and the renderer must agree on every occupied slot.
int BindingActions_Visible(uint16_t hid, int pads, int hiddenPad, BindAction hiddenAction,
    DisplayedBinding (&out)[4]);

// Enumerates every action assigned to this HID on one gamepad.
int BindingActions_CollectByHidForPad(int padIndex, uint16_t hid, BindAction* outActions, int maxActions);

// NEW: reverse query (HID -> current action).
// Returns true if this HID is currently bound to some action.
bool BindingActions_TryGetByHid(uint16_t hid, BindAction& outAction);
bool BindingActions_TryGetByHidForPad(int padIndex, uint16_t hid, BindAction& outAction);
