#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "ui_language.h"
#include <windows.h>
#include "analog_depth_rust.h"
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cstdio>
#include <mutex>
#include <process.h>
#include <string>
#include <vector>
#include "steelseries_apex_backend.h"
#include "steelseries_apex_protocol.h"
#include "steelseries_apex_gen3_protocol.h"
#include "steelseries_apex_mini_protocol.h"
#include "debug_log.h"
#include "support_log.h"
#include "hid_io_operation.h"
#include "physical_analog_state.h"
#include "native_layout_state.h"
#include "generated/layout_pipeline/identities.h"


namespace {
namespace tp=halljoy::apex;
namespace tg=halljoy::apex::gen3;
namespace mp=halljoy::apex::mini;
using tp::ExchangeResult;
std::atomic<std::uint64_t> g_layoutToken{0};
std::atomic<unsigned> g_maxIntervalUs{0},g_averageIntervalUs{0};

constexpr std::uint64_t kHold=100;
std::atomic<unsigned> g_pid{0},g_mapped{0};
std::atomic<bool> g_stop{false},g_running{false},g_present{false},g_connected{false};
// The last exclusive open failed because another program holds the interface.
std::atomic<bool> g_busy{false},g_gen3RemapReady{false};
std::atomic<std::uint64_t> g_ok{0},g_bad{0},g_last{0};
std::atomic<unsigned> g_bytes{0},g_page{0},g_usage{0};
std::mutex g_service;
HANDLE g_thread=nullptr,g_wake=nullptr;
halljoy::physical_analog::Publication g_values;
halljoy::physical_analog::Publication g_assigned[2];
std::atomic<unsigned> g_assignedIndex{0};
// Enumeration is serialized by the service lifecycle. Log descriptor shapes once,
// not every polling iteration, and never put key activity into the support log.
std::vector<std::uint64_t> g_loggedCaps;
std::uint64_t FirmwareBytes(const tp::Report& p) {
 std::uint64_t v=0;for(unsigned i=0;i<8;++i)v|=std::uint64_t(p[i+1])<<(8*i);return v;
}
struct Handle {
 HANDLE v=INVALID_HANDLE_VALUE;
 explicit Handle(HANDLE h):v(h){}
 ~Handle(){if(v!=INVALID_HANDLE_VALUE)CloseHandle(v);}
 Handle(const Handle&)=delete;Handle& operator=(const Handle&)=delete;
 explicit operator bool() const{return v!=INVALID_HANDLE_VALUE;}
};
struct Candidate {std::wstring path; HIDP_CAPS caps{};std::uint16_t pid=0;};
bool AcceptCollection(unsigned pid, const HIDP_CAPS& caps) {
 const auto page=caps.UsagePage,usage=caps.Usage,in=caps.InputReportByteLength,
            out=caps.OutputReportByteLength,feature=caps.FeatureReportByteLength;
 if(tp::IsMiniWireless(pid))return mp::Collection(page,usage,in,out,feature);
 if(pid==tg::kPid)return tg::Collection(page,usage,in,out,feature);
 return tp::SupportedCollection(page,usage,in,out,feature);
}
std::vector<Candidate> Enumerate() {
 std::vector<Candidate> out;
 GUID guid{};HidD_GetHidGuid(&guid);
 HDEVINFO set=SetupDiGetClassDevsW(&guid,nullptr,nullptr,DIGCF_PRESENT|DIGCF_DEVICEINTERFACE);
 if(set==INVALID_HANDLE_VALUE)return out;
 for(DWORD i=0;;++i) {
  SP_DEVICE_INTERFACE_DATA iface{};iface.cbSize=sizeof(iface);
  if(!SetupDiEnumDeviceInterfaces(set,nullptr,&guid,i,&iface)) {
   if(GetLastError()==ERROR_NO_MORE_ITEMS)break;
   continue;
  }
  DWORD bytes=0;SetupDiGetDeviceInterfaceDetailW(set,&iface,nullptr,0,&bytes,nullptr);
  if(bytes<sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W))continue;
  std::vector<unsigned char> mem(bytes);
  auto* detail=reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(mem.data());detail->cbSize=sizeof(*detail);
  if(!SetupDiGetDeviceInterfaceDetailW(set,&iface,detail,bytes,nullptr,nullptr))continue;
  Handle meta(CreateFileW(detail->DevicePath,0,FILE_SHARE_READ|FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,0,nullptr));
  if(!meta)continue;
  HIDD_ATTRIBUTES a{};a.Size=sizeof(a);
  if(!HidD_GetAttributes(meta.v,&a) || !tp::SupportedIdentity(a.VendorID,a.ProductID))continue;
  PHIDP_PREPARSED_DATA pp=nullptr;if(!HidD_GetPreparsedData(meta.v,&pp))continue;
  HIDP_CAPS caps{};bool valid=false;
  valid=HidP_GetCaps(pp,&caps)==HIDP_STATUS_SUCCESS && AcceptCollection(a.ProductID,caps);
  HidD_FreePreparsedData(pp);
  const std::uint64_t shape=(std::uint64_t(caps.UsagePage)<<48)|(std::uint64_t(caps.InputReportByteLength)<<32)|
      (std::uint64_t(caps.OutputReportByteLength)<<16)|caps.FeatureReportByteLength;
  if(g_loggedCaps.size()<32 && std::find(g_loggedCaps.begin(),g_loggedCaps.end(),shape)==g_loggedCaps.end()) {
   g_loggedCaps.push_back(shape);SupportLog_Event("apex.hid_caps_page_in_out_feature",shape,SupportLog_Data(caps.Usage));
   SupportLog_Event(valid?"apex.collection_accepted":"apex.collection_rejected",shape);
  }
  if(valid)out.push_back({detail->DevicePath,caps,a.ProductID});
 }
 SetupDiDestroyDeviceInfoList(set);return out;
}
void Clear() {
 g_connected.store(false);g_gen3RemapReady.store(false);halljoy::native_layout::Clear(g_layoutToken.exchange(0));
 g_values.Clear();for(auto& values:g_assigned)values.Clear();g_last.store(0);g_maxIntervalUs.store(0);g_averageIntervalUs.store(0);
}
enum class RequestFlavor { Legacy, Gen3, Mini, MiniRadio };
using LateReply = bool (*)(const tp::Report&);
ExchangeResult ExchangeReport(HANDLE handle,const tp::Report& request,tp::Report& reply,RequestFlavor flavor, LateReply lateReply=nullptr) {
 const bool allowed = flavor==RequestFlavor::MiniRadio ? mp::ReadOnlyRequest(request,mp::Transport::Radio) :
                      flavor==RequestFlavor::Mini ? mp::ReadOnlyRequest(request) :
                      flavor==RequestFlavor::Gen3 ? tg::ReadOnlyRequest(request) :
                                                   tp::ReadOnlyRequest(request);
 if(!allowed || g_stop.load())return ExchangeResult::Failed;
 HidIoOperation write(handle),read(handle);DWORD done=0,error=0;
 const auto deadline=GetTickCount64()+(flavor==RequestFlavor::MiniRadio?250:100);
 bool timedOut=false;
 auto finish=[&](HidIoOperation& op,HidIoOperation::StartResult start) {
  if(start==HidIoOperation::StartResult::Failed)return false;
  if(start==HidIoOperation::StartResult::Completed)return op.Finish(&done,&error,false);
  HANDLE events[]={op.Event(),g_wake};
  DWORD wait=WAIT_TIMEOUT,waitError=ERROR_SUCCESS;
  while(!g_stop.load()) {
   const auto now=GetTickCount64();if(now>=deadline){wait=WAIT_TIMEOUT;break;}
   wait=WaitForMultipleObjects(2,events,FALSE,static_cast<DWORD>(deadline-now));
   if(wait==WAIT_OBJECT_0)return op.Finish(&done,&error,false);
   if(wait==WAIT_FAILED){waitError=GetLastError();break;}
   if(wait==WAIT_TIMEOUT)break;
  }
  op.CancelAndDrain(&done,&error);
  if(g_stop.load()){error=ERROR_OPERATION_ABORTED;return false;}
  if(wait==WAIT_FAILED){error=waitError;return false;}
  if(error==ERROR_SUCCESS)return true; // Completion won the race with cancellation.
  timedOut=error==ERROR_OPERATION_ABORTED && wait==WAIT_TIMEOUT;
  if(timedOut)error=ERROR_TIMEOUT;
  return false;
 };
 const auto command=(std::uint64_t(request[1])<<48)|(std::uint64_t(request[2])<<32);
 if(!finish(write,write.StartWrite(request.data(),65,&error)) || done!=65) {
  SupportLog_Event("apex.write_failed",command|done,SupportLog_Win32(error));
  DebugLog_Write(L"[steelseries_apex] write failed cmd=%02x arg=%u bytes=%lu error=%lu",request[1],request[2],done,error);
  return ExchangeResult::Failed;
 }
 auto readReply=[&]{
  done=0;
  if(!finish(read,read.StartRead(reply.data(),65,&error)))
   return timedOut?ExchangeResult::ReadTimeout:ExchangeResult::Failed;
  return done==65 && !reply[0]?ExchangeResult::Received:ExchangeResult::InvalidReply;
 };
 auto result=readReply();
 if(result==ExchangeResult::Received && lateReply && lateReply(reply)){
  // One earlier optional request can still have a queued answer. Read again
  // without sending another command or extending the transaction deadline.
  SupportLog_Event("apex.late_metadata_discarded",command);
  result=readReply();
 }
 if(result!=ExchangeResult::Received){
  SupportLog_Event("apex.reply_failed",command|done,SupportLog_Win32(error));
  DebugLog_Write(L"[steelseries_apex] reply failed cmd=%02x arg=%u bytes=%lu error=%lu",request[1],request[2],done,error);
 }
 return result;
}
bool Exchange(HANDLE handle,const tp::Report& request,tp::Report& reply){
 return ExchangeReport(handle,request,reply,RequestFlavor::Legacy)==ExchangeResult::Received;
}
#if !defined(HALLJOY_RUST_MAPPING)
bool ReadRanges(HANDLE h,tp::Ranges& ranges) {
 tp::Ranges next{};tp::Report reply{};
 for(unsigned start=0;start<68;start+=12) {
  const auto count=std::min(12u,68-start);
  if(!Exchange(h,tp::RangeRequest(start,count),reply) || !tp::ParseRanges(reply,start,count,next)) {
   SupportLog_Event("apex.calibration_reply_rejected",start,SupportLog_Data(count));
   DebugLog_Write(L"[steelseries_apex] calibration read rejected start=%u count=%u first=%02x %02x %02x %02x %02x",start,count,reply[1],reply[2],reply[3],reply[4],reply[5]);return false;
  }
 }
 // The main alphanumeric section must have meaningful firmware calibration.
 for(unsigned i=14;i<40;++i)if(next[i].high<=next[i].low) {
  SupportLog_Event("apex.calibration_unusable",0);
  DebugLog_Write(L"[steelseries_apex] missing calibration sensor=%u hid=%u",i,tp::kMap[i]);return false;
 }
 ranges=next;return true;
}
#endif
std::uint64_t Gen3NowUs(){
 static const std::uint64_t frequency=[](){LARGE_INTEGER f{};return QueryPerformanceFrequency(&f)?static_cast<std::uint64_t>(f.QuadPart):std::uint64_t{0};}();
 LARGE_INTEGER t{};if(!frequency || !QueryPerformanceCounter(&t))return GetTickCount64()*1000;
 const auto ticks=static_cast<std::uint64_t>(t.QuadPart);
 return (ticks/frequency)*1000000+(ticks%frequency)*1000000/frequency;
}
enum class MiniResult { Stopped, Rejected, RetryRadio };
#if !defined(HALLJOY_RUST_MAPPING)
template<class ExchangeGen3>
bool Gen3Ranges(ExchangeGen3& exchange,unsigned layout,tp::Ranges& ranges) {
 tp::Ranges next{};tp::Report reply{};
 for(unsigned start=0;start<68;start+=tg::kRangeCount){
  const auto count=std::min(tg::kRangeCount,68-start);
  if(exchange(tg::RangeRequest(start,count),reply)!=ExchangeResult::Received)return false;
  const auto why=tg::ParseRanges(reply,start,count,next);
  if(why!=tg::Refusal::None){
   SupportLog_Event("apex.gen3_ranges_refused",(std::uint64_t(start)<<32)|unsigned(why),SupportLog_Protocol(reply[2]));
   DebugLog_Write(L"[steelseries_apex] Gen3 calibration rejected start=%u count=%u reason=%S status=%u",start,count,tg::RefusalName(why),reply[2]);return false;
  }
 }
 tg::PhysicalRanges(layout,next);
 for(unsigned i=0;i<68;++i)if(tp::kMap[i]>=4 && tp::kMap[i]<=29 && next[i].high<=next[i].low){SupportLog_Event("apex.gen3_calibration_unusable",i);return false;}
 ranges=next;return true;
}
#endif
bool Gen3PublishMappings(std::uint64_t token,const tg::Mappings& maps,const tp::Ranges& ranges,const tp::Matrix& values,std::uint64_t now,unsigned layout){
 const auto index=1u-g_assignedIndex.load();auto& assigned=g_assigned[index];assigned.Clear();
 std::array<halljoy::native_layout::Key,68> keys{};
 unsigned remapped=0,special=0,keyCount=0;
 for(unsigned i=0;i<68;++i){
  if(!tg::PhysicalKey(layout,tp::kMap[i]))continue;
  auto& key=keys[keyCount++];
  key.factory=static_cast<std::uint16_t>(tg::FactoryHid(i));key.assigned=maps[i].assigned;
  if(maps[i].kind!=tg::MappingKind::Keyboard)wcscpy_s(key.label.data(),key.label.size(),tg::MappingLabel(maps[i].kind));
  remapped+=maps[i].assigned!=key.factory;special+=maps[i].kind!=tg::MappingKind::Keyboard;
  if(ranges[i].high>ranges[i].low){
   if(!assigned.Bind(static_cast<std::uint8_t>(i+1),maps[i].assigned))return false;
   assigned.PublishDepth(static_cast<std::uint8_t>(i+1),calibrated_depth(values[i],ranges[i].low,ranges[i].high),now);
  }
 }
 if(!halljoy::native_layout::Publish(token,keys.data(),keyCount))return false;
 g_assignedIndex.store(index);
 g_gen3RemapReady.store(true);
 SupportLog_Event("apex.gen3_remap_ready",remapped,SupportLog_Data(special));return true;
}
void Gen3UseFactory(std::uint64_t token,unsigned reason){
 if(g_gen3RemapReady.exchange(false))halljoy::native_layout::Clear(token);
 SupportLog_Event("apex.gen3_factory_mapping",reason);
}
#if defined(HALLJOY_RUST_MAPPING)
// The session holds the callbacks only while this call is on the stack.
// Rust submits complete snapshots. OS ownership, layout tokens and the
// existing lock-free publications remain on this side of the ABI.
template<class Transfer, class Claim, class Clock>
MiniResult RunApexSession(std::uint16_t pid, Transfer transfer, Claim claim, Clock clock,
                          unsigned refreshDelayMs = 2000) {
    struct Link {
        Transfer& transfer;
        Claim& claim;
        Clock& clock;
        const bool gen3;
        bool refused = false;
        std::uint64_t token = 0, frames = 0, releases = 0, changes = 0, lastLog = 0;
        std::uint64_t previousUs = 0, sumUs = 0;
        unsigned activeMax = 0, low = 4096, high = 0;
        tp::Matrix previous{};
        tg::Mappings mappings{};

        void Log() const {
            if (!frames) return;
            if (gen3) {
                SupportLog_Event("apex.gen3_frames", frames, SupportLog_Data(g_maxIntervalUs.load()));
                SupportLog_Event("apex.gen3_sensor_changes", changes, SupportLog_Data(releases));
                SupportLog_Event("apex.gen3_observed_raw_minmax", low, SupportLog_Data(high));
                SupportLog_Event("apex.gen3_update_interval_us", g_averageIntervalUs.load(), SupportLog_Data(g_maxIntervalUs.load()));
                DebugLog_Write(L"[steelseries_apex] Gen3 frames=%llu sensor_changes=%llu returned_to_low=%llu average_update_interval_us=%u max_update_interval_us=%u",
                               frames, changes, releases, g_averageIntervalUs.load(), g_maxIntervalUs.load());
            } else {
                SupportLog_Event("apex.mini_frames", frames, SupportLog_Data(activeMax));
                SupportLog_Event("apex.mini_releases", releases);
            }
        }

        bool Publish(std::uint8_t layout, const std::uint16_t* keys, const HallJoyApexMapping* aliases,
                     const tp::Range* ranges, const std::uint16_t* raw, const float* depths) {
            if (g_stop.load()) return false;
            const auto now = clock();
            const auto us = Gen3NowUs();
            if (!frames) {
                if (!claim()) {
                    refused = true;
                    SupportLog_Event(gen3 ? "apex.gen3_ownership_refused" : "apex.mini_ownership_refused", g_pid.load());
                    return false;
                }
                if (gen3 || !layout)
                    token = halljoy::layout_identity::Token("steelseries-apex", gen3 ? tg::LayoutProduct(layout) : mp::kAnsiProduct);
                if (gen3 && !token) SupportLog_Event("apex.gen3_layout_missing", layout);
                unsigned count = 0, spanMin = 4096, spanMax = 0;
                for (unsigned i = 0; i < 68; ++i) {
                    if (!keys[i] || ranges[i].high <= ranges[i].low) continue;
                    if (!g_values.Bind(static_cast<std::uint8_t>(i + 1), keys[i])) {
                        refused = true;
                        SupportLog_Event("apex.bind_refused", i);
                        return false;
                    }
                    ++count;
                    const unsigned span = ranges[i].high - ranges[i].low;
                    spanMin = std::min(spanMin, span);
                    spanMax = std::max(spanMax, span);
                }
                g_layoutToken.store(token);
                g_mapped.store(count);
                lastLog = now;
                if (gen3) {
                    SupportLog_Event("apex.gen3_calibrated_keys", count, SupportLog_Data((std::uint64_t(spanMin) << 32) | spanMax));
                    SupportLog_Event("apex.gen3_stage", 5);
                    SupportLog_Event("apex.gen3_analog_connected", count);
                } else {
                    SupportLog_Event("apex.mini_first_sample", count, SupportLog_Data(layout == 0));
                }
            }
            if (gen3 && token) {
                if (!aliases) {
                    if (g_gen3RemapReady.load()) Gen3UseFactory(token, 2);
                } else {
                    bool changed = !g_gen3RemapReady.load();
                    for (unsigned i = 0; i < 68; ++i) {
                        const tg::Mapping m{aliases[i].assigned, static_cast<tg::MappingKind>(aliases[i].kind)};
                        changed |= !(mappings[i] == m);
                        mappings[i] = m;
                    }
                    if (changed) {
                        tp::Ranges limits{};
                        tp::Matrix samples{};
                        std::copy_n(ranges, 68, limits.begin());
                        std::copy_n(raw, 68, samples.begin());
                        if (!Gen3PublishMappings(token, mappings, limits, samples, now, layout)) Gen3UseFactory(token, 1);
                    }
                }
            }
            auto* assigned = gen3 && g_gen3RemapReady.load() ? &g_assigned[g_assignedIndex.load()] : nullptr;
            unsigned active = 0;
            for (unsigned i = 0; i < 68; ++i) {
                if (!keys[i] || ranges[i].high <= ranges[i].low) continue;
                const auto slot = static_cast<std::uint8_t>(i + 1);
                const auto depth = depths[i];
                active += depth > 0;
                if (!depth && g_values.PhysicalDepth(slot)) ++releases;
                if (gen3) {
                    changes += previous[i] != raw[i];
                    previous[i] = raw[i];
                    low = std::min(low, unsigned(raw[i]));
                    high = std::max(high, unsigned(raw[i]));
                }
                g_values.PublishDepth(slot, depth, now);
                if (assigned) assigned->PublishDepth(slot, depth, now);
            }
            activeMax = std::max(activeMax, active);
            if (frames) {
                const auto interval = static_cast<unsigned>(std::min<std::uint64_t>(0xffffffff, us - previousUs));
                sumUs += interval;
                g_maxIntervalUs.store(std::max(interval, g_maxIntervalUs.load()));
                const auto avg = g_averageIntervalUs.load();
                g_averageIntervalUs.store(gen3 ? static_cast<unsigned>(sumUs / frames) :
                    avg ? static_cast<unsigned>((std::uint64_t(avg) * 7 + interval) / 8) : interval);
            }
            previousUs = us;
            ++frames;
            ++g_ok;
            g_last.store(now);
            g_connected.store(true);
            if ((gen3 && (frames == 1 || frames == 100 || frames == 1000)) ||
                now - lastLog >= (gen3 ? 30000u : 1000u)) {
                Log();
                lastLog = now;
            }
            return true;
        }
    } link{transfer, claim, clock, pid == tg::kPid};

    HallJoyApexHost host{
        &link,
        [](void* ctx, const std::uint8_t* tx, std::uint8_t* rx, std::uint32_t filter) -> std::int32_t {
            tp::Report request{}, reply{};
            std::copy_n(tx, request.size(), request.begin());
            const auto result = static_cast<Link*>(ctx)->transfer(request, reply, filter);
            if (result == ExchangeResult::Received) std::copy(reply.begin(), reply.end(), rx);
            return static_cast<std::int32_t>(result);
        },
        [](void* ctx) -> std::uint64_t { return static_cast<Link*>(ctx)->clock(); },
        [] { return g_stop.load(); },
        [](std::uint32_t ms) { WaitForSingleObject(g_wake, ms); },
        [](const char* name, std::uint64_t value, std::uint64_t detail) {
            if (detail) SupportLog_Event(name, value, SupportLog_Data(detail));
            else SupportLog_Event(name, value);
        },
        [](void* ctx, std::uint8_t layout, const std::uint16_t* keys, const HallJoyApexMapping* map,
           const tp::Range* ranges, const std::uint16_t* raw, const float* depths) {
            return static_cast<Link*>(ctx)->Publish(layout, keys, map, ranges, raw, depths);
        }
    };
    const auto result = halljoy_apex_run_v1(&host, pid, refreshDelayMs);
    link.Log();
    if (link.gen3) SupportLog_Event("apex.gen3_session_end", g_stop.load() ? 1 : 0);
    if (g_stop.load()) return MiniResult::Stopped;
    if (result || link.refused) ++g_bad;
    if (result == 2) {
        SupportLog_Event("apex.mini_radio_retry", mp::kReceiverRecoveryMs);
        return MiniResult::RetryRadio;
    }
    return result || link.refused ? MiniResult::Rejected : MiniResult::Stopped;
}

template<class ExchangeGen3, class Claim, class Clock>
void RunGen3(ExchangeGen3&& exchange, Claim&& claim, Clock&& clock, unsigned refreshDelayMs = 2000) {
    RunApexSession(tg::kPid, [&](const tp::Report& request, tp::Report& reply, unsigned filter) {
        return exchange(request, reply, filter);
    }, claim, clock, refreshDelayMs);
}

MiniResult RunMini(HANDLE handle, const Candidate& candidate) {
    SupportLog_Event("apex.mini_begin", candidate.pid);
    const auto flavor = candidate.pid == mp::kReceiverPid ? RequestFlavor::MiniRadio : RequestFlavor::Mini;
    return RunApexSession(candidate.pid, [&](const tp::Report& request, tp::Report& reply, unsigned filter) {
        const LateReply late = filter == 2 ? +[](const tp::Report& p) { return halljoy_apex_late_v1(2, p.data()); } : nullptr;
        return ExchangeReport(handle, request, reply, flavor, late);
    }, [&] {
        return NativeAnalogRouting_Claim(tp::kVid, candidate.pid, candidate.path.c_str(), NativeAnalogProtocol::SteelSeriesApex) ||
            NativeAnalogRouting_IsClaimedBy(candidate.path.c_str(), NativeAnalogProtocol::SteelSeriesApex);
    }, [] { return GetTickCount64(); });
}

#else
template<class ExchangeGen3,class Claim,class Clock>
void RunGen3(ExchangeGen3&& exchange,Claim&& claim,Clock&& clock,unsigned refreshDelayMs=2000) {
 SupportLog_Event("apex.gen3_revision",1);
 SupportLog_Event("apex.gen3_stage",1);
 tp::Report reply{};
 if(exchange(tp::VersionRequest(),reply)!=ExchangeResult::Received){++g_bad;return;}
 std::uint64_t version=0;for(unsigned i=0;i<8;++i)version|=std::uint64_t(reply[i+3])<<(i*8);
 SupportLog_Event("apex.gen3_firmware_ascii_le",version,SupportLog_Protocol(reply[2]));
 if(!tg::Version(reply)){SupportLog_Event("apex.gen3_firmware_not_admitted",version);++g_bad;return;}
 SupportLog_Event("apex.gen3_stage",2);
 unsigned layout=255,region=255;
 if(exchange(tg::LayoutRequest(),reply)!=ExchangeResult::Received || !tg::Layout(reply,layout)){
  SupportLog_Event("apex.gen3_layout_refused",reply[2]);++g_bad;return;
 }
 const auto regionResult=exchange(tg::RegionRequest(),reply);
 if(regionResult!=ExchangeResult::Received || !tg::Region(reply,region))
  SupportLog_Event("apex.gen3_region_refused",static_cast<unsigned>(regionResult),SupportLog_Protocol(reply[2]));
 const auto token=halljoy::layout_identity::Token("steelseries-apex",tg::LayoutProduct(layout));
 if(!token)SupportLog_Event("apex.gen3_layout_missing",layout);
 SupportLog_Event("apex.gen3_layout_region",(std::uint64_t(layout)<<32)|region);
 SupportLog_Event("apex.gen3_stage",3);
 tp::Ranges ranges{};if(!Gen3Ranges(exchange,layout,ranges)){++g_bad;return;}
 SupportLog_Event("apex.gen3_stage",4);
 tg::Mappings maps{};
 bool mappingChanged=false;
 unsigned mapped=0,spanMin=4096,spanMax=0;
 for(unsigned i=0;i<68;++i)if(ranges[i].high>ranges[i].low){
  if(!g_values.Bind(static_cast<std::uint8_t>(i+1),static_cast<std::uint16_t>(tg::FactoryHid(i)))){++g_bad;return;}
  ++mapped;const unsigned span=ranges[i].high-ranges[i].low;spanMin=std::min(spanMin,span);spanMax=std::max(spanMax,span);
 }
 SupportLog_Event("apex.gen3_calibrated_keys",mapped,SupportLog_Data((std::uint64_t(spanMin)<<32)|spanMax));
 g_mapped.store(mapped);auto summary=clock(),nextRefresh=summary;
 std::uint64_t previousPublishUs=0;
 std::uint64_t frames=0,changes=0,releases=0,intervalSumUs=0;unsigned refreshPart=0;
 tp::Ranges pendingRanges{};tg::Mappings pendingMaps{};
 unsigned maxUs=0,observedMin=4096,observedMax=0;tp::Matrix previous{};
 auto log=[&]{
  SupportLog_Event("apex.gen3_frames",frames,SupportLog_Data(maxUs));
  SupportLog_Event("apex.gen3_sensor_changes",changes,SupportLog_Data(releases));
  SupportLog_Event("apex.gen3_observed_raw_minmax",observedMin,SupportLog_Data(observedMax));
  SupportLog_Event("apex.gen3_update_interval_us",g_averageIntervalUs.load(),SupportLog_Data(maxUs));
  DebugLog_Write(L"[steelseries_apex] Gen3 frames=%llu sensor_changes=%llu returned_to_low=%llu average_update_interval_us=%u max_update_interval_us=%u",frames,changes,releases,g_averageIntervalUs.load(),maxUs);
 };
 while(!g_stop.load()){
  const auto startMs=clock();
  tp::Matrix values{};bool valid=true;
  for(unsigned start=0;start<68;start+=tg::kDepthCount){
   const auto count=std::min(tg::kDepthCount,68-start);
   if(exchange(tg::DepthRequest(start,count),reply)!=ExchangeResult::Received){valid=false;break;}
   const auto why=tg::ParseDepth(reply,start,count,values);
   if(why!=tg::Refusal::None){
    SupportLog_Event("apex.gen3_depth_refused",(std::uint64_t(start)<<32)|unsigned(why),SupportLog_Protocol(reply[2]));
    DebugLog_Write(L"[steelseries_apex] Gen3 depth rejected start=%u count=%u reason=%S status=%u",start,count,tg::RefusalName(why),reply[2]);valid=false;break;
   }
  }
  const auto now=clock(),nowUs=Gen3NowUs();const auto elapsed=static_cast<unsigned>(std::min<std::uint64_t>(0xffffffff,now-startMs));
  if(g_stop.load())break;
  if(!valid || elapsed>100){if(elapsed>100)SupportLog_Event("apex.gen3_frame_expired",elapsed);++g_bad;break;}
  const auto sensorFaults=tg::SensorFaults(layout,values,ranges);
  if(sensorFaults){SupportLog_Event("apex.gen3_sensor_faults",sensorFaults);++g_bad;break;}
  if(mappingChanged){
   if(!Gen3PublishMappings(token,maps,ranges,values,now,layout))Gen3UseFactory(token,1);
   mappingChanged=false;
  }
  if(!g_connected.load()){
   if(!claim())break;
   g_layoutToken.store(token);SupportLog_Event("apex.gen3_stage",5);SupportLog_Event("apex.gen3_analog_connected",mapped);
   DebugLog_Write(L"[steelseries_apex] exact wired Gen3 1038:1642 firmware 1.19.7; live sensor reads, layout=%u region=%u keys=%u",layout,region,mapped);
  }
  auto* assigned=g_gen3RemapReady.load()?&g_assigned[g_assignedIndex.load()]:nullptr;
  for(unsigned i=0;i<68;++i){
   const auto value=calibrated_depth(values[i],ranges[i].low,ranges[i].high);
   if(ranges[i].high>ranges[i].low){observedMin=std::min(observedMin,unsigned(values[i]));observedMax=std::max(observedMax,unsigned(values[i]));changes+=values[i]!=previous[i];releases+=previous[i]>ranges[i].low && values[i]<=ranges[i].low;}
   g_values.PublishDepth(static_cast<std::uint8_t>(i+1),value,now);
   if(assigned)assigned->PublishDepth(static_cast<std::uint8_t>(i+1),value,now);
  }
  previous=values;
  if(previousPublishUs){
   const auto interval=static_cast<unsigned>(std::min<std::uint64_t>(0xffffffff,nowUs-previousPublishUs));
   intervalSumUs+=interval;maxUs=std::max(maxUs,interval);
   g_averageIntervalUs.store(static_cast<unsigned>(intervalSumUs/frames));
  }
  previousPublishUs=nowUs;g_maxIntervalUs.store(maxUs);g_last.store(now);++g_ok;++frames;g_connected.store(true);
  if(frames==1 || frames==100 || frames==1000 || now-summary>=30000){log();summary=now;}
  // Spread optional mappings and required calibration over live frames.
  if(now<nextRefresh)continue;
  constexpr unsigned rangeParts=(68+tg::kRangeCount-1)/tg::kRangeCount;
  constexpr unsigned mapParts=(68+tg::kMappingCount-1)/tg::kMappingCount;
  if(refreshPart<rangeParts){
   const unsigned start=refreshPart*tg::kRangeCount,count=std::min(tg::kRangeCount,68-start);
   const auto result=exchange(tg::RangeRequest(start,count),reply);
   const auto why=result==ExchangeResult::Received?tg::ParseRanges(reply,start,count,pendingRanges):tg::Refusal::None;
   if(result!=ExchangeResult::Received || why!=tg::Refusal::None){
    SupportLog_Event("apex.gen3_refresh_refused",refreshPart,SupportLog_Protocol(unsigned(why)));++g_bad;break;
   }
   if(++refreshPart!=rangeParts)continue;
   tg::PhysicalRanges(layout,pendingRanges);
   bool same=true,usable=true;
   for(unsigned i=0;i<68;++i){
    if((ranges[i].high>ranges[i].low)!=(pendingRanges[i].high>pendingRanges[i].low))same=false;
    if(tp::kMap[i]>=4 && tp::kMap[i]<=29 && pendingRanges[i].high<=pendingRanges[i].low)usable=false;
   }
   if(!same || !usable){SupportLog_Event("apex.gen3_population_changed",mapped);++g_bad;break;}
   ranges=pendingRanges;
   if(token)continue;
  }else{
   const unsigned start=(refreshPart-rangeParts)*tg::kMappingCount,count=std::min(tg::kMappingCount,68-start);
   const auto result=exchange(tg::MappingRequest(start,count),reply);
   const auto why=result==ExchangeResult::Received?tg::ParseMappings(reply,start,count,pendingMaps):tg::Refusal::None;
   if(result!=ExchangeResult::Received || why!=tg::Refusal::None){
    SupportLog_Event("apex.gen3_mapping_refused",(std::uint64_t(start)<<32)|unsigned(why),SupportLog_Data(unsigned(result)));
    Gen3UseFactory(token,2);
   }else{
    if(++refreshPart!=rangeParts+mapParts)continue;
    mappingChanged=!g_gen3RemapReady.load() || maps!=pendingMaps;
    maps=pendingMaps;
   }
  }
  refreshPart=0;
  nextRefresh=clock()+refreshDelayMs;
 }
 log();SupportLog_Event("apex.gen3_session_end",g_stop.load()?1:0);
}

MiniResult RunMini(HANDLE handle, const Candidate& candidate) {
    SupportLog_Event("apex.mini_begin", candidate.pid);
    const bool radio = candidate.pid == mp::kReceiverPid;
    const auto transport = radio ? mp::Transport::Radio : mp::Transport::Usb;
    const auto requestFlavor = radio ? RequestFlavor::MiniRadio : RequestFlavor::Mini;
    mp::Session session(transport);
    bool firstRead = true;
    auto exchange = [&](const tp::Report& request, tp::Report& reply, bool layoutMayBePending=false) {
        if (firstRead && request[2] == 0xa2) {
            firstRead = false;
            SupportLog_Event("apex.mini_first_request", 0xa2);
        }
        const auto result = ExchangeReport(handle, request, reply, requestFlavor,
                                           layoutMayBePending ? mp::IsLateLayoutReply : nullptr);
        if (result == ExchangeResult::Received &&
            (request == mp::NordicVersionRequest() || request == mp::StmVersionRequest(transport) ||
             (radio && request == mp::ReceiverVersionRequest())) &&
            (!radio || reply[1] != 0x40))
            SupportLog_Event("apex.mini_firmware", FirmwareBytes(reply), SupportLog_Data(request[1]));
        if (request == mp::LayoutRequest(transport) && result != ExchangeResult::Received)
            SupportLog_Event("apex.mini_layout_unavailable", static_cast<unsigned>(result));
        return result;
    };
    auto refuse = [&](const mp::Outcome& outcome) {
        if (g_stop.load()) return;
        ++g_bad;
        SupportLog_Event("apex.mini_refused", static_cast<unsigned>(outcome.stage),
                         SupportLog_Data((std::uint64_t(outcome.error) << 32) | outcome.page));
        if (outcome.envelope)
            SupportLog_Event("apex.mini_reply_shape", outcome.envelope, SupportLog_Data(outcome.page));
    };
    const auto onFailure = [&](const mp::Outcome& failure) {
        if (g_stop.load()) return MiniResult::Stopped;
        refuse(failure);
        if (radio && (failure.error == mp::Error::Timeout || failure.error == mp::Error::ReceiverStatus)) {
            SupportLog_Event("apex.mini_radio_retry", mp::kReceiverRecoveryMs, SupportLog_Data(failure.envelope));
            return MiniResult::RetryRadio;
        }
        return MiniResult::Rejected;
    };
    auto outcome = session.Start(exchange);
    if (!outcome) return onFailure(outcome);
    if (g_stop.load()) return MiniResult::Stopped;
    if (!NativeAnalogRouting_Claim(tp::kVid, candidate.pid, candidate.path.c_str(), NativeAnalogProtocol::SteelSeriesApex) &&
        !NativeAnalogRouting_IsClaimedBy(candidate.path.c_str(), NativeAnalogProtocol::SteelSeriesApex)) {
        SupportLog_Event("apex.mini_ownership_refused", candidate.pid);
        return MiniResult::Rejected;
    }
    session.Bind(g_values);
    if (session.Ansi())
        g_layoutToken.store(halljoy::layout_identity::Token("steelseries-apex", mp::kAnsiProduct));
    g_mapped.store(session.Mapped());
    SupportLog_Event("apex.mini_first_sample", session.Mapped(), SupportLog_Data(session.Ansi()));
    std::uint64_t frames = 0, releases = 0;
    unsigned simultaneous = 0;
    auto lastLog = GetTickCount64();
    auto log = [&] {
        SupportLog_Event("apex.mini_frames", frames, SupportLog_Data(simultaneous));
        SupportLog_Event("apex.mini_releases", releases);
    };
    auto previousUs = Gen3NowUs();
    auto result = MiniResult::Stopped;
    while (!g_stop.load()) {
        const auto now = GetTickCount64(), nowUs = Gen3NowUs();
        if (frames) {
            const auto interval = static_cast<unsigned>(std::min<std::uint64_t>(nowUs - previousUs, 0xffffffff));
            g_maxIntervalUs.store(std::max(g_maxIntervalUs.load(), interval));
            const auto avg = g_averageIntervalUs.load();
            g_averageIntervalUs.store(avg ? static_cast<unsigned>((std::uint64_t(avg) * 7 + interval) / 8) : interval);
        }
        previousUs = nowUs;
        simultaneous = std::max(simultaneous, session.Publish(g_values, now, releases));
        ++frames;
        ++g_ok;
        g_last.store(now);
        g_connected.store(true);
        if (now - lastLog >= 1000) {
            log();
            lastLog = now;
        }
        // Leave airtime for keyboard reports on the shared 2.4 GHz link.
        // Wired timing retains the reviewed STM ready gap.
        WaitForSingleObject(g_wake, radio ? 32 : 8);
        if (g_stop.load()) break;
        const auto started = GetTickCount64();
        outcome = session.ReadFrame(exchange);
        if (!outcome || GetTickCount64() - started > kHold) {
            if (outcome) outcome = {mp::Stage::Live, radio ? mp::Error::Timeout : mp::Error::Transport};
            result = onFailure(outcome);
            break;
        }
    }
    Clear();
    log();
    return result;
}

#endif
struct MiniSuspension {
 std::wstring path;
 std::uint64_t retryAt;  // Zero means wait for device removal.
};

void Run(const Candidate& c,std::vector<MiniSuspension>& miniBlocked) {
 Clear();g_pid.store(c.pid);g_bytes.store(65);g_page.store(c.caps.UsagePage);g_usage.store(c.caps.Usage);
 Handle input(CreateFileW(c.path.c_str(),GENERIC_READ|GENERIC_WRITE,0,
                         nullptr,OPEN_EXISTING,FILE_FLAG_OVERLAPPED,nullptr));
 const DWORD openError=input?ERROR_SUCCESS:GetLastError();
 g_busy.store(!input && NativeAnalog_IsAccessBusyError(openError));
 if(!input) {
  // Once per distinct error: the worker retries every second.
  static std::atomic<DWORD> lastError{ERROR_SUCCESS};
  if(lastError.exchange(openError)!=openError)SupportLog_Event("apex.open_failed",0,SupportLog_Win32(openError));
  ++g_bad;DebugLog_Write(L"[steelseries_apex] exclusive vendor collection open failed error=%lu; another HID client may own it",openError);return;
 }
 // Revalidate the opened collection before any output after re-enumeration.
 HIDD_ATTRIBUTES live{};live.Size=sizeof(live);
 if(!HidD_GetAttributes(input.v,&live) || !tp::SupportedIdentity(live.VendorID,live.ProductID) || live.ProductID!=c.pid) {
  SupportLog_Event("apex.identity_changed",c.pid);++g_bad;return;
 }
 PHIDP_PREPARSED_DATA openedPp=nullptr;HIDP_CAPS openedCaps{};
 const bool gotCaps=HidD_GetPreparsedData(input.v,&openedPp)!=FALSE;
 const bool validCaps=gotCaps && HidP_GetCaps(openedPp,&openedCaps)==HIDP_STATUS_SUCCESS && AcceptCollection(c.pid,openedCaps);
 if(openedPp)HidD_FreePreparsedData(openedPp);
 if(!validCaps){SupportLog_Event("apex.opened_caps_refused",c.pid);++g_bad;return;}
 SupportLog_Event("apex.device",c.pid);
 if(!HidD_FlushQueue(input.v)) {SupportLog_Event("apex.flush_failed",0,SupportLog_Win32(GetLastError()));++g_bad;DebugLog_Write(L"[steelseries_apex] input queue flush failed error=%lu",GetLastError());return;}
 if(tp::IsMiniWireless(c.pid)) {
  const auto result=RunMini(input.v,c);
  if(result!=MiniResult::Stopped && !g_stop.load()){
   const auto retryAt=result==MiniResult::RetryRadio?GetTickCount64()+mp::kReceiverRecoveryMs:0;
   miniBlocked.push_back({c.path,retryAt});
  }
  Clear();
  SupportLog_Event("apex.mini_cleanup",g_stop.load()?1:0,SupportLog_Data(c.pid));
  return;
 }
 if(c.pid==tg::kPid){
  auto exchange=[&](const tp::Report& request,tp::Report& reply,unsigned filter=0){
#if defined(HALLJOY_RUST_MAPPING)
   const LateReply late=filter==1?+[](const tp::Report& p){return halljoy_apex_late_v1(1,p.data());}:nullptr;
#else
   (void)filter;
   // Required Gen3 sensor replies echo F3; a late F5 or B6 is never sensor data.
   const LateReply late=request[1]==0xf3?+[](const tp::Report& p){return p[1]==0xf5 || p[1]==0xb6;}:nullptr;
#endif
   return ExchangeReport(input.v,request,reply,RequestFlavor::Gen3,late);
  };
  RunGen3(exchange,[&]{
   return NativeAnalogRouting_Claim(tp::kVid,c.pid,c.path.c_str(),NativeAnalogProtocol::SteelSeriesApex) ||
          NativeAnalogRouting_IsClaimedBy(c.path.c_str(),NativeAnalogProtocol::SteelSeriesApex);
  },[]{return static_cast<std::uint64_t>(GetTickCount64());});
  Clear();return;
 }
#if defined(HALLJOY_RUST_MAPPING)
 struct Link { HANDLE handle; const Candidate& device; } link{input.v,c};
 HallJoyApexLegacyHost host{
  &link,
  [](void* ctx,const std::uint8_t* tx,std::uint8_t* rx)->std::int32_t {
   if(g_stop.load())return 0;
   tp::Report request{},reply{};
   std::copy_n(tx,request.size(),request.begin());
   const bool ok=Exchange(static_cast<Link*>(ctx)->handle,request,reply);
   if(g_stop.load())return 0;
   if(!ok)return -1;
   std::copy(reply.begin(),reply.end(),rx);
   return 1;
  },
  []()->std::uint64_t{return GetTickCount64();},
  [](){WaitForSingleObject(g_wake,1);},
  [](const char* name,std::uint64_t value,std::uint32_t detail){
   if(detail)SupportLog_Event(name,value,SupportLog_Data(detail));
   else SupportLog_Event(name,value);
  },
  [](const tp::Range* ranges){
   unsigned mapped=0;
   for(unsigned i=0;i<68;++i)if(ranges[i].high>ranges[i].low && tp::kMap[i]!=240){
    if(!g_values.Bind(static_cast<std::uint8_t>(i+1),tp::kMap[i]))return false;
    ++mapped;
    DebugLog_Write(L"[steelseries_apex] calibration sensor=%u hid=%u min=%u max=%u",i,tp::kMap[i],ranges[i].low,ranges[i].high);
   }
   SupportLog_Event("apex.calibration_ready",mapped);
   g_mapped.store(mapped);
   return true;
  },
  [](void* ctx,const float* depths){
   if(g_stop.load())return false;
   const auto& device=static_cast<Link*>(ctx)->device;
   if(!g_connected.load()){
    if(!NativeAnalogRouting_Claim(tp::kVid,device.pid,device.path.c_str(),NativeAnalogProtocol::SteelSeriesApex) &&
       !NativeAnalogRouting_IsClaimedBy(device.path.c_str(),NativeAnalogProtocol::SteelSeriesApex))return false;
    SupportLog_Event("apex.analog_connected",g_mapped.load());
   }
   const auto now=GetTickCount64();
   for(unsigned i=0;i<68;++i)g_values.PublishDepth(static_cast<std::uint8_t>(i+1),depths[i],now);
   g_last.store(now);++g_ok;g_connected.store(true);
   return true;
  }
 };
 if(!halljoy_apex_legacy_run_v1(&host,tp::kMap.data()))++g_bad;
#else
 tp::Report reply{};
 SupportLog_Event("apex.version_query",0x90);
 if(!Exchange(input.v,tp::VersionRequest(),reply)) {++g_bad;return;}
 DebugLog_Write(L"[steelseries_apex] firmware reply=%02x %02x %02x %02x %02x %02x %02x %02x",reply[1],reply[2],reply[3],reply[4],reply[5],reply[6],reply[7],reply[8]);
 SupportLog_Event("apex.firmware_ascii_le",FirmwareBytes(reply));
 if(!tp::KnownVersion(reply)) {SupportLog_Event("apex.firmware_not_admitted",FirmwareBytes(reply));++g_bad;DebugLog_Write(L"[steelseries_apex] firmware differs from reviewed 4.16.8; analog commands withheld");return;}
 tp::Ranges ranges{};
 if(!ReadRanges(input.v,ranges)) {++g_bad;return;}
 unsigned mapped=0;
 for(unsigned i=0;i<68;++i)if(ranges[i].high>ranges[i].low && tp::kMap[i]!=240) {
  if(!g_values.Bind(static_cast<std::uint8_t>(i+1),tp::kMap[i])) {++g_bad;Clear();return;}
  ++mapped;
  DebugLog_Write(L"[steelseries_apex] calibration sensor=%u hid=%u min=%u max=%u",i,tp::kMap[i],ranges[i].low,ranges[i].high);
 }
 SupportLog_Event("apex.calibration_ready",mapped);
 g_mapped.store(mapped);auto refreshed=GetTickCount64();
 while(!g_stop.load()) {
  tp::Matrix values{};bool valid=true;
  const auto frameStart=GetTickCount64();
  // Refresh learned extrema without changing any keyboard setting. A changed
  // populated-key set restarts admission instead of silently leaving stale aliases.
  if(frameStart-refreshed>=2000) {
   tp::Ranges next{};
   if(!ReadRanges(input.v,next)) {++g_bad;break;}
   for(unsigned i=0;i<68;++i)if((ranges[i].high>ranges[i].low)!=(next[i].high>next[i].low))valid=false;
   if(!valid){++g_bad;break;}
   ranges=next;refreshed=GetTickCount64();
  }
  for(unsigned bank=1;bank<=5;++bank) {
   if(!Exchange(input.v,tp::DepthRequest(bank),reply) || !tp::ParseDepth(reply,bank,values)) {
    SupportLog_Event("apex.depth_reply_rejected",bank);
    DebugLog_Write(L"[steelseries_apex] depth rejected bank=%u first=%02x %02x filtered=%02x %02x",bank,reply[1],reply[2],reply[29],reply[30]);valid=false;break;
   }
  }
  if(!valid || GetTickCount64()-frameStart>100) {++g_bad;break;}
  if(!g_connected.load()) {
   if(!NativeAnalogRouting_Claim(tp::kVid,c.pid,c.path.c_str(),NativeAnalogProtocol::SteelSeriesApex) &&
      !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),NativeAnalogProtocol::SteelSeriesApex))break;
   SupportLog_Event("apex.analog_connected",mapped);
   DebugLog_Write(L"[steelseries_apex] ADC matrix verified keys=%u W=%u A=%u S=%u D=%u; read-only 4.16.8 path",mapped,values[16],values[29],values[30],values[31]);
  }
  const auto now=GetTickCount64();
  for(unsigned i=0;i<68;++i)g_values.PublishDepth(static_cast<std::uint8_t>(i+1),calibrated_depth(values[i],ranges[i].low,ranges[i].high),now);
  g_last.store(now);++g_ok;g_connected.store(true);
  if(now==frameStart)WaitForSingleObject(g_wake,1);
 }
#endif
 SupportLog_Event("apex.session_end",g_stop.load()?1:0);
 Clear();
}
unsigned __stdcall Worker(void*) {
 try {
  std::vector<MiniSuspension> miniBlocked;
  while(!g_stop.load()) {
   auto devices=Enumerate();g_present.store(!devices.empty());
   std::stable_partition(devices.begin(),devices.end(),[](const Candidate& c){return c.pid!=mp::kReceiverPid;});
   const auto now=GetTickCount64();
   miniBlocked.erase(std::remove_if(miniBlocked.begin(),miniBlocked.end(),[&](const MiniSuspension& entry) {
    return (entry.retryAt && now>=entry.retryAt) ||
           std::none_of(devices.begin(),devices.end(),[&](const Candidate& c){return c.path==entry.path;});
   }),miniBlocked.end());
   for(const auto& c:devices) {
    if(g_stop.load())break;
    if(NativeAnalogRouting_IsClaimed(c.path.c_str()) &&
       !NativeAnalogRouting_IsClaimedBy(c.path.c_str(),NativeAnalogProtocol::SteelSeriesApex)) {
     if(tp::IsMiniWireless(c.pid))SupportLog_Event("apex.mini_ownership_refused",c.pid);
     continue;
    }
    if(std::none_of(miniBlocked.begin(),miniBlocked.end(),[&](const MiniSuspension& entry){return entry.path==c.path;}))Run(c,miniBlocked);
   }
   // A transient metadata/open failure must not strand an already attached device.
   if(!g_stop.load())WaitForSingleObject(g_wake,devices.empty()?2000:1000);
  }
 }catch(...) {++g_bad;DebugLog_Write(L"[steelseries_apex] worker exception; input cleared");}
 Clear();g_busy.store(false);g_running.store(false);return 0;
}
bool Prepare() {
 std::lock_guard<std::mutex> lock(g_service);
 if(!g_thread)g_present.store(!Enumerate().empty());
 // Claim only after range validation and a complete depth snapshot.
 return g_present.load();
}
bool Start() {
 std::lock_guard<std::mutex> lock(g_service);
 SupportLog_Event("apex.backend_start",3);
 if(g_thread)return g_running.load();
 g_stop.store(false);g_wake=CreateEventW(nullptr,FALSE,FALSE,nullptr);
 if(!g_wake)return false;
 g_running.store(true);unsigned id=0;
 g_thread=reinterpret_cast<HANDLE>(_beginthreadex(nullptr,0,Worker,nullptr,0,&id));
 if(!g_thread){g_running.store(false);CloseHandle(g_wake);g_wake=nullptr;return false;}
 return true;
}
halljoy::lifecycle::StopResult Stop(halljoy::lifecycle::GenerationId generation) {
 std::lock_guard<std::mutex> lock(g_service);g_stop.store(true);
 if(!g_thread){Clear();return NativeAnalogBackendStopJoined(generation);}
 SetEvent(g_wake);const auto wait=WaitForSingleObject(g_thread,3000);
 if(wait!=WAIT_OBJECT_0)return NativeAnalogBackendStopFailed(generation,
  halljoy::lifecycle::LifecycleErrorCode::StopTimedOut,wait==WAIT_TIMEOUT?WAIT_TIMEOUT:GetLastError());
 CloseHandle(g_thread);g_thread=nullptr;CloseHandle(g_wake);g_wake=nullptr;
 Clear();return NativeAnalogBackendStopJoined(generation);
}
void Notify(){std::lock_guard<std::mutex> lock(g_service);if(g_wake)SetEvent(g_wake);}
bool Present(){return g_present.load();}
bool Connected(){return g_connected.load();}
const halljoy::physical_analog::Publication& ActiveValues(){
 return g_pid.load()==tg::kPid && g_gen3RemapReady.load() &&
        halljoy::native_layout::UsesRemapping(g_layoutToken.load())?g_assigned[g_assignedIndex.load()]:g_values;
}
bool Owns(std::uint16_t hid){return Connected() && ActiveValues().Owns(hid);}
float GetDepth(std::uint16_t hid){return Owns(hid)?ActiveValues().ReadDepth(hid,GetTickCount64(),kHold).value:0.0f;}
std::uint16_t Get(std::uint16_t hid){return Owns(hid)?ActiveValues().Read(hid,GetTickCount64(),kHold).milli:0;}
void Telemetry(NativeAnalogBackendTelemetry* out) {
 if(!out)return;*out={};
 out->present=Present();out->connected=Connected();
 out->accessBusy=out->present && !out->connected && g_busy.load();
 out->vendorId=tp::kVid;out->productId=static_cast<std::uint16_t>(g_pid.load());out->nominalRawLevels=0;
 out->mappedKeys=Connected()?g_mapped.load():0;out->outputReportBytes=65;out->inputReportBytes=g_bytes.load();
 out->usagePage=static_cast<std::uint16_t>(g_page.load());out->usage=static_cast<std::uint16_t>(g_usage.load());
 const auto now=GetTickCount64(),last=g_last.load();
 if(Connected())out->activeKeys=g_values.Active(now);
 out->successfulUpdates=g_ok.load();out->failedUpdates=g_bad.load();
 out->lastUpdateAgeMs=last && now>=last?static_cast<std::uint32_t>(std::min<std::uint64_t>(0xffffffff,now-last)):0;
 wcscpy_s(out->deviceName,tp::ModelName(out->productId));
 out->maximumIntervalUs=g_maxIntervalUs.load();
 out->averageIntervalUs=g_averageIntervalUs.load();
 out->updateHz10=out->averageIntervalUs?10000000u/out->averageIntervalUs:0;
 if(Connected() && (out->productId==tg::kPid || tp::IsMiniWireless(out->productId)))out->verifiedLayoutToken=g_layoutToken.load();
 // The original full-size Apex Pro uses its fixed official GG layout.
 if(Connected() && out->productId==tp::kPid)
  out->verifiedLayoutToken=halljoy::layout_identity::Token("steelseries-apex","APEXPRO-1038-1610");
 wcscpy_s(out->status,out->productId==mp::kReceiverPid?
                              (Connected()?UiText(L"Apex Pro Mini Wireless: 2.4 GHz analog sensors connected"):
                                           UiText(L"Apex Pro Mini Wireless: waiting for 2.4 GHz firmware 3.24.1 and live sensors")):
                              Connected()?UiText(L"Apex Pro: analog sensors connected"):
                              out->productId==mp::kPid?UiText(L"Apex Pro Mini Wireless: waiting for USB firmware 3.24.1 and live sensors"):
                              out->productId==tg::kPid?UiText(L"Apex Pro TKL Gen 3: waiting for reviewed firmware 1.19.7 and live sensors"):
                              UiText(L"Apex Pro: waiting for firmware 4.16.8 and calibrated sensor data"));
}
}

int SteelSeriesApex_TestMini() {
    enum class Scenario { Ansi, Region, UnknownLayout, SparseCalibration, OutsideAnsiSlots, LayoutTimeout, LateLayout,
                          NordicFirmware, StmFirmware, Transport, LayoutDisconnected, UnsynchronizedLayout,
                          CalibrationReply, SensorReply, NoCalibration };
    const auto knownToken = halljoy::layout_identity::Token("steelseries-apex", mp::kAnsiProduct);
    if (!knownToken || !halljoy::layout_identity::Match(knownToken) ||
        halljoy::layout_identity::Token("steelseries-apex", "APEXPROMINIWIRELESS-1038-1624-ANSI") ||
        halljoy::layout_identity::Token("steelseries-apex", "APEXPROMINIWIRELESS-1038-1626-ISO"))
        return 1;
    HIDP_CAPS caps{};
    caps.UsagePage = 0xffc0;
    caps.Usage = 1;
    caps.InputReportByteLength = 65;
    caps.OutputReportByteLength = 65;
    caps.FeatureReportByteLength = 642;
    if (!tp::SupportedIdentity(tp::kVid, mp::kPid) || !AcceptCollection(mp::kPid, caps)) return 2;
    if (tp::SupportedIdentity(tp::kVid, 0x1627) || tp::SupportedIdentity(0x3151, mp::kPid) ||
        mp::ReadOnlyRequest(mp::ReceiverVersionRequest()) ||
        mp::ReadOnlyRequest(mp::StmVersionRequest(mp::Transport::Radio))) return 3;
    caps.UsagePage = 0xffc1;
    if (AcceptCollection(mp::kPid, caps)) return 4;
    caps.UsagePage = 0xffc0;
    caps.FeatureReportByteLength = 643;
    if (AcceptCollection(mp::kPid, caps)) return 5;
    if (mp::ReadOnlyRequest(mp::StmPage(0x20, 0, 1)) ||
        mp::ReadOnlyRequest(mp::StmPage(0xa2, 0, 33)) ||
        mp::ReadOnlyRequest(mp::StmPage(0xb1, 64, 6))) return 6;

    for (const auto scenario : {Scenario::Ansi, Scenario::Region, Scenario::UnknownLayout,
                                Scenario::SparseCalibration, Scenario::OutsideAnsiSlots, Scenario::LayoutTimeout,
                                Scenario::LateLayout, Scenario::NordicFirmware, Scenario::StmFirmware,
                                Scenario::Transport, Scenario::LayoutDisconnected, Scenario::UnsynchronizedLayout,
                                Scenario::CalibrationReply, Scenario::SensorReply, Scenario::NoCalibration}) {
        mp::Session session;
        halljoy::physical_analog::Publication values;
        bool invalidCommand = false;
        unsigned step = 0, analogRequests = 0, frame = 0;
        auto exchange = [&](const tp::Report& request, tp::Report& reply, bool layoutMayBePending=false) {
            reply.fill(0);
            ++step;
            const bool layoutTimedOut = scenario == Scenario::LayoutTimeout || scenario == Scenario::LateLayout ||
                                        scenario == Scenario::UnsynchronizedLayout;
            if (!mp::ReadOnlyRequest(request) || (layoutMayBePending != (layoutTimedOut && step == 4))) {
                invalidCommand = true;
                return ExchangeResult::Failed;
            }
            const auto put = [&](unsigned index, unsigned value) {
                reply[index] = static_cast<unsigned char>(value & 0xff);
                reply[index + 1] = static_cast<unsigned char>(value >> 8);
            };
            if (request == mp::NordicVersionRequest() || request == mp::StmVersionRequest()) {
                if (scenario == Scenario::Transport) return ExchangeResult::Failed;
                const bool unexpected = (scenario == Scenario::NordicFirmware && step == 1) ||
                                        (scenario == Scenario::StmFirmware && step == 2);
                std::memcpy(reply.data() + 1, unexpected ? "3.24.0" : "3.24.1", 7);
                return ExchangeResult::Received;
            }
            if (request == mp::LayoutRequest()) {
                if (scenario == Scenario::LayoutDisconnected) return ExchangeResult::Failed;
                if (layoutTimedOut) return ExchangeResult::ReadTimeout;
                if (scenario == Scenario::UnknownLayout) reply[1] = 0xff;
                if (scenario == Scenario::Region) reply[5] = 0xff;
                return ExchangeResult::Received;
            }
            const unsigned count = request[3], offset = request[4];
            if (request[2] == 0xb1) {
                if (layoutMayBePending && scenario == Scenario::UnsynchronizedLayout)
                    return ExchangeResult::ReadTimeout;
                if (layoutMayBePending && scenario == Scenario::LateLayout && !mp::IsLateLayoutReply(reply))
                    return ExchangeResult::Failed;
                reply[1] = 0xb1;
                reply[2] = static_cast<unsigned char>(count);
                reply[3] = static_cast<unsigned char>(offset);
                if (scenario == Scenario::CalibrationReply) ++reply[3];
                if (layoutMayBePending && mp::IsLateLayoutReply(reply)) return ExchangeResult::Failed;
                if (scenario == Scenario::NoCalibration) {
                    reply[4] = 7;
                    return ExchangeResult::Received;
                }
                for (unsigned i = 0; i < count; ++i) {
                    if (scenario == Scenario::SparseCalibration && offset + i == 1) continue;
                    put(5 + 4 * i, 700);
                    put(7 + 4 * i, 3200);
                }
                return ExchangeResult::Received;
            }
            ++analogRequests;
            for (unsigned i = 0; i < count; ++i) {
                const auto slot = offset + i;
                unsigned sample = 700;
                if (frame == 1 && slot == 16) sample = 1700;
                if (frame == 1 && slot == 29) sample = 2700;
                if (scenario == Scenario::OutsideAnsiSlots && !mp::kAnsiMap[slot]) sample = 65535;
                if (scenario == Scenario::SensorReply && slot == 29) sample = 65535;
                put(1 + 2 * i, sample);
            }
            return ExchangeResult::Received;
        };
#if defined(HALLJOY_RUST_MAPPING)
        // Exercise the same ABI and publication used by the shipped worker,
        // then compare its request count with the original protocol fixture.
        Clear();
        g_stop.store(false);
        unsigned claims = 0;
        bool outputs = true;
        const auto live = RunApexSession(mp::kPid, [&](const tp::Report& tx, tp::Report& rx, unsigned filter) {
            if (tx[2] == 0xa2 && tx[4] == 0) {
                frame = analogRequests / 3;
                if (frame) {
                    const auto w = frame == 2 ? 400 : 0;
                    const auto second = frame == 2 ? 800 : 0;
                    outputs = outputs && g_connected.load() && g_values.Read(26, 1).milli == w &&
                              g_values.Read(4, 1).milli == second;
                }
                if (frame == 3) {
                    g_stop.store(true);
                    return ExchangeResult::Failed;
                }
            }
            return exchange(tx, rx, filter == 2);
        }, [&] { ++claims; return true; }, [] { return std::uint64_t{1}; });
        const auto liveRequests = step;
        const auto liveMapped = g_mapped.load();
        const bool liveConnected = g_connected.load();
        const bool liveToken = g_layoutToken.load() != 0;
        const bool expectedRetry = false;
        const bool interrupted = false;
        if (!outputs || invalidCommand || claims != unsigned(liveConnected) ||
            (live == MiniResult::RetryRadio) != expectedRetry ||
            (live == MiniResult::Stopped) != g_stop.load() ||
            (interrupted && (!liveConnected || g_values.Read(26, 1).milli != 400 ||
                             g_values.Read(228, 1).milli != 800))) return 30;
        Clear();
        g_stop.store(false);
        step = analogRequests = frame = 0;
#endif
        const auto result = session.Start(exchange);
        if (invalidCommand) return 7;
#if defined(HALLJOY_RUST_MAPPING)
        if (liveConnected != static_cast<bool>(result) || (!result && liveRequests != step) ||
            (result && (liveMapped != session.Mapped() || liveToken != session.Ansi()))) return 31;
#endif
        switch (scenario) {
        case Scenario::NordicFirmware:
            if (result.error != mp::Error::Firmware || result.stage != mp::Stage::NordicVersion ||
                step != 1 || analogRequests) return 8;
            continue;
        case Scenario::StmFirmware:
            if (result.error != mp::Error::Firmware || result.stage != mp::Stage::StmVersion ||
                step != 2 || analogRequests) return 9;
            continue;
        case Scenario::Transport:
            if (result.error != mp::Error::Transport || step != 1 || analogRequests) return 10;
            continue;
        case Scenario::LayoutDisconnected:
            if (result.error != mp::Error::Transport || result.stage != mp::Stage::Layout ||
                step != 3 || analogRequests) return 19;
            continue;
        case Scenario::UnsynchronizedLayout:
            if (result.error != mp::Error::Transport || result.stage != mp::Stage::Calibration ||
                step != 4 || analogRequests) return 20;
            continue;
        case Scenario::CalibrationReply:
            if (result.error != mp::Error::CalibrationEnvelope || result.envelope != 8 || analogRequests) return 11;
            continue;
        case Scenario::SensorReply:
            if (result.error != mp::Error::SensorEnvelope || result.envelope != 2 || analogRequests != 1) return 12;
            continue;
        case Scenario::NoCalibration:
            if (result.error != mp::Error::NoCalibration || analogRequests != 3) return 13;
            continue;
        default:
            break;
        }
        const bool ansi = scenario != Scenario::UnknownLayout && scenario != Scenario::LayoutTimeout &&
                          scenario != Scenario::LateLayout;
        const unsigned mapped = ansi ? (scenario == Scenario::SparseCalibration ? 60 : 61) : 54;
        if (!result || analogRequests != 3 || session.Ansi() != ansi || session.Mapped() != mapped)
            return 14;
        session.Bind(values);
        std::uint64_t releases = 0;
        if (session.Publish(values, 1, releases) != 0 || values.Read(26, 1).milli ||
            !values.Read(26, 1).fresh || values.Owns(49) != ansi) return 15;
        frame = 1;
        if (!session.ReadFrame(exchange) || session.Publish(values, 2, releases) != 2 ||
            values.Read(26, 2).milli != 400 || values.Read(4, 2).milli != 800) return 16;
        frame = 2;
        if (!session.ReadFrame(exchange) || session.Publish(values, 3, releases) != 0 ||
            releases != 2 || values.Read(26, 3).milli || values.Read(4, 3).milli) return 17;
        values.Clear();
        if (values.Owns(26) || values.Owns(4) || values.Read(4, 3).fresh || invalidCommand) return 18;
    }
    std::puts("APEX_MINI_USB_SELF_TEST=PASS scenarios=7 negatives=10 physical_channels=61 layout_fallback=1 "
              "proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0");
    return 0;
}

int SteelSeriesApex_TestMiniRadio() {
    constexpr auto radio = mp::Transport::Radio;
    const auto token = halljoy::layout_identity::Token("steelseries-apex", mp::kAnsiProduct);
    if (!token || !halljoy::layout_identity::Match(token)) return 1;
    if (!tp::SupportedIdentity(tp::kVid, mp::kReceiverPid) ||
        tp::SupportedIdentity(0x3151, mp::kReceiverPid) || tp::SupportedIdentity(tp::kVid, 0x1627))
        return 2;
    HIDP_CAPS caps{};
    caps.UsagePage=0xffc0; caps.Usage=1;
    caps.InputReportByteLength=caps.OutputReportByteLength=65;
    caps.FeatureReportByteLength=642;
    if (!AcceptCollection(mp::kReceiverPid, caps)) return 3;
    caps.UsagePage=0xffc1;
    if (AcceptCollection(mp::kReceiverPid, caps)) return 4;
    caps.UsagePage=0xffc0; caps.FeatureReportByteLength=643;
    if (AcceptCollection(mp::kReceiverPid, caps)) return 5;
    if (mp::ReadOnlyRequest(mp::StmPage(0xa2, 0, 32), radio) ||
        mp::ReadOnlyRequest(mp::StmPage(0x20, 0, 1, radio), radio) ||
        mp::ReadOnlyRequest(mp::StmPage(0xa2, 0, 33, radio), radio)) return 6;

    enum class Scenario {
        Ansi, KeycapRegion, UnknownLayout, SparseCalibration,
        ReceiverFirmware, NordicFirmware, StmFirmware, Offline, BusyLive, LayoutTimeout,
        InvalidCalibrationReply, InvalidSensorReply, NoCalibration,
    };
    for (const auto scenario : {Scenario::Ansi, Scenario::KeycapRegion, Scenario::UnknownLayout,
                                Scenario::SparseCalibration, Scenario::ReceiverFirmware,
                                Scenario::NordicFirmware, Scenario::StmFirmware, Scenario::Offline,
                                Scenario::BusyLive, Scenario::LayoutTimeout, Scenario::InvalidCalibrationReply,
                                Scenario::InvalidSensorReply, Scenario::NoCalibration}) {
        mp::Session session(radio);
        halljoy::physical_analog::Publication values;
        unsigned step = 0, analog = 0, sweep = 0;
        bool invalidRequest = false;
        auto exchange = [&](const tp::Report& request, tp::Report& reply, bool lateLayout=false) {
            ++step;
            reply.fill(0);
            unsigned selector = step==1 ? 0x90 : step==2 ? 0xd0 : step==4 ? 0xf4 : 0x45;
            const bool prefix = request[1]==selector &&
                (step<=4 || request[2]==(step<=9 ? 0xb1 : 0xa2));
            if (!prefix || lateLayout || !mp::ReadOnlyRequest(request, radio)) {
                invalidRequest = true;
                return ExchangeResult::Failed;
            }
            const auto put = [&](unsigned index, unsigned value) {
                reply[index] = static_cast<unsigned char>(value);
                reply[index+1] = static_cast<unsigned char>(value >> 8);
            };
            if (step <= 3) {
                if (step==2 && scenario==Scenario::Offline) {
                    put(1,0x0f40);
                    return ExchangeResult::Received;
                }
                const bool foreign = (step==1 && scenario==Scenario::ReceiverFirmware) ||
                                     (step==2 && scenario==Scenario::NordicFirmware) ||
                                     (step==3 && scenario==Scenario::StmFirmware);
                std::memcpy(reply.data()+1,foreign ? "3.24.0" : "3.24.1",7);
            } else if (step == 4) {
                if (scenario==Scenario::LayoutTimeout) return ExchangeResult::ReadTimeout;
                if (scenario==Scenario::KeycapRegion) reply[5]=1;
                if (scenario==Scenario::UnknownLayout) reply[1]=1;
            } else if (request[2]==0xb1) {
                const unsigned count=request[3],offset=request[4];
                reply[1]=0xb1;
                reply[2]=request[3];
                reply[3]=request[4];
                if (scenario==Scenario::InvalidCalibrationReply) ++reply[3];
                if (scenario==Scenario::NoCalibration) {
                    reply[4]=7;
                    return ExchangeResult::Received;
                }
                for (unsigned i=0;i<count;++i) {
                    if (scenario==Scenario::SparseCalibration && offset+i==1) continue;
                    put(5+4*i,700); put(7+4*i,3200);
                }
            } else {
                ++analog;
                const unsigned count=request[3],offset=request[4];
                if (sweep==2 && scenario==Scenario::BusyLive && offset==32) {
                    // All padding looks like plausible ADC data in this fixture.
                    put(1,0x0a40);
                    return ExchangeResult::Received;
                }
                for (unsigned i=0;i<count;++i) {
                    const auto slot=offset+i;
                    unsigned sample=700;
                    if (sweep==1 && slot==16) sample=1700;
                    if ((sweep==1 || sweep==2) && slot==66) sample=2700;
                    if (scenario==Scenario::InvalidSensorReply && slot==16) sample=65535;
                    put(1+2*i,sample);
                }
            }
            return ExchangeResult::Received;
        };
#if defined(HALLJOY_RUST_MAPPING)
        // Exercise the same ABI and publication used by the shipped worker,
        // then compare its request count with the original protocol fixture.
        Clear();
        g_stop.store(false);
        unsigned claims = 0;
        bool outputs = true;
        const auto live = RunApexSession(mp::kReceiverPid, [&](const tp::Report& tx, tp::Report& rx, unsigned filter) {
            if (tx[2] == 0xa2 && tx[4] == 0) {
                sweep = analog / 3;
                if (sweep) {
                    const auto w = sweep == 2 ? 400 : 0;
                    const auto second = (sweep == 2 || sweep == 3) ? 800 : 0;
                    outputs = outputs && g_connected.load() && g_values.Read(26, 1).milli == w &&
                              g_values.Read(228, 1).milli == second;
                }
                if (sweep == 4) {
                    g_stop.store(true);
                    return ExchangeResult::Failed;
                }
            }
            return exchange(tx, rx, filter == 2);
        }, [&] { ++claims; return true; }, [] { return std::uint64_t{1}; });
        const auto liveRequests = step;
        const auto liveMapped = g_mapped.load();
        const bool liveConnected = g_connected.load();
        const bool liveToken = g_layoutToken.load() != 0;
        const bool expectedRetry = scenario == Scenario::LayoutTimeout || scenario == Scenario::Offline || scenario == Scenario::BusyLive;
        const bool interrupted = scenario == Scenario::BusyLive;
        if (!outputs || invalidRequest || claims != unsigned(liveConnected) ||
            (live == MiniResult::RetryRadio) != expectedRetry ||
            (live == MiniResult::Stopped) != g_stop.load() ||
            (interrupted && (!liveConnected || g_values.Read(26, 1).milli != 400 ||
                             g_values.Read(228, 1).milli != 800))) return 30;
        Clear();
        g_stop.store(false);
        step = analog = sweep = 0;
#endif
        const auto result = session.Start(exchange);
        if (invalidRequest) return 7;
#if defined(HALLJOY_RUST_MAPPING)
        if (liveConnected != static_cast<bool>(result) || (!result && liveRequests != step) ||
            (result && (liveMapped != session.Mapped() || liveToken != session.Ansi()))) return 31;
#endif
        switch (scenario) {
        case Scenario::ReceiverFirmware:
            if (step!=1 || analog || result.stage!=mp::Stage::ReceiverVersion || result.error!=mp::Error::Firmware) return 8;
            continue;
        case Scenario::NordicFirmware:
            if (step!=2 || analog || result.stage!=mp::Stage::NordicVersion || result.error!=mp::Error::Firmware) return 9;
            continue;
        case Scenario::StmFirmware:
            if (step!=3 || analog || result.stage!=mp::Stage::StmVersion || result.error!=mp::Error::Firmware) return 10;
            continue;
        case Scenario::Offline:
            if (step!=2 || analog || result.error!=mp::Error::ReceiverStatus || result.envelope!=15) return 11;
            continue;
        case Scenario::LayoutTimeout:
            if (step!=4 || analog || result.stage!=mp::Stage::Layout || result.error!=mp::Error::Timeout) return 12;
            continue;
        case Scenario::InvalidCalibrationReply:
            if (step!=5 || analog || result.error!=mp::Error::CalibrationEnvelope || result.envelope!=8) return 13;
            continue;
        case Scenario::InvalidSensorReply:
            if (analog!=1 || result.error!=mp::Error::SensorEnvelope || result.envelope!=2) return 14;
            continue;
        case Scenario::NoCalibration:
            if (analog!=3 || result.error!=mp::Error::NoCalibration) return 15;
            continue;
        default:
            break;
        }
        const bool ansi=scenario!=Scenario::UnknownLayout;
        if (!result || analog!=3 || session.Ansi()!=ansi ||
            session.Mapped()!=(ansi ? (scenario==Scenario::SparseCalibration ? 60u : 61u) : 54u))
            return 16;
        session.Bind(values);
        std::uint64_t releases=0;
        if (session.Publish(values,1,releases) || !values.Read(26,1).fresh) return 17;
        sweep=1;
        if (!session.ReadFrame(exchange) || session.Publish(values,2,releases)!=2 ||
            values.Read(26,2).milli!=400 || values.Read(228,2).milli!=800) return 18;
        sweep=2;
        if (scenario==Scenario::BusyLive) {
            const auto failed=session.ReadFrame(exchange);
            if (failed.error!=mp::Error::ReceiverStatus || failed.stage!=mp::Stage::Live ||
                failed.page!=32 || analog!=8 || failed.envelope!=10) return 19;
            // An incomplete matrix cannot replace the previously complete one.
            if (session.Publish(values,3,releases)!=2 || releases) return 20;
        } else {
            if (!session.ReadFrame(exchange) || session.Publish(values,3,releases)!=1 ||
                releases!=1 || values.Read(26,3).milli || values.Read(228,3).milli!=800) return 21;
            sweep=3;
            if (!session.ReadFrame(exchange) || session.Publish(values,4,releases) || releases!=2) return 22;
        }
        values.Clear();
        if (values.Read(26,4).fresh || values.Read(228,4).fresh || invalidRequest) return 23;
    }
    std::puts("APEX_MINI_RADIO_SELF_TEST=PASS scenarios=4 negatives=11 physical_channels=61 layout_auto=1 "
              "proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 hardware_opened=0");
    return 0;
}

#include "steelseries_apex_gen3_self_test.h"

const NativeAnalogBackendDescriptor& SteelSeriesApex_GetNativeBackendDescriptor() {
 static const NativeAnalogBackendDescriptor d{kNativeAnalogBackendAbiVersion,sizeof(NativeAnalogBackendDescriptor),
 "steelseries_apex",L"SteelSeries Apex Pro",NativeAnalogProtocol::SteelSeriesApex,
 NativeAnalogStartPhase::BeforeUap,NativeAnalogBackendFlag_PolledTransport|NativeAnalogBackendFlag_ReadOnlyProbe,
 &Prepare,&Start,&Stop,&Notify,&Present,&Connected,&Owns,&Get,&Telemetry, nullptr, +[](halljoy::observation::Sink sink) { ActiveValues().Observations(sink); }, nullptr, &GetDepth};
 return d;
}
