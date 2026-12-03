#include "hex80_protocol.h"

#include <algorithm>
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_hex80.h"
#endif

namespace hex80
{
namespace
{
std::array<std::uint8_t, kPayloadBytes> BuildBase(
    std::uint8_t operation, std::uint8_t subcommand) noexcept
{
    std::array<std::uint8_t, kPayloadBytes> payload{};
    payload[0] = operation;
    payload[1] = kCustomCommand;
    payload[2] = subcommand;
    return payload;
}
}

std::array<std::uint8_t, kPayloadBytes> BuildCalibrationFinishPayload() noexcept
{
    return BuildBase(kSetValue, kCalibrationFinish);
}

std::array<std::uint8_t, kPayloadBytes> BuildTravelInfoPayload() noexcept
{
    return BuildBase(kGetValue, kTravelInfo);
}

std::array<std::uint8_t, kPayloadBytes> BuildTravelBufferPayload(
    std::uint16_t offset, std::uint8_t size) noexcept
{
    auto payload = BuildBase(kGetValue, kTravelBuffer);
    payload[5] = static_cast<std::uint8_t>((offset >> 8) & 0xFFu);
    payload[6] = static_cast<std::uint8_t>(offset & 0xFFu);
    payload[7] = size;
    return payload;
}

bool EncodeOutputReport(const std::array<std::uint8_t, kPayloadBytes>& payload,
    std::uint8_t* report, std::size_t reportBytes) noexcept
{
    if (!report || reportBytes < kMinPayloadBytes + 1u) return false;
    const auto count = std::min(payload.size(), reportBytes - 1u);
    if (std::any_of(payload.begin() + count, payload.end(), [](std::uint8_t v) { return v != 0; }))
        return false;
    std::fill(report, report + reportBytes, std::uint8_t{0});
    std::copy_n(payload.begin(), count, report + 1u);
    return true;
}

std::uint16_t NormalizeTravelToMilli(std::uint16_t travel, std::uint16_t travelMax,
    std::uint16_t deadzone) noexcept
{
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_hex80_milli(travel, travelMax, deadzone);
#else
    if (travel <= deadzone || travelMax <= deadzone)
        return 0;
    if (travel >= travelMax)
        return 1000;
    const std::uint32_t numerator =
        static_cast<std::uint32_t>(travel - deadzone) * 1000u;
    const std::uint32_t denominator =
        static_cast<std::uint32_t>(travelMax - deadzone);
    const std::uint32_t milli = (numerator + denominator / 2u) / denominator;
    return static_cast<std::uint16_t>(std::min<std::uint32_t>(milli, 1000u));
#endif
}

const std::uint8_t* FindPayload(
    const std::uint8_t* data, std::size_t bytes,
    std::uint8_t operation, std::uint8_t subcommand,
    std::size_t* outPayloadBytes) noexcept
{
    if (outPayloadBytes) *outPayloadBytes = 0;
#if defined(HALLJOY_RUST_MAPPING)
    const auto offset = halljoy_hex80_payload(data, bytes, operation, subcommand);
    if (offset < 0) return nullptr;
    if (outPayloadBytes) *outPayloadBytes = bytes - offset;
    return data + offset;
#else
    if (!data || bytes < 3) return nullptr;

    if (data[0] == operation && data[1] == kCustomCommand && data[2] == subcommand)
    {
        if (outPayloadBytes) *outPayloadBytes = bytes;
        return data;
    }
    if (bytes >= 4 && data[0] == 0 &&
        data[1] == operation && data[2] == kCustomCommand && data[3] == subcommand)
    {
        if (outPayloadBytes) *outPayloadBytes = bytes - 1u;
        return data + 1u;
    }
    return nullptr;
#endif
}

bool MatchesRequest(const std::array<std::uint8_t, kPayloadBytes>& request,
    const std::uint8_t* data, std::size_t bytes) noexcept
{
    if (request[0] != kGetValue || request[1] != kCustomCommand ||
        (request[2] != kTravelInfo && request[2] != kTravelBuffer)) return false;
    std::size_t length = 0;
    const auto* reply = FindPayload(data, bytes, request[0], request[2], &length);
    if (!reply) return false;
    if (request[2] == kTravelInfo) return length >= 5;
    return length >= 8u + std::size_t(request[7]) * 5u &&
        request[7] > 0 && request[7] <= kChunkSize &&
        reply[5] == request[5] && reply[6] == request[6] && reply[7] == request[7];
}

bool DecodeTravelInfo(
    const std::uint8_t* data, std::size_t bytes,
    std::uint16_t& outTravelMax) noexcept
{
    outTravelMax = 0;
    std::size_t payloadBytes = 0;
    const auto* payload = FindPayload(data, bytes, kGetValue, kTravelInfo, &payloadBytes);
    if (!payload || payloadBytes < 5) return false;
    const std::uint16_t value = static_cast<std::uint16_t>(
        (static_cast<std::uint16_t>(payload[3]) << 8) | payload[4]);
    // Reject accidental prefix collisions and obviously nonsensical scales.
    if (value < 256 || value > 20000) return false;
    outTravelMax = value;
    return true;
}

bool DecodeTravelChunk(
    const std::uint8_t* data, std::size_t bytes,
    std::uint16_t expectedOffset, std::uint8_t expectedSize,
    std::uint16_t travelMax,
    std::array<TravelEntry, kChunkSize>& outEntries,
    std::size_t& outCount) noexcept
{
    return DecodeTravelChunk(kHex80Model, data, bytes, expectedOffset, expectedSize,
        travelMax, outEntries, outCount);
}

bool DecodeTravelChunk(const Model& model,
    const std::uint8_t* data, std::size_t bytes,
    std::uint16_t expectedOffset, std::uint8_t expectedSize,
    std::uint16_t travelMax,
    std::array<TravelEntry, kChunkSize>& outEntries,
    std::size_t& outCount) noexcept
{
    outEntries = {};
    outCount = 0;
    if (!model.slotToHid || expectedSize == 0 || expectedSize > kChunkSize ||
        expectedOffset >= model.slots ||
        static_cast<std::size_t>(expectedOffset) + expectedSize > model.slots)
        return false;

    std::size_t payloadBytes = 0;
    const auto* payload = FindPayload(data, bytes, kGetValue, kTravelBuffer, &payloadBytes);
    if (!payload || payloadBytes < 8) return false;

#if defined(HALLJOY_RUST_MAPPING)
    std::array<HallJoyHexReading, kChunkSize> decoded{};
    if (!halljoy_hex80_chunk(payload, payloadBytes, expectedOffset, expectedSize,
                             travelMax, model.rawDeadzone, decoded.data())) return false;
    for (std::uint16_t i = 0; i < expectedSize; ++i)
    {
        const auto slot = static_cast<std::uint16_t>(expectedOffset + i);
        const auto& sample = decoded[i];
        outEntries[i] = {slot, model.slotToHid[slot], sample.adc, sample.travel,
                         static_cast<std::uint8_t>(sample.status), sample.milli};
    }
    outCount = expectedSize;
    return true;
#else
    const std::uint16_t returnedOffset = static_cast<std::uint16_t>(
        (static_cast<std::uint16_t>(payload[5]) << 8) | payload[6]);
    const std::uint8_t returnedSize = payload[7];
    if (returnedOffset != expectedOffset || returnedSize != expectedSize)
        return false;

    const std::size_t needed = 8u + static_cast<std::size_t>(returnedSize) * 5u;
    if (payloadBytes < needed) return false;

    const std::uint32_t plausibleLimit = std::min<std::uint32_t>(
        0xFFFFu, std::max<std::uint32_t>(travelMax, kDefaultTravelMax) * 2u);
    std::array<TravelEntry, kChunkSize> staged{};
    std::size_t cursor = 8;
    for (std::size_t index = 0; index < returnedSize; ++index, cursor += 5)
    {
        const std::uint16_t slot = static_cast<std::uint16_t>(returnedOffset + index);
        TravelEntry entry{};
        entry.slot = slot;
        entry.hid = model.slotToHid[slot];
        entry.adc = static_cast<std::uint16_t>(
            (static_cast<std::uint16_t>(payload[cursor]) << 8) | payload[cursor + 1]);
        entry.travel = static_cast<std::uint16_t>(
            (static_cast<std::uint16_t>(payload[cursor + 2]) << 8) | payload[cursor + 3]);
        entry.status = payload[cursor + 4];
        if (entry.travel > plausibleLimit) return false;
        entry.milli = NormalizeTravelToMilli(entry.travel, travelMax, model.rawDeadzone);
        staged[index] = entry;
    }
    outEntries = staged;
    outCount = returnedSize;
    return true;
#endif
}
}
