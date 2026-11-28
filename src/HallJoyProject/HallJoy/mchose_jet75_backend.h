#pragma once
#include "native_analog_backend.h"
bool MchoseJet75_IsWaitingForDepth() noexcept;
bool MchoseJet75_TestNanoSharedRead();
bool MchoseJet75_TestNanoWriterAccess();
const NativeAnalogBackendDescriptor& MchoseJet75_GetNativeBackendDescriptor();
