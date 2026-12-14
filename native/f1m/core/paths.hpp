#pragma once
#include <filesystem>
#include <fstream>
#include <optional>
#include <string>
#include <string_view>

// Paths as UTF-8 text and back, whatever the system's code page, and small whole-file reads.
namespace f1m {

inline std::string utf8(const std::filesystem::path &p)
{
    auto s = p.u8string();
    return std::string(reinterpret_cast<const char *>(s.data()), s.size());
}

inline std::filesystem::path from_utf8(std::string_view s)
{
    return std::filesystem::path(std::u8string(reinterpret_cast<const char8_t *>(s.data()), s.size()));
}

// The whole file, or nullopt when it is missing, unreadable or longer than `cap` bytes.
inline std::optional<std::string> read_file(const std::filesystem::path &p, size_t cap)
{
    std::ifstream f(p, std::ios::binary);
    if (!f)
        return std::nullopt;
    std::string text;
    char buf[8192];
    while (f.read(buf, sizeof buf) || f.gcount() > 0) {
        text.append(buf, static_cast<size_t>(f.gcount()));
        if (text.size() > cap)
            return std::nullopt;
    }
    return text;
}

} // namespace f1m
