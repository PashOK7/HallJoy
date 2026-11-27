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
    if(mode==Akko5075Case::Sparse)assignments[4*2+2]=4;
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
        break;
      }
      case 0x80:r[1]=0x80;break;
      case 0xe6:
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
bool VerifyAkko5075(unsigned board,bool iso,Akko5075Case mode) {
  Clear();
  g_reconcile.Reset();
  NativeAnalogRouting_Reset();
  Candidate candidate{};
  candidate.attributes.VendorID=0x38ee;
  candidate.attributes.ProductID=1;
  candidate.path=L"akko5075_fixture_control";candidate.inputPath=L"akko5075_fixture_input";
  const auto fail=[&](const char* stage) {
    char message[120]{};
    const int length=_snprintf_s(message,_TRUNCATE,"Akko 5075 replay board=%u case=%u stage=%s\n",
        board,static_cast<unsigned>(mode),stage);
    DWORD written=0;
    if(length>0)WriteFile(GetStdHandle(STD_ERROR_HANDLE),message,static_cast<DWORD>(length),&written,nullptr);
    return false;
  };
  const auto* model=mg::Find(board,0x38ee,1);
  if(!model || !mg::Candidate(0x38ee,1) || mg::Find(board,0x38ee,3))return fail("candidate");
  if(mode==Akko5075Case::ControlClaim || mode==Akko5075Case::InputClaim)
    NativeAnalogRouting_Claim(0x38ee,1,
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
      const unsigned count=iso?83u:82u;
      const unsigned units=mode==Akko5075Case::Factory?1000:mode==Akko5075Case::DefaultScale?100:200;
      if(!waiting || Connected() || session.Poisoned() || replay.starts!=1 || session.units!=units ||
         !preset || wcscmp(preset,iso?L"Akko 5075 V5 HE ISO":L"Akko 5075 V5 HE ANSI") ||
         !layout.complete || layout.count!=count || g_mapped.load()!=count)return fail("layout or precision");
      halljoy::native_layout::activeToken.store(token);
      const auto expected=mode==Akko5075Case::Sparse || mode==Akko5075Case::Duplicate?4:mode==Akko5075Case::Unbound?0:43;
      if(g_slotAssigned[2]!=expected || g_slotFactory[10]!=(iso?100:0) || g_slotFactory[75]!=(iso?50:0))return fail("matrix");
      const auto sample=[&](unsigned slot,unsigned raw) {
        const unsigned char packet[32]={5,0x1b,static_cast<unsigned char>(raw),
          static_cast<unsigned char>(raw>>8),static_cast<unsigned char>(slot)};
        std::uint16_t hid=0;unsigned milli=0;
        return ConsumeWired(session,packet,sizeof(packet),waiting,hid,milli,NowUs());
      };
      if(!sample(126,0) || !waiting || !sample(2,0) || waiting || !Connected())return fail("first physical zero");
      NativeAnalogBackendTelemetry telemetry{};
      Telemetry(&telemetry);
      const auto* expectedStatus=board==3951?L"Akko 5075 V5 HE: USB analog stream":
          L"Akko 5075 V5 HE: USB analog stream; hardware/range validation pending";
      if(telemetry.verifiedBoardId!=board || wcscmp(telemetry.status,expectedStatus))return fail("board notice");
      if(!sample(2,units) || !sample(8,2*units) || g_factory.PhysicalMilli(3)!=303 ||
         g_factory.PhysicalMilli(9)!=606 || g_assigned.PhysicalMilli(3)!=(expected?303:0))return fail("press and chord");
      if(!sample(2,0) || g_factory.PhysicalMilli(3) || g_factory.PhysicalMilli(9)!=606 ||
         !sample(8,0) || g_factory.PhysicalMilli(9) || sample(128,0) || sample(2,6*units+1))return fail("release and bounds");
      if(!sample(2,33*units/10) || g_factory.PhysicalMilli(3)!=1000 || !sample(2,0))return fail("full scale");
    }
  }
  Clear();
  return replay.stops==replay.starts && !replay.unexpected && !Connected() && !g_token.load();
}
}
int RongYuanStream_TestAkko5075() {
  if(!VerifyAkko5075(3779,false,Akko5075Case::Factory) ||
     !VerifyAkko5075(3951,false,Akko5075Case::Factory) ||
     !VerifyAkko5075(3964,true,Akko5075Case::Factory) ||
     !VerifyAkko5075(4060,true,Akko5075Case::Factory))return 2;
  for(int i=1;i<=static_cast<int>(Akko5075Case::Cancel);++i)
    if(!VerifyAkko5075(3779,false,static_cast<Akko5075Case>(i)))return 10+i;
  const char line[]="AKKO_5075_SELF_TEST=PASS scenarios=10 negatives=9 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0 layout_auto=1\n";
  DWORD written=0;
  return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),line,sizeof(line)-1,&written,nullptr) &&
    written==sizeof(line)-1?0:40;
}
