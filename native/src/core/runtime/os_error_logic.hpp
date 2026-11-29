#pragma once
#include <atomic>
#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <string>
#include <system_error>

#ifdef _WIN32
#include <windows.h>
#endif

namespace runtime::os_error {

inline std::string text(uint32_t code)
{
#ifdef _WIN32
    wchar_t buf[512];
    DWORD flags = FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS;
    DWORD n = FormatMessageW(flags, nullptr, code, MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US), buf, 512, nullptr);
    if (!n)
        n = FormatMessageW(flags, nullptr, code, 0, buf, 512, nullptr);
    std::string msg;
    for (DWORD i = 0; i < n; ++i)
        if (buf[i] < 0x80)
            msg += char(buf[i]);
    while (!msg.empty() && (msg.back() == '\r' || msg.back() == '\n' || msg.back() == ' '))
        msg.pop_back();
    return "error " + std::to_string(code) + (msg.empty() ? "" : ": " + msg);
#else
    return "error " + std::to_string(code) + ": " + std::strerror(int(code));
#endif
}

inline std::string text(const std::error_code &ec) { return "error " + std::to_string(ec.value()) + ": " + ec.message(); }

inline std::string suffix(const std::string &reason) { return reason.empty() ? std::string() : " (" + reason + ")"; }

inline std::string &last_write()
{
    thread_local std::string reason;
    return reason;
}

inline void note_write_failure()
{
#ifdef _WIN32
    last_write() = text(uint32_t(GetLastError()));
#else
    last_write() = text(uint32_t(errno));
#endif
}

inline void note_write_failure(const std::error_code &ec) { last_write() = text(ec); }

inline bool free_bytes(const std::filesystem::path &dir, uint64_t *out)
{
    std::filesystem::path at = dir;
    std::error_code ec;
    while (!at.empty() && !std::filesystem::exists(at, ec)) {
        std::filesystem::path up = at.parent_path();
        if (up == at)
            return false;
        at = up;
    }
    if (at.empty())
        at = ".";
#ifdef _WIN32
    ULARGE_INTEGER avail{};
    if (!GetDiskFreeSpaceExW(at.c_str(), &avail, nullptr, nullptr))
        return false;
    *out = avail.QuadPart;
    return true;
#else
    std::filesystem::space_info s = std::filesystem::space(at, ec);
    if (ec)
        return false;
    *out = uint64_t(s.available);
    return true;
#endif
}

inline std::string free_space_line(const std::filesystem::path &dir)
{
    uint64_t b = 0;
    if (!free_bytes(dir, &b))
        return "the save folder's drive could not be asked for its free space";
    char buf[96];
    std::snprintf(buf, sizeof buf, "the save folder's drive has %.1f GB free", double(b) / (1024.0 * 1024.0 * 1024.0));
    return buf;
}

inline std::atomic<bool> &free_space_logged()
{
    static std::atomic<bool> logged{false};
    return logged;
}

inline std::string first_free_space_line(const std::filesystem::path &dir)
{
    if (free_space_logged().exchange(true))
        return {};
    return free_space_line(dir);
}

}
