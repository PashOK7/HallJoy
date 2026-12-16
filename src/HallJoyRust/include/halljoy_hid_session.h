#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyHidReadEvent {
    HALLJOY_HID_IGNORE, HALLJOY_HID_INVALID, HALLJOY_HID_TRAVEL, HALLJOY_HID_CONTROL,
    HALLJOY_HID_IO_TIMEOUT, HALLJOY_HID_IO_ERROR
};
enum HallJoyHidReadOutcome {
    HALLJOY_HID_SAMPLE, HALLJOY_HID_DEADLINE, HALLJOY_HID_STOPPED, HALLJOY_HID_REJECTED,
    HALLJOY_HID_TRANSPORT_ERROR
};

typedef struct HallJoyHidPortV1 {
    void* context;
    uint64_t (*now)(void*);
    uint32_t (*stopped)(void*);
    uint32_t (*read)(void*, uint32_t timeout, uint32_t* native_error);
} HallJoyHidPortV1;

// A zero deadline means an unbounded wait that the platform can cancel.
// The borrowed context and callbacks remain valid until the function returns.
uint32_t halljoy_hid_read_sample_v1(const HallJoyHidPortV1* port, uint64_t deadline,
    uint32_t accept_control, uint32_t* native_error);

typedef struct HallJoyHidRecovery { uint32_t delay_ms, log, release, retry; } HallJoyHidRecovery;
// Flags: local cancellation, provisional claim, progress since last failure.
HallJoyHidRecovery halljoy_hid_recovery_v1(uint32_t flags, uint32_t error, uint32_t previous, uint32_t interval);

// UINT32_MAX tells a passive route to release an unproven path.
uint32_t halljoy_hid_retry_delay_v1(uint32_t error, uint32_t release_unproven, uint32_t prerequisite_retry_ms);

#ifdef __cplusplus
}
#endif
