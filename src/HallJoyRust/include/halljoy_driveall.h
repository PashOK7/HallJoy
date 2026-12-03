#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
bool halljoy_driveall_event(const std::uint8_t* bytes, std::size_t size, bool vendor, std::uint32_t* output);
bool halljoy_alumix104_travel(const std::uint8_t* report, std::uint16_t* output);
std::uint32_t halljoy_alumix104_batch(const std::uint8_t* report, const std::uint8_t* request,
                                     std::size_t count, void* output);
bool halljoy_driveall_status_words(const std::uint8_t* report, std::size_t count, void* output);
bool halljoy_boom68_page(const std::uint8_t* report, std::size_t count, std::uint16_t* output);
std::uint16_t halljoy_driveall_milli(std::uint16_t stroke, std::uint32_t maximum);
}
