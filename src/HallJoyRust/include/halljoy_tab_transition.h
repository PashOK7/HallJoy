#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyTabMotion {
    double start;
    double initial_speed;
    double target;
    double duration;
} HallJoyTabMotion;

typedef struct HallJoyTabDrawPage {
    int32_t index;
    float x;
} HallJoyTabDrawPage;

typedef struct HallJoyTabFrame {
    double position;
    float blur_sigma;
    uint32_t complete;
    int32_t capture_first;
    int32_t capture_last;
    int32_t prefetch_start;
    int32_t prefetch_step;
    uint32_t draw_count;
    HallJoyTabDrawPage pages[2];
} HallJoyTabFrame;

void halljoy_tab_motion_retarget_v1(const HallJoyTabMotion* current, double elapsed,
    double target, HallJoyTabMotion* next);
void halljoy_tab_motion_frame_v1(const HallJoyTabMotion* motion, double elapsed,
    double frame_seconds, float width, float stride, int32_t page_count, HallJoyTabFrame* frame);

#ifdef __cplusplus
}
#endif
