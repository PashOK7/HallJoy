#include "akko_tac75_notice_check.h"

// Reconstructed report-09 exchanges. The tester log contains no raw HID frames.
namespace {
enum class Tac75Case {
    Id4D, Id4E, Id59, NoMap, Unbound, Duplicate, Sparse, PartialCalibration,
    ForeignUuid, InvalidUuid, NoLive, InvalidLive, NoCalibration
};

void Tac75WriteBE(std::uint8_t* dst, unsigned value) noexcept
{
    dst[0] = static_cast<std::uint8_t>(value >> 8);
    dst[1] = static_cast<std::uint8_t>(value);
}

ipi::Frame Tac75LiveReply(const addressed::PollPlan& plan,
                         const std::array<std::uint16_t, 4>& depths)
{
    ipi::Frame reply{};
    reply[0]=9; reply[1]=0x94; reply[2]=2; reply[4]=1;
    reply[6]=static_cast<std::uint8_t>(plan.count*6);
    for (size_t i=0; i<plan.count; ++i)
    {
        reply[8+i*6]=plan.keyIds[i];
        Tac75WriteBE(reply.data()+9+i*6,depths[i]);
    }
    ipi::Finish(reply);
    return reply;
}

bool Tac75Replay(Tac75Case scenario)
{
    const bool positive = scenario <= Tac75Case::PartialCalibration;
    const auto uuid = scenario == Tac75Case::ForeignUuid ? 0x110000000068ull :
                      scenario == Tac75Case::Id4E ? 0x11000000004Eull :
                      scenario == Tac75Case::Id59 ? 0x110000000059ull : 0x11000000004Dull;
    unsigned calls=0, liveReads=0, mapReads=0;
    bool unexpected=false;
    DeviceProfile profile{};
    const bool ready = ReadTac75Profile([&](const ipi::Frame& request, auto&& accept) {
        ++calls;
        ipi::Frame reply{};
        reply[0]=9; reply[1]=request[1]; reply[2]=request[2]; reply[4]=1;
        if (request[1] == 0x82)
        {
            if (request != ipi::UuidRequest()) { unexpected=true; return false; }
            reply[6]=6;
            for (unsigned i=0; i<6; ++i) reply[7+i]=static_cast<std::uint8_t>(uuid>>(40-8*i));
            ipi::Finish(reply);
            if (scenario == Tac75Case::InvalidUuid) reply[63]^=1;
            return accept(reply);
        }
        const bool live = request[1]==0x94 && request[2]==2;
        const bool map = request[1]==0x83 && request[2]==0;
        const bool cal = request[1]==0x94 && request[2]==5;
        const size_t count=request[6]/2;
        if ((!live && !map && !cal) || !count || count>ipi::kBatchKeys)
        {
            unexpected=true;
            return false;
        }
        if (live) ++liveReads;
        if (map) ++mapReads;
        if ((live && scenario == Tac75Case::NoLive) || (map && scenario == Tac75Case::NoMap)) return false;
        reply[6]=static_cast<std::uint8_t>(count*6);
        std::array<std::uint8_t,ipi::kBatchKeys> ids{};
        for (size_t i=0; i<count; ++i)
        {
            const auto id=request[8+i*2];
            if (std::find(kTac75Ids.begin(),kTac75Ids.end(),id)==kTac75Ids.end()) unexpected=true;
            ids[i]=id;
            auto* record=reply.data()+7+i*6;
            record[1]=id;
            if (cal && scenario!=Tac75Case::NoCalibration &&
                (scenario!=Tac75Case::PartialCalibration || id!=103))
            {
                Tac75WriteBE(record+2,12000);
                Tac75WriteBE(record+4,4000);
            }
            if (live) Tac75WriteBE(record+2,12000);
            if (map && scenario!=Tac75Case::Unbound)
            {
                if (scenario==Tac75Case::Duplicate) record[5]=0x04;
                else if (scenario!=Tac75Case::Sparse || id==73) record[5]=0x35;
            }
        }
        ipi::Frame expected{};
        if (!ipi::Request(request[1],request[2],ids.data(),count,expected) || expected!=request)
            unexpected=true;
        if (cal && scenario==Tac75Case::PartialCalibration && ids[count-1]==103)
        {
            reply[6]-=6;
            std::fill_n(reply.begin()+7+reply[6],6,std::uint8_t{0});
        }
        ipi::Finish(reply);
        if (live && scenario==Tac75Case::InvalidLive) reply[63]^=1;
        return accept(reply);
    }, profile);
    if (unexpected || ready!=positive) return false;
    if (!ready)
    {
        if (scenario==Tac75Case::ForeignUuid || scenario==Tac75Case::InvalidUuid) return calls==1;
        return liveReads==1 && mapReads==0;
    }

    if (profile.keys.size()!=(scenario==Tac75Case::PartialCalibration?82u:83u) ||
        profile.fullLayout.size()!=83 || !profile.ipiModel || profile.ipiModel->uuid!=uuid ||
        liveReads!=1 || !mapReads)
        return false;
    if (scenario==Tac75Case::Unbound && profile.keys.front().hidUsage) return false;
    if (scenario==Tac75Case::Duplicate && profile.keys.back().hidUsage!=4) return false;
    if (scenario==Tac75Case::Sparse &&
        (profile.keys.front().hidUsage || profile.keys[72].hidUsage!=0x35)) return false;
    if (scenario==Tac75Case::NoMap && profile.keys.front().hidUsage!=41) return false;

    ResetPublished(&profile);
    const auto token=g_verifiedLayoutToken.load();
    const auto preset=halljoy::layout_identity::Match(token);
    if (!preset || wcscmp(preset,L"Akko TAC75 HE ANSI") || g_connected.load()) return false;
    if (!halljoy::tester::Tac75NoticeMatches(token)) return false;
    const auto publishedLayout=halljoy::native_layout::Read(token);
    if (!publishedLayout.complete || publishedLayout.count!=83) return false;
    addressed::PollPlan plan{};
    plan.keyIds[0]=73; plan.keyIds[1]=98; plan.count=2;
    const auto request=MakePollPacket(plan);
    if (request[8]!=73 || request[10]!=98 || request[1]!=0x94 || request[2]!=2) return false;
    addressed::PollScheduler scheduler(profile.keys.data(),profile.keys.size());
    g_scheduler=&scheduler;
    auto sample=[&](std::uint16_t first,std::uint16_t second)
    {
        g_pendingSendUs=10;
        g_pendingPlan=plan;
        const auto reply=Tac75LiveReply(plan,{first,second});
        PublishResponse(reply.data(),reply.size(),20);
    };
    sample(12000,12000);
    if (!g_connected.load()) return false;
    sample(8000,4000);
    if (g_factoryPublication.PhysicalMilli(73)!=500 || g_factoryPublication.PhysicalMilli(98)!=1000 ||
        g_tac75Evidence.peak!=2) return false;
    if (scenario==Tac75Case::Duplicate &&
        (g_publication.PhysicalMilli(73)!=500 || g_publication.PhysicalMilli(98)!=1000)) return false;
    if (scenario==Tac75Case::Unbound &&
        (g_publication.PhysicalMilli(73) || g_publication.PhysicalMilli(98))) return false;
    sample(12000,4000);
    if (g_factoryPublication.PhysicalMilli(73) || g_factoryPublication.PhysicalMilli(98)!=1000) return false;
    sample(12000,12000);
    if (g_factoryPublication.PhysicalMilli(98) || g_tac75Evidence.releases!=2) return false;
    g_scheduler=nullptr;
    ResetPublished();
    return !g_connected.load() && !g_verifiedLayoutToken.load() &&
           !halljoy::native_layout::Read(token).complete;
}
} // namespace

int AddressedAnalog_TestTac75()
{
    HidPath path{};
    path.attrs.VendorID=0x38EE; path.attrs.ProductID=0x0016;
    path.usagePage=0xFF60; path.usage=0x0061;
    path.caps.InputReportByteLength=64; path.caps.OutputReportByteLength=64;
    if (!IsTac75Usb(path) || !IsFingerprintCandidate(path)) return 1;
    path.caps.InputReportByteLength=8;
    if (IsFingerprintCandidate(path)) return 2;
    for (int i=0; i<=static_cast<int>(Tac75Case::NoCalibration); ++i)
        if (!Tac75Replay(static_cast<Tac75Case>(i))) return 10+i;
    constexpr char line[]="TAC75_SELF_TEST=PASS scenarios=8 negatives=6 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1 physical_positions=83\n";
    DWORD count=0;
    return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&count,nullptr) && count==sizeof(line)-1 ? 0 : 30;
}
