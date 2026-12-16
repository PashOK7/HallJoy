#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HallJoyConfigCurveShowToggle = 1,
    HallJoyConfigCurveShowThreshold = 2
};

typedef struct HallJoyConfigCurveAction {
    uint32_t pad, action;
} HallJoyConfigCurveAction;

typedef struct HallJoyConfigCurveSelection {
    int32_t row;
    uint32_t flags;
} HallJoyConfigCurveSelection;

typedef struct HallJoyConfigCurveGraphSize {
    int32_t width, extra_height;
} HallJoyConfigCurveGraphSize;

typedef struct HallJoyConfigCurveRowRect {
    int32_t left, top, right, bottom;
} HallJoyConfigCurveRowRect;

HallJoyConfigCurveSelection halljoy_config_curve_selection(
    uint32_t override_enabled, uint32_t separate_saved,
    const HallJoyConfigCurveAction* actions, uint32_t count, HallJoyConfigCurveAction preferred);
HallJoyConfigCurveGraphSize halljoy_config_curve_graph_size(uint32_t dpi, int32_t client_width, uint32_t sidebar_count);
HallJoyConfigCurveRowRect halljoy_config_curve_row_rect(uint32_t dpi, int32_t graph_right, int32_t graph_top, uint32_t row);
int32_t halljoy_config_curve_row_at(
    uint32_t dpi, int32_t graph_right, int32_t graph_top, uint32_t count, int32_t x, int32_t y);

#ifdef __cplusplus
}
#endif
