#pragma once

#include <cstdint>
#include <string_view>
#include "keyboard_communication_health.h"
#include "jingtai_v1_profiles.h"
namespace halljoy::keyboard_support
{
using NoticeMask = std::uint64_t;
enum FrozenModel : NoticeMask { NA87 = 1, NA87Pro = 2, ND75 = 4, Hero84 = 8, Azoth96 = 16, X68 = 32, FamilyCandidate = 64, Mg75Pro = 128, AttackShark = 256, GravaStar = 512, Ipi = 1024, Redragon = 2048, NuPhy = 4096, AulaRm = 8192, Slice75 = 16384, RongYuan = 32768, RongYuanStream = 65536, TartarusPro = 131072, Neo65 = 262144, SparkLinkV2 = 524288, SteelSeriesApex = 1048576, Mad68DualLimited = 2097152, Mix87Limited = 4194304, Alumix104Research = 8388608, AtkHex80Family = 16777216, MchoseFamily = 33554432, RoyalKludgeHe = 67108864, LogitechRapid = 134217728, RedSquareAlumix68 = 268435456, GenericProtocol = 536870912, MelGeekMade68Air = 1073741824, KeyboardBusy = 2147483648u, CorsairVanguard = 1ull << 32, CorsairVanguardPending = 1ull << 33, CorsairK70TklPending = 1ull << 35, WomierDepthPending = 1ull << 36, FuryCubeM30 = 1ull << 37, MadlionsNano68Pro = 1ull << 38, MchoseDepthPending = 1ull << 39, UrxDepthPending = 1ull << 40, NuPhyVirtualGamepad = 1ull << 41 };
inline constexpr NoticeMask AulaWin68Standard = 1ull << 42;
inline constexpr NoticeMask EpomakerHe80 = 1ull << 43;
inline constexpr NoticeMask KeychronStock = 1ull << 44;
inline constexpr NoticeMask FirePhoenixBkX68 = 1ull << 46;
inline constexpr NoticeMask CritHit = 1ull << 34;
inline constexpr NoticeMask DarkProjectGamma = 1ull << 47;
inline constexpr NoticeMask EpomakerMagcore87 = 1ull << 45;
inline constexpr NoticeMask LimitedModels = Mad68DualLimited | Mix87Limited | CorsairVanguard;
// Protocol 28 is the exact 0C45:80AC research backend. Present means the
// physical device was found; connected would falsely imply usable analog.
// Protocol 31 is the Alumix 68 analog backend: present without connected means
// the device is on the bus but its firmware version was not recognized, so the
// RAM depth path is withheld (the yellow notice then asks for the log).
inline NoticeMask ResearchNotice(unsigned protocol, unsigned vid, unsigned pid,
                               bool present, bool connected, bool accessBusy=false, std::wstring_view={}) noexcept {
    if (protocol == 33 && vid == 0x1b1c && pid == 0x2b0e && present && !connected && !accessBusy)
        return CorsairVanguardPending;
    if (protocol == 34 && vid == 0x1b1c && pid == 0x2b14 && present && !connected && !accessBusy)
        return CorsairK70TklPending;
    if (protocol == 28 && vid == 0x0c45 && pid == 0x80ac && present && !connected)
        return static_cast<unsigned>(Alumix104Research);
    if (protocol == 31 && vid == 0x0c45 && pid == 0x80a2 && present && !connected)
        return static_cast<unsigned>(RedSquareAlumix68);
    return 0u;
}
inline constexpr NoticeMask ImplementedModels = CritHit | KeychronStock | NA87 | Hero84 | FirePhoenixBkX68 | EpomakerHe80 | EpomakerMagcore87 | DarkProjectGamma | Mg75Pro | AttackShark | GravaStar | Ipi | Redragon | AulaRm | AulaWin68Standard | Slice75 | RongYuan | RongYuanStream | TartarusPro | Neo65 | SparkLinkV2 | SteelSeriesApex | AtkHex80Family | MchoseFamily | RoyalKludgeHe | LogitechRapid | RedSquareAlumix68 | GenericProtocol | MelGeekMade68Air | CorsairVanguard | WomierDepthPending | FuryCubeM30 | MadlionsNano68Pro | MchoseDepthPending | UrxDepthPending;
inline constexpr bool IsAttackSharkR98He(unsigned vid, unsigned pid, unsigned board) noexcept {
    return vid == 0x3151 && pid == 0x5029 && board == 3743;
}

inline constexpr NoticeMask NativeBoardNoticeMask(unsigned protocol,unsigned vid,unsigned pid,unsigned board) noexcept {
    // The R98 HE and R98 Pro share both the USB identity and the layout token.
    if (protocol == 17 && IsAttackSharkR98He(vid, pid, board))
        return ~NoticeMask{AttackShark};
    // 4226 shares its ANSI token with 3590. Require the verified board on USB and RF.
    if (protocol == 22 && vid == 0x3151 && (pid == 0x5030 || pid == 0x5038) && board == 4226)
        return ~NoticeMask{RongYuanStream};
    // Akko boards 3779 and 3951 share the USB ID and ANSI preset token.
    return protocol==22 && vid==0x38ee && pid==1 && board==3951
        ? ~NoticeMask{RongYuanStream} : ~NoticeMask{0};
}

// A native backend found its keyboard but could not open the interface it needs
// because another program holds it (Win32 sharing/lock violation), e.g. a
// vendor web driver tab. Not "no supported keyboard": its own notice.
inline NoticeMask BusyNotice(bool present, bool connected, bool accessBusy) noexcept {
    return present && !connected && accessBusy ? static_cast<unsigned>(KeyboardBusy) : 0u;
}
// A keyboard outside the catalog connected through a protocol-family match
// (BY/IPI UUID platform, Logitech HID++ 0x1B08): yellow, model unverified.
inline NoticeMask GenericNotice(bool connected, bool genericProtocol) noexcept {
    return connected && genericProtocol ? static_cast<unsigned>(GenericProtocol) : 0u;
}
// Metadata-only classification. Shared USB IDs never prove the model alone.
inline NoticeMask ClassifyFrozen(unsigned vid, unsigned pid, std::wstring_view name) noexcept {
    if (vid == 0x28e9 && pid == 0x3265) return Mad68DualLimited;
    // Mix87 III and Jet 75 II are supported; admission remains enforced by their backends.
    if (vid == 0x3837 && pid == 0x300d) return 0;
    // WLMOUSE Ying75 (36A7:F887) is Supported; admission remains enforced by its backend.
    // Cloud98 falls through to FamilyCandidate on shared EE88. After
    // connection, only the verified layout token clears the native notice.
    if (halljoy::jingtai_v1::Find(vid,pid,name)) return Mg75Pro;
    if (vid == 0x19f5 && (pid == 0x6130 || pid == 0x6132 || pid == 0x6112 || pid == 0xa011)) return NuPhy;
    if (vid == 0x0416 && pid == 0x7372) {
        if (name == L"GK8260HERGB" || name == L"NA87 MAG") return 0;
        if (name == L"ND75" || name == L"IROK ND75") return ND75;
    }
    if (((vid == 0x1c4f && pid == 0xee88) || (vid == 0x1ca2 && pid == 0x0401)) &&
        (name == L"NA87 PRO" || name == L"IROK NA87 PRO")) return NA87Pro;
    if (vid == 0x1ca5 && pid == 0x0807 && name == L"IROK MG75 PRO") return Mg75Pro;
    if (vid == 0x0b05 && pid == 0x1c10) return Azoth96;
    if (vid == 0x3151 && (pid == 0x5029 || pid == 0x502d || pid == 0x502f || pid == 0x5030))
        return FamilyCandidate;
    if ((vid==0x0416 && pid==0x7372) || (vid==0x1c4f && pid==0xee88) ||
        (vid==0x1ca2 && pid==0x0401) || (vid==0x372e && pid==0x103e)) return FamilyCandidate;
    return 0;
}
struct StatusSnapshot final
{
    bool searchCompleted = false;
    bool analogSourceConnected = false;
    NoticeMask frozenModels = 0;
    bool communicationWarning = false;
    // 1-based index into kUnsupportedKeyboards (red Sheet rows), 0 when none is
    // connected. Set only while no analog source is connected.
    unsigned unsupportedModel = 0;
};

// Known low-quality firmware is a permanent limitation, not an automatic log incident.
inline bool ShouldAutoSaveSupportLog(const StatusSnapshot& s) noexcept {
    if (!s.searchCompleted || s.communicationWarning) return false;
    // A busy keyboard is fixed by closing the other program; not a log incident.
    const auto advisoryOnly = LimitedModels | Alumix104Research | KeyboardBusy | WomierDepthPending |
        MchoseDepthPending | UrxDepthPending | NuPhyVirtualGamepad | KeychronStock;
    const auto other = s.frozenModels & ~advisoryOnly;
    if ((s.frozenModels & advisoryOnly) && !other) return false;
    // A keyboard HallJoy will not support is a known answer, not a log incident.
    if (s.unsupportedModel && !s.frozenModels) return false;
    return !s.analogSourceConnected || s.frozenModels != 0;
}

// A negative result is meaningful only after the engine owns an active
// generation. Until then the UI must remain silent while discovery starts.
void SetSearchObservation(bool searchCompleted, bool connected, NoticeMask frozenModels = 0, bool communicationWarning = false,
                          unsigned unsupportedModel = 0) noexcept;
[[nodiscard]] StatusSnapshot GetStatusSnapshot() noexcept;
}
