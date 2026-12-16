#pragma once
#include <windows.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyPageShape {
    HallJoyPageRounded,
    HallJoyPageEllipse,
    HallJoyPageLine
};

enum HallJoyPageCaptionAlign {
    HallJoyPageCaptionNone,
    HallJoyPageCaptionLeft,
    HallJoyPageCaptionCenter
};

typedef struct HallJoyPageControlTheme {
    uint32_t background, border, accent, text, muted;
} HallJoyPageControlTheme;

typedef struct HallJoyPagePaintCommand {
    uint32_t shape;
    float x, y, width, height; // For lines, width and height are signed deltas.
    float radius;
    uint32_t fill, stroke; // Packed ARGB.
    float stroke_width;
} HallJoyPagePaintCommand;

typedef struct HallJoyPagePaintPlan {
    uint32_t count;
    HallJoyPagePaintCommand commands[3];
    RECT caption;
    uint32_t caption_color; // COLORREF.
    uint32_t caption_align;
} HallJoyPagePaintPlan;

// State arguments use C++ bool / Rust bool (one byte).
#ifdef __cplusplus
RECT halljoy_page_raster_bounds_v1(const HallJoyPagePaintPlan* plan);
bool halljoy_page_raster_paint_v1(const HallJoyPagePaintPlan* plan, const RECT* bounds,
    uint8_t* bytes, size_t length, bool half_pixel_aligned);
void halljoy_page_round_box_plan_v1(const RECT* bounds, uint32_t fill, uint32_t border,
    float radius, uint32_t alpha, HallJoyPagePaintPlan* plan);
void halljoy_page_button_plan_v1(const RECT* bounds, const HallJoyPageControlTheme* theme,
    bool hot, bool pressed, bool enabled, bool chip, HallJoyPagePaintPlan* plan);
void halljoy_page_checkbox_plan_v1(const RECT* bounds, const HallJoyPageControlTheme* theme,
    uint32_t dpi, bool checked, bool enabled, HallJoyPagePaintPlan* plan);
void halljoy_page_slider_plan_v1(const RECT* bounds, uint32_t accent, uint32_t border,
    int32_t minimum, int32_t maximum, int32_t value, HallJoyPagePaintPlan* plan);
typedef struct HallJoySliderRow {
    RECT label, slider, value;
    int32_t nextY;
    bool stacked;
} HallJoySliderRow;
void halljoy_overlay_slider_v1(int32_t x, int32_t y, int32_t width, uint32_t dpi,
    int32_t labelWidth, int32_t wrappedHeight, bool interval, HallJoySliderRow* out);
void halljoy_slider_row_v1(int32_t x, int32_t y, int32_t width, uint32_t dpi,
    int32_t labelWidth, int32_t wrappedHeight, bool checkbox, bool compact, HallJoySliderRow* out);
int32_t halljoy_page_slider_value_v1(const RECT* bounds, int32_t minimum, int32_t maximum, int32_t x);
bool halljoy_page_parse_slider_number_v1(const uint16_t* text, size_t length, uint32_t decimals,
    int32_t minimum, int32_t maximum, int32_t* ticks);
}
#endif
