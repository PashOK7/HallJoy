#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyNuPhyDeltaV1 {
    uint16_t code;
    uint16_t milli;
} HallJoyNuPhyDeltaV1;

typedef struct HallJoyNuPhyDepthDeltaV2 {
    uint16_t code;
    float depth;
} HallJoyNuPhyDepthDeltaV2;

enum {
    HALLJOY_NUPHY_IGNORE = 0,
    HALLJOY_NUPHY_INVALID = 1,
    HALLJOY_NUPHY_TRAVEL = 2,
    HALLJOY_NUPHY_RESET = 3
};

enum {
    HALLJOY_OPEN_AIR75_PACKET_BYTES = 64,
    HALLJOY_OPEN_AIR75_KEYS = 84,
    HALLJOY_OPEN_AIR75_OK = 0,
    HALLJOY_OPEN_AIR75_TRANSPORT = 1,
    HALLJOY_OPEN_AIR75_IDENTITY = 2,
    HALLJOY_OPEN_AIR75_FRAME = 3
};

typedef uint32_t (*HallJoyOpenAir75ExchangeV1)(void*, const uint8_t* request, uint8_t* reply);
uint32_t halljoy_open_air75_prove_v1(HallJoyOpenAir75ExchangeV1 exchange, void* context);
// Output points to a full HallJoy depth frame. Only success writes it.
uint32_t halljoy_open_air75_frame_v1(HallJoyOpenAir75ExchangeV1 exchange, void* context, float* output);
uint16_t halljoy_open_air75_key_v1(uint32_t slot);

uint16_t halljoy_nuphy_scale_v1(uint16_t vendor, uint16_t product);
uint32_t halljoy_nuphy_codes_v1(uint16_t vendor, uint16_t product, uint16_t* output, uint32_t capacity);
// Pass the complete Windows HID read. Only TRAVEL writes output.
uint8_t halljoy_nuphy_decode_v1(uint16_t vendor, uint16_t product,
    const uint8_t* report, uint32_t size, HallJoyNuPhyDeltaV1* output);

uint8_t halljoy_nuphy_decode_depth_v2(uint16_t vendor, uint16_t product,
    const uint8_t* report, uint32_t size, HallJoyNuPhyDepthDeltaV2* output);

#ifdef __cplusplus
}
#endif
