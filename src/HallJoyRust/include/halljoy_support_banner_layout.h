#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <windows.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoySupportBannerMetrics {
    int32_t width;
    uint32_t dpi, kind;
    bool dismissible, show_close, show_log;
    int32_t join, copy, log, mode, prompt;
} HallJoySupportBannerMetrics;

typedef struct HallJoySupportBannerLayout {
    RECT title, body, join, copy, log, qr, mode, close;
    int32_t height;
} HallJoySupportBannerLayout;

typedef int32_t (*HallJoySupportBannerMeasure)(void* context, bool heading, int32_t width);

HallJoySupportBannerLayout halljoy_support_banner_layout_v1(
    const HallJoySupportBannerMetrics* metrics, HallJoySupportBannerMeasure measure, void* context);

#ifdef __cplusplus
}
#endif
