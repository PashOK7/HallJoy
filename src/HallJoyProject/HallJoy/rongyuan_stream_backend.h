#pragma once
#include "native_analog_backend.h"
#include <cstdint>
const NativeAnalogBackendDescriptor &RongYuanStream_GetNativeBackendDescriptor();
// Windows key event of any keyboard (UI thread, WM_INPUT); used for the press timing.
void RongYuanStream_ObserveRawKey(void *device, std::uint16_t hid, bool down) noexcept;

bool RongYuanStream_WomierWaitingForDepth() noexcept;
bool RongYuanStream_UrxWaitingForDepth() noexcept;
int RongYuanStream_TestWomier();
int RongYuanStream_TestAkko5075();
int RongYuanStream_TestUrxCore75He();
int RongYuanStream_TestFun60Max();
int RongYuanStream_TestFun87He();
int RongYuanStream_TestHator65Wired();
int RongYuanStream_TestJedelKl166();
