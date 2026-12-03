#pragma once
#include <cstdint>

extern "C" {
struct HallJoyApexRange { std::uint16_t low, high; };
std::uint32_t halljoy_apex_ranges(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                bool gen3, const std::uint16_t* keys, HallJoyApexRange* ranges);
bool halljoy_apex_legacy_depth(const std::uint8_t* report, std::uint32_t bank, std::uint16_t* output);
std::uint32_t halljoy_apex_gen3_depth(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                     const std::uint16_t* keys, std::uint16_t* output);
std::uint32_t halljoy_apex_mini_ranges(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                      HallJoyApexRange* ranges);
std::uint32_t halljoy_apex_mini_depth(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                     std::uint32_t physical, std::uint16_t* output);
std::uint16_t halljoy_apex_normalize(std::uint32_t raw, std::uint16_t low, std::uint16_t high);
}
