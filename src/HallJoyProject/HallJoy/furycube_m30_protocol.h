#pragma once

#include "analog_key_codes.h"
#include "mchose_jet75_protocol.h"

namespace halljoy::furycube_m30 {
using jet75::Report;
using jet75::Settings;
using Base = std::array<std::uint8_t, 4>;
inline constexpr unsigned Vid = 0x19f5, Pid = 0xfb28, Version = 0x0111;
inline constexpr unsigned FlagOffset = 7, DebugBit = 8;
inline constexpr auto Fn = keycode::kFn;
inline constexpr std::uint16_t Slots[] = {
    41,30,31,32,33,34,35,43,20,26,8,21,23,57,4,22,7,9,10,225,29,27,6,25,5,224,Fn,226,44
};
inline constexpr unsigned SwitchLimit[] = {375, 341, 351};
using Limits = std::array<std::uint16_t, std::size(Slots)>;

inline bool IsControl(unsigned vid, unsigned pid, unsigned interfaceNumber, unsigned page,
                      unsigned usage, unsigned input, unsigned output) noexcept {
    return vid == Vid && pid == Pid && interfaceNumber == 1 && page == 1 && usage == 0 &&
        input == 65 && output == 65;
}

inline bool InfoReply(const Report& reply) noexcept {
    return reply[0] == 0xaa && reply[1] == 3 && !reply[2] && reply[4] >= 2 && reply[4] <= 56 &&
        !reply[5] && !reply[6] && !reply[7] && reply[3] == jet75::Checksum(reply);
}

inline bool Reviewed(const Report& reply) noexcept {
    constexpr char stamp[] = "Nov 24 2025,11:42:21";
    return InfoReply(reply) && reply[4] == 22 && jet75::Version(reply) == Version &&
        std::equal(stamp, stamp + sizeof(stamp) - 1, reply.begin() + 10);
}

inline Report ReadTriggers(unsigned offset, unsigned count) noexcept {
    Report request{};
    request[0] = 0x55;
    request[1] = 0xa0;
    request[4] = static_cast<std::uint8_t>(count);
    request[5] = static_cast<std::uint8_t>(offset);
    request[6] = static_cast<std::uint8_t>(offset >> 8);
    request[3] = jet75::Checksum(request);
    return request;
}

inline unsigned Limit(unsigned type) noexcept {
    return type < std::size(SwitchLimit) ? SwitchLimit[type] : SwitchLimit[0];
}

inline std::size_t PacketSlot(const Report& p) noexcept {
    const unsigned hid = p[1] == 0xf0 && p[2] == 0xff && p[3] == 1 ? Fn : jet75::Hid(p[1], p[2], p[3]);
    return static_cast<std::size_t>(std::find(std::begin(Slots), std::end(Slots), hid) - std::begin(Slots));
}

enum class Result {
    Verified, AlreadyEnabled, UnknownBuild, Unreadable, OtherProfile, InvalidSettings,
    ResetArmed, ProfileChanged, Cancelled, AttemptSpent, WriteUnverified, NoOwnedWrite, AlreadyRestored
};

inline const char* Name(Result result) noexcept {
    constexpr const char* names[] = {"verified", "already_enabled", "unreviewed_firmware",
        "read_failed", "requires_profile_zero", "invalid_settings", "reset_armed", "profile_changed",
        "cancelled", "attempt_spent", "write_unverified", "no_owned_write", "already_restored"};
    return names[static_cast<unsigned>(result)];
}

struct Lease {
    bool owned = false;

    template<class Io>
    Result Activate(Io& io, const Report& info, bool& attempted) {
        if (!Reviewed(info)) return Result::UnknownBuild;
        if (io.Cancelled()) return Result::Cancelled;
        Base before{}, after{};
        Settings settings{};
        if (!io.ReadBase(before) || !io.ReadSettings(settings) || !io.ReadBase(after)) return Result::Unreadable;
        if (before[0] != after[0]) return Result::ProfileChanged;
        // The boot path uses byte zero of the 04 record as the profile index.
        // The AA BB marker is checked only in the separate 05 settings record.
        if (before[0] != 0) return Result::OtherProfile;
        if (!jet75::ProfileValid(settings, 0)) return Result::InvalidSettings;
        if (settings[FlagOffset] & DebugBit) return Result::AlreadyEnabled;
        if (jet75::WriteReboots(settings)) return Result::ResetArmed;
        if (attempted) return Result::AttemptSpent;
        if (io.Cancelled()) return Result::Cancelled;
        attempted = true;
        owned = true;
        const auto result = Set(io, settings, true);
        if (result != Result::Verified) return result;
        if (!io.ReadBase(after)) return Result::Unreadable;
        return after[0] == before[0] ? Result::Verified : Result::ProfileChanged;
    }

    template<class Io>
    Result Restore(Io& io) {
        if (!owned) return Result::NoOwnedWrite;
        Settings settings{};
        if (!io.ReadSettings(settings)) return Result::Unreadable;
        if (!jet75::ProfileValid(settings, 0)) return Result::InvalidSettings;
        if (!(settings[FlagOffset] & DebugBit)) return Result::AlreadyRestored;
        if (jet75::WriteReboots(settings)) return Result::ResetArmed;
        // Offset 7 is within the active buffer even if the profile switched.
        // The writer reloads whichever profile is active before returning.
        return Set(io, settings, false);
    }

private:
    template<class Io>
    static Result Set(Io& io, Settings expected, bool enabled) {
        const auto request = jet75::FlagWrite(0, expected[FlagOffset], enabled);
        io.Write(request);
        expected[FlagOffset] = request[8];
        Settings after{};
        return io.ReadSettings(after) && after == expected ? Result::Verified : Result::WriteUnverified;
    }
};

struct Travel {
    Limits limits{};
    std::array<std::uint16_t, std::size(Slots)> current{};
    std::array<bool, std::size(Slots)> seen{};
    unsigned samples = 0, rejected = 0, channels = 0, active = 0, peak = 0, releases = 0;

    bool Consume(const Report& p, jet75::Sample& value) noexcept {
        if (p[0] != 0xa0) return false;
        const auto slot = PacketSlot(p);
        const unsigned depth = jet75::DepthFields(p)[0];
        if (slot == std::size(Slots) || depth > SwitchLimit[0]) {
            ++rejected;
            return false;
        }
        const unsigned maximum = limits[slot] ? limits[slot] : SwitchLimit[0];
        const auto scaled = jet75::DepthMilli(std::min(depth, maximum), maximum);
        value = {Slots[slot], scaled, halljoy_depth_ratio(depth, maximum)};
        ++samples;
        if (!seen[slot]) { seen[slot] = true; ++channels; }
        if (current[slot] && !scaled) { --active; ++releases; }
        else if (!current[slot] && scaled) { ++active; peak = std::max(peak, active); }
        current[slot] = scaled;
        return true;
    }
};
}
