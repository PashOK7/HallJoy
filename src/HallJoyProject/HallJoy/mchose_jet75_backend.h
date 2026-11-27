#pragma once
#include "native_analog_backend.h"
bool MchoseJet75_IsWaitingForDepth() noexcept;
bool MchoseJet75_TestNanoSharedRead();
const NativeAnalogBackendDescriptor& MchoseJet75_GetNativeBackendDescriptor();
