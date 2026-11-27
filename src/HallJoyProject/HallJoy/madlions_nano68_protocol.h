#pragma once

#include "analog_key_codes.h"
#include "mchose_jet75_protocol.h"

namespace halljoy::madlions_nano68 {
using jet75::Report;
using jet75::Settings;

inline constexpr std::uint16_t Vid = 0x373b, Pid = 0x106d, Version = 0x0108;
inline constexpr unsigned FlagOffset = 7, DebugBit = 8;
inline constexpr char BuildStamp[] = "Nov  8 2024,17:33:10";
inline constexpr std::uint16_t Version110 = 0x0110;
inline constexpr char BuildStamp110[] = "Apr  8 2025,15:17:01";
inline constexpr auto Fn = keycode::kFn;

inline constexpr auto& Keys = jet75::Nano68Keys;

inline bool IsControl(unsigned vid, unsigned pid, unsigned page, unsigned usage,
                      unsigned input, unsigned output, unsigned feature) noexcept {
    return vid == Vid && pid == Pid && page == 1 && !usage && input == 65 && output == 65 && !feature;
}

inline bool InfoReply(const Report& reply) noexcept {
    return reply[0] == 0xaa && reply[1] == 3 && !reply[2] && reply[4] >= 2 && reply[4] <= 56 &&
        !reply[5] && !reply[6] && !reply[7] && reply[3] == jet75::Checksum(reply);
}

inline bool Reviewed(const Report& reply) noexcept {
    if (!InfoReply(reply) || reply[4] != 22) return false;
    const auto version = jet75::Version(reply);
    if (version == Version)
        return std::equal(std::begin(BuildStamp), std::end(BuildStamp), reply.begin() + 10);
    return version == Version110 &&
        std::equal(std::begin(BuildStamp110), std::end(BuildStamp110), reply.begin() + 10);
}

enum class SharedState {
    QueryUnavailable, InfoUnavailable, Unreviewed, SettingsUnavailable, InvalidSettings, StreamOff, StreamOn
};

struct SharedInspection {
    SharedState state=SharedState::QueryUnavailable;
    unsigned version=0;
};

inline const char* Name(SharedState state) noexcept {
    constexpr const char* names[]={"query_unavailable", "info_unavailable", "unreviewed_firmware",
        "settings_unavailable", "invalid_settings", "debug_flag_clear", "debug_flag_set"};
    return names[static_cast<unsigned>(state)];
}

// Commands on the shared handle query firmware and settings only.
template<class Io>
SharedInspection InspectShared(Io& io) {
    Report info{};
    if(!io.ReadInfo(info) || !InfoReply(info))return {SharedState::InfoUnavailable};
    const auto version=jet75::Version(info);
    if(!Reviewed(info))return {SharedState::Unreviewed,version};
    Settings settings{};
    if(!io.ReadSettingsHeader(settings))return {SharedState::SettingsUnavailable,version};
    if(!jet75::ProfileValid(settings,0))return {SharedState::InvalidSettings,version};
    return {(settings[FlagOffset]&DebugBit)?SharedState::StreamOn:SharedState::StreamOff,version};
}

enum class Result {
    Verified, AlreadyEnabled, AlreadyRestored, Unreadable, InvalidSettings,
    ResetArmed, Unreviewed, Cancelled, AttemptSpent, UnverifiedWrite, NoOwnedWrite
};

inline const char* Name(Result result) noexcept {
    constexpr const char* names[] = {"verified", "already_enabled", "already_restored", "read_failed",
        "invalid_settings", "reset_armed", "unreviewed_firmware", "cancelled", "attempt_spent",
        "write_unverified", "no_owned_write"};
    return names[static_cast<unsigned>(result)];
}

// On both reviewed images, 06 merges one byte into the 0x20100 flash page and reloads
// the fixed 64-byte settings record. It reboots if byte 0 bit 0 is armed.
struct Lease {
    bool owned = false;

    template<class Io>
    Result Activate(Io& io, const Report& info, bool& attempted) {
        if (!Reviewed(info)) return Result::Unreviewed;
        if (io.Cancelled()) return Result::Cancelled;
        Settings settings{};
        const auto check = Read(io, settings, true);
        if (check != Result::Verified) return check;
        if (settings[FlagOffset] & DebugBit) return Result::AlreadyEnabled;
        if (jet75::WriteReboots(settings)) return Result::ResetArmed;
        if (attempted) return Result::AttemptSpent;
        if (io.Cancelled()) return Result::Cancelled;
        attempted = true;
        owned = true;
        return Set(io, settings[FlagOffset], true);
    }

    template<class Io>
    Result Restore(Io& io) {
        if (!owned) return Result::NoOwnedWrite;
        Settings settings{};
        const auto check = Read(io, settings, false);
        if (check != Result::Verified) return check;
        if (!(settings[FlagOffset] & DebugBit)) return Result::AlreadyRestored;
        if (jet75::WriteReboots(settings)) return Result::ResetArmed;
        return Set(io, settings[FlagOffset], false);
    }

private:
    template<class Io>
    static Result Read(Io& io, Settings& settings, bool opening) {
        if (!io.ReadSettings(settings, opening)) return Result::Unreadable;
        if (!jet75::ProfileValid(settings, 0)) return Result::InvalidSettings;
        return Result::Verified;
    }

    template<class Io>
    static Result Set(Io& io, std::uint8_t previous, bool enabled) {
        const auto request = jet75::FlagWrite(0, previous, enabled);
        io.Write(request);
        Settings after{};
        if (Read(io, after, false) != Result::Verified ||
            ((after[FlagOffset] & DebugBit) != 0) != enabled)
            return Result::UnverifiedWrite;
        return Result::Verified;
    }
};

inline constexpr std::size_t Channels = std::size(Keys) + 1;

inline std::size_t Slot(const Report& packet) noexcept {
    if (packet[0] != 0xa0) return Channels;
    if (packet[1] == 0xf0 && packet[2] == 0xff && packet[3] == 1)
        return std::size(Keys);
    if (packet[1] != 0x10) return Channels;
    const auto hid = jet75::Hid(packet[1], packet[2], packet[3]);
    const auto pos = std::lower_bound(std::begin(Keys), std::end(Keys), hid);
    return pos != std::end(Keys) && *pos == hid ? static_cast<std::size_t>(pos - std::begin(Keys)) : Channels;
}

struct Travel {
    std::array<bool, Channels> active{};
    std::array<bool, Channels> seen{};
    unsigned samples = 0, rejected = 0, channels = 0, held = 0, peak = 0, releases = 0;

    bool Consume(const Report& packet, jet75::Sample& value) noexcept {
        if (packet[0] != 0xa0) return false;
        const auto slot = Slot(packet);
        const unsigned depth = (packet[6] << 8) | packet[7];
        const unsigned maximum = (packet[14] << 8) | packet[15];
        if (slot == Channels || !jet75::KnownMaximum(maximum) || depth > maximum) {
            ++rejected;
            return false;
        }
        value = {slot == std::size(Keys) ? unsigned(Fn) : unsigned(Keys[slot]),
            static_cast<std::uint16_t>((depth * 1000u + maximum / 2) / maximum)};
        ++samples;
        if (!seen[slot]) { seen[slot] = true; ++channels; }
        if (!active[slot] && depth) { peak = std::max(peak, ++held); }
        if (active[slot] && !depth) { --held; ++releases; }
        active[slot] = depth != 0;
        return true;
    }
};

}
