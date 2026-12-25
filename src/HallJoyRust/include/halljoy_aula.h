#pragma once
#include <cstddef>
#include <cstdint>

struct HallJoyHeroTravel {
    std::uint16_t top, bottom;
    float depth;
};

struct HallJoyHeroSchedule {
    std::size_t bound = 0, preview = 0;
};

// Synchronous RM 6x21 payload exchange. Fn0 uses 57/57 bytes and travel 4/128.
// Status 0 = success, 1 = invalid reply, 2 = unstable map / implausible
// travel, 3 = transport failure already recorded by the caller.
using HallJoyRmRead = bool (*)(void*, std::uint8_t, std::uint8_t,
    const std::uint8_t*, std::uint8_t*);
extern "C" {
bool halljoy_rm_direct_v1(std::uint32_t board, const void* factory);
// Exact Gamma only. One batch per call, 0 ready, 1 pending, 2 retain old map, 3 I/O failure.
std::uint8_t halljoy_rm_refresh_v1(void* scan, void*, HallJoyRmRead, void* functions, void* keys);
std::uint8_t halljoy_rm_active_v2(std::uint32_t board, void*, HallJoyRmRead, const void* factory,
    void* functions, void* keys, std::uint8_t* batch);
std::uint8_t halljoy_rm_travel_v1(void*, HallJoyRmRead, const void* factory,
    std::uint16_t precision, std::uint16_t minimum, std::uint16_t maximum,
    void* travel, std::uint8_t* half);
std::size_t halljoy_hero_poll_plan_v1(HallJoyHeroSchedule* state, const std::uint16_t* bound,
    std::size_t count, const std::uint8_t* preview, std::uint16_t* batch);
float halljoy_depth_ratio(std::uint32_t raw, std::uint32_t full);
std::uint8_t halljoy_win_max_checksum(std::uint8_t length, std::uint8_t command, std::uint8_t last);
std::int32_t halljoy_win_max_payload_size(const std::uint8_t* bytes, std::size_t size, std::uint8_t request);
bool halljoy_win_max_depth(const std::uint8_t* payload, void* output);
std::uint16_t halljoy_aula_depth_milli(std::uint16_t travel, std::uint16_t maximum);
bool halljoy_matrix_21_event(const std::uint8_t* report, bool wideValue, std::uint16_t* output);
void halljoy_w669_analog_control(std::uint8_t subcommand, bool win68, std::uint8_t* report);
bool halljoy_w669_travel_info(const std::uint8_t* report, bool win68, std::uint16_t* output);
bool halljoy_w669_snapshot(const std::uint8_t* report, std::uint16_t* output);
bool halljoy_mg75_depth(const std::uint8_t* frame, std::uint16_t* output);
void halljoy_hero84_depth(const std::uint8_t* report, std::size_t count, void* output);
bool halljoy_hero84_trace_due(std::uint64_t elapsedMs,
    std::uint16_t oldAdc, float oldDepth, bool oldLock,
    std::uint16_t adc, float depth, bool lock);
bool halljoy_hero84_set_range(HallJoyHeroTravel* sample, std::uint16_t released, std::uint16_t bottom);
std::uint16_t halljoy_hero84_travel(HallJoyHeroTravel* sample, std::uint16_t current, bool fixed);
float halljoy_hero84_travel_depth(HallJoyHeroTravel* sample, std::uint16_t current, bool fixed);
}
