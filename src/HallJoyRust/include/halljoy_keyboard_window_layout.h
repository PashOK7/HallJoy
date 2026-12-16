#pragma once
#include <windows.h>
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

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

typedef struct HallJoyKeyboardPreviewMetrics {
    HallJoyKeyTransform transform;
    int32_t width, height;
} HallJoyKeyboardPreviewMetrics;

HallJoyKeyboardPreviewMetrics halljoy_keyboard_preview_metrics_v1(const RECT* client,
    uint32_t dpi, int32_t rightmost_key, int32_t lowest_key, bool mouse_visible);

typedef struct HallJoyMousePreviewLayout {
    RECT body;
    RECT slots[7]; // Left, right, wheel click, side 1, side 2, wheel up, wheel down.
} HallJoyMousePreviewLayout;

void halljoy_mouse_preview_layout_v1(const RECT* panel, uint32_t dpi, HallJoyMousePreviewLayout* layout);
const uint8_t* halljoy_mouse_preview_bgra_v1(uint32_t* width, uint32_t* height);

enum HallJoyPreviewGlowTarget { HallJoyPreviewGlowNone, HallJoyPreviewGlowKeyboard, HallJoyPreviewGlowMouse };

typedef struct HallJoyPreviewGlowState {
    float from[2];
    uint32_t started;
    uint32_t target;
} HallJoyPreviewGlowState;

typedef struct HallJoyPreviewGlowFrame {
    float keyboard, mouse;
    uint32_t animating;
} HallJoyPreviewGlowFrame;

typedef struct HallJoyPreviewGlowTexture {
    uint32_t width, height, padding, slice;
} HallJoyPreviewGlowTexture;

bool halljoy_preview_glow_select_v1(HallJoyPreviewGlowState* state, uint32_t target, uint32_t now);
HallJoyPreviewGlowFrame halljoy_preview_glow_sample_v1(const HallJoyPreviewGlowState* state, uint32_t now);
const uint8_t* halljoy_preview_glow_bgra_v1(bool mouse, HallJoyPreviewGlowTexture* info);

typedef struct HallJoyKeyboardPreviewSurface {
    HallJoyKeyboardPreviewMetrics metrics;
    RECT housing;
    HallJoyMousePreviewLayout mouse;
    int32_t bottom;
    int32_t minimum_bottom, maximum_bottom;
} HallJoyKeyboardPreviewSurface;

void halljoy_keyboard_preview_surface_v1(const RECT* client, uint32_t dpi, const RECT* key_extent,
    float mouse_progress, HallJoyKeyboardPreviewSurface* surface);

void halljoy_keyboard_canvas_bounds_v1(const RECT* client, const RECT* keyboard,
    const RECT* mouse, uint32_t dpi, RECT* bounds);
void halljoy_key_outline_points_v1(const RECT* bounds, int32_t notch_x, int32_t notch_y, POINT* points);
void halljoy_keyboard_surface_key_rect_v1(const HallJoyKeyTransform* transform,
    int32_t x, int32_t y, int32_t width, int32_t height, RECT* bounds);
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
