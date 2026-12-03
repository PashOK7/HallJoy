#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyWindowsHidOperationV1 {
    OVERLAPPED overlapped;
    HANDLE device;
    uint32_t owns_event;
    uint32_t active;
} HallJoyWindowsHidOperationV1;

typedef struct HallJoyWindowsHidCompletionV1 {
    uint32_t transferred;
    uint32_t error;
} HallJoyWindowsHidCompletionV1;

enum HallJoyWindowsHidMode { HALLJOY_HID_READ, HALLJOY_HID_WRITE, HALLJOY_HID_CONTROL_REQUEST };

// The device, optional reusable event, operation address and I/O buffers must
// stay valid through terminal completion. Calls on one operation are serial.
HANDLE halljoy_win_hid_open_v1(const wchar_t* path, uint32_t access, uint32_t share, uint32_t flags);
void halljoy_win_hid_init_v1(HallJoyWindowsHidOperationV1* op, HANDLE device, HANDLE reusable);
uint32_t halljoy_win_hid_start_v1(HallJoyWindowsHidOperationV1* op, uint32_t mode,
    void* input, uint32_t input_len, uint32_t code, void* output, uint32_t output_len, uint32_t* error);
uint32_t halljoy_win_hid_wait_v1(const HallJoyWindowsHidOperationV1* op, HANDLE cancellation, uint32_t timeout);
uint32_t halljoy_win_hid_finish_v1(HallJoyWindowsHidOperationV1* op, uint32_t wait, uint32_t cancel,
    HallJoyWindowsHidCompletionV1* result);
void halljoy_win_hid_destroy_v1(HallJoyWindowsHidOperationV1* op);

#ifdef __cplusplus
}
#endif
