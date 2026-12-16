#pragma once
#include "analog_observation.h"
#include "midi_engine.h"
#include <bitset>
#include <new>

namespace halljoy::midi {
struct RustObservationEngine;
struct RustObservationConfig {
    RustTouchConfig touch;
    bool depthPressure;
    bool validTouch;
    const std::array<std::uint16_t, keycode::kCount>* keys;
    const std::array<std::uint16_t, kQwertyCount>* shift;
    const std::array<std::uint16_t, kQwertyCount>* control;
};
struct RustObservationSinks {
    void* emitContext;
    void (*emit)(void*, std::uint32_t) noexcept;
    void* attackContext = nullptr;
    void (*attack)(void*, const AttackState*, const MotionTrace*, const AttackContext*) noexcept = nullptr;
};
struct RustObservationView {
    const std::array<Note, kAddressCount>* notes;
    const TouchReport* touch;
    const std::array<std::uint64_t, keycode::kMaskChunkCount>* covered;
    std::uint64_t sparse, invalid, capacityLoss;
};
static_assert(sizeof(observation::Event) == 56 && offsetof(observation::Event, depth) == 48 && offsetof(observation::Event, kind) == 40);
static_assert(sizeof(RustObservationConfig) == 88 && offsetof(RustObservationConfig, keys) == 64);
static_assert(sizeof(AttackContext) == 32 && offsetof(AttackContext, physical) == 24);
static_assert(sizeof(RustObservationSinks) == 32 && sizeof(RustObservationView) == 48);

extern "C" RustObservationEngine* halljoy_midi_observed_create() noexcept;
extern "C" void halljoy_midi_observed_destroy(RustObservationEngine*) noexcept;
extern "C" bool halljoy_midi_observed_enable_diagnostics(RustObservationEngine*) noexcept;
extern "C" void halljoy_midi_observed_begin(RustObservationEngine*) noexcept;
extern "C" void halljoy_midi_observed_reset(RustObservationEngine*, const RustObservationSinks*) noexcept;
extern "C" void halljoy_midi_observed_route(RustObservationEngine*, const observation::Event*,
    const RustObservationConfig*, const RustObservationSinks*) noexcept;
extern "C" void halljoy_midi_observed_replay(RustObservationEngine*, const observation::Event*,
    const RustObservationConfig*, std::uint8_t, const RustObservationSinks*) noexcept;
extern "C" void halljoy_midi_observed_end(RustObservationEngine*, const RustObservationConfig*,
    const RustObservationSinks*) noexcept;
extern "C" void halljoy_midi_observed_view(const RustObservationEngine*, RustObservationView*) noexcept;

class ObservationEngine {
    std::unique_ptr<RustObservationEngine, decltype(&halljoy_midi_observed_destroy)> engine_{
        halljoy_midi_observed_create(), halljoy_midi_observed_destroy};
    const Profile* frameProfile_ = nullptr;
    RustObservationConfig frameConfig_{};

    static RustObservationConfig Prepare(const Profile& config) noexcept {
        return {ToRustTouchConfig(config), config.depthPressure, ValidTouch(config), &config.keys,
            config.qwerty ? &config.qwerty->shift : nullptr,
            config.qwerty ? &config.qwerty->control : nullptr};
    }
    template<class Call> void WithConfig(const Profile& config, Call&& call) {
        if (frameProfile_ == &config) call(&frameConfig_);
        else {
            const auto view = Prepare(config);
            call(&view);
        }
    }

    template<class Emit> struct Output {
        Emit& emit;
        RustObservationSinks Sinks() noexcept {
            return {this, +[](void* context, std::uint32_t message) noexcept {
                static_cast<Output*>(context)->emit(message);
            }};
        }
    };

    RustObservationView View() const noexcept {
        RustObservationView view{};
        halljoy_midi_observed_view(engine_.get(), &view);
        return view;
    }

public:
    ObservationEngine() {
        if (!engine_) throw std::bad_alloc();
    }

    void EnableDiagnostics() {
        if (!halljoy_midi_observed_enable_diagnostics(engine_.get())) throw std::bad_alloc();
    }

    const auto& Notes() const noexcept { return *View().notes; }
    const TouchReport& Touch() const noexcept { return *View().touch; }
    std::uint64_t SparseAttacks() const noexcept { return View().sparse; }
    std::uint64_t Invalid() const noexcept { return View().invalid; }
    std::uint64_t CapacityLoss() const noexcept { return View().capacityLoss; }

    auto Covered() const noexcept {
        const auto& mask = *View().covered;
        std::bitset<keycode::kCount> covered;
        for (std::size_t hid = 1; hid < covered.size(); ++hid)
            if (mask[hid / 64] & (std::uint64_t{1} << (hid % 64))) covered.set(hid);
        return covered;
    }

    template<class Emit> void Reset(Emit&& emit) {
        frameProfile_ = nullptr;
        Output<Emit> output{emit};
        const auto sinks = output.Sinks();
        halljoy_midi_observed_reset(engine_.get(), &sinks);
    }

    void BeginFrame() noexcept {
        frameProfile_ = nullptr;
        halljoy_midi_observed_begin(engine_.get());
    }
    // The production tick keeps this immutable profile alive across the frame.
    void BeginFrame(const Profile& config) noexcept {
        BeginFrame();
        frameConfig_ = Prepare(config);
        frameProfile_ = &config;
    }

    template<class Emit> void Route(const observation::Event& event, const Profile& config, Emit&& emit) {
        Output<Emit> output{emit};
        const auto sinks = output.Sinks();
        WithConfig(config, [&](const auto* view) {
            halljoy_midi_observed_route(engine_.get(), &event, view, &sinks);
        });
    }

    template<class Emit> void Replay(const observation::Event& event, const Profile& config, Emit&& emit,
        AttackSink diagnostics = {}, std::uint8_t modifiers = 0) {
        Output<Emit> output{emit};
        auto sinks = output.Sinks();
        struct DiagnosticContext { AttackSink sink; const Profile& config; } context{diagnostics, config};
        if (diagnostics.put) {
            sinks.attackContext = &context;
            sinks.attack = +[](void* opaque, const AttackState* key,
                                const MotionTrace* trace, const AttackContext* where) noexcept {
                const auto& current = *static_cast<const DiagnosticContext*>(opaque);
                current.sink(*key, *trace, current.config, *where);
            };
        }
        WithConfig(config, [&](const auto* view) {
            halljoy_midi_observed_replay(engine_.get(), &event, view, modifiers, &sinks);
        });
    }

    template<class Emit> void EndFrame(const Profile& config, Emit&& emit) {
        Output<Emit> output{emit};
        const auto sinks = output.Sinks();
        WithConfig(config, [&](const auto* view) {
            halljoy_midi_observed_end(engine_.get(), view, &sinks);
        });
        frameProfile_ = nullptr;
    }
};
}
