#pragma once

#include <cstdint>

namespace halljoy::frame_pacer {
extern "C" void* halljoy_frame_pacer_create_v1(void* window, std::uint32_t message) noexcept;
extern "C" void halljoy_frame_pacer_destroy_v1(void*) noexcept;
extern "C" std::uint32_t halljoy_frame_pacer_request_v1(void*, std::int64_t now,
    std::int64_t vblank, std::int64_t period, std::int64_t frequency) noexcept;
extern "C" bool halljoy_frame_pacer_consume_v1(void*, std::uintptr_t ticket) noexcept;
extern "C" bool halljoy_frame_pacer_pending_v1(void*) noexcept;
extern "C" void halljoy_frame_pacer_begin_render_v1(void*, std::int64_t now) noexcept;
}
