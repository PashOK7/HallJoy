#pragma once

#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>

#include "hid_io_operation.h"
#include "native_analog_routing.h"
#include "physical_analog_state.h"

#include <array>
#include <cwctype>
#include <string>
#include <utility>
#include <vector>

namespace halljoy::rust_hid_stream {
constexpr DWORD kMaxReport = 4096;
using Frame = std::array<std::uint16_t, keycode::kCount>;
using DepthFrame = std::array<float, keycode::kCount>;
using Report = std::array<std::uint8_t, kMaxReport>;

struct Handle {
    HANDLE value;
    explicit Handle(HANDLE handle) : value(handle) {}
    ~Handle() { if (Valid()) CloseHandle(value); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    bool Valid() const { return value && value != INVALID_HANDLE_VALUE; }
    HANDLE Release() { return std::exchange(value, nullptr); }
};

struct Target {
    std::wstring path, productName;
    std::uint16_t vid = 0, pid = 0, page = 0, usage = 0;
    DWORD reportSize = 0;
};

template<typename PathMatch, typename CollectionMatch>
std::vector<Target> Discover(PathMatch matchesPath, CollectionMatch matchesCollection) {
    GUID hid{};
    HidD_GetHidGuid(&hid);
    const auto set = SetupDiGetClassDevsW(&hid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) return {};
    struct Guard { HDEVINFO set; ~Guard() { SetupDiDestroyDeviceInfoList(set); } } guard{set};
    std::vector<Target> result;
    for (DWORD i = 0; i < 512; ++i) {
        SP_DEVICE_INTERFACE_DATA iface{};
        iface.cbSize = sizeof(iface);
        if (!SetupDiEnumDeviceInterfaces(set, nullptr, &hid, i, &iface)) break;
        DWORD needed = 0;
        SetupDiGetDeviceInterfaceDetailW(set, &iface, nullptr, 0, &needed, nullptr);
        if (needed < sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W) || needed > 4096) continue;
        std::vector<std::uint8_t> data(needed);
        auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(data.data());
        detail->cbSize = sizeof(*detail);
        if (!SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, needed, nullptr, nullptr)) continue;
        std::wstring path = detail->DevicePath;
        for (auto& ch : path) ch = static_cast<wchar_t>(towlower(ch));
        if (!matchesPath(path) || NativeAnalogRouting_IsClaimed(detail->DevicePath)) continue;

        Handle handle(halljoy::hid::OpenDevice(detail->DevicePath, 0,
            FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL));
        if (!handle.Valid()) continue;
        HIDD_ATTRIBUTES attributes{};
        attributes.Size = sizeof(attributes);
        if (!HidD_GetAttributes(handle.value, &attributes)) continue;
        PHIDP_PREPARSED_DATA prepared = nullptr;
        if (!HidD_GetPreparsedData(handle.value, &prepared)) continue;
        HIDP_CAPS caps{};
        const bool compatible = HidP_GetCaps(prepared, &caps) == HIDP_STATUS_SUCCESS &&
            caps.InputReportByteLength && caps.InputReportByteLength <= kMaxReport &&
            matchesCollection(attributes, prepared, caps);
        HidD_FreePreparsedData(prepared);
        if (!compatible) continue;
        wchar_t name[96]{};
        HidD_GetProductString(handle.value, name, sizeof(name));
        name[95] = 0;
        result.push_back({detail->DevicePath, name, attributes.VendorID, attributes.ProductID,
            caps.UsagePage, caps.Usage, caps.InputReportByteLength});
    }
    return result;
}

inline HANDLE Open(const Target& target, DWORD access = GENERIC_READ) {
    return halljoy::hid::OpenDevice(target.path.c_str(), access,
            FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED);
}

inline DWORD TransferPacket(HANDLE device, HANDLE event, HANDLE cancelled, std::uint8_t* data,
    DWORD capacity, DWORD timeout, DWORD& transferred, bool write) {
    HidIoOperation io(device, event);
    DWORD error = ERROR_SUCCESS;
    const auto start = write ? io.StartWrite(data, capacity, &error) : io.StartRead(data, capacity, &error);
    if (start == HidIoOperation::StartResult::Failed) return error;
    if (start == HidIoOperation::StartResult::Pending) {
        const auto result = io.Wait(timeout, cancelled);
        if (result == WAIT_TIMEOUT) return ERROR_TIMEOUT;
        if (result == WAIT_OBJECT_0 + 1) return ERROR_OPERATION_ABORTED;
        if (result != WAIT_OBJECT_0) return GetLastError();
    }
    if (!io.Finish(&transferred, &error, false)) return error;
    return transferred && transferred <= capacity ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
}

inline DWORD ReadPacket(HANDLE device, HANDLE event, HANDLE cancelled, Report& report,
    DWORD capacity, DWORD timeout, DWORD& transferred) {
    return TransferPacket(device, event, cancelled, report.data(), capacity, timeout, transferred, false);
}

struct Codes {
    std::array<std::uint16_t, 255> code{};
    unsigned size = 0;

    void Bind(physical_analog::Publication& publication) const {
        for (unsigned i = 0; i < size; ++i)
            publication.Bind(static_cast<std::uint8_t>(i + 1), code[i]);
    }
};

struct Published { bool changed = false; unsigned active = 0; };
inline Published Publish(physical_analog::Publication& publication, const Codes& codes,
    const Frame& frame, std::uint64_t now) {
    Published result{};
    for (unsigned i = 0; i < codes.size; ++i) {
        const auto depth = frame[codes.code[i]];
        result.changed |= publication.Publish(static_cast<std::uint8_t>(i + 1), depth, now, true);
        if (depth) ++result.active;
    }
    return result;
}
inline Published Publish(physical_analog::Publication& publication, const Codes& codes,
    const DepthFrame& frame, std::uint64_t now) {
    Published result{};
    for (unsigned i = 0; i < codes.size; ++i) {
        const auto depth = frame[codes.code[i]];
        result.changed |= publication.PublishDepth(static_cast<std::uint8_t>(i + 1), depth, now, true);
        if (depth > 0) ++result.active;
    }
    return result;
}
}
