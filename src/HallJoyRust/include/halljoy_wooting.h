#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum { HALLJOY_WOOTING_V1 = 1, HALLJOY_WOOTING_V2 = 2, HALLJOY_WOOTING_KEY_COUNT = 0x484 };

uint32_t halljoy_wooting_protocol_v1(uint16_t vendor, uint16_t product, uint16_t usage_page);
uint32_t halljoy_wooting_codes_v1(uint16_t vendor, uint16_t product, uint16_t usage_page,
    uint16_t* output, uint32_t capacity);
// The report is one complete Windows HID read. On failure output is untouched.
uint32_t halljoy_wooting_decode_v1(uint16_t vendor, uint16_t product, uint16_t usage_page,
    const uint8_t* report, uint32_t size, uint16_t output[HALLJOY_WOOTING_KEY_COUNT]);
uint32_t halljoy_wooting_decode_depth_v2(uint16_t vendor, uint16_t product, uint16_t usage_page,
    const uint8_t* report, uint32_t size, float output[HALLJOY_WOOTING_KEY_COUNT]);

#ifdef __cplusplus
}
#endif
