#pragma once

#include <cstdint>

#if defined(HALLJOY_RUST_MAPPING)
#include <cstddef>
#include "halljoy_runtime_command.h"
#endif

namespace halljoy::runtime_command
{

enum class State : std::uint8_t
{
    Active,
    PauseRequested,
    Neutralizing,
    StoppingProviders,
    ReleasingLeases,
    Paused,
    ResumeRequested,
    Enumerating,
    ProvingCapabilities,
    PublishingNeutralGeneration,
    PauseFaulted,
};

enum class RequestStatus : std::uint8_t
{
    Accepted,
    NoChange,
    Rejected,
};

struct SnapshotV1
{
    // Before the runtime owner has successfully acquired every provider and
    // published a fresh neutral generation, it owns no admitted device lease.
    State state = State::Paused;
    std::uint64_t commandGeneration = 0;
    std::uint32_t lastNativeError = 0;
    bool opensAdmitted = false;
};

// The runtime owner alone mutates the controller. The UI reads snapshots.
#if defined(HALLJOY_RUST_MAPPING)
class Controller final
{
public:
    [[nodiscard]] SnapshotV1 Snapshot() const noexcept
    {
        return {static_cast<State>(data_.state), data_.generation, data_.native_error, data_.opens_admitted != 0};
    }

    [[nodiscard]] RequestStatus RequestPause() noexcept { return Apply(HALLJOY_RUNTIME_REQUEST_PAUSE); }
    [[nodiscard]] RequestStatus RequestResume() noexcept { return Apply(HALLJOY_RUNTIME_REQUEST_RESUME); }
    [[nodiscard]] bool AdvancePause() noexcept { return Apply(HALLJOY_RUNTIME_ADVANCE_PAUSE) == RequestStatus::Accepted; }
    [[nodiscard]] bool AdvanceResume() noexcept { return Apply(HALLJOY_RUNTIME_ADVANCE_RESUME) == RequestStatus::Accepted; }
    [[nodiscard]] bool ConfirmAdmissionOpen() noexcept { return Apply(HALLJOY_RUNTIME_CONFIRM_ADMISSION) == RequestStatus::Accepted; }
    [[nodiscard]] bool AbortResume(std::uint32_t nativeError) noexcept
    {
        return Apply(HALLJOY_RUNTIME_ABORT_RESUME, nativeError) == RequestStatus::Accepted;
    }
    void Fault(std::uint32_t nativeError) noexcept { (void)Apply(HALLJOY_RUNTIME_FAULT, nativeError); }

private:
    static_assert(sizeof(HallJoyRuntimeSnapshotV1) == 16 && offsetof(HallJoyRuntimeSnapshotV1, state) == 12);
    HallJoyRuntimeSnapshotV1 data_{0, 0, static_cast<std::uint8_t>(State::Paused), 0, {0, 0}};

    RequestStatus Apply(std::uint32_t command, std::uint32_t nativeError = 0) noexcept
    {
        switch (halljoy_runtime_apply_v1(&data_, command, nativeError)) {
        case HALLJOY_RUNTIME_ACCEPTED: return RequestStatus::Accepted;
        case HALLJOY_RUNTIME_NO_CHANGE: return RequestStatus::NoChange;
        case HALLJOY_RUNTIME_REJECTED: return RequestStatus::Rejected;
        default:
            data_ = {data_.generation, nativeError, static_cast<std::uint8_t>(State::PauseFaulted), 0, {0, 0}};
            return RequestStatus::Rejected;
        }
    }
};
#else
// Reference retained for the ordinary C++ build and parity fixtures.
class Controller final
{
public:
    [[nodiscard]] constexpr SnapshotV1 Snapshot() const noexcept { return snapshot_; }

    [[nodiscard]] constexpr RequestStatus RequestPause() noexcept
    {
        if (snapshot_.state == State::Active)
        {
            ++snapshot_.commandGeneration;
            snapshot_.state = State::PauseRequested;
            snapshot_.opensAdmitted = false;
            snapshot_.lastNativeError = 0;
            return RequestStatus::Accepted;
        }
        switch (snapshot_.state)
        {
        case State::PauseRequested:
        case State::Neutralizing:
        case State::StoppingProviders:
        case State::ReleasingLeases:
        case State::Paused:
            return RequestStatus::NoChange;
        default:
            return RequestStatus::Rejected;
        }
    }

    [[nodiscard]] constexpr RequestStatus RequestResume() noexcept
    {
        if (snapshot_.state == State::Paused)
        {
            ++snapshot_.commandGeneration;
            snapshot_.state = State::ResumeRequested;
            snapshot_.opensAdmitted = false;
            snapshot_.lastNativeError = 0;
            return RequestStatus::Accepted;
        }
        switch (snapshot_.state)
        {
        case State::ResumeRequested:
        case State::Enumerating:
        case State::ProvingCapabilities:
        case State::PublishingNeutralGeneration:
        case State::Active:
            return RequestStatus::NoChange;
        default:
            return RequestStatus::Rejected;
        }
    }

    [[nodiscard]] constexpr bool AdvancePause() noexcept
    {
        switch (snapshot_.state)
        {
        case State::PauseRequested: snapshot_.state = State::Neutralizing; return true;
        case State::Neutralizing: snapshot_.state = State::StoppingProviders; return true;
        case State::StoppingProviders: snapshot_.state = State::ReleasingLeases; return true;
        case State::ReleasingLeases: snapshot_.state = State::Paused; return true;
        default: return false;
        }
    }

    [[nodiscard]] constexpr bool AdvanceResume() noexcept
    {
        switch (snapshot_.state)
        {
        case State::ResumeRequested: snapshot_.state = State::Enumerating; return true;
        case State::Enumerating: snapshot_.state = State::ProvingCapabilities; return true;
        case State::ProvingCapabilities: snapshot_.state = State::PublishingNeutralGeneration; return true;
        case State::PublishingNeutralGeneration:
            snapshot_.state = State::Active;
            return true;
        default: return false;
        }
    }

    // The owner calls this only after the concrete backend admission gate was
    // opened. Keeping this separate prevents a state transition from claiming
    // that callbacks may enter before the gate itself has succeeded.
    [[nodiscard]] constexpr bool ConfirmAdmissionOpen() noexcept
    {
        if (snapshot_.state != State::Active || snapshot_.opensAdmitted)
            return false;
        snapshot_.opensAdmitted = true;
        return true;
    }

    // A failed fresh enumeration/proof has released every resource acquired by
    // that attempt. It is safe to remain paused and let the user explicitly
    // retry; unlike Fault(), this never represents a retained live owner.
    [[nodiscard]] constexpr bool AbortResume(std::uint32_t nativeError) noexcept
    {
        switch (snapshot_.state)
        {
        case State::ResumeRequested:
        case State::Enumerating:
        case State::ProvingCapabilities:
        case State::PublishingNeutralGeneration:
            snapshot_.state = State::Paused;
            snapshot_.opensAdmitted = false;
            snapshot_.lastNativeError = nativeError;
            return true;
        default:
            return false;
        }
    }

    constexpr void Fault(std::uint32_t nativeError) noexcept
    {
        snapshot_.state = State::PauseFaulted;
        snapshot_.opensAdmitted = false;
        snapshot_.lastNativeError = nativeError;
    }

private:
    SnapshotV1 snapshot_{};
};
#endif

} // namespace halljoy::runtime_command
