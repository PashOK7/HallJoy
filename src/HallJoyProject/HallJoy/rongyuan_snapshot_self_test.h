#pragma once
// Isolated production-image scenarios. Only the Feature transport is a private
// pipe; Run/Proof/Map/Travel/Publish/cleanup are the normal compiled backend.
struct SnapshotFixture {
  const char* name;
  unsigned variant;
};
inline constexpr SnapshotFixture kSnapshotPositive[] = {
  {"tester_3131_factory",0},{"all_aliases",1},{"all_unbound",2},
  {"single_bound",3},{"unknown_actions",4},{"physical_remap",5},
  {"nonphysical_poison",6},{"malformed_assignment",7},{"missing_profile",8},
  {"legacy_no_feature",9},{"precision_1000",10},{"layout_cache_full",11},
  {"incomplete_assignments",12},{"new_firmware_version",13},
  {"late_live_completion",14},{"empty_page_echo",15},{"stale_then_recovered",16}};
inline constexpr SnapshotFixture kSnapshotNegative[] = {
  {"foreign_board",100},{"foreign_pid",101},{"wrong_collection",102},
  {"transport_open_failure",103},{"unsupported_units",104},
  {"invalid_depth",105},{"echo_only_depth",106},{"short_feature",107},
  {"inconsistent_board",108},{"ownership_collision",109},{"cancelled",110},
  {"live_corrupt_depth",111},{"cancel_pending_echo",112}};
inline constexpr SnapshotFixture kSnapshotYcPositive[] = {
  {"cached_previous_replies",17},{"old_nonce_then_recovered",18},
  {"control_like_cache_prefix",19},{"late_legacy_metadata",20}};
inline constexpr SnapshotFixture kSnapshotYcNegative[] = {
  {"cancel_uncorrelated_nonce",113},{"cancel_retained_page",114}};
struct SnapshotFixtureResult {
  bool okay=true,zero=false,multiple=false,independentRelease=false,released=false;
  unsigned depth=0,commands=0,identity=0;
  bool delayed=false,noOverwrite=true,stale=false,retained=false,nonceMiss=false;
};
bool FixtureTransfer(HANDLE handle,bool write,mg::Report& report,DWORD length=65) {
  HidIoOperation op(handle);DWORD error=0,done=0;
  auto start=write?op.StartWrite(report.data(),length,&error):op.StartRead(report.data(),65,&error);
  if(start==HidIoOperation::StartResult::Failed) return false;
  if(start==HidIoOperation::StartResult::Pending && op.Wait(2000)!=WAIT_OBJECT_0) {
    op.CancelAndDrain(&done,&error);return false;
  }
  return op.Finish(&done,&error,false) && done==(write?length:65);
}
bool SnapshotFixtureCase(SnapshotFixture f,unsigned boardId) {
  const auto* fixtureModel=mg::Find(boardId);if(!fixtureModel)return false;
  const auto& matrix=*fixtureModel->matrix;unsigned physicalCount=0;
  for(unsigned slot=0;slot<128;++slot)physicalCount+=mg::Decode(matrix.data()+slot*4)!=0;
  if(boardId==3091 && f.variant==0)f.name="tester_fun68_3091_factory";
  if(boardId==3163 && f.variant==0)f.name="tester_akko3163_factory";
  if(boardId==3113 && f.variant==0)f.name="tester_3113_factory";
  Clear();g_stop=false;NativeAnalogRouting_Reset();
  {std::lock_guard<std::mutex> lock(g_evidenceLock);g_evidence={};}
  const bool positive=f.variant<100;
  const bool yc=mg::Cache1674(boardId);
  if(yc && f.variant==0)f.name="tester_mg75s_factory";
  if(yc && f.variant==15)f.name="catalog_pid_alias";
  Candidate c; c.privatePipe=true;c.attributes.VendorID=0x3151;
  c.attributes.ProductID=f.variant==101?0x5030:yc?(f.variant==15?0x4035:0x5009):0x5029;
  c.attributes.VersionNumber=f.variant==13?0x717:0x104;
  c.caps.UsagePage=0xffff;c.caps.Usage=f.variant==102?1:2;c.caps.FeatureReportByteLength=65;
  c.path=LR"(\\.\pipe\HallJoy-Akko3131-)"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(f.variant);
  SnapshotFixtureResult result;
  std::array<halljoy::native_layout::Snapshot,16> savedLayouts{};
  if(f.variant==11) {
    std::lock_guard<std::mutex> lock(halljoy::native_layout::mutex);
    savedLayouts=halljoy::native_layout::sources;
    for(unsigned i=0;i<16;++i) halljoy::native_layout::sources[i].token=i+1;
  }
  if(f.variant==103 || f.variant==102 || f.variant==110) {
    if(f.variant==110) g_stop=true;
    Run(c);
    const bool pass=!Connected() && !g_factory.Owns(26);
    g_stop=false;NativeAnalogRouting_Reset();return pass;
  }
  if(f.variant==109) NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,c.path.c_str(),NativeAnalogProtocol::RongYuanStream);
  Handle server(CreateNamedPipeW(c.path.c_str(),PIPE_ACCESS_DUPLEX|FILE_FLAG_OVERLAPPED|FILE_FLAG_FIRST_PIPE_INSTANCE,
      PIPE_TYPE_BYTE|PIPE_READMODE_BYTE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,1,4096,4096,0,nullptr));
  if(!server) {wprintf(L"AKKO3131_PIPE_FAILED=%lu\n",GetLastError());return false;}
  std::thread responder([&] {
    Handle event(CreateEventW(nullptr,TRUE,FALSE,nullptr));OVERLAPPED connect{};connect.hEvent=event.v;
    const BOOL linked=ConnectNamedPipe(server.v,&connect);const auto error=linked?0:GetLastError();
    if(!linked && error!=ERROR_PIPE_CONNECTED) {
      DWORD transferred=0;
      if(error!=ERROR_IO_PENDING || WaitForSingleObject(event.v,2000)!=WAIT_OBJECT_0 ||
         !GetOverlappedResult(server.v,&connect,&transferred,FALSE)) {result.okay=false;return;}
    }
    unsigned units=yc?10:f.variant==10?1000:200;
    mg::Report previous{};bool havePrevious=false;
    while(!g_stop.load()) {
      mg::Report request{},reply{};
      if(!FixtureTransfer(server.v,false,request)) break;
      ++result.commands;
      unsigned checksum=0;for(unsigned i=1;i<=8;++i)checksum+=request[i];
      if((checksum&255)!=255 || request[0]) {result.okay=false;break;}
      const auto cmd=request[1];
      const unsigned page=yc && cmd==0x89?request[3]:request[4];
      if(cmd==0x8f) {
        ++result.identity;unsigned board=f.variant==100?3132:boardId;
        if(f.variant==108 && result.identity>1) board=3132;
        reply[1]=0x8f;for(unsigned i=0;i<4;++i)reply[2+i]=std::uint8_t(board>>(8*i));
        const unsigned version=yc?0x70:f.variant==13?0x717:boardId==3091?0x505:boardId==3113?0x510:0x509;reply[8]=std::uint8_t(version&255);reply[9]=std::uint8_t(version>>8);
      } else if(cmd==0x80 && yc) {
        reply=request;reply[1]=0x80;reply[2]=f.variant==104?1:0;reply[3]=2;
        if(!std::all_of(request.begin()+25,request.end(),[](std::uint8_t v){return v==255;})) result.okay=false;
      } else if(cmd==0xe6) {
        if(f.variant!=9) {reply[1]=0xe6;reply[2]=0xaa;reply[3]=f.variant==104?7:f.variant==10?2:1;}
      } else if(yc?cmd==0x85:cmd==0x84) {
        if(request[2]!=255) result.okay=false;
        if(f.variant!=8) {reply[1]=yc?0x85:0x84;reply[2]=2;}
      } else if(yc?cmd==0x89:cmd==0x8a) {
        if(yc && (request[2]!=2 || request[3]>7 || request[4])) result.okay=false;
        auto assigned=matrix;
        for(unsigned slot=0;slot<128;++slot) {
          const bool physical=mg::Decode(matrix.data()+4*slot)!=0;
          if((f.variant==1 || f.variant==2 || f.variant==3 || f.variant==4) && physical) {
            assigned[slot*4]=f.variant==4?0x20:0;assigned[slot*4+1]=0;
            assigned[slot*4+2]=f.variant==1?132:f.variant==3 && slot==14?26:0;
            assigned[slot*4+3]=0;
          }
          if(f.variant==5 && physical && assigned[slot*4+2]==26) assigned[slot*4+2]=82;
          if(f.variant==6 && !physical) {assigned[slot*4]=0x20;assigned[slot*4+1]=251;}
        }
        std::copy_n(assigned.begin()+page*64,64,reply.begin()+1);
        if(f.variant==7 || (f.variant==12 && page==4)) reply[1]=255;
      } else if(cmd==0xe5 && request[3]==1 &&
          (yc?(request[2]==7 && page>=107 && page<=108):(request[2]==0xfe && page<4))) {
        const unsigned transaction=result.depth++;
        const unsigned n=yc?(transaction/2)*4:transaction;
        const bool check= !yc || transaction%2==0;
        if(n==8 && check) {
          if(yc) {std::lock_guard<std::mutex> lock(g_evidenceLock);result.okay=result.okay && g_evidence.usb==c.attributes.VersionNumber;}
          const auto expectedToken=boardId==3091
              ? halljoy::layout_identity::Token("rongyuan-stream","RY1B-2811")
              : halljoy::layout_identity::Token("rongyuan-snapshot",fixtureModel->product);
          result.zero=Connected() && expectedToken && g_token.load()==expectedToken && g_mapped.load()==physicalCount;
          for(unsigned slot=0;slot<128;++slot) if(mg::Decode(matrix.data()+slot*4))
            result.zero=result.zero && !g_factory.PhysicalMilli(std::uint8_t(slot+1));
        }
        if((n==12 || n==16 || n==20) && check) {
          bool values=true;
          for(unsigned slot=0;slot<128;++slot) if(mg::Decode(matrix.data()+slot*4)) {
            const auto hid=mg::Decode(matrix.data()+slot*4);
            unsigned raw=(units*fixtureModel->rangeUm/1000)*(slot%5+1)/5;
            if(n==16 && hid==26)raw=0;
            if(n==20)raw=0;
            values=values && g_factory.PhysicalMilli(std::uint8_t(slot+1))==mg::Normalize(raw,units,fixtureModel->rangeUm);
          }
          if(n==12) {
            result.multiple=values && g_factory.Active(GetTickCount64())==physicalCount;
            halljoy::native_layout::activeToken=g_token.load();
            if(boardId==3091 || boardId==3163) {
              const auto* preset=halljoy::layout_identity::Match(g_token.load());
              const auto* expected=boardId==3163?L"Akko MOD68 HE ANSI":L"MonsGeek FUN68 HE ANSI";
              result.multiple=result.multiple && physicalCount==68 && preset && wcscmp(preset,expected)==0;
            }
            if(boardId==3163) {
              const auto notice=halljoy::keyboard_support::NativeNotice(
                  static_cast<unsigned>(NativeAnalogProtocol::RongYuanSnapshot),g_token.load(),
                  Connected(),c.attributes.ProductID);
              result.multiple=result.multiple && c.attributes.ProductID==0x5029 && notice==0;
            }
            if(f.variant==1) result.multiple=result.multiple && Get(132)==1000;
            else if(f.variant==2 || f.variant==4) result.multiple=result.multiple && !Owns(26);
            else result.multiple=result.multiple && (f.variant==5?Owns(82):Owns(26));
          }
          if(n==16) result.independentRelease=values && g_factory.Active(GetTickCount64())==physicalCount-1;
          if(n==20) result.released=values && !g_factory.Active(GetTickCount64());
        }
        if(!yc) for(unsigned i=0;i<32;++i) {
          const auto slot=unsigned(page)*32+i;
          const auto hid=mg::Decode(matrix.data()+slot*4);
          unsigned raw=0;
          if(n>=8 && n<16 && hid) raw=(units*fixtureModel->rangeUm/1000)*(slot%5+1)/5;
          if(n>=12 && n<16 && hid==26) raw=0;
          if(f.variant==6 && !hid) raw=65535;
          reply[1+2*i]=std::uint8_t(raw&255);reply[2+2*i]=std::uint8_t(raw>>8);
        }
        if(yc) {
          reply.fill(255);reply[0]=0;
          if(f.variant==19 && page==107) {reply[1]=0x80;reply[2]=0;reply[3]=2;}
          for(unsigned i=0;i<64;++i) {
            const int slot=int((page-107)*64+i)-13;
            if(slot<0 || slot>=126) continue;
            const auto hid=mg::Decode(matrix.data()+unsigned(slot)*4);
            unsigned raw=n>=8 && n<16 && hid?(units*fixtureModel->rangeUm/1000)*(unsigned(slot)%5+1)/5:0;
            if(n>=12 && n<16 && hid==26) raw=0;
            if(f.variant==6 && !hid) raw=255;
            reply[1+i]=std::uint8_t(raw);
          }
        }
        const bool delay=check && ((f.variant==14 && n==8) || (!yc && f.variant==15 && n==7) ||
                         ((f.variant==16 || f.variant==112) && n==12));
        if(delay) {
          // Push real GET completions containing the still-unprocessed SET.
          // Cross both the former query deadline and (when requested) sample
          // freshness. Any queued SET means the pending page was overwritten.
          const auto start=GetTickCount64();const unsigned wait=f.variant>=16?190:80;
          result.delayed=true;result.noOverwrite=true;
          do {
            auto echo=request;
            if(f.variant==14) {
              echo={}; // A stale, valid-looking zero payload with new header.
              std::copy_n(request.begin(),9,echo.begin());
            }
            if(!FixtureTransfer(server.v,true,echo)) {result.okay=false;break;}
            DWORD queued=0;
            if(!PeekNamedPipe(server.v,nullptr,0,nullptr,&queued,nullptr) || queued) result.noOverwrite=false;
            if(GetTickCount64()-start>kFreshMs+10) {
              result.stale=!Connected() && !Get(26) && !Get(4);
            }
            Sleep(2);
          } while(GetTickCount64()-start<wait && !g_stop.load());
          if(f.variant==112) {g_stop=true;break;}
        }
        if(f.variant==105 || (f.variant==111 && n==12)) {
          if(yc) reply[14]=255;
          else for(unsigned i=0;i<32;++i)
            if(mg::Decode(matrix.data()+(page*32+i)*4)) {reply[2+2*i]=255;break;}
        }
        if(f.variant==106) reply=request;
        if(f.variant==107) {
          FixtureTransfer(server.v,true,reply,20);break;
        }
        if(n>=20 && (!yc || page==108)) g_stop=true;
      } else {result.okay=false;break;}
      if(yc && cmd!=0x8f && havePrevious && !g_stop.load()) {
        // Model the real GET buffer: it retains the last completed response,
        // not the new SET header. Every opaque query is preceded by a nonce
        // fence; returning the old, plausible data must not issue another SET.
        auto old=previous;unsigned wait=0;
        if(f.variant==17 && cmd==0x80 && result.depth==0 && !result.delayed) wait=80;
        if((f.variant==18 || f.variant==113) && cmd==0x80 && result.depth==7) {
          old=reply;old[9]^=1;wait=190;result.nonceMiss=true;
        }
        if(f.variant==114 && cmd==0xe5 && result.depth==7) wait=190;
        if(f.variant==20 && (cmd==0x85 || cmd==0x89)) wait=70;
        if(wait) result.delayed=true;
        const auto start=GetTickCount64();result.retained=true;
        do {
          if(!FixtureTransfer(server.v,true,old)) {result.okay=false;break;}
          DWORD queued=0;
          if(!PeekNamedPipe(server.v,nullptr,0,nullptr,&queued,nullptr) || queued) result.noOverwrite=false;
          if(wait && GetTickCount64()-start>kFreshMs+10) result.stale=!Connected() && !Get(26) && !Get(4);
          Sleep(2);
        } while(!g_stop.load() && GetTickCount64()-start<wait);
        if(f.variant==113 || f.variant==114) {
          if(wait) {g_stop=true;break;}
        }
      }
      if(!FixtureTransfer(server.v,true,reply)) break;
      previous=reply;havePrevious=true;
    }
  });
  Run(c);
  g_stop=true;CancelIoEx(server.v,nullptr);DisconnectNamedPipe(server.v);
  responder.join();
  bool pass=result.okay && !Connected() && !g_factory.Owns(26) && !g_assigned.Owns(26) && g_active==INVALID_HANDLE_VALUE && !g_token.load();
  if(positive) {
    pass=pass && result.zero && result.multiple && result.independentRelease && result.released;
    if(f.variant>=14 && f.variant<=16 && !(yc && f.variant==15)) pass=pass && result.delayed && result.noOverwrite;
    if(yc) pass=pass && result.retained && result.noOverwrite;
    if(yc && (f.variant==17 || f.variant==18 || f.variant==20)) pass=pass && result.delayed;
    if(yc && f.variant==18) pass=pass && result.stale && result.nonceMiss;
    if(f.variant==16) pass=pass && result.stale;
  }
  else if(f.variant==111) pass=pass && result.zero && result.multiple && result.depth==(yc?7u:13u);
  else if(f.variant==112) pass=pass && result.zero && result.multiple && result.depth==(yc?7u:13u) && result.delayed && result.noOverwrite && result.stale;
  else if(yc && (f.variant==113 || f.variant==114)) pass=pass && result.zero && result.multiple && result.delayed && result.noOverwrite && result.stale && (f.variant==114 || result.nonceMiss);
  else if(f.variant==105 || f.variant==106 || f.variant==107) pass=pass && result.depth==1;
  else pass=pass && result.depth==(f.variant==109?(yc?2u:4u):0u);
  if(f.variant==11) {
    std::lock_guard<std::mutex> lock(halljoy::native_layout::mutex);
    halljoy::native_layout::sources=savedLayouts;
  }
  g_stop=false;NativeAnalogRouting_Reset();
  if(!pass) wprintf(L"AKKO3131_CASE_FAIL=%hs commands=%u depth=%u zero=%u multikey=%u independent=%u release=%u server=%u delayed=%u ordered=%u stale=%u\n",
    f.name,result.commands,result.depth,result.zero,result.multiple,result.independentRelease,result.released,result.okay,result.delayed,result.noOverwrite,result.stale);
  return pass;
}
bool SnapshotSelfTest(unsigned boardId) {
  for(const auto& f:kSnapshotPositive) if(!SnapshotFixtureCase(f,boardId)) return false;
  for(const auto& f:kSnapshotNegative) if(!SnapshotFixtureCase(f,boardId)) return false;
  if(boardId==1674) {
    for(const auto& f:kSnapshotYcPositive) if(!SnapshotFixtureCase(f,boardId)) return false;
    for(const auto& f:kSnapshotYcNegative) if(!SnapshotFixtureCase(f,boardId)) return false;
  }
  return true;
}
