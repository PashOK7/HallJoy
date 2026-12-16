#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyOverlayControl {
    HJ_OVERLAY_STRENGTH, HJ_OVERLAY_SIZE, HJ_OVERLAY_SHADOW, HJ_OVERLAY_INTERVAL,
    HJ_OVERLAY_DIRECTION, HJ_OVERLAY_DEPTH, HJ_OVERLAY_FONT, HJ_OVERLAY_EFFECT
};
// Returns -1 on invalid or unchanged input. Only user edits go through this path.
int32_t halljoy_overlay_change_v1(uint32_t control, uint32_t current, int32_t input);
uint32_t halljoy_overlay_strengths_v1(int32_t version, uint32_t flags, int32_t rimDefault, int32_t values[7]);

typedef struct HallJoyOverlayRect { int32_t left, top, right, bottom; } HallJoyOverlayRect;
typedef struct HallJoyOverlayRegions { HallJoyOverlayRect sv, hue; } HallJoyOverlayRegions;
typedef struct HallJoyOverlayHsv { double hue, saturation, value; } HallJoyOverlayHsv;
typedef struct HallJoyOverlayActions {
    HallJoyOverlayRect toggle, open, address;
    uint32_t multiline;
} HallJoyOverlayActions;
typedef struct HallJoyOverlayFields {
    HallJoyOverlayRect labels[3], controls[3];
    int32_t height;
} HallJoyOverlayFields;
HallJoyOverlayActions halljoy_overlay_actions(uint32_t dpi, int32_t width,
    int32_t toggle, int32_t open, int32_t url, int32_t copy);
HallJoyOverlayFields halljoy_overlay_fields(uint32_t dpi, int32_t width,
    int32_t port, int32_t direction, int32_t depth);
typedef struct HallJoyOverlayColorRow {
    HallJoyOverlayRect preview, palette, label, hex;
    int32_t next;
} HallJoyOverlayColorRow;
HallJoyOverlayColorRow halljoy_overlay_color_row(uint32_t dpi, int32_t x, int32_t y, int32_t width);
HallJoyOverlayRegions halljoy_overlay_regions(const HallJoyOverlayRect* rect);
uint32_t halljoy_overlay_drag(const HallJoyOverlayRegions* regions, HallJoyOverlayHsv* hsv,
    int32_t x, int32_t y, uint32_t hue);

// Writes a top-down BGRA bitmap. Use -1 for the hue strip or 0..360 for the
// saturation/value field at a fixed hue.
uint32_t halljoy_overlay_palette_draw_v1(uint32_t* pixels, size_t count,
    uint32_t width, uint32_t height, int32_t hue_degrees);

#ifdef __cplusplus
}
#endif
