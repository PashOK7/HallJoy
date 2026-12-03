#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyNuPhyDeltaV1 {
    uint16_t code;
    uint16_t milli;
} HallJoyNuPhyDeltaV1;

enum {
    HALLJOY_NUPHY_IGNORE = 0,
    HALLJOY_NUPHY_INVALID = 1,
    HALLJOY_NUPHY_TRAVEL = 2,
    HALLJOY_NUPHY_RESET = 3
};

uint16_t halljoy_nuphy_scale_v1(uint16_t vendor, uint16_t product);
uint32_t halljoy_nuphy_codes_v1(uint16_t vendor, uint16_t product, uint16_t* output, uint32_t capacity);
// Pass the complete Windows HID read. Only TRAVEL writes output.
uint8_t halljoy_nuphy_decode_v1(uint16_t vendor, uint16_t product,
    const uint8_t* report, uint32_t size, HallJoyNuPhyDeltaV1* output);

#ifdef __cplusplus
}
#endif
