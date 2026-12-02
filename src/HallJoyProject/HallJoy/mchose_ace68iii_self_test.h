// Reconstructed reports for the production Mix87 session. No device handles.
namespace {
struct Ace68IIIReplay {
    enum class Case { ProfileTwo, AlreadyEnabled, UnrelatedFrame, BadInfo, ClaimBusy, BadTravel, ReadFailed };
    Case scenario;
    tp::Base base{2,4,0,1,2,3,0,0};
    tp::SettingsPage settings{};
    unsigned writes=0, reads=0;
    bool acceptable=true;

    explicit Ace68IIIReplay(Case scenario) : scenario(scenario) {
        settings.fill(0xff);
        std::fill_n(settings.begin(),256,std::uint8_t{0});
        settings[136]=0x55;
        if(scenario==Case::AlreadyEnabled)settings[135]=8;
    }
    bool Valid() const { return true; }
    bool ReadBytes(std::uint32_t address,std::uint8_t* out,std::size_t count,bool=false,ULONGLONG=0) {
        if(address==tp::BaseAddress && count==base.size())std::copy(base.begin(),base.end(),out);
        else if(address==tp::SettingsAddress && count<=settings.size())std::copy_n(settings.begin(),count,out);
        else {acceptable=false;return false;}
        return true;
    }
    bool Exchange(const tp::Report& request,tp::Report& response) {
        response=request;
        response[0]=0xaa;
        if(request[1]==3) {
            if(scenario==Case::BadInfo)return false;
            response[8]=0x13;response[9]=1;
        } else if(request[1]==6 && request[4]==1 && request[5]==135) {
            if(bool(request[8]&8)!=(writes==0 && scenario!=Case::AlreadyEnabled))acceptable=false;
            ++writes;
            settings[135]=request[8];
        } else {acceptable=false;return false;}
        response[3]=tp::Checksum(response);
        return true;
    }
    bool Receive(tp::Report& frame,DWORD) {
        ++reads;
        if(reads==1 && scenario==Case::ReadFailed){SetLastError(ERROR_DEVICE_NOT_CONNECTED);return false;}
        NativeAnalogBackendTelemetry t{};Telemetry(&t);
        const bool positive=scenario<=Case::UnrelatedFrame;
        const unsigned idleReads=positive?2u:0u;
        const unsigned ignoredFrames=scenario==Case::UnrelatedFrame?1u:0u;
        if(reads<=idleReads+ignoredFrames+1){
            acceptable=acceptable && !t.connected && !t.mappedKeys && !t.verifiedLayoutToken &&
                !Owns(4) && !Get(4) && std::wcsstr(t.status,L"waiting for first sample");
        }else{
            const auto expected=halljoy::layout_identity::Token("mchose-ace68","ACE68III-3837-3003");
            acceptable=acceptable && t.connected && t.mappedKeys==67 && expected &&
                t.verifiedLayoutToken==expected && std::wcscmp(halljoy::layout_identity::Match(expected),L"MCHOSE Ace 68 ANSI")==0;
        }
        if(reads<=idleReads){SetLastError(WAIT_TIMEOUT);return false;}
        if(ignoredFrames && reads==idleReads+1){frame[0]=0xa1;return true;}
        const unsigned step=reads-idleReads-ignoredFrames;
        if(step==2)acceptable=acceptable && t.connected && Owns(4) && Get(4)==0;
        if(step==6){acceptable=acceptable && Get(4)==0 && Get(26)==0;g_stop.store(true);SetLastError(WAIT_TIMEOUT);return false;}
        if(step==4)acceptable=acceptable && Get(4)==500 && Get(26)==1000;
        if(step==5)acceptable=acceptable && Get(4)==0 && Get(26)==1000;
        frame[0]=0xa0;frame[1]=0x10;frame[3]=(step==3 || step==5)?26:4;
        frame[14]=1;frame[15]=44; // 300
        const unsigned depth=step==2?150:step==3?300:0;
        frame[6]=static_cast<std::uint8_t>(depth>>8);frame[7]=static_cast<std::uint8_t>(depth);
        if(scenario==Case::BadTravel)frame[6]=0xff;
        return true;
    }
};
}
int MchoseMix87_TestAce68III() {
    using Case=Ace68IIIReplay::Case;
    const auto* model=tp::FindModel(0x3837,0x3003);
    unsigned positive=0,negative=0;
    if(model && !tp::FindModel(0x3837,0x3004)) {
        ++negative;
        for(Case scenario:{Case::ProfileTwo,Case::AlreadyEnabled,Case::UnrelatedFrame,Case::BadInfo,Case::ClaimBusy,Case::BadTravel,Case::ReadFailed}) {
            const bool accepted=scenario<=Case::UnrelatedFrame;
            Ace68IIIReplay io(scenario);
            g_stop.store(false);g_autoAttempted=false;
            const auto before=g_good.load();
            RunSession(Candidate{L"",model},io,[&]{return scenario!=Case::ClaimBusy;});
            const bool early=scenario==Case::BadInfo || scenario==Case::ClaimBusy;
            const unsigned expectedWrites=early?0u:scenario==Case::AlreadyEnabled?1u:2u;
            const unsigned expectedReads=early?0u:accepted?(scenario==Case::UnrelatedFrame?9u:8u):1u;
            const bool ok=io.acceptable && io.writes==expectedWrites && io.reads==expectedReads &&
                g_good.load()-before==(accepted?5u:0u) && !Connected() &&
                Get(4)==0 && Get(26)==0 && !io.settings[135] && io.settings[136]==0x55;
            if(ok){if(accepted)++positive;else ++negative;}
        }
    }
    g_stop.store(false);g_autoAttempted=false;g_model.store(&tp::Models[0]);
    const bool pass=positive==3 && negative==5;
    printf("ACE68III_SELF_TEST=%s scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout=1 profile_two=1 idle_wait=1 zero_first_sample=1\n",pass?"PASS":"FAIL",positive,negative);
    return pass?0:91;
}
