#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyUiPalette {
    uint32_t window, panel, control, text, muted, border, accent;
} HallJoyUiPalette;

extern const HallJoyUiPalette halljoy_ui_palette_v1;

#ifdef __cplusplus
}
#endif
