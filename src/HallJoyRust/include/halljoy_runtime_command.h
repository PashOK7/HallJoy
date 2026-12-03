#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyRuntimeCommand {
    HALLJOY_RUNTIME_REQUEST_PAUSE,
    HALLJOY_RUNTIME_REQUEST_RESUME,
    HALLJOY_RUNTIME_ADVANCE_PAUSE,
    HALLJOY_RUNTIME_ADVANCE_RESUME,
    HALLJOY_RUNTIME_CONFIRM_ADMISSION,
    HALLJOY_RUNTIME_ABORT_RESUME,
    HALLJOY_RUNTIME_FAULT
};

enum HallJoyRuntimeStatus {
    HALLJOY_RUNTIME_ACCEPTED,
    HALLJOY_RUNTIME_NO_CHANGE,
    HALLJOY_RUNTIME_REJECTED,
    HALLJOY_RUNTIME_INVALID
};

typedef struct HallJoyRuntimeSnapshotV1 {
    uint64_t generation;
    uint32_t native_error;
    uint8_t state;          // State code in the range 0..10. Initial Paused is 5.
    uint8_t opens_admitted; // 0 or 1. Only Active permits admission.
    uint8_t reserved[2];
} HallJoyRuntimeSnapshotV1;

// The caller exclusively owns this initialized snapshot. Invalid arguments
// leave it unchanged. No pointers are retained.
uint32_t halljoy_runtime_apply_v1(HallJoyRuntimeSnapshotV1* snapshot, uint32_t command, uint32_t native_error);

#ifdef __cplusplus
}
#endif
