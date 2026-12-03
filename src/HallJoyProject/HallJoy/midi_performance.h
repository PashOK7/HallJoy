#pragma once
#include "midi_engine.h"

namespace halljoy::midi {
struct ControlState;
struct OutputLedger;
using CleanupMessages = std::array<std::uint32_t, kAddressCount + kChannelCount>;

struct ControlUpdate {
    std::uint32_t message = 0;
    std::uint8_t modifiers = 0;
};

#if defined(HALLJOY_RUST_MAPPING)
extern "C" void halljoy_midi_controls_apply(ControlState* state, std::uint16_t hid,
    std::uint16_t code, bool down, std::uint64_t tick, ControlUpdate* update) noexcept;
extern "C" std::uint16_t halljoy_midi_controls_release(ControlState* state, std::uint64_t tick) noexcept;
extern "C" bool halljoy_midi_output_prepare(OutputLedger* ledger, std::uint32_t message) noexcept;
extern "C" void halljoy_midi_output_complete(OutputLedger* ledger, std::uint32_t message) noexcept;
extern "C" std::size_t halljoy_midi_output_clear(OutputLedger* ledger, CleanupMessages* messages) noexcept;
#endif

struct ControlState {
    ControlUpdate Apply(std::uint16_t hid, std::uint16_t code, bool down, std::uint64_t tick) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
        ControlUpdate update{};
        halljoy_midi_controls_apply(this, hid, code, down, tick, &update);
        return update;
#else
        if (!keycode::IsSupported(hid) || !IsControlBinding(code) || tick < lastReset ||
            tick < lastEdges[hid]) return {0, Modifiers()};
        lastEdges[hid] = tick;
        auto& count = owners[code - kShiftBinding];
        bool edge = false;
        if (down && !held[hid]) {
            held[hid] = code;
            edge = ++count == 1;
        } else if (!down && held[hid] == code) {
            held[hid] = 0;
            edge = --count == 0;
        }
        return {edge && code >= kSustainFirst ? SustainMessage(code - kSustainFirst, down) : 0, Modifiers()};
#endif
    }

    std::uint16_t Release(std::uint64_t tick) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
        return halljoy_midi_controls_release(this, tick);
#else
        unsigned channels = 0;
        for (unsigned channel = 0; channel < kChannelCount; ++channel)
            if (owners[SustainBinding(channel) - kShiftBinding]) channels |= 1u << channel;
        held.fill(0);
        owners.fill(0);
        lastReset = tick;
        return static_cast<std::uint16_t>(channels);
#endif
    }

private:
    // The Rust producer mutates this same ABI payload in place.
    std::array<std::uint64_t, keycode::kCount> lastEdges{};
    std::array<std::uint16_t, keycode::kCount> held{};
    std::array<std::uint16_t, kLastBinding - kShiftBinding + 1> owners{};
    std::uint64_t lastReset = 0;

#if !defined(HALLJOY_RUST_MAPPING)
    std::uint8_t Modifiers() const noexcept {
        return static_cast<std::uint8_t>((owners[0] ? Shift : 0) | (owners[1] ? Control : 0));
    }
#endif
};

struct OutputLedger {
    bool Prepare(std::uint32_t message) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
        return halljoy_midi_output_prepare(this, message);
#else
        const auto address = Address(message);
        const auto status = message & 0xf0;
        const std::uint64_t bit = UINT64_C(1) << (address % 64);
        if (status == 0x90) {
            notes[address / 64] |= bit;
            channels |= 1u << (address / kNoteCount);
        } else if (status == 0x80 || status == 0xa0) {
            return (notes[address / 64] & bit) != 0;
        } else if (message == SustainMessage(message & 15, true)) {
            channels |= 1u << (message & 15);
        }
        return true;
#endif
    }

    void Complete(std::uint32_t message) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
        halljoy_midi_output_complete(this, message);
#else
        if ((message & 0xf0) == 0x80) {
            const auto address = Address(message);
            notes[address / 64] &= ~(UINT64_C(1) << (address % 64));
        }
#endif
    }

    std::size_t Clear(CleanupMessages& cleanup) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
        return halljoy_midi_output_clear(this, &cleanup);
#else
        std::size_t count = 0;
        for (unsigned address = 0; address < kAddressCount; ++address)
            if (notes[address / 64] & (UINT64_C(1) << (address % 64)))
                cleanup[count++] = Message(0x80, address, 0);
        for (unsigned channel = 0; channel < kChannelCount; ++channel)
            if (channels & (1u << channel)) cleanup[count++] = SustainMessage(channel, false);
        notes.fill(0);
        channels = 0;
        return count;
#endif
    }

private:
    std::array<std::uint64_t, kAddressCount / 64> notes{};
    std::uint16_t channels = 0;
};

#if defined(HALLJOY_RUST_MAPPING)
static_assert(sizeof(ControlUpdate) == 8);
static_assert(sizeof(ControlState) == 11608 && sizeof(OutputLedger) == 264);
#endif
}
