#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <string_view>

namespace halljoy::nuphy_gamepad {
struct Model {
    std::uint16_t pid;
    std::wstring_view hardwareId;
    std::wstring_view busName;
    bool xinput;
};

// Alternate wired identities and controller interfaces in the reviewed stock firmware.
inline constexpr unsigned VendorId=0x19f5;
inline constexpr std::array Models{
    Model{0x6113,L"VID_19F5&PID_6113&",L"NUPHY HALO65 HE",false},
    Model{0x6135,L"VID_19F5&PID_6135&",L"NUPHY BH65",false},
    Model{0xfe71,L"VID_19F5&PID_FE71&",L"NUPHY FIELD75 HE",false},
    Model{0x6139,L"VID_19F5&PID_6139&",L"NUPHY WH80",true},
};
using Mask=std::uint32_t;
inline constexpr Mask Bit(std::size_t index) noexcept {return 1u<<index;}
inline constexpr std::size_t Index(unsigned vendor,unsigned product) noexcept {
    if(vendor==VendorId)
        for(std::size_t i=0;i<Models.size();++i)
            if(Models[i].pid==product) return i;
    return Models.size();
}
inline constexpr bool Interface(std::wstring_view id,std::wstring_view mi) noexcept {
    const auto at=id.find(mi);
    const auto end=at+mi.size();
    return at!=std::wstring_view::npos && (end==id.size() || id[end]==L'&' || id[end]==L'#');
}
inline constexpr bool GamepadInterface(const Model& model,std::wstring_view id) noexcept {
    return id.starts_with(model.hardwareId) && Interface(id,L"&MI_00");
}
inline constexpr bool HidUsage(std::wstring_view id) noexcept {
    return id==L"HID_DEVICE_UP:0001_U:0005";
}
inline constexpr bool XinputCompatibleId(const Model& model,std::wstring_view id) noexcept {
    return model.xinput && id==L"USB\\CLASS_FF&SUBCLASS_5D&PROT_01";
}
inline constexpr bool KeyboardInterface(const Model& model,std::wstring_view rawPath) noexcept {
    return rawPath.find(model.hardwareId)!=std::wstring_view::npos &&
        (Interface(rawPath,L"&MI_01") || Interface(rawPath,L"&MI_03"));
}
inline constexpr bool MissingTravel(bool hasSource,bool sawTravel,bool pressedWhileWaiting) noexcept {
    return !sawTravel && (!hasSource || pressedWhileWaiting);
}
}
