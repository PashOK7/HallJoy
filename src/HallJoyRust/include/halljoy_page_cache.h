#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyPageCache HallJoyPageCache;

typedef struct HallJoyPageCacheViewport {
    int32_t scroll_y;
    int32_t height;
    int32_t overscan;
} HallJoyPageCacheViewport;

enum HallJoyPageCacheResult {
    HallJoyPageCacheFailed = 0,
    HallJoyPageCacheReady = 1,
    HallJoyPageCacheDraw = 2,
    HallJoyPageCacheBusy = 3
};

uint32_t halljoy_page_cache_prepare_v1(HallJoyPageCache** slot, HDC reference,
    int32_t width, int32_t height, uint32_t dirty, HDC* dc);
uint32_t halljoy_page_cache_prepare_viewport_v1(HallJoyPageCache** slot, HDC reference,
    int32_t width, int32_t height, uint32_t dirty, const HallJoyPageCacheViewport* viewport,
    HDC* dc, RECT* draw_bounds);
uint32_t halljoy_page_cache_finish_v1(HallJoyPageCache* cache);
uint32_t halljoy_page_cache_blit_v1(const HallJoyPageCache* cache, HDC target,
    int32_t width, int32_t height, int32_t scroll_y);
uint32_t halljoy_page_cache_allocations_v1(const HallJoyPageCache* cache);
void halljoy_page_cache_destroy_v1(HallJoyPageCache* cache);

#ifdef __cplusplus
}
#endif
