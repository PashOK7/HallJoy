// Reconstructed replies exercise the same admission and HID parser as the wired worker.
namespace {
struct Hator65WiredReplay final : WiredHidReplay {
  unsigned board;
  bool missingProfile;
  unsigned profileVariation=0;
  bool failInput;
  bool failEnable;
  mg::Report request{};
  unsigned enables=0,disables=0,afterIdentity=0;
  bool unexpected=false;

  Hator65WiredReplay(unsigned boardNumber,bool omitProfile,bool unavailableInput,bool uncertainEnable)
      : board(boardNumber),missingProfile(omitProfile),failInput(unavailableInput),failEnable(uncertainEnable) {}

  bool Open(bool input) override {
    if(!input || !failInput)return true;
    SetLastError(ERROR_SHARING_VIOLATION);
    return false;
  }

  bool Transfer(bool write,mg::Report& report) override {
    if(write){
      request=report;
      afterIdentity+=request[1]!=0x8f;
      if(request!=mg::HatorRequest(request[1],request[2],request[3],request[4]))unexpected=true;
      switch(request[1]){
      case 0x8f:case 0x80:case 0xe6:case 0x84:case 0x8a:return true;
      case 0x1b:
        if(request[2]==1){
          ++enables;
          if(failEnable)SetLastError(ERROR_TIMEOUT);
          return !failEnable;
        }
        if(request[2]==0){++disables;return true;}
      }
    }else{
      report={};
      switch(request[1]){
      case 0x8f:
        report[1]=0x8f;
        report[2]=static_cast<std::uint8_t>(board);
        report[3]=static_cast<std::uint8_t>(board>>8);
        report[8]=board==2876?0x19:board==2856?0x10:(board==2919 || board==2853)?0x15:0x18;
        report[9]=5;
        return true;
      case 0x80:report[1]=0x80;return true;
      case 0xe6:report=request;return true; // Stock 5.xx returns no precision marker.
      case 0x84:
        if(missingProfile){SetLastError(ERROR_TIMEOUT);return false;}
        report[1]=0x84;return true;
      case 0x8a:
        if(const auto* model=mg::Find(board,0x379a,0x1809);model && request[4]<8){
          std::copy_n(model->matrix.begin()+64*request[4],64,report.begin()+1);
          if(profileVariation==1)report={};
          if(profileVariation==2){
            report={};
            for(unsigned i=3;i<65;i+=4)report[i]=4;
          }
          if(profileVariation==3 && !request[4])report[1+4*15+2]=7;
          return true;
        }
        break;
      }
    }
    unexpected=true;
    return false;
  }
};

bool CheckHator65Wired(unsigned board,bool missingProfile=false,bool failInput=false,bool failEnable=false,unsigned variation=0) {
  Clear();
  NativeAnalogRouting_Reset();
  Candidate c{};
  c.attributes.VendorID=0x379a;c.attributes.ProductID=0x1809;
  c.path=L"hator65_fixture&mi_02#";c.inputPath=L"hator65_fixture&mi_01#";
  Hator65WiredReplay replay(board,missingProfile,failInput,failEnable);
  replay.profileVariation=variation;
  const bool known=mg::Find(board,0x379a,0x1809)!=nullptr;
  const auto fail=[board](const char* phase){
    char line[128]{};
    _snprintf_s(line,_TRUNCATE,"HATOR65_WIRED_SELF_TEST=FAIL board=%u phase=%s\n",board,phase);
    DWORD written=0;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,static_cast<DWORD>(strlen(line)),&written,nullptr);
    return false;
  };
  {
    Session session(c,&replay);
    bool rejected=false,waiting=false;
    const bool started=BeginWired(session,c,rejected,waiting);
    if(started!=(known && !failInput && !failEnable) || replay.unexpected || rejected!=!known)return fail("admission");
    if(failEnable){
      if(replay.enables!=1 || Connected())return fail("uncertain subscribe");
      session.DisableStream();
      if(replay.disables!=1 || replay.unexpected)return fail("uncertain subscribe cleanup");
      session.DisableStream();
      return replay.disables==1 || fail("duplicate cleanup");
    }
    if(!started)return !replay.enables && (known || !replay.afterIdentity);
    const auto token=g_token.load();
    const auto* preset=halljoy::layout_identity::Match(token);
    const auto layout=halljoy::native_layout::Read(token);
    const bool iso=board==2920;
    const bool ultra=board==2853 || board==2856;
    const unsigned assigned=variation==1?0:variation==2?4:variation==3?7:22;
    if(!waiting || Connected() || session.units!=200 || replay.enables!=1 ||
       !preset || wcscmp(preset,ultra?L"HATOR Skyfall 80 MAG Ultra 8K ANSI":
                                   iso?L"HATOR Skyfall 65 MAG Ultima 8K Wireless ISO":
                                   L"HATOR Skyfall 65 MAG Ultima 8K Wireless ANSI") ||
       layout.count!=(ultra?82u:iso?67u:66u) || !layout.complete ||
       g_slotFactory[9]!=4 || g_slotAssigned[15]!=assigned || (ultra && (g_slotFactory[14]!=26 || g_slotFactory[21]!=7 || g_slotFactory[41]!=44)))return fail("mapping or precision");
    auto sample=[&](unsigned slot,unsigned raw,unsigned bytes=32){
      const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
          static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
      std::uint16_t hid=0;unsigned milli=0;
      return ConsumeWired(session,packet,bytes,waiting,hid,milli,50000);
    };
    if(sample(9,175,4) || sample(128,175) || Connected() || !waiting ||
       !sample(9,0) || waiting || !Connected() ||
       !sample(9,350) || !sample(15,700) ||
       g_factory.PhysicalMilli(10)!=500 || g_factory.PhysicalMilli(16)!=1000 ||
       !sample(9,0) || g_factory.PhysicalMilli(10) || g_factory.PhysicalMilli(16)!=1000 ||
       !sample(15,0) || g_factory.PhysicalMilli(16))return fail("travel and releases");
    if(ultra && (halljoy::keyboard_support::NativeNotice(22,token,true,0x1809) ||
                 halljoy::keyboard_support::NativeNotice(22,token,true,0x1803)))
      return fail("wired Ultra support notice");
  }
  Clear();
  return (replay.disables==1 && !replay.unexpected) || fail("cleanup");
}
} // namespace

int RongYuanStream_TestHator65Wired() {
  for(const auto& model:mg::kModels){
    if(mg::Find(model.board,model.vid,model.pid)!=&model ||
       mg::Find(model.board,model.vid^0x10000u,model.pid))return 8;
  }
  const auto mapsToCanonical=[](const auto& aliases){
    for(const auto& alias:aliases){
      const auto* canonical=mg::Find(alias.canonicalBoard,alias.canonicalVid,alias.canonicalPid);
      if(!canonical || mg::Find(alias.board,alias.vid,alias.pid)!=canonical)return false;
    }
    return true;
  };
  if(!mapsToCanonical(mg::kUsbAliases) || !mapsToCanonical(mg::kRevisionAliases))return 9;
  HIDP_CAPS caps{};caps.UsagePage=0xffff;caps.Usage=2;caps.FeatureReportByteLength=65;
  if(!RongYuanMi02Control(L"fixture&MI_02#",caps) ||
     RongYuanMi02Control(L"fixture&mi_01#",caps))return 1;
  caps.UsagePage=0xff00;
  if(RongYuanMi02Control(L"fixture&mi_02#",caps) ||
     mg::Find(2876,0x379a,0x1804) || mg::Find(2876,0x3151,0x1809) ||
     !CheckHator65Wired(2800) || !CheckHator65Wired(2876,false,true))return 2;
  if(!CheckHator65Wired(2876))return 3;
  if(!CheckHator65Wired(2919))return 4;
  if(!CheckHator65Wired(2920))return 5;
  if(!CheckHator65Wired(2876,true))return 6;
  if(!CheckHator65Wired(2920,false,false,true))return 7;
  if(mg::Find(2853,0x379a,0x1804) || mg::Find(2856,0x379a,0x1804))return 10;
  if(!CheckHator65Wired(2853) || !CheckHator65Wired(2856) || !CheckHator65Wired(2853,true))return 11;
  for(unsigned variation=1;variation<=3;++variation)
    if(!CheckHator65Wired(2853,false,false,false,variation))return 12;
  const char line[]="HATOR65_WIRED_SELF_TEST=PASS scenarios=10 negatives=7 ultra_ansi=1 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 uncertain_subscribe_cleanup=1 layout_auto=1 shared_catalog_parity=1 hardware_opened=0\n";
  DWORD written=0;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr);
  return 0;
}
