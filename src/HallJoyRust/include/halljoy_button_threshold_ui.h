#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HallJoyThresholdDown, HallJoyThresholdMove, HallJoyThresholdUp,
};
enum {
    HallJoyThresholdVisible = 1, HallJoyThresholdCaptured = 2,
};
enum {
    HallJoyThresholdIgnore, HallJoyThresholdBegin, HallJoyThresholdUpdate,
    HallJoyThresholdCommit, HallJoyThresholdToggle, HallJoyThresholdCancel,
};
enum {
    HallJoyThresholdFinishNone, HallJoyThresholdFinishCommit, HallJoyThresholdFinishRestore,
    HallJoyThresholdFinishDiscard,
};

typedef struct HallJoyThresholdRect {
    int32_t left, top, right, bottom;
} HallJoyThresholdRect;

typedef struct HallJoyThresholdLayout {
    HallJoyThresholdRect label, slider, toggle_row, hint;
} HallJoyThresholdLayout;

typedef struct HallJoyThresholdDrag {
    uint64_t revision;
    float original;
    uint16_t hid;
    uint8_t original_override, active;
} HallJoyThresholdDrag;

typedef struct HallJoyThresholdPointer {
    uint64_t revision;
    int32_t x, y;
    uint16_t hid;
    uint8_t event, flags;
} HallJoyThresholdPointer;

HallJoyThresholdLayout halljoy_config_threshold_layout(uint32_t dpi, int32_t vertical_offset, uint32_t selected);
int32_t halljoy_config_threshold_fit_v1(HallJoyThresholdLayout* layout, int32_t right,
    int32_t label_height, int32_t hint_height);
int32_t halljoy_config_threshold_section_height(uint32_t dpi, uint32_t selected);
uint32_t halljoy_config_threshold_pointer(const HallJoyThresholdLayout* layout, const HallJoyThresholdRect* toggle,
    const HallJoyThresholdDrag* drag, const HallJoyThresholdPointer* input);
uint32_t halljoy_config_threshold_finish(HallJoyThresholdDrag* drag, uint64_t current_revision, uint32_t commit);

#ifdef __cplusplus
}
#endif
