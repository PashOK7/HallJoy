#pragma once
#include <cstdint>

extern "C" {
std::uint16_t halljoy_mhub_hid(std::uint8_t kind, std::uint8_t modifier, std::uint8_t key, bool extended);
void halljoy_mhub_fields(const std::uint8_t* report, std::uint16_t* output);
std::uint16_t halljoy_mhub_milli(std::uint32_t raw, std::uint32_t maximum);
}
