#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
struct HallJoyAddressedSample {
    std::uint8_t key, pressed;
    std::uint16_t raw, secondary;
};
bool halljoy_addressed_header(const std::uint8_t* packet, std::uint8_t command,
                              std::uint8_t subcommand, std::size_t length);
bool halljoy_addressed_samples(const std::uint8_t* packet, const std::uint8_t* keys,
                               std::size_t count, bool strict, HallJoyAddressedSample* output);
float halljoy_addressed_legacy_v1(std::uint16_t raw, std::uint16_t* released, std::uint16_t* bottom);
float halljoy_addressed_depth(std::uint16_t raw, std::uint16_t released, std::uint16_t bottom, bool strict);
std::uint16_t halljoy_addressed_milli(std::uint16_t raw, std::uint16_t released, std::uint16_t bottom, bool strict);
}
