#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
bool halljoy_logitech_event(std::uint8_t index, bool wide, const std::uint8_t* bytes, std::size_t size,
                            std::uint16_t* output);
std::uint32_t halljoy_logitech_frame(std::uint8_t index, std::uint16_t travel, const std::uint8_t* bytes,
                                     std::size_t size, std::uint8_t* ids, std::uint16_t* depths, std::size_t* count);
}
