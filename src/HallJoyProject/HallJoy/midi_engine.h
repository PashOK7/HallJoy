#pragma once
#include "midi_touch.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>

namespace halljoy::midi {
struct Note { std::uint8_t velocity = 0, pressure = 0; };
constexpr std::uint32_t Message(unsigned status, unsigned address, unsigned value) noexcept {
    return (status | (address / 128)) | ((address % 128) << 8) | (value << 16);
}
constexpr std::uint32_t SustainMessage(unsigned channel, bool down) noexcept {
    return Message(0xB0, channel * kNoteCount + 64, down ? 127 : 0);
}
constexpr unsigned Address(std::uint32_t message) noexcept {
    return (message & 15) * 128 + ((message >> 8) & 127);
}
struct NoteUpdate { std::uint32_t edge = 0, pressure = 0; };
#if defined(HALLJOY_RUST_MAPPING)
static_assert(sizeof(Note)==2 && sizeof(NoteUpdate)==8);
extern "C" void halljoy_midi_render_note(unsigned address, const Note* old,
    Note* desired, bool depthPressure, NoteUpdate* update) noexcept;
#endif
inline NoteUpdate RenderNote(unsigned address, const Note& old, Note& desired, bool depthPressure) noexcept {
    NoteUpdate update{};
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_midi_render_note(address,&old,&desired,depthPressure,&update);
#else
    if (old.velocity && !desired.velocity) update.edge=Message(0x80,address,0);
    if (desired.velocity && !old.velocity) update.edge=Message(0x90,address,desired.velocity);
    if (old.velocity && desired.velocity) desired.velocity=old.velocity;
    if (depthPressure && desired.velocity && (!old.velocity || old.pressure!=desired.pressure))
        update.pressure=Message(0xA0,address,desired.pressure);
#endif
    return update;
}
// One realtime owner. No sleeping, driver calls, allocations or digital fallback.
// Timing is observed analog motion on the acquisition consumer, not sensor force.
class Engine {
    std::array<AttackState, keycode::kCount> keys_{};
    std::array<std::uint16_t, keycode::kCount> addresses_{};
    std::array<Note, kAddressCount> notes_{};
    std::uint64_t sparseAttacks_ = 0;
    TouchReport touch_{};
    std::unique_ptr<std::array<MotionTrace,keycode::kCount>> traces_;
public:
    // Optional storage is prepared by the control owner before realtime use.
    void EnableDiagnostics() { traces_=std::make_unique<std::array<MotionTrace,keycode::kCount>>(); }
    const auto& Notes() const noexcept { return notes_; }
    std::uint64_t SparseAttacks() const noexcept { return sparseAttacks_; }
    const TouchReport& Touch() const noexcept { return touch_; }
    template<class Emit> void Reset(Emit&& emit) {
        for (unsigned a = 0; a < notes_.size(); ++a)
            if (notes_[a].velocity) emit(Message(0x80, a, 0));
        notes_.fill({}); keys_.fill({}); addresses_.fill(0);
        if(traces_)traces_->fill({});
    }
    template<class Read, class Emit>
    void Tick(const Profile& config, std::uint64_t nowUs, Read&& read, Emit&& emit,
              AttackSink diagnostics = {}, std::uint8_t modifiers = 0) {
        std::array<Note, kAddressCount> desired{};
        for (std::size_t hid = 1; hid < config.keys.size(); ++hid) {
            auto& key = keys_[hid];
            const unsigned base = config.keys[hid];
            if (!config.enabled || !base || base > kAddressCount) { key = {}; continue; }
            auto input = read(static_cast<std::uint16_t>(hid));
            input.snapshot = true; // This compatibility route samples at the consumer.
            if (!input.available) { key = {}; continue; }
            const bool wasDown = key.down;
            auto* trace=traces_?&(*traces_)[hid]:nullptr;
            if (!ObserveAttack(key,config,nowUs,input,sparseAttacks_,trace)) continue;
            if (!wasDown && key.down)
                addresses_[hid] = NoteForModifiers(config, static_cast<std::uint16_t>(hid), modifiers);
            const auto code = addresses_[hid];
            if (!wasDown && key.down && code) {
                RecordTouch(touch_, key);
                if(trace)diagnostics(key,*trace,config,{0,0,0,static_cast<std::uint16_t>(hid),
                    static_cast<std::uint16_t>(hid),static_cast<std::uint16_t>(code)});
            }
            if (key.down && key.velocity && code) {
                auto& note = desired[code - 1];
                note.velocity = std::max(note.velocity, key.velocity);
#if defined(HALLJOY_RUST_MAPPING)
                const auto pressure = halljoy_midi_pressure(input.depth >= 0.0f ? input.depth : input.milli / 1000.0f);
#else
                const auto pressure = static_cast<std::uint8_t>((std::clamp(input.milli,0,1000) * 127 + 500) / 1000);
#endif
                note.pressure = std::max(note.pressure, pressure);
            }
        }
        // Release before attack. Aliases of one note stay sounding until all release.
        for (unsigned a = 0; a < notes_.size(); ++a)
            if (notes_[a].velocity && !desired[a].velocity) emit(Message(0x80, a, 0));
        for (unsigned a = 0; a < notes_.size(); ++a) {
            if (!desired[a].velocity) continue; // Releases were emitted above.
            const auto update=RenderNote(a,notes_[a],desired[a],config.depthPressure);
            if (update.edge) emit(update.edge);
            if (update.pressure) emit(update.pressure);
        }
        notes_ = desired;
    }
};
}
