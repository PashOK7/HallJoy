#pragma once

#include <cstddef>
#include <cstdint>

namespace halljoy::rust_midi_delivery {
inline constexpr std::size_t PortNameCapacity = 32;

extern "C" std::uint32_t halljoy_winmm_count_v1() noexcept;
extern "C" bool halljoy_winmm_name_v1(std::uint32_t, wchar_t (*)[PortNameCapacity]) noexcept;
extern "C" std::uint32_t halljoy_winmm_open_v1(
    const wchar_t*, std::size_t, std::uintptr_t*) noexcept;
extern "C" std::uint32_t halljoy_winmm_send_v1(std::uintptr_t, std::uint32_t) noexcept;
extern "C" void halljoy_winmm_close_v1(std::uintptr_t) noexcept;

struct WorkerStatus {
    std::uint64_t epoch;
    std::int32_t wake;
    bool stopping;
};

struct QueueEvent {
    std::uint64_t epoch, queuedMs;
    const void* profile;
    std::uint32_t message;
};

enum class QueueOp : std::uint32_t { Next = 1, Prefetch, DiscardPrefetched };
enum class Mode : std::uint32_t { Disabled, Monitor, Port };
enum class Metric : std::uint32_t { QueueAge = 1, MergedPressure };

struct WorkerApi {
    void (*status)(void*, WorkerStatus*);
    std::uint64_t (*clock)(bool queue);
    bool (*queue)(void*, std::uint32_t, QueueEvent*);
    bool (*profileChanged)(void*);
    std::uint32_t (*selectProfile)(void*);
    void (*publishRoute)(void*, bool);
    void (*invalidate)();
    void (*expire)(std::uint64_t, std::uint64_t);
    void (*setState)(std::uint32_t, std::uint32_t);
    std::uint32_t (*open)(void*, std::uintptr_t*);
    std::uint32_t (*send)(std::uintptr_t, std::uint32_t);
    void (*close)(std::uintptr_t);
    void (*sent)(void*, std::uint64_t, std::uint32_t, std::uint32_t);
    void (*clearDelivered)();
    void (*metric)(std::uint32_t, std::uint64_t);
    bool (*wait)(std::int32_t);
    void (*failed)();
};

extern "C" void halljoy_midi_run_worker_v1(void*, const WorkerApi*) noexcept;
}
