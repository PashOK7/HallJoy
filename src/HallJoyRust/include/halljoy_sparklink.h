#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
std::uint32_t halljoy_spark_pause_v1(std::uint32_t mode, std::uint32_t sequence);
std::int32_t halljoy_spark_find(const std::uint8_t* bytes, std::size_t size,
                               std::int32_t b0, std::int32_t b1, std::int32_t b2, std::int32_t b3);
void halljoy_spark_row(const std::uint8_t* packet, std::uint16_t* values);
bool halljoy_spark_su75_performance(const std::uint8_t* packet, std::uint8_t row,
                                   std::uint8_t column, std::uint16_t* fields);
float halljoy_spark_depth(std::uint16_t raw, std::uint16_t* observed);
std::uint16_t halljoy_spark_normalize(std::uint16_t raw, std::uint16_t* observed);
}
