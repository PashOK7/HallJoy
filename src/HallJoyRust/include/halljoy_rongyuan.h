#pragma once
#include <cstddef>
#include <cstdint>

using HallJoyRyQuery = bool (*)(void*, std::uint8_t, std::uint8_t, std::uint8_t, std::uint8_t, std::uint8_t*);
extern "C" {
bool halljoy_ry_assignments_v1(void* ctx, HallJoyRyQuery query, std::uint8_t* output512);
std::size_t halljoy_ry_wired_profile_index(std::uint32_t board, std::uint32_t vendor, std::uint32_t product);
const std::uint16_t* halljoy_ry_ronin_keys(std::uint32_t board, std::uint32_t vendor, std::uint32_t product);
void halljoy_ry_wired_start(bool* cleanupPending, std::uint8_t* output);
bool halljoy_ry_wired_stop(const bool* cleanupPending, std::uint8_t* output);
void halljoy_ry_wired_finish_stop(bool* cleanupPending, bool sent);
void halljoy_ry_request(std::uint8_t command, std::uint8_t a, std::uint8_t b,
                        std::uint8_t page, bool receiver, bool snapshotTail, std::uint8_t* output);
std::uint32_t halljoy_ry_board(const std::uint8_t* report);
std::uint32_t halljoy_ry_units(std::uint32_t version, const std::uint8_t* features,
                               std::uint32_t board, std::uint32_t vendor, std::uint32_t product,
                               bool required, bool snapshot);
bool halljoy_ry_travel(const std::uint8_t* report, std::uint32_t units, std::uint16_t* output);
bool halljoy_ry_valid_assignments(const std::uint8_t* report);
float halljoy_ry_depth(unsigned value, unsigned units, unsigned rangeUm);
std::uint16_t halljoy_ry_normalize(std::uint32_t value, std::uint32_t units, std::uint32_t rangeUm);
bool halljoy_ry_stream(const std::uint8_t* report, std::size_t size, bool alternate,
                       std::uint32_t* slot, std::uint32_t* raw);
bool halljoy_ry_receiver_status(const std::uint8_t* report, std::uint8_t* output);
bool halljoy_shark_depth(const std::uint8_t* report, std::uint32_t* output);
}
