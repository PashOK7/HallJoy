#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyOverlaySpanV1 { size_t offset, length; } HallJoyOverlaySpanV1;
typedef struct HallJoyOverlayHttpRequestV1 {
    HallJoyOverlaySpanV1 target, origin, cookie, host;
    size_t frame_bytes;
    uint32_t keep_alive;
} HallJoyOverlayHttpRequestV1;

enum HallJoyOverlayHttpResultV1 {
    HALLJOY_OVERLAY_NEED_MORE, HALLJOY_OVERLAY_READY, HALLJOY_OVERLAY_BAD_REQUEST,
    HALLJOY_OVERLAY_METHOD_NOT_ALLOWED, HALLJOY_OVERLAY_TARGET_TOO_LONG,
    HALLJOY_OVERLAY_HEADER_TOO_LARGE, HALLJOY_OVERLAY_PAYLOAD_TOO_LARGE
};

uint32_t halljoy_overlay_http_parse_v1(const char* data, size_t size, HallJoyOverlayHttpRequestV1* request);
uint32_t halljoy_overlay_origin_allowed_v1(const char* host, size_t host_size, const char* origin, size_t origin_size, uint16_t port);
uint32_t halljoy_overlay_session_cookie_v1(const char* cookie, size_t size, const char* secret, size_t secret_size);
enum { HALLJOY_OVERLAY_METRIC_COUNT = 10, HALLJOY_OVERLAY_EFFECT_COUNT = 7 };
uint32_t halljoy_overlay_client_metrics_v1(const char* data, size_t size, uint64_t (*output)[HALLJOY_OVERLAY_METRIC_COUNT]);

typedef struct HallJoyOverlaySettingsV1 {
    uint64_t tick;
    uint32_t accent, label_color, flags;
    uint32_t strengths[HALLJOY_OVERLAY_EFFECT_COUNT];
    uint32_t refresh_ms, top_down, raw_depth, font, label_size, shadow;
} HallJoyOverlaySettingsV1;

typedef struct HallJoyOverlayKeyV1 {
    const uint16_t* label;
    size_t label_len;
    uint32_t hid, row, y, x, w, h, notch_w, notch_y, raw, output;
} HallJoyOverlayKeyV1;

typedef struct HallJoyOverlayKeysV1 {
    const void* context;
    size_t count;
    void (*read)(const void* context, size_t index, HallJoyOverlayKeyV1* key);
} HallJoyOverlayKeysV1;

size_t halljoy_overlay_state_json_v1(const HallJoyOverlaySettingsV1* settings,
    const HallJoyOverlayKeysV1* keys, char* output, size_t capacity);

#ifdef __cplusplus
}
#endif
