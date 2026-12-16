#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum { HALLJOY_RAZER_KEY_COUNT = 0x484 };

uint8_t halljoy_razer_report_id_v1(uint16_t vendor, uint16_t product);
uint32_t halljoy_razer_codes_v1(uint16_t* output, uint32_t capacity);
// The report is one complete HID read. On failure output is untouched.
uint32_t halljoy_razer_decode_v1(uint16_t vendor, uint16_t product,
    const uint8_t* report, uint32_t size, uint16_t output[HALLJOY_RAZER_KEY_COUNT]);
uint32_t halljoy_razer_decode_depth_v2(uint16_t vendor, uint16_t product,
    const uint8_t* report, uint32_t size, float output[HALLJOY_RAZER_KEY_COUNT]);
uint32_t halljoy_tartarus_decode_depth(const uint8_t report[21], float output[20]);
uint32_t halljoy_tartarus_decode(const uint8_t report[21], uint16_t output[20]);

#ifdef __cplusplus
}
#endif
