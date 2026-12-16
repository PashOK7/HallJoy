#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
inline constexpr uint32_t HallJoyCaptionCentered = 1u;
inline constexpr uint32_t HallJoyCaptionEllipsis = 2u;
extern "C" {
int32_t halljoy_ui_caption_width_v1(const wchar_t* text, size_t length, int32_t em, int32_t weight);
bool halljoy_ui_caption_draw_v1(HDC dc, const RECT* bounds, const wchar_t* text, size_t length,
    int32_t em, int32_t weight, uint32_t color, uint32_t flags);
}
#endif
