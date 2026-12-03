#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyTabStripItem {
    RECT bounds;
    WCHAR title[128];
} HallJoyTabStripItem;

typedef struct HallJoyTabStripFrame {
    RECT client;
    RECT page;
    HBRUSH background;
    HBRUSH highlight;
    HPEN border;
    HPEN accent;
    HFONT font;
    COLORREF text;
    COLORREF muted;
    float camera;
    int32_t selected;
} HallJoyTabStripFrame;

void halljoy_tab_strip_draw_v1(HDC target, const HallJoyTabStripFrame* frame,
    const HallJoyTabStripItem* items, uint32_t count);

#ifdef __cplusplus
}
#endif
