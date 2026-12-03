#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HALLJOY_K4_DEPTH_PACKET_BYTES = 32,
    HALLJOY_K4_DEPTH_MAX_PAGES = 23,
    HALLJOY_K4_DEPTH_SLOTS = 114
};

// The OS adapter owns the HID report ID byte and verifies the transport length.
uint32_t halljoy_k4_depth_request_v1(uint32_t travel, uint8_t output[HALLJOY_K4_DEPTH_PACKET_BYTES]);
uint32_t halljoy_k4_depth_status_v1(const uint8_t reply[HALLJOY_K4_DEPTH_PACKET_BYTES]);
// Returns 0 for rejection, 1 for another page, or 2 for the last page.
uint32_t halljoy_k4_depth_page_v1(const uint8_t reply[HALLJOY_K4_DEPTH_PACKET_BYTES], uint32_t index);
// Rejected frames leave output untouched. At least count packets must be readable.
uint32_t halljoy_k4_depth_decode_v1(const uint8_t reports[][HALLJOY_K4_DEPTH_PACKET_BYTES], uint32_t count,
    uint16_t output[HALLJOY_K4_DEPTH_SLOTS]);
typedef struct HallJoyK4SparseV1 {
    uint16_t depth[HALLJOY_K4_DEPTH_SLOTS];
    uint32_t session, sequence, next_page, next_slot;
    uint8_t complete;
} HallJoyK4SparseV1;
int32_t halljoy_k4_sparse_append_v1(HallJoyK4SparseV1* state, const uint8_t packet[HALLJOY_K4_DEPTH_PACKET_BYTES]);
uint32_t halljoy_k4_onboard_frame_v1(const uint8_t* bytes, size_t size, uint32_t session,
    uint32_t* sequence, uint32_t* missing, uint8_t* have_sequence, uint16_t output[HALLJOY_K4_DEPTH_SLOTS]);

#ifdef __cplusplus
}
#endif
