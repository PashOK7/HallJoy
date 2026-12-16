#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {
std::uint16_t halljoy_magcore87_key_v1(std::size_t slot);
bool halljoy_magcore87_request_v1(std::size_t slot, std::uint8_t report[33]);
bool halljoy_magcore87_sample_v1(std::size_t slot, const std::uint8_t report[33],
    std::size_t size, float* depth);
}
