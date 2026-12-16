// Reconstructed replies exercise the production Gen3 polling loop.
namespace {
enum class Gen3Case { MissingRegion, MissingMappings, MappingRefreshRefused,
                      Firmware, FactoryLayout, Calibration, Ownership, SensorFrame };

bool Gen3ReplayCase(Gen3Case mode) {
    constexpr std::uint64_t now=1000;
    const auto token=halljoy::layout_identity::Token("steelseries-apex",tg::LayoutProduct(0));
    if(!token || !halljoy::layout_identity::Match(token))return false;
    Clear();
    g_stop.store(false);
    g_pid.store(tg::kPid);
    unsigned frames=0,mappingSweeps=0,claims=0;
    bool ok=true,sawRemap=false,sawFallback=false,sawRecoveredRemap=false;
    auto exchange=[&](const tp::Report& request,tp::Report& reply,unsigned filter=0) {
#if defined(HALLJOY_RUST_MAPPING)
        if(filter!=(request[1]==0xf3?1u:0u)){ok=false;return ExchangeResult::Failed;}
#else
        (void)filter;
#endif
        reply={};
        if(!tg::ReadOnlyRequest(request)){ok=false;return ExchangeResult::Failed;}
        reply[1]=request[1];
        if(request==tp::VersionRequest()){
            std::memcpy(reply.data()+3,mode==Gen3Case::Firmware?"1.19.8":"1.19.7",7);
        }else if(request==tg::LayoutRequest()){
            reply[3]=mode==Gen3Case::FactoryLayout?3:0;
        }else if(request==tg::RegionRequest()){
            if(mode==Gen3Case::MissingRegion)return ExchangeResult::ReadTimeout;
        }else if(request[1]==0xb6){
            ok=ok && g_connected.load();
            if(request[4]==tp::kMap[0])++mappingSweeps;
            if(mode==Gen3Case::MissingMappings)return ExchangeResult::ReadTimeout;
            if(mode==Gen3Case::MappingRefreshRefused && mappingSweeps==2){
                reply[2]=1;
                return ExchangeResult::Received;
            }
            reply[4]=request[3];
            for(unsigned i=0;i<request[3];++i){
                auto* entry=reply.data()+5+6*i;
                const auto hid=request[4+6*i];
                entry[0]=hid;
                entry[1]=0x51;
                entry[2]=static_cast<unsigned char>(hid==26?5:hid==4?7:hid);
            }
        }else if(request[2]==0x51){
            reply[3]=0x51;
            reply[5]=request[4];
            for(unsigned i=0;i<request[4];++i){
                auto* entry=reply.data()+6+5*i;
                entry[0]=request[5+5*i];
                entry[1]=mode==Gen3Case::Calibration?0xff:0x8c; // high 2700
                entry[2]=mode==Gen3Case::Calibration?0xff:0x0a;
                entry[3]=0xbc;entry[4]=0x02; // low 700
            }
        }else{
            if(request[4]==tp::kMap[0]){
                if(!frames){
                    ok=ok && !g_connected.load() && !g_last.load();
                }else{
                    const auto phase=frames%4;
                    const unsigned w=phase==2?500:0, a=phase==2 || phase==3?1000:0;
                    const bool ready=g_gen3RemapReady.load();
                    halljoy::native_layout::activeToken.store(token);
                    ok=ok && g_connected.load() && g_layoutToken.load()==token &&
                        g_values.Read(26,now).milli==w && g_values.Read(4,now).milli==a &&
                        halljoy::native_layout::Read(token).complete==ready &&
                        ActiveValues().Read(ready?5:26,now).milli==w &&
                        ActiveValues().Read(ready?7:4,now).milli==a;
                    if(ready){
                        sawRemap=true;
                        if(sawFallback)sawRecoveredRemap=true;
                    }else if(sawRemap){
                        sawFallback=true;
                    }
                }
                if(frames==50){g_stop.store(true);return ExchangeResult::Failed;}
                ++frames;
            }
            reply[3]=0x50;
            reply[4]=request[3];
            for(unsigned i=0;i<request[3];++i){
                auto* entry=reply.data()+5+3*i;
                const auto hid=request[4+3*i];
                const unsigned phase=frames%4;
                const unsigned value=mode==Gen3Case::SensorFrame?4096:
                    hid==26 && phase==2?1700:hid==4 && (phase==2 || phase==3)?2700:700;
                entry[0]=hid;
                entry[1]=static_cast<unsigned char>(value);
                entry[2]=static_cast<unsigned char>(value>>8);
            }
        }
        return ExchangeResult::Received;
    };
    RunGen3(exchange,[&]{++claims;return mode!=Gen3Case::Ownership;},[]{return now;},0);
    const bool active=g_connected.load();
    Clear();
    g_stop.store(false);
    ok=ok && !g_connected.load() && !g_values.Owns(4) && !g_gen3RemapReady.load() &&
        !halljoy::native_layout::Read(token).complete;
    if(mode<=Gen3Case::MappingRefreshRefused){
        return ok && active && frames==50 && claims==1 && mappingSweeps>=3 &&
            (sawRemap==(mode!=Gen3Case::MissingMappings)) &&
            (sawFallback==(mode==Gen3Case::MappingRefreshRefused)) &&
            (sawRecoveredRemap==(mode==Gen3Case::MappingRefreshRefused));
    }
    return ok && !active && !mappingSweeps &&
        claims==(mode==Gen3Case::Ownership?1u:0u) &&
        frames==(mode==Gen3Case::Ownership || mode==Gen3Case::SensorFrame?1u:0u);
}
}

int SteelSeriesApex_TestGen3() {
    HIDP_CAPS caps{};
    caps.UsagePage=0xffc0;caps.Usage=1;
    caps.InputReportByteLength=65;caps.OutputReportByteLength=65;caps.FeatureReportByteLength=645;
    if(!tg::Identity(tp::kVid,tg::kPid) || tg::Identity(tp::kVid,0x1644) || !AcceptCollection(tg::kPid,caps))
        return 1;
    caps.FeatureReportByteLength=643;
    if(AcceptCollection(tg::kPid,caps))return 2;
    for(unsigned index=0;index<=static_cast<unsigned>(Gen3Case::SensorFrame);++index)
        if(!Gen3ReplayCase(static_cast<Gen3Case>(index)))return static_cast<int>(10+index);
    std::puts("APEX_GEN3_USB_SELF_TEST=PASS scenarios=3 negatives=7 proof_to_subscribe=1 first_sample=1 "
              "multikey=1 release=1 cleanup=1 layout_auto=1 remap_fallback=1 hardware_opened=0");
    return 0;
}
