#include "ini_file.h"

#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <limits>

namespace halljoy::linux_port
{
namespace
{
std::string Trim(const std::string& text)
{
    const char* space = " \t\r\n";
    const auto begin = text.find_first_not_of(space);
    if (begin == std::string::npos) return {};
    const auto end = text.find_last_not_of(space);
    return text.substr(begin, end - begin + 1);
}

void AppendUtf8(std::string& out, unsigned codePoint)
{
    if (codePoint < 0x80)
        out += static_cast<char>(codePoint);
    else if (codePoint < 0x800)
    {
        out += static_cast<char>(0xC0 | (codePoint >> 6));
        out += static_cast<char>(0x80 | (codePoint & 0x3F));
    }
    else if (codePoint < 0x10000)
    {
        out += static_cast<char>(0xE0 | (codePoint >> 12));
        out += static_cast<char>(0x80 | ((codePoint >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (codePoint & 0x3F));
    }
    else
    {
        out += static_cast<char>(0xF0 | (codePoint >> 18));
        out += static_cast<char>(0x80 | ((codePoint >> 12) & 0x3F));
        out += static_cast<char>(0x80 | ((codePoint >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (codePoint & 0x3F));
    }
}

std::string Utf16LeToUtf8(const std::string& bytes, std::size_t offset)
{
    std::string out;
    for (std::size_t i = offset; i + 1 < bytes.size(); i += 2)
    {
        unsigned unit = static_cast<unsigned char>(bytes[i]) |
            (static_cast<unsigned>(static_cast<unsigned char>(bytes[i + 1])) << 8);
        if (unit >= 0xD800 && unit < 0xDC00 && i + 3 < bytes.size())
        {
            const unsigned low = static_cast<unsigned char>(bytes[i + 2]) |
                (static_cast<unsigned>(static_cast<unsigned char>(bytes[i + 3])) << 8);
            if (low >= 0xDC00 && low < 0xE000)
            {
                unit = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                i += 2;
            }
        }
        AppendUtf8(out, unit);
    }
    return out;
}
}

std::string ToLowerAscii(std::string text)
{
    for (char& c : text)
        if (c >= 'A' && c <= 'Z') c = static_cast<char>(c - 'A' + 'a');
    return text;
}

bool ParseUnsigned(const std::string& text, unsigned maximum, unsigned& out)
{
    const std::string value = Trim(text);
    if (value.empty()) return false;
    for (char c : value)
        if (c < '0' || c > '9') return false;
    errno = 0;
    const unsigned long parsed = std::strtoul(value.c_str(), nullptr, 10);
    if (errno != 0 || parsed > maximum) return false;
    out = static_cast<unsigned>(parsed);
    return true;
}

bool ParseSigned(const std::string& text, int& out)
{
    const std::string value = Trim(text);
    if (value.empty()) return false;
    char* end = nullptr;
    errno = 0;
    const long parsed = std::strtol(value.c_str(), &end, 10);
    if (errno != 0 || !end || *end != '\0' || parsed < std::numeric_limits<int>::min() ||
        parsed > std::numeric_limits<int>::max())
        return false;
    out = static_cast<int>(parsed);
    return true;
}

bool IniFile::Load(const std::string& path, std::string& error)
{
    std::ifstream file(path, std::ios::binary);
    if (!file)
    {
        error = "cannot open " + path + ": " + std::strerror(errno);
        return false;
    }
    std::string bytes((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    std::string text;
    if (bytes.size() >= 2 && static_cast<unsigned char>(bytes[0]) == 0xFF &&
        static_cast<unsigned char>(bytes[1]) == 0xFE)
        text = Utf16LeToUtf8(bytes, 2);
    else if (bytes.size() >= 3 && static_cast<unsigned char>(bytes[0]) == 0xEF &&
        static_cast<unsigned char>(bytes[1]) == 0xBB && static_cast<unsigned char>(bytes[2]) == 0xBF)
        text = bytes.substr(3);
    else
        text = std::move(bytes);
    if (!Parse(text))
    {
        error = "cannot parse " + path;
        return false;
    }
    return true;
}

bool IniFile::Parse(const std::string& utf8Text)
{
    sections_.clear();
    std::string current;
    std::size_t pos = 0;
    while (pos <= utf8Text.size())
    {
        auto end = utf8Text.find('\n', pos);
        if (end == std::string::npos) end = utf8Text.size();
        const std::string line = Trim(utf8Text.substr(pos, end - pos));
        pos = end + 1;
        if (line.empty() || line[0] == ';' || line[0] == '#') continue;
        if (line.front() == '[')
        {
            const auto close = line.find(']');
            if (close == std::string::npos) return false;
            current = ToLowerAscii(Trim(line.substr(1, close - 1)));
            sections_[current];
            continue;
        }
        const auto equals = line.find('=');
        if (equals == std::string::npos) continue; // tolerated like the Win32 reader
        const std::string key = ToLowerAscii(Trim(line.substr(0, equals)));
        const std::string value = Trim(line.substr(equals + 1));
        auto& entries = sections_[current];
        bool duplicate = false;
        for (Entry& entry : entries)
        {
            // Win32 returns the first occurrence of a duplicated key.
            if (entry.key == key)
            {
                duplicate = true;
                break;
            }
        }
        if (!duplicate) entries.push_back({key, value});
    }
    return true;
}

bool IniFile::HasSection(const std::string& section) const
{
    return sections_.count(ToLowerAscii(section)) != 0;
}

std::optional<std::string> IniFile::Get(const std::string& section, const std::string& key) const
{
    const auto found = sections_.find(ToLowerAscii(section));
    if (found == sections_.end()) return std::nullopt;
    const std::string lowered = ToLowerAscii(key);
    for (const Entry& entry : found->second)
        if (entry.key == lowered) return entry.value;
    return std::nullopt;
}

std::vector<std::string> IniFile::Keys(const std::string& section) const
{
    std::vector<std::string> keys;
    const auto found = sections_.find(ToLowerAscii(section));
    if (found == sections_.end()) return keys;
    for (const Entry& entry : found->second)
        keys.push_back(entry.key);
    return keys;
}

int IniFile::GetInt(const std::string& section, const std::string& key, int fallback) const
{
    const auto value = Get(section, key);
    int parsed = 0;
    return value && ParseSigned(*value, parsed) ? parsed : fallback;
}

float IniFile::GetMilli(const std::string& section, const std::string& key, float fallback) const
{
    const auto value = Get(section, key);
    int parsed = 0;
    return value && ParseSigned(*value, parsed) ? static_cast<float>(parsed) / 1000.0f : fallback;
}

std::string IniFile::GetString(const std::string& section, const std::string& key, const std::string& fallback) const
{
    const auto value = Get(section, key);
    return value ? *value : fallback;
}
}
