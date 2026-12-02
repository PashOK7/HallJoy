// Reconstructed replies for the ordinary wired session. No devices are opened.
namespace {
enum class UrxCore75Case { Factory, LegacyScale, MissingProfile, PartialMap, DuplicateMap, UnboundMap, MixedActions,
                           ForeignBoard, BadIdentity, MissingModernScale, BadScale, ControlOpen, InputOpen,
                           ControlClaim, InputClaim, Enable, Cancel, InvalidFrame };

struct UrxCore75Replay final : WiredHidReplay {
  UrxCore75Case mode;
  const mg::Model& model;
  mg::Report request{};
  mg::Matrix assignments;
  unsigned starts=0,stops=0,postIdentity=0;
  bool unexpected=false;

  UrxCore75Replay(UrxCore75Case scenario,const mg::Model& profile)
      : mode(scenario),model(profile),assignments(profile.matrix) {
    if(mode==UrxCore75Case::UnboundMap)assignments.fill(0);
    if(mode==UrxCore75Case::MixedActions){
      constexpr std::uint8_t macro[]={9,0,1,0};
      std::copy_n(macro,4,assignments.begin()+15*4); // Physical S on board 4325.
      std::fill_n(assignments.begin()+9*4,4,std::uint8_t{0});
      assignments[6*4+2]=0x68; // F1 remapped to F13.
    }
    if(mode==UrxCore75Case::DuplicateMap)
      for(unsigned i=0;i<assignments.size();i+=4){
        std::fill_n(assignments.begin()+i,4,std::uint8_t{0});
        assignments[i+2]=4;
      }
  }

  bool Open(bool input) override {
    if(mode==(input?UrxCore75Case::InputOpen:UrxCore75Case::ControlOpen)){
      SetLastError(ERROR_ACCESS_DENIED);
      return false;
    }
    return true;
  }

  bool Transfer(bool write,mg::Report& report) override {
    if(write){
      request=report;
      if(request[1]!=0x8f)++postIdentity;
      if(request!=mg::Request(request[1],request[2],request[3],request[4]))unexpected=true;
      switch(request[1]){
      case 0x8f:case 0x80:case 0xe6:case 0x84:case 0x8a:return true;
      case 0x1b:
        if(request[2]==1){++starts;return mode!=UrxCore75Case::Enable;}
        if(request[2]==0){++stops;return true;}
        break;
      }
      unexpected=true;
      return false;
    }
    report={};
    switch(request[1]){
    case 0x8f: {
      const auto board=mode==UrxCore75Case::ForeignBoard?4260u:model.board;
      report[1]=mode==UrxCore75Case::BadIdentity?0x85:0x8f;
      report[2]=static_cast<std::uint8_t>(board);
      report[3]=static_cast<std::uint8_t>(board>>8);
      report[8]=2;
      report[9]=mode==UrxCore75Case::LegacyScale?2:5;
      return true;
    }
    case 0x80: report[1]=0x80;return true;
    case 0xe6:
      if(mode==UrxCore75Case::LegacyScale || mode==UrxCore75Case::MissingModernScale)return false;
      report[1]=0xe6;report[2]=0xaa;
      report[3]=mode==UrxCore75Case::BadScale?3:model.board==4248?2:1;
      return true;
    case 0x84:
      if(mode==UrxCore75Case::MissingProfile)return false;
      report[1]=0x84;
      return true;
    case 0x8a:
      if(request[4]>=8){unexpected=true;return false;}
      if(request[4]==4 && mode==UrxCore75Case::PartialMap)return false;
      std::copy_n(assignments.begin()+64*request[4],64,report.begin()+1);
      return true;
    }
    unexpected=true;
    return false;
  }
};

bool CheckUrxCore75(unsigned board,UrxCore75Case mode) {
  Clear();
  NativeAnalogRouting_Reset();
  Candidate c{};
  c.attributes.VendorID=0x39ab;c.attributes.ProductID=0x9016;
  c.path=L"urx_fixture&mi_02#";c.inputPath=L"urx_fixture&mi_01#";
  const auto* model=mg::Find(board,c.attributes.VendorID,c.attributes.ProductID);
  if(!model)return false;
  auto fail=[&](const char* stage){
    char line[112]{};
    const auto length=_snprintf_s(line,_TRUNCATE,"Core75HE replay board=%u case=%u stage=%s\n",
        board,static_cast<unsigned>(mode),stage);
    DWORD written=0;
    if(length>0)WriteFile(GetStdHandle(STD_ERROR_HANDLE),line,static_cast<DWORD>(length),&written,nullptr);
    return false;
  };
  if(mode==UrxCore75Case::ControlClaim || mode==UrxCore75Case::InputClaim)
    NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,
        (mode==UrxCore75Case::ControlClaim?c.path:c.inputPath).c_str(),NativeAnalogProtocol::SparkLink);
  UrxCore75Replay replay(mode,*model);
  {
    Session session(c,&replay);
    bool identityRejected=false,waiting=false;
    g_stop.store(mode==UrxCore75Case::Cancel);
    const bool started=BeginWired(session,c,identityRejected,waiting);
    g_stop.store(false);
    const bool shouldStart=mode<=UrxCore75Case::MixedActions || mode==UrxCore75Case::InvalidFrame;
    if(started!=shouldStart || replay.unexpected)return fail("admission");
    if(!started) {
      if(replay.starts!=(mode==UrxCore75Case::Enable?1u:0u))return fail("unexpected subscribe");
      if((mode==UrxCore75Case::ForeignBoard || mode==UrxCore75Case::BadIdentity) && replay.postIdentity)
        return fail("command after wrong identity");
      if(identityRejected!=(mode==UrxCore75Case::ForeignBoard))return fail("identity result");
    }else{
      const unsigned units=mode==UrxCore75Case::LegacyScale?10u:board==4248?1000u:200u;
      const auto token=g_token.load();
      const auto* preset=halljoy::layout_identity::Match(token);
      const auto layout=halljoy::native_layout::Read(token);
      if(!session.UrxCore75He() || !waiting || Connected() || !RongYuanStream_UrxWaitingForDepth() ||
         session.Poisoned() || session.units!=units || !preset || wcscmp(preset,L"URX Core 75HE ANSI") ||
         layout.count!=80 || !layout.complete || g_mapped.load()!=80 ||
         g_slotFactory[board==4175?65:71]!=0x409 || g_slotFactory[90])return fail("layout or scale");
      const bool mixed=mode==UrxCore75Case::MixedActions;
      const auto assigned=mode==UrxCore75Case::UnboundMap?0:mode==UrxCore75Case::DuplicateMap?4:43;
      if(g_slotAssigned[2]!=assigned)return fail("assignment recovery");
      if(mixed){
        const auto find=[&](std::uint16_t factory){
          return std::find_if(layout.keys.begin(),layout.keys.begin()+layout.count,
              [factory](const auto& key){return key.factory==factory;});
        };
        const auto special=find(22),disabled=find(4),remap=find(58);
        const auto end=layout.keys.begin()+layout.count;
        if(special==end || special->assigned || wcscmp(special->label.data(),L"Special action") ||
           disabled==end || disabled->assigned || disabled->label[0] ||
           remap==end || remap->assigned!=0x68 || remap->label[0])
          return fail("assignment labels");
      }
      auto sample=[&](unsigned slot,unsigned raw,unsigned size=32){
        const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
          static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        std::uint16_t hid=0;unsigned milli=0;
        return ConsumeWired(session,packet,size,waiting,hid,milli,NowUs());
      };
      if(mode==UrxCore75Case::InvalidFrame){
        if(sample(128,0) || sample(2,6*units+1) || sample(2,0,4) || Connected() || !waiting)
          return fail("invalid frame");
      }else{
        if(!sample(90,0) || !waiting || !sample(2,0) || waiting || !Connected() ||
           RongYuanStream_UrxWaitingForDepth())return fail("first sample");
        NativeAnalogBackendTelemetry telemetry{};
        Telemetry(&telemetry);
        if(telemetry.verifiedBoardId!=board || wcscmp(telemetry.status,L"URX Core 75HE: USB analog stream"))
          return fail("supported USB notice");
        if(!sample(2,units) || !sample(8,2*units) || g_factory.PhysicalMilli(3)!=303 ||
           g_factory.PhysicalMilli(9)!=606 || g_assigned.PhysicalMilli(3)!=(assigned?303:0))
          return fail("two physical keys");
        if(mixed){
          if(!sample(15,units) || !sample(6,2*units) || !Owns(22) || Get(22)!=303 ||
             !Owns(58) || Get(58)!=606 || Owns(0x68))
            return fail("factory assignment routing");
          auto& active=halljoy::native_layout::activeToken;
          const auto previous=active.exchange(token);
          const bool remapped=Remapped() && !Owns(22) && !Owns(4) && !Owns(58) &&
              Owns(0x68) && Get(0x68)==606;
          active.store(previous);
          if(!remapped || !sample(15,0) || !sample(6,0) || Get(22) || Get(58))
            return fail("mixed assignment routing");
        }
        if(!sample(2,0) || g_factory.PhysicalMilli(3) || g_factory.PhysicalMilli(9)!=606 ||
           !sample(8,0) || g_factory.PhysicalMilli(9))return fail("independent release");
        if(!sample(2,33*units/10) || g_factory.PhysicalMilli(3)!=1000 || !sample(2,0))
          return fail("3.3 mm");
      }
    }
  }
  Clear();
  return replay.stops==replay.starts && !replay.unexpected && !Connected() && !g_token.load() &&
      !RongYuanStream_UrxWaitingForDepth();
}
}

int RongYuanStream_TestUrxCore75He() {
  if(mg::Find(4175,0x36b0,0x3130) || mg::Find(4260,0x39ab,0x9016) ||
     !mg::Find(3719,0x39ab,0x9016) || mg::UrxCore75HeBoard(3719,0x39ab,0x9016))return 1;
  HIDP_CAPS caps{};caps.UsagePage=0xffff;caps.Usage=2;caps.FeatureReportByteLength=65;
  if(!RongYuanMi02Control(L"fixture&mi_02#",caps) || RongYuanMi02Control(L"fixture&mi_00#",caps))return 2;
  --caps.FeatureReportByteLength;
  if(RongYuanMi02Control(L"fixture&mi_02#",caps))return 3;
  for(const auto board:{4175u,4248u,4325u})
    if(!CheckUrxCore75(board,UrxCore75Case::Factory))return 4;
  for(unsigned i=1;i<=static_cast<unsigned>(UrxCore75Case::InvalidFrame);++i){
    const auto mode=static_cast<UrxCore75Case>(i);
    if(!CheckUrxCore75(mode==UrxCore75Case::MixedActions?4325:4175,mode))return static_cast<int>(10+i);
  }
  const char line[]="URX_CORE75HE_SELF_TEST=PASS scenarios=9 negatives=13 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) &&
      written==sizeof(line)-1?0:40;
}
