#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
std::uint8_t halljoy_win_max_checksum(std::uint8_t length, std::uint8_t command, std::uint8_t last);
std::int32_t halljoy_win_max_payload_size(const std::uint8_t* bytes, std::size_t size, std::uint8_t request);
bool halljoy_win_max_depth(const std::uint8_t* payload, void* output);
std::uint16_t halljoy_aula_depth_milli(std::uint16_t travel, std::uint16_t maximum);
bool halljoy_matrix_21_event(const std::uint8_t* report, bool wideValue, std::uint16_t* output);
bool halljoy_w669_travel_info(const std::uint8_t* report, std::uint16_t* output);
bool halljoy_w669_snapshot(const std::uint8_t* report, std::uint16_t* output);
bool halljoy_mg75_depth(const std::uint8_t* frame, std::uint16_t* output);
void halljoy_hero84_depth(const std::uint8_t* report, std::size_t count, void* output);
}
