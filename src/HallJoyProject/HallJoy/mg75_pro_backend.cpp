#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
// clang-format off: Windows HID headers require this dependency order.
#include "ui_language.h"
#include <windows.h>
#include "analog_depth_rust.h"
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
// clang-format on
#include "mg75_pro_backend.h"
#include "backend.h"
#include "keyboard_layout.h"
#include "ipi_cloud98.h"
#include <chrono>
#include "debug_log.h"
#include "support_log.h"
#include "generated/layout_pipeline/identities.h"
#include "hid_io_operation.h"
#include "mg75_pro_protocol.h"
#include "jingtai_v1_profiles.h"
#include "wlmouse_ying75_protocol.h"
#include "native_analog_routing.h"
#include "native_layout_state.h"
#include "physical_analog_state.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <cwctype>
#include <mutex>
#include <process.h>
#include <string>
#include <vector>
#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")
namespace {
namespace mg = halljoy::mg75pro;
namespace jt = halljoy::jingtai_v1;
namespace ying = halljoy::wlmouse_ying75;
constexpr jt::Model kCloud98{"CLOUD98-1C4F-EE88",L"IPI Cloud98",{},0,3500};
constexpr jt::Model kLegacyModel{"MG75PRO-1CA5-0807",L"IROK MG75 Pro",mg::kFactoryActions,81,3500};
std::atomic<unsigned> g_vid{0}, g_pid{0}, g_mapped{0}, g_range{0};
constexpr DWORD kStopTimeoutMs = 3000;
constexpr ULONGLONG kFreshMs = 150;
std::atomic<bool> g_running{false}, g_stop{false}, g_present{false},
    g_connected{false};
// The last exclusive open failed because another program holds the interface.
std::atomic<bool> g_busy{false};
std::atomic<std::uint64_t> g_token{0}, g_ok{0}, g_bad{0}, g_last{0};
std::atomic<std::uint32_t> g_avgUs{0}, g_maxUs{0};
std::mutex g_service, g_activeLock;
HANDLE g_thread = nullptr, g_wake = nullptr, g_active = INVALID_HANDLE_VALUE;
halljoy::physical_analog::Publication g_factory, g_assigned;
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
  const jt::Model* model = &kLegacyModel;
};

bool TimedIo(HANDLE h, bool write, void *data, DWORD size, DWORD timeout,
             DWORD *done) {
  if (done)
    *done = 0;
  HidIoOperation op(h);
  DWORD error = 0;
  const auto start = write ? op.StartWrite(data, size, &error)
                           : op.StartRead(data, size, &error);
  if (start == HidIoOperation::StartResult::Failed) {
    SetLastError(error);
    return false;
  }
  if (start == HidIoOperation::StartResult::Pending) {
    const DWORD wait = op.Wait(timeout);
    if (wait == WAIT_OBJECT_0) {
      const bool ok = op.Finish(done, &error, false);
      if (!ok)
        SetLastError(error);
      return ok;
    }
    const DWORD saved = wait == WAIT_TIMEOUT ? WAIT_TIMEOUT : GetLastError();
    op.CancelAndDrain(done, &error);
    SetLastError(saved ? saved : ERROR_GEN_FAILURE);
    return false;
  }
  const bool ok = op.Finish(done, &error, false);
  if (!ok)
    SetLastError(error);
  return ok;
}

bool HasId(PHIDP_PREPARSED_DATA pp, const HIDP_CAPS &caps,
           HIDP_REPORT_TYPE type, bool button) {
  USHORT count = button ? (type == HidP_Input ? caps.NumberInputButtonCaps
                                              : caps.NumberOutputButtonCaps)
                        : (type == HidP_Input ? caps.NumberInputValueCaps
                                              : caps.NumberOutputValueCaps);
  if (!count)
    return false;
  if (button) {
    std::vector<HIDP_BUTTON_CAPS> v(count);
    if (HidP_GetButtonCaps(type, v.data(), &count, pp) != HIDP_STATUS_SUCCESS)
      return false;
    return std::any_of(v.begin(), v.begin() + count,
                       [](const auto &x) { return x.ReportID == 0; });
  }
  std::vector<HIDP_VALUE_CAPS> v(count);
  if (HidP_GetValueCaps(type, v.data(), &count, pp) != HIDP_STATUS_SUCCESS)
    return false;
  return std::any_of(v.begin(), v.begin() + count,
                     [](const auto &x) { return x.ReportID == 0; });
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
    if (!HidD_GetAttributes(meta.v, &a) ||
        !((a.VendorID == mg::kVendorId && a.ProductID == mg::kProductId) ||
          (a.VendorID == ying::kVendorId && a.ProductID == ying::kProductId) ||
          jt::Candidate(a.VendorID,a.ProductID)))
      continue;
    PHIDP_PREPARSED_DATA pp = nullptr;
    if (!HidD_GetPreparsedData(meta.v, &pp))
      continue;
    HIDP_CAPS caps{};
    const NTSTATUS status = HidP_GetCaps(pp, &caps);
    const bool unnumbered = status == HIDP_STATUS_SUCCESS &&
                            (HasId(pp, caps, HidP_Input, true) ||
                             HasId(pp, caps, HidP_Input, false)) &&
                            (HasId(pp, caps, HidP_Output, true) ||
                             HasId(pp, caps, HidP_Output, false));
    HidD_FreePreparsedData(pp);
    const bool exact =
        status == HIDP_STATUS_SUCCESS && caps.UsagePage == mg::kUsagePage &&
        caps.Usage == mg::kUsage &&
        caps.InputReportByteLength == mg::kReportBytes &&
        caps.OutputReportByteLength == mg::kReportBytes && unnumbered;
    if (log)
      DebugLog_Write(
          L"[irok.mg75pro.enumerate] path_hash=%016llX version=%04X "
          L"exact=%d",
          static_cast<unsigned long long>(HashPath(detail->DevicePath)),
          a.VersionNumber, exact ? 1 : 0);
    wchar_t product[128]{};
    if (!HidD_GetProductString(meta.v, product, sizeof(product)))
      continue;
    std::wstring name(product);
    while (!name.empty() && iswspace(name.back()))
      name.pop_back();
    std::transform(name.begin(), name.end(), name.begin(), [](wchar_t ch) {
      return static_cast<wchar_t>(towupper(ch));
    });
    const bool cloud = halljoy::cloud98::Exact(a.VendorID,a.ProductID,name);
    if (log && cloud) {
      SupportLog_Event("cloud98.collection", (uint64_t(caps.UsagePage)<<48) |
        (uint64_t(caps.Usage)<<32) | (uint64_t(caps.InputReportByteLength)<<16) |
        caps.OutputReportByteLength);
      if (caps.UsagePage==mg::kUsagePage && !exact) SupportLog_Event("cloud98.invalid_caps",unnumbered);
    }
    const auto* model = cloud ? &kCloud98 : mg::ExactModel(a.VendorID,a.ProductID,name)
        ? &kLegacyModel
        : ying::ExactModel(a.VendorID,a.ProductID,name)
        ? &ying::kModel : jt::Find(a.VendorID,a.ProductID,name);
    if (exact && model)
      out.push_back({detail->DevicePath, a, caps, model});
  }
  SetupDiDestroyDeviceInfoList(set);
  return out;
}

// Last failed exchange of a session, for the support log (structure only).
struct ExchangeFailure {
  std::uint8_t stage = 0;   // 1 write, 2 timeout, 3 read, 4 frame rejected, 5 foreign reply (shared)
  std::uint8_t command = 0, reject = 0, reports = 0;
  std::array<std::uint8_t, 5> head{};
  DWORD error = 0;
};

class Session {
public:
  explicit Session(const Candidate &c)
      : candidate(c), lenient(c.model == &ying::kModel) {}
  ExchangeFailure failure;
  ~Session() {
    std::lock_guard<std::mutex> lock(g_activeLock);
    if (g_active == handle.v)
      g_active = INVALID_HANDLE_VALUE;
  }
  bool Open() {
    // Exclusive ownership of this vendor interface prevents untagged half
    // replies from another application mixing with this session's replies.
    handle = Handle(CreateFileW(
        candidate.path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
    // Ying75: another program (the vendor Web Hub tab, RGB services) may keep
    // the interface open; its official client opens it shared too. Shared
    // sessions check for foreign replies before every request (Exchange).
    if (!handle && lenient && GetLastError() == ERROR_SHARING_VIOLATION) {
      handle = Handle(CreateFileW(
          candidate.path.c_str(), GENERIC_READ | GENERIC_WRITE,
          FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
          FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED, nullptr));
      shared = static_cast<bool>(handle);
      static std::atomic<bool> logged{false};
      if (shared && !logged.exchange(true))
        SupportLog_Event("mg75.shared_open", 1);
    }
    if (!handle)
      return false;
    if (!HidD_SetNumInputBuffers(handle.v, 64) || !HidD_FlushQueue(handle.v))
      return false;
    std::lock_guard<std::mutex> lock(g_activeLock);
    g_active = handle.v;
    return true;
  }
  bool Exchange(const mg::Report &request, mg::Frame &response) {
    if (poisoned || g_stop.load())
      return false;
    if (shared) {
      // A reply we did not ask for means another program is talking to the
      // keyboard. Travel replies carry no half id, so they could be mistaken
      // for ours: end the session instead of risking wrong keys.
      for (unsigned i = 0; i < 8; ++i) {
        mg::Report rx{};
        DWORD n = 0;
        if (!TimedIo(handle.v, false, rx.data(), static_cast<DWORD>(rx.size()), 0, &n) || !n)
          break;
        if (rx[1] == 0x5c && (rx[3] & 0x80)) {
          mg::Frame foreign;
          std::copy_n(rx.begin() + 1, foreign.head.size(), foreign.head.begin());
          foreign.reports = 1;
          return Failed(5, request[3], foreign);
        }
      }
    }
    auto tx = request;
    DWORD sent = 0;
    if (!TimedIo(handle.v, true, tx.data(), static_cast<DWORD>(tx.size()), 50,
                 &sent) ||
        sent != tx.size())
      return Failed(1, request[3], response);
    response = {};
    response.lenient = lenient;
    const auto deadline = GetTickCount64() + 120;
    while (!response.Complete() && !g_stop.load()) {
      const auto now = GetTickCount64();
      if (now >= deadline)
        return Failed(2, request[3], response);
      mg::Report rx{};
      DWORD n = 0;
      if (!TimedIo(handle.v, false, rx.data(), static_cast<DWORD>(rx.size()),
                   static_cast<DWORD>(deadline - now), &n))
        return Failed(3, request[3], response);
      if (!response.Push(rx, n, request[3]))
        return Failed(4, request[3], response);
    }
    if (!response.Complete())
      return poisoned = true, false;
    return true;
  }

private:
  bool Failed(std::uint8_t stage, std::uint8_t command, const mg::Frame &frame) {
    failure.error = GetLastError();
    failure.stage = stage;
    failure.command = command;
    failure.reject = frame.reject;
    failure.reports = static_cast<std::uint8_t>(std::min<std::size_t>(255, frame.reports));
    failure.head = frame.head;
    poisoned = true;
    return false;
  }
  Candidate candidate;
  Handle handle;
  bool lenient = false;
  bool shared = false;
  bool poisoned = false;
};

// Admission failure in the support log: phase (1 open, 2 factory map,
// 3 travel, 4 assignments, 5 factory mismatch), exchange stage, reject cause,
// command and the first reply header bytes. Repeats of the same failure are
// not logged again, so a retry loop cannot flood the log.
void LogAdmissionFailure(std::uint8_t phase, const ExchangeFailure &f) {
  const std::uint64_t value =
      (std::uint64_t{phase} << 56) | (std::uint64_t{f.stage} << 48) |
      (std::uint64_t{f.reject} << 40) | (std::uint64_t{f.command} << 32) |
      (std::uint64_t{f.head[1]} << 24) | (std::uint64_t{f.head[2]} << 16) |
      (std::uint64_t{f.head[4]} << 8) | f.reports;
  static std::atomic<std::uint64_t> last{0};
  if (last.exchange(value) == value)
    return;
  SupportLog_Event("mg75.admission_failed", value, SupportLog_Win32(f.error));
}
void Clear() {
  g_connected.store(false);
  halljoy::native_layout::Clear(g_token.exchange(0));
  g_factory.Clear();
  g_assigned.Clear();
  g_last.store(0);
  g_vid.store(0); g_pid.store(0); g_mapped.store(0); g_range.store(0);
}
bool Proof(Session &s, const jt::Model& model = kLegacyModel,
           std::uint8_t *phase = nullptr) {
  const auto at = [&](std::uint8_t p) { if (phase) *phase = p; };
  // Keep firmware-derived factory proof for MG75 Pro and Ying75 (whose official
  // client reads 0x2B too). Legacy V1 peers use pinned vendor maps; their
  // client does not establish 2B.
  if (&model == &kLegacyModel || &model == &ying::kModel) {
    // Ying75 in macOS mode reports the same matrix with Left Win/Alt swapped.
    auto mac = model.actions;
    std::swap(mac[106], mac[107]);
    for (unsigned row = 0; row < 6; row += 2) {
      mg::Frame f;
      at(2);
      if (!s.Exchange(mg::Factory(row), f))
        return false;
      at(5);
      if (!mg::MatchFactoryActions(f, row, model.actions) &&
          !(&model == &ying::kModel && mg::MatchFactoryActions(f, row, mac)))
        return false;
    }
  }
  for (unsigned half = 1; half <= 2; ++half) {
    mg::Frame f;
    mg::Values v;
    at(3);
    if (!s.Exchange(mg::Travel(half), f) || !mg::ParseTravel(f, v))
      return false;
  }
  return true;
}
bool InstallMap(const std::array<std::uint16_t, mg::kSlots> &assigned,
                const jt::Model& model = kLegacyModel) {
  std::array<halljoy::native_layout::Key, mg::kSlots> keys{};
  std::size_t count = 0;
  for (std::size_t slot = 0; slot < mg::kSlots; ++slot) {
    const auto factory = mg::Decode(model.actions[slot]);
    if (!factory)
      continue;
    if (count >= keys.size())
      return false;
    const auto id = static_cast<std::uint8_t>(slot + 1);
    if (!g_factory.Bind(id, factory))
      return false;
    if (assigned[slot] && !g_assigned.Bind(id, assigned[slot]))
      return false;
    keys[count++] = {factory, assigned[slot]};
  }
  const auto token =
      halljoy::layout_identity::Token("irok-mg75-pro", model.identity);
  if (count != model.count) return false;
  if (token && !halljoy::native_layout::Publish(token, keys.data(), count)) {
    if (model.identity != kCloud98.identity) return false;
    SupportLog_Event("cloud98.layout_cache",0);
    // Keep physical input usable if the optional layout cache cannot be populated.
    g_token.store(0);
    g_mapped.store(static_cast<unsigned>(count));
    return true;
  }
  g_token.store(token);
  g_mapped.store(static_cast<unsigned>(count));
  return true;
}
bool ReadMap(Session &s, const jt::Model& model,
             std::array<std::uint16_t, mg::kSlots>& assigned) {
  std::size_t slot = 0;
  while (slot < mg::kSlots) {
    mg::Keys keys{};
    std::array<std::size_t, 14> slots{};
    std::size_t count = 0;
    for (; slot < mg::kSlots && count < keys.size(); ++slot) {
      if (!model.actions[slot])
        continue;
      slots[count] = slot;
      keys[count++] = model.actions[slot] == 0xf001 ? 1 :
          static_cast<std::uint8_t>(model.actions[slot]);
    }
    if (!count)
      break;
    mg::Frame f;
    mg::Assignments values{};
    if (!s.Exchange(mg::Layout(keys), f) || !mg::ParseLayout(f, keys, values))
      return false;
    for (std::size_t i = 0; i < count; ++i)
      assigned[slots[i]] = values[i];
  }
  return true;
}
bool Map(Session &s, const jt::Model& model) {
  std::array<std::uint16_t, mg::kSlots> assigned{};
  return ReadMap(s,model,assigned) && InstallMap(assigned,model);
}
void Publish(unsigned half, const mg::Values &values, std::uint64_t now,
             const jt::Model& model = kLegacyModel) {
  for (std::size_t i = 0; i < values.size(); ++i) {
    const auto slot = (half - 1) * 63 + i;
    if (!model.actions[slot])
      continue;
    const auto id = static_cast<std::uint8_t>(slot + 1);
    const auto value = halljoy_depth_ratio(values[i],model.range);
    g_factory.PublishDepth(id, value, now);
    g_assigned.PublishDepth(id, value, now);
  }
  g_last.store(now);
  ++g_ok;
}
#if defined(HALLJOY_RUST_MAPPING)
// Only this named product on the shared JingTai pair can take the live-map route.
struct CloudMap {
  std::uint32_t board;
  std::uint16_t version, fallback;
  std::array<std::uint16_t,126> factory, assigned;
};
static_assert(sizeof(CloudMap)==512);
using CloudExchange = size_t (*)(void*, const uint8_t*, uint8_t*);
extern "C" uint32_t halljoy_cloud98_setup(void*, CloudExchange, CloudMap*);
extern "C" uint32_t halljoy_cloud98_sample(void*, CloudExchange, uint16_t*);

template<class T>
size_t CloudTransfer(void* ctx, const uint8_t* payload, uint8_t* bytes) {
  mg::Report tx{};
  std::copy_n(payload,64,tx.begin()+1);
  mg::Frame frame{};
  if (!static_cast<T*>(ctx)->Exchange(tx,frame) || !frame.Complete()) return 0;
  std::copy_n(frame.bytes.begin(),frame.size,bytes);
  return frame.size;
}

template<class T, class Claim, class Continue>
uint32_t CloudRun(T& transport, Claim claim, Continue next) {
  struct Cleanup {
    ~Cleanup() { Clear(); }
  } cleanup;
  CloudMap map{};
  SupportLog_Event("cloud98.attempt",1);
  const auto status=halljoy_cloud98_setup(&transport,CloudTransfer<T>,&map);
  SupportLog_Event("cloud98.board",map.board);
  SupportLog_Event("cloud98.version_field",map.version);
  if (status) return status;
  if (!claim()) return 0x3001;
  auto model=kCloud98;
  model.actions=map.factory;
  model.count=static_cast<unsigned>(std::count_if(map.factory.begin(),map.factory.end(),
                                         [](uint16_t k){return k!=0;}));
  if (!InstallMap(map.assigned,model)) return 0x3002;
  SupportLog_Event("cloud98.mapped",model.count);
  SupportLog_Event("cloud98.assignment_fallback",map.fallback);
  g_vid.store(0x1c4f); g_pid.store(0xee88); g_range.store(model.range);
  g_present.store(true);
  g_avgUs.store(0); g_maxUs.store(0);
  uint64_t frames=0;
  unsigned previous=0, peak=0;
  bool released=false;
  auto last=std::chrono::steady_clock::now();
  uint32_t error=0;
  while (!g_stop.load()) {
    std::array<uint16_t,mg::kSlots> raw{};
    error=halljoy_cloud98_sample(&transport,CloudTransfer<T>,raw.data());
    if (error || g_stop.load()) break;
    const auto now=GetTickCount64();
    unsigned active=0;
    for (unsigned slot=0;slot<raw.size();++slot) {
      if (!model.actions[slot]) continue;
      const auto id=static_cast<uint8_t>(slot+1);
      const auto depth=halljoy_depth_ratio(raw[slot],model.range);
      g_factory.PublishDepth(id,depth,now);
      g_assigned.PublishDepth(id,depth,now);
      active+=raw[slot]!=0;
    }
    g_last.store(now);
    ++g_ok;
    if (!frames++) {
      g_connected.store(true);
      SupportLog_Event("cloud98.first_frame",1);
    }
    if (active>peak) SupportLog_Event("cloud98.peak",peak=active);
    if (!released && previous>active) {
      released=true;
      SupportLog_Event("cloud98.release",1);
    }
    previous=active;
    const auto end=std::chrono::steady_clock::now();
    const auto elapsed=std::chrono::duration_cast<std::chrono::microseconds>(end-last).count();
    last=end;
    const auto us=static_cast<unsigned>(std::clamp<int64_t>(elapsed,1,0xffffffffll));
    g_avgUs.store(static_cast<unsigned>(frames==1 ? us : (g_avgUs.load()*7ull+us)/8));
    g_maxUs.store(std::max(g_maxUs.load(),us));
    if (!next()) break;
  }
  SupportLog_Event("cloud98.frames",frames);
  return error;
}
#endif
bool Run(const Candidate &c) {
  Clear();
  Session s(c);
  const char *phase = "open";
  std::uint8_t phaseCode = 1;
  const bool opened = s.Open();
  if (!opened) s.failure.error = GetLastError();
  g_busy.store(!opened && NativeAnalog_IsAccessBusyError(s.failure.error));
#if defined(HALLJOY_RUST_MAPPING)
  if (c.model == &kCloud98) {
    const auto result = opened ? CloudRun(s,[&] {
      return NativeAnalogRouting_Claim(c.attributes.VendorID,c.attributes.ProductID,
          c.path.c_str(),NativeAnalogProtocol::IrokMg75Pro) ||
          NativeAnalogRouting_IsClaimedBy(c.path.c_str(),NativeAnalogProtocol::IrokMg75Pro);
    }, [] { return true; }) : 0x3000u;
    if (result && !g_stop.load()) {
      ++g_bad;
      SupportLog_Event("cloud98.failed",result,SupportLog_Win32(s.failure.error));
      LogAdmissionFailure(6,s.failure);
    }
    SupportLog_Event("cloud98.cleanup",1);
    return false;
  }
#endif
  const bool ready = opened && (phase = "identity proof", Proof(s,*c.model,&phaseCode)) &&
                     (phase = "assignments", phaseCode = 4, Map(s,*c.model));
  if (!ready) {
    ++g_bad;
    DebugLog_Write(L"[irok.mg75pro] admission failed phase=%hs error=%lu",
                   phase, GetLastError());
    LogAdmissionFailure(phaseCode, s.failure);
    Clear();
    return false;
  }
  if (!NativeAnalogRouting_Claim(c.attributes.VendorID, c.attributes.ProductID, c.path.c_str(),
                                 NativeAnalogProtocol::IrokMg75Pro) &&
      !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),
                                       NativeAnalogProtocol::IrokMg75Pro)) {
    Clear();
    return false;
  }
  g_present.store(true);
  g_vid.store(c.attributes.VendorID); g_pid.store(c.attributes.ProductID); g_range.store(c.model->range);
  g_connected.store(true);
  DebugLog_Write(L"[irok.mg75pro] connected path_hash=%016llX model=%ls mapped=%u "
                 L"range_um=%u experimental=1 calibration=0",
                 static_cast<unsigned long long>(HashPath(c.path)),c.model->name,c.model->count,c.model->range);
  auto logAt = GetTickCount64() + 5000;
  auto last = GetTickCount64();
  unsigned half = 1;
  while (!g_stop.load()) {
    mg::Frame f;
    mg::Values values{};
    if (!s.Exchange(mg::Travel(half), f) || !mg::ParseTravel(f, values)) {
      ++g_bad;
      break;
    }
    const auto now = GetTickCount64();
    Publish(half, values, now,*c.model);
    const auto us = static_cast<std::uint32_t>(
        std::min<ULONGLONG>(0xffffffffull, (now - last) * 1000));
    last = now;
    const auto prev = g_avgUs.load();
    g_avgUs.store(prev ? (prev * 7 + us) / 8 : us);
    g_maxUs.store(std::max(g_maxUs.load(), us));
    if (now >= logAt) {
      DebugLog_Write(L"[irok.mg75pro] health half_updates=%llu failures=%llu "
                     L"avg_us=%u max_us=%u",
                     static_cast<unsigned long long>(g_ok.load()),
                     static_cast<unsigned long long>(g_bad.load()),
                     g_avgUs.load(), g_maxUs.load());
      logAt = now + 5000;
    }
    half = 3 - half;
    if (g_wake)
      WaitForSingleObject(g_wake, 1);
  }
  DebugLog_Write(
      L"[irok.mg75pro] session ended stop=%d error=%lu failures=%llu",
      g_stop.load() ? 1 : 0, GetLastError(),
      static_cast<unsigned long long>(g_bad.load()));
  Clear();
  return false;
}
unsigned __stdcall Worker(void *) {
  try {
    while (!g_stop.load()) {
      const auto candidates = Enumerate(false);
      g_present.store(!candidates.empty());
      for (const auto &c : candidates) {
        if (g_stop.load())
          break;
        if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
            !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),
                                             NativeAnalogProtocol::IrokMg75Pro)) {
#if defined(HALLJOY_RUST_MAPPING)
          if (c.model==&kCloud98) SupportLog_Event("cloud98.owner_busy",1);
#endif
          continue;
        }
        Run(c);
        if (g_stop.load())
          break;
      }
      if (g_wake && !g_stop.load())
        WaitForSingleObject(g_wake, candidates.empty() ? INFINITE : 1000);
    }
  } catch (...) {
    ++g_bad;
    DebugLog_Write(L"[irok.mg75pro] worker exception; input cleared");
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
  bool any = false;
  for (const auto &c : Enumerate(true)) {
    if (NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
        !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),
                                         NativeAnalogProtocol::IrokMg75Pro))
      continue;
    // The Rust worker proves live travel and reads the Cloud98 map once per session.
    if (c.model == &kCloud98) { any=true; continue; }
    Session s(c);
    std::array<std::uint16_t,mg::kSlots> assigned{};
    if (!s.Open() || !Proof(s,*c.model) || !ReadMap(s,*c.model,assigned))
      continue;
    any =
        NativeAnalogRouting_Claim(c.attributes.VendorID, c.attributes.ProductID, c.path.c_str(),
                                  NativeAnalogProtocol::IrokMg75Pro) ||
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
  std::lock_guard<std::mutex> lock(g_service);
  if (g_wake)
    SetEvent(g_wake);
}
bool Present() { return g_present.load(); }
bool Connected() { return g_connected.load(); }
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
  out->vendorId = static_cast<std::uint16_t>(g_vid.load());
  out->productId = static_cast<std::uint16_t>(g_pid.load());
  out->usagePage = mg::kUsagePage;
  out->usage = mg::kUsage;
  out->mappedKeys = Connected() ? g_mapped.load() : 0;
  out->activeKeys = g_factory.Active(GetTickCount64());
  out->nominalRawLevels = g_range.load() ? g_range.load()+1 : 0;
  out->inputReportBytes = 65;
  out->outputReportBytes = 65;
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
               UiText(L"JingTai V1 experimental: independent 6x21 travel, model-specific "
               L"range; hardware testing pending"));
}
} // namespace
const NativeAnalogBackendDescriptor &Mg75Pro_GetNativeBackendDescriptor() {
  static const NativeAnalogBackendDescriptor d{
      kNativeAnalogBackendAbiVersion,
      sizeof(NativeAnalogBackendDescriptor),
      "irok-mg75-pro",
      L"JingTai V1 (experimental)",
      NativeAnalogProtocol::IrokMg75Pro,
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
#if defined(HALLJOY_ANALOG_SIMULATOR)
bool Mg75Pro_TestPublication(int *line) {
  const auto fail = [&](int x) {
    if (line)
      *line = x;
    return false;
  };
  if (g_thread || Connected())
    return fail(__LINE__);
  struct Reset {
    bool enabled = halljoy::native_layout::enabled.load();
    std::uint64_t token = halljoy::native_layout::activeToken.load();
    ~Reset() {
      Clear();
      halljoy::native_layout::enabled.store(enabled);
      halljoy::native_layout::activeToken.store(token);
    }
  } reset;
  // Test every production map and missing-preset fallback without HID I/O.
  const auto checkModel = [&](const jt::Model& model) {
    Clear();
    std::array<std::uint16_t, mg::kSlots> assigned{};
    for (std::size_t i=0;i<assigned.size();++i)
      assigned[i]=mg::Decode(model.actions[i]);
    if (!InstallMap(assigned,model) || g_mapped.load()!=model.count) return false;
    g_connected.store(true);
    halljoy::native_layout::enabled.store(false);
    mg::Values full{}; full.fill(static_cast<std::uint16_t>(model.range));
    const auto time=GetTickCount64();
    Publish(1,full,time,model); Publish(2,full,time,model);
    for (const auto hid:assigned) if (hid && Get(hid)!=1000) return false;
    return true;
  };
  for (const auto& identity:jt::identities)
    if (!checkModel(*identity.model)) return fail(__LINE__);
  auto manual=jt::model_K; manual.identity="TEST-NO-VISUAL-PRESET";
  if (!checkModel(manual) || g_token.load()!=0) return fail(__LINE__);
  Clear();
  std::array<std::uint16_t, mg::kSlots> map{};
  for (std::size_t i = 0; i < map.size(); ++i)
    map[i] = mg::Decode(mg::kFactoryActions[i]);
  map[44] = 4;
  map[64] = 4;
  if (!InstallMap(map))
    return fail(__LINE__);
  g_connected.store(true);
  halljoy::native_layout::enabled.store(true);
  halljoy::native_layout::activeToken.store(g_token.load());
  mg::Values a{}, b{};
  a[44] = 1750;
  b[1] = 3500;
  b[53] = 875;
  const auto now = GetTickCount64();
  Publish(1, a, now);
  Publish(2, b, now);
  if (Get(4) != 1000 || Get(mg::kFn) != 250)
    return fail(__LINE__);
  b[1] = 0;
  Publish(2, b, now);
  if (Get(4) != 500)
    return fail(__LINE__);
  halljoy::native_layout::enabled.store(false);
  if (Get(26) != 500 || Get(4) != 0)
    return fail(__LINE__);
  if (g_factory.Read(26, now + kFreshMs + 1, kFreshMs).milli != 0)
    return fail(__LINE__);
  a.fill(0);
  b.fill(0);
  Publish(1, a, now);
  Publish(2, b, now);
  if (Get(26) || Get(mg::kFn))
    return fail(__LINE__);
  Clear();
  if (Owns(26) || Get(26))
    return fail(__LINE__);
  return true;
}
#endif

#if defined(HALLJOY_RUST_MAPPING)
// Reconstructed Cloud98 fixture. Every transfer still passes through Windows
// frame assembly and the shared Rust map and depth reader. No hardware I/O.
int Cloud98_Test() {
  using halljoy::cloud98::Exact;
  if (!Exact(0x1c4f,0xee88,L"CLOUD98 KEYBOARD") ||
      Exact(0x1c4f,0xee88,L"OTHER") || Exact(0x1c4f,0xee89,L"CLOUD98 KEYBOARD")) return 1;
  if (!KeyboardLayout_InitOverlayTestPresets()) return 2;
  KeyboardLayout_SetAutomatic(true);
  BackendAnalogTelemetry telemetry{};
  telemetry.deviceCount=telemetry.nativeProtocolCount=telemetry.nativeIdentityDeviceCount=1;
  auto& native=telemetry.nativeProtocols[0];
  native.protocol=static_cast<uint16_t>(NativeAnalogProtocol::IrokMg75Pro);
  native.connected=true; native.vendorId=0x1c4f; native.productId=0xee88;
  KeyboardLayout_UpdateAutomatic(true,telemetry);
  if (KeyboardLayout_IsAutomaticLocked()) return 3;
  struct Replay {
    unsigned scenario=0, frame=0, half=1;
    bool bad=false;
    bool Exchange(const mg::Report& tx,mg::Frame& f) {
      constexpr uint8_t matrix[126]={41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 76, 74, 73, 75, 78, 0, 0, 0, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 83, 84, 85, 86, 0, 0, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 95, 96, 97, 87, 0, 0, 0, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 40, 92, 93, 94, 0, 0, 0, 0, 0, 225, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 229, 82, 89, 90, 91, 88, 0, 0, 0, 0, 224, 227, 226, 44, 230, 1, 80, 81, 79, 98, 99, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0};
      const auto op=tx[3];
      if (tx[1]!=0x5c || tx[4]!=mg::Checksum(tx.data()+1) || scenario==10) return false;
      std::array<uint8_t,192> reply{};
      reply[0]=0x5c; reply[2]=op|0x80;
      if (op==1) {
        reply[1]=32; reply[8]=23;
        if (scenario==11) reply[11]=0xff;
      } else if (op==0x12) {
        if (tx[5]!=2 || tx[6]!=half) return false;
        reply[1]=128; reply[5]=2;
        if ((frame==1 || (frame==2 && half==2))) {
          unsigned i=half==1 ? 0 : 42;
          unsigned v=half==1 ? 1750 : 3500;
          reply[6+i*2]=uint8_t(v); reply[7+i*2]=uint8_t(v>>8);
        }
        if (scenario==12) reply[7]=0xff;
        if (scenario==13) reply[2]=0xab;
        if (scenario==14 && frame==2 && half==2) return false;
        if (half==2) ++frame;
        half=3-half;
      } else if (op==0x2b) {
        const unsigned row=tx[6];
        if (row>4 || tx[7]!=row+1) return false;
        reply[1]=45;
        reply[5]=scenario==15 ? 8 : uint8_t(row);
        reply[27]=uint8_t(row+1);
        if (scenario!=16) {
          std::copy_n(matrix+row*21,21,reply.begin()+6);
          std::copy_n(matrix+(row+1)*21,21,reply.begin()+28);
        }
        if (scenario==4 && !row) reply[26]=101;
      } else if (op==0x23) {
        reply[1]=scenario==3 ? 1 : 57;
        for (int j=0;j<14;++j) {
          const uint8_t key=tx[6+4*j];
          reply[5+4*j]=key;
          reply[7+4*j]=scenario==1 ? 4 : scenario==2 ? 0 : key;
          if (!scenario && key==41) reply[7+4*j]=20;
          if (key==1 && scenario!=1 && scenario!=2) reply[8+4*j]=0xf0;
        }
      } else { bad=true; return false; }
      reply[3]=mg::Checksum(reply.data());
      if (scenario==17) reply[3]^=1;
      for (unsigned pos=0;pos<reply[1]+4u;pos+=64) {
        mg::Report packet{};
        std::copy_n(reply.data()+pos,64,packet.data()+1);
        if (!f.Push(packet,packet.size(),op)) return false;
      }
      return true;
    }
  };
  for (unsigned scenario=0;scenario<5;++scenario) {
    Replay wire{scenario};
    unsigned samples=0; bool ok=true;
    Clear();
    const auto rc=CloudRun(wire,[]{return true;},[&]{
      ++samples;
      const auto now=GetTickCount64();
      const auto esc=g_factory.ReadDepth(41,now,kFreshMs).value;
      const auto ctrl=g_factory.ReadDepth(224,now,kFreshMs).value;
      ok &= esc==(samples==1 ? 0.5f : 0.f) && ctrl==(samples<3 ? 1.f : 0.f);
      if (samples==1) {
        native.verifiedLayoutToken=g_token.load();
        KeyboardLayout_UpdateAutomatic(true,telemetry);
        ok &= KeyboardLayout_IsAutomaticLocked() && KeyboardLayout_Count()==98 &&
           !wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()),L"IPI Cloud98 ANSI");
        // Automatic layout exposes assigned HIDs. Check all physical keys
        // separately on the factory fallback and unchanged extra-slot maps.
        for (int i=0;i<KeyboardLayout_Count();++i) {
          const auto hid=KeyboardLayout_Data()[i].hid;
          if (scenario==2) ok &= hid==0;
          else if (scenario==1) ok &= hid==4;
          else if (scenario==0) ok &= g_assigned.Owns(hid);
          else ok &= g_factory.Owns(hid);
        }
        if (scenario==0) ok &= g_assigned.ReadDepth(20,now,kFreshMs).value==0.5f;
        if (scenario==1) ok &= g_assigned.ReadDepth(4,now,kFreshMs).value==1.f;
        if (scenario==2) ok &= !g_assigned.Owns(41);
        if (scenario==3) ok &= g_assigned.Owns(41);
      }
      return samples<3;
    });
    if (rc || !ok || samples!=3 || wire.bad || Connected() || g_token.load() ||
        g_factory.Owns(41) || g_assigned.Owns(4)) return 20+scenario;
  }
  for (unsigned scenario=10;scenario<=18;++scenario) {
    Replay wire{scenario};
    unsigned frames=0;
    const auto rc=CloudRun(wire,[&]{return scenario!=18;},[&]{return ++frames<3;});
    if (!rc || frames!=(scenario==14 ? 1u : 0u) || wire.bad || Connected() ||
        g_token.load() || g_factory.Owns(41)) return 30+scenario;
  }
  constexpr char receipt[]="CLOUD98_SELF_TEST=PASS scenarios=5 negatives=11 proof_to_subscribe=1 "
      "first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 keys=98 hardware_opened=0\n";
  DWORD bytes=0;
  WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),receipt,sizeof(receipt)-1,&bytes,nullptr);
  return 0;
}
#endif
