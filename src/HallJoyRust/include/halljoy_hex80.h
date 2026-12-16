#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {
struct HallJoyHexReading { std::uint16_t adc, travel, status, milli; };
std::int32_t halljoy_hex80_payload(const std::uint8_t* data, std::size_t size, std::uint8_t operation,
                                  std::uint8_t subcommand);
std::uint16_t halljoy_hex80_milli(std::uint16_t raw, std::uint16_t maximum, std::uint16_t deadzone);
bool halljoy_hex80_chunk(const std::uint8_t* data, std::size_t size, std::uint16_t offset, std::uint8_t count,
                         std::uint16_t maximum, std::uint16_t deadzone, HallJoyHexReading* output);

// Called synchronously. A host returns -1 for cancellation, 0 for a
// missed reply and 1 for a published chunk.
enum class HallJoyHexSweep : std::uint8_t { Cancelled, Complete, Partial, Lost };
HallJoyHexSweep halljoy_hex_sweep_v1(std::size_t slots, std::uint8_t* failures, void* context,
    std::int32_t (*poll)(void*, std::uint16_t, std::uint8_t, std::uint32_t));

// Synchronous Rust polling driver. Each host callback runs on the owning
// HID worker. receive copies at most 4096 payload bytes without a report ID.
struct HallJoyRs6Host {
    void* context;
    std::uint64_t (*now)();
    bool (*cancelled)(void*);
    void (*priorities)(void*, std::uint8_t*);
    bool (*send)(void*, std::uint8_t);
    std::size_t (*receive)(void*, std::uint32_t, std::uint8_t*);
    void (*publish)(void*, std::uint8_t, const HallJoyHexReading*, std::uint32_t, bool);
    void (*event)(std::uint32_t, std::uint32_t);
};
bool halljoy_rs6_poll_v1(HallJoyRs6Host* host, std::uint16_t maximum, std::uint16_t zone);
}
