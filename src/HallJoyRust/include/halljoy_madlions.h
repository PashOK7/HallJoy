#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum { HALLJOY_MADLIONS_SLOTS = 75, HALLJOY_MADLIONS_CHUNKS = 19,
    HALLJOY_MADLIONS_PER_CHUNK = 4, HALLJOY_MADLIONS_REQUEST_BYTES = 33 };
enum { HALLJOY_MADLIONS_INVALID, HALLJOY_MADLIONS_SAMPLE, HALLJOY_MADLIONS_RETRY,
    HALLJOY_MADLIONS_RECONNECT };

typedef struct HallJoyMadlionsPollV1 {
    uint16_t raw[HALLJOY_MADLIONS_SLOTS];
    uint8_t failures[HALLJOY_MADLIONS_CHUNKS];
    uint8_t sweep;
} HallJoyMadlionsPollV1;

typedef struct HallJoyMadlionsRound {
    uint32_t error;
    uint8_t offset, reconnect;
    uint16_t reserved;
} HallJoyMadlionsRound;

HallJoyMadlionsRound halljoy_madlions_round_v1(uint16_t product, HallJoyMadlionsPollV1* state,
    void* context, uint32_t (*read)(void*, uint8_t, uint8_t reply[4096], uint32_t* bytes),
    void (*publish)(void*, uint8_t, const float depths[HALLJOY_MADLIONS_PER_CHUNK]));
uint64_t halljoy_madlions_layout_v1(uint16_t vendor, uint16_t product);
uint32_t halljoy_madlions_slot_count_v1(uint16_t vendor, uint16_t product);
uint16_t halljoy_madlions_hid_v1(uint16_t product, uint8_t slot);
uint8_t halljoy_madlions_request_v1(uint16_t product, uint8_t offset,
    uint8_t output[HALLJOY_MADLIONS_REQUEST_BYTES]);
uint32_t halljoy_madlions_plan_v1(uint16_t product, HallJoyMadlionsPollV1* state);
// A null reply records a failed transport attempt and zeroes the failed chunk.
uint8_t halljoy_madlions_apply_v1(uint16_t product, HallJoyMadlionsPollV1* state,
    uint8_t offset, const uint8_t* reply, uint32_t size, uint16_t milli[HALLJOY_MADLIONS_PER_CHUNK]);
uint8_t halljoy_madlions_apply_depth_v2(uint16_t product, HallJoyMadlionsPollV1* state,
    uint8_t offset, const uint8_t* reply, uint32_t size, float output[HALLJOY_MADLIONS_PER_CHUNK]);
uint8_t halljoy_mad68pr_edge_matches(uint8_t down, uint16_t threshold, uint16_t before, uint16_t current);
uint8_t halljoy_mad68pr_post_sweep(uint16_t before, uint16_t current, uint16_t threshold);
uint8_t halljoy_mad68pr_depth(const uint8_t payload[20], uint16_t output[5]);
uint8_t halljoy_mad68_dual_fragment(const uint8_t* bytes, size_t size, uint64_t now,
    uint8_t* pending, uint8_t* key, uint8_t* low, uint64_t* timestamp, uint8_t* outputKey, uint16_t* raw);

#ifdef __cplusplus
}
#endif
