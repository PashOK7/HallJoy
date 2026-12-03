#pragma once

#include <windows.h>
#include <tlhelp32.h>
#include <cwchar>

namespace halljoy::razer {
inline bool SynapseRunning() {
    const auto snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return false;
    struct Guard { HANDLE handle; ~Guard() { CloseHandle(handle); } } guard{snapshot};
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof(entry);
    if (!Process32FirstW(snapshot, &entry)) return false;
    do {
        if (!_wcsicmp(entry.szExeFile, L"RazerAppEngine.exe") ||
            !_wcsicmp(entry.szExeFile, L"Razer Synapse 3.exe")) return true;
    } while (Process32NextW(snapshot, &entry));
    return false;
}
}
