#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
std::int32_t halljoy_sayo_payload_size(const std::uint8_t* bytes, std::size_t size);
void halljoy_sayo_read(std::uint8_t command, std::uint8_t index, std::uint8_t* output);
bool halljoy_sayo_binding(const std::uint8_t* report, std::uint8_t index, std::uint16_t* usage);
bool halljoy_sayo_depth(const std::uint8_t* payload, std::uint16_t* output);
float halljoy_sayo_depth_ratio(std::uint16_t raw);
std::uint16_t halljoy_sayo_normalize(std::uint16_t raw);
}
