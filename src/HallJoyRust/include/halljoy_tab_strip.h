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
    HFONT font;
    int32_t caption_em;
    int32_t caption_weight;
    COLORREF background;
    COLORREF highlight;
    COLORREF border;
    COLORREF accent;
    COLORREF text;
    COLORREF muted;
    float camera;
    int32_t selected;
} HallJoyTabStripFrame;

#ifdef __cplusplus
bool halljoy_tab_strip_draw_v2(uint32_t token, const RECT* damage, const HallJoyTabStripFrame* frame,
    const HallJoyTabStripItem* items, uint32_t count);
#endif

#ifdef __cplusplus
}
#endif
