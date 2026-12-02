#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <devpropdef.h>
#include <cfgmgr32.h>
#include "native_layout_devices.h"
#include "nuphy_gamepad_mode.h"
#include "keyboard_support_status.h"
#include "unsupported_keyboard_catalog.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <cstring>
#include <cwchar>
#include <mutex>
#include <vector>
namespace {
std::atomic<std::uint64_t> topology{0};
// The UI timer and its Raw Input handler share this observation.
thread_local std::uint64_t nuphyModeEpoch=UINT64_MAX;
thread_local std::array<std::uint64_t,halljoy::nuphy_gamepad::Models.size()> nuphyKeyAt{};
thread_local halljoy::nuphy_gamepad::Mask nuphyAwaitingKey=0;
// Windows SDK DEVPKEY_Device_ContainerId; never serialized or logged.
constexpr DEVPROPKEY containerKey{{0x8c7ed206,0x3f8a,0x4827,{0xb3,0xab,0xae,0x9e,0x1f,0xae,0xfc,0x6c}},2};
int Enumerate(const std::vector<std::uint32_t>& identities) {
    if (identities.empty()) return 0;
    GUID hid{};HidD_GetHidGuid(&hid);
    const auto handle=SetupDiGetClassDevsW(&hid,nullptr,nullptr,DIGCF_PRESENT|DIGCF_DEVICEINTERFACE);
    if(handle==INVALID_HANDLE_VALUE) return -2;
    struct Guard { HDEVINFO handle; ~Guard(){SetupDiDestroyDeviceInfoList(handle);} } guard{handle};
    halljoy::layout_devices::Containers containers;
    bool complete=false;
    for(DWORD i=0;i<512;++i) {
        SP_DEVINFO_DATA device{};device.cbSize=sizeof(device);
        if(!SetupDiEnumDeviceInfo(handle,i,&device)) {
            complete=GetLastError()==ERROR_NO_MORE_ITEMS;break;
        }
        wchar_t ids[2048]{};DWORD type=0;
        if(!SetupDiGetDeviceRegistryPropertyW(handle,&device,SPDRP_HARDWAREID,&type,
            reinterpret_cast<BYTE*>(ids),sizeof(ids)-sizeof(wchar_t),nullptr)) {containers.Missing();continue;}
        _wcsupr_s(ids);
        const auto vid=wcsstr(ids,L"VID_"),pid=wcsstr(ids,L"PID_");
        if(!vid || !pid) continue;
        const auto identity=std::uint32_t((wcstoul(vid+4,nullptr,16)&0xffff)<<16)|(wcstoul(pid+4,nullptr,16)&0xffff);
        if(std::find(identities.begin(),identities.end(),identity)==identities.end()) continue;
        GUID container{};DEVPROPTYPE propertyType=0;
        if(!SetupDiGetDevicePropertyW(handle,&device,&containerKey,&propertyType,
            reinterpret_cast<BYTE*>(&container),sizeof(container),nullptr,0) || propertyType!=DEVPROP_TYPE_GUID) {
            containers.Missing();continue;
        }
        std::array<unsigned char,16> bytes{};std::memcpy(bytes.data(),&container,16);
        containers.Add(bytes);
        // Two matching containers already prove ambiguity, even if others fail.
        if(containers.Result(false)>1) return 2;
    }
    return containers.Result(complete);
}
struct State {
    std::mutex mutex;
    std::vector<std::uint32_t> identities;
    std::uint64_t epoch=0,generation=0,nextScan=0;
    bool running=false;
    int result=-1;
    PTP_WORK work=CreateThreadpoolWork(&Run,this,nullptr);
    ~State(){if(work){WaitForThreadpoolWorkCallbacks(work,FALSE);CloseThreadpoolWork(work);}}
    static void CALLBACK Run(PTP_CALLBACK_INSTANCE,void* context,PTP_WORK) noexcept {
        auto& state=*static_cast<State*>(context);
        for(;;) {
            std::vector<std::uint32_t> ids;std::uint64_t version=0;
            int value=-2;
            try {
                {std::lock_guard<std::mutex> lock(state.mutex);version=state.generation;ids=state.identities;}
                value=Enumerate(ids);
            } catch(...) { value=-2; }
            std::lock_guard<std::mutex> lock(state.mutex);
            if(version!=state.generation) continue;
            state.result=value;state.running=false;return;
        }
    }
};
}
void NativeLayoutDevices_Invalidate() noexcept {topology.fetch_add(1,std::memory_order_release);}
int NativeLayoutDevices_Query(const std::uint32_t* identities,std::size_t count) {
    static State state;
    if(count>16 || (count && !identities)) return -2;
    std::vector<std::uint32_t> ids;
    if(count) ids.assign(identities,identities+count);
    std::sort(ids.begin(),ids.end());ids.erase(std::unique(ids.begin(),ids.end()),ids.end());
    std::lock_guard<std::mutex> lock(state.mutex);
    const auto epoch=topology.load(std::memory_order_acquire),now=GetTickCount64();
    if(ids!=state.identities || epoch!=state.epoch) {
        state.identities=std::move(ids);state.epoch=epoch;++state.generation;state.result=-1;state.nextScan=0;
    }
    if(state.identities.empty()) return 0;
    if(!state.work) return -2;
    if(!state.running && now>=state.nextScan) {
        state.running=true;state.nextScan=now+1000;SubmitThreadpoolWork(state.work);
    }
    return state.result;
}

namespace {
using namespace halljoy::nuphy_gamepad;
struct NuPhyParent {
    DEVINST instance;
    std::size_t modelIndex;
};

Mask MatchGamepadParent(DEVINST instance,const std::vector<NuPhyParent>& parents) noexcept {
    DEVINST parent=0;
    for(unsigned depth=0;depth<4 && CM_Get_Parent(&parent,instance,0)==CR_SUCCESS;++depth) {
        for(const auto& item:parents)
            if(item.instance==parent) return Bit(item.modelIndex);
        instance=parent;
    }
    return 0;
}

template<class Matches>
bool HasRegistryId(HDEVINFO devices,SP_DEVINFO_DATA& device,DWORD property,Matches matches) {
    wchar_t ids[1024]{};DWORD type=0;
    if(!SetupDiGetDeviceRegistryPropertyW(devices,&device,property,&type,
        reinterpret_cast<BYTE*>(ids),sizeof(ids)-2*sizeof(wchar_t),nullptr) || type!=REG_MULTI_SZ) return false;
    for(auto id=ids;*id;id+=wcslen(id)+1) {
        _wcsupr_s(id,wcslen(id)+1);
        if(matches(id)) return true;
    }
    return false;
}

Mask FindNuPhyHidGamepads(const std::vector<NuPhyParent>& keyboards) {
    const auto handle=SetupDiGetClassDevsW(nullptr,L"HID",nullptr,DIGCF_PRESENT|DIGCF_ALLCLASSES);
    if(handle==INVALID_HANDLE_VALUE) return 0;
    struct Guard {HDEVINFO h;~Guard(){SetupDiDestroyDeviceInfoList(h);}} guard{handle};
    Mask modes=0;
    for(DWORD i=0;i<512;++i) {
        SP_DEVINFO_DATA device{};device.cbSize=sizeof(device);
        if(!SetupDiEnumDeviceInfo(handle,i,&device)) break;
        bool gamepadInterface=false, gamepadUsage=false;
        HasRegistryId(handle,device,SPDRP_HARDWAREID,[&](std::wstring_view id) {
            if(id.starts_with(L"HID\\")) {
                for(const auto& model:Models)
                    gamepadInterface |= GamepadInterface(model,id.substr(4));
            }
            gamepadUsage |= HidUsage(id);
            return gamepadInterface && gamepadUsage;
        });
        if(gamepadInterface && gamepadUsage)
            modes |= MatchGamepadParent(device.DevInst,keyboards);
    }
    return modes;
}

struct FrozenScan {
    std::uint64_t mask=0;
    unsigned unsupported=0;
    Mask nuphyGamepads=0;
    Mask nuphyUnambiguous=0;
};
FrozenScan EnumerateFrozen() {
    // Read Windows USB metadata only; no device handles or protocol requests.
    constexpr DEVPROPKEY busDescription{{0x540b947e,0x8b40,0x45bc,{0xa8,0xa2,0x6a,0x0b,0x89,0x4c,0xbd,0xa2}},4};
    const auto handle=SetupDiGetClassDevsW(nullptr,L"USB",nullptr,DIGCF_PRESENT|DIGCF_ALLCLASSES);
    if(handle==INVALID_HANDLE_VALUE) return {};
    struct Guard {HDEVINFO h;~Guard(){SetupDiDestroyDeviceInfoList(h);}} guard{handle};
    FrozenScan scan;
    std::vector<NuPhyParent> nuphyParents;
    std::vector<DEVINST> nuphyXinput;
    std::array<unsigned,Models.size()> nuphyCounts{};
    for(DWORD i=0;i<512;++i) {
        SP_DEVINFO_DATA device{};device.cbSize=sizeof(device);
        if(!SetupDiEnumDeviceInfo(handle,i,&device)) break;
        wchar_t ids[2048]{};DWORD type=0;
        if(!SetupDiGetDeviceRegistryPropertyW(handle,&device,SPDRP_HARDWAREID,&type,
            reinterpret_cast<BYTE*>(ids),sizeof(ids)-sizeof(wchar_t),nullptr)) continue;
        _wcsupr_s(ids);
        const auto vid=wcsstr(ids,L"VID_"),pid=wcsstr(ids,L"PID_");
        if(!vid || !pid) continue;
        wchar_t name[256]{};DEVPROPTYPE propertyType=0;
        SetupDiGetDevicePropertyW(handle,&device,&busDescription,&propertyType,
            reinterpret_cast<BYTE*>(name),sizeof(name)-sizeof(wchar_t),nullptr,0);
        if(propertyType!=DEVPROP_TYPE_STRING) name[0]=0;
        _wcsupr_s(name);
        const unsigned vendor=wcstoul(vid+4,nullptr,16)&0xffff,product=wcstoul(pid+4,nullptr,16)&0xffff;
        const auto index=Index(vendor,product);
        if(index<Models.size()) {
            const auto& model=Models[index];
            if(!wcsstr(ids,L"&MI_")) {
                ++nuphyCounts[index];
                if(model.busName==name) nuphyParents.push_back({device.DevInst,index});
            } else if(model.xinput && GamepadInterface(model,vid) &&
                      HasRegistryId(handle,device,SPDRP_COMPATIBLEIDS,[&](std::wstring_view id) {
                          return XinputCompatibleId(model,id);
                      })) {
                nuphyXinput.push_back(device.DevInst);
            }
        }
        scan.mask |= halljoy::keyboard_support::ClassifyFrozen(vendor,product,name);
        if(!scan.unsupported) scan.unsupported=halljoy::keyboard_support::FindUnsupported(vendor,product,name);
    }
    if(!nuphyParents.empty()) {
        scan.nuphyGamepads=FindNuPhyHidGamepads(nuphyParents);
        for(const auto instance:nuphyXinput)
            scan.nuphyGamepads |= MatchGamepadParent(instance,nuphyParents);
        for(std::size_t i=0;i<Models.size();++i)
            if(nuphyCounts[i]==1) scan.nuphyUnambiguous |= scan.nuphyGamepads & Bit(i);
    }
    return scan;
}
struct FrozenInventory {
    std::mutex mutex;
    std::uint64_t epoch=UINT64_MAX;
    FrozenScan scan;
    bool running=false;
    PTP_WORK work=CreateThreadpoolWork(&Run,this,nullptr);
    ~FrozenInventory(){if(work){WaitForThreadpoolWorkCallbacks(work,FALSE);CloseThreadpoolWork(work);}}
    static void CALLBACK Run(PTP_CALLBACK_INSTANCE,void* context,PTP_WORK) noexcept {
        auto& state=*static_cast<FrozenInventory*>(context);
        for(;;) {
            const auto version=topology.load(std::memory_order_acquire);
            FrozenScan result;
            try {result=EnumerateFrozen();} catch(...) {}
            std::lock_guard<std::mutex> lock(state.mutex);
            if(version!=topology.load(std::memory_order_acquire)) continue;
            state.scan=result;state.epoch=version;state.running=false;return;
        }
    }
};
}
static FrozenScan QueryFrozenScan() {
    static FrozenInventory state;
    std::lock_guard<std::mutex> lock(state.mutex);
    if(state.epoch!=topology.load(std::memory_order_acquire) && !state.running && state.work) {
        state.running=true;SubmitThreadpoolWork(state.work);
    }
    auto scan=state.scan;
    if(state.epoch!=topology.load(std::memory_order_acquire)) {
        scan.nuphyGamepads=0;
        scan.nuphyUnambiguous=0;
    }
    return scan;
}
std::uint64_t NativeLayoutDevices_QueryFrozen() { return QueryFrozenScan().mask; }

NativeNuPhyGamepadObservation NativeLayoutDevices_QueryNuPhyGamepads(std::uint64_t nowMs) {
    using namespace halljoy::nuphy_gamepad;
    const auto scan=QueryFrozenScan();
    const auto epoch=topology.load(std::memory_order_acquire);
    if(nuphyModeEpoch!=epoch) {
        nuphyKeyAt.fill(0);
        nuphyModeEpoch=epoch;
    }
    nuphyAwaitingKey=scan.nuphyUnambiguous;
    Mask pressed=0;
    constexpr std::uint64_t publicationGraceMs=500;
    for(std::size_t i=0;i<Models.size();++i) {
        if(!nuphyKeyAt[i]) continue;
        nuphyAwaitingKey &= ~Bit(i);
        if(nowMs>=nuphyKeyAt[i] && nowMs-nuphyKeyAt[i]>=publicationGraceMs)
            pressed |= scan.nuphyUnambiguous & Bit(i);
    }
    return {scan.nuphyGamepads,pressed};
}

void NativeLayoutDevices_ObserveNuPhyKey(std::uintptr_t rawDevice, unsigned hid, std::uint64_t nowMs) noexcept {
    using namespace halljoy::nuphy_gamepad;
    if(!nuphyAwaitingKey || !rawDevice || hid<4 || hid>39 ||
        nuphyModeEpoch!=topology.load(std::memory_order_acquire)) return;
    wchar_t path[512]{}; UINT chars=static_cast<UINT>(std::size(path));
    if(GetRawInputDeviceInfoW(reinterpret_cast<HANDLE>(rawDevice),RIDI_DEVICENAME,path,&chars)==static_cast<UINT>(-1)) return;
    _wcsupr_s(path);
    for(std::size_t i=0;i<Models.size();++i) {
        if((nuphyAwaitingKey & Bit(i)) && KeyboardInterface(Models[i],path)) {
            nuphyKeyAt[i]=nowMs;
            nuphyAwaitingKey &= ~Bit(i);
            return;
        }
    }
}
unsigned NativeLayoutDevices_QueryUnsupported() { return QueryFrozenScan().unsupported; }
