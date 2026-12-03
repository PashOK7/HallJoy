#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
std::int32_t halljoy_spark_find(const std::uint8_t* bytes, std::size_t size,
                               std::int32_t b0, std::int32_t b1, std::int32_t b2, std::int32_t b3);
void halljoy_spark_row(const std::uint8_t* packet, std::uint16_t* values);
std::uint16_t halljoy_spark_normalize(std::uint16_t raw, std::uint16_t* observed);
}
