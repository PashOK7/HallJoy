#ifndef HALLJOY_RUST_MAPPING_H
#define HALLJOY_RUST_MAPPING_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HALLJOY_MAPPING_KEY_COUNT = 0x484,
    HALLJOY_MAPPING_AXES = 4,
    HALLJOY_MAPPING_SIDES = 10,
    HALLJOY_MAPPING_SIDE_CAPACITY = 8,
    HALLJOY_MAPPING_COMPOUND_KEY = 0x8000,
    HALLJOY_MAPPING_BUTTONS = 15,
    HALLJOY_MAPPING_ACTIONS = 25,
    HALLJOY_MAPPING_MASK_CHUNKS = 19
};

typedef struct HallJoyMappingConfigV1 {
    // A stick direction or trigger may OR HALLJOY_MAPPING_COMPOUND_KEY into each group member.
    uint16_t sides[HALLJOY_MAPPING_SIDES][HALLJOY_MAPPING_SIDE_CAPACITY];
    uint64_t button_masks[HALLJOY_MAPPING_BUTTONS][HALLJOY_MAPPING_MASK_CHUNKS];
    uint8_t snappy_joystick;
    uint8_t last_key_priority;
    float sensitivity;
} HallJoyMappingConfigV1;

typedef struct HallJoyMappingInputV1 {
    const float* filtered;
    const float* button_thresholds;
    const float* action_filtered[HALLJOY_MAPPING_ACTIONS];
    float mouse_axes[2];
    uint8_t mouse_enabled;
    uint8_t mouse_target;
} HallJoyMappingInputV1;

typedef struct HallJoyMappingStateV1 {
    float minus_valley[HALLJOY_MAPPING_AXES];
    float plus_valley[HALLJOY_MAPPING_AXES];
    uint8_t previous_minus[HALLJOY_MAPPING_AXES];
    uint8_t previous_plus[HALLJOY_MAPPING_AXES];
    int8_t last_direction[HALLJOY_MAPPING_AXES];
} HallJoyMappingStateV1;

typedef struct HallJoyMappingFrameV1 {
    uint64_t buttons;
    int16_t axes[HALLJOY_MAPPING_AXES];
    uint8_t triggers[2];
} HallJoyMappingFrameV1;

// Zero-initialize state per pad when starting or resetting a mapping generation.
// Each non-null input row has HALLJOY_MAPPING_KEY_COUNT floats. A null action row
// uses the base row. All input storage stays readable for the call. State and
// output must be writable and separate from all other data. Returns 1 on success.
// A rejected call returns 0 and leaves state and output untouched.
uint32_t halljoy_rust_build_frame_v1(const HallJoyMappingConfigV1* config,
    const HallJoyMappingInputV1* input, HallJoyMappingStateV1* state,
    HallJoyMappingFrameV1* output);

#ifdef __cplusplus
}
#endif

#endif
