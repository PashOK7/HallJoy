#pragma once
#include <cstdint>

extern "C" {
struct HallJoyNeoRange { std::uint16_t low = 0, high = 0; };
bool halljoy_neo_depth(const std::uint8_t* packet, std::uint32_t start, std::uint32_t count,
                       std::uint16_t* output);
bool halljoy_neo_ranges(const std::uint8_t* packet, std::uint32_t start, std::uint32_t count,
                        std::uint32_t stride, HallJoyNeoRange* output);
std::uint16_t halljoy_neo_milli(std::uint32_t raw, std::uint16_t low, std::uint16_t high);
}
