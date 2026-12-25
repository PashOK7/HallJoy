#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

// depths points at halljoy::keycode::kCount floats.
uint16_t halljoy_physical_binding_v1(const float* depths, const uint16_t* visible, size_t count);
void halljoy_capture_reset_v1(uint8_t enable, uint8_t held);
uint64_t halljoy_capture_token_v1(void);
uint8_t halljoy_capture_sample_v1(uint64_t token, uint16_t winner, float depth);
uint32_t halljoy_capture_take_v1(void);

#ifdef __cplusplus
}
#endif
