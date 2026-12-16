#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyMouseWheelSample {
    float digital[2];
    float analog[2];
    float pairedAnalog[2];
} HallJoyMouseWheelSample;

void halljoy_mouse_wheel_scroll_v1(int32_t delta, uint64_t nowUs, uint32_t pressMs,
    uint32_t stepPercent, uint32_t decayPercentPerSecond);
HallJoyMouseWheelSample halljoy_mouse_wheel_sample_v2(uint64_t nowUs, uint32_t decayPercentPerSecond);
void halljoy_mouse_wheel_reset_v1(void);

#ifdef __cplusplus
}
#endif
