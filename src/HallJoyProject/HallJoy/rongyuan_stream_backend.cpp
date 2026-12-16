#define WIN32_LEAN_AND_MEAN

#define NOMINMAX
#include "ui_language.h"
#include "support_log.h"
#include "keyboard_communication_health.h"
#include "support_notice_catalog.h"
#include "keyboard_support_status.h"
// clang-format off: Windows HID headers require this dependency order.
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <winioctl.h>
#include <hidclass.h>
#include <initguid.h>
#include <devpkey.h>
// clang-format on
#include <avrt.h>
#include "rongyuan_stream_backend.h"
#include "debug_log.h"
#include "generated/layout_pipeline/identities.h"
#include "hid_io_operation.h"
#include "input_trace.h"
#include "native_analog_routing.h"
#include "native_layout_state.h"
#include "physical_analog_state.h"
#include "rongyuan_identity_budget.h"
#include "rongyuan_press_timing.h"
#include "rongyuan_stream_reconcile.h"
#include "rongyuan_stream_protocol.h"
#include "rongyuan_receiver_client.h"
#include "rongyuan_feature_result.h"
#include "rongyuan_receiver_start.h"
#include "keydous_rf_release_trace.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <cstdio>
#include <cwctype>
#include <mutex>
#include <process.h>
#include <string>
#include <vector>
#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")
#pragma comment(lib, "avrt.lib")
namespace {
namespace mg = halljoy::ry_stream;
constexpr DWORD kStopTimeoutMs = 3000;
constexpr ULONGLONG kFreshMs = ~ULONGLONG{0}; // Delta values persist until release/disconnect.
std::atomic<bool> g_running{false}, g_stop{false}, g_present{false},
    g_connected{false}, g_mmcss{false}, g_accessBusy{false};
std::atomic<std::uint64_t> g_token{0}, g_ok{0}, g_bad{0}, g_last{0};
std::atomic<std::uint32_t> g_avgUs{0}, g_maxUs{0};
std::atomic<unsigned> g_board{0}, g_units{0}, g_mapped{0}, g_vid{0}, g_pid{0}, g_wiredReportBytes{32};
std::atomic<bool> g_receiver{false}, g_womierWaiting{false}, g_urxWaiting{false};
halljoy::ry_receiver::Liveness g_rfLiveness;
namespace rftrace=halljoy::keydous_rf_trace;
std::mutex g_rfPublication;
rftrace::State g_rfTrace;
unsigned g_rfTraceSession=0;
bool g_rfTraceActive=false;
std::atomic<unsigned> g_rfTraceBad{0},g_rfTraceOther{0},g_rfTraceIo{0};
std::atomic<unsigned> g_topology{0}; // device changes; resets identity retries
std::mutex g_service, g_activeLock;
HANDLE g_thread = nullptr, g_wake = nullptr, g_active = INVALID_HANDLE_VALUE;
halljoy::physical_analog::Publication g_factory, g_assigned;
std::array<std::uint16_t, 128> g_slotFactory{}, g_slotAssigned{}; // worker thread only

// Press timing of keys bound to the gamepad (rongyuan_press_timing.h). Windows key events
// of this keyboard go from the UI thread to the reader through a single-producer ring;
// every finished press is one evidence line, slow presses are also kept whole.
struct OsKey { std::uint16_t hid; bool down; LONGLONG us; unsigned uiMs; };
std::array<OsKey, 128> g_osKeys{};
std::atomic<unsigned> g_osHead{0}, g_osTail{0};
HANDLE OsKeyEvent() {
  static const HANDLE event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  return event;
}
constexpr std::int64_t kSlowUs = 30000; // either edge slower than this: kept as a slow press
constexpr unsigned kBacklogSlow = 16, kSlowLines = 256, kReaderLines = 16;
halljoy::ry_stream::PressTiming g_timing; // worker thread only
struct PressStats {
  unsigned presses = 0, windowsOnly = 0, slow = 0, slowLines = 0, nextSummary = 1;
  unsigned maxBacklog = 0, maxUiMs = 0;
  std::int64_t maxDownWaitUs = 0, maxUpWaitUs = 0;
} g_pressStats; // worker thread only, whole run
LONGLONG NowUs() {
  static const LONGLONG freq = [] { LARGE_INTEGER f; QueryPerformanceFrequency(&f); return f.QuadPart; }();
  LARGE_INTEGER t; QueryPerformanceCounter(&t);
  return static_cast<LONGLONG>(static_cast<long double>(t.QuadPart) * 1000000.0L / static_cast<long double>(freq));
}
double Ms(std::int64_t us) { return static_cast<double>(us) / 1000.0; }
void WritePress(const halljoy::ry_stream::PressRecord &r) {
  auto &s = g_pressStats;
  ++s.presses;
  if (r.os && !r.stream) ++s.windowsOnly;
  s.maxDownWaitUs = std::max(s.maxDownWaitUs, r.downWaitUs);
  s.maxUpWaitUs = std::max(s.maxUpWaitUs, r.upWaitUs);
  s.maxBacklog = std::max(s.maxBacklog, r.backlog);
  s.maxUiMs = std::max(s.maxUiMs, r.uiDelayMs);
  const bool slow = (r.os && !r.stream) || r.downWaitUs >= kSlowUs || r.upWaitUs >= kSlowUs ||
                    r.backlog >= kBacklogSlow;
  if (slow) ++s.slow;
  char line[352]{};
  int at = _snprintf_s(line, _TRUNCATE,
      "evidence.rongyuan press hid=%02x os=%d stream=%d lead_ms=%.1f down_wait_ms=%.1f up_wait_ms=%.1f "
      "samples=%u max_gap_ms=%.1f peak=%u dur_ms=%.1f backlog=%u ui_ms=%u slow=%d",
      r.hid, r.os ? 1 : 0, r.stream ? 1 : 0, Ms(r.leadUs), Ms(r.downWaitUs), Ms(r.upWaitUs), r.samples,
      Ms(r.maxGapUs), r.peak, Ms(r.durationUs), r.backlog, r.uiDelayMs, slow ? 1 : 0);
  if (at > 0 && r.afterReleaseUs >= 0)
    _snprintf_s(line + at, sizeof(line) - at, _TRUNCATE, " after_release_ms=%.1f", Ms(r.afterReleaseUs));
  SupportLog_Evidence(line, slow && s.slowLines++ < kSlowLines);
  if (s.presses != s.nextSummary) return;
  s.nextSummary *= 2;
  _snprintf_s(line, _TRUNCATE,
      "evidence.rongyuan press_summary presses=%u slow=%u windows_only=%u max_down_wait_ms=%.1f "
      "max_up_wait_ms=%.1f max_backlog=%u max_ui_ms=%u",
      s.presses, s.slow, s.windowsOnly, Ms(s.maxDownWaitUs), Ms(s.maxUpWaitUs), s.maxBacklog, s.maxUiMs);
  SupportLog_Evidence(line, true);
}
// Stream/table reconciliation (rongyuan_stream_reconcile.h). The reconciler thread reads the
// keyboard's travel table (E5 FE) through the control collection; the reader thread applies
// the corrections, so publication and press timing stay on one thread.
halljoy::ry_stream::Reconcile g_reconcile;
std::mutex g_correctionLock;
std::vector<halljoy::ry_stream::Reconcile::Correction> g_corrections;
HANDLE ReconcileEvent() {  // reader -> reconciler: a key got a non-zero sample
  static const HANDLE event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  return event;
}
HANDLE CorrectionEvent() {  // reconciler -> reader: corrections are queued
  static const HANDLE event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  return event;
}
constexpr unsigned kReconcileKeptLines = 64;
unsigned g_reconcileLines = 0;  // reader thread only, whole run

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
  std::wstring path, inputPath;
  GUID container{};
  bool control=false, input=false;
  HIDD_ATTRIBUTES attributes{};
  HIDP_CAPS caps{};
  bool receiver=false;
  bool jedelNamed=false, jedelTravel=false, jedelAlternate=false;
  unsigned inputBytes=32;
  bool urxNamed=false;
};

bool Shared9016Usb(unsigned vid,unsigned pid) noexcept {
  return vid==0x39ab && pid==0x9016;
}
bool RongYuanMi02Control(const wchar_t* path,const HIDP_CAPS& caps) {
  std::wstring id(path);
  std::transform(id.begin(),id.end(),id.begin(),[](wchar_t c){return static_cast<wchar_t>(towlower(c));});
  return id.find(L"mi_02")!=std::wstring::npos && caps.UsagePage==0xffff &&
         caps.Usage==2 && caps.FeatureReportByteLength==65;
}
bool Feature(HANDLE h, bool write, mg::Report &data,halljoy::ry_receiver::FeatureResult* evidence=nullptr) {
  if(evidence){*evidence={};evidence->write=write;}
  HidIoOperation op(h);
  DWORD error = 0, done = 0;
  const auto start = op.StartControl(
      write ? IOCTL_HID_SET_FEATURE : IOCTL_HID_GET_FEATURE, data.data(), 65,
      write ? nullptr : data.data(), write ? 0 : 65, &error);
  if (start == HidIoOperation::StartResult::Failed) {
    if(evidence)evidence->transportError=error;
    SetLastError(error); return false;
  }
  if (start == HidIoOperation::StartResult::Pending &&
      op.Wait(50) != WAIT_OBJECT_0) {
    op.CancelAndDrain(&done, &error);
    if(evidence){evidence->transportError=ERROR_TIMEOUT;evidence->bytes=done;}
    SetLastError(ERROR_TIMEOUT); return false;
  }
  if (!op.Finish(&done, &error, false)) {
    if(evidence){evidence->transportError=error;evidence->bytes=done;}
    SetLastError(error);return false;
  }
  const unsigned shape=write?0:halljoy::ry_receiver::FeatureReadShape(done,data[0]);
  if(evidence){evidence->completed=true;evidence->bytes=done;evidence->reportId=data[0];evidence->shape=shape;}
  const bool valid=shape==0;
  SetLastError(valid ? ERROR_SUCCESS : ERROR_INVALID_DATA);
  return valid;
}

// `visible` counts matching HID interfaces whose metadata could be read: a keyboard that
// is visible but not paired (a collection busy in another program) must be retried.
std::vector<Candidate> Enumerate(bool log, unsigned* visible = nullptr) {
  GUID guid{};
  HidD_GetHidGuid(&guid);
  HDEVINFO set = SetupDiGetClassDevsW(&guid, nullptr, nullptr,
                                      DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
  if (set == INVALID_HANDLE_VALUE)
    return {};
  std::vector<Candidate> out;
  // Support diagnostics: a matching keyboard that never pairs is otherwise silent.
  unsigned matching = 0, exactCount = 0, inputCount = 0;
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
    SP_DEVINFO_DATA dev{};dev.cbSize=sizeof(dev);
    if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, bytes, nullptr,
                                          &dev))
      continue;
    Handle meta(CreateFileW(detail->DevicePath, 0,
                            FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr));
    if (!meta)
      continue;
    HIDD_ATTRIBUTES a{};
    a.Size = sizeof(a);
    if (!HidD_GetAttributes(meta.v, &a))continue;
    const bool receiver=halljoy::ry_receiver::Candidate(a.VendorID,a.ProductID);
    if (!receiver && !mg::Candidate(a.VendorID,a.ProductID))continue;
    const bool jedelUsb=mg::JedelKl166Usb(a.VendorID,a.ProductID);
    const bool shared9016=Shared9016Usb(a.VendorID,a.ProductID);
    wchar_t sharedProduct[128]{};
    const bool urxNamed=shared9016 && log && HidD_GetProductString(meta.v,sharedProduct,sizeof(sharedProduct)) &&
        _wcsicmp(sharedProduct,L"Core 75HE")==0;
    unsigned jedelInterface=0;
    bool jedelNamed=false;
    if(jedelUsb) {
      std::wstring path=detail->DevicePath;
      std::transform(path.begin(),path.end(),path.begin(),[](wchar_t ch){return static_cast<wchar_t>(towlower(ch));});
      if(path.find(L"&mi_01")!=std::wstring::npos)jedelInterface=1;
      if(path.find(L"&mi_02")!=std::wstring::npos)jedelInterface=2;
      if(jedelInterface==2) {
        wchar_t name[128]{};
        jedelNamed=HidD_GetProductString(meta.v,name,sizeof(name)) && _wcsicmp(name,L"JEDEL KL166")==0;
        if(!jedelNamed) {
          DEVPROPTYPE type=0;
          std::fill(std::begin(name),std::end(name),L'\0');
          jedelNamed=SetupDiGetDevicePropertyW(set,&dev,&DEVPKEY_Device_BusReportedDeviceDesc,&type,
              reinterpret_cast<PBYTE>(name),sizeof(name)-sizeof(wchar_t),nullptr,0) &&
              type==DEVPROP_TYPE_STRING && _wcsicmp(name,L"JEDEL KL166")==0;
        }
      }
    }
    ++matching;
    PHIDP_PREPARSED_DATA pp = nullptr;
    if (!HidD_GetPreparsedData(meta.v, &pp))
      continue;
    HIDP_CAPS caps{};
    const NTSTATUS status = HidP_GetCaps(pp, &caps);
    bool input=false,report5=false;
    if(status==HIDP_STATUS_SUCCESS && caps.UsagePage==0xffff && caps.Usage==1 &&
       (caps.InputReportByteLength==32 || jedelUsb)) {
      if(caps.NumberInputValueCaps){
        std::vector<HIDP_VALUE_CAPS> values(caps.NumberInputValueCaps);USHORT count=caps.NumberInputValueCaps;
        if(HidP_GetValueCaps(HidP_Input,values.data(),&count,pp)==HIDP_STATUS_SUCCESS)
          report5=halljoy::ry_receiver::DeclaresReport5(values.data(),count);
      }
      if(!report5 && caps.NumberInputButtonCaps){
        std::vector<HIDP_BUTTON_CAPS> buttons(caps.NumberInputButtonCaps);USHORT count=caps.NumberInputButtonCaps;
        if(HidP_GetButtonCaps(HidP_Input,buttons.data(),&count,pp)==HIDP_STATUS_SUCCESS)
          report5=halljoy::ry_receiver::DeclaresReport5(buttons.data(),count);
      }
      input=halljoy::ry_receiver::StreamCollection(caps.UsagePage,caps.Usage,caps.InputReportByteLength,report5);
    }
    HidD_FreePreparsedData(pp);
    const bool exact = status == HIDP_STATUS_SUCCESS &&
                       (caps.UsagePage == 0xffff || caps.UsagePage == 0xff00) &&
                       caps.Usage == 2 && caps.FeatureReportByteLength == 65 &&
                       (!(shared9016 || mg::Hator1809Usb(a.VendorID,a.ProductID)) ||
                        RongYuanMi02Control(detail->DevicePath,caps));
    const bool jedelTravel=jedelUsb && status==HIDP_STATUS_SUCCESS &&
        mg::JedelTravelCollection(jedelInterface,caps.UsagePage,caps.Usage,caps.InputReportByteLength);
    if(jedelUsb && log) {
      char line[200]{};
      _snprintf_s(line,_TRUNCATE,"evidence.jedel_kl166 collection interface=%u page=%04x usage=%04x input=%u feature=%u report5=%u control_match=%u travel_match=%u named=%u",
          jedelInterface,caps.UsagePage,caps.Usage,caps.InputReportByteLength,caps.FeatureReportByteLength,
          report5,exact,jedelTravel,jedelNamed);
      SupportLog_Evidence(line,true);
    }
    if((mg::Akko5075Usb(a.VendorID,a.ProductID) || mg::Akko5075V3Usb(a.VendorID,a.ProductID)) && log) {
      char line[196]{};
      _snprintf_s(line,_TRUNCATE,"evidence.akko5075.collection page=%04x usage=%04x feature=%u input=%u control_match=%u travel_match=%u",
          caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,caps.InputReportByteLength,exact,input);
      SupportLog_Evidence(line,true);
    }
    if(mg::Hator1809Usb(a.VendorID,a.ProductID) && log) {
      char line[192]{};
      _snprintf_s(line,_TRUNCATE,"evidence.hator1809.collection page=%04x usage=%04x feature=%u input=%u control_match=%u travel_match=%u",
          caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,caps.InputReportByteLength,exact,input);
      SupportLog_Evidence(line,true);
    }
    if(shared9016 && log) {
      char line[192]{};
      _snprintf_s(line,_TRUNCATE,"evidence.%s.collection pid=9016 page=%04x usage=%04x feature=%u input=%u control_match=%u travel_match=%u",
          urxNamed?"urx_core75he":"rongyuan_9016",caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,
          caps.InputReportByteLength,exact,input);
      SupportLog_Evidence(line,true);
    }
    exactCount += exact ? 1u : 0u;
    inputCount += input ? 1u : 0u;
    if (log)
      DebugLog_Write(
          L"[rongyuan.stream.enumerate] path_hash=%016llX version=%04X "
          L"exact=%d",
          static_cast<unsigned long long>(HashPath(detail->DevicePath)),
          a.VersionNumber, exact ? 1 : 0);
    if(receiver) {
      std::wstring path=detail->DevicePath;
      std::transform(path.begin(),path.end(),path.begin(),[](wchar_t ch){return static_cast<wchar_t>(towlower(ch));});
      const unsigned interfaceNumber=path.find(L"mi_02")!=std::wstring::npos?2u:~0u;
      const bool admitted=status==HIDP_STATUS_SUCCESS && halljoy::ry_receiver::Identity(
          a.VendorID,a.ProductID,caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,interfaceNumber);
      if(a.VendorID==0x379a && status==HIDP_STATUS_SUCCESS && interfaceNumber==2){
        const auto signature=(std::uint64_t(caps.UsagePage)<<32)|(std::uint64_t(caps.Usage)<<16)|caps.FeatureReportByteLength;
        static std::atomic<std::uint64_t> lastHatorCaps{~0ull};
        if(lastHatorCaps.exchange(signature)!=signature){
          char evidence[208]{};
          _snprintf_s(evidence,_TRUNCATE,"evidence.hator.rf discovery pid=1804 interface=2 page=%04x usage=%04x feature=%u admitted=%u",
                      caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,admitted?1:0);
          SupportLog_Evidence(evidence,true);
        }
      }else if(a.ProductID==0x502b){
        if(log && interfaceNumber==2){
          char evidence[180]{};
          _snprintf_s(evidence,_TRUNCATE,"evidence.fun60_max.rf collection pid=502b interface=2 page=%04x usage=%04x feature=%u admitted=%u",
              caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,admitted?1u:0u);
          SupportLog_Evidence(evidence,true);
        }
      }else{
        static std::atomic<bool> logged{false};
        if(admitted && !logged.exchange(true))SupportLog_Evidence(
            "evidence.rongyuan.rf discovery revision=2 vid=3151 pid=5038 interface=2 feature=65 remote_identity_required=1",true);
        if(status==HIDP_STATUS_SUCCESS && interfaceNumber==2){
          const auto signature=(std::uint64_t(caps.UsagePage)<<32)|(std::uint64_t(caps.Usage)<<16)|caps.FeatureReportByteLength;
          static std::atomic<std::uint64_t> lastSharedCaps{~0ull};
          if(lastSharedCaps.exchange(signature)!=signature){
            char evidence[176]{};
            _snprintf_s(evidence,_TRUNCATE,"evidence.rongyuan.rf collection pid=5038 interface=2 page=%04x usage=%04x feature=%u admitted=%u",
                caps.UsagePage,caps.Usage,caps.FeatureReportByteLength,admitted?1u:0u);
            SupportLog_Evidence(evidence,true);
          }
        }
      }
      GUID container{};DEVPROPTYPE type=0;DWORD bytesNeeded=0;
      const bool grouped=SetupDiGetDevicePropertyW(set,&dev,&DEVPKEY_Device_ContainerId,&type,
          reinterpret_cast<PBYTE>(&container),sizeof(container),&bytesNeeded,0) && type==DEVPROP_TYPE_GUID;
      if(admitted || (input && grouped))out.push_back({detail->DevicePath,L"",grouped?container:GUID{},admitted,input,a,caps,true});
      continue;
    }
    GUID container{}; DEVPROPTYPE type=0;DWORD required=0;
    if((exact || input || jedelTravel) && SetupDiGetDevicePropertyW(set,&dev,&DEVPKEY_Device_ContainerId,&type,reinterpret_cast<PBYTE>(&container),sizeof(container),&required,0) && type==DEVPROP_TYPE_GUID && !IsEqualGUID(container,GUID{}))
      out.push_back({detail->DevicePath,L"",container,exact,input,a,caps,false,
          jedelNamed && caps.UsagePage==0xffff,jedelTravel,false,32,urxNamed});
  }
  SetupDiDestroyDeviceInfoList(set);
  std::vector<Candidate> paired;
  for(auto c:out)if(c.control && !c.receiver) {
    unsigned matches=0;
    for(const auto& i:out)if(i.input && i.attributes.VendorID==c.attributes.VendorID && i.attributes.ProductID==c.attributes.ProductID && IsEqualGUID(i.container,c.container)) {c.inputPath=i.path;++matches;}
    if(matches==0 && c.jedelNamed) {
      for(const auto& i:out) {
        if(!i.jedelTravel || i.attributes.VendorID!=c.attributes.VendorID ||
           i.attributes.ProductID!=c.attributes.ProductID || !IsEqualGUID(i.container,c.container))continue;
        c.inputPath=i.path;
        c.inputBytes=i.caps.InputReportByteLength;
        ++matches;
      }
      c.jedelAlternate=matches==1;
    }
    if(c.jedelNamed && log)
      SupportLog_Event("jedel.pair",matches,SupportLog_Data(c.jedelAlternate?c.inputBytes:0));
    if(matches==1)paired.push_back(c);
    else if(Shared9016Usb(c.attributes.VendorID,c.attributes.ProductID))
      SupportLog_Event(c.urxNamed?"urx_core75he.input_pair_count":"rongyuan.9016_input_pair_count",
                       matches,SupportLog_Data(1));
    else if(mg::Akko5075Usb(c.attributes.VendorID,c.attributes.ProductID) || mg::Akko5075V3Usb(c.attributes.VendorID,c.attributes.ProductID))
      SupportLog_Event("akko5075.input_pair_count",matches,SupportLog_Data(1));
  }
  // Prefer USB whenever both the keyboard and its idle receiver are present.
  for(auto c:out)if(c.receiver && c.control) {
    unsigned matches=0;
    if(!IsEqualGUID(c.container,GUID{}))for(const auto& input:out)
      if(input.receiver && input.input && input.attributes.VendorID==c.attributes.VendorID &&
         input.attributes.ProductID==c.attributes.ProductID && IsEqualGUID(input.container,c.container)) {c.inputPath=input.path;++matches;}
    if(matches!=1)c.inputPath.clear();
    static unsigned lastMatches=~0u;
    if(matches!=lastMatches){lastMatches=matches;char evidence[128]{};
      _snprintf_s(evidence,_TRUNCATE,"evidence.rongyuan.rf input revision=2 exact_stream_pairs=%u",matches);
      SupportLog_Evidence(evidence,true);
    }
    paired.push_back(c);
  }
  // Logged only when the counts change; the worker repeats this scan every second.
  if(matching) {
    static std::atomic<std::uint64_t> lastSignature{~0ull};
    const std::uint64_t signature=(std::uint64_t(matching)<<48)|(std::uint64_t(exactCount)<<32)|(std::uint64_t(inputCount)<<16)|std::uint64_t(paired.size());
    if(lastSignature.exchange(signature)!=signature) {
      SupportLog_Event("rongyuan.enumerate",matching,SupportLog_Data(exactCount));
      SupportLog_Event("rongyuan.enumerate_pairing",inputCount,SupportLog_Data(static_cast<unsigned>(paired.size())));
    }
  }
  if (visible) *visible = matching;
  return paired;
}

struct ReceiverIO {
  HANDLE& handle;
  halljoy::ry_receiver::FeatureResult lastFeature{};
  bool Write(halljoy::ry_receiver::Report r){return Feature(handle,true,r,&lastFeature);}
  bool Read(halljoy::ry_receiver::Report& r){return Feature(handle,false,r,&lastFeature);}
  bool cleanup=false;
  bool Check(){if(!cleanup && g_stop.load()){SetLastError(ERROR_OPERATION_ABORTED);return false;}return true;}
  std::uint64_t ClockUs(){return static_cast<std::uint64_t>(NowUs());}
  void YieldBusy(){SwitchToThread();}
  void WaitDispatch(unsigned remainingUs){Sleep(std::max<DWORD>(1,(remainingUs+999)/1000));}
  void Status(bool online){g_rfLiveness.Status(GetTickCount64(),online);}
  void DrainedPage(unsigned page,const halljoy::ry_receiver::Report& reply) noexcept {
    std::lock_guard<std::mutex> lock(g_rfPublication);
    if(!g_rfTraceActive)return;
    const auto now=GetTickCount64();
    auto& tracePage=g_rfTrace.pages[page];
    halljoy::rongyuan::Values values{};
    tracePage.drainedMs=now;
    tracePage.drainedProblem=halljoy::ry_receiver::ParsePage(reply,page,g_rfTrace.units,values);
    if(!tracePage.drainedProblem)
      for(unsigned i=0;i<values.size();++i)g_rfTrace.slots[page*32+i].Drained(values[i],now);
  }
};
// Only the isolated image self-test supplies a replay. Ordinary sessions use Windows HID.
struct WiredHidReplay {
  virtual bool Open(bool input)=0;
  virtual bool Transfer(bool write,mg::Report& report)=0;
};
// Raw Input is a diagnostic reference. These observations never write analog state.
struct WomierRelease {
  LONGLONG upUs=0, interruptUs=0;
  std::uint16_t hid=0;
  unsigned atUp=0, interruptRaw=0, tableRaw=0;
  unsigned tableNonzero=0, tableZeros=0, superseded=0;
  bool pendingLogged=false;

  void Table(unsigned raw,bool stale) noexcept {
    tableRaw=raw;
    if(raw)++tableNonzero;
    else ++tableZeros;
    if(stale)++superseded;
  }
};
class Session {
public:
  const mg::Model *model = nullptr;
  unsigned board = 0; // reported by the keyboard; an alias may use another board's profile
  unsigned units = 0;
  explicit Session(const Candidate &c,WiredHidReplay* replay=nullptr) : candidate(c),testIo(replay),radio(radioIo,c.attributes.VendorID==0x379a,
      c.receiver && halljoy::ry_receiver::BootstrapIdentitySync(c.attributes.VendorID,c.attributes.ProductID)
        ?halljoy::ry_receiver::Client<ReceiverIO>::kRemoteDispatchUs:0,
      c.receiver && halljoy::ry_receiver::BootstrapIdentitySync(c.attributes.VendorID,c.attributes.ProductID)) {}
  ~Session() {
    DisableStream(true);
    std::lock_guard<std::mutex> lock(g_activeLock);
    if (g_active == handle.v)
      g_active = INVALID_HANDLE_VALUE;
  }
  DWORD wiredOpenError=ERROR_SUCCESS;
  DWORD WiredOpenError() const {return wiredOpenError;}
  bool Open() {
    if(testIo) {
      if(testIo->Open(false))return true;
      wiredOpenError=GetLastError();
      return false;
    }
    handle = Handle(CreateFileW(
        candidate.path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
    // Games (Unity opens every HID interface) and vendor tools often keep the
    // control collection open. Exclusive ownership is preferred, but a shared
    // handle (HIDAPI convention) still works: every reply is validated by command
    // and the identity proof, and the stream arrives on its own input collection.
    const DWORD exclusiveError = handle ? ERROR_SUCCESS : GetLastError();
    // A radio channel must not be interleaved with another configurator's F6/FC.
    if (!candidate.receiver && (exclusiveError==ERROR_SHARING_VIOLATION || exclusiveError==ERROR_ACCESS_DENIED)) {
      // Once per device: the worker retries every second while a session fails.
      static std::atomic<unsigned> loggedPid{0};
      if (loggedPid.exchange(candidate.attributes.ProductID)!=candidate.attributes.ProductID)
        SupportLog_Event("rongyuan.shared_open",candidate.attributes.ProductID,SupportLog_Win32(exclusiveError));
      handle = Handle(CreateFileW(
          candidate.path.c_str(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
          OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
    }
    if (!handle) {
      const DWORD error=GetLastError();
      SupportLog_Event("rongyuan.exclusive_open_failed",candidate.attributes.ProductID,SupportLog_Win32(error));
      if(candidate.receiver)halljoy::keyboard_support::ReportCommunicationAccessFailure(
          static_cast<unsigned>(NativeAnalogProtocol::RongYuanStream),error);
      else wiredOpenError=error;
      SetLastError(error);
      return false;
    }
    std::lock_guard<std::mutex> lock(g_activeLock);
    g_active = handle.v;
    return true;
  }
  template <class Validate>
  bool Query(const mg::Report &request, mg::Report &reply, Validate valid,
             bool optional = false) {
    if (poisoned || g_stop.load())
      return false;
    if(candidate.receiver) {
      lastCommand=request[1];SetLastError(ERROR_SUCCESS);
      const bool ok=radio.Query(request,reply,valid);
      if(!ok && GetLastError()==ERROR_SUCCESS &&
         radio.stage!=halljoy::ry_receiver::Stage::Offline && radio.stage!=halljoy::ry_receiver::Stage::Bootloader)
        SetLastError(ERROR_INVALID_DATA);
      return ok;
    }
    const bool allowMissingMetadata=optional && (board==3719 || Jedel() || UrxCore75He() || Fun60Max() || Hator1809Wired() || (board && AllowsFactoryFallback()));
    auto tx = request;
    if (!Send(tx)){
      if(!allowMissingMetadata)poisoned=true;
      return false;
    }
    const auto deadline = GetTickCount64() + 100;
    do {
      // Manufacturer driver timing (commonMsg -> readMsg): 10 ms before each
      // GET_FEATURE. RY5088 firmware stalls the control pipe (USB timeout,
      // ERROR_SEM_TIMEOUT) when a reply is read while it is still building it.
      if(!testIo)Sleep(kExchangeGapMs);
      reply = {};
      if (!(testIo ? testIo->Transfer(false,reply) : Feature(handle.v,false,reply))){
        if(!allowMissingMetadata)poisoned=true;
        return false;
      }
      if (valid(reply))
        return true;
    } while (!g_stop.load() && GetTickCount64() < deadline);
    if(Akko5075Wired() || mg::Akko5075V3Usb(VendorId(),ProductId())){
      char line[156]{};
      _snprintf_s(line,_TRUNCATE,"evidence.akko5075.reply_timeout request=%02x report_id=%02x reply_cmd=%02x board=%u",
          request[1],reply[0],reply[1],board);
      SupportLog_Evidence(line,true);
    }
    if(Shared9016Usb(VendorId(),ProductId())){
      char line[160]{};
      _snprintf_s(line,_TRUNCATE,"evidence.%s.reply_timeout request=%02x report_id=%02x reply_cmd=%02x board=%u",
          UrxCore75He()?"urx_core75he":board==3719?"womier":"rongyuan_9016",request[1],reply[0],reply[1],board);
      SupportLog_Evidence(line,true);
    }
    if (!optional)
      poisoned = true;
    SetLastError(g_stop.load() ? ERROR_OPERATION_ABORTED : ERROR_INVALID_DATA);
    return false;
  }
  bool OpenInput() {
    if(testIo) {
      if(testIo->Open(true))return true;
      wiredOpenError=GetLastError();
      return false;
    }
    input=Handle(CreateFileW(candidate.inputPath.c_str(),GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL|FILE_FLAG_OVERLAPPED,nullptr));
    if(!input){wiredOpenError=GetLastError();return false;}
    return HidD_SetNumInputBuffers(input.v,128) && HidD_FlushQueue(input.v);
  }
  bool Enable() {
#if defined(HALLJOY_RUST_MAPPING)
    if(!Receiver()){
      mg::Report command{};
      halljoy_ry_wired_start(&enabled,command.data());
      return Send(command);
    }
#endif
    auto command=Command(0x1b,1);
    enabled=true; // Also restore if a timed-out write reached the device.
    return Send(command);
  }
  void DisableStream(bool final=false){
    mg::Report disable{};
#if defined(HALLJOY_RUST_MAPPING)
    if(!Receiver()){
      if(!halljoy_ry_wired_stop(&enabled,disable.data()))return;
    }else
#endif
    {
      if(!enabled)return;
      disable=Command(0x1b,0);
    }
    const bool cleanup=radioIo.cleanup;const unsigned timeout=radio.timeoutUs;
    radioIo.cleanup=true;radio.timeoutUs=100000;
    const bool restored=candidate.receiver && final?radio.EndStream(disable):Send(disable);
#if defined(HALLJOY_RUST_MAPPING)
    if(!Receiver())halljoy_ry_wired_finish_stop(&enabled,restored);
    else
#endif
    if(restored)enabled=false;
    radioIo.cleanup=cleanup;radio.timeoutUs=timeout;
    if(Fun60Max())SupportLog_Event("fun60_max.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(Hator1809Wired())SupportLog_Event("hator1809.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(board==3719)SupportLog_Event("womier.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(Fun87He())SupportLog_Event("fun87_he.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    else if(Akko5075Wired())
      SupportLog_Event("akko5075.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(Fun60UltraHe())SupportLog_Event("fun60_ultra_he.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(Ronin())SupportLog_Event("ronin.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(GamaKayTk75Tmr4226())SupportLog_Event("gamakay_tk75_tmr.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(M1V5TmrUk())SupportLog_Event("m1_v5_tmr_uk.stream_cleanup",restored,SupportLog_Win32(restored?0:GetLastError()));
    if(candidate.receiver){
      const auto savedError=GetLastError();
      char line[192]{};_snprintf_s(line,_TRUNCATE,
          "evidence.rongyuan.rf stream_cleanup sent=%u fc_pending=%u fc_drained=%u stage=%u error=%lu",
          restored?1:0,radio.terminal.fetchDrain,radio.terminal.fetchDrained,static_cast<unsigned>(radio.stage),savedError);
      SupportLog_Evidence(line,true);SetLastError(savedError);
    }
  }
  HANDLE Input() const {return input.v;}
  unsigned VendorId() const {return candidate.attributes.VendorID;}
  unsigned ProductId() const {return candidate.attributes.ProductID;}
  mg::Report Command(std::uint8_t op,std::uint8_t a=0,std::uint8_t b=0,std::uint8_t page=0) const {
    return VendorId()==0x379a && (ProductId()==0x1803 || ProductId()==0x1804 || Hator1809Wired())
        ?mg::HatorRequest(op,a,b,page):mg::Request(op,a,b,page);
  }
  bool Match(const mg::Report& r) {
    const auto answered=mg::Board(r);
    const auto* matchedModel=Model(r);
    const bool match=matchedModel && (!candidate.jedelAlternate || mg::JedelKl166Board(answered,VendorId(),ProductId()));
    if(answered && !match) identityRejected=true;
    if(answered && !match && answered!=lastRejectedBoard){lastRejectedBoard=answered;
      SupportLog_Event("rongyuan.identity_pair_rejected",answered,SupportLog_Data((unsigned(candidate.attributes.VendorID)<<16)|candidate.attributes.ProductID));
    }
    return match;
  }
  // The keyboard answered with a board this table does not admit on its VID/PID.
  bool IdentityRejected() const {return identityRejected;}
  // A control transfer failed; every later query of this session fails too.
  bool Poisoned() const {return poisoned;}
  // Command of the last feature request sent (support log on admission failure).
  unsigned LastCommand() const {return lastCommand;}
  const mg::Model* Model(const mg::Report& r) {return candidate.receiver?halljoy::ry_receiver::Model(mg::Board(r),VendorId(),ProductId()):
      mg::Find(mg::Board(r),candidate.attributes.VendorID,candidate.attributes.ProductID);}
  bool Receiver() const{return candidate.receiver;}
  bool Jedel() const{return !Receiver() && mg::JedelKl166Board(board,VendorId(),ProductId());}
  bool Akko5075V3() const{return !Receiver() && mg::Akko5075V3Board(board,VendorId(),ProductId());}
  bool Akko5075Wired() const{return !Receiver() &&
      ((mg::Akko5075Usb(VendorId(),ProductId()) && !M1V5TmrWired()) || Akko5075V3());}
  bool M1V5TmrWired() const{return !Receiver() && mg::M1V5TmrBoard(board,VendorId(),ProductId());}
  bool M1V5TmrUk() const{return !Receiver() && mg::M1V5TmrUkBoard(board,VendorId(),ProductId());}
  bool Fun60UltraHe() const{return !Receiver() && mg::Fun60UltraHeBoard(board,VendorId(),ProductId());}
  bool GamaKayTk75Tmr4226() const{return !Receiver() && mg::GamaKayTk75Tmr4226Board(board,VendorId(),ProductId());}
  const std::uint16_t* roninKeys = nullptr;
  bool Ronin() const {
#if defined(HALLJOY_RUST_MAPPING)
    return roninKeys != nullptr;
#else
    return !Receiver() && VendorId()==0x3151 && ProductId()==0x5029 && (board==3669 || board==3934);
#endif
  }
  bool AllowsFactoryFallback() const{return Ronin() || Akko5075Wired() || M1V5TmrWired() || Fun60UltraHe() || GamaKayTk75Tmr4226();}
  bool Hator1809Wired() const{return !Receiver() && mg::Hator1809Usb(VendorId(),ProductId());}
  bool Fun60Max() const{return !Receiver() && mg::Fun60MaxBoard(board,VendorId(),ProductId());}
  bool Fun87He() const{return !Receiver() && mg::Fun87HeBoard(board,VendorId(),ProductId());}
  bool UrxCore75He() const{return !Receiver() && mg::UrxCore75HeBoard(board,VendorId(),ProductId());}
  unsigned InputBytes() const{return candidate.inputBytes;}
  bool JedelAlternate() const{return candidate.jedelAlternate;}
  bool StreamFirstReceiver() const{return Receiver() && halljoy::ry_receiver::StreamFirstTrial(VendorId(),ProductId(),board);}
  const char* ReceiverEvidenceName() const {
    if(board==4226)return "gamakay_tk75_tmr";
    return halljoy::ry_receiver::Fun60MaxTrial(VendorId(),ProductId(),board) ? "fun60_max" : "he108";
  }
  void ObserveTravel(unsigned slot,unsigned raw){
    const bool down=raw!=0;
    if(down==held[slot])return;
    held[slot]=down;
    const auto factory=g_slotFactory[slot];
    const auto assigned=g_slotAssigned[slot];
    if(down && UrxCore75He() && factory!=assigned && !urxBoundTravel[slot] && InputTrace_IsBound(factory)){
      urxBoundTravel[slot]=true;
      char line[128]{};
      _snprintf_s(line,_TRUNCATE,
          "evidence.urx_core75he.bound_position factory_hid=%02x assigned_keyboard=%u physical_seen=1",
          unsigned(factory),assigned?1u:0u);
      SupportLog_Evidence(line,true);
    }
    if(down)++heldCount;
    else{--heldCount;++releases;}
    if(heldCount>peakHeld || (!down && (releases & (releases-1))==0)){
      peakHeld=std::max(peakHeld,heldCount);
      char line[144]{};
      _snprintf_s(line,_TRUNCATE,"evidence.%s.travel simultaneous_max=%u releases=%u",
          board==3719?"womier":UrxCore75He()?"urx_core75he":Fun60Max()?"fun60_max":Hator1809Wired()?"hator1809":Fun87He()?"fun87_he":Fun60UltraHe()?"fun60_ultra_he":Ronin()?"ronin":GamaKayTk75Tmr4226()?"gamakay_tk75_tmr":"akko5075",peakHeld,releases);
      SupportLog_Evidence(line,true);
    }
  }
  void WomierOsEdge(const OsKey& key) {
    if(board!=3719 || !InputTrace_IsBound(key.hid))return;
    const auto& slots=Remapped()?g_slotAssigned:g_slotFactory;
    for(unsigned slot=0;slot<slots.size();++slot){
      if(slots[slot]!=key.hid)continue;
      auto& watch=womierRelease[slot];
      if(key.down){
        EndWomierRelease(slot,key.us,"next_down");
      }else if(!watch.upUs){
        const auto milli=g_factory.PhysicalMilli(static_cast<std::uint8_t>(slot+1));
        if(milli){
          watch.upUs=key.us;
          watch.hid=key.hid;
          watch.atUp=milli;
        }
      }
    }
  }
  void WomierInterrupt(unsigned slot,unsigned raw,LONGLONG sampleUs) {
    womierRelease[slot].interruptRaw=raw;
    womierRelease[slot].interruptUs=sampleUs;
    if(!raw)EndWomierRelease(slot,sampleUs,"interrupt_zero");
  }
  void WomierTable(unsigned slot,unsigned raw,bool stale,LONGLONG requestedUs) {
    auto& watch=womierRelease[slot];
    if(watch.upUs && requestedUs>=watch.upUs)watch.Table(raw,stale);
  }
  void EndWomierRelease(unsigned slot,LONGLONG nowUs,const char* end) {
    auto& watch=womierRelease[slot];
    if(!watch.upUs)return;
    LogWomierRelease(slot,nowUs,end);
    const auto interruptUs=watch.interruptUs;
    const auto interruptRaw=watch.interruptRaw;
    watch={};
    watch.interruptUs=interruptUs;
    watch.interruptRaw=interruptRaw;
  }
  void LogWomierPending(LONGLONG nowUs) {
    if(board!=3719)return;
    for(unsigned slot=0;slot<womierRelease.size();++slot)
      if(!womierRelease[slot].pendingLogged && LogWomierRelease(slot,nowUs,"pending"))
        womierRelease[slot].pendingLogged=true;
  }
  const auto& WomierReleaseState(unsigned slot) const {return womierRelease[slot];}
  auto& Radio(){return radio;}
  const auto& FeatureEvidence()const{return radioIo.lastFeature;}

private:
  bool LogWomierRelease(unsigned slot,LONGLONG nowUs,const char* state) {
    const auto& watch=womierRelease[slot];
    constexpr LONGLONG kReportAfterUs=120000; // Diagnostic threshold only.
    if(!watch.upUs || nowUs-watch.upUs<kReportAfterUs)return false;
    const auto hid=(Remapped()?g_slotAssigned:g_slotFactory)[slot];
    if(hid!=watch.hid || !InputTrace_IsBound(hid))return false;
    char line[288]{};
    _snprintf_s(line,_TRUNCATE,
        "evidence.womier.release hid=%02x slot=%u state=%s since_up_ms=%.1f at_up=%u native=%u irq_raw=%u irq_age_ms=%.1f table_raw=%u table_nonzero=%u table_zero=%u superseded=%u",
        hid,slot,state,Ms(nowUs-watch.upUs),watch.atUp,
        g_factory.PhysicalMilli(static_cast<std::uint8_t>(slot+1)),watch.interruptRaw,
        watch.interruptUs?Ms(nowUs-watch.interruptUs):-1.0,
        watch.tableRaw,watch.tableNonzero,watch.tableZeros,watch.superseded);
    SupportLog_Evidence(line,false);
    return true;
  }
  // Manufacturer driver timing (commonMsg -> sendMsg): 10 ms before each SET_FEATURE.
  static constexpr DWORD kExchangeGapMs = 10;
  bool Send(mg::Report &request) {
    if(candidate.receiver)return radio.SendKeyboard(request);
    if(!testIo)Sleep(kExchangeGapMs);
    lastCommand = request[1];
    return testIo ? testIo->Transfer(true,request) : Feature(handle.v,true,request);
  }
  Candidate candidate;
  WiredHidReplay* testIo;
  std::array<bool,128> held{},urxBoundTravel{};
  std::array<WomierRelease,128> womierRelease{};
  unsigned heldCount=0,peakHeld=0,releases=0;
  unsigned lastRejectedBoard=0;
  unsigned lastCommand=0;
  bool identityRejected=false;
  Handle handle,input;
  ReceiverIO radioIo{handle.v};
  halljoy::ry_receiver::Client<ReceiverIO> radio;
  bool enabled=false;
  bool poisoned = false;
};
void DrainOsKeys(Session* session=nullptr) {
  unsigned tail = g_osTail.load(std::memory_order_acquire);
  const unsigned head = g_osHead.load(std::memory_order_acquire);
  for (; tail != head; ++tail) {
    const OsKey key = g_osKeys[tail % g_osKeys.size()];
    if(session)session->WomierOsEdge(key);
    halljoy::ry_stream::PressRecord record{};
    if(g_timing.OsKey(key.hid,key.down,key.us,key.uiMs,record))WritePress(record);
  }
  g_osTail.store(tail,std::memory_order_release);
}
void RecordWiredSample(std::uint16_t hid,unsigned milli,LONGLONG nowUs,unsigned backlog) {
  halljoy::ry_stream::PressRecord record{};
  if(hid && (!milli || InputTrace_IsBound(hid)) && g_timing.Sample(hid,milli,nowUs,backlog,record))
    WritePress(record);
}
void Clear() {
  g_womierWaiting.store(false);
  g_urxWaiting.store(false);
  g_wiredReportBytes.store(32);
  g_connected.store(false);
  g_receiver.store(false);g_rfLiveness.Reset();g_avgUs.store(0);g_maxUs.store(0);
  halljoy::native_layout::Clear(g_token.exchange(0));
  g_factory.Clear();
  g_assigned.Clear();
  g_last.store(0);
}
bool Proof(Session &s) {
  mg::Report r{};
  if (!s.Query(s.Command(0x8f), r,
               [&](const auto &x) { return s.Match(x); }))
    return false;
  s.model = s.Model(r);
  s.board = mg::Board(r);
#if defined(HALLJOY_RUST_MAPPING)
  if(!s.Receiver())s.roninKeys=halljoy_ry_ronin_keys(s.board,s.VendorId(),s.ProductId());
#endif
  if(s.Receiver() && s.Radio().bootstrap.attempted){
    const auto& bootstrap=s.Radio().bootstrap;char line[192]{};
    _snprintf_s(line,_TRUNCATE,"evidence.rongyuan.rf bootstrap revision=1 confirmed=%u unprimed=%u fallback=%u stage=%u",
        bootstrap.confirmed,bootstrap.unprimed,bootstrap.fallback,bootstrap.stage);
    SupportLog_Evidence(line,true);
  }
  if(s.Receiver() && (s.StreamFirstReceiver() || rftrace::Matches(s.VendorId(),s.ProductId(),s.board))) {
    if(s.StreamFirstReceiver()){
      char trial[136]{};
      _snprintf_s(trial,_TRUNCATE,"evidence.%s.rf trial revision=2 board=%u receiver=%04x:%04x stream_first=1",
          s.ReceiverEvidenceName(),s.board,s.VendorId(),s.ProductId());
      SupportLog_Evidence(trial,true);
    }
    const bool synced=s.Radio().ResponseSyncActive() || s.Radio().BeginResponseSync();
    char syncLine[200]{};
    _snprintf_s(syncLine,_TRUNCATE,"evidence.rongyuan.rf sync_probe revision=7 confirmed=%u stage=%u receiver_version=%08x stream_attempt_allowed=1",
        synced?1:0,static_cast<unsigned>(s.Radio().stage),s.Radio().sync.version);
    SupportLog_Evidence(syncLine,true);
  }
  const unsigned usbVersion = r[8] | (r[9] << 8);
  unsigned version=usbVersion,radioVersion=0;
  mg::Report rf{};
  // Manufacturer scaling uses the radio/controller firmware when present,
  // even on wired USB. Do not derive travel units from USB bcdDevice.
  if(s.Query(s.Command(0x80),rf,[](const auto& x){return x[1]==0x80;},true)) {
    const unsigned radio=rf[2] | (rf[3]<<8);
    if(radio && radio!=65535)version=radioVersion=radio;
  }
  mg::Report features{};
  // Old firmware has no E6 reply marker: use its documented version scale.
  if(!s.Akko5075V3() && !s.M1V5TmrUk())s.Query(
      s.Command(0xe6), features,
      [](const auto &x) { return x[1] == 0xe6 && x[2] == 0xaa; }, true);
  s.units = mg::ModelUnits(*s.model, version, features);
  char evidence[240]{};
  _snprintf_s(evidence,_TRUNCATE,
      "evidence.rongyuan identity revision=4 board=%u vid=%04x pid=%04x firmware=%04x usb=%04x rf=%04x feature_cmd=%02x marker=%02x precision=%u units_per_mm=%u range_um=%u",
      s.board,s.VendorId(),s.ProductId(),version,usbVersion,radioVersion,features[1],features[2],features[3],s.units,s.model->rangeUm);
  SupportLog_Evidence(evidence,true);
  if (!s.units) {SupportLog_Event("rongyuan.unsupported_scale",s.board,SupportLog_Data(features[3]));SetLastError(ERROR_INVALID_DATA);return false;}
  return true;
}
bool Map(Session &s) {
  mg::Matrix assigned{};
  const bool factoryFallback=s.AllowsFactoryFallback();
  const bool urx=s.UrxCore75He();
  const bool fun60Max=s.Fun60Max();
  if(s.StreamFirstReceiver()){
    assigned=s.model->matrix;
    s.Radio().StreamOnlyForPendingMetadata();
    char mapping[116]{};
    _snprintf_s(mapping,_TRUNCATE,"evidence.%s.rf mapping factory=1 live_remaps=0",s.ReceiverEvidenceName());
    SupportLog_Evidence(mapping,true);
  }else if(s.Receiver() && s.VendorId()==0x379a && mg::HatorUltima(s.board)){
    // Factory physical channels are independent of optional live assignment
    // metadata. Start analog without an eight-page profile transaction.
    assigned=s.model->matrix;
    SupportLog_Evidence("evidence.hator mapping factory=1 live_remaps=0",true);
  }else{
    const bool keydous=s.Receiver() && rftrace::Matches(s.VendorId(),s.ProductId(),s.board);
    const auto readAssignments=[&]{
      const bool optional=(s.board==3719 || factoryFallback || s.Jedel() || urx || fun60Max || s.Hator1809Wired()) && !s.Receiver();
#if defined(HALLJOY_RUST_MAPPING)
      struct Transport { Session& session; bool optional; } transport{s, optional};
      return halljoy_ry_assignments_v1(&transport, [](void* opaque, std::uint8_t op,
          std::uint8_t a, std::uint8_t b, std::uint8_t page, std::uint8_t* output) {
        auto& io = *static_cast<Transport*>(opaque);
        mg::Report reply{};
        const auto valid = [op](const mg::Report& r) {
          return op == 0x84 ? r[1] == 0x84 && r[2] < 8 : mg::ValidAssignments(r);
        };
        if (!io.session.Query(io.session.Command(op,a,b,page), reply, valid, io.optional))
          return false;
        std::copy(reply.begin(),reply.end(),output);
        return true;
      }, assigned.data());
#else
      mg::Report r{};
      if(!s.Query(s.Command(0x84,255),r,[](const auto& x){return x[1]==0x84 && x[2]<8;},optional))return false;
      const auto profile=r[2];
      for(unsigned page=0;page<8;++page){
        if(!s.Query(s.Command(0x8a,profile,255,static_cast<std::uint8_t>(page)),r,mg::ValidAssignments,optional))return false;
        std::copy(r.begin()+1,r.end(),assigned.begin()+64*page);
      }
      return true;
#endif
    };
    if((keydous && !s.Radio().ResponseSyncActive()) || !readAssignments()){
      if(s.board==3719 && !s.Receiver()){
        // Physical positions survive a missing profile or a malformed assignment page.
        assigned=s.model->matrix;
        SupportLog_Evidence("evidence.womier mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(s.Jedel()) {
        assigned=s.model->matrix;
        SupportLog_Evidence("evidence.jedel_kl166 mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(factoryFallback) {
        assigned=s.model->matrix;
        SupportLog_Evidence(s.M1V5TmrWired()?"evidence.m1_v5_tmr mapping=factory reason=assignment_metadata_unavailable":
            s.Fun87He()?"evidence.fun87_he mapping=factory reason=assignment_metadata_unavailable":
            s.Fun60UltraHe()?"evidence.fun60_ultra_he mapping=factory reason=assignment_metadata_unavailable":
            s.Ronin()?"evidence.ronin mapping=factory reason=assignment_metadata_unavailable":
            s.GamaKayTk75Tmr4226()?"evidence.gamakay_tk75_tmr mapping=factory reason=assignment_metadata_unavailable":
            "evidence.akko5075 mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(fun60Max){
        assigned=s.model->matrix;
        SupportLog_Evidence("evidence.fun60_max mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(s.Hator1809Wired()){
        assigned=s.model->matrix;
        SupportLog_Evidence("evidence.hator1809 mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(urx){
        assigned=s.model->matrix;
        SupportLog_Evidence("evidence.urx_core75he mapping=factory reason=assignment_metadata_unavailable",true);
      }else if(keydous){
        assigned=s.model->matrix;
        s.Radio().StreamOnlyForPendingMetadata();
        SupportLog_Evidence("evidence.rongyuan.rf map_unavailable action=continue factory_channels=1 live_remaps=0",true);
      }else return false;
    }
  }
  std::array<halljoy::native_layout::Key, 128> keys{};
  unsigned count = 0;
  unsigned urxRemapped=0,urxUnassigned=0,urxSpecial=0;
  g_slotFactory = {};
  g_slotAssigned = {};
  for (unsigned slot = 0; slot < 128; ++slot) {
    const auto factory = s.roninKeys ? s.roninKeys[slot] :
        mg::ModelKey(*s.model,s.model->matrix.data() + slot * 4);
#if !defined(HALLJOY_RUST_MAPPING)
    if(s.Ronin() && slot==10)continue;
#endif
    if (!factory)
      continue;
    const auto* assignment = assigned.data() + slot * 4;
    const auto action = mg::ModelKey(*s.model,assignment);
    const auto id = static_cast<std::uint8_t>(slot + 1);
    if (!g_factory.Bind(id, factory) ||
        (action && !g_assigned.Bind(id, action)))
      return false;
    g_slotFactory[slot] = factory;
    g_slotAssigned[slot] = action;
    auto& key=keys[count++];
    key={factory,action};
    if(urx){
      if(action){
        urxRemapped+=factory!=action;
      }else if(std::any_of(assignment,assignment+4,[](std::uint8_t byte){return byte!=0;})){
        // The vendor uses an all-zero entry for a disabled key. Other
        // actions without a single keyboard HID still have an assignment.
        wcscpy_s(key.label.data(),key.label.size(),L"Special action");
        ++urxSpecial;
      }else{
        ++urxUnassigned;
      }
    }
  }
  if(urx){
    char line[160]{};
    _snprintf_s(line,_TRUNCATE,
        "evidence.urx_core75he.assignment_counts keyboard_remaps=%u unassigned=%u special_actions=%u",
        urxRemapped,urxUnassigned,urxSpecial);
    SupportLog_Evidence(line,true);
  }
  const auto token =
      halljoy::layout_identity::Token("rongyuan-stream", s.model->product);
  const bool layoutPublished=token && halljoy::native_layout::Publish(token,keys.data(),count);
  if(token && !layoutPublished){
    if(!s.Jedel() && !factoryFallback && !urx && !fun60Max && !s.Hator1809Wired() && s.board!=3719 && (s.VendorId()!=0x379a || !mg::HatorUltima(s.board)) &&
       !s.StreamFirstReceiver() && !rftrace::Matches(s.VendorId(),s.ProductId(),s.board))return false;
    SupportLog_Evidence(s.Jedel()?"evidence.jedel_kl166 layout_cache=unavailable analog_continues=1":
        s.Fun87He()?"evidence.fun87_he layout_cache=unavailable analog_continues=1":
        s.Fun60UltraHe()?"evidence.fun60_ultra_he layout_cache=unavailable analog_continues=1":
        s.M1V5TmrWired()?"evidence.m1_v5_tmr layout_cache=unavailable analog_continues=1":
        s.Ronin()?"evidence.ronin layout_cache=unavailable analog_continues=1":
        s.GamaKayTk75Tmr4226()?"evidence.gamakay_tk75_tmr layout_cache=unavailable analog_continues=1":
        factoryFallback?"evidence.akko5075 layout_cache=unavailable analog_continues=1":
        urx?"evidence.urx_core75he layout_cache=unavailable analog_continues=1":
        fun60Max?"evidence.fun60_max layout_cache=unavailable analog_continues=1":
        s.board==3719?"evidence.womier layout_cache=unavailable analog_continues=1":s.VendorId()==0x379a?"evidence.hator layout publish_failed=1 analog_continues=1":
        "evidence.rongyuan.rf layout publish_failed=1 analog_continues=1",true);
  }
  g_token.store(layoutPublished?token:0);
  g_board.store(s.board); // Telemetry resolves the model with the device's own identity.
  g_vid.store(s.VendorId());g_pid.store(s.ProductId());
  g_units.store(s.units);
  g_mapped.store(count);
  return true;
}
// `hid` receives the key the sample belongs to (0 for non-key slots), `milli` its depth.
bool Publish(const mg::Sample& sample, const mg::Model& model, std::uint64_t now, std::uint16_t& hid, unsigned& milli, bool stream=true, bool retainWhileOnline=false) {
  hid=0;milli=0;
  if(sample.raw>6*g_units.load())return false;
  if(!g_slotFactory[sample.slot])return true; // Known non-key/encoder slots never become analog keys.
  const auto id=static_cast<std::uint8_t>(sample.slot+1);
  const auto value=mg::Depth(sample.raw,g_units.load(),model.rangeUm);
  g_factory.PublishDepth(id,value,now,retainWhileOnline);
  g_assigned.PublishDepth(id,value,now,retainWhileOnline);
  if(stream) {
    g_reconcile.Stream(sample.slot,static_cast<std::uint16_t>(sample.raw));
    if(sample.raw && ReconcileEvent())SetEvent(ReconcileEvent());
  }
  hid=(Remapped()?g_slotAssigned:g_slotFactory)[sample.slot];
  milli=static_cast<unsigned>(value*1000.0f+0.5f);
  g_last.store(now);++g_ok;return true;
}
// The 3719 producer reads E5 FE as four LE16 pages. Deltas stay on the HID
// reader; this mailbox bounds queued snapshots even if the reader falls behind.
struct WomierPage {
  bool ready=false;
  LONGLONG requestedUs=0;
  halljoy::ry_stream::Reconcile::Seqs before{};
  halljoy::rongyuan::Values depth{};
};
struct ReconcilerContext {
  Session* session;
  unsigned units,board;
  HANDLE stop;
  std::mutex pagesLock;
  std::array<WomierPage,4> pages{};
  unsigned appliedPages=0, recoveredPresses=0, recoveredReleases=0;
};

bool ReadDepthPage(Session& session,unsigned units,unsigned page,halljoy::rongyuan::Values& depth) {
  const auto request=session.Command(0xe5,0xfe,1,static_cast<std::uint8_t>(page));
  mg::Report reply{};
  return session.Query(request,reply,[&](const auto& data) {
    return !std::equal(request.begin()+1,request.begin()+9,data.begin()+1) &&
           halljoy::rongyuan::ParseTravel(data,units,depth);
  },true);
}

bool ReadWomierPage(ReconcilerContext& ctx,unsigned page) {
  WomierPage result{};
  result.requestedUs=NowUs();
  result.before=g_reconcile.Before(page);
  if(!ReadDepthPage(*ctx.session,ctx.units,page,result.depth))return false;
  result.ready=true;
  std::lock_guard<std::mutex> lock(ctx.pagesLock);
  ctx.pages[page]=result;
  return true;
}

// Observe OEM depth pages while admission awaits the first stream sample.
// The firmware has not been shown to provide fresh normal-mode pages.
unsigned __stdcall Fun87DepthProbe(void* arg) {
  auto& ctx=*static_cast<ReconcilerContext*>(arg);
  std::array<halljoy::rongyuan::Values,4> previous{};
  std::array<bool,128> changed{};
  unsigned pageMask=0,reads=0,failures=0;
  DWORD lastError=ERROR_SUCCESS;
  const auto waiting=[&]{
    return !g_stop.load() && !g_connected.load() && WaitForSingleObject(ctx.stop,0)==WAIT_TIMEOUT;
  };
  for(unsigned sweep=0;sweep<24 && waiting();++sweep){
    for(unsigned page=0;page<previous.size() && waiting();++page){
      halljoy::rongyuan::Values depth{};
      if(!ReadDepthPage(*ctx.session,ctx.units,page,depth)){
        lastError=GetLastError();
        ++failures;
        continue;
      }
      if(pageMask & (1u<<page)){
        for(unsigned offset=0;offset<depth.size();++offset){
          const auto slot=static_cast<unsigned>(depth.size())*page+offset;
          if(g_slotFactory[slot] && previous[page][offset]!=depth[offset])changed[slot]=true;
        }
      }
      pageMask|=1u<<page;
      previous[page]=depth;
      ++reads;
    }
    if(!reads || WaitForSingleObject(ctx.stop,80)!=WAIT_TIMEOUT)break;
  }
  if(!reads && !failures)return 0;
  char line[200]{};
  _snprintf_s(line,_TRUNCATE,
      "evidence.fun87_he depth_probe reads=%u failures=%u page_mask=%02x changing_slots=%u last_error=%lu stream=%u",
      reads,failures,pageMask,static_cast<unsigned>(std::count(changed.begin(),changed.end(),true)),
      lastError,g_connected.load()?1u:0u);
  SupportLog_Evidence(line,true);
  return 0;
}

unsigned __stdcall WomierTableReader(void* arg) {
  auto& ctx=*static_cast<ReconcilerContext*>(arg);
  unsigned failures=0,totalFailures=0;
  bool tableAnswered=false;
  for(unsigned page=0;!g_stop.load() && WaitForSingleObject(ctx.stop,0)!=WAIT_OBJECT_0;page=(page+1)%4) {
    // Encoder and padding positions have no independently mapped depth.
    const auto first=g_slotFactory.begin()+32*page;
    if(std::none_of(first,first+32,[](auto hid){return hid!=0;}))continue;
    if(ReadWomierPage(ctx,page)){
      tableAnswered=true;
      failures=0;
      SetEvent(CorrectionEvent());
    }else{
      const DWORD error=GetLastError();
      ++totalFailures;
      if(!g_stop.load() && (totalFailures & (totalFailures-1))==0)SupportLog_Event("womier.depth_read_failed",page,SupportLog_Win32(error));
      if(++failures>=3){
        if(!tableAnswered)break;
        // A known-working table may be briefly busy. Keep the delta reader running.
        if(WaitForSingleObject(ctx.stop,1000)!=WAIT_TIMEOUT)break;
      }
    }
  }
  return 0;
}

void ApplyWomierPages(ReconcilerContext& ctx,bool& awaitingTravel) {
  std::array<WomierPage,4> pages{};
  {
    std::lock_guard<std::mutex> lock(ctx.pagesLock);
    pages.swap(ctx.pages);
  }
  auto& session=*ctx.session;
  DrainOsKeys(&session);
  const auto sampleUs=NowUs();
  for(unsigned page=0;page<pages.size();++page){
    const auto& frame=pages[page];
    if(!frame.ready)continue;
    const auto current=g_reconcile.Before(page);
    const auto now=GetTickCount64();
    for(unsigned i=0;i<32;++i){
      const unsigned slot=page*32+i;
      if(!g_slotFactory[slot])continue;
      const unsigned raw=frame.depth[i];
      const bool superseded=current[i]!=frame.before[i];
      session.WomierTable(slot,raw,superseded,frame.requestedUs);
      if(superseded)continue;
      const auto previous=g_factory.PhysicalMilli(static_cast<std::uint8_t>(slot+1));
      if(previous!=mg::Depth(raw,ctx.units,session.model->rangeUm) || awaitingTravel){
        std::uint16_t hid=0;
        unsigned milli=0;
        if(!Publish({slot,raw},*session.model,now,hid,milli,false))continue;
        g_reconcile.Stream(slot,static_cast<std::uint16_t>(raw));
        session.ObserveTravel(slot,raw);
        RecordWiredSample(hid,milli,sampleUs,0);
        if(!milli)session.EndWomierRelease(slot,sampleUs,"table_zero");
        if(!previous && milli)++ctx.recoveredPresses;
        if(previous && !milli)++ctx.recoveredReleases;
        if(awaitingTravel){
          awaitingTravel=false;
          g_connected.store(true);
          g_womierWaiting.store(false);
          SupportLog_Event("womier.depth_ready",session.board,SupportLog_Data(page));
        }
      }
    }
    ++ctx.appliedPages;
    if((ctx.appliedPages & (ctx.appliedPages-1))==0){
      char line[160]{};
      _snprintf_s(line,_TRUNCATE,"evidence.womier.depth pages=%u presses_from_table=%u releases_from_table=%u",
                  ctx.appliedPages,ctx.recoveredPresses,ctx.recoveredReleases);
      SupportLog_Evidence(line,true);
    }
  }
  session.LogWomierPending(sampleUs);
}
// Reads the table pages that hold a non-zero, unconfirmed key (E5 FE, one page = 32 slots),
// paced only by the vendor's command exchange; sleeps while every key is idle or confirmed.
// A board that does not answer E5 FE keeps the plain stream for the rest of the session.
unsigned __stdcall Reconciler(void* arg) {
  auto& ctx=*static_cast<ReconcilerContext*>(arg);
  const HANDLE waits[]={ctx.stop,ReconcileEvent()};
  constexpr unsigned kNeverAnswered=3;
  unsigned reads=0,failures=0,failuresInRow=0,failureLines=0;
  while(!g_stop.load() && WaitForSingleObject(ctx.stop,0)!=WAIT_OBJECT_0) {
    const int page=g_reconcile.NextPage();
    if(page<0) {
      if(!waits[1] || WaitForMultipleObjects(2,waits,FALSE,INFINITE)==WAIT_OBJECT_0)break;
      continue;
    }
    const auto seqs=g_reconcile.Before(static_cast<unsigned>(page));
    mg::Report reply{};halljoy::rongyuan::Values table{};
    if(!ctx.session->Query(ctx.session->Command(0xe5,0xfe,1,static_cast<std::uint8_t>(page)),reply,
        [&](const auto& x){return halljoy::rongyuan::ParseTravel(x,ctx.units,table);},true)) {
      // Tester log 2026-10-21: after 29 s of good reads one reply was not ready within the
      // exchange window (error 13). That is the firmware being busy, not a missing command:
      // the keys stay unconfirmed and the next pass reads the page again. Only a board that
      // never answered gives up (three failures before any good read).
      const DWORD error=GetLastError();
      ++failures;++failuresInRow;
      char line[192]{};
      if(failureLines<16 || (!reads && failures>=kNeverAnswered)) {
        ++failureLines;
        _snprintf_s(line,_TRUNCATE,"evidence.rongyuan reconcile_failed board=%u page=%d error=%lu reads=%u failures=%u",
                    ctx.board,page,error,reads,failures);
        SupportLog_Evidence(line,true);
      }
      if(!reads && failures>=kNeverAnswered) {
        _snprintf_s(line,_TRUNCATE,"evidence.rongyuan reconcile_unavailable board=%u page=%d error=%lu",ctx.board,page,error);
        SupportLog_Evidence(line,true);
        break;
      }
      if(ctx.session->Poisoned())break;  // the control pipe failed: the session is ending anyway
      continue;
    }
    ++reads;
    if(failuresInRow) {
      char line[160]{};
      _snprintf_s(line,_TRUNCATE,"evidence.rongyuan reconcile_resumed board=%u page=%d after_failures=%u reads=%u",
                  ctx.board,page,failuresInRow,reads);
      if(failureLines<16)SupportLog_Evidence(line,true);
      failuresInRow=0;
    }
    std::vector<halljoy::ry_stream::Reconcile::Correction> found;
    g_reconcile.Table(static_cast<unsigned>(page),seqs,table.data(),found);
    if(found.empty())continue;
    {
      std::lock_guard<std::mutex> lock(g_correctionLock);
      g_corrections.insert(g_corrections.end(),found.begin(),found.end());
    }
    if(CorrectionEvent())SetEvent(CorrectionEvent());
  }
  return 0;
}
// Reader thread: applies queued table values whose key got no newer stream sample.
void ApplyCorrections(const mg::Model& model) {
  std::vector<halljoy::ry_stream::Reconcile::Correction> pending;
  {
    std::lock_guard<std::mutex> lock(g_correctionLock);
    pending.swap(g_corrections);
  }
  for(const auto& c:pending) {
    if(!g_reconcile.Accept(c))continue;
    const LONGLONG sampleUs=NowUs();
    mg::Sample sample{};sample.slot=c.slot;sample.raw=c.raw;
    std::uint16_t hid=0;unsigned milli=0;
    if(!Publish(sample,model,GetTickCount64(),hid,milli))continue;
    if(hid) {
      DrainOsKeys();
      halljoy::ry_stream::PressRecord record{};
      if((!milli || InputTrace_IsBound(hid)) && g_timing.Sample(hid,milli,sampleUs,0,record))WritePress(record);
    }
    // Every applied correction is evidence of a report the keyboard did not deliver.
    char line[160]{};
    _snprintf_s(line,_TRUNCATE,"evidence.rongyuan reconcile slot=%u hid=%02x stream=%u table=%u",
                c.slot,hid,c.stream,c.raw);
    SupportLog_Evidence(line,g_reconcileLines++<kReconcileKeptLines);
  }
}

void ReceiverEvidence(Session& s,unsigned phase,DWORD error) {
  static unsigned attempts=0,lastPhase=~0u,lastStage=~0u;
  const unsigned attempt=++attempts,stage=static_cast<unsigned>(s.Radio().stage);
  if(phase==lastPhase && stage==lastStage && (attempt&(attempt-1)) && attempt%30)return;
  lastPhase=phase;lastStage=stage;
  char line[320]{};
  _snprintf_s(line,_TRUNCATE,
      "evidence.rongyuan.rf attempt=%u phase=%u stage=%u reason=%s command=%02x error=%lu board=%u units=%u online=%u send=%u read=%u boot=%u exchanges=%u polls=%u page=%u snapshot_reason=%u devices=%u keyboard_state=%u",
      attempt,phase,stage,halljoy::ry_receiver::StageName(s.Radio().stage),s.Radio().command,error,s.board,s.units,s.Radio().lastStatus.online?1:0,
      s.Radio().lastStatus.send?1:0,s.Radio().lastStatus.read?1:0,s.Radio().lastStatus.boot?1:0,
      s.Radio().exchanges,s.Radio().statusReads,s.Radio().page,s.Radio().snapshotProblem,
      s.Radio().lastStatus.devices,s.Radio().lastStatus.keyboardState);
  SupportLog_Evidence(line,true);
  const auto& io=s.FeatureEvidence();const auto& bootstrap=s.Radio().bootstrap;
  char transport[384]{};_snprintf_s(transport,_TRUNCATE,
      "evidence.rongyuan.rf control revision=1 operation=%s completed=%u bytes=%u report_id=%u transport_error=%u shape_error=%u bootstrap_attempted=%u bootstrap_confirmed=%u bootstrap_fallback=%u bootstrap_stage=%u bootstrap_unprimed=%u",
      io.write?"set":"get",io.completed?1u:0u,io.bytes,io.reportId,io.transportError,io.shape,
      bootstrap.attempted,bootstrap.confirmed,bootstrap.fallback,bootstrap.stage,bootstrap.unprimed);
  SupportLog_Evidence(transport,true);
}

// Runs on the support writer, independent of control and interrupt I/O.
void WriteKeydousRfTrace() noexcept {
  struct Reading {unsigned hid=0,physical=0,effective=0;};
  rftrace::State snapshot;
  std::array<Reading,rftrace::kSlots> readings{};
  bool connected=false,streaming=false;
  unsigned bad=0,other=0,ioError=0;
  {
    std::lock_guard<std::mutex> lock(g_rfPublication);
    if(!g_rfTraceActive)return;
    snapshot=g_rfTrace;
    const bool remapped=Remapped();
    const auto& map=remapped?g_slotAssigned:g_slotFactory;
    const auto& published=remapped?g_assigned:g_factory;
    const auto now=GetTickCount64();
    streaming=g_rfLiveness.Streaming();
    connected=g_connected.load() && g_rfLiveness.Connected(now,g_last.load());
    bad=g_rfTraceBad.load();other=g_rfTraceOther.load();ioError=g_rfTraceIo.load();
    for(unsigned slot=0;slot<readings.size();++slot) {
      const auto hid=map[slot];
      if(!hid)continue;
      const auto physical=published.PhysicalMilli(static_cast<std::uint8_t>(slot+1));
      readings[slot]={hid,physical,0};
      if(connected && (physical || snapshot.slots[slot].streamCount))
        readings[slot].effective=published.Read(hid,now,halljoy::ry_receiver::Liveness::kFreshMs,streaming).milli;
    }
  }
  static unsigned previousSession=0,nextSlot=0;
  static std::array<rftrace::Slot,rftrace::kSlots> previous{};
  static std::array<unsigned,rftrace::kSlots> previousHid{};
  const bool first=previousSession!=snapshot.session;
  if(first){previousSession=snapshot.session;nextSlot=0;previous={};previousHid={};}
  char line[640]{};
  _snprintf_s(line,_TRUNCATE,"trace.keydous_rf.health revision=%u session=%u units=%u connected=%u streaming=%u rejected=%u other=%u io_error=%u",
      rftrace::kRevision,snapshot.session,snapshot.units,connected?1:0,streaming?1:0,bad,other,ioError);
  SupportLog_Trace(line);
  rftrace::FormatControl(line,sizeof line,snapshot.session,snapshot.control);
  SupportLog_Trace(line);
  rftrace::FormatProgress(line,sizeof line,snapshot.session,snapshot.control);
  SupportLog_Trace(line);
  for(unsigned page=0;page<snapshot.pages.size();++page) {
    rftrace::FormatPage(line,sizeof line,snapshot.session,page,snapshot.pages[page]);
    SupportLog_Trace(line);
  }
  // Limit logging only. Sample collection and analog I/O run at their original pace.
  unsigned emitted=0,visited=0;
  for(;visited<readings.size() && emitted<12;++visited) {
    const unsigned slot=(nextSlot+visited)%static_cast<unsigned>(readings.size());
    const auto& current=snapshot.slots[slot];
    const auto& read=readings[slot];
    if(!read.hid || !InputTrace_IsBound(static_cast<std::uint16_t>(read.hid)))continue;
    if(previousHid[slot]==read.hid && !current.appliedRaw && !read.physical && !previous[slot].appliedRaw &&
       current.streamCount==previous[slot].streamCount && current.skippedZeroMs==previous[slot].skippedZeroMs &&
       current.drainedMs==previous[slot].drainedMs)continue;
    rftrace::FormatSlot(line,sizeof line,snapshot.session,slot,read.hid,current,read.physical,read.effective);
    SupportLog_Trace(line);++emitted;previous[slot]=current;previousHid[slot]=read.hid;
  }
  nextSlot=(nextSlot+visited)%static_cast<unsigned>(readings.size());
}

// A pending interrupt read is consumed on its own thread. Feature/table traffic
// never sits between a received depth packet and publication to the gamepad.
class ReceiverStreamPump {
 public:
  std::mutex& publication=g_rfPublication;
  halljoy::ry_receiver::StreamOrder order;
  std::atomic<unsigned> packets{0},malformed{0},ioError{0},maxGapUs{0};
  DWORD startError=ERROR_SUCCESS;
  explicit ReceiverStreamPump(Session& session,bool trace):s(session),trace_(trace){}
  ~ReceiverStreamPump(){Stop();}
  bool Start(){
    stop=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    if(!stop || !s.OpenInput()){startError=GetLastError();return false;}
    thread=reinterpret_cast<HANDLE>(_beginthreadex(nullptr,0,Entry,this,0,nullptr));
    if(!thread){startError=GetLastError();return false;}
    // Session remembers even an ambiguous enable so its destructor disables it.
    const bool enabled=s.Enable();if(!enabled)startError=GetLastError();return enabled;
  }
  void Stop(){
    if(stop)SetEvent(stop);
    if(thread){CancelIoEx(s.Input(),nullptr);WaitForSingleObject(thread,INFINITE);CloseHandle(thread);thread=nullptr;}
    if(stop){CloseHandle(stop);stop=nullptr;}
  }
 private:
  Session& s;
  const bool trace_;
  HANDLE stop=nullptr,thread=nullptr;
  static unsigned __stdcall Entry(void* arg){return static_cast<ReceiverStreamPump*>(arg)->Read();}
  unsigned Read(){
    DWORD task=0;const HANDLE mmcss=AvSetMmThreadCharacteristicsW(L"Games",&task);
    SetThreadPriority(GetCurrentThread(),THREAD_PRIORITY_HIGHEST);
    std::array<unsigned char,32> data{};HidIoOperation read(s.Input());
    LONGLONG previous=0;ULONGLONG nextSummary=0;
    const bool trial=s.StreamFirstReceiver();
    std::array<unsigned,128> trialDepth{};
    unsigned held=0,peakHeld=0,released=0,positivePackets=0,depthChanges=0;
    bool trialShapeLogged=false;
    while(!g_stop.load() && WaitForSingleObject(stop,0)!=WAIT_OBJECT_0){
      DWORD error=0,done=0;
      const auto started=read.StartRead(data.data(),static_cast<DWORD>(data.size()),&error);
      if(started==HidIoOperation::StartResult::Failed){ioError.store(error);if(trace_)g_rfTraceIo.store(error);break;}
      if(started==HidIoOperation::StartResult::Pending){
        const HANDLE waits[]={read.Event(),stop};
        if(WaitForMultipleObjects(2,waits,FALSE,INFINITE)!=WAIT_OBJECT_0){read.CancelAndDrain(&done,&error);break;}
      }
      if(!read.Finish(&done,&error,false)){
        if(!g_stop.load()){ioError.store(error);if(trace_)g_rfTraceIo.store(error);}
        break;
      }
      const bool other=done==32 && data[0]==5 && data[1]!=0x1b;
      mg::Sample sample{};
      const bool parsed=mg::Parse(data.data(),done,sample);
      if(!parsed || sample.raw>6*s.units){
        if(other && trace_)++g_rfTraceOther;
        if(!other && trace_)++g_rfTraceBad;
        const unsigned bad=other?0u:++malformed;
        if(trial && !trialShapeLogged){
          char line[180]{};
          _snprintf_s(line,_TRUNCATE,"evidence.%s.rf stream_shape bytes=%lu report5=%u opcode_1b=%u slot_valid=%u depth_in_range=%u malformed=%u",
              s.ReceiverEvidenceName(),done,done && data[0]==5,done>1 && data[1]==0x1b,parsed,parsed && sample.raw<=6*s.units,bad);
          SupportLog_Evidence(line,true);
          trialShapeLogged=true;
        }
        continue;
      }
      const auto now=NowUs();unsigned received=0;
      {std::lock_guard<std::mutex> lock(publication);
        std::uint16_t hid=0;unsigned milli=0;
        const auto tick=GetTickCount64();
        const bool mapped=g_slotFactory[sample.slot]!=0;
        if(trace_ && mapped)g_rfTrace.slots[sample.slot].Stream(sample.raw,tick);
        if(mapped && Publish(sample,*s.model,tick,hid,milli,false,true)){
          if(trace_)g_rfTrace.slots[sample.slot].Applied(rftrace::Source::Stream,sample.raw,tick);
          order.Event(sample.slot,sample.raw);
          g_rfLiveness.Status(tick,true);
          received=++packets;
          if(received==1)g_rfLiveness.ConfirmStream();
          g_connected.store(true);
          if(previous)maxGapUs.store(std::max(maxGapUs.load(),static_cast<unsigned>(std::min<LONGLONG>(0xffffffffll,now-previous))));
          previous=now;
        }
      }
      if(trial && received){
        auto& old=trialDepth[sample.slot];
        const bool release=old && !sample.raw;
        const bool newPress=!old && sample.raw;
        const bool varying=old && sample.raw && old!=sample.raw;
        if(sample.raw)++positivePackets;
        if(release){--held;++released;}
        if(newPress)++held;
        if(varying)++depthChanges;
        old=sample.raw;
        const bool newPeak=held>peakHeld;
        peakHeld=std::max(peakHeld,held);
        if(received==1 || (sample.raw && positivePackets==1) || (release && released==1) ||
           (varying && depthChanges==1) || (newPeak && peakHeld<=8)){
          char line[208]{};
          _snprintf_s(line,_TRUNCATE,"evidence.%s.rf stream_travel packets=%u positive_packets=%u peak_simultaneous=%u releases=%u varying_depth=%u",
              s.ReceiverEvidenceName(),received,positivePackets,peakHeld,released,depthChanges);
          SupportLog_Evidence(line,true);
        }
      }
      const auto tick=GetTickCount64();
      if(received && (received==1 || received==8 || received==64 || tick>=nextSummary)){
        char line[192]{};
        _snprintf_s(line,_TRUNCATE,"evidence.rongyuan.rf stream revision=3 packets=%u malformed=%u io_error=%u max_gap_us=%u",
                    received,malformed.load(),ioError.load(),maxGapUs.load());
        SupportLog_Evidence(line,true);
        SupportLog_Event("rongyuan.rf_stream",received,SupportLog_Data(ioError.load()));
        nextSummary=tick+30000;
      }
    }
    if(mmcss)AvRevertMmThreadCharacteristics(mmcss);
    return 0;
  }
};

bool RunReceiver(const Candidate& c,bool& identityRejected) {
  Clear();Session s(c);unsigned phase=1;
  const bool ready=s.Open() && (phase=2,Proof(s)) && (phase=3,Map(s));
  if(!ready) {
    ReceiverEvidence(s,phase,GetLastError());identityRejected=s.IdentityRejected();Clear();return false;
  }
  if(!NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,c.path.c_str(),NativeAnalogProtocol::RongYuanStream) &&
     !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),NativeAnalogProtocol::RongYuanStream)){
    ReceiverEvidence(s,6,ERROR_SHARING_VIOLATION);Clear();return false;
  }
  g_receiver.store(true);g_avgUs.store(0);g_maxUs.store(0);
  const unsigned topology=g_topology.load();
  const bool trace=rftrace::Matches(c.attributes.VendorID,c.attributes.ProductID,s.board);
  struct TraceLifetime {
    bool active;
    void Stop() noexcept {
      if(!active)return;
      std::lock_guard<std::mutex> lock(g_rfPublication);
      g_rfTraceActive=false;active=false;
      SupportLog_SetReceiverTraceProvider(nullptr);
    }
    ~TraceLifetime(){Stop();}
  } traceLifetime{trace};
  ReceiverStreamPump stream(s,trace);
  if(trace){
    {
      std::lock_guard<std::mutex> lock(stream.publication);
      g_rfTrace={};g_rfTrace.session=++g_rfTraceSession;g_rfTrace.units=s.units;
      g_rfTraceBad.store(0);g_rfTraceOther.store(0);g_rfTraceIo.store(0);
      g_rfTraceActive=true;
    }
    SupportLog_Trace("trace.keydous_rf.begin revision=8 board=3793 receiver=3151:5038 scope=bound_slots");
    SupportLog_SetReceiverTraceProvider(&WriteKeydousRfTrace);
  }
  const bool streamEligible=!c.inputPath.empty();
  bool streamActive=false,streamAttempted=false;
  if(halljoy::ry_receiver::StartBeforeTable(s.VendorId(),s.ProductId(),s.board,streamEligible,
      streamAttempted,streamActive,stream,[&]{g_rfLiveness.StopStream();s.DisableStream();})){
    const auto error=streamActive?ERROR_SUCCESS:stream.startError;
    char initial[224]{};
    _snprintf_s(initial,_TRUNCATE,"evidence.%s.rf bootstrap revision=2 stream_first=1 input_present=%u stream_requested=%u error=%lu table_fallback=1",
        s.ReceiverEvidenceName(),streamEligible?1:0,streamActive?1:0,error);
    SupportLog_Evidence(initial,true);
  }
  // Other receivers seed the table first. These boards already attempted its independent
  // input source above, so a missing E5 response cannot prevent1B subscription.
  char bootstrap[176]{};
  _snprintf_s(bootstrap,_TRUNCATE,"evidence.rongyuan.rf bootstrap revision=9 initial_depth_before_stream=%u remote_dispatch_us=%u",s.StreamFirstReceiver()?0:1,s.Radio().DispatchUs());
  SupportLog_Evidence(bootstrap,true);
  unsigned pages=0,sweeps=0,peak=0,releases=0,everPositive=0,varying=0,transients=0;
  unsigned page=0,tableAdjustments=0,zeroFixes=0,superseded=0,zeroReports=0,reportedZeros=0;
  ULONGLONG nextSummary=0,nextZeroReport=0;
  std::uint64_t sweepStart=static_cast<std::uint64_t>(NowUs()),sumSweepUs=0;
  std::array<std::uint16_t,128> previous{};
  std::array<bool,128> positive{},moved{};
  unsigned initialMappedMin=0xffff,initialNonkeyPositive=0,initialRepeatedPages=0;
  unsigned tableMilestones=0,tableActive=0,tablePeak=0;
  std::array<bool,128> tableHeld{};
  unsigned trialWaits=0,lastTrialStage=~0u;
  // Page() resumes a timed-out request without sending it again. Keep its
  // publication ticket until that response is consumed, even across retries.
  halljoy::ry_receiver::StreamOrder::Ticket ticket{};
  bool retainTable=false;
  while(!g_stop.load() && topology==g_topology.load()) {
    if(streamActive && (stream.ioError.load() || stream.malformed.load()>=16)){
      stream.Stop();g_rfLiveness.StopStream();s.DisableStream();streamActive=false;
      ++g_bad;halljoy::keyboard_support::ReportCommunicationAnomaly(static_cast<unsigned>(NativeAnalogProtocol::RongYuanStream));
      char reason[144]{};_snprintf_s(reason,_TRUNCATE,"evidence.rongyuan.rf stream_fallback io_error=%u malformed=%u",stream.ioError.load(),stream.malformed.load());
      SupportLog_Evidence(reason,true);
    }
    halljoy::rongyuan::Values values{};
    if(trace){
      std::lock_guard<std::mutex> lock(stream.publication);
      g_rfTrace.pages[page].Begin(GetTickCount64());
    }
    SetLastError(ERROR_SUCCESS);
    const bool pageOk=s.Radio().Page(page,s.units,values,[&]{
      std::lock_guard<std::mutex> lock(stream.publication);
      ticket=stream.order.Before(page);
      retainTable=g_rfLiveness.Streaming();
      if(trace)g_rfTrace.pages[page].Sent(GetTickCount64());
    });
    const auto pageError=GetLastError();
    if(trace){
      const auto& radio=s.Radio();const auto& f7=radio.lastStatus;
      const unsigned status=(f7.online?1u:0u)|(f7.send?2u:0u)|(f7.read?4u:0u)|(f7.boot?8u:0u);
      std::lock_guard<std::mutex> lock(stream.publication);
      const auto& sync=radio.sync;
      g_rfTrace.control={sync.attempts,sync.acks,sync.failures,sync.markerReads,sync.statusWaits,sync.fetchWaits,sync.version,
          static_cast<unsigned>(radio.stage),sync.lastKind,sync.reason,sync.abandonedCommand,radio.ResponseSyncActive(),radio.FetchOutstanding(),
          radio.resumedPages,radio.dispatchWaits,radio.DispatchUs(),radio.PendingPage(),s.Radio().PendingAgeUs()};
      g_rfTrace.pages[page].Finish(pageOk,static_cast<unsigned>(radio.stage),pageError,
          radio.snapshotProblem,radio.drains,status,radio.HasPendingReply(),GetTickCount64());
    }
    if(!pageOk) {
      ReceiverEvidence(s,4,pageError);
      if(s.StreamFirstReceiver()){
        const auto stage=static_cast<unsigned>(s.Radio().stage);++trialWaits;
        if(stage!=lastTrialStage || !(trialWaits&(trialWaits-1))){
          lastTrialStage=stage;char line[256]{};
          _snprintf_s(line,_TRUNCATE,"evidence.%s.rf wait revision=2 page=%u stage=%u pending_page=%u pending_age_us=%llu stream_requested=%u stream_packets=%u stream_io=%u",
              s.ReceiverEvidenceName(),page,stage,s.Radio().PendingPage(),static_cast<unsigned long long>(s.Radio().PendingAgeUs()),streamActive?1:0,stream.packets.load(),stream.ioError.load());
          SupportLog_Evidence(line,true);
        }
      }
      const bool trialFallback=s.StreamFirstReceiver() && s.Radio().TrialNeedsStreamFallback();
      if(!streamAttempted && (trialFallback || ((trace || s.StreamFirstReceiver()) &&
          !s.Radio().ResponseSyncActive() && s.Radio().ResponseSyncUnconfirmed()))){
        streamAttempted=true;
        streamActive=streamEligible && stream.Start();
        const DWORD error=streamActive?ERROR_SUCCESS:GetLastError();
        if(!streamActive){stream.Stop();g_rfLiveness.StopStream();s.DisableStream();}
        char fallback[240]{};
        if(s.StreamFirstReceiver()){
          _snprintf_s(fallback,_TRUNCATE,"evidence.%s.rf stream_fallback accepted_pages=%u stream_eligible=%u stream_requested=%u error=%lu",
              s.ReceiverEvidenceName(),pages,streamEligible?1:0,streamActive?1:0,error);
        }else{
          _snprintf_s(fallback,_TRUNCATE,"evidence.rongyuan.rf sync_unavailable revision=7 table_published=0 stream_eligible=%u stream_requested=%u error=%lu action=continue",
              streamEligible?1:0,streamActive?1:0,error);
        }
        SupportLog_Evidence(fallback,true);
      }
      if((trace || s.StreamFirstReceiver()) && s.Radio().ResponseSyncUnconfirmed()){
        // A missing optional marker is not a keyboard rejection. Keep the real
        // interrupt source alive, maintain RF liveness, and do not hammer F0 or
        // mislabel an unowned cached response as depth. A new session can probe.
        if(!s.Radio().MaintainLink()){
          ReceiverEvidence(s,9,GetLastError());
          if(!halljoy::ry_receiver::Client<ReceiverIO>::Transient(s.Radio().stage)){++g_bad;break;}
        }
        ++transients;continue;
      }
      if(trialFallback && streamActive)continue;
      if(halljoy::ry_receiver::Client<ReceiverIO>::Transient(s.Radio().stage)) {
        // Ready=0 is normal flow control, not a failed analog packet. Malformed
        // status is still an error; either case retains the bounded live session.
        if(!halljoy::ry_receiver::Client<ReceiverIO>::Busy(s.Radio().stage))++g_bad;
        ++transients;continue;
      }
      ++g_bad;break;
    }
    if(g_stop.load() || topology!=g_topology.load())break;
    const auto now=GetTickCount64();
    if(pages<4){
      for(unsigned earlier=0;earlier<page;++earlier){
        if(std::equal(values.begin(),values.end(),previous.begin()+32*earlier)){
          ++initialRepeatedPages;
          break;
        }
      }
      std::copy(values.begin(),values.end(),previous.begin()+32*page);
      for(unsigned i=0;i<32;++i){
        if(g_slotFactory[page*32+i])initialMappedMin=std::min<unsigned>(initialMappedMin,values[i]);
        else if(values[i])++initialNonkeyPositive;
      }
    }
    {std::lock_guard<std::mutex> lock(stream.publication);
      const auto acceptedSlots=stream.order.Mask(page,ticket);
      for(unsigned i=0;i<32;++i) {
        const unsigned slot=page*32+i,value=values[i];
        if(!mg::Decode(s.model->matrix.data()+4*slot))continue;
        const bool accepted=(acceptedSlots&(1u<<i))!=0;
        if(trace)g_rfTrace.slots[slot].Table(value,accepted,g_rfTrace.pages[page].attempts,now);
        if(!accepted){++superseded;continue;}
        const unsigned published=stream.order.Current(slot);
        if(stream.packets.load() && published!=value){++tableAdjustments;if(published && !value)++zeroFixes;}
        peak=std::max(peak,value);
        if(value && !positive[slot]){positive[slot]=true;++everPositive;}
        if(pages>=4 && value!=previous[slot] && !moved[slot]){moved[slot]=true;++varying;}
        if(published && !value)++releases;
        if(s.StreamFirstReceiver() && tableHeld[slot]!=(value!=0)){
          tableHeld[slot]=value!=0;
          if(value)++tableActive;else --tableActive;
        }
        std::uint16_t hid=0;unsigned milli=0;
        if(Publish({slot,value},*s.model,now,hid,milli,false,retainTable) && trace)
          g_rfTrace.slots[slot].Applied(rftrace::Source::Table,value,now);
        stream.order.Table(slot,value);
        previous[slot]=static_cast<std::uint16_t>(value);
      }
      ++pages;
      if(pages>=4){g_last.store(now);g_connected.store(true);}
    }
    if(s.StreamFirstReceiver()){
      if(pages>=4)tablePeak=std::max(tablePeak,tableActive);
      const unsigned milestones=(pages>=4?1u:0u)|(everPositive?2u:0u)|(varying?4u:0u)|(releases?8u:0u)|(tablePeak>=2?16u:0u);
      if(milestones!=tableMilestones){
        tableMilestones=milestones;
        char line[192]{};
        _snprintf_s(line,_TRUNCATE,"evidence.%s.rf table_travel pages=%u positive_slots=%u varying_slots=%u releases=%u peak_cached_active=%u",
            s.ReceiverEvidenceName(),pages,everPositive,varying,releases,tablePeak);
        SupportLog_Evidence(line,true);
      }
    }
    if(zeroFixes!=reportedZeros && (zeroReports<8 || now>=nextZeroReport)){
      ++zeroReports;reportedZeros=zeroFixes;nextZeroReport=now+30000;
      SupportLog_Event("rongyuan.rf_zero_corrections",zeroFixes,SupportLog_Data(tableAdjustments));
    }
    page=(page+1)%4;
    if(!page){
      ++sweeps;const auto us=static_cast<std::uint64_t>(NowUs());
      const unsigned duration=static_cast<unsigned>(std::min<std::uint64_t>(0xffffffffu,us-sweepStart));
      sweepStart=us;sumSweepUs+=duration;
      g_avgUs.store(g_avgUs.load()?(g_avgUs.load()*7+duration)/8:duration);
      g_maxUs.store(std::max(g_maxUs.load(),duration));
    }
    if(!streamAttempted && pages>=4){
      streamAttempted=true;SetLastError(ERROR_SUCCESS);
      streamActive=streamEligible && stream.Start();
      const DWORD streamError=streamActive?ERROR_SUCCESS:GetLastError();
      if(trace){
        char traceLine[144]{};
        _snprintf_s(traceLine,_TRUNCATE,"trace.keydous_rf.subscribe session=%u eligible=%u requested=%u error=%lu",
                    g_rfTraceSession,streamEligible?1:0,streamActive?1:0,streamError);
        SupportLog_Trace(traceLine);
      }
      // Sending 1B does not prove the remote stream. The reader confirms it.
      if(!streamActive){stream.Stop();g_rfLiveness.StopStream();s.DisableStream();}
      char initial[220]{};
      _snprintf_s(initial,_TRUNCATE,
          "evidence.rongyuan.rf initial_table mapped_positive=%u mapped_min=%u mapped_max=%u nonkey_positive=%u repeated_pages=%u",
          everPositive,initialMappedMin,peak,initialNonkeyPositive,initialRepeatedPages);
      SupportLog_Evidence(initial,true);
      char mode[288]{};
      _snprintf_s(mode,_TRUNCATE,"evidence.rongyuan.rf mode revision=8 remote_dispatch_us=%u bootstrap_pages=4 stream_eligible=%u stream_requested=%u stream_start_error=%lu table_mode=per_page liveness=f7 stream_hold=confirmed_delta table_order=original_send_time",
                  s.Radio().DispatchUs(),streamEligible?1:0,streamActive?1:0,streamError);
      SupportLog_Evidence(mode,true);
    }
    if(!page && sweeps && (sweeps==1 || sweeps==8 || now>=nextSummary)) {
      char line[360]{};
      _snprintf_s(line,_TRUNCATE,
          "evidence.rongyuan.rf travel revision=2 board=%u sweeps=%u pages=%u avg_sweep_us=%llu max_sweep_us=%u stream_packets=%u stream_bad=%u stream_io=%u max_stream_gap_us=%u transients=%u positive_slots=%u varying_slots=%u releases=%u peak_raw=%u",
          s.board,sweeps,pages,static_cast<unsigned long long>(sumSweepUs/sweeps),g_maxUs.load(),stream.packets.load(),
          stream.malformed.load(),stream.ioError.load(),stream.maxGapUs.load(),transients,everPositive,varying,releases,peak);
      SupportLog_Evidence(line,true);
      SupportLog_Event("rongyuan.rf_sweep_us",static_cast<unsigned>(sumSweepUs/sweeps),SupportLog_Data(g_maxUs.load()));
      SupportLog_Event("rongyuan.rf_stream",stream.packets.load(),SupportLog_Data(stream.ioError.load()));
      SupportLog_Event("rongyuan.rf_pages",pages,SupportLog_Data(transients));
      char reconcile[192]{};
      _snprintf_s(reconcile,_TRUNCATE,"evidence.rongyuan.rf reconcile revision=4 adjustments=%u zeros=%u superseded=%u drains=%u",
                  tableAdjustments,zeroFixes,superseded,s.Radio().drains);
      SupportLog_Evidence(reconcile,true);
      SupportLog_Event("rongyuan.rf_reconcile",tableAdjustments,SupportLog_Data(superseded));
      SupportLog_Event("rongyuan.rf_drains",s.Radio().drains,SupportLog_Data(zeroFixes));
      nextSummary=now+30000;
    }
  }
  stream.Stop(); // join/cancel the input request before maps/session can disappear
  g_rfLiveness.StopStream();
  s.DisableStream(true);
  char end[224]{};
  _snprintf_s(end,_TRUNCATE,"evidence.rongyuan.rf end revision=2 board=%u sweeps=%u pages=%u stream_packets=%u transients=%u releases=%u stop=%u topology_changed=%u",
      s.board,sweeps,pages,stream.packets.load(),transients,releases,g_stop.load()?1:0,topology!=g_topology.load()?1:0);
  SupportLog_Evidence(end,true);
  if(trace){
    char traceLine[176]{};
    _snprintf_s(traceLine,_TRUNCATE,"trace.keydous_rf.end session=%u pages=%u stream_packets=%u zero_corrections=%u",
                g_rfTraceSession,pages,stream.packets.load(),zeroFixes);
    SupportLog_Trace(traceLine);
  }
  traceLifetime.Stop();
  Clear();return false;
}

bool BeginWired(Session& s,const Candidate& c,bool& identityRejected,bool& awaitingTravel) {
  const char *phase = "open";
  unsigned phaseCode=1;
  SetLastError(ERROR_SUCCESS);
  const bool ready = s.Open() && (phase = "identity proof", phaseCode=2, Proof(s)) &&
                     (phase = "assignments", phaseCode=3, Map(s)) &&
                     (phase = "input open", phaseCode=4, s.OpenInput());
  if (!ready) {
    const DWORD openError=s.WiredOpenError();
    const DWORD error=openError?openError:GetLastError();
    ++g_bad;
    if(NativeAnalog_IsAccessBusyError(openError) && !g_stop.load()) {
      g_vid.store(c.attributes.VendorID);
      g_pid.store(c.attributes.ProductID);
      g_accessBusy.store(true);
      SupportLog_Event("rongyuan.wired_interface_busy",phaseCode,SupportLog_Win32(openError));
    }
    SupportLog_Event("rongyuan.admission_failed",phaseCode,SupportLog_Win32(error));
    if (phaseCode >= 2) SupportLog_Event("rongyuan.admission_command",s.LastCommand(),SupportLog_Win32(error));
    identityRejected = s.IdentityRejected();
    DebugLog_Write(L"[rongyuan.stream] admission failed phase=%hs error=%lu",
                   phase, error);
    Clear();
    return false;
  }
  g_accessBusy.store(false);
  if (!NativeAnalogRouting_Claim(c.attributes.VendorID, c.attributes.ProductID, c.path.c_str(),
                                 NativeAnalogProtocol::RongYuanStream) &&
      !NativeAnalogRouting_IsClaimedBy(
          c.path.c_str(), NativeAnalogProtocol::RongYuanStream)) {
    SupportLog_Event("rongyuan.control_claim_failed",s.board,SupportLog_Data(s.ProductId()));Clear();
    return false;
  }
  if(!NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,c.inputPath.c_str(),NativeAnalogProtocol::RongYuanStream) &&
     !NativeAnalogRouting_IsClaimedBy(c.inputPath.c_str(),NativeAnalogProtocol::RongYuanStream)) {SupportLog_Event("rongyuan.input_claim_failed",s.board,SupportLog_Data(s.ProductId()));Clear();return false;}
  if(g_stop.load()){SupportLog_Event("rongyuan.subscribe_cancelled",s.board,SupportLog_Data(s.ProductId()));Clear();return false;}
  if(!s.Enable()) {++g_bad;SupportLog_Event("rongyuan.start_failed",s.board,SupportLog_Win32(GetLastError()));DebugLog_Write(L"[rongyuan.stream] start command failed error=%lu",GetLastError());Clear();return false;}
  g_present.store(true);
  // Wait for a physical slot, including a valid zero-depth report.
  g_wiredReportBytes.store(s.InputBytes());
  awaitingTravel=s.Jedel() || s.board==3719 || (s.board==2634 && s.ProductId()==0x5029) ||
      s.AllowsFactoryFallback() || s.UrxCore75He() || s.Fun60Max() || s.Hator1809Wired();
  if(s.Jedel())SupportLog_Event("jedel.stream_started",s.InputBytes(),SupportLog_Data(s.JedelAlternate()));
  if(awaitingTravel) {
    g_womierWaiting.store(s.board==3719);
    g_urxWaiting.store(s.UrxCore75He());
    SupportLog_Event("rongyuan.stream_enabled",s.board,SupportLog_Data(s.ProductId()));
  } else {
    g_connected.store(true);
    SupportLog_Event("rongyuan.connected",s.board,SupportLog_Data(s.units));
  }
  return true;
}
bool ConsumeWired(Session& s,const unsigned char* report,unsigned done,bool& awaitingTravel,
                 std::uint16_t& hid,unsigned& milli,LONGLONG sampleUs) {
  mg::Sample sample{};
  const bool published=done<=s.InputBytes() && mg::Parse(report,done,sample,s.JedelAlternate()) &&
      Publish(sample,*s.model,GetTickCount64(),hid,milli);
  if(s.board==3719 && published && mg::Decode(s.model->matrix.data()+4*sample.slot)){
    s.ObserveTravel(sample.slot,sample.raw);
    s.WomierInterrupt(sample.slot,sample.raw,sampleUs);
  }
  if(published && (s.AllowsFactoryFallback() || s.UrxCore75He() || s.Fun60Max() || s.Hator1809Wired()) &&
      g_slotFactory[sample.slot])
    s.ObserveTravel(sample.slot,sample.raw);
  if(awaitingTravel && published && g_last.load()){
    awaitingTravel=false;
    g_womierWaiting.store(false);
    g_urxWaiting.store(false);
    g_connected.store(true);
    SupportLog_Event("rongyuan.connected",s.board,SupportLog_Data(s.units));
  }
  return published;
}
bool Run(const Candidate &c, bool &identityRejected, bool &accessBusy) {
  if(c.receiver)return RunReceiver(c,identityRejected);
  Clear();
  Session s(c);
  bool awaitingTravel=false;
  if(!BeginWired(s,c,identityRejected,awaitingTravel)){
    accessBusy|=NativeAnalog_IsAccessBusyError(s.WiredOpenError());
    return false;
  }
  bool logFirstInput=awaitingTravel;
  const auto inputBytes=s.InputBytes();
  DebugLog_Write(L"[rongyuan.stream] %ls board=%u keys=%u "
                 L"units_per_mm=%u experimental=1",
                 awaitingTravel ? L"awaiting travel" : L"connected",
                 s.model->board, g_mapped.load(), s.units);
  {
    static unsigned readerLines=0;
    if(readerLines++<kReaderLines) {
      char line[128]{};
      _snprintf_s(line,_TRUNCATE,"evidence.rongyuan reader board=%u pid=%04x priority=%d mmcss=%d",
                  s.board,s.ProductId(),GetThreadPriority(GetCurrentThread()),g_mmcss.load()?1:0);
      SupportLog_Evidence(line,true);
    }
  }
  // Press timing starts clean: no record or Windows key event of an earlier session.
  g_timing.Reset();
  g_osTail.store(g_osHead.load(std::memory_order_acquire),std::memory_order_release);
  g_reconcile.Reset();
  {std::lock_guard<std::mutex> lock(g_correctionLock);g_corrections.clear();}
  ReconcilerContext reconcilerContext{&s,s.units,s.board,CreateEventW(nullptr,TRUE,FALSE,nullptr)};
  HANDLE reconciler=reconcilerContext.stop && ReconcileEvent() && CorrectionEvent()
      ? reinterpret_cast<HANDLE>(_beginthreadex(nullptr,0,s.board==3719?WomierTableReader:s.Fun87He()?Fun87DepthProbe:Reconciler,&reconcilerContext,0,nullptr)) : nullptr;
  const auto applyPending=[&]{
    if(s.board==3719)ApplyWomierPages(reconcilerContext,awaitingTravel);
    else ApplyCorrections(*s.model);
  };
  if(s.board==3719 && !reconciler)SupportLog_Event("womier.depth_worker_unavailable",s.board);
  std::array<unsigned char,mg::MaxWiredReportBytes> report{};
  HidIoOperation read(s.Input());
  DWORD endError=ERROR_SUCCESS;
  unsigned endReason=0; // 0 stop, 1 read start, 2 wait, 3 read finish, 4 invalid packet
  unsigned backlog=0;   // reports in a row that were already queued when the read started
  while (!g_stop.load()) {
    DWORD error=0,done=0;
    const auto start=read.StartRead(report.data(),inputBytes,&error);
    if(start==HidIoOperation::StartResult::Failed) {endReason=1;endError=error;++g_bad;break;}
    bool failed=false;
    if(start==HidIoOperation::StartResult::Pending) {
      backlog=0;
      HANDLE events[4]={read.Event(),g_wake};
      DWORD count=2,osAt=MAXDWORD,correctionAt=MAXDWORD;
      if(OsKeyEvent()) {osAt=count;events[count++]=OsKeyEvent();}
      if(reconciler) {correctionAt=count;events[count++]=CorrectionEvent();}
      while(!g_stop.load()) {
        const auto wait=WaitForMultipleObjects(count,events,FALSE,1000);
        if(wait==WAIT_OBJECT_0)break;
        if(osAt!=MAXDWORD && wait==WAIT_OBJECT_0+osAt) {DrainOsKeys(&s);continue;}
        if(correctionAt!=MAXDWORD && wait==WAIT_OBJECT_0+correctionAt) {applyPending();continue;}
        if(wait==WAIT_FAILED) {endReason=2;endError=GetLastError();failed=true;break;}
        if(wait==WAIT_TIMEOUT && s.board==3719)s.LogWomierPending(NowUs());
      }
    } else ++backlog;
    if(g_stop.load() || failed) {read.CancelAndDrain(&done,&error);break;}
    if(!read.Finish(&done,&error,false)) {endReason=3;endError=error;++g_bad;break;}
    const LONGLONG sampleUs=NowUs();
    if(logFirstInput && done) {
      logFirstInput=false;
      SupportLog_Event("rongyuan.first_input",done,SupportLog_Data(report[0]==5));
    }
    // RID5 also carries vendor notifications unrelated to key travel.
    if(s.JedelAlternate() && done>=5 && done<=inputBytes && report[0]!=5)continue;
    if((done==32 || (s.JedelAlternate() && done>=5 && done<=inputBytes)) &&
       report[0]==5 && report[1]!=0x1b)continue;
    std::uint16_t hid=0;unsigned milli=0;
    // Observe queued Windows edges before changing the physical depth.
    DrainOsKeys(&s);
    const bool published=ConsumeWired(s,report.data(),done,awaitingTravel,hid,milli,sampleUs);
    if(published)RecordWiredSample(hid,milli,sampleUs,backlog);
    if(s.board==3719 && reconciler && backlog && backlog%16==0 &&
       WaitForSingleObject(CorrectionEvent(),0)==WAIT_OBJECT_0)applyPending();
    if(!published) {
      endReason=4;endError=ERROR_INVALID_DATA;
      if(s.Jedel())SupportLog_Event("jedel.invalid_input",done,SupportLog_Data(report[0]==5));
      if(s.M1V5TmrUk())SupportLog_Event("m1_v5_tmr_uk.invalid_input",done,SupportLog_Data((report[0]==5?1u:0u)|(report[1]==0x1b?2u:0u)));
      ++g_bad;DebugLog_Write(L"[rongyuan.stream] invalid input bytes=%lu; session stopped",done);break;
    }
  }
  if(reconciler) {
    SetEvent(reconcilerContext.stop);
    WaitForSingleObject(reconciler,INFINITE);
    CloseHandle(reconciler);
  }
  if(reconcilerContext.stop)CloseHandle(reconcilerContext.stop);
  if(!g_stop.load() && endReason==4)halljoy::keyboard_support::ReportCommunicationAnomaly(
      static_cast<unsigned>(NativeAnalogProtocol::RongYuanStream));
  if(!g_stop.load())halljoy::keyboard_support::ReportCommunicationAccessFailure(
      static_cast<unsigned>(NativeAnalogProtocol::RongYuanStream),endError);
  SupportLog_Event("rongyuan.session_end",endReason,SupportLog_Win32(endError));
  DebugLog_Write(
      L"[rongyuan.stream] session ended stop=%d error=%lu failures=%llu",
      g_stop.load() ? 1 : 0, endError,
      static_cast<unsigned long long>(g_bad.load()));
  Clear();
  return false;
}
unsigned __stdcall Worker(void *) {
  // A board this table does not admit is stable for the same device: retry it a few
  // times (a reply can be late after plug-in), then wait for a device change instead
  // of querying the unknown keyboard every second (rongyuan_identity_budget.h).
  halljoy::ry_stream::IdentityBudget rejected;
  unsigned topology = g_topology.load();
  // The reader must not wait behind a busy foreground game (tester report 2026-10-16: wired
  // M1 V5 TMR sometimes lags): the scheduling of the realtime loop that consumes its values,
  // MMCSS "Games" plus highest priority. The thread sleeps in the HID read almost always.
  DWORD mmcssTask = 0;
  const HANDLE mmcss = AvSetMmThreadCharacteristicsW(L"Games", &mmcssTask);
  g_mmcss.store(mmcss != nullptr);
  SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
  try {
    while (!g_stop.load()) {
      if (g_topology.load() != topology) {
        topology = g_topology.load();
        rejected.Reset();
        g_accessBusy.store(false);
      }
      unsigned visible = 0;
      const auto candidates = Enumerate(false, &visible);
      g_present.store(!candidates.empty());
      bool retry = false, accessBusy = false;
      for (const auto &c : candidates) {
        if (g_stop.load())
          break;
        if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
            !NativeAnalogRouting_IsClaimedBy(
                c.path.c_str(), NativeAnalogProtocol::RongYuanStream)) {
          if(Shared9016Usb(c.attributes.VendorID,c.attributes.ProductID))
            SupportLog_Event("rongyuan.9016_control_owned",0,SupportLog_Data(c.attributes.ProductID));
          retry = true; // owned by another protocol now; routing can change later
          continue;
        }
        if (rejected.Exhausted(c.path))
          continue;
        bool identityRejected = false;
        Run(c, identityRejected, accessBusy);
        const unsigned attempts = rejected.Failed(c.path, identityRejected);
        if (!attempts) {retry = true; continue;}
        if (attempts < halljoy::ry_stream::IdentityBudget::kAttempts) retry = true;
        else SupportLog_Event("rongyuan.identity_waiting", attempts, SupportLog_Data(c.attributes.ProductID));
        if (g_stop.load())
          break;
      }
      g_accessBusy.store(accessBusy);
      if (g_wake && !g_stop.load())
        // Nothing usable: sleep until a device change. A visible keyboard whose
        // control/input pair is not usable yet (held by another program, still
        // enumerating) is retried, since releasing a handle raises no device change.
        WaitForSingleObject(g_wake, retry ? 1000 : (candidates.empty() && visible) ? 2000 : INFINITE);
    }
  } catch (...) {
    ++g_bad;
    DebugLog_Write(L"[rongyuan.stream] worker exception; input cleared");
  }
  Clear();
  g_accessBusy.store(false);
  if (mmcss)
    AvRevertMmThreadCharacteristics(mmcss);
  g_running.store(false);
  return 0;
}
bool Prepare() {
  std::lock_guard<std::mutex> lock(g_service);
  if (g_thread)
    return g_present.load();
  g_stop.store(false);
  bool any = false;
  for (const auto &c : Enumerate(true)) {
    if(c.receiver)continue; // Worker owns the complete bounded radio proof, once.
    if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
        !NativeAnalogRouting_IsClaimedBy(
            c.path.c_str(), NativeAnalogProtocol::RongYuanStream))
      continue;
    Session s(c);
    if (!s.Open() || !Proof(s))
      continue;
    any =
        NativeAnalogRouting_Claim(c.attributes.VendorID, c.attributes.ProductID, c.path.c_str(),
                                  NativeAnalogProtocol::RongYuanStream) ||
        any;
    NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,c.inputPath.c_str(),NativeAnalogProtocol::RongYuanStream);
  }
  g_present.store(any);
  return any;
}
bool Start() {
  std::lock_guard<std::mutex> lock(g_service);
  if (g_thread)
    return g_running.load();
  g_stop.store(false);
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
  return NativeAnalogBackendStopJoined(generation);
}
void Notify() {
  g_topology.fetch_add(1);
  std::lock_guard<std::mutex> lock(g_service);
  if (g_wake)
    SetEvent(g_wake);
}
bool Present() { return g_present.load(); }
bool Connected() {
  if(!g_connected.load())return false;
  const auto last=g_last.load(),now=GetTickCount64();
  return !g_receiver.load() || g_rfLiveness.Connected(now,last);
}
bool Owns(std::uint16_t hid) {
  return Connected() && (Remapped() ? g_assigned : g_factory).Owns(hid);
}
halljoy::physical_analog::Publication::Value ReadPublished(
    const halljoy::physical_analog::Publication& publication,
    std::uint16_t hid, std::uint64_t now) {
  if(g_receiver.load())
    return publication.Read(hid,now,halljoy::ry_receiver::Liveness::kFreshMs,
                            g_rfLiveness.Streaming());
  return publication.Read(hid,now,kFreshMs);
}
float GetDepth(std::uint16_t hid) {
  if(!Owns(hid)) return 0.0f;
  const auto& publication = Remapped() ? g_assigned : g_factory;
  const auto now = GetTickCount64();
  if(g_receiver.load())
    return publication.ReadDepth(hid, now, halljoy::ry_receiver::Liveness::kFreshMs, g_rfLiveness.Streaming()).value;
  return publication.ReadDepth(hid, now, kFreshMs).value;
}
std::uint16_t Get(std::uint16_t hid) {
  if(!Owns(hid))return 0;
  return ReadPublished(Remapped() ? g_assigned : g_factory,hid,GetTickCount64()).milli;
}
void Telemetry(NativeAnalogBackendTelemetry *out) {
  if (!out)
    return;
  *out = {};
  out->present = Present();
  out->connected = Connected();
  out->accessBusy = out->present && !out->connected && g_accessBusy.load();
  out->verifiedLayoutToken = Connected() ? g_token.load() : 0;
  out->vendorId = static_cast<std::uint16_t>(g_vid.load());
  out->productId = static_cast<std::uint16_t>(g_pid.load());
  out->usagePage = 0xffff;
  out->usage = 2;
  out->mappedKeys = Connected() ? g_mapped.load() : 0;
  if(out->connected)for(unsigned hid=1;hid<halljoy::physical_analog::kHidCount;++hid)if(ReadPublished(g_factory,static_cast<std::uint16_t>(hid),GetTickCount64()).milli)++out->activeKeys;
  const auto board=g_board.load();
  const auto *model = g_receiver.load()?halljoy::ry_receiver::Model(board,out->vendorId,out->productId):
      mg::Find(board,out->vendorId,out->productId);
  if(out->connected && model)out->verifiedBoardId=board;
  if(g_receiver.load() && model && halljoy::ry_receiver::StreamFirstTrial(out->vendorId,out->productId,board))
    wcsncpy_s(out->deviceName,model->name,_TRUNCATE);
  out->nominalRawLevels =
      model ? model->rangeUm * g_units.load() / 1000 + 1 : 0;
  out->inputReportBytes = g_receiver.load()?(g_rfLiveness.Streaming()?32:65):g_wiredReportBytes.load();
  out->outputReportBytes = 0;
  out->successfulUpdates = g_ok.load();
  out->failedUpdates = g_bad.load();
  out->averageIntervalUs = g_avgUs.load();
  out->maximumIntervalUs = g_maxUs.load();
  // Table sweeps are not the delta stream polling frequency.
  out->updateHz10 = g_receiver.load() && g_rfLiveness.Streaming()?0:g_avgUs.load() ? 10000000 / g_avgUs.load() : 0;
  const auto last = g_last.load(), now = GetTickCount64();
  out->lastUpdateAgeMs =
      last && now >= last ? static_cast<std::uint32_t>(std::min<std::uint64_t>(
                                0xffffffffull, now - last))
                          : 0;
  const auto protocol=static_cast<unsigned>(NativeAnalogProtocol::RongYuanStream);
  const auto notices=halljoy::keyboard_support::NativeNotice(protocol,out->verifiedLayoutToken,true,out->productId) &
      halljoy::keyboard_support::NativeBoardNoticeMask(protocol,out->vendorId,out->productId,out->verifiedBoardId);
  _snwprintf_s(out->status, _countof(out->status), _TRUNCATE,
               g_receiver.load()?(g_rfLiveness.Streaming()?UiText(L"%s: experimental 2.4 GHz analog stream"):UiText(L"%s: experimental 2.4 GHz analog snapshots")):
               model && notices==0
                 ? UiText(L"%s: USB analog stream") : UiText(L"%s: USB analog stream; hardware/range validation pending"),
               model ? model->name : L"RongYuan");
}
} // namespace
bool RongYuanStream_WomierWaitingForDepth() noexcept {return g_womierWaiting.load();}
bool RongYuanStream_UrxWaitingForDepth() noexcept {return g_urxWaiting.load();}
// Windows key events of the connected keyboard (UI thread, WM_INPUT) for the press timing.
// Key-downs only of keys bound to the gamepad; key-ups always, so an open press can end.
void RongYuanStream_ObserveRawKey(void *device, std::uint16_t hid, bool down) noexcept {
  if (!hid || g_receiver.load() || !g_connected.load() || (down && !InputTrace_IsBound(hid)))
    return;
  static void *lastDevice = nullptr;
  static unsigned lastIdentity = 0;
  static bool lastMatch = false;
  const unsigned identity = (g_vid.load() << 16) | g_pid.load();
  if (device != lastDevice || identity != lastIdentity) {
    lastDevice = device;
    lastIdentity = identity;
    lastMatch = false;
    wchar_t name[512]{};
    UINT size = static_cast<UINT>(std::size(name));
    if (device && GetRawInputDeviceInfoW(static_cast<HANDLE>(device), RIDI_DEVICENAME, name, &size) != static_cast<UINT>(-1)) {
      for (auto &ch : name) ch = static_cast<wchar_t>(towlower(ch));
      wchar_t want[32]{};
      swprintf_s(want, L"vid_%04x&pid_%04x", identity >> 16, identity & 0xffffu);
      lastMatch = wcsstr(name, want) != nullptr;
    }
  }
  if (!lastMatch)
    return;
  // How long WM_INPUT waited in the UI queue (16 ms tick resolution).
  const LONG queued = static_cast<LONG>(GetTickCount() - static_cast<DWORD>(GetMessageTime()));
  const unsigned head = g_osHead.load();
  if (head - g_osTail.load() >= g_osKeys.size())
    return; // reader behind: drop
  g_osKeys[head % g_osKeys.size()] = OsKey{hid, down, NowUs(), queued > 0 && queued < 60000 ? static_cast<unsigned>(queued) : 0u};
  g_osHead.store(head + 1, std::memory_order_release);
  if (const HANDLE event = OsKeyEvent())
    SetEvent(event);
}
const NativeAnalogBackendDescriptor &
RongYuanStream_GetNativeBackendDescriptor() {
  static const NativeAnalogBackendDescriptor d{
      kNativeAnalogBackendAbiVersion,
      sizeof(NativeAnalogBackendDescriptor),
      "rongyuan-stream",
      L"RongYuan USB / 2.4 GHz receiver (experimental)",
      NativeAnalogProtocol::RongYuanStream,
      NativeAnalogStartPhase::BeforeUap,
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

#include "womier_m68_wired_self_test.h"
#include "akko_5075_v5_self_test.h"
#include "urx_core75he_self_test.h"
#include "fun60_max_self_test.h"
#include "hator65_wired_self_test.h"
#include "jedel_kl166_self_test.h"
