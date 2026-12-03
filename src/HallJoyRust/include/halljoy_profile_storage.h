#pragma once

#include <cstddef>
#include <cstdint>

namespace halljoy::profile_storage {
enum class SaveStep : std::uint32_t { Prepare = 1, Write, Flush, Validate, Replace, Cleanup };
enum class SwitchStep : std::uint32_t { Prepare = 1, SavePrevious, SaveSelection, Apply, RestoreSelection };
enum class RecoveryProbe : std::uint32_t { Settings = 1, Bindings };

using Step = std::uint32_t (*)(void*, std::uint32_t);
using Probe = std::uint32_t (*)(void*, std::uint32_t, std::uint32_t);
extern "C" std::uint32_t halljoy_profile_save_v1(void*, Step, std::uint32_t*) noexcept;
extern "C" std::uint32_t halljoy_profile_switch_v1(void*, Step) noexcept;
extern "C" std::uint32_t halljoy_profile_recover_v1(std::uint32_t, void*, Probe, std::uint32_t*) noexcept;
extern "C" std::uint32_t halljoy_profile_unsigned_v1(
    const wchar_t*, std::size_t, std::uint32_t, std::uint32_t*) noexcept;
}
