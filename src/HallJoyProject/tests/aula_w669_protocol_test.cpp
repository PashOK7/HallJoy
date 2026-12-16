#include "../HallJoy/aula_w669_protocol.h"

#include <algorithm>
#include <cassert>
#include <cstdint>
#include <cstring>
#include <string>

int main()
{
    using namespace aula_w669;
    for(auto profile:{FactoryLayoutProfile::K617Us,FactoryLayoutProfile::K617Br,FactoryLayoutProfile::K686Us,
                      FactoryLayoutProfile::K686Br,FactoryLayoutProfile::K686Uk}) {
        const auto map=FactoryMap(profile);std::array<std::uint8_t,kColumns> mask{};
        unsigned count=0;for(unsigned pos=0;pos<map.size();++pos)if(map[pos]){++count;mask[pos%kColumns]|=1u<<(pos/kColumns);}
        const unsigned expected=profile==FactoryLayoutProfile::K617Us?61u:profile==FactoryLayoutProfile::K617Br?63u:
            profile==FactoryLayoutProfile::K686Us?98u:99u;
        assert(count==expected);
        assert(map[46]==26 && map[68]==4 && map[69]==22 && map[70]==7 && map[120]==0xfa);
        if(profile>=FactoryLayoutProfile::K686Us) // full-size block: numpad and arrows
            assert(map[37]==0x53 && map[126]==0x62 && map[106]==0x58 && map[102]==0x52 && map[18]==0);
        const auto subscription=BuildSubscriptionRequest(mask);
        for(unsigned pos=0;pos<map.size();++pos)assert(bool(subscription[7+pos%kColumns]&(1u<<(pos/kColumns)))==bool(map[pos]));
        for(unsigned pos=0;pos<map.size();++pos)if(map[pos]) {
            Report r{};r[0]=1;r[1]=0x21;r[5]=5;r[6]=1;r[7]=pos/kColumns;r[8]=pos%kColumns;r[9]=pos;
            LiveEvent event{};assert(DecodeLiveEvent(r.data(),r.size(),&event));
            assert(map[event.row*kColumns+event.column]==map[pos] && event.travel==pos);
            r[9]=0;assert(DecodeLiveEvent(r.data(),r.size(),&event) && event.travel==0);
        }
    }
    assert(FactoryProfileForProduct("7153USHEXYXCPARGB")==FactoryLayoutProfile::K617Us);
    assert(FactoryProfileForProduct("7153BRHEXYXCPARGB")==FactoryLayoutProfile::K617Br);
    assert(FactoryProfileForProduct("7153UNKNOWN")==FactoryLayoutProfile::Unknown);
    assert(FactoryProfileForProduct("7431USHEXYXK686JCARGB")==FactoryLayoutProfile::K686Us);
    assert(FactoryProfileForProduct("7431BRHEXYXJCARGB")==FactoryLayoutProfile::K686Br);
    assert(FactoryProfileForProduct("7431UKHEXYXBJCARGB")==FactoryLayoutProfile::K686Uk);
    assert(FactoryMap(FactoryLayoutProfile::K686Br)[79]==0x32 && FactoryMap(FactoryLayoutProfile::K686Uk)[79]==0x31);
    assert(FactoryMap(FactoryLayoutProfile::K686Us)[58]==0x31 && FactoryMap(FactoryLayoutProfile::K686Us)[89]==0);
    // Redragon K552-M (TKL): four official firmware products, three matrices; Fn sits at 121.
    for(auto profile:{FactoryLayoutProfile::K552Us,FactoryLayoutProfile::K552Uk,FactoryLayoutProfile::K552Br}) {
        const auto map=FactoryMap(profile);
        const unsigned expected=profile==FactoryLayoutProfile::K552Us?87u:profile==FactoryLayoutProfile::K552Uk?88u:89u;
        assert(MappedKeyCount(map)==expected);
        assert(map[46]==26 && map[68]==4 && map[69]==22 && map[70]==7 && map[121]==0xfa && map[120]==0xe6);
        assert(map[37]==0x49 && map[17]==0x48 && map[104]==0x52 && map[127]==0x4f && map[122]==0x65 && map[83]==0);
    }
    assert(FactoryProfileForProduct("7295USHEXYXJCARGB")==FactoryLayoutProfile::K552Us);
    assert(FactoryProfileForProduct("7295UKHEXYXK552JCARGB")==FactoryLayoutProfile::K552Uk);
    assert(FactoryProfileForProduct("7295UKHEXYXXK552JCARGB")==FactoryLayoutProfile::K552Uk);
    assert(FactoryProfileForProduct("7295BRHEXYXK552JCARGB")==FactoryLayoutProfile::K552Br);
    assert(FactoryProfileForProduct("7295UNKNOWN")==FactoryLayoutProfile::Unknown);
    assert(FactoryMap(FactoryLayoutProfile::K552Us)[58]==0x31 && FactoryMap(FactoryLayoutProfile::K552Us)[79]==0);
    assert(FactoryMap(FactoryLayoutProfile::K552Uk)[58]==0 && FactoryMap(FactoryLayoutProfile::K552Uk)[79]==0x32 &&
           FactoryMap(FactoryLayoutProfile::K552Uk)[89]==0x64 && FactoryMap(FactoryLayoutProfile::K552Uk)[100]==0);
    assert(FactoryMap(FactoryLayoutProfile::K552Br)[100]==0x87 && FactoryMap(FactoryLayoutProfile::K552Br)[102]==0xe5);
    // Release floor = the keyboard's own minimum actuation (21/04 byte), if plausible.
    {
        TravelInfo travel{}; travel.maximum=340; travel.formatCode=10;
        assert(ReleaseFloor(travel)==10 && ApplyReleaseFloor(10,10)==0 && ApplyReleaseFloor(11,10)==11 && ApplyReleaseFloor(0,10)==0);
        travel.formatCode=68; assert(ReleaseFloor(travel)==0); // 20% of the range: not a minimum
        travel.formatCode=0; assert(ReleaseFloor(travel)==0 && ApplyReleaseFloor(1,0)==1);
        travel.maximum=0; travel.formatCode=5; assert(ReleaseFloor(travel)==0);
    }

    const auto mapHash = [](const PositionToHid& values) {
        std::uint64_t hash = 1469598103934665603ull;
        for (const auto value : values)
        {
            hash ^= value;
            hash *= 1099511628211ull;
        }
        return hash;
    };
    const auto deviceRequest = BuildDeviceInfoRequest();
    assert(deviceRequest[0] == 1 && deviceRequest[1] == 0x0d);

    const auto deviceInfoReport = [](const char* product) {
        Report report{};
        const std::string csv = std::string("board,chip,variant,region,") +
            product + ",V3_17_08";
        assert(csv.size() + 6u <= report.size());
        report[0] = 1;
        report[1] = 0x0d;
        report[2] = 0;
        report[4] = 0;
        report[5] = static_cast<std::uint8_t>(5u + csv.size());
        std::memcpy(report.data() + 6u, csv.data(), csv.size());
        return report;
    };
    auto identityReport = deviceInfoReport("SI2828KZHEARGB");
    DeviceInfo deviceInfo{};
    assert(DecodeDeviceInfo(identityReport.data(), identityReport.size(),
        &deviceInfo));
    assert(std::strcmp(deviceInfo.product.data(), "SI2828KZHEARGB") == 0);
    assert(FactoryProfileForProduct(deviceInfo.product.data()) ==
        FactoryLayoutProfile::Si2828Win68);
    assert(FactoryProfileForProduct(" si2825kr-aheargb ") ==
        FactoryLayoutProfile::Si2825Win60);
    assert(FactoryProfileForProduct("SI2851UKKZHEARGB") ==
        FactoryLayoutProfile::Si2851KpTe153Uk);
    assert(FactoryProfileForProduct("7272BRHEXYXK673JCARGB") ==
        FactoryLayoutProfile::K673Br);
    assert(FactoryProfileForProduct(" 7272ukhexyxbjcargb ") ==
        FactoryLayoutProfile::K673Uk);
    assert(FactoryProfileForProduct("7272USHEXYXK673JCARGB") ==
        FactoryLayoutProfile::K673Us);
    assert(FactoryProfileForProduct("K673RGB-M") ==
        FactoryLayoutProfile::Unknown);
    assert(FactoryProfileForProduct("UNKNOWN-W669") ==
        FactoryLayoutProfile::Unknown);
    identityReport[2] = 1;
    assert(!DecodeDeviceInfo(identityReport.data(), identityReport.size(),
        &deviceInfo));

    const auto infoRequest = BuildTravelInfoRequest();
    assert(infoRequest[0] == 1 && infoRequest[1] == 0x21 && infoRequest[6] == 4);

    Report info{};
    info[0] = 1; info[1] = 0x21; info[5] = 6; info[6] = 4;
    info[7] = 0x54; info[8] = 1; info[9] = 1; info[10] = 1; info[11] = 8;
    TravelInfo decoded{};
    assert(DecodeTravelInfo(info.data(), info.size(), &decoded));
    assert(decoded.maximum == 340 && decoded.unitCode == 1 && decoded.formatCode == 8);
    assert(ToMilli(170, 340) == 500);
    assert(infoRequest[5] == 0);
    assert(BuildTravelInfoRequest(true)[5] == 0x18);
    assert(BuildUnsubscribeRequest(true)[5] == 0x18);
    info[5] = 5;
    assert(!DecodeTravelInfo(info.data(), info.size(), &decoded));
    assert(!DecodeTravelInfo(info.data(), 11, &decoded, true));
    assert(DecodeTravelInfo(info.data(), info.size(), &decoded, true));
    assert(decoded.maximum == 340);

    Report live{};
    live[0] = 1; live[1] = 0x21; live[5] = 5; live[6] = 1;
    live[7] = 5; live[8] = 21; live[9] = 0x34; live[10] = 0x01;
    LiveEvent event{};
    assert(DecodeLiveEvent(live.data(), live.size(), &event));
    assert(event.row == 5 && event.column == 21 && event.travel == 0x134);
    live[6] = 5;
    assert(!DecodeLiveEvent(live.data(), live.size(), &event));

    PositionToHid map = Win60FactoryMap();
    assert(MappedKeyCount(map) == 61);
    assert(map[22] == 0x29 && map[45] == 0x14 && map[68] == 0x04);
    assert(map[116] == 0x2c && map[122] == 0xfa);

    const auto win68 = Win68FactoryMap();
    assert(MappedKeyCount(win68) == 68);
    assert(win68[38] == 0x49 && win68[60] == 0x4c);
    assert(win68[103] == 0x52 && win68[124] == 0x50 &&
        win68[125] == 0x51 && win68[126] == 0x4f);
    assert(win68[121] == 0xfa && win68[122] == 0xe4);

    const auto kpTe153 = KpTe153UkFactoryMap();
    assert(MappedKeyCount(kpTe153) == 69);
    assert(kpTe153[38] == 0x4a && kpTe153[58] == 0x28);
    assert(kpTe153[79] == 0x32 && kpTe153[89] == 0x64 &&
        kpTe153[99] == 0x87);

    const auto k673Br = K673BrFactoryMap();
    assert(MappedKeyCount(k673Br) == 81);
    assert(mapHash(k673Br) == 0xc110ac8ca8c64448ull);
    assert(k673Br[0] == 0x29 && k673Br[2] == 0x3a &&
        k673Br[14] == 0x45 && k673Br[37] == 0x49);
    assert(k673Br[59] == 0x4c && k673Br[79] == 0x32 &&
        k673Br[80] == 0x28 && k673Br[100] == 0x87);
    assert(k673Br[102] == 0x52 && k673Br[103] == 0x4e &&
        k673Br[123] == 0x50 && k673Br[124] == 0x51 &&
        k673Br[125] == 0x4f);

    const auto k673Uk = K673UkFactoryMap();
    assert(MappedKeyCount(k673Uk) == 81);
    assert(mapHash(k673Uk) == 0x65301581d7ca3081ull);
    assert(k673Uk[79] == 0x31 && k673Uk[100] == 0x00 &&
        k673Uk[101] == 0xe5);

    const auto k673Us = K673UsFactoryMap();
    assert(MappedKeyCount(k673Us) == 80);
    assert(mapHash(k673Us) == 0x2943aa8b95f576bbull);
    assert(k673Us[58] == 0x31 && k673Us[79] == 0x00 &&
        k673Us[89] == 0x00 && k673Us[101] == 0xe5);
    assert(FactoryMap(FactoryLayoutProfile::K673Br) == k673Br);
    assert(FactoryMap(FactoryLayoutProfile::K673Uk) == k673Uk);
    assert(FactoryMap(FactoryLayoutProfile::K673Us) == k673Us);
    assert(FactoryMap(FactoryLayoutProfile::Unknown) == PositionToHid{});
    std::array<bool, 10> fragments{};
    Report mapPacket{};
    mapPacket[0] = 1; mapPacket[1] = 0x18; mapPacket[2] = 0x80;
    mapPacket[4] = 9; mapPacket[5] = 24;
    mapPacket[6] = 1; mapPacket[7] = 4;
    assert(DecodeKeyMapFragment(mapPacket.data(), mapPacket.size(), &map, &fragments));
    assert(map[126] == 4 && fragments[9]);

    // The physical log from an unmodified WIN60 contains all-zero default
    // records and one explicit 01 FA record for Fn.  Zeros must preserve the
    // factory map instead of erasing all 60 ordinary keys.
    map = Win60FactoryMap(); fragments.fill(false);
    for (std::uint8_t fragment = 0; fragment < 10; ++fragment)
    {
        Report physicalPacket{};
        physicalPacket[0] = 1; physicalPacket[1] = 0x18;
        physicalPacket[2] = 0x80; physicalPacket[4] = fragment;
        physicalPacket[5] = fragment < 9 ? 56 : 24;
        if (fragment == 8)
        {
            physicalPacket[46] = 1;
            physicalPacket[47] = 0xfa;
        }
        assert(DecodeKeyMapFragment(physicalPacket.data(), physicalPacket.size(),
            &map, &fragments));
    }
    assert(std::all_of(fragments.begin(), fragments.end(), [](bool v) { return v; }));
    assert(MappedKeyCount(map) == 61);
    assert(map[22] == 0x29 && map[122] == 0xfa);

    std::array<std::uint8_t, kColumns> mask{};
    mask[3] = 0x15;
    const auto subscribe = BuildSubscriptionRequest(mask);
    assert(subscribe[5] == 0x18 && subscribe[6] == 2 && subscribe[10] == 0x15);
    Report poll{}; poll[0] = 1; poll[1] = 0x21; poll[5] = 2; poll[6] = 9; poll[7] = 8;
    std::uint8_t pollCode = 0; std::uint16_t pollHz = 0;
    assert(DecodePollRate(poll.data(), poll.size(), &pollCode, &pollHz));
    assert(pollCode == 8 && pollHz == 8000);
    poll[7] = 0; pollCode = 0xff; pollHz = 0xffff;
    assert(DecodePollRate(poll.data(), poll.size(), &pollCode, &pollHz));
    assert(pollCode == 0 && pollHz == 0);

    // Every decoder must reject truncated/arbitrary reports without touching
    // memory outside the supplied span. Sanitizer builds execute this loop.
    std::uint32_t state = 0x66931708u;
    for (std::size_t length = 0; length <= 64; ++length)
    {
        Report fuzz{};
        for (auto& byte : fuzz)
        {
            state = state * 1664525u + 1013904223u;
            byte = static_cast<std::uint8_t>(state >> 24);
        }
        TravelInfo fuzzInfo{}; LiveEvent fuzzLive{};
        DeviceInfo fuzzDevice{};
        PositionToHid fuzzMap{}; std::array<bool, 10> fuzzFragments{};
        std::array<std::uint16_t, kColumns> fuzzRow{};
        std::uint8_t fuzzCode = 0; std::uint16_t fuzzHz = 0;
        (void)DecodeDeviceInfo(fuzz.data(), length, &fuzzDevice);
        (void)DecodeTravelInfo(fuzz.data(), length, &fuzzInfo);
        (void)DecodeLiveEvent(fuzz.data(), length, &fuzzLive);
        (void)DecodeKeyMapFragment(fuzz.data(), length, &fuzzMap, &fuzzFragments);
        (void)DecodeSnapshotPacket(fuzz.data(), length, &fuzzRow);
        (void)DecodePollRate(fuzz.data(), length, &fuzzCode, &fuzzHz);
    }
    return 0;
}
