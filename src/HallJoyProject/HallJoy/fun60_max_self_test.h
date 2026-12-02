// Reconstructed FUN60 Max and FUN87 HE replies exercise the ordinary wired session.
namespace {
enum class MonsGeekWiredCase {
  Factory, VersionScale, MissingProfile, PartialMap, DuplicateMap, UnboundMap, Remapped,
  WrongBoard, BadIdentity, BadScale, ControlOpen, InputOpen, ControlClaim, InputClaim, Enable, Cancel, InvalidTravel
};

struct MonsGeekWiredReplay final : WiredHidReplay {
  MonsGeekWiredCase mode;
  const mg::Model& model;
  mg::Matrix assignments;
  mg::Report request{};
  unsigned enables=0,disables=0,afterIdentity=0;
  bool unexpected=false;

  MonsGeekWiredReplay(MonsGeekWiredCase scenario,const mg::Model& fixture)
      : mode(scenario),model(fixture),assignments(fixture.matrix) {
    if(mode==MonsGeekWiredCase::UnboundMap)assignments.fill(0);
    if(mode==MonsGeekWiredCase::DuplicateMap){
      assignments.fill(0);
      for(unsigned i=2;i<assignments.size();i+=4)assignments[i]=4;
    }
    if(mode==MonsGeekWiredCase::Remapped){
      const bool fun87=mg::Fun87HeBoard(model.board,model.vid,model.pid);
      assignments[(fun87?9:65)*4+2]=0x68; // Physical A or RAlt remapped to F13.
      assignments[(fun87?95:77)*4+2]=0;   // Physical Right Arrow or Menu unbound.
    }
  }
  bool Open(bool input) override {
    if(mode!=(input?MonsGeekWiredCase::InputOpen:MonsGeekWiredCase::ControlOpen))return true;
    SetLastError(ERROR_ACCESS_DENIED);
    return false;
  }
  bool Transfer(bool write,mg::Report& report) override {
    if(write){
      request=report;
      afterIdentity+=request[1]!=0x8f;
      if(request!=mg::Request(request[1],request[2],request[3],request[4]))unexpected=true;
      switch(request[1]){
      case 0x8f:case 0x80:case 0xe6:case 0x84:case 0x8a:return true;
      case 0xe5:if(model.board==4088 && request[2]==0xfe && request[3]==1 && request[4]<4)return true;break;
      case 0x1b:
        if(request[2]==0){++disables;return true;}
        if(request[2]==1){
          ++enables;
          if(mode!=MonsGeekWiredCase::Enable)return true;
          SetLastError(ERROR_GEN_FAILURE);
          return false;
        }
        break;
      }
    }else{
      report={};
      switch(request[1]){
      case 0x8f:{
        const unsigned board=mode==MonsGeekWiredCase::WrongBoard?0x7777u:model.board;
        report[1]=mode==MonsGeekWiredCase::BadIdentity?0x85:0x8f;
        report[2]=static_cast<std::uint8_t>(board);
        report[3]=static_cast<std::uint8_t>(board>>8);
        report[8]=6;report[9]=3;
        return true;
      }
      case 0xe5:
        if(mode==MonsGeekWiredCase::InvalidTravel){report=request;return true;}
        report[1+2*9]=66;return true; // A on page zero.
      case 0x80:report[1]=0x80;return true;
      case 0xe6:
        if(mode==MonsGeekWiredCase::VersionScale)return false;
        report[1]=0xe6;report[2]=0xaa;report[3]=mode==MonsGeekWiredCase::BadScale?3:0;
        return true;
      case 0x84:
        if(mode==MonsGeekWiredCase::MissingProfile)return false;
        report[1]=0x84;return true;
      case 0x8a:
        if(request[4]>=8)break;
        if(request[4]==4 && mode==MonsGeekWiredCase::PartialMap)return false;
        std::copy_n(assignments.begin()+64*request[4],64,report.begin()+1);
        return true;
      }
    }
    unexpected=true;
    return false;
  }
};

bool CheckMonsGeekWired(MonsGeekWiredCase mode,const mg::Model& model) {
  Clear();
  NativeAnalogRouting_Reset();
  Candidate c{};
  if(model.vid>0xffffu || model.pid>0xffffu)return false;
  c.attributes.VendorID=static_cast<USHORT>(model.vid);
  c.attributes.ProductID=static_cast<USHORT>(model.pid);
  c.path=L"monsgeek_wired_fixture&mi_02#";c.inputPath=L"monsgeek_wired_fixture&mi_01#";
  if(mode==MonsGeekWiredCase::ControlClaim || mode==MonsGeekWiredCase::InputClaim)
    if(!NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,
        (mode==MonsGeekWiredCase::ControlClaim?c.path:c.inputPath).c_str(),NativeAnalogProtocol::SparkLink))
      return false;
  MonsGeekWiredReplay replay(mode,model);
  {
    Session session(c,&replay);
    bool rejected=false,waiting=false;
    g_stop.store(mode==MonsGeekWiredCase::Cancel);
    const bool started=BeginWired(session,c,rejected,waiting);
    g_stop.store(false);
    const bool shouldStart=mode<=MonsGeekWiredCase::Remapped || mode==MonsGeekWiredCase::InvalidTravel;
    if(started!=shouldStart || replay.unexpected || rejected!=(mode==MonsGeekWiredCase::WrongBoard))return false;
    if(!started) {
      if(replay.enables!=(mode==MonsGeekWiredCase::Enable?1u:0u))return false;
      if((mode==MonsGeekWiredCase::WrongBoard || mode==MonsGeekWiredCase::BadIdentity) && replay.afterIdentity)return false;
    }else{
      const auto token=g_token.load();
      const auto* preset=halljoy::layout_identity::Match(token);
      const auto layout=halljoy::native_layout::Read(token);
      const bool fun87=mg::Fun87HeBoard(model.board,model.vid,model.pid);
      const unsigned first=fun87?9u:65u,second=fun87?95u:83u;
      const unsigned unbound=fun87?95u:77u,empty=fun87?127u:59u;
      const auto firstPhysical=static_cast<std::uint8_t>(first+1);
      const auto secondPhysical=static_cast<std::uint8_t>(second+1);
      const unsigned firstRaw=fun87?66u:123u,secondRaw=fun87?165u:390u;
      const unsigned firstMilli=fun87?200u:308u,secondMilli=fun87?500u:975u;
      const unsigned firstHid=fun87?4u:230u;
      if(!(fun87?session.Fun87He():session.Fun60Max()) || session.units!=100 || !waiting || Connected() ||
         !preset || wcscmp(preset,fun87?L"MonsGeek FUN87 HE ANSI":L"MonsGeek FUN60 Max ANSI") ||
         layout.count!=(fun87?88u:61u) || !layout.complete || g_slotFactory[empty] ||
         g_slotFactory[first]!=firstHid || g_slotFactory[second]!=(fun87?79u:228u) ||
         g_slotFactory[71]!=1033 || g_slotFactory[77]!=(fun87?228u:101u))return false;
      if(fun87){
        halljoy::rongyuan::Values page{};
        const bool valid=ReadDepthPage(session,session.units,0,page);
        if(valid!=(mode!=MonsGeekWiredCase::InvalidTravel) || (valid && page[9]!=66) ||
           Connected() || g_slotFactory[78]!=halljoy::keycode::kOem1)return false;
      }
      const auto assigned=mode==MonsGeekWiredCase::UnboundMap?0u:mode==MonsGeekWiredCase::DuplicateMap?4u:
          mode==MonsGeekWiredCase::Remapped?0x68u:firstHid;
      if(g_slotAssigned[first]!=assigned || (mode==MonsGeekWiredCase::Remapped && g_slotAssigned[unbound]))return false;
      auto sample=[&](unsigned slot,unsigned raw,unsigned size=32){
        const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
            static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        std::uint16_t hid=0;unsigned milli=0;
        return ConsumeWired(session,packet,size,waiting,hid,milli,NowUs());
      };
      if(mode==MonsGeekWiredCase::InvalidTravel) {
        if(sample(128,0) || sample(first,601) || sample(first,0,4) || Connected() || !waiting)return false;
      }else{
        if(!sample(empty,0) || !waiting || !sample(first,0) || waiting || !Connected())return false;
        if(!sample(first,firstRaw) || !sample(second,secondRaw) || g_factory.PhysicalMilli(firstPhysical)!=firstMilli ||
           g_factory.PhysicalMilli(secondPhysical)!=secondMilli || g_assigned.PhysicalMilli(firstPhysical)!=(assigned?firstMilli:0))return false;
        if(!sample(first,0) || g_factory.PhysicalMilli(firstPhysical) || g_factory.PhysicalMilli(secondPhysical)!=secondMilli ||
           !sample(second,0) || g_factory.PhysicalMilli(secondPhysical))return false;
        if(fun87 && (!sample(78,165) || g_factory.PhysicalMilli(79)!=500 ||
                     !sample(78,0) || g_factory.PhysicalMilli(79)))return false;
      }
    }
  }
  Clear();
  return replay.enables==replay.disables && !Connected() && !g_token.load();
}
}

int RongYuanStream_TestFun60Max() {
  const auto* max=mg::Find(2306,0x3151,0x5030);
  const auto* ultra=mg::Find(2307,0x3151,0x5030);
  if(!max || !ultra || max==ultra || mg::Find(2306,0x3151,0x5029) ||
     mg::Find(2306,0x3151,0x502b) || !halljoy::ry_receiver::Candidate(0x3151,0x502b))return 1;
  if(!halljoy::ry_receiver::StreamCollection(0xffff,1,32,true) ||
     halljoy::ry_receiver::StreamCollection(0xffff,1,4,false))return 2;
  for(unsigned i=0;i<=static_cast<unsigned>(MonsGeekWiredCase::InvalidTravel);++i)
    if(!CheckMonsGeekWired(static_cast<MonsGeekWiredCase>(i),*max))return 10+static_cast<int>(i);
  const char line[]="FUN60_MAX_SELF_TEST=PASS scenarios=7 negatives=12 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) &&
      written==sizeof(line)-1?0:40;
}

int RongYuanStream_TestFun87He() {
  const auto* model=mg::Find(4088,0x38ee,1);
  const auto token=halljoy::layout_identity::Token("rongyuan-stream","RY1B-4088");
  if(!token || halljoy::keyboard_support::NativeNotice(22,token,true,1) ||
     !halljoy::keyboard_support::NativeNotice(22,0,true,1))return 3;
  if(!model || mg::Find(4088,0x3151,0x5030) || mg::Find(4088,0x38ee,2))return 1;
  if(!halljoy::ry_receiver::StreamCollection(0xffff,1,32,true) ||
     halljoy::ry_receiver::StreamCollection(0xffff,1,32,false))return 2;
  for(unsigned i=0;i<=static_cast<unsigned>(MonsGeekWiredCase::InvalidTravel);++i)
    if(!CheckMonsGeekWired(static_cast<MonsGeekWiredCase>(i),*model))return 10+static_cast<int>(i);
  const char line[]="FUN87_HE_SELF_TEST=PASS scenarios=7 negatives=12 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 layout_auto=1 hardware_opened=0\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) &&
      written==sizeof(line)-1?0:40;
}
