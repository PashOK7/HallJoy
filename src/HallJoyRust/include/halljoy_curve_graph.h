#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum { HallJoyCurveGraphMaxPoints = 260 };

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
void halljoy_curve_graph_range(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphRange* out);
void halljoy_curve_graph_plan(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphBounds bounds,
    const HallJoyCurveGraphMorph* morph, HallJoyCurveGraphPlan* out);
void halljoy_curve_graph_marker(const HallJoyCurveGraphDefinition* definition, HallJoyCurveGraphBounds bounds,
    const HallJoyCurveGraphMorph* morph, float raw, float output, HallJoyCurveGraphPoint* out);

#ifdef __cplusplus
}
#endif
