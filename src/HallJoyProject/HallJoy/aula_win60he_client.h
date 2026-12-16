#pragma once

#include "analog_key_codes.h"
#include "aula_win60he_protocol.h"

#include <array>
#include <cstddef>
#include <cstdint>

namespace aula_win60he
{
// The official transport allows up to one second for a command. These are
// deadlines, not sleeps: a successful HID read completes immediately.
constexpr std::uint32_t kSingleResponseTimeoutMs = 1000u;
constexpr std::uint32_t kMatrixResponseTimeoutMs = 1000u;
// sync + precision + 3 default-map reads + 2 complete active-map generations
// (5 reads each) + 2 travel halves.  The active map spans five commands and
// carries no generation counter, so one generation alone is not a coherent
// snapshot proof.
constexpr std::size_t kCapabilityTransactions = 17u;
constexpr std::size_t kMaximumCapabilityTransactions =
    7u + 2u * kMaximumKeyFunctionBatchCount;
static_assert(kMaximumCapabilityTransactions == 25u);

class ReportTransport
{
public:
    virtual ~ReportTransport() = default;
    virtual bool FlushInput() = 0;
    virtual bool WriteReport(const Report& report) = 0;
    virtual bool ReadReport(std::uint32_t timeoutMs, Report* out) = 0;
    virtual std::uint64_t NowMilliseconds() const noexcept = 0;
};

enum class FailureStage : std::uint8_t
{
    None = 0,
    SessionPoisoned,
    FlushInput,
    Write,
    ReadFirst,
    ReadContinuation,
    ParseFrame,
    DecodeSync,
    UnexpectedFirmware,
    DecodePrecision,
    UnexpectedPrecision,
    DecodeDefaultMap,
    UnexpectedDefaultMap,
    DecodeActiveMap,
    UnstableActiveMap,
    DecodeTravel,
    DecodeStatus,
    ImplausibleTravel,
};

struct Failure
{
    FailureStage stage = FailureStage::None;
    std::uint8_t command = 0;
    std::uint8_t selector = 0;
    std::uint8_t index = 0;
};

const char* FailureStageName(FailureStage stage) noexcept;

enum class TraceKind : std::uint8_t
{
    Transmit = 0,
    Receive,
    Error,
};
using TraceCallback = void(*)(
    void* context,
    TraceKind kind,
    const char* label,
    const Report* report) noexcept;
struct TraceSink
{
    TraceCallback callback = nullptr;
    void* context = nullptr;
};

struct ActiveMapSnapshot
{
    KeyFunctionMap functions{};
    ActiveKeyMap keyMap{};
    std::size_t mappedKeys = 0;
};

struct CapabilityProof
{
    CompatibilityProfile profile = CompatibilityProfile::ExactWin60HeMax;
    SyncInfo sync{};
    PrecisionStroke precision{};
    KeyMap defaultKeyMap{};
    KeyFunctionMap activeFunctions{};
    ActiveKeyMap keyMap{};
    std::size_t physicalKeyPositions = 0;
    std::size_t defaultMappedKeys = 0;
    std::size_t mappedKeys = 0;
    // Diagnostic builds may continue through semantic mismatches to discover
    // the device's complete read-only shape. Any non-zero bit still forbids
    // routing claim and analogue publication.
    std::uint32_t compatibilityMismatchMask = 0;
};

enum CapabilityMismatch : std::uint32_t
{
    CapabilityMismatch_Firmware = 1u << 0,
    CapabilityMismatch_Precision = 1u << 1,
    CapabilityMismatch_DefaultMap = 1u << 2,
    CapabilityMismatch_ActiveMapStability = 1u << 3,
    CapabilityMismatch_TravelPlausibility = 1u << 4,
};

using HidMilliSnapshot =
    std::array<std::uint16_t, halljoy::keycode::kCount>;
struct SnapshotResult
{
    HidMilliSnapshot milli{};
    std::uint32_t activeKeys = 0;
};

class Client
{
public:
    explicit Client(ReportTransport& transport, TraceSink trace = {}) noexcept;

    bool Probe(
        CapabilityProof* out,
        Failure* failure = nullptr,
        CompatibilityPolicy policy = {});
    bool ReadActiveMap(
        const KeyMap& defaultKeyMap,
        ActiveMapSnapshot* out,
        Failure* failure = nullptr,
        std::uint32_t board = 0);
    enum class RefreshStep { Pending, Ready, Retain, Failed };
    static bool DirectPoll(std::uint32_t board, const KeyMap& factory) noexcept;
    RefreshStep RefreshActiveMap(const KeyMap& factory, std::uint32_t board,
        ActiveMapSnapshot* out, Failure* failure);
    bool ReadTravelMatrix(
        const CapabilityProof& proof,
        TravelMatrix* out,
        Failure* failure = nullptr);
    bool QueryStatus(StatusMatrix* out, Failure* failure = nullptr);

    bool IsUsable() const noexcept { return !poisoned_; }
    std::uint32_t CompatibilityMismatchMask() const noexcept
    {
        return compatibilityMismatchMask_;
    }

private:
#if defined(HALLJOY_RUST_MAPPING) && !defined(HALLJOY_AULA_AGGRESSIVE_TRACE)
    // Mirrors Rust AssignmentScan. A new exclusive session owns a new Client.
    struct AssignmentScan {
        KeyFunctionMap first{}, second{};
        std::uint8_t next{};
    } refresh_;
    static_assert(sizeof(AssignmentScan) == 506 && offsetof(AssignmentScan, next) == 504);
    struct RoundContext { Client* client; Failure* failure; };
    static bool ReadPayload(void* context, std::uint8_t command, std::uint8_t index,
        const std::uint8_t* query, std::uint8_t* response);
#else
    bool ReadActiveMapGeneration(
        const KeyMap& defaultKeyMap,
        ActiveMapSnapshot* out,
        Failure* failure);
#endif
    bool ReadResponse(
        const char* label,
        std::uint8_t requestCommand,
        std::size_t expectedReports,
        std::uint32_t timeoutMs,
        ResponseStream* outStream,
        std::size_t* outBytes,
        Failure* failure,
        std::uint8_t selector,
        std::uint8_t index);
    bool Transact(
        const char* label,
        const Report& request,
        std::uint8_t requestCommand,
        std::size_t expectedReports,
        std::uint32_t timeoutMs,
        ResponseStream* outStream,
        std::size_t* outBytes,
        Failure* failure,
        std::uint8_t selector,
        std::uint8_t index);

    void Trace(
        TraceKind kind,
        const char* label,
        const Report* report) const noexcept;
    void Fail(
        Failure* failure,
        FailureStage stage,
        std::uint8_t command,
        std::uint8_t selector,
        std::uint8_t index,
        const char* traceLabel) noexcept;

    ReportTransport& transport_;
    TraceSink trace_{};
    bool poisoned_ = false;
    std::uint32_t compatibilityMismatchMask_ = 0;
};

bool TravelValuesPlausible(
    const TravelHalf& values,
    const KeyMap& physicalMap,
    std::uint8_t firstMatrixRow,
    const PrecisionStroke& precision) noexcept;
void BuildHidMilliSnapshot(
    const ActiveKeyMap& activeMap,
    const TravelMatrix& travel,
    std::uint16_t maximumTravelUm,
    SnapshotResult* out) noexcept;
}
