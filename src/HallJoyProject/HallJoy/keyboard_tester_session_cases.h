#pragma once
#include "rongyuan_receiver_client.h"
#include "rongyuan_receiver_start.h"
#include "keyboard_support_status.h"
#include "support_notice_catalog.h"
#include "rongyuan_receiver_sync_cases.h"
#include "keydous_rf_release_trace.h"
#include <cstring>
#include "mchose_ace68gt_protocol.h"
#include "mchose_ace60_protocol.h"
#include "furycube_m30_protocol.h"
#include "madlions_nano68_protocol.h"
#include "mchose_jet75_backend.h"
#include "keyboard_layout.h"
#include "physical_analog_state.h"
#include "generated/layout_pipeline/identities.h"
#include <cwchar>

namespace halljoy::tester_cases {
struct HatorRadio {
    rongyuan::Report request{},command{},cached{};
    std::array<std::uint16_t,128> depth{};
    unsigned board=3628,enabled=0,disabled=0,analogReads=0;
    bool offline=false,boot=false,badStatus=false,badDepth=false,pending=false,cancel=false;
    bool shapeOk=true,hator=true,readNever=false,markerEcho=true;
    unsigned drainedPage=4;
    rongyuan::Report drainedReply{};
    std::uint64_t now=0;
    bool Write(const rongyuan::Report& report) {
        ++now;
        command=report;
        if(report[1]==0xf7 || report[1]==0xfc || report[1]==0xf6)return true;
        const auto checksum=static_cast<std::uint8_t>(255u-report[1]-report[2]-report[3]-report[4]);
        const unsigned tail=!hator && (report[1]==0xe5 || report[1]==0xf0)?255:0;
        if(report[8]!=checksum || report[9]!=tail){shapeOk=false;return false;}
        if(report[1]==0xf0)return true;
        if(report[1]==0x1b){
            if(report[2])++enabled;else ++disabled;
            return true;
        }
        pending=true;
        request=report;
        return true;
    }
    bool Read(rongyuan::Report& report) {
        ++now;
        report={};
        if(!command[1] || command[1]==0xf6){report=cached;return true;}
        if(command[1]==0x1b){report=cached;return true;} // Fire-and-forget does not replace the USB reply.
        if(command[1]==0xf0){report[1]=0xf0;report[2]=1;report[3]=8;report[8]=markerEcho?command[8]:0;cached=report;return true;}
        if(command[1]==0xf7){
            report[1]=pending && !readNever?1:0;report[4]=offline?1:0;report[6]=1;
            report[7]=badStatus?9:1;report[9]=boot?1:0;
            cached=report;return true;
        }
        if(command[1]!=0xfc)return false;
        if(!pending){report=cached;return true;}
        pending=false;
        if(request[1]==0x8f){
            report[1]=0x8f;report[2]=static_cast<std::uint8_t>(board);
            report[3]=static_cast<std::uint8_t>(board>>8);
            cached=report;return true;
        }
        if(request[1]!=0xe5 || request[2]!=0xfe || request[3]!=1 || request[4]>=4)return false;
        ++analogReads;
        for(unsigned i=0;i<32;++i){
            const unsigned value=badDepth?0xffff:depth[request[4]*32+i];
            report[1+2*i]=static_cast<std::uint8_t>(value);
            report[2+2*i]=static_cast<std::uint8_t>(value>>8);
        }
        cached=report;return true;
    }
    void DrainedPage(unsigned page,const rongyuan::Report& report){drainedPage=page;drainedReply=report;}
    bool Check() const {return !cancel;}
    std::uint64_t ClockUs() const {return now;}
    void WaitDispatch(unsigned us){now+=us;}
    void YieldBusy(){now+=1000;}
    void Status(bool){}
};

inline bool HatorPositive(unsigned board) {
    HatorRadio io;
    io.board=board;
    ry_receiver::Client radio(io,true);
    rongyuan::Report identity{};
    const ry_stream::Model* model=nullptr;
    if(!radio.Query(ry_stream::HatorRequest(0x8f),identity,[&](const auto& r){
        model=ry_receiver::Model(ry_stream::Board(r),0x379a,0x1804);
        return model!=nullptr;
    }))return false;
    const auto token=layout_identity::Token("rongyuan-stream",model->product);
    const bool iso=board==2858 || board==3629;
    if(token!=layout_identity::Token("rongyuan-stream",iso?"RY1B-2858":"RY1B-2857") && board!=2800)return false;
    if(!token)return false;
    physical_analog::Publication publication;
    unsigned a=128,w=128;
    for(unsigned slot=0;slot<128;++slot){
        const auto hid=ry_stream::Decode(model->matrix.data()+4*slot);
        if(hid && !publication.Bind(static_cast<std::uint8_t>(slot+1),hid))return false;
        if(hid==4)a=slot;
        if(hid==26)w=slot;
    }
    if(a==128 || w==128)return false;
    std::array<std::uint16_t,128> frame{};
    if(!radio.Frame(100,frame) || !radio.SendKeyboard(ry_stream::HatorRequest(0x1b,1)))return false;
    io.depth[a]=70;io.depth[w]=175;
    if(!radio.Frame(100,frame))return false;
    for(unsigned slot=0;slot<128;++slot)
        publication.Publish(static_cast<std::uint8_t>(slot+1),ry_stream::Normalize(frame[slot],100,model->rangeUm),100);
    if(publication.Read(4,100).milli!=200 || publication.Read(26,100).milli!=500)return false;
    // Use the production interrupt decoder and order gate. A delta that
    // arrives during E5 must beat the older in-flight table result.
    ry_receiver::StreamOrder order;
    const auto ticket=order.Before(a/32);
    unsigned char stream[32]={5,0x1b,0,0,static_cast<unsigned char>(a)};
    ry_stream::Sample delta{};
    if(!ry_stream::Parse(stream,sizeof stream,delta))return false;
    order.Event(delta.slot,delta.raw);
    if(order.Accept(a/32,a%32,ticket))return false;
    publication.Publish(static_cast<std::uint8_t>(delta.slot+1),0,101);
    if(publication.Read(4,101).milli || publication.Read(26,101).milli!=500)return false;
    if(!radio.SendKeyboard(ry_stream::HatorRequest(0x1b,0)))return false;
    publication.Clear();
    return !publication.Read(26,102).milli && io.shapeOk && io.enabled==1 && io.disabled==1;
}

inline bool HatorNegative(unsigned scenario) {
    HatorRadio io;
    ry_receiver::Client radio(io,true);
    const bool collection=ry_receiver::Identity(0x379a,0x1804,0xffff,2,65,scenario==0?1:2);
    if(scenario==0)return !collection && io.now==0;
    if(!collection)return false;
    io.board=scenario==1?2856:3628;
    io.offline=scenario==2;io.boot=scenario==3;io.badStatus=scenario==4;
    io.cancel=scenario==5;io.badDepth=scenario==6;
    rongyuan::Report reply{};
    const bool proved=radio.Query(ry_stream::HatorRequest(0x8f),reply,[](const auto& r){
        return ry_receiver::Model(ry_stream::Board(r),0x379a,0x1804)!=nullptr;
    });
    constexpr ry_receiver::Stage expected[]={ry_receiver::Stage::None,ry_receiver::Stage::ResponseShape,
        ry_receiver::Stage::Offline,ry_receiver::Stage::Bootloader,ry_receiver::Stage::StatusShape,
        ry_receiver::Stage::Cancelled,ry_receiver::Stage::ResponseShape};
    if(scenario==6){
        rongyuan::Values page{};
        if(!proved || radio.Page(0,100,page) || radio.snapshotProblem!=3)return false;
    }else if(proved || io.analogReads)return false;
    return radio.stage==expected[scenario] && !io.enabled && !io.disabled;
}

inline int Hator() {
    unsigned passed=0,negatives=0;
    for(const unsigned board:{2800u,2857u,2858u,3627u,3628u,3629u})if(HatorPositive(board))++passed;
    for(unsigned scenario=0;scenario<7;++scenario)if(HatorNegative(scenario))++negatives;
    const bool ok=passed==6 && negatives==7;
    wprintf(L"HATOR_ULTIMA_SELF_TEST=%ls scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0\n",
        ok?L"PASS":L"FAIL",passed,negatives);
    return ok?0:94;
}

inline bool KeydousRfScenario(unsigned scenario) {
    namespace rf=keydous_rf_trace;
    HatorRadio io;io.hator=false;io.board=scenario==4?2857:3793;
    ry_receiver::Client radio(io);
    rongyuan::Report reply{};
    const ry_stream::Model* model=nullptr;
    const bool proved=radio.Query(ry_stream::Request(0x8f),reply,[&](const auto& report){
        const auto board=ry_stream::Board(report);
        model=ry_receiver::Model(board);
        return model && rf::Matches(0x3151,0x5038,board);
    });
    if(scenario==4)return !proved && io.analogReads==0 && io.enabled==0;
    if(!proved || !layout_identity::Token("rongyuan-stream",model->product))return false;

    radio.RequireResponseSync();
    std::array<std::uint16_t,128> initial{};
    if(!radio.Frame(100,initial) || !radio.SendKeyboard(ry_stream::Request(0x1b,1)))return false;
    rf::State state;state.session=1;state.units=100;
    ry_receiver::StreamOrder order;
    physical_analog::Publication publication;
    const unsigned slot=14,other=9,page=slot/32;
    if(!publication.Bind(slot+1,26) || !publication.Bind(other+1,4))return false;
    const auto delta=[&](unsigned index,unsigned raw,std::uint64_t time){
        unsigned char input[32]={5,0x1b,static_cast<unsigned char>(raw),static_cast<unsigned char>(raw>>8),
                                static_cast<unsigned char>(index)};
        ry_stream::Sample sample{};
        if(!ry_stream::Parse(input,sizeof input,sample))return false;
        state.slots[index].Stream(sample.raw,time);
        publication.Publish(static_cast<std::uint8_t>(index+1),ry_stream::Normalize(sample.raw,100,4000),time,true);
        order.Event(index,sample.raw);
        state.slots[index].Applied(rf::Source::Stream,sample.raw,time);
        return true;
    };
    if(!delta(slot,54,20) || !delta(other,148,21) ||
       publication.Read(26,21).milli!=135 || publication.Read(4,21).milli!=370)return false;

    auto& status=state.pages[page];status.Begin(25);
    io.depth[slot]=scenario==2?54:0;
    io.badDepth=scenario==6;
    io.readNever=scenario==5;
    ry_receiver::StreamOrder::Ticket ticket{};
    rongyuan::Values values{};
    const bool ok=radio.Page(page,100,values,[&]{
        status.Sent(26);
        ticket=order.Before(page);
        if(scenario==3)delta(slot,55,27);
    });
    status.Finish(ok,static_cast<unsigned>(radio.stage),0,radio.snapshotProblem,
                  radio.drains,1,radio.HasPendingReply(),30);
    auto& trace=state.slots[slot];
    if(scenario>=5){
        char line[640]{};rf::FormatPage(line,sizeof line,state.session,page,status);
        if(ok || status.completed || !status.failed || !std::strstr(line,"failed=1"))return false;
        if(scenario==5 && (!radio.HasPendingReply() || radio.stage!=ry_receiver::Stage::ReadReady ||
                           !std::strstr(line,"pending=1")))return false;
        if(scenario==6 && (radio.HasPendingReply() || radio.snapshotProblem!=3 ||
                           !std::strstr(line,"snapshot_reason=3")))return false;
        io.readNever=false;
    }else{
        if(!ok || !status.completed)return false;
        if(scenario==0 && !delta(slot,0,29))return false;
        const bool accepted=order.Accept(page,slot%32,ticket);
        const unsigned raw=values[slot%32];
        trace.Table(raw,accepted,status.attempts,30);
        if(accepted){
            publication.Publish(slot+1,ry_stream::Normalize(raw,100,4000),30,true);
            order.Table(slot,raw);trace.Applied(rf::Source::Table,raw,30);
        }
        char line[640]{};
        rf::FormatSlot(line,sizeof line,state.session,slot,26,trace,publication.PhysicalMilli(slot+1),publication.Read(26,30).milli);
        if(scenario==0 && (trace.streamZeroMs!=29 || trace.streamZeroAppliedMs!=29 || trace.appliedRaw || !std::strstr(line,"applied_source=1")))return false;
        if(scenario==1 && (trace.streamZeroMs || trace.tableZeroMs!=30 || trace.tableZeroAppliedMs!=30 || trace.appliedRaw ||
                           !std::strstr(line,"applied_source=2")))return false;
        if(scenario==2 && (!accepted || trace.tableRaw!=54 || publication.Read(26,30000,1500,true).milli!=135))return false;
        if(scenario==3 && (accepted || trace.skippedZeroMs!=30 || trace.appliedRaw!=55 ||
                           !std::strstr(line,"table_accepted=0")))return false;
    }
    if(!radio.SendKeyboard(ry_stream::Request(0x1b,0)) || io.disabled!=1)return false;
    if(scenario==5) {
        rongyuan::Values late{};
        if(io.drainedPage!=page || ry_receiver::ParsePage(io.drainedReply,page,100,late) ||
           late[slot%32] || publication.PhysicalMilli(slot+1)!=135)return false;
        trace.Drained(late[slot%32],50);
        char line[640]{};
        rf::FormatSlot(line,sizeof line,state.session,slot,26,trace,publication.PhysicalMilli(slot+1),135);
        if(!std::strstr(line,"drained_zero_ms=50"))return false;
    }
    publication.Clear();
    return io.shapeOk && publication.PhysicalMilli(slot+1)==0 && !publication.Read(4,31).milli;
}
inline int KeydousRf() {
    unsigned positives=0,negatives=0;
    for(unsigned scenario=0;scenario<7;++scenario)if(KeydousRfScenario(scenario)){
        if(scenario<4)++positives;else ++negatives;
    }
    const auto sync=receiver_sync_cases::Run();
    positives+=sync.positive;negatives+=sync.negative;
    const bool ok=positives==26 && negatives==11;
    wprintf(L"KEYDOUS_RF_TRACE_SELF_TEST=%ls scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 sync_scenarios=%u sync_negatives=%u late_page_publication=1 mailbox_handoff=1\n",
        ok?L"PASS":L"FAIL",positives,negatives,sync.positive,sync.negative);
    return ok?0:96;
}

enum class StreamFirstModel { He108, Fun60Max, Tk75Tmr };
inline bool StreamFirstRfCase(unsigned scenario,StreamFirstModel target=StreamFirstModel::He108) {
    const bool fun60Max=target==StreamFirstModel::Fun60Max;
    const bool tk75=target==StreamFirstModel::Tk75Tmr;
    if(scenario>=11){
        if(tk75)return scenario==11 && !ry_receiver::Model(4226,0x3151,0x502b) &&
            !ry_receiver::Model(4226,0x3151,0x5030) && !ry_receiver::Model(4227,0x3151,0x5038) &&
            !ry_receiver::Model(3590,0x3151,0x5038);
        if(!fun60Max)return receiver_sync_cases::He108Restart(scenario-11);
        return scenario==11 && !ry_receiver::Candidate(0x3151,0x5030) &&
            !ry_receiver::Model(2306,0x3151,0x5038) && !ry_receiver::Model(3365,0x3151,0x502b) &&
            !ry_receiver::Model(2307,0x3151,0x502b);
    }
    constexpr unsigned vid=0x3151;
    const unsigned pid=fun60Max?0x502b:0x5038,board=tk75?4226:fun60Max?2306:3365;
    const unsigned units=(fun60Max || tk75)?100:200;
    HatorRadio io;
    io.hator=false;
    io.board=scenario==3?3496:board;
    io.markerEcho=scenario!=1;
    io.offline=scenario==4;
    io.badDepth=scenario==2;
    ry_receiver::Client radio(io,false,ry_receiver::Client<HatorRadio>::kRemoteDispatchUs,ry_receiver::BootstrapIdentitySync(vid,pid));
    const bool eligible=ry_receiver::Identity(vid,pid,0xffff,2,65,scenario==5?1:2);
    if(scenario==5)return !eligible && io.now==0;
    if(!eligible)return false;
    rongyuan::Report reply{};
    const ry_stream::Model* model=nullptr;
    const bool proof=radio.Query(ry_stream::Request(0x8f),reply,[&](const auto& r){
        model=ry_receiver::Model(ry_stream::Board(r),vid,pid);
        return model && ry_receiver::StreamFirstTrial(vid,pid,model->board);
    });
    if(scenario==3 || scenario==4){
        const auto expected=scenario==3?ry_receiver::Stage::ResponseShape:ry_receiver::Stage::Offline;
        return !proof && radio.stage==expected && !io.analogReads && !io.enabled;
    }
    const auto token=layout_identity::Token("rongyuan-stream",model?model->product:"");
    const auto* preset=layout_identity::Match(token);
    const wchar_t* name=tk75?L"GamaKay TK75 TMR ANSI":fun60Max?L"MonsGeek FUN60 Max ANSI":L"EPOMAKER HE108 ANSI";
    if(!proof || !preset || std::wcscmp(preset,name) ||
       model->rangeUm!=(fun60Max?4000u:3300u))return false;
    const bool sync=radio.ResponseSyncActive() || radio.BeginResponseSync();
    if(sync!=io.markerEcho)return false;
    if(scenario==8){
        io.readNever=true;radio.timeoutUs=9000;rongyuan::Report optional{};
        if(radio.Query(ry_stream::Request(0xe6),optional,[](const auto&r){return r[1]==0xe6;}))return false;
        radio.StreamOnlyForPendingMetadata();
        if(!radio.ResponseSyncUnconfirmed() || radio.HasPendingReply())return false;
    }
    struct Pump {
        HatorRadio& io;ry_receiver::Client<HatorRadio>& radio;
        bool reader=false,stopped=false,enableAttempt=false;
        bool Start(){reader=true;enableAttempt=true;return !io.analogReads && radio.SendKeyboard(ry_stream::Request(0x1b,1));}
        void Stop(){reader=false;stopped=true;}
    } pump{io,radio};
    bool attempted=false,active=false;
    if(scenario==10)io.cancel=true;
    const bool eligibleInput=scenario!=7;
    if(!ry_receiver::StartBeforeTable(vid,pid,board,eligibleInput,attempted,active,pump,[&]{
        io.cancel=false;if(pump.enableAttempt)radio.EndStream(ry_stream::Request(0x1b,0));
    }))return false;
    if(scenario==10)return attempted && !active && pump.stopped && !io.analogReads && !io.enabled && io.disabled==1;
    if(!attempted || active!=eligibleInput || (eligibleInput && (!pump.reader || io.enabled!=1)))return false;
    if(scenario==6){io.readNever=true;radio.timeoutUs=9000;}
    std::array<std::uint16_t,128> depths{};
    if(scenario<3 && (radio.Frame(units,depths)!=(scenario==0) || radio.TrialNeedsStreamFallback()!=(scenario!=0)))return false;
    if(scenario==1 && (!radio.ResponseSyncUnconfirmed() || io.analogReads))return false;
    if(scenario==2 && (!sync || radio.snapshotProblem!=3 || io.analogReads!=1))return false;
    if(scenario==6 && (radio.Frame(units,depths) || radio.stage!=ry_receiver::Stage::ReadReady || !radio.HasPendingReply() || io.enabled!=1))return false;
    if(scenario==8 && (radio.Frame(units,depths) || io.analogReads || io.enabled!=1))return false;

    physical_analog::Publication output;
    unsigned a=128,w=128,mapped=0;
    for(unsigned slot=0;slot<128;++slot){
        const auto hid=ry_stream::Decode(model->matrix.data()+4*slot);
        if(!hid)continue;
        if(!output.Bind(static_cast<std::uint8_t>(slot+1),hid))return false;
        ++mapped;
        if(hid==4)a=slot;
        if(hid==26)w=slot;
    }
    if(a==128 || w==128 || mapped!=(tk75?81u:fun60Max?61u:104u))return false;
    const auto notice=keyboard_support::NativeNotice(22,token,true,pid);
    if(fun60Max || tk75){
        if(!(notice&65536u))return false;
    }else if(notice || keyboard_support::ResearchNotice(22,vid,pid,true,false,false,L"EPOMAKER HE108") ||
              keyboard_support::ResearchNotice(22,vid,pid,true,true,false,L"EPOMAKER HE108"))return false;
    const auto raw20=model->rangeUm*units/5000;
    const auto raw50=model->rangeUm*units/2000;
    if(scenario==7){
        io.depth[a]=static_cast<std::uint16_t>(raw20);io.depth[w]=static_cast<std::uint16_t>(raw50);
        if(!radio.Frame(units,depths) || io.enabled)return false;
        for(unsigned slot=0;slot<128;++slot)output.Publish(static_cast<std::uint8_t>(slot+1),ry_stream::Normalize(depths[slot],units,model->rangeUm),100);
        if(output.Read(4,100).milli!=200 || output.Read(26,100).milli!=500)return false;
        io.depth[a]=0;
        if(!radio.Frame(units,depths))return false;
        for(unsigned slot=0;slot<128;++slot)
            output.Publish(static_cast<std::uint8_t>(slot+1),ry_stream::Normalize(depths[slot],units,model->rangeUm),101);
        if(output.Read(4,101).milli || output.Read(26,101).milli!=500)return false;
        io.depth[w]=0;
        if(!radio.Frame(units,depths) || depths[w])return false;
        output.Clear();return !io.enabled && !io.disabled && pump.stopped && !output.Read(26,102).milli;
    }
    const auto delta=[&](unsigned slot,unsigned raw){
        const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
            static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        ry_stream::Sample sample{};
        if(!ry_stream::Parse(packet,sizeof packet,sample))return false;
        output.Publish(static_cast<std::uint8_t>(sample.slot+1),
                       ry_stream::Normalize(sample.raw,units,model->rangeUm),100);
        return true;
    };
    if(!delta(a,0) || output.Read(4,100).milli || !delta(a,raw20) || !delta(w,raw50) ||
       output.Read(4,100).milli!=200 || output.Read(26,100).milli!=500 ||
       !delta(w,0) || output.Read(26,100).milli || output.Read(4,100).milli!=200 ||
       !delta(a,0) || output.Read(4,100).milli)return false;
    if(scenario==9){
        struct Caps{unsigned char ReportID;};Caps split[]={{5},{5},{6}};
        if(!ry_receiver::StreamCollection(0xffff,1,32,ry_receiver::DeclaresReport5(split,3)) ||
           ry_receiver::StreamCollection(0xffff,1,31,true) || ry_receiver::StreamCollection(1,6,32,true))return false;
        for(unsigned slot=0;slot<128;++slot)if(ry_stream::Decode(model->matrix.data()+4*slot) && !delta(slot,raw50))return false;
        for(unsigned slot=0;slot<128;++slot)if(ry_stream::Decode(model->matrix.data()+4*slot) && output.PhysicalMilli(static_cast<std::uint8_t>(slot+1))!=500)return false;
        for(unsigned slot=0;slot<128;++slot)if(ry_stream::Decode(model->matrix.data()+4*slot) && !delta(slot,0))return false;
    }
    pump.Stop();
    if(!radio.EndStream(ry_stream::Request(0x1b,0)))return false;
    rongyuan::Values stoppedPage{};
    if(scenario==6 && (radio.Page(1,units,stoppedPage) || radio.stage!=ry_receiver::Stage::Cancelled))return false;
    output.Clear();
    return io.shapeOk && io.enabled==1 && io.disabled==1 && !output.Read(26,101).milli;
}

inline int He108Rf() {
    unsigned positives=0,negatives=0;
    for(unsigned scenario=0;scenario<18;++scenario)if(StreamFirstRfCase(scenario)){
        if(scenario<3 || (scenario>=6 && scenario<=9) || (scenario>=11 && scenario<=13) || scenario==16 || scenario==17)++positives;else ++negatives;
    }
    const bool ok=positives==12 && negatives==6;
    wprintf(L"HE108_RF_SELF_TEST=%ls scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout=1 hardware_opened=0 stream_before_table=1 pending_cleanup=1 supported_no_notice=1 physical_channels=104 bootstrap_sync=1 restart_without_reset=1 pending_fc_cleanup=1 feature_report_widths=1 unprimed_get_recovery=1\n",
        ok?L"PASS":L"FAIL",positives,negatives);
    return ok?0:99;
}

inline int Fun60MaxRf() {
    unsigned positives=0,negatives=0;
    for(unsigned scenario=0;scenario<12;++scenario)if(StreamFirstRfCase(scenario,StreamFirstModel::Fun60Max)){
        if(scenario<3 || (scenario>=6 && scenario<=9))++positives;else ++negatives;
    }
    const bool ok=positives==7 && negatives==5;
    wprintf(L"FUN60_MAX_RF_SELF_TEST=%ls scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0 physical_channels=61 stream_before_table=1\n",
        ok?L"PASS":L"FAIL",positives,negatives);
    return ok?0:97;
}

inline int GamaKayTk75Rf() {
    unsigned positives=0,negatives=0;
    for(unsigned scenario=0;scenario<12;++scenario)if(StreamFirstRfCase(scenario,StreamFirstModel::Tk75Tmr)){
        if(scenario<3 || (scenario>=6 && scenario<=9))++positives;else ++negatives;
    }
    const bool ok=positives==7 && negatives==5;
    wprintf(L"GAMAKAY_TK75_TMR_RF_SELF_TEST=%ls scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0 physical_channels=81 stream_before_table=1\n",
        ok?L"PASS":L"FAIL",positives,negatives);
    return ok?0:97;
}

struct GtProfile {
    ace68gt::Base base{0,3,0,1,2,3,0xaa,0xbb};
    ace68gt::Settings settings{};
    unsigned reads=0,writes=0;
    bool stale=false,badRead=false,unexpectedWrite=false;
    GtProfile(){for(unsigned p=0;p<4;++p){settings[p*64+2]=0xaa;settings[p*64+3]=0xbb;}}
    bool ReadBase(ace68gt::Base& out) {
        out=base;
        if(stale && ++reads==2)out[0]=1;
        return !badRead;
    }
    bool ReadSettings(ace68gt::Settings& out){out=settings;return !badRead;}
    bool Write(const ace68gt::Report& request) {
        const unsigned offset=request[5];
        if(request[0]!=0x55 || request[1]!=6 || request[4]!=1 || request[6]!=0 ||
           offset%64!=7 || request[3]!=jet75::Checksum(request) || (settings[offset]^request[8])!=8)return false;
        ++writes;
        settings[offset]=request[8];
        // Dynamic byte 0x20 can change across the write/readback.
        ++settings[(offset/64)*64+0x20];
        if(unexpectedWrite)settings[(offset/64)*64+20]^=1;
        return true;
    }
};

inline ace68gt::Report GtVersion(unsigned scenario) {
    const unsigned version=scenario<4?0x0113:scenario==5?0x117a:scenario==8?0x0114:0x0116;
    ace68gt::Report reply{};
    reply[0]=0xaa;reply[1]=3;
    reply[4]=static_cast<std::uint8_t>(version==0x0116?27:20+scenario%3);
    reply[8]=static_cast<std::uint8_t>(version);reply[9]=static_cast<std::uint8_t>(version>>8);
    // Log 48 supplies the length and version. Unobserved build metadata is synthetic.
    if(version!=0x0116)std::fill_n(reply.begin()+10,4,std::uint8_t{0xff});
    reply[15]=version==0x117a?'J':version==0x0116?'X':'F';
    reply[3]=jet75::Checksum(reply);
    if(scenario==12)reply[3]^=1;
    return reply;
}
inline bool GtScenario(unsigned scenario) {
    using ace68gt::Mode;
    GtProfile io;
    auto readBase=[&](auto& value){return io.ReadBase(value);};
    auto readSettings=[&](auto& value){return io.ReadSettings(value);};
    auto write=[&](const auto& q){return io.Write(q);};
    if(scenario==1)io.base={1,0,0,2,0,0,0xaa,0xbb};
    if(scenario==2)io.settings[7]=8; // Leave an already enabled profile alone.
    if(scenario==3){io.base[0]=255;io.base[2]=255;} // Same fallback as the firmware.
    if(scenario==6)io.settings[0]=1;
    if(scenario==7)io.base[6]=0;
    if(scenario==9)io.stale=true;
    if(scenario==10)io.badRead=true;
    if(scenario==11)return !ace68gt::IsControl(2,1,0,65,65) && !io.writes;
    if(scenario==14)io.unexpectedWrite=true;
    const auto info=GtVersion(scenario);
    const bool infoOk=ace68gt::InfoReply(info);
    if(infoOk!=(scenario!=12) || !ace68gt::IsControl(1,1,0,65,65))return false;
    const auto writer=ace68gt::WriterPolicy(info);
    if(scenario<6 && writer!=ace68gt::Writer::Reviewed)return false;
    if(!infoOk && writer!=ace68gt::Writer::Unavailable)return false;
    ace68gt::Base base{};
    bool wrote=false;
    const auto mode=infoOk?ace68gt::Activate(writer!=ace68gt::Writer::Unavailable,scenario!=13,base,wrote,
        readBase,readSettings,write):Mode::ProbeFailed;
    constexpr Mode expected[]={Mode::Verified,Mode::Verified,Mode::AlreadySet,Mode::Verified,Mode::Verified,
        Mode::Verified,Mode::RebootArmed,Mode::ProfileInvalid,Mode::UnreviewedWriter,Mode::Stale,Mode::ProbeFailed,
        Mode::ProbeFailed,Mode::ProbeFailed,Mode::AttemptSpent,Mode::Uncertain};
    if(mode!=expected[scenario])return false;
    if(scenario==14)return wrote && io.writes==1;
    if(scenario>=6)return !wrote && !io.writes;
    const auto* model=jet75::FindModel(0x3837,0x3007);
    if(!model || model->keyCount!=67 ||
       !layout_identity::Token(model->layoutProtocol,model->layoutProduct))return false;
    ace68gt::Travel travel;
    const auto allowed=jet75::Allowed(*model);
    ace68gt::Report report{};
    report[0]=0xa0;report[1]=0x10;report[3]=4;report[7]=100;report[14]=1;report[15]=0x55;
    jet75::Sample sample{};
    if(!travel.Consume(report,allowed,sample) || sample.hid!=4 || sample.milli!=293)return false;
    report[3]=26;report[7]=200;
    if(!travel.Consume(report,allowed,sample) || travel.active!=2 || travel.peak!=2)return false;
    report[3]=4;report[7]=0;
    if(!travel.Consume(report,allowed,sample) || travel.active!=1 || travel.releases!=1 || !travel.values[26])return false;
    if(scenario==2)return !wrote && !io.writes && (io.settings[7]&8);
    if(!wrote || io.writes!=1 || ace68gt::SetFlag(base,false,readBase,readSettings,write)!=Mode::Verified)return false;
    const unsigned offset=scenario==1?2*64+7:7;
    return io.writes==2 && !(io.settings[offset]&8);
}
inline int Ace68Gt() {
    unsigned passed=0,negatives=0;
    for(unsigned scenario=0;scenario<15;++scenario)if(GtScenario(scenario)){
        if(scenario<6)++passed;else ++negatives;
    }
    const bool ok=passed==6 && negatives==9;
    wprintf(L"ACE68GT_SELF_TEST=%ls scenarios=%u negatives=%u physical_channels=67 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0\n",
        ok?L"PASS":L"FAIL",passed,negatives);
    return ok?0:95;
}

struct Ace60Fixture {
    ace60::Base base{0,4,0,1,2,3,0,0};
    ace60::Settings settings{};
    unsigned scenario=0, reads=0, writes=0;
    bool Cancelled() const {return scenario==12;}
    bool ReadBase(ace60::Base& result) {
        result=base;
        if(scenario==9 && reads++)result[0]=1;
        return scenario!=10;
    }
    bool ReadSettings(ace60::Settings& result) {result=settings;return true;}
    void Write(const ace60::Report& request) {
        ++writes;
        if(scenario==13)return;
        settings[request[5]]=request[8];
    }
};
inline bool Ace60Scenario(unsigned n) {
    using namespace ace60;
    Ace60Fixture io;io.scenario=n;
    for(unsigned i=0;i<4;++i){io.settings[i*64+2]=0xaa;io.settings[i*64+3]=0xbb;}
    io.settings[8]=0x56;
    if(n==1)io.base={1,1,2,3,2,0,0x23,0x67};
    if(n==2)io.settings[7]=8;
    if(n==6)io.settings[0]=1;
    if(n==7)io.settings[2]=0;
    if(n==8)io.base={4,6,0,1,2,3,0,0};
    const auto model=jet75::FindModel(Vid,Pid);
    if(!model || !model->Ace60() || model->keyCount!=60 ||
        layout_identity::Token(model->layoutProtocol,model->layoutProduct)!=
        layout_identity::Token("mchose-ace60","ACE60PRO-41E4-2103"))return false;
    if(!IsControl(Vid,Pid,1,0,65,65))return false;
    if(n==14)return !IsControl(Vid,0x2103,1,0,65,65) && !IsControl(Vid,0x2102,1,0,65,65);
    if(n==15)return !IsControl(Vid,Pid,1,6,65,65) && !IsControl(Vid,Pid,1,0,64,64);
    Report info{};info[0]=0xaa;info[1]=3;info[4]=22;info[8]=n==3?0x32:0x20;info[9]=1;
    constexpr char build[]="Jan 10 2026,14:58:22";
    std::copy_n(build,sizeof(build)-1,info.begin()+10);
    if(n==4)info[10]='X';
    info[3]=jet75::Checksum(info);
    if(n==5)++info[3];
    ModeLease lease;bool attempted=n==11;
    const auto mode=lease.Activate(io,info,attempted);
    constexpr Mode expected[]={Mode::Verified,Mode::Verified,Mode::AlreadyEnabled,Mode::UnreviewedWriter,
        Mode::UnreviewedWriter,Mode::UnreviewedWriter,Mode::ResetArmed,Mode::InvalidProfile,Mode::InvalidProfile,
        Mode::ProfileRace,Mode::ProbeFailed,Mode::AttemptSpent,Mode::Cancelled,Mode::WriteUnverified};
    if(mode!=expected[n])return false;
    if(n>=6)return io.writes==(n==13?1u:0u);
    const auto allowed=jet75::Allowed(*model);
    Travel travel;
    Report packet{};packet[0]=0xa0;packet[1]=0x10;packet[3]=26;packet[15]=170;
    jet75::Sample sample{};
    if(!travel.Consume(packet,allowed,sample) || sample.hid!=26 || sample.milli!=0)return false;
    packet[7]=85;
    if(!travel.Consume(packet,allowed,sample) || sample.milli!=500)return false;
    packet[1]=0xf0;packet[2]=0xff;packet[3]=1;packet[7]=170;
    if(!travel.Consume(packet,allowed,sample) || sample.hid!=Fn || travel.peak!=2)return false;
    packet[1]=0x10;packet[2]=0;packet[3]=26;packet[7]=0;
    if(!travel.Consume(packet,allowed,sample) || travel.active!=1 || travel.releases!=1)return false;
    packet[15]=0;
    if(travel.Consume(packet,allowed,sample) || travel.rejected!=1 || travel.active!=1)return false;
    if(n==1){io.base={0,4,0,1,2,3,0,0};io.settings[72]=0x99;}
    const auto restore=lease.Restore(io);
    if(n>=2)return restore==Mode::NoOwnedWrite && !io.writes && bool(io.settings[7]&8)==(n==2);
    return restore==Mode::Verified && io.writes==2 && !(io.settings[(n==1?2:0)*64+7]&8) &&
        io.settings[8]==0x56 && (n!=1 || io.settings[72]==0x99);
}
inline int Ace60() {
    unsigned passed=0,negatives=0;
    for(unsigned scenario=0;scenario<16;++scenario)if(Ace60Scenario(scenario)){
        if(scenario<6)++passed;else ++negatives;
    }else wprintf(L"Ace60 scenario %u failed\n",scenario);
    const bool ok=passed==6 && negatives==10;
    wprintf(L"ACE60_SELF_TEST=%ls scenarios=%u negatives=%u physical_channels=61 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0\n",
        ok?L"PASS":L"FAIL",passed,negatives);
    return ok?0:96;
}

struct M30Fixture {
    furycube_m30::Base base{0,4,0xaa,0xbb};
    jet75::Settings settings{};
    unsigned baseReads=0,writes=0;
    bool unavailable=false,race=false,stopped=false,ignoreWrite=false,unexpectedCommand=false;
    bool ReadBase(furycube_m30::Base& value) {
        value=base;
        if(++baseReads==2 && race)value[0]=1;
        return !unavailable;
    }
    bool ReadSettings(jet75::Settings& value) {value=settings;return !unavailable;}
    bool Cancelled()const{return stopped;}
    void Write(const jet75::Report& request) {
        ++writes;
        if(request!=jet75::FlagWrite(0,settings[7],!(settings[7]&8))){unexpectedCommand=true;return;}
        if(!ignoreWrite)settings[7]=request[8];
    }
};

inline bool M30Preset() {
    using namespace furycube_m30;
    const auto* model=jet75::FindModel(Vid,Pid);
    if(!model || !model->FuryCubeM30() || model->keyCount+1!=std::size(Slots))return false;
    const auto token=layout_identity::Token(model->layoutProtocol,model->layoutProduct);
    const auto* name=layout_identity::Match(token);
    if(!token || !name || std::wstring_view(name)!=L"FuryCube M30HE Keypad")return false;
    if(layout_identity::Token(model->layoutProtocol,"M30HE-19F5-FF8B"))return false;
    for(int i=0;i<KeyboardLayout_GetPresetCount();++i){
        if(std::wstring_view(KeyboardLayout_GetPresetName(i))!=name)continue;
        std::vector<KeyDef> keys;
        std::vector<std::wstring> labels;
        if(!KeyboardLayout_GetPresetSnapshot(i,keys,labels,nullptr,nullptr) || keys.size()!=std::size(Slots))return false;
        for(const auto hid:Slots)
            if(std::count_if(keys.begin(),keys.end(),[hid](const KeyDef& key){return key.hid==hid;})!=1)return false;
        return true;
    }
    return false;
}

inline bool M30Scenario(unsigned n) {
    using namespace furycube_m30;
    if(!IsControl(Vid,Pid,1,1,0,65,65))return false;
    if(n==4)return !IsControl(Vid,0xff8b,1,1,0,65,65) && !IsControl(0x0c45,0x652f,1,1,0,65,65);
    if(n==5)return !IsControl(Vid,Pid,2,1,0,65,65) && !IsControl(Vid,Pid,1,1,0,64,65);
    M30Fixture io;
    for(unsigned i=0;i<io.settings.size();++i)io.settings[i]=static_cast<std::uint8_t>(i*17+2);
    io.settings[2]=0xaa;io.settings[3]=0xbb;io.settings[7]=n==2?12:4;
    if(n==3)io.base={0,0,0,0}; // The separate settings record still has its stock marker.
    if(n==8)io.base[0]=1;
    if(n==9)io.settings[3]=0;
    if(n==10)io.settings[0]|=1;
    io.race=n==11;io.unavailable=n==12;io.stopped=n==13;io.ignoreWrite=n==15;
    bool attempted=n==14;
    auto expectedSettings=io.settings;
    Report info{0xaa,3,0,0,22,0,0,0,0x11,0x01};
    constexpr char stamp[]="Nov 24 2025,11:42:21";
    std::copy_n(stamp,sizeof(stamp)-1,info.begin()+10);
    if(n==6)info[10]='X';
    info[3]=jet75::Checksum(info);
    if(n==7)++info[3];
    Lease lease;
    const auto mode=lease.Activate(io,info,attempted);
    constexpr Result expected[]{Result::Verified,Result::Verified,Result::AlreadyEnabled,Result::Verified,
        Result::UnknownBuild,Result::UnknownBuild,Result::UnknownBuild,Result::UnknownBuild,Result::OtherProfile,
        Result::InvalidSettings,Result::ResetArmed,Result::ProfileChanged,Result::Unreadable,Result::Cancelled,
        Result::AttemptSpent,Result::WriteUnverified};
    if(mode!=expected[n] || io.unexpectedCommand)return false;
    if(n>=6){
        if(n==15)return io.writes==1 && lease.owned && lease.Restore(io)==Result::AlreadyRestored;
        return !io.writes && !lease.owned && io.settings==expectedSettings;
    }

    Travel travel;
    if(n==1){travel.limits[9]=static_cast<std::uint16_t>(Limit(1));travel.limits[14]=static_cast<std::uint16_t>(Limit(2));}
    Report packet{0xa0,0x10,0,26};
    // These bytes are measurement/descriptor metadata, including zero or unknown values.
    packet[14]=n==1?0xff:0;packet[15]=0;
    jet75::Sample sample{};
    if(!travel.Consume(packet,sample) || sample.hid!=26 || sample.milli)return false;
    packet[7]=127;
    if(!travel.Consume(packet,sample) || sample.milli!=(n==1?372:339))return false;
    packet[3]=4;packet[7]=210;
    if(!travel.Consume(packet,sample) || sample.hid!=4 || travel.peak!=2)return false;
    packet[3]=26;packet[7]=0;
    if(!travel.Consume(packet,sample) || travel.active!=1 || travel.releases!=1)return false;
    packet[3]=4;
    if(!travel.Consume(packet,sample) || travel.active || travel.releases!=2)return false;
    packet[1]=0xf0;packet[2]=0xff;packet[3]=1;packet[6]=1;packet[7]=119;
    if(!travel.Consume(packet,sample) || sample.hid!=Fn || sample.milli!=1000)return false;
    packet[6]=2;
    if(travel.Consume(packet,sample) || travel.rejected!=1)return false;
    if(n==3){io.base[0]=2;io.settings[71]=0x32;expectedSettings[71]=0x32;}
    const auto restored=lease.Restore(io);
    return io.settings==expectedSettings && !io.unexpectedCommand &&
        (n==2 ? !io.writes && restored==Result::NoOwnedWrite : io.writes==2 && restored==Result::Verified);
}

inline int FuryCubeM30() {
    unsigned scenarios=0,negatives=0;
    for(unsigned n=0;n<16;++n){
        if(M30Scenario(n)){if(n<4)++scenarios;else ++negatives;}
        else wprintf(L"M30 HE scenario %u failed\n",n);
    }
    const bool layout=M30Preset();
    const bool ok=scenarios==4 && negatives==12 && layout;
    wprintf(L"FURYCUBE_M30HE_SELF_TEST=%ls scenarios=%u negatives=%u physical_channels=29 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout=%u hardware_opened=0\n",
        ok?L"PASS":L"FAIL",scenarios,negatives,layout?1u:0u);
    return ok?0:97;
}

struct Nano68Fixture {
    jet75::Settings settings{};
    unsigned writes=0;
    bool unreadable=false, cancelled=false, unverified=false, wrongWrite=false;

    bool ReadSettings(jet75::Settings& result, bool) {
        result=settings;
        return !unreadable;
    }
    bool Cancelled() const { return cancelled; }
    void Write(const jet75::Report& request) {
        ++writes;
        wrongWrite |= request!=jet75::FlagWrite(0,settings[7],!(settings[7]&8));
        if(!unverified)settings[7]=request[8];
    }
};

inline bool Nano68Layout() {
    using namespace madlions_nano68;
    const auto* model=jet75::FindModel(Vid,Pid);
    if(!model || !model->Nano68Pro() || model->keyCount+1!=Channels)return false;
    const auto token=layout_identity::Token(model->layoutProtocol,model->layoutProduct);
    const auto* name=layout_identity::Match(token);
    if(!token || !name || std::wstring_view(name)!=L"MADLIONS NANO68 Pro ANSI" ||
       layout_identity::Token(model->layoutProtocol,"NANO68PRO-373B-106B"))return false;
    for(int i=0;i<KeyboardLayout_GetPresetCount();++i){
        if(std::wstring_view(KeyboardLayout_GetPresetName(i))!=name)continue;
        std::vector<KeyDef> keys;
        std::vector<std::wstring> labels;
        if(!KeyboardLayout_GetPresetSnapshot(i,keys,labels,nullptr,nullptr) || keys.size()!=Channels)return false;
        for(const auto& key:keys){
            if(key.hid!=Fn && !std::binary_search(std::begin(Keys),std::end(Keys),key.hid))return false;
        }
        return std::count_if(keys.begin(),keys.end(),[](const auto& key){return key.hid==Fn;})==1;
    }
    return false;
}

inline bool Nano68Scenario(unsigned n, bool firmware110 = false) {
    using namespace madlions_nano68;
    if(!IsControl(Vid,Pid,1,0,65,65,0))return false;
    if(n==3)return !IsControl(Vid,0x106b,1,0,65,65,0) && !IsControl(Vid,0x202e,1,0,65,65,0);
    if(n==4)return !IsControl(Vid,Pid,1,6,65,65,0) && !IsControl(Vid,Pid,1,0,64,65,0) &&
        !IsControl(Vid,Pid,1,0,65,65,65);
    Nano68Fixture io;
    for(unsigned i=0;i<io.settings.size();++i)io.settings[i]=static_cast<std::uint8_t>(2+i*17);
    io.settings[2]=0xaa;
    io.settings[3]=n==7?0:0xbb;
    io.settings[7]=n==1?0x8b:0x83;
    if(n==8)io.settings[0]|=1;
    io.unreadable=n==9;
    io.cancelled=n==10;
    io.unverified=n==12;
    auto original=io.settings;
    bool attempted=n==11;
    auto info=Report{0xaa,3,0,0,22,0,0,0,0x08,0x01};
    if(firmware110){
        // Reply fields from the official 1.10 firmware replay.
        info[8]=0x10;
        std::memcpy(info.data()+10,"Apr  8 2025,15:17:01",20);
    }else{
        std::copy(std::begin(BuildStamp),std::end(BuildStamp),info.begin()+10);
    }
    if(n==5)++info[10];
    info[3]=jet75::Checksum(info);
    if(n==6)++info[3];
    Lease lease;
    const auto result=lease.Activate(io,info,attempted);
    constexpr Result expected[]{Result::Verified,Result::AlreadyEnabled,Result::Verified,
        Result::Unreviewed,Result::Unreviewed,Result::Unreviewed,Result::Unreviewed,
        Result::InvalidSettings,Result::ResetArmed,Result::Unreadable,Result::Cancelled,
        Result::AttemptSpent,Result::UnverifiedWrite};
    if(result!=expected[n] || io.wrongWrite)return false;
    if(n>=5){
        if(n==12)return lease.owned && io.writes==1 && lease.Restore(io)==Result::AlreadyRestored;
        return !lease.owned && !io.writes && io.settings==original;
    }

    Travel travel;
    // Reconstructed from the firmware replay. W and A have distinct physical IDs.
    jet75::Sample sample{};
    Report packet{0xa0,0x10,0,26,0,0,0,0};
    packet[14]=1;
    packet[15]=94;
    if(!travel.Consume(packet,sample) || sample.hid!=26 || sample.milli)return false;
    packet[7]=105;
    if(!travel.Consume(packet,sample) || sample.milli!=300)return false;
    packet[3]=4;packet[7]=201;
    if(!travel.Consume(packet,sample) || sample.hid!=4 || travel.peak!=2)return false;
    packet[3]=26;packet[7]=0;
    if(!travel.Consume(packet,sample) || travel.held!=1 || travel.releases!=1)return false;
    packet[3]=4;
    if(!travel.Consume(packet,sample) || travel.held || travel.releases!=2)return false;
    packet[2]=4;packet[3]=0;packet[7]=172;
    if(!travel.Consume(packet,sample) || sample.hid!=226)return false;
    packet[2]=3;
    if(travel.Consume(packet,sample) || travel.rejected!=1)return false;
    packet[1]=0xf0;packet[2]=0xff;packet[3]=1;
    packet[6]=1;packet[7]=94;
    if(!travel.Consume(packet,sample) || sample.hid!=Fn || sample.milli!=1000)return false;
    packet[7]=95;
    if(travel.Consume(packet,sample) || travel.rejected!=2)return false;
    if(n==2){
        // Internal lighting changes made after the initial write must survive cleanup.
        io.settings[9]=original[9]=73;
    }
    const auto restored=lease.Restore(io);
    return io.settings==original && !io.wrongWrite &&
        (n==1 ? !io.writes && restored==Result::NoOwnedWrite : io.writes==2 && restored==Result::Verified);
}

inline bool Nano68SharedQuery(unsigned n, bool firmware110) {
    using namespace madlions_nano68;
    // This transport deliberately offers no settings-write operation.
    struct Queries {
        Report info{};
        jet75::Settings settings{};
        bool infoOk=true,settingsOk=true;
        unsigned reads=0;
        bool ReadInfo(Report& out){out=info;return infoOk;}
        bool ReadSettingsHeader(jet75::Settings& out){++reads;out=settings;return settingsOk;}
    } io;
    io.info={0xaa,3,0,0,22,0,0,0,0x08,0x01};
    if(firmware110){
        io.info[8]=0x10;
        std::memcpy(io.info.data()+10,"Apr  8 2025,15:17:01",20);
    }else{
        std::copy(std::begin(BuildStamp),std::end(BuildStamp),io.info.begin()+10);
    }
    if(n==4)++io.info[10];
    io.info[3]=jet75::Checksum(io.info);
    if(n==5)++io.info[3];
    io.infoOk=n!=3;
    io.settingsOk=n!=2;
    io.settings[2]=0xaa;
    io.settings[3]=n==6?0:0xbb;
    io.settings[FlagOffset]=n==0?DebugBit:0;
    constexpr SharedState expected[]{SharedState::StreamOn,SharedState::StreamOff,
        SharedState::SettingsUnavailable,SharedState::InfoUnavailable,SharedState::Unreviewed,
        SharedState::InfoUnavailable,SharedState::InvalidSettings};
    const auto inspected=InspectShared(io);
    return inspected.state==expected[n] && io.reads==(n<3 || n==6?1u:0u) &&
        inspected.version==(n==3 || n==5?0u:firmware110?Version110:Version);
}

inline int MadlionsNano68() {
    unsigned scenarios=0,negatives=0;
    for(unsigned n=0;n<13;++n){
        if(Nano68Scenario(n)){if(n<3)++scenarios;else ++negatives;}
        else wprintf(L"Nano 68 Pro scenario %u failed\n",n);
    }
    for(const unsigned n:{0u,1u,5u}){
        if(Nano68Scenario(n,true)){if(n<3)++scenarios;else ++negatives;}
        else wprintf(L"Nano 68 Pro 1.10 scenario %u failed\n",n);
    }
    const bool layout=Nano68Layout();
    unsigned sharedQueries=0;
    for(const bool firmware110:{false,true}){
        for(unsigned n=0;n<7;++n){
            if(Nano68SharedQuery(n,firmware110))++sharedQueries;
            else wprintf(L"Nano 68 Pro shared query version 1.%02u case %u failed\n",firmware110?10u:8u,n);
        }
    }
    const bool sharedReader=MchoseJet75_TestNanoSharedRead();
    const bool writerAccess=MchoseJet75_TestNanoWriterAccess();
    const bool ok=scenarios==5 && negatives==11 && sharedQueries==14 && sharedReader && writerAccess && layout;
    wprintf(L"MADLIONS_NANO68_SELF_TEST=%ls scenarios=%u negatives=%u physical_channels=68 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout=%u shared_queries=%u shared_reader=%u writer_access=%u hardware_opened=0\n",
        ok?L"PASS":L"FAIL",scenarios,negatives,layout?1u:0u,sharedQueries,sharedReader?1u:0u,writerAccess?1u:0u);
    return ok?0:98;
}

}
