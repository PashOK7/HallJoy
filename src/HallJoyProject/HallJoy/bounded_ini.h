#pragma once
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>
#include <algorithm>
#include <limits>
#include <map>
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_profile_storage.h"
#endif

namespace halljoy::ini {
inline constexpr std::uint64_t kMaxFileBytes = 16u * 1024u * 1024u;
inline constexpr std::size_t kMaxLayoutKeys = 4096;
// Hold the file against replacement/writes while the Win32 INI reader stages it.
class ReadFile {
    HANDLE handle_ = INVALID_HANDLE_VALUE;
public:
    explicit ReadFile(const wchar_t* path) {
        if (!path || !*path) return;
        handle_ = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, nullptr,
            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
        LARGE_INTEGER size{};
        BY_HANDLE_FILE_INFORMATION information{};
        if (handle_ != INVALID_HANDLE_VALUE &&
            (!GetFileInformationByHandle(handle_, &information) ||
             (information.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) != 0 ||
             !GetFileSizeEx(handle_, &size) || size.QuadPart <= 0 ||
             static_cast<std::uint64_t>(size.QuadPart) > kMaxFileBytes)) {
            CloseHandle(handle_); handle_ = INVALID_HANDLE_VALUE;
        }
    }
    ~ReadFile() { if (handle_ != INVALID_HANDLE_VALUE) CloseHandle(handle_); }
    ReadFile(const ReadFile&) = delete;
    ReadFile& operator=(const ReadFile&) = delete;
    explicit operator bool() const { return handle_ != INVALID_HANDLE_VALUE; }
};
struct CaseInsensitiveLess {
    bool operator()(const std::wstring& a, const std::wstring& b) const {
        return _wcsicmp(a.c_str(), b.c_str()) < 0;
    }
};
using SectionValues = std::map<std::wstring, std::wstring, CaseInsensitiveLess>;

// One GetPrivateProfileSectionW call: Win32 keeps its ANSI/UTF-16 decoding,
// section matching and line handling. Each key=value line is then reduced
// exactly as GetPrivateProfileStringW reduces it (trimmed key, trimmed value,
// one pair of matching quotes removed, first duplicate wins).
inline bool LoadSectionValues(const wchar_t* path, const wchar_t* section, SectionValues& values) {
    values.clear();
    constexpr size_t maximum = static_cast<size_t>(kMaxFileBytes) + 2;
    std::vector<wchar_t> buffer(4096);
    for (;;) {
        const DWORD size = GetPrivateProfileSectionW(section, buffer.data(),
            static_cast<DWORD>(buffer.size()), path);
        if (size < buffer.size() - 2) break;
        if (buffer.size() == maximum) return false;
        buffer.resize((std::min)(buffer.size() * 2, maximum));
    }
    for (const wchar_t* entry = buffer.data(); *entry; entry += wcslen(entry) + 1) {
        const wchar_t* equals = wcschr(entry, L'=');
        if (!equals) continue;
        std::wstring name(entry, equals);
        while (!name.empty() && (name.back() == L' ' || name.back() == L'\t')) name.pop_back();
        std::wstring value(equals + 1);
        const auto first = value.find_first_not_of(L" \t");
        value = first == std::wstring::npos ? L"" : value.substr(first);
        const auto last = value.find_last_not_of(L" \t");
        if (last != std::wstring::npos) value.resize(last + 1);
        if (value.size() >= 2 && (value.front() == L'\"' || value.front() == L'\'') && value.back() == value.front())
            value = value.substr(1, value.size() - 2);
        values.emplace(std::move(name), std::move(value)); // First duplicate wins, like Win32.
    }
    return true;
}

// Read snapshot: while alive on this thread, Read() for exactly this path is
// served from sections loaded once each, instead of one full Win32 parse per
// key. Create it only while an ini::ReadFile lease pins the file (no writer can
// change it meanwhile). Snapshots nest (settings + bindings pinned together).
class ReadSnapshot {
    std::wstring path_;
    std::map<std::wstring, SectionValues, CaseInsensitiveLess> sections_;
    ReadSnapshot* previous_;
    static ReadSnapshot*& Active() { static thread_local ReadSnapshot* active = nullptr; return active; }
public:
    explicit ReadSnapshot(const wchar_t* path) : path_(path ? path : L""), previous_(Active()) { Active() = this; }
    ~ReadSnapshot() { Active() = previous_; }
    ReadSnapshot(const ReadSnapshot&) = delete;
    ReadSnapshot& operator=(const ReadSnapshot&) = delete;
    // nullptr when no snapshot of this path is active on this thread.
    static ReadSnapshot* For(const wchar_t* path) {
        for (ReadSnapshot* s = Active(); s; s = s->previous_)
            if (path && !s->path_.empty() && _wcsicmp(s->path_.c_str(), path) == 0) return s;
        return nullptr;
    }
    // Same contract as Read(): false when the value would not fit `maximum`.
    bool Get(const wchar_t* section, const wchar_t* key, std::wstring& out, std::size_t maximum) {
        auto found = sections_.find(section);
        if (found == sections_.end()) {
            SectionValues values;
            if (!LoadSectionValues(path_.c_str(), section, values)) return false;
            found = sections_.emplace(section, std::move(values)).first;
        }
        // Win32 also trims spaces (not tabs) around the requested key name.
        std::wstring name(key);
        const auto begin = name.find_first_not_of(L' ');
        name = begin == std::wstring::npos ? L"" : name.substr(begin);
        const auto end = name.find_last_not_of(L' ');
        if (end != std::wstring::npos) name.resize(end + 1);
        const auto value = found->second.find(name);
        if (value == found->second.end()) { out.clear(); return true; }
        if (value->second.size() + 1 >= maximum) return false;
        out = value->second;
        return true;
    }
};

inline bool Read(const wchar_t* path, const wchar_t* section,
    const wchar_t* key, std::wstring& out, std::size_t maximum = 65536) {
    // maximum is a buffer capacity including the terminator. Keep a spare
    // character to distinguish a complete value from Win32's truncated result.
    if (maximum < 2 || maximum > (std::numeric_limits<DWORD>::max)()) return false;
    if (section && key)
        if (ReadSnapshot* snapshot = ReadSnapshot::For(path)) return snapshot->Get(section, key, out, maximum);
    for (std::size_t capacity = std::min<std::size_t>(256, maximum);;) {
        std::vector<wchar_t> buffer(capacity);
        const DWORD n = GetPrivateProfileStringW(section, key, L"", buffer.data(),
            static_cast<DWORD>(capacity), path);
        if (n < capacity - 1) { out.assign(buffer.data(), n); return true; }
        if (capacity == maximum) break;
        capacity += (std::min)(capacity, maximum - capacity);
    }
    return false; // Never parse a truncated token.
}
inline bool Unsigned(std::wstring_view text, std::uint32_t maximum,
    std::uint32_t& out) {
#if defined(HALLJOY_RUST_MAPPING)
    static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
    return profile_storage::halljoy_profile_unsigned_v1(text.data(), text.size(), maximum, &out) != 0;
#else
    while (!text.empty() && (text.front() == L' ' || text.front() == L'\t')) text.remove_prefix(1);
    while (!text.empty() && (text.back() == L' ' || text.back() == L'\t')) text.remove_suffix(1);
    unsigned base = 10;
    if (text.size() > 2 && text[0] == L'0' && (text[1] == L'x' || text[1] == L'X')) {
        base = 16; text.remove_prefix(2);
    }
    if (text.empty()) return false;
    std::uint32_t value = 0;
    for (wchar_t c : text) {
        const unsigned d = c >= L'0' && c <= L'9' ? c - L'0' :
            c >= L'a' && c <= L'f' ? c - L'a' + 10 :
            c >= L'A' && c <= L'F' ? c - L'A' + 10 : 99;
        if (d >= base || d > maximum || value > (maximum - d) / base) return false;
        value = value * base + d;
    }
    out = value; return true;
#endif
}
inline bool Signed(std::wstring_view text, std::int32_t minimum,
    std::int32_t maximum, std::int32_t& out) {
    while (!text.empty() && (text.front() == L' ' || text.front() == L'\t')) text.remove_prefix(1);
    while (!text.empty() && (text.back() == L' ' || text.back() == L'\t')) text.remove_suffix(1);
    if (text.empty() || minimum > maximum) return false;
    bool negative = false;
    if (text.front() == L'-' || text.front() == L'+') {
        negative = text.front() == L'-';
        text.remove_prefix(1);
    }
    if (text.empty()) return false;
    std::uint64_t magnitude = 0;
    const std::uint64_t limit = negative
        ? (minimum < 0 ? static_cast<std::uint64_t>(-static_cast<std::int64_t>(minimum)) : 0)
        : (maximum > 0 ? static_cast<std::uint64_t>(maximum) : 0);
    for (wchar_t c : text) {
        if (c < L'0' || c > L'9') return false;
        const unsigned digit = static_cast<unsigned>(c - L'0');
        if (digit > limit || magnitude > (limit - digit) / 10u) return false;
        magnitude = magnitude * 10u + digit;
    }
    const std::int64_t value = negative
        ? -static_cast<std::int64_t>(magnitude) : static_cast<std::int64_t>(magnitude);
    if (value < minimum || value > maximum) return false;
    out = static_cast<std::int32_t>(value);
    return true;
}
inline bool ReadUnsigned(const wchar_t* path, const wchar_t* section,
    const wchar_t* key, std::uint32_t maximum, std::uint32_t defaultValue,
    std::uint32_t& out) {
    std::wstring text;
    if (!Read(path, section, key, text, 128)) return false;
    if (text.empty()) { out = defaultValue; return true; }
    return Unsigned(text, maximum, out);
}
inline bool ReadSigned(const wchar_t* path, const wchar_t* section,
    const wchar_t* key, std::int32_t minimum, std::int32_t maximum,
    std::int32_t defaultValue, std::int32_t& out) {
    std::wstring text;
    if (!Read(path, section, key, text, 128)) return false;
    if (text.empty()) { out = defaultValue; return true; }
    return Signed(text, minimum, maximum, out);
}
inline bool HasBundle(const wchar_t* path) {
    wchar_t marker[32]{};
    // Presence, including an unknown version, is authoritative: never fall back.
    return GetPrivateProfileStringW(L"HallJoyProfile", L"BundleVersion", L"",
        marker, 32, path) != 0;
}
}
