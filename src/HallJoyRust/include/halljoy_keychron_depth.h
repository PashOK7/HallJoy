#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HALLJOY_K4_DEPTH_PACKET_BYTES = 32,
    HALLJOY_K4_DEPTH_SLOTS = 114
};

typedef enum HallJoyK4DepthResultV1 {
    HALLJOY_K4_DEPTH_OK = 0,
    HALLJOY_K4_DEPTH_UNVERIFIED = 1,
    HALLJOY_K4_DEPTH_CANCELLED = 2,
    HALLJOY_K4_DEPTH_FLUSH = 3,
    HALLJOY_K4_DEPTH_EXCHANGE = 4,
    HALLJOY_K4_DEPTH_STATUS = 5,
    HALLJOY_K4_DEPTH_READ = 6,
    HALLJOY_K4_DEPTH_FRAME_DEADLINE = 7,
    HALLJOY_K4_DEPTH_INVALID_FRAME = 8
} HallJoyK4DepthResultV1;

// Zero-initialize for each opened handle. A failed operation revokes proof.
typedef struct HallJoyK4DepthSessionV1 {
    uint8_t verified;
} HallJoyK4DepthSessionV1;

// Callbacks are synchronous. The adapter verifies the report length and ID.
typedef struct HallJoyK4DepthPortV1 {
    void* context;
    uint64_t (*now)(void*);
    uint32_t (*cancelled)(void*);
    uint32_t (*flush)(void*);
    uint32_t (*exchange)(void*, const uint8_t*, uint8_t*);
    uint32_t (*read)(void*, uint8_t*);
} HallJoyK4DepthPortV1;

uint32_t halljoy_k4_session_prove_v1(HallJoyK4DepthSessionV1*, const HallJoyK4DepthPortV1*);
uint32_t halljoy_k4_session_read_v1(HallJoyK4DepthSessionV1*, const HallJoyK4DepthPortV1*,
    uint16_t output[HALLJOY_K4_DEPTH_SLOTS]);
uint32_t halljoy_k4_session_read_depth_v2(HallJoyK4DepthSessionV1*, const HallJoyK4DepthPortV1*,
    float output[HALLJOY_K4_DEPTH_SLOTS]);

uint32_t halljoy_k4_pump_v1(HallJoyK4DepthSessionV1*, const HallJoyK4DepthPortV1*,
    void* context, void (*publish)(void*, const float*));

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
