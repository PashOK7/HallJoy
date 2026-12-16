#pragma once
#include <cstddef>
#include <cstdint>

// Discriminants match driveall::BkX68Event.
enum class HallJoyBkX68Event : std::uint32_t {
    BadFrame, Other, UnknownPosition, InvalidTravel, Acknowledged,
    Unchanged, Press, Move, Release
};
extern "C" {
HallJoyBkX68Event halljoy_bkx68_apply_v1(const std::uint8_t* report, std::size_t size, float* positions, std::uint8_t* slot);
std::uint16_t halljoy_sonix_hid_v1(std::uint16_t product, std::uint8_t slot);
bool halljoy_sonix_request_v1(std::uint16_t product, std::uint8_t command, std::uint8_t* report);
std::uint32_t halljoy_sonix_identity_v1(std::uint16_t product, const std::uint8_t* report, std::size_t size);
bool halljoy_sonix_sample_v1(std::uint16_t product, const std::uint8_t* report, std::size_t size, std::uint8_t* slot, float* depth);
std::uint16_t halljoy_he80_hid_v1(std::uint8_t slot);
bool halljoy_he80_request_v1(std::uint8_t command, std::uint8_t* report);
enum HallJoyHe80IdentityV1 : std::uint32_t {
    HALLJOY_HE80_UNRELATED, HALLJOY_HE80_MATCH, HALLJOY_HE80_WRONG_DEVICE, HALLJOY_HE80_WRONG_FRAME
};
std::uint32_t halljoy_he80_identity_v1(const std::uint8_t* report, std::size_t size);
bool halljoy_he80_sample_depth_v2(const std::uint8_t* report, std::size_t size, std::uint8_t* slot, float* depth);
bool halljoy_he80_sample_v1(const std::uint8_t* report, std::size_t size, std::uint16_t* output);
bool halljoy_driveall_event(const std::uint8_t* bytes, std::size_t size, bool vendor, std::uint32_t* output);
bool halljoy_alumix104_travel(const std::uint8_t* report, std::uint16_t* output);
std::uint32_t halljoy_alumix104_batch(const std::uint8_t* report, const std::uint8_t* request,
                                     std::size_t count, void* output);
bool halljoy_driveall_status_words(const std::uint8_t* report, std::size_t count, void* output);
bool halljoy_boom68_page(const std::uint8_t* report, std::size_t count, std::uint16_t* output);
std::uint16_t halljoy_driveall_milli(std::uint16_t stroke, std::uint32_t maximum);
}
