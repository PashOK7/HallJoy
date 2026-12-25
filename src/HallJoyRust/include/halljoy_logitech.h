#pragma once
#include <cstddef>
#include <cstdint>

struct HalljoyLogitechPress { std::uint16_t hid; std::uint64_t time; };
static_assert(sizeof(HalljoyLogitechPress) == 16 && offsetof(HalljoyLogitechPress, time) == 8);

extern "C" {
std::size_t halljoy_logitech_resolve_v1(const std::uint16_t* table, const std::uint64_t* started,
    const std::uint16_t* depth, std::uint64_t now, std::uint16_t* learned,
    HalljoyLogitechPress* pending, std::size_t* count, std::uint16_t* pairs);
bool halljoy_logitech_event(std::uint8_t index, bool wide, const std::uint8_t* bytes, std::size_t size,
                            std::uint16_t* output);
std::uint32_t halljoy_logitech_frame(std::uint8_t index, std::uint16_t travel, const std::uint8_t* bytes,
                                     std::size_t size, std::uint8_t* ids, std::uint16_t* depths, std::size_t* count);
}
