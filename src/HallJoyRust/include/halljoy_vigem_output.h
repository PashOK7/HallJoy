#pragma once

#include <cstddef>
#include <cstdint>
#include "vigem_output_shared.h"

namespace halljoy::rust_vigem {
struct Target {
    void* value;
    std::uint8_t added;
};

struct Transport {
    void* client;
    Target targets[vigem_output::kMaxPads];
    std::uint32_t count;
    std::uint8_t connected, started;
};

struct Result {
    std::uint32_t error, phase, pad;
    std::uint8_t neutralApplied, targetsRemoved;
};

struct Api {
    void* (*clientAllocate)(const void*);
    void (*clientFree)(const void*, void*);
    std::uint32_t (*clientConnect)(const void*, void*);
    void (*clientDisconnect)(const void*, void*);
    void* (*targetAllocate)(const void*);
    void (*targetFree)(const void*, void*);
    std::uint32_t (*targetAdd)(const void*, void*, void*);
    std::uint32_t (*targetRemove)(const void*, void*, void*);
    std::uint32_t (*targetUpdate)(const void*, void*, void*, const vigem_output::XusbReportV1*);
};

static_assert(sizeof(Result) == 16);
static_assert(offsetof(Transport, count) == sizeof(void*) + sizeof(Target) * vigem_output::kMaxPads);

extern "C" void halljoy_vigem_start_v1(Transport*, const Api*, const void*, bool,
    std::uint32_t, Result*) noexcept;
extern "C" void halljoy_vigem_apply_v1(Transport*, const Api*, const void*, std::uint32_t,
    std::uint32_t, const vigem_output::XusbReportV1*, Result*) noexcept;
extern "C" void halljoy_vigem_stop_v1(Transport*, const Api*, const void*, Result*) noexcept;
extern "C" void halljoy_vigem_drop_v1(Transport*, const Api*, const void*) noexcept;

extern "C" void halljoy_xusb_encode_v1(std::uint64_t, std::uint8_t, std::uint8_t,
    std::int16_t, std::int16_t, std::int16_t, std::int16_t,
    vigem_output::XusbReportV1*) noexcept;

struct Scheduler {
    std::uint64_t interval, lastSent, due;
    std::uint8_t sentValid, deferred;
};

static_assert(sizeof(Scheduler) == 32);
extern "C" void halljoy_vigem_scheduler_configure_v1(Scheduler*, std::uint64_t) noexcept;
extern "C" void halljoy_vigem_scheduler_reset_v1(Scheduler*) noexcept;
extern "C" std::uint8_t halljoy_vigem_scheduler_evaluate_v1(Scheduler*, bool, std::uint64_t) noexcept;
extern "C" void halljoy_vigem_scheduler_sent_v1(Scheduler*, std::uint64_t) noexcept;
extern "C" std::uint8_t halljoy_vigem_lease_state_v1(
    std::uint64_t, std::uint64_t, std::uint64_t, std::uint64_t, std::uint64_t, std::uint64_t) noexcept;
extern "C" bool halljoy_vigem_snapshot_admitted_v1(
    std::uint8_t, std::uint64_t, std::uint64_t, std::uint64_t) noexcept;
}
