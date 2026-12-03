#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyProfileSelectorPlacement {
    RECT bounds;
    uint32_t mode;
} HallJoyProfileSelectorPlacement;

void halljoy_profile_selector_place_v1(int32_t client_right, const RECT* last_tab,
    uint32_t dpi, HallJoyProfileSelectorPlacement* output);

uint32_t halljoy_tabs_layout_v1(int32_t width, int32_t row_height, uint32_t dpi,
    uint32_t reserve_profile, const int32_t* widths, RECT* tabs, uint32_t count);

#ifdef __cplusplus
}
#endif
