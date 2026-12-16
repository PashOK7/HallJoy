#pragma once
#include "halljoy_keychron_depth.h"
#include "keychron_onboard_channel.h"
#include <algorithm>

namespace halljoy::k4_onboard {
template<class Wire>
HallJoyK4DepthPortV1 TravelPort(Wire& channel) noexcept
{
    static_assert(Packet{}.size() == HALLJOY_K4_DEPTH_PACKET_BYTES);
    return {&channel,
                +[](void* context) noexcept { return static_cast<Wire*>(context)->NowMs(); },
                +[](void* context) noexcept -> std::uint32_t { return static_cast<Wire*>(context)->Cancelled(); },
                +[](void* context) noexcept -> std::uint32_t { return static_cast<Wire*>(context)->FlushReadQueue(); },
                +[](void* context, const std::uint8_t* bytes, std::uint8_t* reply) noexcept -> std::uint32_t {
                    Packet command{}, packet{};
                    std::copy_n(bytes, command.size(), command.begin());
                    if (!static_cast<Wire*>(context)->Exchange(command, packet)) return 0;
                    std::copy(packet.begin(), packet.end(), reply);
                    return 1;
                },
                +[](void* context, std::uint8_t* reply) noexcept -> std::uint32_t {
                    Packet packet{};
                    if (!static_cast<Wire*>(context)->Read(packet)) return 0;
                    std::copy(packet.begin(), packet.end(), reply);
                    return 1;
                }};
}
}
