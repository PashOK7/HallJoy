#pragma once
#include <windows.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyKeyboardWindowLayout {
    RECT banner;
    RECT tabs;
    uint32_t resize_pages;
} HallJoyKeyboardWindowLayout;

typedef struct HallJoyKeyTransform {
    uint32_t dpi;
    float scale;
    int32_t x;
    int32_t y;
} HallJoyKeyTransform;

void halljoy_keyboard_canvas_bounds_v1(const RECT* client, const RECT* keyboard,
    const RECT* mouse, uint32_t dpi, RECT* bounds);
void halljoy_keyboard_key_rect_v1(const HallJoyKeyTransform* transform,
    int32_t x, int32_t y, int32_t width, int32_t height, RECT* bounds);

typedef struct HallJoyKeyboardHitRegion {
    RECT bounds;
    LONG notch_x;
    LONG notch_y;
    uint32_t hid;
} HallJoyKeyboardHitRegion;

void halljoy_keyboard_hit_region_v1(const RECT* bounds, int32_t nominal_width, int32_t nominal_height,
    int32_t notch_width, int32_t notch_height, uint32_t hid, HallJoyKeyboardHitRegion* region);
// Returns count on a miss. A negative snap radius tests the actual key contour.
size_t halljoy_keyboard_hit_test_v1(const HallJoyKeyboardHitRegion* regions, size_t count,
    int32_t x, int32_t y, int32_t snap_px, uint32_t palette_drop);

void halljoy_keyboard_window_layout_v1(const RECT* client, int32_t keyboard_bottom,
    int32_t banner_height, uint32_t dpi, uint32_t visible_pages,
    HallJoyKeyboardWindowLayout* layout);

#ifdef __cplusplus
}
#endif
