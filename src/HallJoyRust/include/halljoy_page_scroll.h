#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyScrollEvent {
    HallJoyScrollWheel = 1,
    HallJoyScrollPress = 2,
    HallJoyScrollMove = 3,
    HallJoyScrollRelease = 4,
    HallJoyScrollCaptureLost = 5
};

enum HallJoyScrollEffect {
    HallJoyScrollIgnore = 0,
    HallJoyScrollHandled = 1,
    HallJoyScrollOffset = 2,
    HallJoyScrollCapture = 3,
    HallJoyScrollReleaseCapture = 4,
    HallJoyScrollRepaint = 5
};

typedef struct HallJoyScrollViewport {
    RECT client;
    int32_t content_height;
    int32_t offset;
    uint32_t dpi;
} HallJoyScrollViewport;

typedef struct HallJoyScrollGeometry {
    RECT track;
    RECT thumb;
    int32_t max_offset;
} HallJoyScrollGeometry;

typedef struct HallJoyScrollState {
    uint32_t dragging;
    int32_t grab_y;
    int32_t thumb_height;
    int32_t start_max_offset;
    int32_t wheel_remainder;
} HallJoyScrollState;

typedef struct HallJoyScrollInput {
    uint32_t event;
    int32_t x;
    int32_t y;
    int32_t wheel_delta;
    int32_t wheel_step;
} HallJoyScrollInput;

typedef struct HallJoyWheelMotion {
    double started_at;
    int32_t start;
    int32_t target;
} HallJoyWheelMotion;

int64_t halljoy_page_scroll_wheel_distance_v1(int32_t delta, int32_t step, int32_t* remainder);
void halljoy_page_scroll_wheel_retarget_v1(HallJoyWheelMotion* motion, int32_t shown, int32_t max_offset,
    int64_t distance, double now);
int32_t halljoy_page_scroll_wheel_sample_v1(const HallJoyWheelMotion* motion, int32_t max_offset, double now);

void halljoy_page_scroll_geometry_v1(const HallJoyScrollViewport* viewport, HallJoyScrollGeometry* geometry);
uint32_t halljoy_page_scroll_input_v1(HallJoyScrollViewport* viewport, HallJoyScrollState* state,
    const HallJoyScrollInput* input);

#ifdef __cplusplus
}
#endif
