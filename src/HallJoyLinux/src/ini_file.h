#pragma once

#include <map>
#include <optional>
#include <string>
#include <vector>

namespace halljoy::linux_port
{
// Minimal reader for HallJoy's INI files. It accepts the files written by the
// Windows build (ASCII/UTF-8, optional BOM, or UTF-16LE with BOM, CRLF or LF),
// so a profile exported on Windows loads unchanged on Linux.
// Section and key names compare case-insensitively, like GetPrivateProfileString.
class IniFile final
{
public:
    bool Load(const std::string& path, std::string& error);
    bool Parse(const std::string& utf8Text);

    bool HasSection(const std::string& section) const;
    std::optional<std::string> Get(const std::string& section, const std::string& key) const;
    std::vector<std::string> Keys(const std::string& section) const;

    int GetInt(const std::string& section, const std::string& key, int fallback) const;
    // HallJoy stores fractions as integer milli-units (e.g. 80 == 0.08).
    float GetMilli(const std::string& section, const std::string& key, float fallback) const;
    std::string GetString(const std::string& section, const std::string& key, const std::string& fallback) const;

private:
    // section(lower) -> ordered (key(lower), original key, value)
    struct Entry
    {
        std::string key;
        std::string value;
    };
    std::map<std::string, std::vector<Entry>> sections_;
};

std::string ToLowerAscii(std::string text);
bool ParseUnsigned(const std::string& text, unsigned maximum, unsigned& out);
bool ParseSigned(const std::string& text, int& out);
}
