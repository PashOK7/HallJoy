#pragma once
#include <stdint.h>
#include <stdbool.h>
#include "halljoy_keychron_depth.h"

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HALLJOY_KEYCHRON_FAR_PACKET_BYTES = 32,
    HALLJOY_KEYCHRON_FAR_PAGE_BYTES = 30,
    HALLJOY_KEYCHRON_FAR_MAX_SLOTS = 132,
    HALLJOY_KEYCHRON_FAR_MAX_PAGES = 5,
    HALLJOY_KEYCHRON_VERSION_FAR = 1,
    HALLJOY_KEYCHRON_VERSION_LEGACY = 2
};

uint32_t halljoy_keychron_far_request_v1(uint32_t travel, uint8_t output[HALLJOY_KEYCHRON_FAR_PACKET_BYTES]);
uint32_t halljoy_keychron_version_v1(const uint8_t packet[HALLJOY_KEYCHRON_FAR_PACKET_BYTES], uint8_t* version);
// A rejected call leaves output untouched. The two buffers must not overlap.
uint32_t halljoy_keychron_far_decode_v1(uint8_t rows, uint8_t columns,
    const uint8_t packets[][HALLJOY_KEYCHRON_FAR_PACKET_BYTES], uint32_t count,
    uint16_t* output, uint32_t slots);

// Each schedule buffer must have slots entries and must not overlap.
uint32_t halljoy_keychron_legacy_schedule_v1(uint32_t slots, uint32_t group,
    const uint16_t* hids, const uint8_t* down, const uint8_t* cached, uint8_t* output);
uint32_t halljoy_keychron_legacy_request_v1(uint8_t rows, uint8_t columns, uint32_t slot,
    uint8_t output[HALLJOY_KEYCHRON_FAR_PACKET_BYTES]);
uint32_t halljoy_keychron_legacy_reply_v1(const uint8_t packet[HALLJOY_KEYCHRON_FAR_PACKET_BYTES],
    uint8_t version, uint8_t* raw, uint16_t* milli);

uint32_t halljoy_keychron_far_decode_depth_v2(uint8_t rows, uint8_t columns,
    const uint8_t packets[][HALLJOY_KEYCHRON_FAR_PACKET_BYTES], uint32_t count,
    float* output, uint32_t slots);
uint32_t halljoy_keychron_legacy_reply_depth_v2(const uint8_t* packet, uint8_t version,
    uint8_t* raw, float* depth);

typedef struct HallJoyKeychronStockTravel {
    uint8_t version;
    uint8_t floor;
    uint16_t maximum;
} HallJoyKeychronStockTravel;

uint32_t halljoy_keychron_open_v2(const HallJoyK4DepthPortV1* port, uint16_t vid, uint16_t pid,
    bool farOnly, HallJoyKeychronStockTravel* stock, uint8_t* rejectedVersion);
bool halljoy_keychron_round_v2(const HallJoyK4DepthPortV1* port, uint8_t rows, uint8_t columns,
    const uint16_t* hids, uint32_t protocol, const HallJoyKeychronStockTravel* stock,
    uint32_t* group, const uint8_t* down, uint8_t* active, float* depths);

typedef uint32_t (*HallJoyKeychronExchange)(void* context, const uint8_t* request, uint8_t* reply);
uint32_t halljoy_keychron_stock_open_v1(uint16_t vid, uint16_t pid, const uint8_t* version,
    void* context, HallJoyKeychronExchange exchange, HallJoyKeychronStockTravel* output);
uint32_t halljoy_keychron_stock_sample_v1(const HallJoyKeychronStockTravel* stock,
    const uint8_t* request, const uint8_t* reply, uint8_t* active, float* depth);

#ifdef __cplusplus
}
#endif
