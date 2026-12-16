#pragma once
#include <array>
#include <bit>
#include <cstdint>
#include "midi_profile.h"

// NOTE: We support "many keys per GAMEPAD BUTTON" for the complete HallJoy
// key-code space, including Soup/UAP extended Fn/OEM codes.
// Stick directions and triggers support several keys. Independent keys compete
// with each other and with the average of any compound group.

enum class Axis
{
    LX, LY, RX, RY
};

// Maximum keys per stick direction or trigger. Keys are unique and kept
// compact from index 0; 0 means empty.
constexpr int BINDINGS_MAX_AXIS_KEYS = 8;
using AxisKeys = std::array<std::uint16_t, BINDINGS_MAX_AXIS_KEYS>;

struct AxisBinding
{
    AxisKeys minusHids{};
    AxisKeys plusHids{};
    // Each bit marks a slot in the corresponding HID array.
    std::uint8_t minusCompound = 0;
    std::uint8_t plusCompound = 0;

    static bool IsCompoundGroup(std::uint8_t slots) noexcept { return std::popcount(slots) > 1; }
    bool HasCompoundGroup() const noexcept
    {
        return IsCompoundGroup(minusCompound) || IsCompoundGroup(plusCompound);
    }

    // First key of each side, or 0. Kept for single-key call sites.
    std::uint16_t minusHid() const noexcept { return minusHids[0]; }
    std::uint16_t plusHid() const noexcept { return plusHids[0]; }

    // One key per direction; 0 means empty.
    static AxisBinding Single(std::uint16_t minus, std::uint16_t plus) noexcept
    {
        AxisBinding binding{};
        binding.minusHids[0] = minus;
        binding.plusHids[0] = plus;
        binding.minusCompound = minus != 0;
        binding.plusCompound = plus != 0;
        return binding;
    }
};

enum class Trigger
{
    LT, RT
};

enum class GameButton
{
    A, B, X, Y,
    LB, RB,
    Back, Start,
    Guide,          // NEW: Xbox / Guide button
    LS, RS,
    DpadUp, DpadDown, DpadLeft, DpadRight
};

constexpr int BINDINGS_MAX_GAMEPADS = 4;

// ---- Per-gamepad API ----
// Set* replaces every key of that direction (0 clears it).
void Bindings_SetAxisMinusForPad(int padIndex, Axis a, std::uint16_t hid);
void Bindings_SetAxisPlusForPad(int padIndex, Axis a, std::uint16_t hid);
// Add* appends one key to a direction; false when the key is 0, the direction
// is full or the pad/axis is invalid. An existing key can join the group in place.
bool Bindings_AddAxisMinusForPad(int padIndex, Axis a, std::uint16_t hid, bool compound = false);
bool Bindings_AddAxisPlusForPad(int padIndex, Axis a, std::uint16_t hid, bool compound = false);
// Moves a source into the destination slot without changing its group membership.
bool Bindings_MoveAxisKeyForPad(int padIndex, Axis a, bool minusSide,
    std::uint16_t source, std::uint16_t destination);
// Removes one key from one direction (minus/plus) or from both directions.
void Bindings_RemoveAxisMinusForPad(int padIndex, Axis a, std::uint16_t hid);
void Bindings_RemoveAxisPlusForPad(int padIndex, Axis a, std::uint16_t hid);
void Bindings_RemoveAxisKeyForPad(int padIndex, Axis a, std::uint16_t hid);
AxisBinding Bindings_GetAxisForPad(int padIndex, Axis a);

// Set replaces all keys (0 clears), Add appends, Remove unbinds just one key.
void Bindings_SetTriggerForPad(int padIndex, Trigger t, uint16_t hid);
bool Bindings_AddTriggerForPad(int padIndex, Trigger t, uint16_t hid, bool compound = false);
bool Bindings_MoveTriggerKeyForPad(int padIndex, Trigger t, uint16_t source, uint16_t destination);
void Bindings_RemoveTriggerKeyForPad(int padIndex, Trigger t, uint16_t hid);
bool Bindings_TriggerHasHidForPad(int padIndex, Trigger t, uint16_t hid);
AxisKeys Bindings_GetTriggerKeysForPad(int padIndex, Trigger t, std::uint8_t* compound = nullptr);
uint16_t Bindings_GetTriggerForPad(int padIndex, Trigger t); // first key or 0

void Bindings_AddButtonHidForPad(int padIndex, GameButton b, uint16_t hid);
void Bindings_RemoveButtonHidForPad(int padIndex, GameButton b, uint16_t hid);
bool Bindings_ButtonHasHidForPad(int padIndex, GameButton b, uint16_t hid);
uint64_t Bindings_GetButtonMaskChunkForPad(int padIndex, GameButton b, int chunk);
uint16_t Bindings_GetButtonForPad(int padIndex, GameButton b);

void Bindings_ClearHidForPad(int padIndex, uint16_t hid);
#if defined(HALLJOY_RUST_MAPPING)
// Cached reverse lookup for UI reads only.
bool Bindings_EditPad(int pad, unsigned action, std::uint16_t source, std::uint16_t target,
    bool copy, bool append) noexcept;
std::uint32_t Bindings_ActionMaskForPad(int pad, std::uint16_t hid) noexcept;
#endif
bool Bindings_IsHidBoundForPad(int padIndex, uint16_t hid);

// Visual style (accent color identity) bound to pad slot.
// styleVariant: 1..4
void Bindings_SetPadStyleVariant(int padIndex, int styleVariant);
int  Bindings_GetPadStyleVariant(int padIndex);

// Removes one virtual gamepad slot and compacts following slots to the left.
// Example: removePadIndex=2, activePadCount=4 => old pad3 becomes pad2.
void Bindings_RemovePadAndCompact(int removePadIndex, int activePadCount);

// ---- Axes (pad 0 shortcuts) ----
void Bindings_SetAxisMinus(Axis a, std::uint16_t hid);
void Bindings_SetAxisPlus(Axis a, std::uint16_t hid);
AxisBinding Bindings_GetAxis(Axis a);

// ---- Triggers (pad 0 shortcuts for set and first key) ----
void Bindings_SetTrigger(Trigger t, uint16_t hid);
uint16_t Bindings_GetTrigger(Trigger t);

// ---- Buttons (many source keys per button) ----
//
// Stored as uint64 bitmask chunks covering the complete supported key-code
// space. Bindings_GetButtonMaskChunkCount() is the iteration bound.
//
// HID==0 is treated as "none" and ignored.

void Bindings_AddButtonHid(GameButton b, uint16_t hid);
void Bindings_RemoveButtonHid(GameButton b, uint16_t hid);

bool Bindings_ButtonHasHid(GameButton b, uint16_t hid);

// Read-only access for fast iteration (backend/UI):
int Bindings_GetButtonMaskChunkCount();
uint64_t Bindings_GetButtonMaskChunk(GameButton b, int chunk);

// Legacy convenience:
// Returns ANY one bound HID (lowest set bit), or 0 if none.
// (Kept so old code can compile; new code should iterate mask.)
uint16_t Bindings_GetButton(GameButton b);

// Removes this HID from ALL actions:
// - axes (minus/plus, every key)
// - triggers
// - buttons (mask bits)
// across ALL virtual gamepads.
void Bindings_ClearHid(uint16_t hid);

// Checks axis, trigger and button bindings across all virtual gamepads.
bool Bindings_IsGamepadHidBound(uint16_t hid);
bool Bindings_HasMouseBindings();
#if defined(HALLJOY_RUST_MAPPING)
// Up and down in bits 0 and 1, for active pads with a stick or trigger binding.
inline constexpr unsigned kAnalogWheelPaired = 4u;
unsigned Bindings_GetAnalogWheelDirections(int padCount) noexcept;
unsigned Bindings_GetPairedWheelAxes(int padIndex) noexcept;
#endif
// Also includes active MIDI assignments for analog acquisition and shortcuts.
bool Bindings_IsHidBound(uint16_t hid);


// Complete prepared profile value; publication is guarded by profile_runtime_gate.
#include "analog_key_codes.h"
struct BindingsSnapshot {
    std::shared_ptr<const halljoy::midi::Profile> midi = halljoy::midi::defaults;
    std::array<std::array<AxisBinding, 4>, BINDINGS_MAX_GAMEPADS> axes{};
    std::array<std::array<AxisKeys, 2>, BINDINGS_MAX_GAMEPADS> triggers{};
    std::array<std::array<std::uint8_t, 2>, BINDINGS_MAX_GAMEPADS> triggerCompound{};
    std::array<std::array<std::array<uint64_t, halljoy::keycode::kMaskChunkCount>, 15>,
        BINDINGS_MAX_GAMEPADS> buttons{};
};
void Bindings_Capture(BindingsSnapshot& out) noexcept;
void Bindings_Apply(const BindingsSnapshot& snapshot) noexcept;
