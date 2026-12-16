#pragma once
#include "analog_depth_rust.h"

#include "physical_analog_state.h"
#include "steelseries_apex_protocol.h"

namespace halljoy::apex::mini {
constexpr unsigned kPid = 0x1626;
constexpr unsigned kReceiverPid = 0x1624;
// The stock receiver retains a pending request for 5 seconds.
constexpr unsigned kReceiverRecoveryMs = 5500;
enum class Transport { Usb, Radio };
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
inline Report ReceiverVersionRequest() { Report p{}; p[1] = 0x90; return p; }
inline unsigned char KeyboardCommand(unsigned char command, Transport transport) {
    return transport == Transport::Radio ? static_cast<unsigned char>(command | 0x40) : command;
}
inline Report StmVersionRequest(Transport transport = Transport::Usb) { Report p{}; p[1] = KeyboardCommand(5, transport); p[2] = 0x90; return p; }
inline Report LayoutRequest(Transport transport = Transport::Usb) { Report p{}; p[1] = KeyboardCommand(0xb4, transport); return p; }
inline bool IsLateLayoutReply(const Report& reply) { return reply[1] != 0xb1; }
inline Report StmPage(unsigned command, unsigned offset, unsigned count, Transport transport = Transport::Usb) {
    Report p{};
    p[1] = KeyboardCommand(5, transport);
    p[2] = static_cast<unsigned char>(command);
    p[3] = static_cast<unsigned char>(count);
    p[4] = static_cast<unsigned char>(offset);
    return p;
}

inline bool ReadOnlyRequest(const Report& p, Transport transport = Transport::Usb) {
    if (transport == Transport::Radio && p == ReceiverVersionRequest()) return true;
    if (p == NordicVersionRequest() || p == StmVersionRequest(transport) || p == LayoutRequest(transport))
        return true;
    if (p[1] != KeyboardCommand(5, transport) || (p[2] != 0xb1 && p[2] != 0xa2)) return false;
    const unsigned count = p[3], offset = p[4];
    return count && count <= (p[2] == 0xb1 ? 15u : 32u) && offset < kSlots &&
           count <= kSlots - offset && p == StmPage(p[2], offset, count, transport);
}

enum class Stage { NordicVersion, StmVersion, Layout, Calibration, FirstFrame, Live, ReceiverVersion };
enum class Error { None, Transport, Firmware, CalibrationEnvelope, NoCalibration, SensorEnvelope, ReceiverStatus, Timeout };
struct Outcome {
    Stage stage;
    Error error = Error::None;
    unsigned page = 0;
    unsigned envelope = 0;
    explicit operator bool() const { return error == Error::None; }
};

class Session {
public:
    explicit Session(Transport transport = Transport::Usb) : transport_(transport) {}

    template<class Exchange>
    Outcome Start(Exchange&& exchange) {
        Report reply{};
        const auto verify = [&](const Report& request, Stage stage) -> Outcome {
            const auto received = CheckReply(exchange(request, reply), reply, stage);
            if (!received) return received;
            return {stage, Version(reply) ? Error::None : Error::Firmware};
        };
        if (transport_ == Transport::Radio) {
            const auto receiver = verify(ReceiverVersionRequest(), Stage::ReceiverVersion);
            if (!receiver) return receiver;
        }
        const auto nordic = verify(NordicVersionRequest(), Stage::NordicVersion);
        if (!nordic) return nordic;
        const auto stm = verify(StmVersionRequest(transport_), Stage::StmVersion);
        if (!stm) return stm;
        const auto layout = exchange(LayoutRequest(transport_), reply);
        const auto layoutResult = CheckReply(layout, reply, Stage::Layout);
        // A radio timeout may leave a remote request queued in the receiver.
        // Reopen later instead of issuing another command into that session.
        if (layout == ExchangeResult::Failed || (transport_ == Transport::Radio && !layoutResult))
            return layoutResult;
        // Unknown B4 metadata only removes uncertain physical positions. After
        // a timeout, require a synchronized B1 reply before any echo-free A2.
        ansi_ = layout == ExchangeResult::Received &&
            std::all_of(reply.begin(), reply.begin() + 5, [](unsigned char byte) { return byte == 0; });

        for (unsigned offset = 0; offset < kSlots; offset += 15) {
            const unsigned count = std::min(15u, kSlots - offset);
            const bool layoutMayBePending = offset == 0 && layout == ExchangeResult::ReadTimeout;
            const auto received = exchange(StmPage(0xb1, offset, count, transport_), reply, layoutMayBePending);
            const auto checked = CheckReply(received, reply, Stage::Calibration, offset);
            if (!checked) return checked;
#if defined(HALLJOY_RUST_MAPPING)
            const unsigned mismatch = halljoy_apex_mini_ranges(reply.data(), offset, count, ranges_.data());
            if (mismatch) return {Stage::Calibration, Error::CalibrationEnvelope, offset, mismatch};
#else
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
#endif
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
            const auto received = exchange(StmPage(0xa2, offset, count, transport_), reply);
            const auto checked = CheckReply(received, reply, stage, offset);
            if (!checked) return checked;
#if defined(HALLJOY_RUST_MAPPING)
            std::uint32_t physical = 0;
            for (unsigned i = 0; i < count; ++i)
                if (Hid(offset + i)) physical |= std::uint32_t{1} << i;
            if (const auto envelope = halljoy_apex_mini_depth(reply.data(), offset, count, physical, next.data()))
                return {stage, Error::SensorEnvelope, offset, envelope};
#else
            if (reply[0]) return {stage, Error::SensorEnvelope, offset, 1};
            for (unsigned i = 0; i < count; ++i) {
                const unsigned raw = Le16(reply.data() + 1 + 2 * i);
                if (Hid(offset + i) && raw > kAdcMax)
                    return {stage, Error::SensorEnvelope, offset, 2};
                next[offset + i] = static_cast<std::uint16_t>(raw);
            }
#endif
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
            const auto depth = calibrated_depth(raw_[slot], ranges_[slot].low, ranges_[slot].high);
            active += depth != 0;
            if (!depth && values.PhysicalDepth(id)) ++releases;
            values.PublishDepth(id, depth, now);
        }
        return active;
    }

    bool Ansi() const { return ansi_; }
    unsigned Mapped() const { return mapped_; }

private:
    Outcome CheckReply(ExchangeResult received, const Report& reply, Stage stage, unsigned page = 0) const {
        if (received != ExchangeResult::Received) {
            const bool radioTimeout = transport_ == Transport::Radio && received == ExchangeResult::ReadTimeout;
            return {stage, radioTimeout ? Error::Timeout : Error::Transport, page};
        }
        // The receiver also sends two-byte statuses in this report envelope.
        // HID padding is unspecified. An ambiguous ADC prefix is discarded.
        if (transport_ == Transport::Radio && !reply[0] && reply[1] == 0x40 &&
            (reply[2] == 0x0a || reply[2] == 0x0f))
            return {stage, Error::ReceiverStatus, page, reply[2]};
        return {stage};
    }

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

    const Transport transport_;
    bool ansi_ = false;
    unsigned mapped_ = 0;
    Ranges ranges_{};
    Matrix raw_{};
};
} // namespace halljoy::apex::mini
