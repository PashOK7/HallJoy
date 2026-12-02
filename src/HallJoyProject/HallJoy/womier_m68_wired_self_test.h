#include "bindings.h"

// Isolated Windows control-transfer replay. Read-only identity, mapping, command
// ordering, physical publication and release use the ordinary wired implementation.
namespace {
enum class WomierCase {
  Factory, Canonical, Duplicate, Unbound, Sparse, Remap, Extra, Unknown, Missing, Partial, LegacyScale, DepthRecovery, DepthUnavailable, ReleaseTrace,
  OtherBoard, BadIdentity, BadScale, ControlOpen, InputOpen, ControlDenied, ControlClaim, InputClaim, Subscribe, Cancel
};
struct WomierReplay final : WiredHidReplay {
  WomierCase mode;
  mg::Report last{};
  mg::Matrix assignments;
  unsigned enabled=0,disabled=0,postIdentity=0;
  bool unexpected=false;
  halljoy::rongyuan::Values travel{};
  bool Log65() const {return mode==WomierCase::DepthRecovery || mode==WomierCase::DepthUnavailable || mode==WomierCase::ReleaseTrace;}
  WomierReplay(WomierCase scenario,const mg::Model& profile): mode(scenario),assignments(profile.matrix) {
    for(unsigned slot=0;slot<128;++slot){
      auto* entry=assignments.data()+4*slot;
      if(mode==WomierCase::Extra && !mg::Decode(entry)){entry[0]=0;entry[1]=0;entry[2]=4;entry[3]=0;}
      if(mode==WomierCase::Duplicate || mode==WomierCase::Unbound || mode==WomierCase::Sparse){
        entry[0]=entry[1]=entry[3]=0;
        entry[2]=mode==WomierCase::Duplicate || (mode==WomierCase::Sparse && slot==7)?4:0;
      }
    }
    if(mode==WomierCase::Remap)assignments[6]=4;
    if(mode==WomierCase::Unknown)assignments[4]=0x19;
  }
  bool Open(bool input) override {
    if(mode==(input?WomierCase::InputOpen:WomierCase::ControlOpen)){
      SetLastError(input?ERROR_LOCK_VIOLATION:ERROR_SHARING_VIOLATION);
      return false;
    }
    if(!input && mode==WomierCase::ControlDenied){SetLastError(ERROR_ACCESS_DENIED);return false;}
    return true;
  }
  bool Transfer(bool write,mg::Report& r) override {
    if(write){
      last=r;
      if(last[1]!=0x8f)++postIdentity;
      if(r[1]==0x1b){
        if(r[2])++enabled;else ++disabled;
        if(r!=mg::Request(0x1b,r[2]) || r[2]>1)unexpected=true;
        return !(r[2] && mode==WomierCase::Subscribe);
      }
      return true;
    }
    r={};
    switch(last[1]){
      case 0x8f:{
        const unsigned board=mode==WomierCase::OtherBoard?3692u:3719u;
        r[1]=mode==WomierCase::BadIdentity?0x80:0x8f;
        r[2]=static_cast<unsigned char>(board);r[3]=static_cast<unsigned char>(board>>8);
        r[8]=Log65()?2:0; r[9]=Log65()?5:3;
        break;
      }
      case 0x80:r[1]=0x80;break;
      case 0xe6:r[1]=0xe6;r[2]=mode==WomierCase::LegacyScale?0:0xaa;
                r[3]=mode==WomierCase::BadScale?9:(Log65()?1:0);break;
      case 0xe5:{
        if(!Log65() || last!=mg::Request(0xe5,0xfe,1,last[4]) || last[4]>=4){unexpected=true;return false;}
        if(mode==WomierCase::DepthUnavailable){r=last;return true;}
        for(unsigned i=0;i<travel.size();++i){
          r[1+2*i]=static_cast<unsigned char>(travel[i]);r[2+2*i]=static_cast<unsigned char>(travel[i]>>8);
        }
        break;
      }
      case 0x84:if(mode==WomierCase::Missing)return false;r[1]=0x84;break;
      case 0x8a:{
        const unsigned page=last[4];
        if(page>=8){unexpected=true;return false;}
        if(page==4 && mode==WomierCase::Partial)return false;
        std::copy_n(assignments.begin()+64*page,64,r.begin()+1);
        break;
      }
      default:unexpected=true;return false;
    }
    return true;
  }
};
bool WomierReplayCase(WomierCase mode,bool positive){
  Clear();
  g_reconcile.Reset();
  g_accessBusy.store(false);
  g_present.store(true);
  NativeAnalogRouting_Reset();
  const bool canonical=mode==WomierCase::Canonical;
  Candidate c{};
  c.attributes.VendorID=canonical?0x3151:0x39ab;
  c.attributes.ProductID=canonical?0x5029:0x9016;
  c.path=L"womier_fixture_mi_02";c.inputPath=L"womier_fixture_input";
  const auto* model=mg::Find(3719,c.attributes.VendorID,c.attributes.ProductID);
  if(!model || !mg::Candidate(c.attributes.VendorID,c.attributes.ProductID))return false;
  if(mode==WomierCase::ControlClaim || mode==WomierCase::InputClaim)
    NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,
      mode==WomierCase::ControlClaim?c.path.c_str():c.inputPath.c_str(),NativeAnalogProtocol::SparkLink);
  WomierReplay replay(mode,*model);
  {
    Session session(c,&replay);
    bool rejected=false,waiting=false;
    g_stop.store(mode==WomierCase::Cancel);
    const bool started=BeginWired(session,c,rejected,waiting);
    g_stop.store(false);
    if(started!=positive || replay.unexpected)return false;
    NativeAnalogBackendTelemetry telemetry{};Telemetry(&telemetry);
    const bool busy=mode==WomierCase::ControlOpen || mode==WomierCase::InputOpen;
    if(telemetry.accessBusy!=busy || (busy && (!telemetry.present || telemetry.connected ||
       telemetry.vendorId!=c.attributes.VendorID || telemetry.productId!=c.attributes.ProductID)))return false;
    if(!positive){
      if(replay.enabled!=(mode==WomierCase::Subscribe?1u:0u))return false;
      if((mode==WomierCase::OtherBoard || mode==WomierCase::BadIdentity) && replay.postIdentity)return false;
      if((mode==WomierCase::OtherBoard)!=rejected)return false;
    }else{
      const auto token=g_token.load();
      const auto* preset=halljoy::layout_identity::Match(token);
      const auto layout=halljoy::native_layout::Read(token);
      if(!waiting || session.Poisoned() || g_connected.load() || !preset || wcscmp(preset,L"Womier M68 HE Pro ANSI") ||
          !layout.complete || layout.count!=67 || g_mapped.load()!=67 || !RongYuanStream_WomierWaitingForDepth() || session.units!=(replay.Log65()?200u:100u))return false;
      halljoy::native_layout::activeToken.store(token);
      const unsigned alias=mode==WomierCase::Duplicate || mode==WomierCase::Remap?4:
          mode==WomierCase::Unbound || mode==WomierCase::Sparse || mode==WomierCase::Unknown?0:41;
      if(g_slotAssigned[1]!=alias || replay.enabled!=1)return false;
      auto sample=[&](unsigned slot,unsigned raw){
        std::array<unsigned char,32> packet{5,0x1b,static_cast<unsigned char>(raw),
            static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        std::uint16_t hid=0;unsigned milli=0;
        return ConsumeWired(session,packet.data(),static_cast<unsigned>(packet.size()),waiting,hid,milli,NowUs());
      };
      if(replay.Log65()){
        ReconcilerContext ctx{&session,session.units,session.board,nullptr};
        if(mode==WomierCase::DepthRecovery){
          // Reopen at rest, then lose both deltas of a press spanning two reads.
          if(!ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(waiting || !Connected() || RongYuanStream_WomierWaitingForDepth())return false;
          replay.travel[1]=200;replay.travel[7]=400;
          if(!ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(Get(41)!=250 || g_factory.PhysicalMilli(8)!=500 || ctx.recoveredPresses!=2)return false;
          replay.travel.fill(0);
          if(!ReadWomierPage(ctx,0) || !sample(7,600))return false;
          ApplyWomierPages(ctx,waiting);
          if(Get(41) || g_factory.PhysicalMilli(8)!=750 || ctx.recoveredReleases!=1)return false;
          if(!ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(g_factory.PhysicalMilli(8) || ctx.recoveredReleases!=2)return false;
        }else if(mode==WomierCase::ReleaseTrace){
          constexpr std::uint16_t hid=41;
          Bindings_SetAxisMinusForPad(0,Axis::LX,hid);
          g_timing.Reset();
          if(!sample(1,400) || Get(hid)!=500)return false;
          const auto t=NowUs();
          RecordWiredSample(hid,500,t-160000,0);
          g_osTail.store(0);g_osHead.store(2);
          g_osKeys[0]={hid,true,t-150000,0};
          g_osKeys[1]={hid,false,t-140000,0};
          // This valid page started just before the physical keyboard's OS up.
          replay.travel[1]=400;
          if(!ReadWomierPage(ctx,0))return false;
          ctx.pages[0].requestedUs=t-145000;
          ApplyWomierPages(ctx,waiting);
          if(Get(hid)!=500)return false;
          const auto& watch=session.WomierReleaseState(1);
          if(!watch.pendingLogged || watch.atUp!=500 || watch.tableNonzero!=0)return false;
          // A newer page sees still-held analog. The OS up leaves it unchanged.
          if(!ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(watch.tableNonzero!=1 || watch.tableRaw!=400 || Get(hid)!=500)return false;
          // A new interrupt supersedes a queued zero from the page.
          replay.travel[1]=0;
          if(!ReadWomierPage(ctx,0) || !sample(1,300))return false;
          ApplyWomierPages(ctx,waiting);
          if(watch.tableZeros!=1 || watch.superseded!=1 || Get(hid)!=375)return false;
          // The next accepted zero closes both the game value and press timing.
          const auto presses=g_pressStats.presses;
          if(!ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(Get(hid) || watch.upUs || g_pressStats.presses!=presses+1)return false;
          Bindings_SetAxisMinusForPad(0,Axis::LX,0);
        }else{
          if(ReadWomierPage(ctx,0))return false;
          ApplyWomierPages(ctx,waiting);
          if(!waiting || Connected() || !sample(1,400) || Get(41)!=500 || !sample(1,0) || Get(41))return false;
        }
      }else{
        if(!sample(0,0) || !waiting || !sample(1,0) || waiting || !g_connected.load())return false;
        if(!sample(1,100) || !sample(7,200) || g_factory.PhysicalMilli(2)!=250 ||
           g_factory.PhysicalMilli(8)!=500)return false;
        if(alias && g_assigned.PhysicalMilli(2)!=250)return false;
        if(!sample(1,0) || g_factory.PhysicalMilli(2) || g_factory.PhysicalMilli(8)!=500 ||
           !sample(7,0) || g_factory.PhysicalMilli(8) || sample(1,601) || sample(128,0))return false;
      }
    }
  }
  Clear();
  g_present.store(false);
  NativeAnalogBackendTelemetry absent{};Telemetry(&absent);
  g_accessBusy.store(false);
  return !absent.accessBusy && !replay.unexpected && replay.disabled==replay.enabled && !g_connected.load() && !g_token.load();
}
}
int RongYuanStream_TestWomier(){
  HIDP_CAPS caps{};caps.UsagePage=0xffff;caps.Usage=2;caps.FeatureReportByteLength=65;
  if(!RongYuanMi02Control(L"fixture&MI_02#",caps) || RongYuanMi02Control(L"fixture&mi_00#",caps))return 1;
  caps.Usage=1;if(RongYuanMi02Control(L"fixture&MI_02#",caps))return 2;
  for(int i=0;i<=static_cast<int>(WomierCase::Cancel);++i)
    if(!WomierReplayCase(static_cast<WomierCase>(i),i<=static_cast<int>(WomierCase::ReleaseTrace)))return 10+i;
  const char line[]="WOMIER_M68_SELF_TEST=PASS scenarios=14 negatives=11 busy_telemetry=1 release_trace=1 table_zero_timing=1 depth_recovery=1 stale_page_rejected=1 idle_restart=1 stream_fallback=1 physical_channels=67 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) && written==sizeof(line)-1?0:40;
}
