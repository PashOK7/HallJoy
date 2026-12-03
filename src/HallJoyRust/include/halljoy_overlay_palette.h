#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Writes a top-down BGRA bitmap. Use -1 for the hue strip or 0..360 for the
// saturation/value field at a fixed hue.
uint32_t halljoy_overlay_palette_draw_v1(uint32_t* pixels, size_t count,
    uint32_t width, uint32_t height, int32_t hue_degrees);

#ifdef __cplusplus
}
#endif
