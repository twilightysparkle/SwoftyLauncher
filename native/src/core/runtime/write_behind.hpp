#pragma once

#include <windows.h>

#include <algorithm>
#include <atomic>
#include <optional>
#include <string>

#include <swofty/mixin.hpp>

#include "core/runtime/write_queue.hpp"

// The core's one write queue (write_queue.hpp) over the Win32 file calls. Header only, so a test that builds one core
// file alone needs no other source for it.
namespace runtime::write_behind {

constexpr uint64_t EXIT_WAIT_MS = 2000;

// Writes a temporary file next to path, then renames it over path. False with the error in GetLastError().
inline bool write_whole(const std::wstring &path, const std::string &data)
{
    std::wstring tmp = path + L".tmp";
    HANDLE f = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return false;
    size_t done = 0;
    bool ok = true;
    while (ok && done < data.size()) {
        DWORD put = 0, want = DWORD(std::min<size_t>(data.size() - done, 1u << 30));
        ok = WriteFile(f, data.data() + done, want, &put, nullptr) && put;
        done += put;
    }
    CloseHandle(f);
    if (!ok || !MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) {
        DWORD e = GetLastError();
        DeleteFileW(tmp.c_str());
        SetLastError(e);
        return false;
    }
    return true;
}

// Writes at the end of the file, like a handle opened to append only. A failed append is cut off again through the same
// handle, so trying it again never writes a part of it twice.
inline bool append_to(const std::wstring &path, const std::string &data)
{
    HANDLE f = CreateFileW(path.c_str(), FILE_APPEND_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES, FILE_SHARE_READ, nullptr,
                           OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return false;
    LARGE_INTEGER before{};
    bool sized = GetFileSizeEx(f, &before), ok = sized;
    for (size_t off = 0; ok && off < data.size();) {
        DWORD put = 0, want = DWORD(std::min<size_t>(data.size() - off, 1u << 30));
        OVERLAPPED end{};
        end.Offset = end.OffsetHigh = 0xffffffff;
        ok = WriteFile(f, data.data() + off, want, &put, &end) && put;
        off += put;
    }
    DWORD e = GetLastError();
    if (!ok && sized && SetFilePointerEx(f, before, nullptr, FILE_BEGIN))
        SetEndOfFile(f);
    CloseHandle(f);
    SetLastError(e);
    return ok;
}

constexpr uint64_t READER_WAIT_MS = 250;

// True on a thread that must not wait for another one: it holds the loader lock (a DllMain), or the process is ending
// and the other threads are gone.
inline bool cannot_wait()
{
    using Ending = BOOLEAN(NTAPI *)();
    static const Ending ending = reinterpret_cast<Ending>(
        reinterpret_cast<void *>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlDllShutdownInProgress")));
    if (ending && ending())
        return true;
    const char *peb = reinterpret_cast<const char *>(__readgsqword(0x60));
    const auto *loader = *reinterpret_cast<const CRITICAL_SECTION *const *>(peb + 0x110);
    return loader && loader->OwningThread == reinterpret_cast<HANDLE>(uintptr_t(GetCurrentThreadId()));
}

inline std::optional<uint64_t> size_on_disk(const std::wstring &path)
{
    WIN32_FILE_ATTRIBUTE_DATA d{};
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &d) || (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
        return std::nullopt;
    return (uint64_t(d.nFileSizeHigh) << 32) | d.nFileSizeLow;
}

inline uint64_t stamp_on_disk(const std::wstring &path)
{
    WIN32_FILE_ATTRIBUTE_DATA d{};
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &d))
        return 0;
    uint64_t written = (uint64_t(d.ftLastWriteTime.dwHighDateTime) << 32) | d.ftLastWriteTime.dwLowDateTime;
    return written ^ (uint64_t(d.nFileSizeLow) << 1) ^ 1;
}

// False for a disk error that trying again can't help.
inline bool worth_retrying(const std::wstring &path, DWORD error)
{
    DWORD a = GetFileAttributesW(path.c_str());
    if (a != INVALID_FILE_ATTRIBUTES && (a & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_READONLY)))
        return false;
    return error != ERROR_INVALID_NAME && error != ERROR_PATH_NOT_FOUND && error != ERROR_DIRECTORY;
}

inline std::atomic<bool> used{false};

// Never destroyed: its threads may still be in a write when the process ends.
inline write_queue::Queue &queue()
{
    // Above normal, so a thread the game waits for is not left behind on a full CPU.
    static write_queue::Queue *q =
        new write_queue::Queue({size_on_disk, stamp_on_disk, [](const std::string &line) { swofty::log("%s", line.c_str()); },
                                [] { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL); }});
    used = true;
    return *q;
}

// For a reader that opens the file itself: gives a write of it that is not done yet a short while.
inline void settle(const std::wstring &path)
{
    if (used)
        queue().settle(path, READER_WAIT_MS);
}

inline void close_at_exit()
{
    if (!used)
        return;
    if (size_t left = queue().close(EXIT_WAIT_MS))
        swofty::log("[write] %zu write(s) were still not done after %llu s; the game closes without them", left,
                    (unsigned long long)(EXIT_WAIT_MS / 1000));
}

}
