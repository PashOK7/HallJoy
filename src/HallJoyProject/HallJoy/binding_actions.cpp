#include "binding_actions.h"

#include <algorithm>
#if defined(HALLJOY_RUST_MAPPING)
#include <bit>
#include "halljoy_remap_drop.h"
#endif

#include "bindings.h"
#include "debug_log.h"
#include "realtime_loop.h"

#if defined(HALLJOY_RUST_MAPPING)
bool BindingActions_CommitDrop(int pad, BindAction action, uint16_t source, uint16_t target,
    bool copy, bool append, bool clearPad)
{
    if ((source && !halljoy::keycode::IsSupported(source)) ||
        (target && !halljoy::keycode::IsSupported(target))) return false;
    if (BindingAction_IsMidi(action)) {
#ifdef HALLJOY_DISABLE_MIDI
        return false;
#else
        using namespace halljoy::midi;
        const auto old = Get();
        if (!old->enabled) return false;
        const auto edit = halljoy_remap_midi_v1(source, target,
            static_cast<uint16_t>(BindingAction_MidiAddress(action) + 1),
            old->keys[source], old->keys[target], copy, append);
        if (!edit.writeSource && !edit.writeTarget) return false;
        Edit([&](Profile& edited) {
            if (edit.writeSource) SetBinding(edited, source, edit.source);
            if (edit.writeTarget) SetBinding(edited, target, edit.target);
        });
#endif
    } else if (!Bindings_EditPad(pad, clearPad ? UINT32_MAX : static_cast<unsigned>(action),
        source, target, copy, append)) {
        return false;
    }
    RealtimeLoop_NotifyInputChanged();
    return true;
}
#endif

// Stick directions are ordered by axis, minus then plus.
static Axis StickAxis(BindAction a) { return static_cast<Axis>(static_cast<unsigned>(a) / 2); }
static bool StickMinus(BindAction a) { return static_cast<unsigned>(a) % 2 == 0; }
static Trigger TriggerForAction(BindAction a) { return a == BindAction::Trigger_LT ? Trigger::LT : Trigger::RT; }

static void BindingActions_ApplyForPadInternal(int padIndex, BindAction a, uint16_t hid, bool clearExistingForHid, bool compound = false)
{
    if (!hid) return;
    if (BindingAction_IsMidi(a)) {
#ifndef HALLJOY_DISABLE_MIDI
        halljoy::midi::Bind(hid, BindingAction_MidiAddress(a) + 1);
#endif
        RealtimeLoop_NotifyInputChanged();
        return;
    }

    if (clearExistingForHid)
    {
        // Ensure uniqueness by KEY:
        // one keyboard key (HID) cannot be bound to multiple actions unless
        // the caller explicitly requests append mode.
        // This does NOT remove other keys from the same gamepad button anymore.
        Bindings_ClearHidForPad(padIndex, hid);
    }

    if (BindingAction_IsStickDirection(a))
    {
        const auto axis = StickAxis(a);
        if (StickMinus(a))
        {
            if (clearExistingForHid) Bindings_SetAxisMinusForPad(padIndex, axis, hid);
            else Bindings_AddAxisMinusForPad(padIndex, axis, hid, compound);
        }
        else
        {
            if (clearExistingForHid) Bindings_SetAxisPlusForPad(padIndex, axis, hid);
            else Bindings_AddAxisPlusForPad(padIndex, axis, hid, compound);
        }
    }
    else switch (a)
    {
        // ---- Triggers (drop replaces, Shift or Ctrl adds) ----
    case BindAction::Trigger_LT:
    case BindAction::Trigger_RT: {
        const auto trigger = TriggerForAction(a);
        if (clearExistingForHid) Bindings_SetTriggerForPad(padIndex, trigger, hid);
        else Bindings_AddTriggerForPad(padIndex, trigger, hid, compound);
        break;
    }

        // ---- Buttons (NOW: add HID into mask, no overwriting) ----
    case BindAction::Btn_A: Bindings_AddButtonHidForPad(padIndex, GameButton::A, hid); break;
    case BindAction::Btn_B: Bindings_AddButtonHidForPad(padIndex, GameButton::B, hid); break;
    case BindAction::Btn_X: Bindings_AddButtonHidForPad(padIndex, GameButton::X, hid); break;
    case BindAction::Btn_Y: Bindings_AddButtonHidForPad(padIndex, GameButton::Y, hid); break;

    case BindAction::Btn_LB: Bindings_AddButtonHidForPad(padIndex, GameButton::LB, hid); break;
    case BindAction::Btn_RB: Bindings_AddButtonHidForPad(padIndex, GameButton::RB, hid); break;

    case BindAction::Btn_Back:  Bindings_AddButtonHidForPad(padIndex, GameButton::Back, hid); break;
    case BindAction::Btn_Start: Bindings_AddButtonHidForPad(padIndex, GameButton::Start, hid); break;
    case BindAction::Btn_Guide: Bindings_AddButtonHidForPad(padIndex, GameButton::Guide, hid); break;

    case BindAction::Btn_LS: Bindings_AddButtonHidForPad(padIndex, GameButton::LS, hid); break;
    case BindAction::Btn_RS: Bindings_AddButtonHidForPad(padIndex, GameButton::RS, hid); break;

    case BindAction::Btn_DU: Bindings_AddButtonHidForPad(padIndex, GameButton::DpadUp, hid); break;
    case BindAction::Btn_DD: Bindings_AddButtonHidForPad(padIndex, GameButton::DpadDown, hid); break;
    case BindAction::Btn_DL: Bindings_AddButtonHidForPad(padIndex, GameButton::DpadLeft, hid); break;
    case BindAction::Btn_DR: Bindings_AddButtonHidForPad(padIndex, GameButton::DpadRight, hid); break;
    default: break;
    }

    DebugLog_Write(
        L"[bindings] apply pad=%d action=%u hid=%u clear_existing=%d",
        padIndex,
        (unsigned)a,
        (unsigned)hid,
        clearExistingForHid ? 1 : 0);
    RealtimeLoop_NotifyInputChanged();
}

void BindingActions_ApplyForPad(int padIndex, BindAction a, uint16_t hid)
{
    BindingActions_ApplyForPadInternal(padIndex, a, hid, true);
}

void BindingActions_AppendForPad(int padIndex, BindAction a, uint16_t hid, bool compound)
{
    BindingActions_ApplyForPadInternal(padIndex, a, hid, false, compound);
}

bool BindingActions_IsCompoundForPad(int padIndex, BindAction a, uint16_t hid)
{
    if (!hid || !BindingAction_IsAnalog(a)) return false;
    AxisKeys keys;
    std::uint8_t mask;
    if (BindingAction_IsStickDirection(a))
    {
        const auto binding = Bindings_GetAxisForPad(padIndex, StickAxis(a));
        const bool minus = StickMinus(a);
        keys = minus ? binding.minusHids : binding.plusHids;
        mask = minus ? binding.minusCompound : binding.plusCompound;
    }
    else
        keys = Bindings_GetTriggerKeysForPad(padIndex, TriggerForAction(a), &mask);
    const auto found = std::find(keys.begin(), keys.end(), hid);
    return found != keys.end() && (mask & (1u << (found - keys.begin())));
}

void BindingActions_MoveAnalogForPad(int padIndex, BindAction a, uint16_t from, uint16_t to)
{
    if (!BindingAction_IsAnalog(a)) return;
    const bool moved = BindingAction_IsStickDirection(a)
        ? Bindings_MoveAxisKeyForPad(padIndex, StickAxis(a), StickMinus(a), from, to)
        : Bindings_MoveTriggerKeyForPad(padIndex, TriggerForAction(a), from, to);
    if (moved) RealtimeLoop_NotifyInputChanged();
}

void BindingActions_Apply(BindAction a, uint16_t hid)
{
    BindingActions_ApplyForPad(0, a, hid);
}

static bool BindingActionToGameButton(BindAction a, GameButton& out)
{
    switch (a)
    {
    case BindAction::Btn_A: out = GameButton::A; return true;
    case BindAction::Btn_B: out = GameButton::B; return true;
    case BindAction::Btn_X: out = GameButton::X; return true;
    case BindAction::Btn_Y: out = GameButton::Y; return true;
    case BindAction::Btn_LB: out = GameButton::LB; return true;
    case BindAction::Btn_RB: out = GameButton::RB; return true;
    case BindAction::Btn_Back: out = GameButton::Back; return true;
    case BindAction::Btn_Start: out = GameButton::Start; return true;
    case BindAction::Btn_Guide: out = GameButton::Guide; return true;
    case BindAction::Btn_LS: out = GameButton::LS; return true;
    case BindAction::Btn_RS: out = GameButton::RS; return true;
    case BindAction::Btn_DU: out = GameButton::DpadUp; return true;
    case BindAction::Btn_DD: out = GameButton::DpadDown; return true;
    case BindAction::Btn_DL: out = GameButton::DpadLeft; return true;
    case BindAction::Btn_DR: out = GameButton::DpadRight; return true;
    default: return false;
    }
}

void BindingActions_RemoveFromPad(int padIndex, BindAction a, uint16_t hid)
{
    if (!hid) return;
    if (BindingAction_IsMidi(a)) {
#ifndef HALLJOY_DISABLE_MIDI
        if (halljoy::midi::Binding(hid) == BindingAction_MidiAddress(a) + 1)
            halljoy::midi::Bind(hid, 0);
#endif
        RealtimeLoop_NotifyInputChanged();
        return;
    }

    switch (a)
    {
    case BindAction::Axis_LX_Minus: Bindings_RemoveAxisMinusForPad(padIndex, Axis::LX, hid); break;
    case BindAction::Axis_LX_Plus:  Bindings_RemoveAxisPlusForPad(padIndex, Axis::LX, hid); break;
    case BindAction::Axis_LY_Minus: Bindings_RemoveAxisMinusForPad(padIndex, Axis::LY, hid); break;
    case BindAction::Axis_LY_Plus:  Bindings_RemoveAxisPlusForPad(padIndex, Axis::LY, hid); break;
    case BindAction::Axis_RX_Minus: Bindings_RemoveAxisMinusForPad(padIndex, Axis::RX, hid); break;
    case BindAction::Axis_RX_Plus:  Bindings_RemoveAxisPlusForPad(padIndex, Axis::RX, hid); break;
    case BindAction::Axis_RY_Minus: Bindings_RemoveAxisMinusForPad(padIndex, Axis::RY, hid); break;
    case BindAction::Axis_RY_Plus:  Bindings_RemoveAxisPlusForPad(padIndex, Axis::RY, hid); break;
    case BindAction::Trigger_LT:
        Bindings_RemoveTriggerKeyForPad(padIndex, Trigger::LT, hid);
        break;
    case BindAction::Trigger_RT:
        Bindings_RemoveTriggerKeyForPad(padIndex, Trigger::RT, hid);
        break;
    default:
    {
        GameButton b{};
        if (BindingActionToGameButton(a, b))
            Bindings_RemoveButtonHidForPad(padIndex, b, hid);
        break;
    }
    }

    DebugLog_Write(
        L"[bindings] remove pad=%d action=%u hid=%u",
        padIndex,
        (unsigned)a,
        (unsigned)hid);
    RealtimeLoop_NotifyInputChanged();
}

int BindingActions_CollectByHidForPad(int padIndex, uint16_t hid, BindAction* outActions, int maxActions)
{
    if (!hid || maxActions <= 0) return 0;
    int count = 0;

    auto add = [&](BindAction a) -> bool
        {
            if (outActions)
                outActions[count] = a;
            ++count;
            return count >= maxActions;
        };

#if defined(HALLJOY_RUST_MAPPING)
    static_assert(static_cast<unsigned>(BindAction::Btn_DR) == 24);
    auto mask = Bindings_ActionMaskForPad(padIndex, hid);
    while (mask) {
        if (add(static_cast<BindAction>(std::countr_zero(mask)))) break;
        mask &= mask - 1;
    }
#else
    // Axes
    auto ax = [&](Axis a, BindAction minusA, BindAction plusA) -> bool
        {
            const AxisBinding b = Bindings_GetAxisForPad(padIndex, a);
            const auto has = [hid](const AxisKeys& keys) {
                return std::find(keys.begin(), keys.end(), hid) != keys.end();
            };
            if (has(b.minusHids) && add(minusA)) return true;
            if (has(b.plusHids) && add(plusA)) return true;
            return false;
        };

    if (ax(Axis::LX, BindAction::Axis_LX_Minus, BindAction::Axis_LX_Plus)) return count;
    if (ax(Axis::LY, BindAction::Axis_LY_Minus, BindAction::Axis_LY_Plus)) return count;
    if (ax(Axis::RX, BindAction::Axis_RX_Minus, BindAction::Axis_RX_Plus)) return count;
    if (ax(Axis::RY, BindAction::Axis_RY_Minus, BindAction::Axis_RY_Plus)) return count;

    // Triggers
    if (Bindings_TriggerHasHidForPad(padIndex, Trigger::LT, hid) && add(BindAction::Trigger_LT)) return count;
    if (Bindings_TriggerHasHidForPad(padIndex, Trigger::RT, hid) && add(BindAction::Trigger_RT)) return count;

    // Buttons (mask-based)
    auto bt = [&](GameButton b, BindAction a) -> bool
        {
            if (Bindings_ButtonHasHidForPad(padIndex, b, hid))
                return add(a);
            return false;
        };

    if (bt(GameButton::A, BindAction::Btn_A)) return count;
    if (bt(GameButton::B, BindAction::Btn_B)) return count;
    if (bt(GameButton::X, BindAction::Btn_X)) return count;
    if (bt(GameButton::Y, BindAction::Btn_Y)) return count;

    if (bt(GameButton::LB, BindAction::Btn_LB)) return count;
    if (bt(GameButton::RB, BindAction::Btn_RB)) return count;

    if (bt(GameButton::Back, BindAction::Btn_Back)) return count;
    if (bt(GameButton::Start, BindAction::Btn_Start)) return count;
    if (bt(GameButton::Guide, BindAction::Btn_Guide)) return count;

    if (bt(GameButton::LS, BindAction::Btn_LS)) return count;
    if (bt(GameButton::RS, BindAction::Btn_RS)) return count;

    if (bt(GameButton::DpadUp, BindAction::Btn_DU)) return count;
    if (bt(GameButton::DpadDown, BindAction::Btn_DD)) return count;
    if (bt(GameButton::DpadLeft, BindAction::Btn_DL)) return count;
    if (bt(GameButton::DpadRight, BindAction::Btn_DR)) return count;
#endif

    return count;
}

int BindingActions_Visible(uint16_t hid, int pads, int hiddenPad, BindAction hiddenAction,
    DisplayedBinding (&out)[4])
{
    if (!halljoy::keycode::IsSupported(hid)) return 0;
    pads = std::clamp(pads, 0, 4);
    unsigned note = 0;
#ifndef HALLJOY_DISABLE_MIDI
    const auto midi = halljoy::midi::Get();
    if (midi->enabled) note = midi->keys[hid];
    if (note && hiddenPad >= 0 && hiddenAction == BindingAction_Midi(note - 1)) note = 0;
#endif
    int count = 0;
#if defined(HALLJOY_RUST_MAPPING)
    uint32_t masks[4]{};
    for (int pad = 0; pad < pads; ++pad)
        masks[pad] = Bindings_ActionMaskForPad(pad, hid);
    const auto badges = halljoy_remap_visible_v1(masks, static_cast<unsigned>(hiddenPad),
        static_cast<unsigned>(hiddenAction), note);
    for (unsigned i = 0; i < badges.gamepads; ++i)
        out[count++] = {badges.pads[i], static_cast<BindAction>(badges.actions[i])};
    note = badges.midi;
#else
    for (int pad = 0; pad < pads && count < 4; ++pad) {
        BindAction actions[4]{};
        const int n = BindingActions_CollectByHidForPad(pad, hid, actions, 4);
        for (int i = 0; i < n && count < 4; ++i)
            if (pad != hiddenPad || actions[i] != hiddenAction)
                out[count++] = {pad, actions[i]};
    }
#endif
    if (note && count < 4) out[count++] = {0, BindingAction_Midi(note - 1)};
    return count;
}

bool BindingActions_TryGetByHidForPad(int padIndex, uint16_t hid, BindAction& outAction)
{
    return BindingActions_CollectByHidForPad(padIndex, hid, &outAction, 1) > 0;
}

bool BindingActions_TryGetByHid(uint16_t hid, BindAction& outAction)
{
    return BindingActions_TryGetByHidForPad(0, hid, outAction);
}
