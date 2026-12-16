#pragma once

#include "nuphy_gamepad_mode.h"

namespace halljoy::nuphy_rust {
const wchar_t* MatchLayout(std::uint64_t token);
nuphy_gamepad::Mask GamepadTravelMask();
int SelfTest();
int OpenAirSelfTest();
}
