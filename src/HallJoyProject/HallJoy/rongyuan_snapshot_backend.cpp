#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
// clang-format off: Windows HID headers require this dependency order.
#include "ui_language.h"
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <winioctl.h>
#include <hidclass.h>
// clang-format on
#include "rongyuan_snapshot_backend.h"
#include "debug_log.h"
#include "generated/layout_pipeline/identities.h"
#include "hid_io_operation.h"
#include "native_analog_routing.h"
#include "native_layout_state.h"
#include "physical_analog_state.h"
#include "rongyuan_snapshot_protocol.h"
#include "support_log.h"
#include "support_notice_catalog.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <cwctype>
#include <chrono>
#include <cstdio>
#include <shellapi.h>
#include <thread>
#include <mutex>
#include <process.h>
#include <string>
#include <vector>
#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")
namespace {
namespace mg = halljoy::rongyuan;
constexpr DWORD kStopTimeoutMs = 3000;
constexpr ULONGLONG kFreshMs = 150;
std::atomic<bool> g_running{false}, g_stop{false}, g_present{false},
    g_connected{false};
// Windows reported a sharing or access conflict on the exclusive open.
std::atomic<bool> g_busy{false};
std::atomic<std::uint64_t> g_token{0}, g_ok{0}, g_bad{0}, g_last{0};
std::atomic<std::uint32_t> g_avgUs{0}, g_maxUs{0};
std::atomic<unsigned> g_board{0}, g_units{0}, g_mapped{0}, g_pid{0};
std::atomic<unsigned> g_inventoryPid{0};
std::atomic<std::uint64_t> g_topology{0};
std::mutex g_service, g_activeLock;
HANDLE g_thread = nullptr, g_wake = nullptr, g_active = INVALID_HANDLE_VALUE;
halljoy::physical_analog::Publication g_factory, g_assigned;
bool FreshConnection() {
  const auto last=g_last.load(),now=GetTickCount64();
  return g_connected.load() && last && now>=last && now-last<=kFreshMs;
}
#include "rongyuan_snapshot_evidence.h"
bool Remapped() {
  return halljoy::native_layout::UsesRemapping(g_token.load());
}
std::uint64_t HashPath(const std::wstring &s) {
  std::uint64_t h = 1469598103934665603ull;
  for (auto c : s) {
    h ^= static_cast<std::uint16_t>(towlower(c));
    h *= 1099511628211ull;
  }
  return h;
}
struct Handle {
  HANDLE v = INVALID_HANDLE_VALUE;
  Handle() = default;
  explicit Handle(HANDLE x) : v(x) {}
  ~Handle() {
    if (v != INVALID_HANDLE_VALUE)
      CloseHandle(v);
  }
  Handle(const Handle &) = delete;
  Handle &operator=(const Handle &) = delete;
  Handle(Handle &&x) noexcept : v(x.v) { x.v = INVALID_HANDLE_VALUE; }
  Handle &operator=(Handle &&x) noexcept {
    if (this != &x) {
      if (v != INVALID_HANDLE_VALUE)
        CloseHandle(v);
      v = x.v;
      x.v = INVALID_HANDLE_VALUE;
    }
    return *this;
  }
  explicit operator bool() const { return v != INVALID_HANDLE_VALUE; }
};
struct Candidate {
  std::wstring path;
  HIDD_ATTRIBUTES attributes{};
  HIDP_CAPS caps{};
  bool privatePipe = false; // Explicit isolated self-test transport only.
};

bool Feature(HANDLE h, bool write, mg::Report &data, bool privatePipe, DWORD& error) {
  HidIoOperation op(h);
  DWORD done = 0;
  error = ERROR_SUCCESS;
  const auto start = privatePipe
      ? (write ? op.StartWrite(data.data(),65,&error) : op.StartRead(data.data(),65,&error))
      : op.StartControl(write ? IOCTL_HID_SET_FEATURE : IOCTL_HID_GET_FEATURE,
                        data.data(),65,write ? nullptr : data.data(),write ? 0 : 65,&error);
  if (start == HidIoOperation::StartResult::Failed)
    return false;
  if (start == HidIoOperation::StartResult::Pending &&
      op.Wait(50) != WAIT_OBJECT_0) {
    op.CancelAndDrain(&done, &error);
    error=WAIT_TIMEOUT;
    return false;
  }
  if(!op.Finish(&done,&error,false)) return false;
  if(!write && (done != (privatePipe?65u:64u) || data[0]!=0)) {
    Record("feature_frame","short_or_report_id",0,0,ERROR_INVALID_DATA,done|(unsigned(data[0])<<16));
    error=ERROR_INVALID_DATA;return false;
  }
  return true;
}

std::vector<Candidate> Enumerate(bool log) {
  GUID guid{};
  HidD_GetHidGuid(&guid);
  HDEVINFO set = SetupDiGetClassDevsW(&guid, nullptr, nullptr,
                                      DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
  if (set == INVALID_HANDLE_VALUE)
    return {};
  std::vector<Candidate> out;
  for (DWORD i = 0;; ++i) {
    SP_DEVICE_INTERFACE_DATA iface{};
    iface.cbSize = sizeof(iface);
    if (!SetupDiEnumDeviceInterfaces(set, nullptr, &guid, i, &iface)) {
      if (GetLastError() == ERROR_NO_MORE_ITEMS)
        break;
      continue;
    }
    DWORD bytes = 0;
    SetupDiGetDeviceInterfaceDetailW(set, &iface, nullptr, 0, &bytes, nullptr);
    if (bytes < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W))
      continue;
    std::vector<std::uint8_t> mem(bytes);
    auto *detail =
        reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W *>(mem.data());
    detail->cbSize = sizeof(*detail);
    if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, bytes, nullptr,
                                          nullptr))
      continue;
    Handle meta(CreateFileW(detail->DevicePath, 0,
                            FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr));
    if (!meta)
      continue;
    HIDD_ATTRIBUTES a{};
    a.Size = sizeof(a);
    if (!HidD_GetAttributes(meta.v, &a) || a.VendorID != mg::kVendorId ||
        !mg::CandidatePid(a.ProductID))
      continue;
    PHIDP_PREPARSED_DATA pp = nullptr;
    if (!HidD_GetPreparsedData(meta.v, &pp))
      continue;
    HIDP_CAPS caps{};
    const NTSTATUS status = HidP_GetCaps(pp, &caps);
    HidD_FreePreparsedData(pp);
    const bool exact = status == HIDP_STATUS_SUCCESS &&
                       (caps.UsagePage == 0xffff || caps.UsagePage == 0xff00) &&
                       caps.Usage == 2 && caps.FeatureReportByteLength == 65;
    if (log)
      DebugLog_Write(
          L"[rongyuan.snapshot.enumerate] path_hash=%016llX version=%04X "
          L"exact=%d",
          static_cast<unsigned long long>(HashPath(detail->DevicePath)),
          a.VersionNumber, exact ? 1 : 0);
    if (a.ProductID==0x5029 && log)
      Record("collection",exact?"eligible":"wrong_collection",0,0,0,
             (unsigned(caps.FeatureReportByteLength)<<16)|caps.Usage);
    if (exact)
      out.push_back({detail->DevicePath, a, caps});
  }
  SetupDiDestroyDeviceInfoList(set);
  return out;
}

class Session {
public:
  const mg::Model *model = nullptr;
  unsigned units = 0;
  bool rejectedIdentity = false;
  bool privatePipe() const {return candidate.privatePipe;}
  unsigned pid() const {return candidate.attributes.ProductID;}
  bool Healthy() const {return !poisoned;}
  unsigned usbVersion() const {return candidate.attributes.VersionNumber;}
  explicit Session(const Candidate &c,bool canWait=true) : candidate(c),waitReady(canWait) {}
  // RFv2.00 command80 changes only payload1/2. Its unused payload8..63
  // returns unchanged (exact handler replay), so a nonce and poison tail prove
  // completion without accepting a cached previous response as fresh depth.
  bool Fence() {
    auto request=mg::Request(0x80);
    std::fill(request.begin()+9,request.end(),std::uint8_t{255});
    static std::atomic<std::uint64_t> sequence{[] {
      LARGE_INTEGER stamp{};QueryPerformanceCounter(&stamp);
      return static_cast<std::uint64_t>(stamp.QuadPart) ^ (std::uint64_t(GetCurrentProcessId())<<32);
    }()};
    const auto nonce=++sequence;
    for(unsigned i=0;i<8;++i) request[9+i]=std::uint8_t(nonce>>(8*i));
    mg::Report response{};
    {std::lock_guard<std::mutex> lock(g_evidenceLock);++g_evidence.fences;}
    if(!Query(request,response,[&](const mg::Report& x) {
      return x[0]==0 && x[1]==0x80 && (x[2] || x[3]) &&
        std::equal(request.begin()+9,request.end(),x.begin()+9);
    })) return false;
    const unsigned version=response[2]|(unsigned(response[3])<<8);
    {std::lock_guard<std::mutex> lock(g_evidenceLock);g_evidence.rf=version;}
    if(version!=0x0200) {
      rejectedIdentity=true;Record("rf_layout","unsupported_cache_layout",0x80,0,0,version);return false;
    }
    return true;
  }
  static bool FenceReply(const mg::Report& x) {
    return !x[0] && x[1]==0x80 && (x[2] || x[3]) &&
      std::all_of(x.begin()+25,x.end(),[](std::uint8_t v){return v==255;});
  }
  ~Session() {
    std::lock_guard<std::mutex> lock(g_activeLock);
    if (g_active == handle.v)
      g_active = INVALID_HANDLE_VALUE;
  }
  bool Open() {
    handle = Handle(CreateFileW(
        candidate.path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
    if (!handle)
      return false;
    std::lock_guard<std::mutex> lock(g_activeLock);
    g_active = handle.v;
    return true;
  }
  template <class Validate>
  bool Query(const mg::Report &request, mg::Report &reply, Validate valid,
             bool optional = false, bool liveTravel = false) {
    if (poisoned || g_stop.load()) {
      Record("request",g_stop.load()?"cancelled":"transport_poisoned",request[1],request[4]);
      return false;
    }
    auto tx = request;
    DWORD error=0;
    if (!Feature(handle.v, true, tx,candidate.privatePipe,error)) {
      Record(optional?"metadata_set":"feature_set","io_failed",request[1],request[4],error);
      if(!optional || (model && mg::Cache1674(model->board))) poisoned=true;
      return false;
    }
    const auto began = GetTickCount64(), deadline = began + 50;
    const bool travel=request[1]==0xe5 && request[3]==1 && (request[2]==0xfe ||
      (model && mg::Cache1674(model->board) && request[2]==7));
    const bool yc=model && mg::Cache1674(model->board);
    unsigned echoes=0;bool echo=false,pending=false,staleRecorded=false;
    auto finishPending=[] {
      std::lock_guard<std::mutex> lock(g_evidenceLock);g_evidence.pending=false;
    };
    do {
      reply = {};
      if (!Feature(handle.v, false, reply,candidate.privatePipe,error)) {
        Record(optional?"metadata_get":"feature_get","io_failed",request[1],request[4],error);
        finishPending();
        if(!optional || yc) poisoned=true;
        return false;
      }
      // The SET request itself is visible in the firmware's shared GET buffer.
      // It is never depth data, including pages with no physical sensors.
      // Some transports retain the old payload tail while echoing the new
      // eight-byte command header. The header is sufficient to identify an
      // unprocessed request; plausible old depths must not pass as a new page.
      echo=(travel || yc) && std::equal(request.begin()+1,request.begin()+9,reply.begin()+1);
      const bool retained=yc && request[1]!=0x8f && havePrevious && reply==previous;
      const bool oldMarker=yc && (request[1]==0xe5 || request[1]==0x89) && FenceReply(reply);
      const bool uncorrelated=yc && request[1]==0x80 && !valid(reply);
      pending=echo || retained || oldMarker || uncorrelated;
      const auto age=GetTickCount64()-began;
      if(pending) {
        ++echoes;
        {std::lock_guard<std::mutex> lock(g_evidenceLock);
          g_evidence.echoes+=echo;g_evidence.retainedReads+=retained || oldMarker;
          g_evidence.markerMisses+=uncorrelated;g_evidence.pending=true;
          g_evidence.pendingCommand=request[1];g_evidence.pendingPage=request[4];g_evidence.pendingSince=began;
          g_evidence.pendingHeader=reply[1];
          if(yc && request[1]==0x80) {
            g_evidence.nonceMatched=0;g_evidence.tailMatched=0;
            for(unsigned i=9;i<17;++i) g_evidence.nonceMatched+=request[i]==reply[i];
            for(unsigned i=25;i<65;++i) g_evidence.tailMatched+=request[i]==reply[i];
          }}
        if((liveTravel || (yc && waitReady)) && age>kFreshMs && !staleRecorded) {
          Record("depth_wait",yc?"completion_pending":"request_echo_stale",request[1],request[4],0,unsigned(age));
          staleRecorded=true;
        }
      } else if (valid(reply)) {
        previous=reply;havePrevious=true;
        if(travel || yc) {
          std::lock_guard<std::mutex> lock(g_evidenceLock);
          g_evidence.pending=false;
          if(echoes) {++g_evidence.echoQueries;
            g_evidence.deferred+=age>=50;
            g_evidence.maxWaitMs=std::max(g_evidence.maxWaitMs,age);}
        }
        if(staleRecorded) Record("depth_wait",yc?"completion_recovered":"request_echo_completed",request[1],request[4],0,unsigned(age));
        return true;
      } else if(yc && optional) {
        // The completed nonce marker has disappeared and this is neither an
        // old response nor a request echo. Malformed optional metadata must
        // not trigger another GET/I/O timeout and poison valid physical reads.
        previous=reply;havePrevious=true;finishPending();
        Record("metadata_reply","fresh_invalid_factory_continue",request[1],request[4],0,reply[1]);
        return false;
      }
      // A live, proven sensor request retains exclusive ownership until ready.
      // Continue GET only; issuing a new SET would overwrite the pending page.
      // Engine-thread preparation stays bounded; proven YC completion runs on
      // its cancellable worker. Consumers expire old samples during a stall.
      if (g_wake && !candidate.privatePipe) WaitForSingleObject(g_wake,1);
      else Sleep(1);
    } while (!g_stop.load() && (GetTickCount64()<deadline || (liveTravel && echo) || (yc && waitReady && pending)));
    finishPending();
    Record(optional?"metadata_reply":"protocol_reply",g_stop.load()?"cancelled":"invalid_or_unready",
           request[1],request[4],0,unsigned(reply[0])|(unsigned(reply[1])<<8));
    if (!optional) poisoned = true;
    return false;
  }
  static unsigned slotForEvidence(unsigned page,unsigned i) {return page*32+i;}
  bool Travel(unsigned page, mg::Values &values, bool live = false) {
    if(model && mg::Cache1674(model->board)) {
      if(page>=4) return false;
      // One complete sweep, two fenced read-only pages; no monitor/calibration.
      // The reviewed RFv2.00 handler copies base0x214BF + page*64, exposing
      // the cache at0x22F8C through pages107/108, offset13. Every physical
      // slot is below115; page109 has no physical sensor and is not requested.
      if(page==0) {
        std::array<std::uint8_t,126> next{};
        static_assert([] {
          for(unsigned slot=115;slot<128;++slot)
            if(mg::Decode(mg::kMatrix1674.data()+slot*4)) return false;
          return true;
        }(),"YC1674 physical channels must fit the two reviewed pages");
        for(unsigned part=0;part<2;++part) {
          if(!Fence()) return false;
          mg::Report r{};
          const unsigned wirePage=107+part;bool reported=false;
          if(!Query(mg::Request(0xe5,7,1,std::uint8_t(wirePage)),r,[&](const mg::Report& x) {
            if(x[0]) return false;
            for(unsigned i=0;i<64;++i) {
              const int slot=int(part*64+i)-13;
              if(slot<0 || slot>=126) continue;
              if(mg::Decode(model->matrix->data()+unsigned(slot)*4) && x[1+i]>60) {
                if(!reported) {Record("depth_frame","physical_value_out_of_scale",0xe5,wirePage,0,unsigned(slot));reported=true;}
                return false;
              }
            }
            return true;
          },false,live)) return false;
          {std::lock_guard<std::mutex> lock(g_evidenceLock);++g_evidence.wirePages;}
          for(unsigned i=0;i<64;++i) {
            const int slot=int(part*64+i)-13;
            if(slot>=0 && slot<126) next[unsigned(slot)]=r[1+i];
          }
        }
        cache1674=next;
      }
      values={};
      for(unsigned i=0;i<32 && page*32+i<126;++i) values[i]=cache1674[page*32+i];
      return true;
    }
    mg::Report r{};bool reported=false;
    return Query(
        mg::Request(0xe5, 0xfe, 1, static_cast<std::uint8_t>(page)), r,
        [&](const auto &x) {
          if(model && mg::PhysicalMetadata(model->board)) {
            if(x[0] || !units || page>=4) return false;
            mg::Values next{};
            for(unsigned i=0;i<32;++i) {
              next[i]=std::uint16_t(x[1+2*i]|(x[2+2*i]<<8));
              if(mg::Decode(model->matrix->data()+(page*32+i)*4) && next[i]>6*units) {
                if(!reported) {Record("depth_frame","physical_value_out_of_scale",0xe5,page,0,slotForEvidence(page,i));reported=true;}
                return false;
              }
            }
            values=next;return true;
          }
          return mg::ParseTravel(x,units,values);
        },false,live && model && mg::PhysicalMetadata(model->board));
  }

private:
  Candidate candidate;
  Handle handle;
  bool poisoned = false,waitReady=true,havePrevious=false;
  mg::Report previous{};
  std::array<std::uint8_t,126> cache1674{};
};
void Clear() {
  g_connected.store(false);
  halljoy::native_layout::Clear(g_token.exchange(0));
  g_factory.Clear();
  g_assigned.Clear();
  g_last.store(0);
  {std::lock_guard<std::mutex> lock(g_evidenceLock);g_evidence.pending=false;}
}
bool Proof(Session &s,bool routingOnly=false) {
  Record("identity","attempt",0x8f);
  mg::Report r{};
  if (!s.Query(mg::Request(0x8f),r,[](const auto& x){return mg::Board(x)!=0;})) return false;
  s.model=mg::Find(mg::Board(r));
  if(!s.model || !mg::MatchesPid(*s.model,s.pid())) {
    s.rejectedIdentity=true;
    Record("identity","foreign_board_or_pid",0x8f,0,0,mg::Board(r));return false;
  }
  // YC1674 identity leaves payload7/8 untouched; they are not USBversion.
  const unsigned version=mg::Cache1674(s.model->board)?s.usbVersion():r[8]|(unsigned(r[9])<<8);
  if(mg::PhysicalMetadata(s.model->board)) {
    mg::Report repeated{};
    if(!s.Query(mg::Request(0x8f),repeated,[](const auto& x){return mg::Board(x)!=0;}) ||
       mg::Board(repeated)!=s.model->board) {
      s.rejectedIdentity=true;
      Record("identity","inconsistent_board",0x8f,0,0,mg::Board(repeated));return false;
    }
    std::lock_guard<std::mutex> lock(g_evidenceLock);
    const auto revision=g_evidence.revision+1;g_evidence={};g_evidence.revision=revision;
    g_evidence.board=s.model->board;g_evidence.pid=s.pid();g_evidence.usb=version;
  }
  // Routing preparation runs on the engine thread; RF/depth completion waits
  // belong to the cancellable backend worker after the exact board is known.
  if(routingOnly && mg::Cache1674(s.model->board)) return true;
  mg::Report features{};
  bool featureReply=false;
  if(mg::Cache1674(s.model->board)) {
    if(!s.Fence()) return false;
    Record("rf_layout","pinned_1674_v200_nonce",0x80,0,0,0x0200);
    s.units=10;
  } else {
  featureReply=s.Query(mg::Request(0xe6),features,
      [](const auto& x){return x[0]==0 && x[1]==0xe6 && x[2]==0xaa;},true);
  if(!featureReply) features={};
  s.units=mg::Units(version,features);
  }
  Record("precision",featureReply?"feature_reply":"documented_legacy_version",0xe6,0,0,s.units);
  if(!s.units) {s.rejectedIdentity=true;Record("precision","unsupported_units",0xe6,0,0,features[3]);return false;}
  if(mg::PhysicalMetadata(s.model->board)) {
    std::lock_guard<std::mutex> lock(g_evidenceLock);g_evidence.units=s.units;
  }
  for(unsigned page=0;page<4;++page) {
    mg::Values v{};Record("proof_page","attempt",0xe5,page);
    if(!s.Travel(page,v)) return false;
    Record("proof_page","valid_including_zero",0xe5,page);
  }
  Record("proof","ready",0xe5,0,0,s.model->board);return true;
}
bool Map(Session &s) {
  const bool permissive=mg::PhysicalMetadata(s.model->board);
  mg::Report r{};mg::Matrix assigned{};
  const bool yc=mg::Cache1674(s.model->board);
  if(yc && !s.Fence()) return false;
  // Legacy YC:85 reads the active profile,89(profile,page) the key matrix.
  // RY5088:84/FF and8A(profile,FF,page). These formats are not interchangeable.
  const unsigned profileCommand=yc?0x85:0x84,matrixCommand=yc?0x89:0x8a;
  Record("metadata_protocol",yc?"yc_85_89":"ry_84_8a",profileCommand);
  bool available=s.Query(mg::Request(std::uint8_t(profileCommand),255),r,
      [&](const auto& x){return x[0]==0 && x[1]==profileCommand && x[2]<8;},permissive);
  if(available) {
    const auto profile=r[2];
    for(unsigned page=0;page<8;++page) {
      if(yc && !s.Fence()) return false;
      const auto request=yc?mg::Request(0x89,profile,std::uint8_t(page)):
        mg::Request(0x8a,profile,255,static_cast<std::uint8_t>(page));
      if(!s.Query(request,r,mg::ValidAssignments,permissive)) {available=false;break;}
      std::copy(r.begin()+1,r.end(),assigned.begin()+64*page);
    }
  }
  if(!available && !permissive) return false;
  if(!available) assigned=*s.model->matrix;
  Record("map_policy",available?"assignments_available":"physical_factory_continue",matrixCommand);
  std::array<halljoy::native_layout::Key,128> keys{};unsigned count=0;
  for(unsigned slot=0;slot<128;++slot) {
    const auto factory=mg::Decode(s.model->matrix->data()+slot*4);
    if(!factory) continue;
    const auto action=mg::Decode(assigned.data()+slot*4);
    const auto id=static_cast<std::uint8_t>(slot+1);
    if(!g_factory.Bind(id,factory) || (action && !g_assigned.Bind(id,action))) {
      Record("publication","invalid_physical_binding",0,0,0,slot);return false;
    }
    keys[count++]={factory,action};
  }
  // The vendor Catalog uses Common68_K80X68 for both FUN68 revisions.
  // Reuse that preset only after this session proves the exact board and PID.
  const auto token=s.model->board==3091
      ? halljoy::layout_identity::Token("rongyuan-stream","RY1B-2811")
      : halljoy::layout_identity::Token("rongyuan-snapshot",s.model->product);
  const bool cached=halljoy::native_layout::Publish(token,keys.data(),count);
  if(!cached && !permissive) return false;
  Record("layout",cached?"published":"cache_unavailable_continue",0,0,0,count);
  g_token.store(token);g_pid.store(s.pid());g_board.store(s.model->board);g_units.store(s.units);g_mapped.store(count);
  if(permissive) {g_avgUs=0;g_maxUs=0;}
  if(permissive) {
    std::lock_guard<std::mutex> lock(g_evidenceLock);
    g_evidence.mapped=count;g_evidence.metadata=available?1:0;g_evidence.layout=cached?1:0;
  }
  return true;
}
void Publish(unsigned page, const mg::Values &values, std::uint64_t now) {
  const auto *model = mg::Find(g_board.load());
  if (!model)
    return;
  for (unsigned i = 0; i < 32; ++i) {
    const auto slot = page * 32 + i;
    if (!mg::Decode(model->matrix->data() + slot * 4))
      continue;
    const auto id = static_cast<std::uint8_t>(slot + 1);
    const auto value = mg::Depth(values[i], g_units.load(), model->rangeUm);
    g_factory.PublishDepth(id, value, now);
    g_assigned.PublishDepth(id, value, now);
  }
  if(mg::PhysicalMetadata(model->board)) ObservePage(page,values,*model);
  g_last.store(now);
  ++g_ok;
}
bool Run(const Candidate &c) {
  Clear();
  if(g_stop.load()) {Record("request","cancelled");return false;}
  if(c.attributes.VendorID!=mg::kVendorId ||
     !mg::CandidatePid(c.attributes.ProductID) ||
     (c.caps.UsagePage!=0xffff && c.caps.UsagePage!=0xff00) ||
      c.caps.Usage!=2 || c.caps.FeatureReportByteLength!=65) {
    Record("collection","wrong_collection");return false;
  }
  Session s(c);
  const char *phase = "open";
  const bool opened = s.Open();
  const DWORD openError = opened ? ERROR_SUCCESS : GetLastError();
  g_busy.store(!opened && NativeAnalog_IsAccessBusyError(openError));
  Record("open",opened?"success":"failed",0,0,openError,c.attributes.ProductID);
  if (!opened) {
    // Once per distinct error: the worker retries every second.
    static std::atomic<DWORD> lastError{ERROR_SUCCESS};
    if (lastError.exchange(openError) != openError)
      SupportLog_Event("rongyuan_snapshot.open_failed", 0, SupportLog_Win32(openError));
  }
  const bool ready = opened && (phase = "identity proof", Proof(s)) &&
                     (phase = "assignments", Map(s));
  if (!ready) {
    ++g_bad;
    DebugLog_Write(L"[rongyuan.snapshot] admission failed phase=%hs error=%lu",
                   phase, opened ? GetLastError() : openError);
    Clear();
    Record("cleanup","input_cleared_handle_closes");
    return s.rejectedIdentity;
  }
  if (!NativeAnalogRouting_Claim(mg::kVendorId, c.attributes.ProductID, c.path.c_str(),
                                 NativeAnalogProtocol::RongYuanSnapshot) &&
      !NativeAnalogRouting_IsClaimedBy(
          c.path.c_str(), NativeAnalogProtocol::RongYuanSnapshot)) {
    Record("routing","ownership_collision");
    Clear();
    return false;
  }
  g_present.store(true);
  g_connected.store(true);
  Record("polling","started",0xe5,0,0,s.model->board);
  if(mg::PhysicalMetadata(s.model->board)) Record("depth_completion",mg::Cache1674(s.model->board)?"yc_nonce_fence_v4":"echo_wait_v3",0xe5);
  DebugLog_Write(L"[rongyuan.snapshot] connected board=%u keys=%u "
                 L"units_per_mm=%u experimental=1",
                 s.model->board, g_mapped.load(), s.units);
  auto logAt = GetTickCount64() + 5000;
  auto last = GetTickCount64();
  unsigned half = 0;
  auto sweepStart=std::chrono::steady_clock::now();
  while (!g_stop.load()) {
    mg::Values values{};
    if (!s.Travel(half, values,true)) {
      ++g_bad;
      {std::lock_guard<std::mutex> lock(g_evidenceLock);++g_evidence.rejected;}
      Record("depth","read_failed",0xe5,half);break;
    }
    const auto now = GetTickCount64();
    Publish(half, values, now);
    if(mg::PhysicalMetadata(s.model->board)) {
      if(half==3) {
        const auto stamp=std::chrono::steady_clock::now();
        const auto us=static_cast<std::uint32_t>(std::max<std::int64_t>(1,
          std::chrono::duration_cast<std::chrono::microseconds>(stamp-sweepStart).count()));
        const auto prev=g_avgUs.load();g_avgUs.store(prev?(prev*7+us)/8:us);
        g_maxUs.store(std::max(g_maxUs.load(),us));sweepStart=stamp;
      }
    } else {
      const auto us=static_cast<std::uint32_t>(std::min<ULONGLONG>(0xffffffffull,(now-last)*1000));
      const auto prev=g_avgUs.load();g_avgUs.store(prev?(prev*7+us)/8:us);
      g_maxUs.store(std::max(g_maxUs.load(),us));
    }
    last=now;
    if (now >= logAt) {
      DebugLog_Write(
          L"[rongyuan.snapshot] health half_updates=%llu failures=%llu "
          L"avg_us=%u max_us=%u",
          static_cast<unsigned long long>(g_ok.load()),
          static_cast<unsigned long long>(g_bad.load()), g_avgUs.load(),
          g_maxUs.load());
      logAt = now + 5000;
    }
    half = (half + 1) % 4;
    if (g_wake && !mg::PhysicalMetadata(s.model->board))
      WaitForSingleObject(g_wake, 1);
  }
  DebugLog_Write(
      L"[rongyuan.snapshot] session ended stop=%d error=%lu failures=%llu",
      g_stop.load() ? 1 : 0, GetLastError(),
      static_cast<unsigned long long>(g_bad.load()));
  WriteSnapshotEvidence();
  Clear();
  Record("cleanup","input_cleared_handle_closes");
  return false;
}
unsigned __stdcall Worker(void *) {
  try {
    std::vector<std::wstring> declined;
    auto topology=g_topology.load();
    while (!g_stop.load()) {
      if(topology!=g_topology.load()) {topology=g_topology.load();declined.clear();}
      const auto candidates = Enumerate(false);
      g_inventoryPid.store(candidates.size()==1?candidates.front().attributes.ProductID:0);
      g_present.store(!candidates.empty());
      for (const auto &c : candidates) {
        if (g_stop.load())
          break;
        if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
            !NativeAnalogRouting_IsClaimedBy(
                c.path.c_str(), NativeAnalogProtocol::RongYuanSnapshot))
          continue;
        if(std::find(declined.begin(),declined.end(),c.path)!=declined.end()) continue;
        // An unrelated identity is not reopened once per second while on the bus.
        if(Run(c)) declined.push_back(c.path);
        if (g_stop.load())
          break;
      }
      if (g_wake && !g_stop.load())
        WaitForSingleObject(g_wake, candidates.empty() ? INFINITE : 1000);
    }
  } catch (...) {
    ++g_bad;
    DebugLog_Write(L"[rongyuan.snapshot] worker exception; input cleared");
  }
  Clear();
  g_busy.store(false);
  g_running.store(false);
  return 0;
}
bool Prepare() {
  std::lock_guard<std::mutex> lock(g_service);
  if (g_thread)
    return g_present.load();
  g_stop.store(false);
  SupportLog_SetRongyuanEvidenceProvider(&WriteSnapshotEvidence);
  bool any = false;
  for (const auto &c : Enumerate(true)) {
    if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
        !NativeAnalogRouting_IsClaimedBy(
            c.path.c_str(), NativeAnalogProtocol::RongYuanSnapshot))
      continue;
    Session s(c,false);
    if (!s.Open() || !Proof(s,true))
      continue;
    any =
        NativeAnalogRouting_Claim(mg::kVendorId, c.attributes.ProductID, c.path.c_str(),
                                  NativeAnalogProtocol::RongYuanSnapshot) ||
        any;
  }
  g_present.store(any);
  return any;
}
bool Start() {
  std::lock_guard<std::mutex> lock(g_service);
  if (g_thread)
    return g_running.load();
  g_stop.store(false);
  SupportLog_SetRongyuanEvidenceProvider(&WriteSnapshotEvidence);
  g_wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  if (!g_wake)
    return false;
  g_running.store(true);
  unsigned id = 0;
  g_thread = reinterpret_cast<HANDLE>(
      _beginthreadex(nullptr, 0, Worker, nullptr, 0, &id));
  if (!g_thread) {
    g_running.store(false);
    CloseHandle(g_wake);
    g_wake = nullptr;
    return false;
  }
  return true;
}
halljoy::lifecycle::StopResult
Stop(halljoy::lifecycle::GenerationId generation) {
  std::lock_guard<std::mutex> lock(g_service);
  g_stop.store(true);
  if (!g_thread) {
    Clear();
    return NativeAnalogBackendStopJoined(generation);
  }
  if (g_wake)
    SetEvent(g_wake);
  {
    std::lock_guard<std::mutex> active(g_activeLock);
    if (g_active != INVALID_HANDLE_VALUE)
      CancelIoEx(g_active, nullptr);
  }
  const auto wait = WaitForSingleObject(g_thread, kStopTimeoutMs);
  if (wait != WAIT_OBJECT_0)
    return NativeAnalogBackendStopFailed(
        generation, halljoy::lifecycle::LifecycleErrorCode::StopTimedOut,
        wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError());
  CloseHandle(g_thread);
  g_thread = nullptr;
  CloseHandle(g_wake);
  g_wake = nullptr;
  Clear();
  SupportLog_SetRongyuanEvidenceProvider(nullptr);
  return NativeAnalogBackendStopJoined(generation);
}
void Notify() {
  ++g_topology;
  std::lock_guard<std::mutex> lock(g_service);
  if (g_wake)
    SetEvent(g_wake);
}
bool Present() { return g_present.load(); }
bool Connected() { return FreshConnection(); }
bool Owns(std::uint16_t hid) {
  return Connected() && (Remapped() ? g_assigned : g_factory).Owns(hid);
}
float GetDepth(std::uint16_t hid) {
  return Owns(hid) ? (Remapped() ? g_assigned : g_factory).ReadDepth(hid, GetTickCount64(), kFreshMs).value : 0.0f;
}
std::uint16_t Get(std::uint16_t hid) {
  return Owns(hid) ? (Remapped() ? g_assigned : g_factory)
                         .Read(hid, GetTickCount64(), kFreshMs)
                         .milli
                   : 0;
}
void Telemetry(NativeAnalogBackendTelemetry *out) {
  if (!out)
    return;
  *out = {};
  out->present = Present();
  out->connected = Connected();
  out->accessBusy = out->present && !out->connected && g_busy.load();
  out->verifiedLayoutToken = Connected() ? g_token.load() : 0;
  out->vendorId = mg::kVendorId;
  const auto* actualModel=mg::Find(g_board.load());
  out->productId = actualModel?(mg::Cache1674(actualModel->board)?static_cast<std::uint16_t>(g_pid.load()):actualModel->pid)
      : out->present?static_cast<std::uint16_t>(g_inventoryPid.load()):mg::kProductId;
  out->usagePage = 0xffff;
  out->usage = 2;
  out->mappedKeys = Connected() ? g_mapped.load() : 0;
  out->activeKeys = g_factory.Active(GetTickCount64());
  const auto *model = mg::Find(g_board.load());
  out->nominalRawLevels =
      model ? model->rangeUm * g_units.load() / 1000 + 1 : 0;
  out->inputReportBytes = 0;
  out->outputReportBytes = 0;
  out->successfulUpdates = g_ok.load();
  out->failedUpdates = g_bad.load();
  out->averageIntervalUs = g_avgUs.load();
  out->maximumIntervalUs = g_maxUs.load();
  out->updateHz10 = g_avgUs.load() ? 10000000 / g_avgUs.load() : 0;
  const auto last = g_last.load(), now = GetTickCount64();
  out->lastUpdateAgeMs =
      last && now >= last ? static_cast<std::uint32_t>(std::min<std::uint64_t>(
                                0xffffffffull, now - last))
                          : 0;
  _snwprintf_s(out->status, _countof(out->status), _TRUNCATE,
               model && out->connected && !halljoy::keyboard_support::NativeNotice(
                   static_cast<unsigned>(NativeAnalogProtocol::RongYuanSnapshot),out->verifiedLayoutToken,true,out->productId)
                   ? UiText(L"%s: USB matrix snapshots") : UiText(L"%s: USB matrix snapshots; hardware/range validation pending"),
               model ? model->name : L"RongYuan");
}
#include "rongyuan_snapshot_self_test.h"
} // namespace
const NativeAnalogBackendDescriptor &
RongYuanSnapshot_GetNativeBackendDescriptor() {
  static const NativeAnalogBackendDescriptor d{
      kNativeAnalogBackendAbiVersion,
      sizeof(NativeAnalogBackendDescriptor),
      "rongyuan-snapshot",
      L"Akko / MonsGeek / EPOMAKER USB",
      NativeAnalogProtocol::RongYuanSnapshot,
      NativeAnalogStartPhase::BeforeUap,
      NativeAnalogBackendFlag_PolledTransport |
          NativeAnalogBackendFlag_ReadOnlyProbe,
      &Prepare,
      &Start,
      &Stop,
      &Notify,
      &Present,
      &Connected,
      &Owns,
      &Get,
      &Telemetry, nullptr, +[](halljoy::observation::Sink sink) { (Remapped() ? g_assigned : g_factory).Observations(sink); }, nullptr, &GetDepth};
  return d;
}
bool RongYuanSnapshot_TryRunSelfTest(int& result) noexcept {
  int argc=0;auto argv=CommandLineToArgvW(GetCommandLineW(),&argc);
  const bool mod007=argv && argc==2 && wcscmp(argv[1],L"--halljoy-akko3113-self-test")==0;
  const bool mod68=argv && argc==2 && wcscmp(argv[1],L"--halljoy-akko3163-self-test")==0;
  const bool fun68=argv && argc==2 && wcscmp(argv[1],L"--halljoy-fun68-3091-self-test")==0;
  const bool mg75s=argv && argc==2 && wcscmp(argv[1],L"--halljoy-mg75s-self-test")==0;
  const bool selected=mod68 || fun68 || mg75s || mod007 || (argv && argc==2 && wcscmp(argv[1],L"--halljoy-akko3131-self-test")==0);
  if(argv) LocalFree(argv);
  if(!selected) return false;
  bool pass=false;
  try {pass=SnapshotSelfTest(mod68?3163u:fun68?3091u:mg75s?1674u:mod007?3113u:3131u);} catch(...) {pass=false;}
  if(fun68 || mod68) {
    wprintf(L"%ls=%ls scenarios=17 negatives=13 physical_channels=68 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 metadata_optional=1 read_only=1 echo_completion=1 late_page=1 stale_recovery=1 pending_cancel=1 header_echo=1 layout_autoselect=1 hardware_opened=0\n",
            mod68?L"AKKO3163_SELF_TEST":L"FUN68_3091_SELF_TEST",pass?L"PASS":L"FAIL");
    result=pass?0:10;return true;
  }
  wprintf(L"%ls=%ls scenarios=%u negatives=%u physical_channels=%u proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 metadata_optional=1 read_only=1 echo_completion=1 late_page=1 stale_recovery=1 pending_cancel=1 header_echo=1 nonce_fence=%u retained_reply=%u legacy_metadata=%u two_wire_pages=%u firmware_pinned=%u rf_version_command=%u hardware_opened=0\n",mg75s?L"MG75S_SELF_TEST":mod007?L"AKKO3113_SELF_TEST":L"AKKO3131_SELF_TEST",pass?L"PASS":L"FAIL",mg75s?21u:17u,mg75s?15u:13u,mg75s?83u:mod007?80u:87u,mg75s?1u:0u,mg75s?1u:0u,mg75s?1u:0u,mg75s?1u:0u,mg75s?1u:0u,mg75s?128u:0u);
  result=pass?0:10;return true;
}
