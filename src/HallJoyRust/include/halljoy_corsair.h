#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
std::uint16_t halljoy_corsair_curve(std::uint16_t delta, std::uint16_t scale, std::uint16_t divisor,
                                   const std::uint16_t* curve);
bool halljoy_corsair_k70_words(const std::uint8_t* report, std::size_t count, std::uint16_t* output);
std::uint32_t halljoy_corsair_vanguard_words(const std::uint8_t* report, std::size_t count,
                                            const std::uint16_t* keys, std::uint16_t* output);
}
