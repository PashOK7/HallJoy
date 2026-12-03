#pragma once

#include <windows.h>
#include <cfgmgr32.h>
#include <hidsdi.h>

#include <cwchar>
#include <vector>

#pragma comment(lib, "cfgmgr32.lib")

namespace halljoy::native_hid {
inline bool ReadPresentInterfaces(std::vector<wchar_t>& buffer)
{
    GUID guid{};
    HidD_GetHidGuid(&guid);
    for (unsigned attempt = 0; attempt < 3; ++attempt)
    {
        ULONG count = 0;
        if (CM_Get_Device_Interface_List_SizeW(&count, &guid, nullptr,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || !count || count > 1024 * 1024)
            return false;
        buffer.assign(count, 0);
        const auto result = CM_Get_Device_Interface_ListW(&guid, nullptr, buffer.data(),
            count, CM_GET_DEVICE_INTERFACE_LIST_PRESENT);
        if (result != CR_BUFFER_SMALL) return result == CR_SUCCESS;
    }
    return false;
}
}
