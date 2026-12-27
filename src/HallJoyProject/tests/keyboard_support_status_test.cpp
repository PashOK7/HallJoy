#include "keyboard_support_status.h"
#include "nuphy_gamepad_mode.h"
#include "akko_tac75_notice_check.h"
#include "generated/layout_pipeline/identities.h"
#include "support_notice_catalog.h"
#include "unsupported_keyboard_catalog.h"

#include <cwchar>

#include <cassert>

int main()
{
    using namespace halljoy::keyboard_support;
    using namespace halljoy::nuphy_gamepad;
    static_assert(Index(0x19f5,0x6113)==0 && Index(0x19f5,0x6135)==1);
    static_assert(Index(0x19f5,0xfe71)==2 && Index(0x19f5,0x6139)==3);
    static_assert(Index(0x19f5,0x6112)==Models.size() && Index(0x045e,0x028e)==Models.size());
    assert(Models[0].busName==L"NUPHY HALO65 HE" && Models[0].busName!=L"NUPHY HALO65 HE PRO");
    assert(GamepadInterface(Models[0],L"VID_19F5&PID_6113&REV_0119&MI_00"));
    assert(!GamepadInterface(Models[0],L"VID_19F5&PID_6113&MI_02"));
    assert(!GamepadInterface(Models[0],L"VID_19F5&PID_6113&MI_000"));
    assert(!GamepadInterface(Models[0],L"VID_045E&PID_028E&MI_00"));
    assert(HidUsage(L"HID_DEVICE_UP:0001_U:0005"));
    assert(!HidUsage(L"HID_DEVICE_UP:0001_U:0004"));
    assert(XinputCompatibleId(Models[3],L"USB\\CLASS_FF&SUBCLASS_5D&PROT_01"));
    assert(!XinputCompatibleId(Models[3],L"USB\\CLASS_FF&SUBCLASS_5D&PROT_02"));
    assert(!XinputCompatibleId(Models[0],L"USB\\CLASS_FF&SUBCLASS_5D&PROT_01"));
    assert(KeyboardInterface(Models[1],L"HID#VID_19F5&PID_6135&MI_03&COL01"));
    assert(!KeyboardInterface(Models[1],L"HID#VID_19F5&PID_6135&MI_00#"));
    assert(!MissingTravel(true,false,false)); // Unknown depth while idle.
    assert(!MissingTravel(true,true,true));
    assert(MissingTravel(true,false,true));
    assert(MissingTravel(false,false,false));
    SetSearchObservation(true,false,NuPhyVirtualGamepad);
    assert(GetStatusSnapshot().frozenModels==NuPhyVirtualGamepad);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(false,false);

    // Owner-confirmed HE108 RF: no trial banner in either connection state.
    for(bool connected:{false,true})
        assert(!ResearchNotice(22,0x3151,0x5038,true,connected,false,L"EPOMAKER HE108"));
    assert(!ResearchNotice(22,0x3151,0x5030,true,true,false,L"EPOMAKER HE108"));
    // No warning for startup, unsupported devices, idle input or one unplug.
    CommunicationHealth health;
    assert(!health.Observe(100,true,false));
    assert(!health.Observe(10000,true,false));
    assert(!health.Observe(11000,true,true));
    assert(!health.Observe(12000,false,false));
    assert(!health.Observe(14000,false,false));
    assert(!health.Observe(15000,true,true));
    assert(health.Observe(16000,false,false)); // repeated drop in 30 seconds
    assert(health.Observe(17000,true,true));
    assert(health.Observe(31999,true,true));
    assert(!health.Observe(32000,true,true)); // 15 seconds healthy
    health={};health.Observe(100,true,true);
    assert(!health.Observe(200,true,false));
    assert(!health.Observe(1699,true,false));
    assert(health.Observe(1700,true,false)); // still present, stream lost
    health={};assert(health.Observe(100,true,true,true));
    assert(health.Observe(200,true,true));
    assert(!health.Observe(15200,true,true));
    assert(!health.Observe(16000,true,true)); // zero activity isn't a fault
    const auto sequence=CommunicationAnomalySequence(17);
    ReportCommunicationAnomaly(17);
    assert(CommunicationAnomalySequence(17)==sequence+1);
    ReportCommunicationAnomaly(256);assert(CommunicationAnomalySequence(256)==0);
    const auto initial=CommunicationAnomalySequence(22);
    assert(!ReportCommunicationAccessFailure(22,5));
    assert(!ReportCommunicationAccessFailure(22,1167));
    assert(CommunicationAnomalySequence(22)==initial);
    assert(ReportCommunicationAccessFailure(22,32));
    assert(CommunicationAnomalySequence(22)==initial+1);
    health={};assert(health.Observe(100,true,false,true)); // busy before first sample
    assert(health.Observe(20000,true,false));
    assert(health.Observe(20001,true,true));
    assert(!health.Observe(35001,true,true));
    health={};assert(health.Observe(100,true,false,true));
    assert(health.Observe(101,false,false));
    assert(!health.Observe(30102,false,false)); // no forever-latched startup fault
    // Every model flag survives the snapshot: bits 29 and 30 (GenericProtocol, MelGeekMade68Air) were once dropped,
    // which hid their yellow banner and its Open log button.
    for (unsigned bit = 0; bit < 32; ++bit) {
        const unsigned flag = 1u << bit;
        SetSearchObservation(true, true, flag, false);
        assert(GetStatusSnapshot().frozenModels == flag && GetStatusSnapshot().searchCompleted &&
               GetStatusSnapshot().analogSourceConnected && !GetStatusSnapshot().communicationWarning);
    }
    SetSearchObservation(true, false, GenericProtocol | MelGeekMade68Air | RedSquareAlumix68, true);
    assert(GetStatusSnapshot().frozenModels == (GenericProtocol | MelGeekMade68Air | RedSquareAlumix68) &&
           GetStatusSnapshot().communicationWarning && !GetStatusSnapshot().analogSourceConnected);
    // A found keyboard held by another program (vendor web driver tab) is its own
    // notice, never "no supported keyboard", and not an auto-saved log incident.
    assert(BusyNotice(true,false,true)==KeyboardBusy);
    assert(BusyNotice(true,true,true)==0 && BusyNotice(false,false,true)==0 && BusyNotice(true,false,false)==0);
    assert((ImplementedModels & KeyboardBusy)==0 && (LimitedModels & KeyboardBusy)==0);
    SetSearchObservation(true,false,KeyboardBusy,false);
    assert(GetStatusSnapshot().frozenModels==KeyboardBusy && !GetStatusSnapshot().analogSourceConnected);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,KeyboardBusy|AulaRm,false);
    assert(ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,true,AttackShark,true);
    assert(GetStatusSnapshot().communicationWarning && GetStatusSnapshot().frozenModels==AttackShark);
    SetSearchObservation(false,true,AttackShark,true);
    assert(!GetStatusSnapshot().communicationWarning);

    SetSearchObservation(false, false);
    assert(!GetStatusSnapshot().searchCompleted);
    assert(!GetStatusSnapshot().analogSourceConnected);

    // A source observation before startup completion is deliberately not a
    // user-facing connection state.
    SetSearchObservation(false, true);
    assert(!GetStatusSnapshot().searchCompleted);
    assert(!GetStatusSnapshot().analogSourceConnected);

    SetSearchObservation(true, true);
    assert(GetStatusSnapshot().searchCompleted);
    assert(GetStatusSnapshot().analogSourceConnected);

    SetSearchObservation(true, false);
    assert(GetStatusSnapshot().searchCompleted);
    assert(!GetStatusSnapshot().analogSourceConnected);

    SetSearchObservation(false, false);
    assert(!GetStatusSnapshot().searchCompleted);
    SetSearchObservation(true, true, NA87);
    assert(GetStatusSnapshot().frozenModels==NA87);
    assert(GetStatusSnapshot().analogSourceConnected);
    SetSearchObservation(true, false, NA87Pro | ND75);
    assert(GetStatusSnapshot().frozenModels==(NA87Pro | ND75));
    SetSearchObservation(false, true, NA87);
    assert(GetStatusSnapshot().frozenModels==0);
    assert(ClassifyFrozen(0x0416,0x7372,L"GK8260HERGB")==0);
    assert(ClassifyFrozen(0x0416,0x7372,L"MU68")==FamilyCandidate);
    assert(ClassifyFrozen(0x0416,0x7372,L"ND75")==ND75);
    assert(ClassifyFrozen(0x1c4f,0xee88,L"NA87 PRO")==NA87Pro);
    assert(ClassifyFrozen(0x1c4f,0xee88,L"CLOUD98 KEYBOARD")==FamilyCandidate);
    assert(ClassifyFrozen(0x1c4f,0xee88,L"IROK ND63 UNIVERSAL")==Mg75Pro);
    assert(ClassifyFrozen(0x372e,0x103e,L"HERO84 HE")==FamilyCandidate);
    assert(ClassifyFrozen(0x372e,0x103e,L"AURORA65")==FamilyCandidate);
    assert(ClassifyFrozen(0x0b05,0x1c10,L"")==Azoth96);
    assert(ClassifyFrozen(0x3151,0x502d,L"X68HE")==FamilyCandidate);
    assert(ClassifyFrozen(0x3151,0x502f,L"X68HE")==FamilyCandidate);
    assert(ClassifyFrozen(0x3434,0x0e40,L"NA87 PRO")==0);
    assert(ClassifyFrozen(0x1ca5,0x0807,L"IROK MG75 PRO")==Mg75Pro);
    assert(ClassifyFrozen(0x1ca5,0x0807,L"IROK MG75")==0);
    SetSearchObservation(true,true);
    assert(GetStatusSnapshot().frozenModels==0);
    for(unsigned mask=0;mask<16384;++mask){
        SetSearchObservation(true,true,mask);assert(GetStatusSnapshot().frozenModels==mask);
        SetSearchObservation(false,true,mask);assert(GetStatusSnapshot().frozenModels==0);
    }
    // Red Sheet rows: exact identities only; shared PIDs need the product string.
    for(unsigned pid : {0x2729u,0x2742u}) {
        const auto f75=FindUnsupported(0x38a6,pid,L"AULA F75 HE");
        assert(f75 && std::wcscmp(UnsupportedName(f75),L"AULA F75 HE")==0);
    }
    assert(FindUnsupported(0x0c45,0xfefe,L"AULA F75 HE DONGLE"));
    assert(!FindUnsupported(0x0c45,0xfefe,L"MINI 60 HE PRO DONGLE"));
    assert(!FindUnsupported(0x0c45,0x80b5,L"BOOM68-USB"));
    const auto falcata = FindUnsupported(0x0b05, 0x1c2f, L"");
    assert(falcata && std::wcscmp(UnsupportedName(falcata), L"ASUS ROG Falcata") == 0);
    assert(FindUnsupported(0x0b05, 0x1c2f, L"ROG FALCATA") == falcata);
    assert(!FindUnsupported(0x0b05, 0x1ad0, L"ROG SPEEDNOVA 8K RECEIVER"));
    assert(!FindUnsupported(0x0b05, 0x1c30, L"ROG FALCATA"));
    assert(!FindUnsupported(0x0b05, 0x1c31, L"ROG FALCATA"));
    assert(!FindUnsupported(0x0b05, 0x19b6, L"ASUS N-KEY DEVICE"));
    SetSearchObservation(true, false, 0, false, falcata);
    assert(GetStatusSnapshot().unsupportedModel == falcata);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    const unsigned ak820=FindUnsupported(0x0c45,0x80b1,L"AK820MAX");
    assert(ak820 && std::wcscmp(UnsupportedName(ak820),L"AJAZZ AK820 MAX HE (Sonix 0C45:80B1)")==0);
    assert(FindUnsupported(0x0c45,0x80b1,L"AK820MAX  ")==ak820); // padded USB string
    assert(FindUnsupported(0x0c45,0x80b1,L"AJAZZ KEYBOARD")==0); // TFT config on the same PID
    assert(FindUnsupported(0x0c45,0x80b0,L"AK820MAX")==0);
    assert(FindUnsupported(0x0c45,0x80a2,L"")==0 && FindUnsupported(0x0416,0x7372,L"GK8260HERGB")==0); // supported neighbours
    assert(FindUnsupported(0x0c45,0x80c1,L"AJAZZ AK680 V2") && FindUnsupported(0x0c45,0x80c1,L"AJAZZ KEYBOARD")==0);
    assert(FindUnsupported(0x0c45,0x80bc,L"AJAZZ AK680 V2") && FindUnsupported(0x0c45,0x80c2,L"AJAZZ AK680 V2"));
    assert(std::wcscmp(UnsupportedName(FindUnsupported(0x1b1c,0x1bc0,L"")),L"Corsair K70 MAX")==0);
    const auto proXTklRapid = FindUnsupported(0x046d,0xc35b,L"PRO X RAPID");
    assert(proXTklRapid && std::wcscmp(UnsupportedName(proXTklRapid),L"Logitech G PRO X TKL RAPID")==0);
    assert(!FindUnsupported(0x046d,0xc364,L"PRO X2 RAPID"));
    assert(std::wcscmp(UnsupportedName(FindUnsupported(0x28e9,0x31fd,L"")),L"MADLIONS TITAN 68 Turbo")==0);
    assert(FindUnsupported(0x28e9,0x3265,L"")==0); // MAD 68 V2 Dual keeps its limited-analog notice
    assert(FindUnsupported(0x3151,0x4035,L"RT80") && FindUnsupported(0x3151,0x4035,L"AGK75")==0);
    assert(FindUnsupported(0x3151,0x4015,L"")==0 && UnsupportedName(0)==nullptr && UnsupportedName(255)==nullptr);
    // The index survives the snapshot next to every model flag, and a known
    // unsupported keyboard alone is not an auto-saved log incident.
    SetSearchObservation(true,false,0,false,ak820);
    assert(GetStatusSnapshot().unsupportedModel==ak820 && GetStatusSnapshot().frozenModels==0);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,KeyboardBusy|MelGeekMade68Air,true,255);
    assert(GetStatusSnapshot().unsupportedModel==255 && GetStatusSnapshot().frozenModels==(KeyboardBusy|MelGeekMade68Air) &&
           GetStatusSnapshot().communicationWarning);
    SetSearchObservation(true,false,AulaRm,false,ak820);
    assert(ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(false,false,0,false,ak820);
    assert(GetStatusSnapshot().unsupportedModel==0);
    SetSearchObservation(true,false);
    assert(GetStatusSnapshot().unsupportedModel==0 && ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    // MCHOSE Ace 68 Air III (41E4:2132) is Supported; other ARM Ace 68 boards keep the notice.
    assert(NativeNotice(27,0xC19BC9D40FAC0AA4ull,true,0x2132)==0);
    assert(NativeNotice(27,0xC19BC9D40FAC0AA4ull,true,0x300a)==MchoseFamily);
    // WLMOUSE Ying75 (36A7:F887) is Supported: no notice; other JingTai boards keep it.
    // 1C4F:EE88 is shared. Only the verified Cloud98 layout is confirmed.
    assert(NativeNotice(18,0xB275614ED8C2F2E3ull,true,0xEE88)==0);
    assert(NativeNotice(18,0,true,0xEE88)==Mg75Pro);
    assert(NativeNotice(18,0xB275614ED8C2F2E3ull,true,0x0807)==Mg75Pro);
    assert(NativeNotice(18,0xE6D996D6FD1177ECull,true,0xF887)==0 && NativeNotice(18,0,true,0x0807)==Mg75Pro);
    assert(ClassifyFrozen(0x36a7,0xf887,L"WLKB YING 75")==0);
    assert(NativeNotice(30,0,true,0xC364)==LogitechRapid && NativeNotice(30,0,false,0xC364)==0); // Logitech G RAPID: yellow
    // MelGeek MADE68 Air (0416:0114, protocol 32): yellow while the live report mode streams.
    assert(NativeNotice(32,0,true,0x0114)==MelGeekMade68Air && NativeNotice(32,0,false,0x0114)==0);
    assert((ImplementedModels & MelGeekMade68Air)!=0 && (LimitedModels & MelGeekMade68Air)==0);
    // Red Square Alumix 68 (0C45:80A2): yellow when the verified firmware streams.
    // Alumix 68 is switched off (owner decision 2026-10-12): no catalog notice group is generated for it.
    assert(NativeNotice(31,0,true,0x80a2)==0 && NativeNotice(31,0,false,0x80a2)==0);
    // FUN68 HE shares the ANSI preset across two different board routes.
    assert(NativeNotice(21,0x58D32FE0DD99F70Eull,true,0x5029)==0);
    assert(NativeNotice(21,0x58D32FE0DD99F70Eull,true,0x5030)==RongYuan);
    assert(NativeNotice(21,0,true,0x5029)==RongYuan);
    assert(NativeNotice(22,0x58D32FE0DD99F70Eull,true,0x5030)==RongYuanStream);
    for (unsigned pid : {0x5030u, 0x5038u}) {
        const auto tk75 = NativeNotice(22,0x8014C5D18BD9F4F0ull,true,pid);
        assert(tk75 == RongYuanStream);
        assert((tk75 & NativeBoardNoticeMask(22,0x3151,pid,4226)) == 0);
        assert((tk75 & NativeBoardNoticeMask(22,0x3151,pid,4227)) == RongYuanStream);
        assert((tk75 & NativeBoardNoticeMask(22,0x38ee,pid,4226)) == RongYuanStream);
        assert((tk75 & NativeBoardNoticeMask(21,0x3151,pid,4226)) == RongYuanStream);
        assert((tk75 & NativeBoardNoticeMask(22,0x3151,pid,3590)) == RongYuanStream);
        assert((tk75 & NativeBoardNoticeMask(22,0x3151,pid,0)) == RongYuanStream);
    }
    assert((NativeBoardNoticeMask(22,0x3151,0x502b,4226) & RongYuanStream) != 0);
    // TAC75 HE BY keeps the exact UUID-derived layout and USB PID boundary.
    for (const auto* uuid : {"11000000004D", "11000000004E", "110000000059"}) {
        const auto token = halljoy::layout_identity::Token("ipi-addressed", uuid);
        assert(token != 0 && halljoy::tester::Tac75NoticeMatches(token));
    }
    assert(NativeNotice(22,0,true,0x502D)==RongYuanStream);
    for(auto hator:{0xDF565CA13AF8DDEFull,0x5203F134AE62A4C7ull,0x0884A952116B4BCFull}){
        assert(NativeNotice(22,hator,true,0x1803)==0);
        assert(NativeNotice(22,hator,true,0x1809)==0);
        assert(NativeNotice(22,hator,true,0x1804)==RongYuanStream);
    }
    // The 80 Ultima Wireless shares a vendor and PID, but has its own token.
    assert(NativeNotice(22,0xB75DE1EC36D6F798ull,true,0x1803)==RongYuanStream);
    assert(NativeNotice(22,0xB75DE1EC36D6F798ull,true,0x1809)==RongYuanStream);
    assert(NativeNotice(22,0,true,0x1809)==RongYuanStream);
    assert(NativeNotice(29,0x70E2D18C65DFBD64ull,true,0x106D)==0);
    assert(NativeNotice(29,0x70E2D18C65DFBD64ull,true,0x106E)==MadlionsNano68Pro);
    // MG75S HE RF 2.00 on the USB identity exercised in Rocket League.
    assert(NativeNotice(21,0xDF4A12B312935A57ull,true,0x5009)==0);
    assert(NativeNotice(21,0xDF4A12B312935A57ull,true,0x4035)!=0);
    assert(NativeNotice(21,0,true,0x5009)!=0);
    assert(NativeNotice(22,0x5F95BAB8BCAB36D1ull,true,0x5030)==0);
    assert(NativeNotice(22,0x5F95BAB8BCAB36D1ull,true,0x5038)==0);
    for(auto pid:{0x502du,0x5029u,0x5030u})assert(NativeNotice(22,0x8c54fbb83457e44bull,true,pid)==0);
    assert(NativeNotice(22,0x8c54fbb83457e44bull,true,0x5038)==RongYuanStream);
    // Core 75HE shares its USB ID with Womier M68 HE Pro.
    assert(NativeNotice(22,0x56DAC21B6B54F0C5ull,true,0x9016)==0);
    assert(NativeNotice(22,0x232FD9522BCA70EBull,true,0x9016)==RongYuanStream);
    assert(NativeNotice(29,0xC19BC9D40FAC0AA4ull,true,0x2120)==0);
    assert(NativeNotice(29,0xC19BC9D40FAC0AA4ull,true,0x2116)==MchoseFamily);

    // AK680 MAX shares geometry/token with ALUX68. Only its own USB PIDs
    // lose the testing notice; ALUX68 (5030) and unknown products keep it.
    assert(NativeNotice(22,0xE8EB300245326B1Cull,true,0x502d)==0);
    assert(NativeNotice(22,0xE8EB300245326B1Cull,true,0x502f)==0);
    assert(NativeNotice(22,0xE8EB300245326B1Cull,true,0x5030)==RongYuanStream);
    assert(NativeNotice(22,0xE8EB300245326B1Cull,true,0x5029)==RongYuanStream);
    assert(NativeNotice(22,0xE8EB300245326B1Cull,false,0x502d)==0);
    // YUNZII RT75 Pro (Supported) on its confirmed USB PID: no yellow notice.
    assert(NativeNotice(22,0xAF43FE4CDBE91EBFull,true,0x5030)==0);
    assert(NativeNotice(22,0x5F95BAB8BCAB36D1ull,true,0x5029)!=0);
    assert(NativeNotice(22,0,true,0x5030)!=0);
    assert(NativeNotice(22,0x325613F58454977Dull,true,0x0001)==0);
    assert(NativeNotice(22,0x325613F58454977Dull,true,0x5030)==RongYuanStream);
    assert(NativeNotice(22,0,true,0x0001)==RongYuanStream);
    assert(NativeNotice(17,0x5348583635414E53ull,true)==0);
    assert(NativeNotice(17,0x5348583638414E53ull,true)==AttackShark);
    assert(NativeNotice(17,0x683D58FC5C0C5E90ull,true,0x5029)==0);
    assert(NativeNotice(17,0x683D58FC5C0C5E90ull,true,0x5030)==AttackShark);
    assert(NativeNotice(17,0x683D58FC5C0C5E90ull,true)==AttackShark);
    const auto sharedR98Notice = NativeNotice(17, 0x624A0C77FAD9EE19ull, true, 0x5029);
    assert(sharedR98Notice == AttackShark);
    assert((sharedR98Notice & NativeBoardNoticeMask(17, 0x3151, 0x5029, 3743)) == 0);
    assert((sharedR98Notice & NativeBoardNoticeMask(17, 0x3151, 0x5029, 3754)) == AttackShark);
    assert((sharedR98Notice & NativeBoardNoticeMask(17, 0x3151, 0x5029, 0)) == AttackShark);
    assert((sharedR98Notice & NativeBoardNoticeMask(17, 0x3151, 0x5030, 3743)) == AttackShark);
    assert((sharedR98Notice & NativeBoardNoticeMask(17, 0x38ee, 0x5029, 3743)) == AttackShark);
    assert(NativeNotice(6,0x70060281B23AF667ull,true)==0);
    assert(NativeNotice(6,0x98E6602F43E0E69Cull,true)==GravaStar);
    assert(NativeNotice(3,0x0FEFA7117D763FE5ull,true)==0);
    assert(NativeNotice(3,0xBEE2B020B2BFBA27ull,true)==Ipi);
    assert(NativeNotice(7,0xF3B7ECFB2D628746ull,true)==Redragon);
    // User-confirmed K686 HE and K552-M retain their exact profiles without a testing notice.
    for(auto token:{0xBB4DA08AE1DC0AE0ull,0x500507220128AACFull,0x76353BB82B7776D5ull})assert(NativeNotice(7,token,true)==0);
    for(auto token:{0xD988B92AA4840F4Full,0x6E32689D201FB707ull,0x95F1F656F9C94774ull})assert(NativeNotice(7,token,true)==0);
    for(auto token:{0x4B36313700000001ull,0x4B36313700000002ull,0x4B36313700000003ull}){
        assert(NativeNotice(7,token,true,0xC365)==0);
        assert(NativeNotice(7,token,true)==Redragon);
    }
    assert(NativeNotice(7,0xF3B7ECFB2D628746ull,true,0xC365)==Redragon);
    assert(NativeNotice(7,0x2479523793C06E66ull,true)==0);
    assert(NativeNotice(6,0x57494E363850524Full,false)==0);
    assert(NativeNotice(6,0x57494E363850524Full,true)==AulaRm);
    assert(NativeNotice(12,0x4845110000000003ull,true)==Hero84);
    // AJAZZ AK820 MAX HE 0C45:80B1 is not admitted (red): no notice at all.
    assert(NativeNotice(16,0xE73449D3F54AAB62ull,true)==0);
    assert(NativeNotice(16,0xE73449D3F54AAB62ull,false)==0);
    assert(NativeNotice(16,0x4d363050414e5349ull,true)==0);
    assert(ResearchNotice(28,0x0c45,0x80ac,true,false)==Alumix104Research);
    assert(ResearchNotice(28,0x0c45,0x80ac,true,true)==0);
    assert(ResearchNotice(28,0x0c45,0x80ac,false,false)==0);
    assert(ResearchNotice(28,0x0c45,0x80ab,true,false)==0);
    assert(ResearchNotice(27,0x0c45,0x80ac,true,false)==0);
    // Alumix 68 present but firmware unrecognized: yellow research notice (not connected).
    assert(ResearchNotice(31,0x0c45,0x80a2,true,false)==RedSquareAlumix68);
    assert(ResearchNotice(31,0x0c45,0x80a2,true,true)==0);
    assert(ResearchNotice(31,0x0c45,0x80a2,false,false)==0);
    assert(ResearchNotice(31,0x0c45,0x80a1,true,false)==0);
    assert((ImplementedModels & RedSquareAlumix68)==RedSquareAlumix68);
    SetSearchObservation(true,true,RedSquareAlumix68);
    assert(GetStatusSnapshot().frozenModels==RedSquareAlumix68);
    SetSearchObservation(false,true,RedSquareAlumix68);
    assert(GetStatusSnapshot().frozenModels==0);
    SetSearchObservation(true,false,Alumix104Research);
    assert(GetStatusSnapshot().frozenModels==Alumix104Research);
    assert(!GetStatusSnapshot().analogSourceConnected);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,Alumix104Research | NA87);
    assert(ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,0);
    assert(ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    assert((ImplementedModels & (NA87Pro|ND75|Azoth96|NuPhy|FamilyCandidate))==0);
    // A new high notice bit must not eat the unsupported index or old flags.
    SetSearchObservation(true,false,WomierDepthPending);
    assert(GetStatusSnapshot().frozenModels==WomierDepthPending && !GetStatusSnapshot().analogSourceConnected);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,MchoseDepthPending);
    assert(GetStatusSnapshot().frozenModels==MchoseDepthPending && !GetStatusSnapshot().analogSourceConnected);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    SetSearchObservation(true,false,UrxDepthPending);
    assert(GetStatusSnapshot().frozenModels==UrxDepthPending && !GetStatusSnapshot().analogSourceConnected);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    const auto wide=CorsairVanguard | WomierDepthPending | KeyboardBusy | NA87;
    SetSearchObservation(true,true,wide,true,255);
    auto status=GetStatusSnapshot();
    assert(status.frozenModels==wide && status.unsupportedModel==255 && status.communicationWarning);
    SetSearchObservation(true,true,CorsairVanguard);
    assert(!ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    assert(NativeNotice(33,0,true)==CorsairVanguard);
    assert(NativeNotice(33,0,false)==0);
    assert(ResearchNotice(33,0x1b1c,0x2b0e,true,false)==CorsairVanguardPending);
    assert(ResearchNotice(33,0x1b1c,0x2b0e,true,false,true)==0);
    SetSearchObservation(true,false,CorsairVanguardPending);
    assert(ShouldAutoSaveSupportLog(GetStatusSnapshot()));
    return 0;
}
