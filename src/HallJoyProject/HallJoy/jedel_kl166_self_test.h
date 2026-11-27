// Reconstructed JEDEL replies through the same admission and publication as USB.
namespace {
struct JedelKl166Replay final : WiredHidReplay {
  enum class Case { Standard, ShortMissingMap, PaddedAliases, SharedPidBoard, InputOpen, BadFrame };
  Case scenario;
  mg::Matrix assignments;
  mg::Report last{};
  unsigned starts=0,stops=0,metadata=0;
  bool validCommands=true;

  JedelKl166Replay(Case scenario,const mg::Model& model) : scenario(scenario),assignments(model.matrix) {
    if(scenario==Case::PaddedAliases) {
      assignments.fill(0);
      for(unsigned slot=0;slot<128;++slot)assignments[4*slot+2]=4;
    }
  }
  bool Open(bool isInput) override {return !isInput || scenario!=Case::InputOpen;}
  bool Transfer(bool write,mg::Report& r) override {
    if(write) {
      last=r;
      if(r!=mg::Request(r[1],r[2],r[3],r[4]))validCommands=false;
      if(r[1]!=0x8f)++metadata;
      if(r[1]==0x1b) {
        if(r[2]==1)++starts;
        else if(!r[2])++stops;
        else validCommands=false;
      }
      return validCommands;
    }
    r={};
    switch(last[1]) {
      case 0x8f: {
        const unsigned board=scenario==Case::SharedPidBoard?2790u:2729u;
        r[1]=0x8f;r[2]=static_cast<std::uint8_t>(board);r[3]=static_cast<std::uint8_t>(board>>8);
        r[8]=2;r[9]=5;return true;
      }
      case 0x80:r[1]=0x80;return true;
      case 0xe6:r[1]=0xe6;r[2]=0xaa;r[3]=1;return true;
      case 0x84:
        if(scenario==Case::ShortMissingMap)return false;
        r[1]=0x84;return true;
      case 0x8a:
        if(last[4]>=8)return false;
        std::copy_n(assignments.begin()+64*last[4],64,r.begin()+1);return true;
      default:validCommands=false;return false;
    }
  }
};

bool ReplayJedelKl166(JedelKl166Replay::Case scenario) {
  using Case=JedelKl166Replay::Case;
  const auto* model=mg::Find(2729,0x3151,0x502c);
  if(!model || !mg::Find(2790,0x3151,0x502c) || mg::Find(2729,0x3151,0x502d))return false;
  Candidate c{};
  c.path=L"jedel_replay_control";c.inputPath=L"jedel_replay_input";
  c.attributes.VendorID=0x3151;c.attributes.ProductID=0x502c;
  c.jedelAlternate=scenario!=Case::Standard;
  c.inputBytes=scenario==Case::Standard?32:scenario==Case::ShortMissingMap?9:65;
  JedelKl166Replay io(scenario,*model);
  Clear();g_reconcile.Reset();NativeAnalogRouting_Reset();g_stop.store(false);
  bool valid=false;
  {
    Session s(c,&io);bool rejected=false,waiting=false;
    const bool began=BeginWired(s,c,rejected,waiting);
    if(scenario==Case::SharedPidBoard)return !began && rejected && !io.metadata && !io.starts && io.validCommands;
    if(scenario==Case::InputOpen)return !began && !rejected && !io.starts && io.validCommands;
    if(!began || !waiting || Connected() || s.Poisoned() || io.starts!=1)return false;
    const auto token=g_token.load();
    const auto* preset=halljoy::layout_identity::Match(token);
    const auto mapping=halljoy::native_layout::Read(token);
    if(!preset || wcscmp(preset,L"JEDEL KL166 ANSI")!=0 || !mapping.complete || mapping.count!=68)return false;
    halljoy::native_layout::activeToken.store(token);
    unsigned a=128,w=128;
    for(unsigned slot=0;slot<128;++slot) {
      if(g_slotFactory[slot]==4)a=slot;
      if(g_slotFactory[slot]==26)w=slot;
    }
    if(a==128 || w==128 || g_slotAssigned[w]!=(scenario==Case::PaddedAliases?4:26))return false;
    const auto sample=[&](unsigned slot,unsigned depth,unsigned id=5) {
      unsigned char report[mg::MaxWiredReportBytes]={static_cast<unsigned char>(id),0x1b,
          static_cast<unsigned char>(depth),static_cast<unsigned char>(depth>>8),static_cast<unsigned char>(slot)};
      std::uint16_t hid=0;unsigned milli=0;
      return ConsumeWired(s,report,c.inputBytes,waiting,hid,milli,NowUs());
    };
    if(scenario==Case::BadFrame)valid=!sample(a,0,4) && !sample(128,0) && !sample(a,6*s.units+1) && waiting && !Connected();
    else {
      if(!sample(a,0) || waiting || !Connected())return false;
      NativeAnalogBackendTelemetry t{};Telemetry(&t);
      valid=t.connected && t.verifiedLayoutToken==token && t.inputReportBytes==c.inputBytes &&
          sample(a,s.units) && sample(w,s.units*2) &&
          g_factory.PhysicalMilli(static_cast<std::uint8_t>(a+1))==303 &&
          g_factory.PhysicalMilli(static_cast<std::uint8_t>(w+1))==606 &&
          sample(a,0) && !g_factory.PhysicalMilli(static_cast<std::uint8_t>(a+1)) &&
          g_factory.PhysicalMilli(static_cast<std::uint8_t>(w+1))==606 &&
          sample(w,0) && !g_factory.PhysicalMilli(static_cast<std::uint8_t>(w+1));
    }
  }
  Clear();halljoy::native_layout::activeToken.store(0);
  return valid && io.validCommands && io.starts==1 && io.stops==1 && !Connected() && !g_token.load();
}
}

int RongYuanStream_TestJedelKl166() {
  using Case=JedelKl166Replay::Case;
  unsigned positive=0,negative=0;
  if(mg::JedelTravelCollection(1,0xffff,1,65) && !mg::JedelTravelCollection(2,0xffff,1,65) &&
     !mg::JedelTravelCollection(1,1,6,65))++negative;
  if(!mg::JedelTravelCollection(1,0xffff,1,4) && !mg::JedelTravelCollection(1,0xffff,1,66))++negative;
  for(auto c:{Case::Standard,Case::ShortMissingMap,Case::PaddedAliases,Case::SharedPidBoard,Case::InputOpen,Case::BadFrame}) {
    if(ReplayJedelKl166(c)){if(c<=Case::PaddedAliases)++positive;else ++negative;}
  }
  const bool pass=positive==3 && negative==5;
  printf("JEDEL_KL166_SELF_TEST=%s scenarios=%u negatives=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n",
      pass?"PASS":"FAIL",positive,negative);
  return pass?0:92;
}
