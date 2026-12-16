#pragma once
#include <cstddef>
#include <cstdint>

struct HallJoyVanguard;
struct HallJoyVanguardInfo {
    std::uint32_t stage, reason, observedVid, observedPid, firmware, bragi, layoutId;
    std::uint32_t currentFile, fileBytes, savedCalibration, switchFile, mapped;
};
static_assert(sizeof(HallJoyVanguardInfo)==48);

extern "C" {
HallJoyVanguard* halljoy_vanguard_open_v1(void*,
    bool (*)(void*, const std::uint8_t*, std::uint8_t*, bool, bool),
    void (*)(void*, std::uint32_t), std::uint32_t, HallJoyVanguardInfo*);
bool halljoy_vanguard_sample_v1(HallJoyVanguard*, float*, std::uint16_t*, HallJoyVanguardInfo*);
bool halljoy_vanguard_close_v1(HallJoyVanguard*, HallJoyVanguardInfo*);

// A nonzero result rejects the route. Otherwise the host retries after a live
// session or cancellation, and records proof failure before the first frame.
std::uint8_t halljoy_k70_run_v1(void*,
    bool (*)(void*, std::uint8_t, std::uint8_t, std::uint8_t*),
    void (*)(const char*, std::uint32_t, std::uint32_t),
    bool (*)(void*, std::uint32_t, const std::uint16_t*, const float*, std::size_t));
float halljoy_corsair_depth(std::uint16_t delta, std::uint16_t scale, std::uint16_t divisor,
    const std::uint16_t curve[41]);
std::uint16_t halljoy_corsair_curve(std::uint16_t delta, std::uint16_t scale, std::uint16_t divisor,
                                   const std::uint16_t* curve);
bool halljoy_corsair_k70_words(const std::uint8_t* report, std::size_t count, std::uint16_t* output);
std::uint32_t halljoy_corsair_vanguard_words(const std::uint8_t* report, std::size_t count,
                                            const std::uint16_t* keys, std::uint16_t* output);
}
