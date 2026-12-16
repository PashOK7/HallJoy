#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum { HallJoyCurveGraphMaxPoints = 260 };
enum {
    HallJoyCurveEditorNone = 0,
    HallJoyCurveEditorStart = 1,
    HallJoyCurveEditorEnd = 2,
    HallJoyCurveEditorFirstControl = 3,
    HallJoyCurveEditorSecondControl = 4
};

typedef struct HallJoyCurveGraphPoint {
    float x, y;
} HallJoyCurveGraphPoint;

typedef struct HallJoyCurveGraphBounds {
    float x, y, width, height;
} HallJoyCurveGraphBounds;

typedef struct HallJoyCurveGraphDefinition {
    HallJoyCurveGraphPoint points[4];
    float weights[2];
    uint32_t linear, invert;
} HallJoyCurveGraphDefinition;

typedef struct HallJoyCurveGraphRange {
    float min, max;
} HallJoyCurveGraphRange;

typedef struct HallJoyCurveGraphPlan {
    HallJoyCurveGraphRange range;
    uint32_t count;
    HallJoyCurveGraphPoint points[HallJoyCurveGraphMaxPoints];
} HallJoyCurveGraphPlan;

typedef struct HallJoyCurveGraphMorph {
    HallJoyCurveGraphDefinition from, to;
    float fraction;
} HallJoyCurveGraphMorph;

// Pointers other than morph are required. Bounds and screen points use the same coordinates.
float halljoy_curve_graph_ease(uint32_t elapsed_ms, uint32_t duration_ms);
void halljoy_curve_graph_interpolate(const HallJoyCurveGraphDefinition* from, const HallJoyCurveGraphDefinition* to,
    float fraction, HallJoyCurveGraphDefinition* out);
void halljoy_curve_graph_range(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphRange* out);
void halljoy_curve_graph_plan(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphBounds bounds,
    const HallJoyCurveGraphMorph* morph, HallJoyCurveGraphPlan* out);
void halljoy_curve_graph_marker(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphBounds bounds,
    const HallJoyCurveGraphMorph* morph, float raw, float output, HallJoyCurveGraphPoint* out);

// Handles are returned in curve order: start, first control, second control, end.
void halljoy_curve_editor_handles(const HallJoyCurveGraphDefinition* definition,
    HallJoyCurveGraphBounds bounds, HallJoyCurveGraphPoint out[4]);
uint32_t halljoy_curve_editor_hit(const HallJoyCurveGraphDefinition* definition,
    HallJoyCurveGraphBounds bounds, HallJoyCurveGraphPoint cursor, float radius);
uint32_t halljoy_curve_editor_drag(HallJoyCurveGraphDefinition* definition,
    HallJoyCurveGraphBounds bounds, HallJoyCurveGraphPoint cursor, uint32_t target);
uint32_t halljoy_curve_editor_wheel(HallJoyCurveGraphDefinition* definition, uint32_t target, int32_t delta);
// Endpoints must already be ordered and normalized to [0, 1].
void halljoy_curve_editor_limit_controls(HallJoyCurveGraphDefinition* definition);

void halljoy_curve_history_record(uint64_t revision, uint32_t target, uint32_t captured,
    const HallJoyCurveGraphDefinition* old_curve, const HallJoyCurveGraphDefinition* new_curve);
void halljoy_curve_history_end_gesture(uint64_t revision);
// Bit 0 is Undo availability and bit 1 is Redo availability.
uint32_t halljoy_curve_history_available(uint64_t revision, uint32_t target);
uint32_t halljoy_curve_history_step(uint64_t revision, uint32_t target, uint32_t redo,
    const HallJoyCurveGraphDefinition* current, HallJoyCurveGraphDefinition* output);
uint32_t halljoy_curve_editor_same(const HallJoyCurveGraphDefinition* a,
    const HallJoyCurveGraphDefinition* b, float epsilon);
void halljoy_curve_editor_reset(HallJoyCurveGraphDefinition* definition);
void halljoy_curve_editor_set_mode(HallJoyCurveGraphDefinition* definition, uint32_t linear);

// Windows plot backing stores. The adapter owns the slot and receives its GDI DC.
void* halljoy_curve_graph_bitmap_prepare(void** slot, int32_t width, int32_t height);
void halljoy_curve_graph_bitmap_destroy(void* surface);
// Bounds use four int32_t coordinates, matching the Windows RECT.
void halljoy_curve_graph_paint_tint_v1(void* destination, const void* frame, float plot_height,
    HallJoyCurveGraphPoint marker, float input, void* plot, void* opposite_palette);

#ifdef __cplusplus
}
#endif
