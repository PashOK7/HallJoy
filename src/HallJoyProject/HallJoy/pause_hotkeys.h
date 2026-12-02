#pragma once
#include <windows.h>
#include <atomic>
#include <cstdint>
#include <optional>
#include "runtime_command_state.h"

// Engine state mirror and the one-way UI request used by Pause/Resume
// shortcuts. Key handling lives in input_shortcuts(_runtime).h, shared with
// the Block Bound Keys toggle.
namespace halljoy::pause_hotkey {
enum class State { Transition, Active, Pausing, Paused };

constexpr State FromRuntimeState(runtime_command::State state) noexcept
{
    using RuntimeState = runtime_command::State;
    switch (state) {
    case RuntimeState::Active: return State::Active;
    case RuntimeState::PauseRequested:
    case RuntimeState::Neutralizing:
    case RuntimeState::StoppingProviders:
    case RuntimeState::ReleasingLeases: return State::Pausing;
    case RuntimeState::Paused: return State::Paused;
    default: return State::Transition;
    }
}

constexpr bool CanToggle(State state) noexcept
{
    return state == State::Active || state == State::Paused;
}

constexpr bool CanResume(State state) noexcept
{
    return state == State::Pausing || state == State::Paused;
}

// UI-thread state for an explicit Resume pressed during Pause cleanup.
class DeferredResume {
public:
    bool Request(runtime_command::SnapshotV1 snapshot) noexcept
    {
        const auto state = FromRuntimeState(snapshot.state);
        if (state == State::Pausing) {
            pauseGeneration_ = snapshot.commandGeneration;
            return false;
        }
        if (state != State::Paused) return false;
        pauseGeneration_.reset();
        return true;
    }

    bool TakeWhenPaused(runtime_command::SnapshotV1 snapshot) noexcept
    {
        if (!pauseGeneration_) return false;
        const auto state = FromRuntimeState(snapshot.state);
        const bool samePause = snapshot.commandGeneration == *pauseGeneration_;
        if (samePause && state == State::Pausing) return false;
        pauseGeneration_.reset();
        return samePause && state == State::Paused;
    }

private:
    std::optional<std::uint64_t> pauseGeneration_;
};
enum class Action { None, Pause, Resume };
inline constexpr UINT Message = WM_APP + 381;
inline std::atomic<HWND> window{};
inline std::atomic<State> state{State::Transition};
inline std::atomic<std::uint64_t> generation{0};
}
