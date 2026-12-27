#pragma once

#include "core/guards/engine/save_pool_logic.hpp"

#include <windows.h>

#include <atomic>
#include <cstdint>
#include <cstring>

// What save_pool_guard.cpp does at its places, without the SDK, so that test/save_pool_harness.cpp runs the same code on the
// game's own.
namespace runtime::save_pool {

using Log = void (*)(const char *line);

inline constinit System windows = {
    [](uint64_t &bytes) {
        MEMORYSTATUSEX m = {};
        m.dwLength = sizeof m;
        if (!GlobalMemoryStatusEx(&m))
            return false;
        bytes = m.ullAvailPageFile;
        return true;
    },
    [](uint64_t bytes) {
        void *at = VirtualAlloc(nullptr, bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        return at && VirtualFree(at, 0, MEM_RELEASE);
    },
    []() -> uint64_t { return GetTickCount64(); },
};

inline constinit Callers callers;
inline constinit std::atomic<Log> log{nullptr};
// The size this thread's last question was answered with, when that was a reduced one.
inline thread_local uint64_t reduced = 0;

inline void arm(uint64_t image, uint64_t function, Log to)
{
    auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(image + reinterpret_cast<const IMAGE_DOS_HEADER *>(image)->e_lfanew);
    callers = {image, nt->OptionalHeader.SizeOfImage, function};
    log.store(to, std::memory_order_release);
}

// The answer to the question for the largest free block of `heap`, asked from the code at `from`.
inline uint64_t answer(const void *heap, uint64_t full, uint64_t from)
{
    reduced = 0;
    Log to = log.load(std::memory_order_acquire);
    if (!to || full <= kLeast || !callers.builds_a_pool(from))
        return full;
    const char *name;
    std::memcpy(&name, static_cast<const char *>(heap) + kHeapNameAt, sizeof name);
    if (!is_save_heap(name))
        return full;
    DWORD error = GetLastError();
    Fit f = fit(full, windows);
    if (f.reduced) {
        reduced = f.give;
        to(fit_line(full, f).c_str());
    }
    SetLastError(error);
    return f.give;
}

// Once the pool at `at` is built and before its first allocation: a reduced one ends the game when it is full.
inline void stop_when_full(uint64_t at)
{
    uint64_t size = 0;
    std::memcpy(&size, reinterpret_cast<const void *>(at + kPoolSize), sizeof size);
    if (reduced && size == reduced)
        *reinterpret_cast<uint32_t *>(at + kPoolFlags) |= kFlagFatal;
    reduced = 0;
}

}
