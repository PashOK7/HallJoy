#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
struct HallJoyMelgeekReading { std::uint8_t id = 0, position = 0; std::uint16_t adc = 0; };
std::int32_t halljoy_melgeek_stream(const std::uint8_t* bytes, std::size_t size, HallJoyMelgeekReading* output);
}
