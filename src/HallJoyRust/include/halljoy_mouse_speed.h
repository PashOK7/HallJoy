#pragma once
#include <stdint.h>
#include "halljoy_curve_graph.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyMouseSpeed HallJoyMouseSpeed;
typedef struct HallJoyMouseStickV1 {
    float x;
    float y;
} HallJoyMouseStickV1;

enum {
    HallJoyMouseCurveScale = 1000,
    HallJoyMouseCurveFirst = 333,
    HallJoyMouseCurveSecond = 667,
};

typedef struct HallJoyMouseCurveV1 {
#ifdef __cplusplus
    int32_t startX = 0, startY = 0;
    int32_t firstX = HallJoyMouseCurveFirst, firstY = HallJoyMouseCurveFirst;
    int32_t secondX = HallJoyMouseCurveSecond, secondY = HallJoyMouseCurveSecond;
    int32_t endX = HallJoyMouseCurveScale, endY = HallJoyMouseCurveScale;
    int32_t firstWeight = HallJoyMouseCurveScale, secondWeight = HallJoyMouseCurveScale;
    int32_t linear = 1;
    bool operator==(const HallJoyMouseCurveV1&) const = default;
#else
    int32_t startX, startY, firstX, firstY, secondX, secondY, endX, endY, firstWeight, secondWeight, linear;
#endif
} HallJoyMouseCurveV1;

void halljoy_mouse_curve_definition_v1(const HallJoyMouseCurveV1*, HallJoyCurveGraphDefinition*);
void halljoy_mouse_curve_store_v1(HallJoyMouseCurveV1*, const HallJoyCurveGraphDefinition*);

HallJoyMouseSpeed* halljoy_mouse_speed_new_v1(void);
void halljoy_mouse_speed_destroy_v1(HallJoyMouseSpeed*);
void halljoy_mouse_speed_reset_v1(HallJoyMouseSpeed*);
HallJoyMouseStickV1 halljoy_mouse_speed_sample_v6(HallJoyMouseSpeed*, uint64_t nowUs,
    int32_t dx, int32_t dy, float sensitivity, uint32_t smoothingMs, uint32_t returnMs,
    bool holdPosition, const HallJoyMouseCurveV1* curve, float motion[3]);

#ifdef __cplusplus
}
#endif
