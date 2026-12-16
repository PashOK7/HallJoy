#pragma once

#include <cstdint>
#include <functional>
#include <string>

enum class NativeAnalogProtocol : std::uint8_t
{
    Mad68A0 = 1,
    Hex80 = 2,
    Addressed09402 = 3,
    SparkLink = 4,
    SayoDepth = 5,
    AulaWin60He = 6,
    AulaW669 = 7,
    IrokNd75M484 = 8,
    DrunkDeerMatrixB6 = 9,
    MchoseAce68Diagnostic = 10,
    AulaHero84HeDiagnostic = 11,
    AulaHero84He = 12,
    Titan68TurboDiagnostic = 13,
    RogAzoth96HeDiagnostic = 14,
    IrokNa87M484 = 15,
    AulaMini60HePro = 16,
    AttackSharkX65Pro = 17,
    IrokMg75Pro = 18,
    KeychronOnboard = 19,
    ChilkeySlice75 = 20,
    RongYuanSnapshot = 21,
    RongYuanStream = 22,
    TartarusPro = 23,
    Neo65 = 24,
    SteelSeriesApex = 25,
    Mad68DualTrial = 26,
    MchoseMix87 = 27,
    Alumix104Yotei = 28,
    MchoseJet75 = 29,
    LogitechRapid = 30,
    RedSquareAlumix68 = 31,
    MelGeekMade68Air = 32,
    CorsairVanguard = 33,
    CorsairK70Tkl = 34,
    AulaF75 = 35,
    MchoseGt75 = 36,
    KeychronDepth = 37,
    KeychronTravel = 38,
    WootingStream = 39,
    RazerHuntsmanStream = 40,
    NuPhyStream = 41,
    MadlionsTravel = 42,
    EpomakerHe80 = 43,
    OpenAir75 = 44,
    EpomakerMagcore87 = 45,
    FirePhoenixBkX68 = 46,
    Simulator = 250,
};

// Central startup-time ownership registry for native analogue protocols.
// A concrete HID interface path enters the registry only after the corresponding
// backend has completed its protocol-specific capability proof. The Rust build
// keeps exact normalized paths process-local.
void NativeAnalogRouting_Reset();
bool NativeAnalogRouting_Claim(
    std::uint16_t vendorId,
    std::uint16_t productId,
    const wchar_t* interfacePath,
    NativeAnalogProtocol protocol);
bool NativeAnalogRouting_IsClaimed(const wchar_t* interfacePath);
// The caller must have closed and quiesced the previous stream before moving it.
bool NativeAnalogRouting_ReplaceClaim(std::uint16_t vendorId, std::uint16_t productId,
    const wchar_t* oldPath, const wchar_t* newPath, NativeAnalogProtocol protocol);
bool NativeAnalogRouting_ReleaseClaim(const wchar_t* interfacePath, NativeAnalogProtocol protocol);
bool NativeAnalogRouting_IsClaimedBy(
    const wchar_t* interfacePath,
    NativeAnalogProtocol protocol);
bool NativeAnalogRouting_ProtocolHasClaims(NativeAnalogProtocol protocol);
#if !defined(HALLJOY_RUST_MAPPING)
// Historical launcher used the same exclusions as the supervisor.
bool NativeAnalogRouting_CreateUapChild(std::string& exclusions,
    const std::function<bool()>& createChild);
#endif
