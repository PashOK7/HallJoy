// Reconstructed USB feature replies. BeginWired and ConsumeWired run the
// same code used for real devices. No HID collections are opened.
namespace {
enum class Akko5075Case {
  Factory, DefaultScale, MissingMap, Sparse, Duplicate, Unbound, MalformedMap,
  ForeignBoard, BadIdentity, BadScale, ControlOpen, InputOpen, ControlClaim,
  InputClaim, Enable, Cancel
};
struct Akko5075Replay final : WiredHidReplay {
  Akko5075Case mode;
  unsigned board;
  mg::Report last{};
  mg::Matrix assignments;
  unsigned starts=0,stops=0,postIdentity=0;
  bool unexpected=false;
  Akko5075Replay(Akko5075Case scenario,const mg::Model& model)
      :mode(scenario),board(model.board),assignments(model.matrix) {
    if(mode==Akko5075Case::Sparse || mode==Akko5075Case::Unbound)assignments.fill(0);
    if(mode==Akko5075Case::Sparse) {
      assignments[4*2+2]=4;
      if(board==2381 || board==2387)assignments[4*65+2]=4;
    }
    if(mode==Akko5075Case::Duplicate)
      for(unsigned slot=0;slot<128;++slot) {
        std::fill_n(assignments.begin()+4*slot,4,std::uint8_t{0});
        assignments[4*slot+2]=4;
      }
    if(mode==Akko5075Case::MalformedMap)assignments[0]=0xff;
  }
  bool Open(bool input) override {
    return mode!=(input?Akko5075Case::InputOpen:Akko5075Case::ControlOpen);
  }
  bool Transfer(bool write,mg::Report& r) override {
    if(write) {
      last=r;
      if(r[1]!=0x8f)++postIdentity;
      if(r!=mg::Request(r[1],r[2],r[3],r[4]))unexpected=true;
      if(r[1]!=0x1b)return true;
      if(r[2]==1) {
        ++starts;
        return mode!=Akko5075Case::Enable;
      }
      if(r[2]==0){++stops;return true;}
      unexpected=true;
      return false;
    }
    r={};
    switch(last[1]) {
      case 0x8f:{
        const unsigned id=mode==Akko5075Case::ForeignBoard?3785u:board;
        r[1]=mode==Akko5075Case::BadIdentity?0x80:0x8f;
        r[2]=static_cast<std::uint8_t>(id);r[3]=static_cast<std::uint8_t>(id>>8);
        r[8]=2;r[9]=5;
        if(board==2381 || board==2387) {r[8]=2;r[9]=3;}
        if(board==4226 && mode!=Akko5075Case::DefaultScale) {r[8]=0;r[9]=4;}
        if(board==2807 || board==2536) {
          const unsigned version=mode==Akko5075Case::BadScale?0xffffu:mode==Akko5075Case::Factory?0x104u:0x302u;
          r[8]=static_cast<std::uint8_t>(version);r[9]=static_cast<std::uint8_t>(version>>8);
        }
        break;
      }
      case 0x80:r[1]=0x80;break;
      case 0xe6:
        if(board==2807 || board==2536){unexpected=true;return false;}
        if(mode==Akko5075Case::DefaultScale)return false;
        r[1]=0xe6;r[2]=0xaa;r[3]=mode==Akko5075Case::BadScale?9:mode==Akko5075Case::Factory?2:1;
        break;
      case 0x84:if(mode==Akko5075Case::MissingMap)return false;r[1]=0x84;break;
      case 0x8a:
        if(last[4]>=8){unexpected=true;return false;}
        std::copy_n(assignments.begin()+64*last[4],64,r.begin()+1);
        break;
      default:unexpected=true;return false;
    }
    return true;
  }
};
bool VerifyFactoryStream(unsigned board,bool iso,Akko5075Case mode) {
  Clear();
  g_reconcile.Reset();
  NativeAnalogRouting_Reset();
  Candidate candidate{};
  const bool v3=board==2807;
  const bool m1Uk=board==2536;
  const bool versionScaled=v3 || m1Uk;
  const bool fun60UltraHe=board==2381 || board==2387;
  const bool gamakay=board==4226;
  const bool ronin=board==3669 || board==3934;
  const bool m1LegacyUsb=board==2247 || board==2536 || board==2679 || board==2949;
  candidate.attributes.VendorID=(ronin || m1LegacyUsb || v3 || fun60UltraHe || gamakay)?0x3151:0x38ee;
  candidate.attributes.ProductID=ronin?0x5029:board==2381?0x502d:(m1LegacyUsb || board==2387 || gamakay)?0x5030:
      v3?0x502f:(board==4211 || board==4212)?0x0040:1;
  const bool m1=mg::M1V5TmrBoard(board,candidate.attributes.VendorID,candidate.attributes.ProductID);
  candidate.path=L"ry_factory_fixture_control";candidate.inputPath=L"ry_factory_fixture_input";
  const auto fail=[&](const char* stage) {
    char message[120]{};
    const int length=_snprintf_s(message,_TRUNCATE,"RongYuan wired replay board=%u case=%u stage=%s\n",
        board,static_cast<unsigned>(mode),stage);
    DWORD written=0;
    if(length>0)WriteFile(GetStdHandle(STD_ERROR_HANDLE),message,static_cast<DWORD>(length),&written,nullptr);
    return false;
  };
  const auto vid=candidate.attributes.VendorID,pid=candidate.attributes.ProductID;
  const auto* model=mg::Find(board,vid,pid);
  if(!model || !mg::Candidate(vid,pid) || mg::Find(board,vid,pid+2u) ||
     (versionScaled && (mg::Find(board,vid,0x5038) || mg::Find(board,0x38ee,1))) ||
     (m1 && (mg::Find(board,vid,0x502f) || halljoy::ry_receiver::Model(board,vid,0x5038))))return fail("candidate");
  if(mode==Akko5075Case::ControlClaim || mode==Akko5075Case::InputClaim)
    NativeAnalogRouting_Claim(vid,pid,
      mode==Akko5075Case::ControlClaim?candidate.path.c_str():candidate.inputPath.c_str(),NativeAnalogProtocol::SparkLink);
  Akko5075Replay replay(mode,*model);
  const bool positive=mode<=Akko5075Case::MalformedMap;
  {
    Session session(candidate,&replay);
    bool rejected=false,waiting=false;
    g_stop.store(mode==Akko5075Case::Cancel);
    const bool started=BeginWired(session,candidate,rejected,waiting);
    g_stop.store(false);
    if(started!=positive || replay.unexpected)return fail("admission");
    if(!positive) {
      if(replay.starts!=(mode==Akko5075Case::Enable?1u:0u))return false;
      if((mode==Akko5075Case::ForeignBoard || mode==Akko5075Case::BadIdentity) && replay.postIdentity)return false;
      if((mode==Akko5075Case::ForeignBoard)!=rejected)return false;
    } else {
      const auto token=g_token.load();
      const auto* preset=halljoy::layout_identity::Match(token);
      const auto layout=halljoy::native_layout::Read(token);
      const unsigned count=ronin?66u:gamakay?81u:fun60UltraHe?61u:iso?83u:82u;
      const unsigned units=versionScaled?(mode==Akko5075Case::Factory?10u:100u):
          mode==Akko5075Case::Factory?1000u:mode==Akko5075Case::DefaultScale?((ronin || m1)?200u:100u):200u;
      const auto* expectedPreset=ronin?L"EvoFox Ronin HS65 ANSI":gamakay?L"GamaKay TK75 TMR ANSI":fun60UltraHe?L"MonsGeek FUN60 Ultra HE ANSI":m1?(iso?L"MonsGeek M1 V5 TMR UK ISO":L"MonsGeek M1 V5 TMR ANSI"):
          v3?L"Akko 5075 V3 HE ANSI":iso?L"Akko 5075 V5 HE ISO":L"Akko 5075 V5 HE ANSI";
      if(!waiting || Connected() || session.Poisoned() || replay.starts!=1 || session.units!=units ||
         !preset || wcscmp(preset,expectedPreset) ||
         !layout.complete || layout.count!=count || g_mapped.load()!=count)return fail("layout or precision");
      halljoy::native_layout::activeToken.store(token);
      const unsigned firstSlot=fun60UltraHe?65u:2u, secondSlot=fun60UltraHe?83u:8u;
      const auto firstChannel=static_cast<std::uint8_t>(firstSlot+1);
      const auto secondChannel=static_cast<std::uint8_t>(secondSlot+1);
      const auto expected=mode==Akko5075Case::Duplicate || mode==Akko5075Case::Sparse?4:
          mode==Akko5075Case::Unbound?0:fun60UltraHe?230:43;
      if(g_slotAssigned[firstSlot]!=expected)return fail("assigned slot");
      if(fun60UltraHe) {
        if(g_slotFactory[59]!=0 || g_slotFactory[65]!=230 || g_slotFactory[71]!=1033 ||
           g_slotFactory[77]!=101 || g_slotFactory[83]!=228)return fail("HE modifier matrix");
      } else if(g_slotFactory[10]!=(iso?100:0) || g_slotFactory[75]!=(iso?50:0))return fail("matrix");
      const auto sample=[&](unsigned slot,unsigned raw) {
        const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
          static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        std::uint16_t hid=0;unsigned milli=0;
        return ConsumeWired(session,packet,sizeof(packet),waiting,hid,milli,NowUs());
      };
      if(ronin && (!sample(10,units) || !sample(92,units) || !waiting || Connected()))
        return fail("non-switch position");
      if(!sample(126,0) || !waiting || !sample(firstSlot,0) || waiting || !Connected())return fail("first physical zero");
      NativeAnalogBackendTelemetry telemetry{};
      Telemetry(&telemetry);
      const auto* expectedStatus=ronin?L"EvoFox Ronin HS65: USB analog stream; hardware/range validation pending":gamakay?L"GamaKay TK75 TMR: USB analog stream":fun60UltraHe?
          (board==2387?L"MonsGeek FUN60 Ultra: USB analog stream":
            L"MonsGeek FUN60 Ultra: USB analog stream; hardware/range validation pending"):m1?
          ((m1LegacyUsb && !iso)?L"MonsGeek M1 V5 TMR: USB analog stream":
            L"MonsGeek M1 V5 TMR: USB analog stream; hardware/range validation pending"):
          board==3951?L"Akko 5075 V5 HE: USB analog stream":
          v3?L"Akko 5075 V3 HE: USB analog stream; hardware/range validation pending":
          L"Akko 5075 V5 HE: USB analog stream; hardware/range validation pending";
      if(telemetry.verifiedBoardId!=board || wcscmp(telemetry.status,expectedStatus))return fail("board notice");
      const unsigned oneMm=mg::Normalize(units,units,model->rangeUm);
      const unsigned twoMm=mg::Normalize(2*units,units,model->rangeUm);
      if(!sample(firstSlot,units) || !sample(secondSlot,2*units) || g_factory.PhysicalMilli(firstChannel)!=oneMm ||
         g_factory.PhysicalMilli(secondChannel)!=twoMm || g_assigned.PhysicalMilli(firstChannel)!=(expected?oneMm:0))return fail("press and chord");
      if(!sample(firstSlot,0) || g_factory.PhysicalMilli(firstChannel) || g_factory.PhysicalMilli(secondChannel)!=twoMm ||
         !sample(secondSlot,0) || g_factory.PhysicalMilli(secondChannel) || sample(128,0) || sample(firstSlot,6*units+1))return fail("release and bounds");
      if(!sample(firstSlot,model->rangeUm*units/1000) || g_factory.PhysicalMilli(firstChannel)!=1000 ||
         !sample(firstSlot,0))return fail("full scale");
      if(ronin) {
        if(model->rangeUm!=(board==3934?3300u:4000u) || g_slotFactory[10] || g_slotFactory[90] ||
           g_slotFactory[14]!=26 || g_slotFactory[21]!=7 || g_slotFactory[65]!=0x409 ||
           g_slotFactory[86]!=76 || g_slotFactory[89]!=79)return fail("Ronin channels");
        const auto full=model->rangeUm*units/1000;
        if(!sample(14,full) || !sample(21,units) || g_factory.PhysicalMilli(15)!=1000 ||
           g_factory.PhysicalMilli(22)!=oneMm || !sample(14,0) || g_factory.PhysicalMilli(15) ||
           g_factory.PhysicalMilli(22)!=oneMm || !sample(21,0) || g_factory.PhysicalMilli(22))
          return fail("Ronin independent W and D");
        if(mode==Akko5075Case::Factory) {
          unsigned tested=0;
          for(unsigned slot=0;slot<128;++slot)if(g_slotFactory[slot]) {
            const auto channel=static_cast<std::uint8_t>(slot+1);
            if(!sample(slot,full) || g_factory.PhysicalMilli(channel)!=1000 ||
               !sample(slot,0) || g_factory.PhysicalMilli(channel))return fail("Ronin full travel");
            ++tested;
          }
          if(tested!=66)return fail("Ronin key count");
        }
      }
      if(gamakay) {
        if(model->rangeUm!=3300 || g_slotFactory[9]!=4 || g_slotFactory[14]!=26 ||
           g_slotFactory[21]!=7 || g_slotFactory[78]!=76 || g_slotFactory[81]!=40 ||
           !sample(14,units) || g_factory.PhysicalMilli(15)!=oneMm ||
           !sample(14,0) || g_factory.PhysicalMilli(15))return fail("TK75 ANSI matrix");
      }
      if(m1) {
        const std::uint8_t firstModifier=(board==2247 || board==2536 || board==2679)?17u:11u;
        if(g_slotFactory[firstModifier]!=227 || g_slotFactory[firstModifier+6]!=226 ||
           !sample(firstModifier,units) || g_factory.PhysicalMilli(firstModifier+1)!=oneMm ||
           !sample(firstModifier,0) || g_factory.PhysicalMilli(firstModifier+1))return fail("revision modifier");
        if(iso && (!sample(10,units) || !sample(75,2*units) || g_factory.PhysicalMilli(11)!=oneMm ||
           g_factory.PhysicalMilli(76)!=twoMm || !sample(10,0) || g_factory.PhysicalMilli(11) ||
           g_factory.PhysicalMilli(76)!=twoMm || !sample(75,0) || g_factory.PhysicalMilli(76)))return fail("ISO depth and release");
        if(!iso && (g_slotFactory[80]!=49 || !sample(80,units) || g_factory.PhysicalMilli(81)!=oneMm ||
           !sample(80,0) || g_factory.PhysicalMilli(81)))return fail("ANSI depth and release");
      }
    }
  }
  Clear();
  return replay.stops==replay.starts && !replay.unexpected && !Connected() && !g_token.load();
}
}
int RongYuanStream_TestAkko5075(bool v3) {
  if(v3) {
    if(!VerifyFactoryStream(2807,false,Akko5075Case::Factory))return 2;
  } else if(!VerifyFactoryStream(3779,false,Akko5075Case::Factory) ||
     !VerifyFactoryStream(3951,false,Akko5075Case::Factory) ||
     !VerifyFactoryStream(3964,true,Akko5075Case::Factory) ||
     !VerifyFactoryStream(4060,true,Akko5075Case::Factory))return 2;
  for(int i=1;i<=static_cast<int>(Akko5075Case::Cancel);++i)
    if(!VerifyFactoryStream(v3?2807:3779,false,static_cast<Akko5075Case>(i)))return 10+i;
  const char* line=v3?
      "AKKO_5075_V3_SELF_TEST=PASS scenarios=7 negatives=9 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n":
      "AKKO_5075_SELF_TEST=PASS scenarios=10 negatives=9 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  const auto size=static_cast<DWORD>(strlen(line));
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,size,&written,nullptr) && written==size?0:40;
}

int RongYuanStream_TestFun60UltraHe() {
  for(const auto board:{2381u,2387u}) {
    for(int i=0;i<=static_cast<int>(Akko5075Case::Cancel);++i)
      if(!VerifyFactoryStream(board,false,static_cast<Akko5075Case>(i)))return 10+i;
  }
  if(mg::Find(2381,0x3151,0x5030) || mg::Find(2387,0x3151,0x502d) ||
     mg::Find(2381,0x30fa,0x1440) || mg::Find(2387,0x3151,0x5038))return 32;
  const char line[]="FUN60_ULTRA_HE_SELF_TEST=PASS scenarios=14 negatives=22 revisions=2 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) && written==sizeof(line)-1?0:40;
}

int RongYuanStream_TestRoninHS65() {
  for(const auto board:{3669u,3934u}) {
    for(int i=0;i<=static_cast<int>(Akko5075Case::Cancel);++i)
      if(!VerifyFactoryStream(board,false,static_cast<Akko5075Case>(i)))return 10+i;
    if(mg::Find(board,0x3151,0x5030) || mg::Find(board,0x38ee,0x5029) ||
       halljoy::ry_receiver::Model(board,0x3151,0x502b))return 32;
  }
  const char line[]="RONIN_HS65_SELF_TEST=PASS scenarios=14 negatives=24 revisions=2 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1 keys=66\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) && written==sizeof(line)-1?0:40;
}

int RongYuanStream_TestGamaKayTk75Tmr4226() {
  for(int i=0;i<=static_cast<int>(Akko5075Case::Cancel);++i)
    if(!VerifyFactoryStream(4226,false,static_cast<Akko5075Case>(i)))return 10+i;
  if(mg::Find(4226,0x3151,0x502f) || mg::Find(4227,0x3151,0x5030) ||
     halljoy::ry_receiver::Model(4226,0x3151,0x502b) ||
     !halljoy::ry_receiver::Model(4226,0x3151,0x5038))return 32;
  const char line[]="GAMAKAY_TK75_TMR_SELF_TEST=PASS scenarios=7 negatives=12 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) && written==sizeof(line)-1?0:40;
}

int RongYuanStream_TestM1V5Tmr() {
  for(const auto board:{2247u,2536u,2679u,2949u,4158u,4211u,4212u}) {
    const bool iso=board==2536 || board==4158 || board==4211;
    for(int i=0;i<=static_cast<int>(Akko5075Case::Cancel);++i)
      if(!VerifyFactoryStream(board,iso,static_cast<Akko5075Case>(i)))return 10+i;
  }
  if(mg::Find(2819,0x3151,0x5030) || mg::Find(4211,0x38ee,1) || mg::Find(4158,0x38ee,0x0040))
    return 32;
  const auto ansi=halljoy::layout_identity::Token("rongyuan-stream","RY1B-2949");
  const auto* ansiPreset=halljoy::layout_identity::Match(ansi);
  if(!ansiPreset || wcscmp(ansiPreset,L"MonsGeek M1 V5 TMR ANSI") ||
     halljoy::keyboard_support::NativeNotice(22,ansi,true,0x5030))return 33;
  const char line[]="M1_V5_TMR_SELF_TEST=PASS scenarios=49 negatives=64 revisions=7 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) && written==sizeof(line)-1?0:40;
}
