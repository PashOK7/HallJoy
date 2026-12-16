#pragma once
#include <cstdint>

extern "C" {
struct HallJoyApexRange { std::uint16_t low, high; };
struct HallJoyApexMapping { std::uint16_t assigned; std::uint8_t kind; };
struct HallJoyApexHost {
    void* context;
    // 0 reply, 1 read timeout, 2 invalid reply, 3 failed. Both buffers are 65 bytes.
    std::int32_t (*exchange)(void*, const std::uint8_t*, std::uint8_t*, std::uint32_t);
    std::uint64_t (*clock)(void*);
    bool (*stopped)();
    void (*wait)(std::uint32_t);
    void (*event)(const char*, std::uint64_t, std::uint64_t);
    // Borrowed for the duration of this call only. 68 physical entries, aliases may be null.
    bool (*publish)(void*, std::uint8_t, const std::uint16_t*, const HallJoyApexMapping*,
                    const HallJoyApexRange*, const std::uint16_t*, const float*);
};
std::uint32_t halljoy_apex_run_v1(HallJoyApexHost*, std::uint16_t product, std::uint32_t refreshMs);
bool halljoy_apex_late_v1(std::uint32_t filter, const std::uint8_t* report);
struct HallJoyApexLegacyHost {
    void* context;
    // 1 reply, 0 cancelled, -1 transfer failed. Both buffers are 65 bytes.
    std::int32_t (*exchange)(void*, const std::uint8_t*, std::uint8_t*);
    std::uint64_t (*clock)();
    void (*wait)();
    void (*event)(const char*, std::uint64_t, std::uint32_t);
    bool (*bind)(const HallJoyApexRange*);
    bool (*publish)(void*, const float*);
};
bool halljoy_apex_legacy_run_v1(HallJoyApexLegacyHost*, const std::uint16_t* keys);
std::uint32_t halljoy_apex_ranges(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                bool gen3, const std::uint16_t* keys, HallJoyApexRange* ranges);
bool halljoy_apex_legacy_depth(const std::uint8_t* report, std::uint32_t bank, std::uint16_t* output);
std::uint32_t halljoy_apex_gen3_depth(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                     const std::uint16_t* keys, std::uint16_t* output);
std::uint32_t halljoy_apex_mini_ranges(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                      HallJoyApexRange* ranges);
std::uint32_t halljoy_apex_mini_depth(const std::uint8_t* report, std::uint32_t start, std::uint32_t count,
                                     std::uint32_t physical, std::uint16_t* output);
std::uint16_t halljoy_apex_normalize(std::uint32_t raw, std::uint16_t low, std::uint16_t high);
}
