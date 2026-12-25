#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyConfigLayoutRect {
    int32_t left, top, right, bottom;
} HallJoyConfigLayoutRect;

typedef struct HallJoyConfigEditorLayout {
    HallJoyConfigLayoutRect unique, separate, separate_notice, invert, info, graph, weight;
    HallJoyConfigLayoutRect mode_label, preset_label, mode, preset, reset;
} HallJoyConfigEditorLayout;

typedef struct HallJoyConfigEditorWidths {
    int32_t mode_label, preset_label, mode, preset;
} HallJoyConfigEditorWidths;

typedef struct HallJoyCurveToolbar {
    HallJoyConfigLayoutRect mode_label, mode, preset_label, preset, reset;
} HallJoyCurveToolbar;
HallJoyCurveToolbar halljoy_config_mouse_toolbar(uint32_t dpi, int32_t x, int32_t y,
    int32_t width, int32_t label, int32_t mode);
#if defined(_WIN32) && defined(__cplusplus)
bool halljoy_curve_reset_draw(void* dc, const void* bounds, uint32_t dpi, uint32_t accent,
    bool hot, bool pressed, bool enabled);
#endif

enum {
    HallJoyConfigTranslated = 1, HallJoyConfigBlockEnabled = 2, HallJoyConfigShortcutSet = 4,
    HallJoyConfigShortcutError = 8, HallJoyConfigPrivilegeWarning = 16,
    HallJoyConfigSparkVisible = 32, HallJoyConfigStatusVisible = 64, HallJoyConfigOnboardVisible = 128
};

enum {
    HallJoyConfigNoControl, HallJoyConfigSnap, HallJoyConfigPriority, HallJoyConfigBlock,
    HallJoyConfigAltTab, HallJoyConfigShortcut, HallJoyConfigClear, HallJoyConfigSparkMode,
    HallJoyConfigSparkRows, HallJoyConfigSlider, HallJoyConfigOnboard
};

typedef struct HallJoyConfigLowerInput {
    uint32_t dpi;
    int32_t client_width, header_offset, extra_height, threshold_height, warning_height;
    uint32_t flags;
} HallJoyConfigLowerInput;

typedef struct HallJoyConfigLowerLayout {
    HallJoyConfigLayoutRect snap, priority, block, sensitivity_label, sensitivity_slider, sensitivity_chip;
    HallJoyConfigLayoutRect block_allow, shortcut_label, shortcut, shortcut_clear, shortcut_error, block_rail;
    HallJoyConfigLayoutRect privilege, spark_mode_label, spark_mode, spark_rows_label, spark_rows, status, onboard;
    HallJoyConfigLayoutRect block_clip;
    int32_t block_extent, content_bottom;
    uint32_t flags;
} HallJoyConfigLowerLayout;

HallJoyConfigEditorLayout halljoy_config_editor_layout(uint32_t dpi, int32_t client_width,
    int32_t header_offset, int32_t graph_width, int32_t extra_height, const HallJoyConfigEditorWidths* widths);
int32_t halljoy_config_header_offset(uint32_t dpi, uint32_t compact, int32_t separate_height);
HallJoyConfigLayoutRect halljoy_config_curve_switch(const HallJoyConfigLayoutRect* row);
int32_t halljoy_config_warning_width(uint32_t dpi, int32_t client_width);
HallJoyConfigLowerLayout halljoy_config_lower_layout(const HallJoyConfigLowerInput* input);
typedef struct HallJoyConfigLabelWidths {
    int32_t snap, block, allow, priority, sensitivity, shortcut, clear, spark_mode, spark_rows;
} HallJoyConfigLabelWidths;
void halljoy_config_fit_lower_v1(HallJoyConfigLowerLayout* layout, uint32_t dpi, int32_t width,
    const HallJoyConfigLabelWidths* text);
void halljoy_config_finish_lower_layout(HallJoyConfigLowerLayout* layout, uint32_t dpi, float reveal);
uint32_t halljoy_config_lower_hit(const HallJoyConfigLowerLayout* layout, int32_t x, int32_t y);
int32_t halljoy_config_sensitivity_to_slider(float value);
float halljoy_config_slider_to_sensitivity(int32_t position);

#ifdef __cplusplus
}
#endif
