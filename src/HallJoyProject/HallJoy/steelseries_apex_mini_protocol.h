#pragma once

#include "physical_analog_state.h"
#include "steelseries_apex_protocol.h"

namespace halljoy::apex::mini {
constexpr unsigned kPid = 0x1626;
constexpr unsigned kFeatureBytes = 642;
constexpr unsigned kSlots = 68;
constexpr unsigned kAdcMax = 4095;
constexpr char kAnsiProduct[] = "APEXPROMINIWIRELESS-1038-1626-ANSI";

inline bool Collection(unsigned page, unsigned usage, unsigned in, unsigned out, unsigned feature) {
    return page == 0xffc0 && usage == 1 && in == 65 && out == 65 && feature == kFeatureBytes;
}

// GG's index map intersected with the 61 physical ANSI hit zones. Zero slots
// belong to other physical regions. The SteelSeries Fn position uses HallJoy's Fn code.
inline constexpr std::array<std::uint16_t, kSlots> kAnsiMap = {
    41,30,31,32,33,34,35,36,37,38,39,45,46,0,43,20,26,8,21,23,28,24,12,18,19,47,48,49,57,4,22,7,
    9,10,11,13,14,15,51,52,0,40,225,0,29,27,6,25,5,17,16,54,55,56,0,229,224,227,226,0,44,0,0,230,
    231,0x409,228,42
};

inline Report NordicVersionRequest() { Report p{}; p[1] = 0xd0; return p; }
inline Report StmVersionRequest() { Report p{}; p[1] = 5; p[2] = 0x90; return p; }
inline Report LayoutRequest() { Report p{}; p[1] = 0xb4; return p; }
inline bool IsLateLayoutReply(const Report& reply) { return reply[1] != 0xb1; }
inline Report StmPage(unsigned command, unsigned offset, unsigned count) {
    Report p{};
    p[1] = 5;
    p[2] = static_cast<unsigned char>(command);
    p[3] = static_cast<unsigned char>(count);
    p[4] = static_cast<unsigned char>(offset);
    return p;
}

inline bool ReadOnlyRequest(const Report& p) {
    if (p == NordicVersionRequest() || p == StmVersionRequest() || p == LayoutRequest()) return true;
    if (p[1] != 5 || (p[2] != 0xb1 && p[2] != 0xa2)) return false;
    const unsigned count = p[3], offset = p[4];
    return count && count <= (p[2] == 0xb1 ? 15u : 32u) && offset < kSlots &&
           count <= kSlots - offset && p == StmPage(p[2], offset, count);
}

enum class Stage { NordicVersion, StmVersion, Layout, Calibration, FirstFrame, Live };
enum class Error { None, Transport, Firmware, CalibrationEnvelope, NoCalibration, SensorEnvelope };
struct Outcome {
    Stage stage;
    Error error = Error::None;
    unsigned page = 0;
    unsigned envelope = 0;
    explicit operator bool() const { return error == Error::None; }
};

class Session {
public:
    template<class Exchange>
    Outcome Start(Exchange&& exchange) {
        Report reply{};
        if (exchange(NordicVersionRequest(), reply) != ExchangeResult::Received)
            return {Stage::NordicVersion, Error::Transport};
        if (!Version(reply)) return {Stage::NordicVersion, Error::Firmware};
        if (exchange(StmVersionRequest(), reply) != ExchangeResult::Received)
            return {Stage::StmVersion, Error::Transport};
        if (!Version(reply)) return {Stage::StmVersion, Error::Firmware};
        const auto layout = exchange(LayoutRequest(), reply);
        if (layout == ExchangeResult::Failed) return {Stage::Layout, Error::Transport};
        // Unknown B4 metadata only removes uncertain physical positions. After
        // a timeout, require a synchronized B1 reply before any echo-free A2.
        ansi_ = layout == ExchangeResult::Received &&
            std::all_of(reply.begin(), reply.begin() + 5, [](unsigned char byte) { return byte == 0; });

        for (unsigned offset = 0; offset < kSlots; offset += 15) {
            const unsigned count = std::min(15u, kSlots - offset);
            const bool layoutMayBePending = offset == 0 && layout == ExchangeResult::ReadTimeout;
            if (exchange(StmPage(0xb1, offset, count), reply, layoutMayBePending) != ExchangeResult::Received)
                return {Stage::Calibration, Error::Transport, offset};
            const unsigned mismatch = (reply[0] != 0 ? 1u : 0u) |
                                      (reply[1] != 0xb1 ? 2u : 0u) |
                                      (reply[2] != count ? 4u : 0u) |
                                      (reply[3] != offset ? 8u : 0u);
            if (mismatch) return {Stage::Calibration, Error::CalibrationEnvelope, offset, mismatch};
            if (reply[4] != 0) continue;
            for (unsigned i = 0; i < count; ++i) {
                const unsigned low = Le16(reply.data() + 5 + 4 * i);
                const unsigned high = Le16(reply.data() + 7 + 4 * i);
                if (high > low && high <= kAdcMax)
                    ranges_[offset + i] = {static_cast<std::uint16_t>(low), static_cast<std::uint16_t>(high)};
            }
        }
        const auto first = ReadFrame(exchange, Stage::FirstFrame);
        if (!first) return first;
        for (unsigned slot = 0; slot < kSlots; ++slot) {
            const auto hid = Hid(slot);
            if (hid && ranges_[slot].high > ranges_[slot].low) ++mapped_;
        }
        if (!mapped_) return {Stage::FirstFrame, Error::NoCalibration};
        return {Stage::FirstFrame};
    }

    template<class Exchange>
    Outcome ReadFrame(Exchange&& exchange, Stage stage = Stage::Live) {
        Matrix next{};
        Report reply{};
        for (unsigned offset = 0; offset < kSlots; offset += 32) {
            const unsigned count = std::min(32u, kSlots - offset);
            if (exchange(StmPage(0xa2, offset, count), reply) != ExchangeResult::Received)
                return {stage, Error::Transport, offset};
            if (reply[0]) return {stage, Error::SensorEnvelope, offset, 1};
            for (unsigned i = 0; i < count; ++i) {
                const unsigned raw = Le16(reply.data() + 1 + 2 * i);
                if (Hid(offset + i) && raw > kAdcMax)
                    return {stage, Error::SensorEnvelope, offset, 2};
                next[offset + i] = static_cast<std::uint16_t>(raw);
            }
        }
        raw_ = next;
        return {stage};
    }

    void Bind(physical_analog::Publication& values) const {
        for (unsigned slot = 0; slot < kSlots; ++slot)
            if (const auto hid = Hid(slot); hid && ranges_[slot].high > ranges_[slot].low)
                values.Bind(static_cast<std::uint8_t>(slot + 1), hid);
    }

    unsigned Publish(physical_analog::Publication& values, std::uint64_t now,
                     std::uint64_t& releases) const {
        unsigned active = 0;
        for (unsigned slot = 0; slot < kSlots; ++slot) {
            if (!Hid(slot) || ranges_[slot].high <= ranges_[slot].low) continue;
            const auto id = static_cast<std::uint8_t>(slot + 1);
            const auto depth = Normalize(raw_[slot], ranges_[slot]);
            active += depth != 0;
            if (!depth && values.PhysicalMilli(id)) ++releases;
            values.Publish(id, depth, now);
        }
        return active;
    }

    bool Ansi() const { return ansi_; }
    unsigned Mapped() const { return mapped_; }

private:
    static bool Version(const Report& reply) {
        return reply[0] == 0 && std::memcmp(reply.data() + 1, "3.24.1", 7) == 0;
    }

    std::uint16_t Hid(unsigned slot) const {
        const auto hid = kAnsiMap[slot];
        if (ansi_) return hid;
        switch (hid) {
        case 40: case 42: case 49: case 229: case 230: case 231: case 0x409: return 0;
        default: return hid;
        }
    }

    bool ansi_ = false;
    unsigned mapped_ = 0;
    Ranges ranges_{};
    Matrix raw_{};
};
} // namespace halljoy::apex::mini
