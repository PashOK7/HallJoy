#pragma once

#include <cstddef>
#include <cstdint>

namespace halljoy::windows_host {
extern "C" std::uint32_t halljoy_raw_mouse_subscription_v1(void*, bool, bool*) noexcept;

extern "C" std::uint32_t halljoy_instance_name_v1(wchar_t (*)[256]) noexcept;
extern "C" std::uint32_t halljoy_instance_acquire_v1(const wchar_t*, void**,
    std::uint32_t*) noexcept;
extern "C" void halljoy_instance_release_v1(void*) noexcept;

extern "C" std::size_t halljoy_startup_command_v1(const wchar_t*, std::size_t,
    wchar_t (*)[261]) noexcept;
extern "C" bool halljoy_startup_registered_v1(void*, const wchar_t*) noexcept;
extern "C" std::int32_t halljoy_startup_set_v1(void*, const wchar_t*, std::size_t,
    bool) noexcept;

struct TrayState {
    std::uint8_t hidden;
    std::uint8_t installed;
    std::uint8_t maximized;
    std::uint8_t paused;
};
static_assert(sizeof(TrayState) == 4);
enum class TrayEvent : std::uint32_t {
    IconAdded = 1, Hide, Restore, Paused, ShellRestarted, Remove,
};
enum class TrayAction : std::uint32_t {
    None, Modify, Add, Delete, Show, RestoreMinimized, ShowNormal, ShowMaximized,
};
extern "C" std::uint32_t halljoy_tray_event_v1(TrayState*, std::uint32_t, bool) noexcept;

inline TrayAction Apply(TrayState& state, TrayEvent event, bool value = false) noexcept
{
    return static_cast<TrayAction>(halljoy_tray_event_v1(&state, static_cast<std::uint32_t>(event), value));
}
}
