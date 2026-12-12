#include "../HallJoy/bindings.h"

#include <cassert>

namespace {
void ExpectSide(const AxisKeys& keys, std::uint16_t a, std::uint16_t b = 0, std::uint16_t c = 0) {
    assert(keys[0] == a && keys[1] == b && keys[2] == c);
}
}

int main()
{
    using halljoy::keycode::kFn;

    // Empty axis.
    Bindings_SetAxisMinusForPad(0, Axis::LX, 0);
    Bindings_SetAxisPlusForPad(0, Axis::LX, 0);
    AxisBinding b = Bindings_GetAxisForPad(0, Axis::LX);
    ExpectSide(b.minusHids, 0);
    ExpectSide(b.plusHids, 0);

    // Set replaces the whole direction; Add appends in order.
    Bindings_SetAxisMinusForPad(0, Axis::LX, 4);
    assert(Bindings_AddAxisMinusForPad(0, Axis::LX, 7));
    assert(Bindings_AddAxisMinusForPad(0, Axis::LX, 22));
    b = Bindings_GetAxisForPad(0, Axis::LX);
    ExpectSide(b.minusHids, 4, 7, 22);
    assert(b.minusHid() == 4);

    // Adding an existing key is a successful no-op.
    assert(Bindings_AddAxisMinusForPad(0, Axis::LX, 7));
    ExpectSide(Bindings_GetAxisForPad(0, Axis::LX).minusHids, 4, 7, 22);

    // Zero and invalid keys are rejected.
    assert(!Bindings_AddAxisMinusForPad(0, Axis::LX, 0));
    assert(!Bindings_AddAxisMinusForPad(7, Axis::LX, 26));

    // Capacity: eight keys per direction, the ninth is refused.
    for (std::uint16_t hid = 26; hid < 26 + 5; ++hid) assert(Bindings_AddAxisMinusForPad(0, Axis::LX, hid));
    b = Bindings_GetAxisForPad(0, Axis::LX);
    for (int i = 0; i < BINDINGS_MAX_AXIS_KEYS; ++i) assert(b.minusHids[i] != 0);
    assert(!Bindings_AddAxisMinusForPad(0, Axis::LX, 31));

    // Removing one key keeps the list compact and in order.
    Bindings_RemoveAxisMinusForPad(0, Axis::LX, 7);
    b = Bindings_GetAxisForPad(0, Axis::LX);
    assert(b.minusHids[0] == 4 && b.minusHids[1] == 22 && b.minusHids[2] == 26);
    assert(b.minusHids[BINDINGS_MAX_AXIS_KEYS - 1] == 0);
    assert(Bindings_AddAxisMinusForPad(0, Axis::LX, 31));

    // Plus side is independent of minus.
    Bindings_SetAxisPlusForPad(0, Axis::LX, kFn);
    assert(Bindings_AddAxisPlusForPad(0, Axis::LX, 27));
    b = Bindings_GetAxisForPad(0, Axis::LX);
    ExpectSide(b.plusHids, kFn, 27);
    assert(b.minusHids[0] == 4);

    // A key on both sides is removed from both by RemoveAxisKey.
    Bindings_SetAxisPlusForPad(0, Axis::RX, 4);
    Bindings_RemoveAxisKeyForPad(0, Axis::LX, 4);
    b = Bindings_GetAxisForPad(0, Axis::LX);
    assert(b.minusHids[0] != 4);
    ExpectSide(Bindings_GetAxisForPad(0, Axis::RX).plusHids, 4);
    Bindings_RemoveAxisKeyForPad(0, Axis::RX, 4);
    assert(Bindings_GetAxisForPad(0, Axis::RX).plusHids[0] == 0);

    // ClearHid removes the key from every list on every pad.
    Bindings_SetAxisMinusForPad(1, Axis::RY, 9);
    assert(Bindings_AddAxisMinusForPad(1, Axis::RY, 10));
    assert(Bindings_IsHidBoundForPad(1, 10));
    Bindings_ClearHid(10);
    assert(!Bindings_IsHidBoundForPad(1, 10));
    ExpectSide(Bindings_GetAxisForPad(1, Axis::RY).minusHids, 9);

    // Snapshot round trip keeps every key of every direction.
    BindingsSnapshot snapshot{};
    Bindings_Capture(snapshot);
    Bindings_SetAxisMinusForPad(0, Axis::LX, 0);
    Bindings_SetAxisPlusForPad(0, Axis::LX, 0);
    Bindings_Apply(snapshot);
    b = Bindings_GetAxisForPad(0, Axis::LX);
    assert(b.minusHids[0] == 22 && b.minusHids[1] == 26 && b.plusHids[0] == kFn && b.plusHids[1] == 27);

    // Pad-0 shortcuts keep the single-key behaviour.
    Bindings_SetAxisMinus(Axis::LY, 22);
    assert(Bindings_GetAxis(Axis::LY).minusHid() == 22);
    Bindings_SetAxisMinus(Axis::LY, 0);
    assert(Bindings_GetAxis(Axis::LY).minusHid() == 0);
    // Compound membership follows a key when moving, removing or compacting pads.
    Bindings_SetAxisPlusForPad(2, Axis::RX, 7);
    assert(Bindings_AddAxisPlusForPad(2, Axis::RX, 9, true));
    assert(Bindings_AddAxisPlusForPad(2, Axis::RX, 10));
    assert(Bindings_AddAxisPlusForPad(2, Axis::RX, 11, true));
    assert(Bindings_MoveAxisKeyForPad(2, Axis::RX, false, 9, 12));
    auto compound = Bindings_GetAxisForPad(2, Axis::RX);
    assert((compound.plusHids == AxisKeys{7, 12, 10, 11}) && compound.plusCompound == 0b1011);
    Bindings_RemoveAxisPlusForPad(2, Axis::RX, 7);
    compound = Bindings_GetAxisForPad(2, Axis::RX);
    assert((compound.plusHids == AxisKeys{12, 10, 11}) && compound.plusCompound == 0b0101);
    Bindings_Capture(snapshot);
    Bindings_SetAxisPlusForPad(2, Axis::RX, 9);
    assert(Bindings_GetAxisForPad(2, Axis::RX).plusCompound == 1);
    Bindings_Apply(snapshot);
    assert(Bindings_GetAxisForPad(2, Axis::RX).plusCompound == 0b0101);

    // Triggers use the same compact lists and retain every key across pad removal.
    Bindings_SetTriggerForPad(2, Trigger::LT, 4);
    assert(Bindings_AddTriggerForPad(2, Trigger::LT, 7));
    assert(Bindings_AddTriggerForPad(2, Trigger::LT, 7));
    assert(!Bindings_AddTriggerForPad(2, Trigger::LT, 0));
    ExpectSide(Bindings_GetTriggerKeysForPad(2, Trigger::LT), 4, 7);
    Bindings_SetTriggerForPad(2, Trigger::RT, 7);
    assert(Bindings_AddTriggerForPad(2, Trigger::RT, 14, true));
    assert(Bindings_AddTriggerForPad(2, Trigger::RT, kFn, true));
    assert(Bindings_MoveTriggerKeyForPad(2, Trigger::RT, 14, 17));
    Bindings_RemoveTriggerKeyForPad(2, Trigger::RT, 7);
    std::uint8_t triggerCompound = 0;
    assert((Bindings_GetTriggerKeysForPad(2, Trigger::RT, &triggerCompound) == AxisKeys{17, kFn}));
    assert(triggerCompound == 0b11 && Bindings_GetTriggerForPad(2, Trigger::RT) == 17);
    Bindings_RemoveTriggerKeyForPad(2, Trigger::LT, 7);
    ExpectSide(Bindings_GetTriggerKeysForPad(2, Trigger::LT), 4);
    ExpectSide(Bindings_GetTriggerKeysForPad(2, Trigger::RT), 17, kFn);
    Bindings_RemovePadAndCompact(1, 3);
    compound = Bindings_GetAxisForPad(1, Axis::RX);
    assert((compound.plusHids == AxisKeys{12, 10, 11}) && compound.plusCompound == 0b0101);
    ExpectSide(Bindings_GetTriggerKeysForPad(1, Trigger::RT), 17, kFn);
    assert(!Bindings_TriggerHasHidForPad(2, Trigger::RT, kFn));
    Bindings_Capture(snapshot);
    Bindings_SetTriggerForPad(1, Trigger::RT, 4);
    ExpectSide(Bindings_GetTriggerKeysForPad(1, Trigger::RT), 4);
    Bindings_Apply(snapshot);
    ExpectSide(Bindings_GetTriggerKeysForPad(1, Trigger::RT), 17, kFn);
    assert(Bindings_GetTriggerKeysForPad(1, Trigger::RT, &triggerCompound)[0] == 17 && triggerCompound == 0b11);
    Bindings_ClearHidForPad(1, 17);
    ExpectSide(Bindings_GetTriggerKeysForPad(1, Trigger::RT), kFn);
    return 0;
}
