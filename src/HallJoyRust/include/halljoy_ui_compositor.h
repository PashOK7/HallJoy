#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void halljoy_ui_compositor_set_enabled_v1(uint32_t enabled);
uint32_t halljoy_ui_compositor_acquire_v1(HDC reference, int32_t width, int32_t height,
    const RECT* damage, HDC* output);
void halljoy_ui_compositor_present_v1(uint32_t token, HDC target, const RECT* damage);
// Call on the owning UI thread at the end of its lifetime, before CRT exit.
void halljoy_ui_compositor_release_thread_v1(void);
uint32_t halljoy_ui_compositor_verify_v1(void);

#ifdef __cplusplus
}
#endif
