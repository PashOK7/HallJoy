#pragma once
#include <windows.h>
#include <stdint.h>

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
void halljoy_page_round_box_plan_v1(const RECT* bounds, uint32_t fill, uint32_t border,
    float radius, uint32_t alpha, HallJoyPagePaintPlan* plan);
void halljoy_page_button_plan_v1(const RECT* bounds, const HallJoyPageControlTheme* theme,
    bool hot, bool pressed, bool enabled, bool chip, HallJoyPagePaintPlan* plan);
void halljoy_page_checkbox_plan_v1(const RECT* bounds, const HallJoyPageControlTheme* theme,
    uint32_t dpi, bool checked, bool enabled, HallJoyPagePaintPlan* plan);
void halljoy_page_slider_plan_v1(const RECT* bounds, uint32_t accent, uint32_t border,
    int32_t minimum, int32_t maximum, int32_t value, HallJoyPagePaintPlan* plan);
int32_t halljoy_page_slider_value_v1(const RECT* bounds, int32_t minimum, int32_t maximum, int32_t x);
}
#endif
