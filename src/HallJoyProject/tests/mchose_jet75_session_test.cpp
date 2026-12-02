// Production worker session with a fake Jet 75 II transport; no USB access.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <array>
#include <vector>
#include <cassert>
#include <cstdio>
#include <cstring>
static std::array<unsigned char,64> req{};
static std::array<unsigned char,256> settings{};
static std::array<unsigned char,6> base{0,1,0,0,0,0};
static bool pending=false,rebooting=false;static unsigned writes=0,stream=0,scenario=0;
static bool queuedM30=false;
static DWORD openError=ERROR_SUCCESS,sharedRwError=ERROR_SUCCESS,sharedRoError=ERROR_SUCCESS;
static unsigned exclusiveOpens=0,sharedRwOpens=0,sharedRoOpens=0;
static DWORD shareReadError=ERROR_SUCCESS,secondWriterError=ERROR_SHARING_VIOLATION;
static unsigned shareReadOpens=0,secondWriterProbes=0;
static DWORD openedAccess=0,openedShare=0;
static unsigned controlRequests=0,anomalies=0;
static char nanoAccessEvidence[240]{},nanoWriterEvidence[240]{};
static bool nanoFirmware110=false;
void StreamStep(unsigned char*);void StopTest();
static HANDLE FakeCreate(LPCWSTR,DWORD access,DWORD share,LPSECURITY_ATTRIBUTES,DWORD,DWORD,HANDLE){
    if(access){
        DWORD error=ERROR_SUCCESS;
        if(!share){
            ++exclusiveOpens;
            error=openError;
        }else if(share==FILE_SHARE_READ){
            assert(access==(GENERIC_READ|GENERIC_WRITE));
            ++shareReadOpens;
            error=shareReadError;
        }else{
            assert(share==(FILE_SHARE_READ|FILE_SHARE_WRITE));
            if(access==GENERIC_WRITE){
                ++secondWriterProbes;
                error=secondWriterError;
            }else if(access==GENERIC_READ){
                ++sharedRoOpens;
                error=sharedRoError;
            }else{
                assert(access==(GENERIC_READ|GENERIC_WRITE));
                ++sharedRwOpens;
                error=sharedRwError;
            }
        }
        if(error){
            SetLastError(error);
            return INVALID_HANDLE_VALUE;
        }
        openedAccess=access;
        openedShare=share;
    }
    return CreateEventW(nullptr,TRUE,FALSE,nullptr);
}
static BOOL FakeWrite(HANDLE,LPCVOID buf,DWORD n,LPDWORD,LPOVERLAPPED o){
    ++controlRequests;
    assert(n==65);const auto* p=static_cast<const unsigned char*>(buf);assert(p[0]==0);
    std::memcpy(req.data(),p+1,64);o->InternalHigh=n;pending=true;
    if(scenario>=24 && openedShare==(FILE_SHARE_READ|FILE_SHARE_WRITE)){
        assert(openedAccess==(GENERIC_READ|GENERIC_WRITE));
        assert(req[1]==3 || (req[1]==5 && req[4]==8 && req[5]==0));
    }
    assert(req[1]==3 || req[1]==4 || req[1]==5 || req[1]==6 || (scenario>=20 && req[1]==0xa0));
    if(req[1]==6){
        ++writes;assert(req[4]==1 && req[5]==(scenario==15?2*64+7:7) && req[6]==0);
        if((scenario==8 || (scenario==23 && writes==2)) && !(req[8]&8)){
            pending=false;SetLastError(ERROR_DEVICE_NOT_CONNECTED);return FALSE;
        }
        settings[req[5]]=req[8];
        if((settings[0]&1) && scenario!=14){pending=false;rebooting=true;} // the keyboard reboots: no reply, no reports
        if(scenario==7 && (req[8]&8))StopTest();
    }
    return TRUE;
}
static BOOL FakeResult(HANDLE,LPOVERLAPPED o,LPDWORD n,BOOL){*n=static_cast<DWORD>(o->InternalHigh);return TRUE;}
static BOOL FakeRead(HANDLE,LPVOID buf,DWORD n,LPDWORD,LPOVERLAPPED o){
    assert(n==65);auto* wire=static_cast<unsigned char*>(buf);std::memset(wire,0,n);o->InternalHigh=n;auto* p=wire+1;
    if(!pending){if(!rebooting)StreamStep(p);if(!p[0]){SetLastError(WAIT_TIMEOUT);return FALSE;}return TRUE;}
    if(scenario>=20 && scenario<24 && req[1]==5 && writes==1 && !queuedM30){
        queuedM30=true;p[0]=0xa0;p[1]=16;p[3]=26;p[7]=127;return TRUE;
    }
    pending=false;std::memcpy(p,req.data(),64);p[0]=0xaa;
    if(req[1]==3 && scenario==13){p[8]=0x21;p[9]=1;std::memcpy(p+10,"Nov  8 2025,15:59:23",20);}
    else if(req[1]==3 && scenario>=24){
        p[4]=22;p[8]=nanoFirmware110?0x10:0x08;p[9]=1;
        const char* stamp=nanoFirmware110?"Apr  8 2025,15:17:01":"Nov  8 2024,17:33:10";
        std::memcpy(p+10,stamp,20);
        if(scenario==29)++p[10];
    }
    else if(req[1]==3 && scenario>=20){
        p[4]=22;p[8]=scenario==21?0x12:0x11;p[9]=1;
        std::memcpy(p+10,"Nov 24 2025,11:42:21",20);
    }
    else if(req[1]==3 && scenario>=17){
        p[8]=scenario==18?0x32:0x20;p[9]=1;std::memcpy(p+10,"Jan 10 2026,14:58:22",20);
    }
    else if(req[1]==3){p[8]=0x16;p[9]=scenario==11?2:1;std::memcpy(p+10,"Aug 28 2025,10:45:06",20);}
    if(req[1]==4)for(unsigned i=0;i<req[4];++i)p[8+i]=req[5]+i<6?base[req[5]+i]:0;
    if(req[1]==5)for(unsigned i=0;i<req[4];++i)p[8+i]=settings[req[5]+i];
    if(req[1]==0xa0){
        const unsigned offset=req[5] | (req[6]<<8);
        for(unsigned i=0;i<req[4];++i)p[8+i]=(offset+i)==72?1:0; // W switch type 1
    }
    unsigned sum=p[4];for(unsigned i=5;i<8u+p[4];++i)sum+=p[i];p[3]=static_cast<unsigned char>(sum);
    if(req[1]==6 && scenario==4 && (req[8]&8))p[0]=0xab; // write happened, acknowledgement lost/rejected
    if(req[1]==3 && scenario==2)p[0]=0xab;              // not the M HUB protocol: no admission
    if(req[1]==5 && scenario==12)p[8+2]=0;              // foreign settings layout (profile 0 magic)
    return TRUE;
}
#define CreateFileW FakeCreate
#define WriteFile FakeWrite
#define ReadFile FakeRead
#define GetOverlappedResult FakeResult
#include "../HallJoy/mchose_jet75_backend.cpp"
#undef CreateFileW
#undef WriteFile
#undef ReadFile
#undef GetOverlappedResult
void StreamStep(unsigned char* p){
    ++stream;
    if(scenario>=24){
        const bool passive=openedAccess==GENERIC_READ;
        if(passive)assert(g_nanoSharedListening.load() && !writes);
        if(scenario==31){
            assert(openedShare==FILE_SHARE_READ && openedAccess==(GENERIC_READ|GENERIC_WRITE) &&
                writes==1 && (settings[7]&8) && !g_nanoSharedListening.load());
        }
        if(scenario==28 || scenario>=32){assert(!Connected());StopTest();return;}
        p[0]=0xa0;p[1]=16;p[3]=26;p[14]=1;p[15]=94;
        if(stream==1){assert(!Connected());return;}
        if(scenario==29){assert(!Connected() && Get(26)==0);StopTest();return;}
        assert(Connected());
        if(stream==2){p[7]=105;return;}
        if(stream==3){assert(Get(26)==300);p[3]=4;p[7]=210;return;}
        if(stream==4){assert(Get(26)==300 && Get(4)==600);return;}
        if(stream==5){assert(Get(26)==0 && Get(4)==600);p[3]=4;return;}
        NativeAnalogBackendTelemetry t{};
        Telemetry(&t);
        assert(t.connected && !t.accessBusy && t.productId==0x106d && t.mappedKeys==68 && !t.activeKeys);
        assert(t.verifiedLayoutToken==halljoy::layout_identity::Token("madlions-nano68","NANO68PRO-373B-106D"));
        if(passive){p[0]=0xaa;p[1]=6;return;}
        p[0]=0;StopTest();return;
    }
    if(scenario>=20){
        assert(Connected());
        p[0]=0xa0;p[1]=16;
        if(stream==1){assert(Get(26)==372);p[3]=4;p[7]=210;return;}
        if(stream==2){assert(Get(26)==372 && Get(4)==560);p[3]=26;return;}
        if(stream==3){assert(Get(26)==0 && Get(4)==560);p[3]=4;return;}
        NativeAnalogBackendTelemetry t{};Telemetry(&t);
        assert(t.connected && t.productId==0xfb28 && t.mappedKeys==29 && t.activeKeys==0);
        assert(t.verifiedLayoutToken==halljoy::layout_identity::Token("furycube-m30","M30HE-19F5-FB28"));
        assert(Get(26)==0 && Get(4)==0);
        base[0]=2;p[0]=0xa1;p[2]=2;
        return;
    }
    if(scenario>=17){
        if(scenario==19){assert(!Connected());StopTest();return;}
        p[0]=0xa0;p[1]=16;p[3]=26;p[15]=170;
        if(stream==1){assert(!Connected());return;} // zero depth proves the real source
        assert(Connected());
        if(stream==2){p[7]=85;return;}
        if(stream==3){assert(Get(26)==500);p[1]=0xf0;p[2]=0xff;p[3]=1;p[7]=170;return;}
        if(stream==4){assert(Get(26)==500 && Get(halljoy::keycode::kFn)==1000);return;}
        assert(Get(26)==0 && Get(halljoy::keycode::kFn)==1000);
        NativeAnalogBackendTelemetry t{};Telemetry(&t);
        assert(t.connected && t.productId==0x2101 && t.mappedKeys==61 && t.activeKeys==1);
        assert(t.verifiedLayoutToken==halljoy::layout_identity::Token("mchose-ace60","ACE60-41E4-2101"));
        StopTest();return;
    }
    const bool waiting=stream==1 || (scenario==16 && stream==2);
    assert(Connected() != waiting);
    if(waiting)assert(!Owns(26) && Get(26)==0);
    if(scenario==16){
        // A key outside the reviewed set is ignored; the session and later keys continue.
        p[0]=0xa0;p[1]=16;p[14]=1;p[15]=0x55;
        if(stream==1){p[3]=0x48;p[7]=10;return;}
        if(stream==2){p[3]=26;return;} // recognized zero is the first valid sample
        assert(Connected() && Owns(26) && !Get(26) && !Owns(0x48));StopTest();return;
    }
    if(stream==1 && scenario==5){StopTest();return;}
    if(stream==1 && scenario==6){p[0]=0xa0;p[1]=16;p[3]=26;p[6]=0xff;return;}
    if(stream==1 && scenario==9){p[0]=0xa1;return;} // profile switched on the keyboard
    p[0]=0xa0;p[1]=16;p[3]=26;p[14]=1;p[15]=0x55;
    if(stream==1){p[6]=1;p[7]=0x55;Notify();} // unrelated device change mid-session
    if(stream==2)assert(Connected() && Get(26)==1000 && Owns(0xe5) && !Owns(0x48));
    if(stream==2 && scenario==13){
        // Ace68-II: its own key set, identity and layout token.
        assert(Owns(0x49) && Owns(0xe6) && !Owns(0x45) && !Owns(0x4a));
        NativeAnalogBackendTelemetry t{};Telemetry(&t);
        assert(t.connected && t.vendorId==0x41e4 && t.productId==0x2116 && t.mappedKeys==67);
        assert(!wcscmp(t.deviceName,L"MCHOSE Ace 68 (Ace68-II)"));
        assert(t.verifiedLayoutToken && t.verifiedLayoutToken==halljoy::layout_identity::Token("mchose-ace68","ACE68II-41E4-2116"));
    }
    if(stream==2 && scenario==0){
        NativeAnalogBackendTelemetry t{};Telemetry(&t);
        assert(t.productId==0x211a && t.mappedKeys==79 && !wcscmp(t.deviceName,L"MCHOSE Jet 75 II") && !Owns(0xe6));
    }
    if(stream==3){assert(Get(26)==0);StopTest();}
}
void StopTest(){g_stop.store(true);}
void InputTrace_Source(const char*,unsigned,unsigned,unsigned,unsigned,std::uint16_t) noexcept{}
void SupportLog_Event(const char*,std::uint64_t,SupportLogDetail) noexcept{}
void SupportLog_Evidence(const char* line,bool) noexcept{
    if(std::strstr(line,"evidence.nano68 access_probe "))
        std::snprintf(nanoAccessEvidence,sizeof(nanoAccessEvidence),"%s",line);
    if(std::strstr(line,"evidence.nano68 writer_access "))
        std::snprintf(nanoWriterEvidence,sizeof(nanoWriterEvidence),"%s",line);
}
namespace halljoy::keyboard_support {void ReportCommunicationAnomaly(unsigned) noexcept{++anomalies;}}
bool NativeAnalogRouting_Claim(std::uint16_t,std::uint16_t,const wchar_t*,NativeAnalogProtocol){return true;}
bool NativeAnalogRouting_IsClaimedBy(const wchar_t*,NativeAnalogProtocol){return false;}
bool NativeAnalogRouting_IsClaimed(const wchar_t*){return false;}
static void Reset(){
    pending=rebooting=queuedM30=false;writes=stream=0;base={0,1,0,0,0,0};
    for(unsigned i=0;i<256;++i)settings[i]=static_cast<unsigned char>(i*29+3);
    for(unsigned p=0;p<4;++p){settings[p*64+2]=0xaa;settings[p*64+3]=0xbb;}
    settings[0]&=0xfe;settings[7]=0;settings[8]=0x55;
}
int main(){
    // 0 pre-enabled, 1 auto, 2 protocol not answered, 3 normal stop, 4 lost enable ACK,
    // 5 stop before any report, 6 invalid analog, 7 stop during enable write,
    // 8 disconnect during cleanup, 9 profile switch report.
    for(scenario=0;scenario<10;++scenario){
        Reset();g_autoAttempted=false;settings[7]=scenario==0?8:0;
        g_stop.store(false);Candidate candidate{L"synthetic"};Run(candidate);
        assert(!Connected() && Get(26)==0 && settings[8]==0x55 && settings[2]==0xaa);
        if(scenario==0 || scenario==1 || scenario==3 || scenario==8)assert(stream==3); // survived the device change
        if(scenario==2)assert(writes==0);
        else if(scenario==0)assert(writes==1 && !(settings[7]&8));
        else {assert(writes==2);assert(bool(settings[7]&8)==(scenario==8));}
        if(scenario==1){
            // Recovery is allowed to read, never repeatedly cycle flash.
            pending=false;writes=stream=0;g_stop.store(false);Run(candidate);
            assert(writes==0 && !(settings[7]&8));
        }
    }
    {   // Reboot-on-write state: enable once, session ends; the reconnected session
        // finds the flag on, streams, and owns the cleanup (which reboots again).
        scenario=10;Reset();settings[0]|=1;g_autoAttempted=false;g_stop.store(false);
        Candidate candidate{L"synthetic"};Run(candidate);
        assert(writes==1 && (settings[7]&8) && stream==0);
        pending=rebooting=false;stream=0;g_stop.store(false);Run(candidate);
        assert(writes==2 && !(settings[7]&8) && stream==3);
    }
    {   // A later firmware version is admitted and works when the protocol is unchanged.
        scenario=11;Reset();g_autoAttempted=false;g_stop.store(false);
        Candidate candidate{L"synthetic"};Run(candidate);
        assert(writes==2 && !(settings[7]&8) && stream==3);
        // A firmware with a different settings layout is never written to.
        scenario=12;Reset();g_autoAttempted=false;g_stop.store(false);Run(candidate);
        assert(writes==0 && stream==0);
    }
    {   // Ace68-II (41E4:2116, stock 1.21): same transaction and lifecycle.
        scenario=13;Reset();g_autoAttempted=false;g_stop.store(false);
        Candidate candidate{L"synthetic",&halljoy::jet75::Models[1]};Run(candidate);
        assert(writes==2 && !(settings[7]&8) && stream==3 && settings[8]==0x55);
        g_model.store(&halljoy::jet75::Models[0]);
    }
    {   // Jet 75 I (older writer): the fresh-flash bit does not reboot it, so the
        // session verifies by readback and streams without a reconnect.
        scenario=14;Reset();settings[0]|=1;g_autoAttempted=false;g_stop.store(false);
        Candidate candidate{L"synthetic",halljoy::jet75::FindModel(0x41e4,0x2118)};Run(candidate);
        assert(writes==2 && !(settings[7]&8) && stream==3);
        g_model.store(&halljoy::jet75::Models[0]);
    }
    {   // Ace 60 Pro with a base the firmware accepts but the old strict check did not
        // (count 0, current 1 -> table[1] = profile 2): enabled on profile 2 and streams.
        scenario=15;Reset();base={1,0,0,2,0,0};g_autoAttempted=false;g_stop.store(false);
        for(unsigned p=0;p<4;++p)settings[p*64+7]=0;
        Candidate candidate{L"synthetic",halljoy::jet75::FindModel(0x41e4,0x2103)};Run(candidate);
        assert(writes==2 && !(settings[2*64+7]&8) && stream==3);
        // A base no firmware rule can resolve is never written to.
        scenario=15;Reset();base={0,1,7,0,0,0};g_autoAttempted=false;g_stop.store(false);
        Candidate older{L"synthetic",halljoy::jet75::FindModel(0x41e4,0x2118)};Run(older);
        assert(writes==0 && stream==0);
        g_model.store(&halljoy::jet75::Models[0]);
    }
    {   scenario=16;Reset();g_autoAttempted=false;g_stop.store(false);
        Candidate candidate{L"synthetic"};Run(candidate);
        assert(writes==2 && !(settings[7]&8) && stream==3);
    }
    {   Session session(Candidate{L"synthetic"});halljoy::jet75::Base value{};
        pending=false;assert(!session.ReadBase(value,true,GetTickCount64()));
        assert(GetLastError()==WAIT_TIMEOUT && !pending); }
    for(scenario=17;scenario<=19;++scenario){
        Reset();g_aceAttempted=false;g_stop.store(false);
        if(scenario==19)settings[0]|=1;
        Candidate candidate{L"synthetic",halljoy::jet75::FindModel(0x41e4,0x2101)};
        Run(candidate);
        assert(writes==(scenario==17?2u:0u) && stream==(scenario==19?1u:5u));
        assert(!(settings[7]&8) && !Connected() && Get(halljoy::keycode::kFn)==0);
    }
    puts("Ace60 lifecycle PASS: reviewed enable and restore, future-version live read, reset flag left alone, zero first sample, Fn, chord, release, layout token");
    for(scenario=20;scenario<=23;++scenario){
        Reset();g_stop.store(false);g_m30Attempted=false;g_m30RecoveryAttempted=false;g_m30PendingRestore.clear();
        base={static_cast<unsigned char>(scenario==22?1:0),4,0,0,0,0};
        const auto initial=settings;
        Candidate candidate{L"synthetic-m30",halljoy::jet75::FindModel(0x19f5,0xfb28)};
        Run(candidate);
        assert(!Connected() && Get(26)==0 && Get(4)==0);
        if(scenario==21 || scenario==22){assert(writes==0 && stream==0 && settings==initial);continue;}
        assert(writes==2 && stream==4);
        if(scenario==23){
            assert(settings[7]&8);
            Run(candidate);
            assert(writes==3 && g_m30RecoveryAttempted);
        }
        assert(settings==initial && g_m30PendingRestore.empty());
    }
    {   // Reconstruct the support log: exact M30 collection admitted, exclusive open denied.
        scenario=20;
        Reset();g_stop.store(false);g_m30Attempted=false;
        base={0,4,0xaa,0xbb,0,0};
        const Candidate candidate{L"synthetic-m30",halljoy::jet75::FindModel(0x19f5,0xfb28)};
        g_present.store(true);
        controlRequests=anomalies=0;
        for(const DWORD busy:{ERROR_SHARING_VIOLATION,ERROR_LOCK_VIOLATION}){
            openError=busy;
            Run(candidate);
            NativeAnalogBackendTelemetry t{};Telemetry(&t);
            assert(t.present && !t.connected && t.accessBusy && t.productId==0xfb28);
            assert(!controlRequests && !anomalies);
        }
        openError=ERROR_ACCESS_DENIED;
        Run(candidate);
        NativeAnalogBackendTelemetry denied{};Telemetry(&denied);
        assert(denied.present && !denied.connected && !denied.accessBusy);
        assert(!controlRequests && anomalies==1);
        openError=ERROR_SHARING_VIOLATION;
        Run(candidate);
        openError=ERROR_SUCCESS;
        Run(candidate);
        NativeAnalogBackendTelemetry unlocked{};Telemetry(&unlocked);
        assert(!unlocked.accessBusy && writes==2 && stream==4 && controlRequests>0);
        g_present.store(false);
    }
    for(const bool firmware110:{false,true}){
        nanoFirmware110=firmware110;
        for(scenario=24;scenario<=33;++scenario){
            Reset();g_stop.store(false);g_present.store(true);
            g_nanoAttempted=false;g_nanoRecoveryAttempted=false;g_nanoPendingRestore.clear();
            controlRequests=anomalies=exclusiveOpens=sharedRwOpens=sharedRoOpens=shareReadOpens=secondWriterProbes=0;
            nanoAccessEvidence[0]=nanoWriterEvidence[0]=0;
            openError=scenario==24?ERROR_SUCCESS:scenario==30?ERROR_ACCESS_DENIED:ERROR_SHARING_VIOLATION;
            shareReadError=scenario>=31?ERROR_SUCCESS:openError;
            secondWriterError=scenario==32?ERROR_SUCCESS:scenario==33?ERROR_ACCESS_DENIED:ERROR_SHARING_VIOLATION;
            sharedRwError=(scenario==25 || scenario==27 || scenario==30)?openError:ERROR_SUCCESS;
            sharedRoError=(scenario==25 || scenario==30)?openError:ERROR_SUCCESS;
            settings[7]=scenario==26?8:0;
            const auto initial=settings;
            const Candidate candidate{L"synthetic-nano",halljoy::jet75::FindModel(0x373b,0x106d)};
            Run(candidate);
            NativeAnalogBackendTelemetry t{};Telemetry(&t);
            assert(t.present && !t.connected && t.productId==0x106d && settings==initial);
            assert(!t.activeKeys && Get(26)==0 && !g_nanoSharedListening.load() && !anomalies);
            const bool canActivate=scenario==24 || scenario==31;
            assert(exclusiveOpens==1 && sharedRwOpens==(canActivate?0u:1u) &&
                sharedRoOpens==sharedRwOpens);
            assert(shareReadOpens==(scenario==24?0u:1u) && secondWriterProbes==(scenario>=31?1u:0u));
            if(scenario==31)assert(std::strstr(nanoWriterEvidence,"second_writer_error=32 write_owner=1"));
            if(scenario==32)assert(std::strstr(nanoWriterEvidence,"second_writer_error=0 write_owner=0"));
            if(scenario==33)assert(std::strstr(nanoWriterEvidence,"second_writer_error=5 write_owner=0"));
            if(canActivate){
                assert(writes==2 && stream==6 && !t.accessBusy && g_nanoPendingRestore.empty());
            }else{
                assert(!writes && t.accessBusy==(scenario!=30));
                const unsigned expectedRequests=scenario==26 || scenario==28 || scenario>=32?2:scenario==29?1:0;
                assert(controlRequests==expectedRequests);
                const char* expected=scenario==26?"settings=debug_flag_set":(scenario==28 || scenario>=32)?"settings=debug_flag_clear":
                    scenario==29?"settings=unreviewed_firmware":"settings=query_unavailable";
                assert(std::strstr(nanoAccessEvidence,expected));
                if(scenario==26 || scenario==28 || scenario==29)
                    assert(std::strstr(nanoAccessEvidence,nanoFirmware110?"firmware=0110":"firmware=0108"));
                if(scenario==25 || scenario==30){
                    const char* errors=scenario==25?"shared_rw_error=32 shared_ro_error=32":
                        "shared_rw_error=5 shared_ro_error=5";
                    assert(!stream && std::strstr(nanoAccessEvidence,errors));
                }
                if(scenario==27)assert(std::strstr(nanoAccessEvidence,"shared_rw_error=32 shared_ro_error=0"));
                if(scenario==26 || scenario==27)assert(stream==6);
            }
        }
    }
    openError=sharedRwError=sharedRoError=ERROR_SUCCESS;
    g_present.store(false);
    puts("Nano68 Pro session PASS: 1.08 and 1.10 activation and cleanup with exclusive or shared-reader access, competing-writer refusal, passive access, stored flag on and off, unreviewed firmware, independent true travel and neutral output, no shared settings writes");
    puts("M30 HE production session PASS: interleaved travel, switch scaling, simultaneous keys, independent releases, exact preset token, firmware and profile refusal, cleanup and reconnect recovery, busy open and automatic retry");
    puts("Jet75 lifecycle PASS: auto-enable, pre-enabled no redundant enable, normal/early stop cleanup, ambiguous enable cleanup, protocol not answered, newer firmware admitted, foreign layout not written, stream rejection, stop during write, disconnect, profile switch, reboot-on-write reconnect, no flash retry loop, Ace68-II model, older writer without reboot, Ace 60 Pro firmware base rule, unresolvable base not written, unknown key ignored");
}
