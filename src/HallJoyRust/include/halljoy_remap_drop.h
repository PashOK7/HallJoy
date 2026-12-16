#pragma once

#include <cstdint>
#if !defined(HALLJOY_RUST_MAPPING)
#include <algorithm>
#include <cmath>
#endif

enum class HallJoyRemapDropOperation : std::uint32_t
{
    Cancel, Remove, Replace, Append, ClearAndAppend, Swap,
};

struct HallJoyRemapDropPlan
{
    HallJoyRemapDropOperation operation;
    bool remove_source;
};

struct HallJoyRemapPaletteDrop
{
    std::uint16_t target;
    bool append;
};

struct HallJoyRemapDragPose
{
    float x, y, size, padding;
};

static_assert(sizeof(HallJoyRemapDragPose) == 16);
static_assert(sizeof(HallJoyRemapDropPlan) == 8);
static_assert(sizeof(HallJoyRemapPaletteDrop) == 4);

#if defined(HALLJOY_RUST_MAPPING)
struct HallJoyGearSpin {
    std::uint16_t hid, phase;
    std::uint32_t last, start;
    float angle, velocity, stopFrom;
};
static_assert(sizeof(HallJoyGearSpin) == 24);
extern "C" void halljoy_remap_spin_v1(HallJoyGearSpin&, unsigned event, std::uint16_t hid, unsigned now);
struct HallJoyRemapGear { float center[2], hole, points[18][2]; };
static_assert(sizeof(HallJoyRemapGear) == 156);
extern "C" HallJoyRemapGear halljoy_remap_gear_v1(unsigned dpi, int left, int top, int right,
    unsigned mode, unsigned elapsed, float spin);
struct HallJoyRemapCard { int count, style; bool compact; };
struct HallJoyRemapDetach { int show, hide; };
struct HallJoyRemapSource { float value, target; };
struct HallJoyRemapMidi { std::uint16_t source, target; bool writeSource, writeTarget; };
static_assert(sizeof(HallJoyRemapMidi) == 6 && sizeof(HallJoyRemapCard) == 12);
extern "C" HallJoyRemapCard halljoy_remap_card_v1(int count, int remove, const int (&styles)[4]);
extern "C" HallJoyRemapDetach halljoy_remap_detach_v1(unsigned dpi, int ghost, int button);
extern "C" HallJoyRemapSource halljoy_remap_source_v1(HallJoyRemapDetach threshold, float distance, HallJoyRemapSource current, float dt);
extern "C" bool halljoy_remap_hide_source_v1(unsigned action, bool ctrl);
extern "C" float halljoy_key_selection_v1(bool selected, unsigned elapsed);
extern "C" float halljoy_key_impact_v1(unsigned elapsed);
extern "C" HallJoyRemapMidi halljoy_remap_midi_v1(std::uint16_t source, std::uint16_t target,
    std::uint16_t code, std::uint16_t from, std::uint16_t to, bool copy, bool append);
struct HallJoyVisibleBadges {
    std::uint8_t pads[4], actions[4];
    std::uint32_t gamepads, midi;
};
static_assert(sizeof(HallJoyVisibleBadges) == 16);
extern "C" HallJoyVisibleBadges halljoy_remap_visible_v1(
    const std::uint32_t (&masks)[4], unsigned hiddenPad, unsigned hiddenAction, unsigned midi);
struct tagRECT;
struct HallJoyRemapPick { std::int32_t slot; bool clear_pad; };
static_assert(sizeof(HallJoyRemapPick) == 8);
extern "C" HallJoyRemapPick halljoy_remap_pick_v1(const tagRECT* rects, int drawn,
    int gamepads, bool midi, int x, int y, bool unbind);
extern "C" int halljoy_remap_remove_size_v1(int size, unsigned elapsedMs);
struct HallJoyBadgeSlot { std::int32_t count, slot; };
static_assert(sizeof(HallJoyBadgeSlot) == 8);
extern "C" HallJoyBadgeSlot halljoy_remap_badge_slot(const std::uint32_t (&masks)[4],
    unsigned pads, unsigned pad, unsigned action, unsigned replaced, HallJoyRemapDropOperation operation,
    bool fullAppend, bool hasMidi, bool incomingMidi);
extern "C" HallJoyRemapDragPose halljoy_remap_drag_target(int x, int y, int slotSize, int width, int height);
extern "C" HallJoyRemapDragPose halljoy_remap_step_drag(const HallJoyRemapDragPose& current,
    const HallJoyRemapDragPose& target, float elapsed, bool snapped);
extern "C" bool halljoy_remap_drag_landed(const HallJoyRemapDragPose& current, const HallJoyRemapDragPose& target);
extern "C" float halljoy_remap_hover_alpha(float from, std::uint32_t elapsedMs, bool highlighted);
extern "C" HallJoyRemapDropPlan halljoy_remap_key_drop(
    std::uint16_t source, std::uint16_t target, bool copy, bool append,
    bool button, bool trigger, bool occupied, bool same);
extern "C" HallJoyRemapPaletteDrop halljoy_remap_palette_drop(
    std::uint16_t target, std::uint16_t mouseLeft, bool shift);
#else
inline HallJoyRemapDragPose halljoy_remap_drag_target(int x, int y, int slotSize, int width, int height)
{
    return {float(x - (width - slotSize) / 2), float(y - (height - slotSize) / 2),
        float(slotSize ? slotSize : width), slotSize ? 0.075f : 0.135f};
}

inline HallJoyRemapDragPose halljoy_remap_step_drag(const HallJoyRemapDragPose& current,
    const HallJoyRemapDragPose& target, float elapsed, bool snapped)
{
    const float blend = -std::expm1(-(snapped ? 24.0f : 18.0f) * std::clamp(elapsed, 0.0f, 0.05f));
    const auto step = [blend](float from, float to, float tolerance) {
        const float next = from + (to - from) * blend;
        return std::abs(to - next) <= tolerance ? to : next;
    };
    return {step(current.x, target.x, 0.125f), step(current.y, target.y, 0.125f),
        step(current.size, target.size, 0.125f), step(current.padding, target.padding, 0.001f)};
}

inline bool halljoy_remap_drag_landed(const HallJoyRemapDragPose& current, const HallJoyRemapDragPose& target)
{
    return std::abs(current.x - target.x) <= 0.125f && std::abs(current.y - target.y) <= 0.125f &&
        std::abs(current.size - target.size) <= 0.125f && std::abs(current.padding - target.padding) <= 0.001f;
}

inline float halljoy_remap_hover_alpha(float from, std::uint32_t elapsedMs, bool highlighted)
{
    const float to = highlighted ? 1.0f : 0.0f;
    const float elapsed = static_cast<float>(elapsedMs);
    const float t = highlighted ? elapsed * 3.0f / 115.0f : elapsed / 160.0f;
    if (t >= 1.0f) return to;
    return from + (to - from) * (t * t * (3.0f - 2.0f * t));
}

inline HallJoyRemapDropPlan halljoy_remap_key_drop(
    std::uint16_t source, std::uint16_t target, bool copy, bool append,
    bool button, bool trigger, bool occupied, bool same)
{
    using Operation = HallJoyRemapDropOperation;
    if (!source || target == source) return {Operation::Cancel, false};
    if (!target) return {copy ? Operation::Cancel : Operation::Remove, !copy};
    if (append) return {Operation::Append, !copy};
    if (!copy && occupied && !same) return {Operation::Swap, true};
    if (!copy && occupied && same && button) return {Operation::Remove, true};
    if (!copy && trigger) return {Operation::ClearAndAppend, true};
    if (copy && (button || trigger)) return {Operation::Append, false};
    return {Operation::Replace, !copy};
}

inline HallJoyRemapPaletteDrop halljoy_remap_palette_drop(
    std::uint16_t target, std::uint16_t mouseLeft, bool shift)
{
    return {target || !shift ? target : mouseLeft, target && shift};
}
#endif
