#pragma once
#include <windows.h>
#include <string>
#include <string_view>

namespace halljoy::windows_startup {
inline constexpr wchar_t Argument[] = L"--windows-startup";
inline constexpr wchar_t RunKey[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
inline constexpr wchar_t Entry[] = L"HallJoy";

inline std::wstring Command(std::wstring_view image) {
    if (image.empty() || image.find(L'"') != std::wstring_view::npos ||
        image.size() + ARRAYSIZE(Argument) + 2 > 260) return {};
    return L"\"" + std::wstring(image) + L"\" " + Argument;
}
inline std::wstring CurrentCommand() {
    wchar_t image[261]{};
    const DWORD count = GetModuleFileNameW(nullptr, image, ARRAYSIZE(image));
    return count && count < ARRAYSIZE(image) ? Command({image, count}) : std::wstring{};
}
inline bool Registered(HKEY user, const std::wstring& command) {
    if (command.empty()) return false;
    wchar_t current[261]{};
    DWORD bytes = sizeof(current);
    return RegGetValueW(user, RunKey, Entry, RRF_RT_REG_SZ, nullptr, current, &bytes) == ERROR_SUCCESS &&
        _wcsicmp(current, command.c_str()) == 0;
}
inline LSTATUS Set(HKEY user, const std::wstring& command, bool enabled) {
    if (command.empty()) return ERROR_FILENAME_EXCED_RANGE;
    if (!enabled) {
        if (!Registered(user, command)) return ERROR_SUCCESS;
        const LSTATUS status = RegDeleteKeyValueW(user, RunKey, Entry);
        return status == ERROR_FILE_NOT_FOUND ? ERROR_SUCCESS : status;
    }
    HKEY run = nullptr;
    LSTATUS status = RegCreateKeyExW(user, RunKey, 0, nullptr, 0, KEY_SET_VALUE, nullptr, &run, nullptr);
    if (status != ERROR_SUCCESS) return status;
    status = RegSetValueExW(run, Entry, 0, REG_SZ, reinterpret_cast<const BYTE*>(command.c_str()),
        static_cast<DWORD>((command.size() + 1) * sizeof(wchar_t)));
    RegCloseKey(run);
    return status;
}
}
