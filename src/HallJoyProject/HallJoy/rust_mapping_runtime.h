#pragma once

#include "configured_xusb_builder.h"

namespace halljoy::rust_mapping_runtime
{
controller::VirtualControllerFrameV1 BuildReport(
    const configured_xusb::PadConfiguration& configuration,
    const configured_xusb::InputValues& input,
    configured_xusb::BuilderState& state) noexcept;
void RecordPerfSummary() noexcept;
int SelfTest() noexcept;
}
