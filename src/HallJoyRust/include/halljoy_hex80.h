#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
struct HallJoyHexReading { std::uint16_t adc, travel, status, milli; };
std::int32_t halljoy_hex80_payload(const std::uint8_t* data, std::size_t size, std::uint8_t operation,
                                  std::uint8_t subcommand);
std::uint16_t halljoy_hex80_milli(std::uint16_t raw, std::uint16_t maximum, std::uint16_t deadzone);
bool halljoy_hex80_chunk(const std::uint8_t* data, std::size_t size, std::uint16_t offset, std::uint8_t count,
                         std::uint16_t maximum, std::uint16_t deadzone, HallJoyHexReading* output);
}
