#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include "core/runtime/pages.hpp"

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

// A cheap VirtualQuery answer for one build of one addon. VirtualQuery counts a region's pages up to its end to give
// RegionSize, which costs milliseconds in the game's large heap regions. smarter_ai_strategies.dll 1.3.3 asks it
// whether bytes can be read, from one helper (+0x124e7) that reads State, Protect, BaseAddress and RegionSize and nothing
// else, and passes the bytes when they end inside the region. A read it has no region for, or one that ends past the
// region it kept, is asked again. Its longest read is 4487 bytes (+0x12f41). Only that build is answered: its image size,
// link timestamp, the helper's code after the call and the code that bounds the longest read all have to match.
//
// The answer comes from QueryWorkingSetEx over at most WINDOW_PAGES pages, and covers at least the pages that hold
// LONGEST_READ bytes from the address. State and Protect are true for every page of the answer at the time of the call.
// RegionSize counts alike pages only, so unlike VirtualQuery's it can run on into a neighbouring allocation with the same
// protection. AllocationBase, AllocationProtect and Type are left zero. Anything else (a page not in the working set, an
// unreadable or guard page, too few alike pages) is not answered, and the caller gets VirtualQuery's own answer.
namespace perf::vq::answer {

constexpr size_t PAGE = 0x1000;
constexpr size_t WINDOW_PAGES = 16;
constexpr size_t LONGEST_READ = 4487;

constexpr uint32_t BUILD_TIMESTAMP = 0x45ba0cd3;
constexpr size_t BUILD_SIZE = 0x151000;
constexpr size_t CALL_AT = 0x124e7;
constexpr size_t LONG_READ_AT = 0x12f31;

constexpr uint8_t CALLER[] = {0x48, 0x89, 0xc1, 0x31, 0xc0, 0x48, 0x85, 0xc9, 0x74, 0x15, 0x81, 0x7d, 0xf8, 0x00, 0x10, 0x00,
                              0x00, 0x75, 0x0c, 0x8b, 0x45, 0xfc, 0xa9, 0x01, 0x01, 0x00, 0x00, 0x74, 0x0b, 0x31, 0xc0, 0x48,
                              0x83, 0xc4, 0x58, 0x5b, 0x5f, 0x5e, 0x5d, 0xc3, 0x0f, 0xb6, 0xc0, 0x8d, 0x48, 0xfe, 0x83, 0xf9,
                              0x3e, 0x77, 0x33, 0x48, 0xba, 0x45, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x40, 0x48, 0x0f, 0xa3,
                              0xca, 0x73, 0x23, 0x48, 0x8b, 0x45, 0xd8, 0x48, 0x89, 0x06, 0x48, 0x03, 0x45, 0xf0, 0x48, 0x89,
                              0x46, 0x08, 0x8b, 0x0d, 0x81, 0x2c, 0x13, 0x00, 0x89, 0x4e, 0x10, 0x48, 0x01, 0xdf, 0x48, 0x39,
                              0xc7, 0x0f, 0x96, 0xc0, 0xeb, 0xb9, 0x3d, 0x80, 0x00, 0x00, 0x00, 0x75, 0xb0, 0xeb, 0xd4};
constexpr uint8_t LONG_READER[] = {0x48, 0xb9, 0xf1, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0x4c, 0x89, 0xc0, 0x48,
                                   0xf7, 0xe1, 0x49, 0x81, 0xf8, 0x87, 0x11, 0x00, 0x00, 0x0f, 0x87, 0x5a, 0x01, 0x00,
                                   0x00, 0x48, 0x89, 0xd0, 0x48, 0xc1, 0xe8, 0x07, 0x48, 0x83, 0xe2, 0x80, 0x48, 0x8d,
                                   0x04, 0xc2, 0x4c, 0x89, 0xc1, 0x48, 0x29, 0xc1, 0x0f, 0x85, 0x3f, 0x01, 0x00, 0x00,
                                   0x48, 0x89, 0xf9, 0x4c, 0x89, 0xc2, 0xe8, 0x0c, 0xf5, 0xff, 0xff};

inline bool known_build(const uint8_t *image, size_t size)
{
    if (size != BUILD_SIZE)
        return false;
    uint32_t pe = 0, timestamp = 0;
    std::memcpy(&pe, image + 0x3c, sizeof pe);
    if (pe > PAGE - 12)
        return false;
    std::memcpy(&timestamp, image + pe + 8, sizeof timestamp);
    return timestamp == BUILD_TIMESTAMP && !std::memcmp(image + CALL_AT, CALLER, sizeof CALLER) &&
           !std::memcmp(image + LONG_READ_AT, LONG_READER, sizeof LONG_READER);
}

enum class Result { Other, Answered, NotResident, Protection, TooShort, Failed };

struct Entry {
    void *address;
    uintptr_t flags;
};

using QueryWorkingSetExFn = BOOL(WINAPI *)(HANDLE, void *, DWORD);

constexpr size_t pages_needed(uintptr_t address) { return ((address & (PAGE - 1)) + LONGEST_READ + PAGE - 1) / PAGE; }
static_assert(pages_needed(PAGE - 1) <= WINDOW_PAGES);

inline Result from_working_set(QueryWorkingSetExFn query, const void *address, MEMORY_BASIC_INFORMATION *out)
{
    uintptr_t at = reinterpret_cast<uintptr_t>(address), base = at & ~uintptr_t(PAGE - 1);
    if (base < 0x10000 || base > 0x7fffffff0000ull - WINDOW_PAGES * PAGE)
        return Result::Failed;
    Entry pages[WINDOW_PAGES];
    for (size_t i = 0; i < WINDOW_PAGES; i++)
        pages[i] = {reinterpret_cast<void *>(base + i * PAGE), 0};
    if (!query || !query(GetCurrentProcess(), pages, sizeof pages))
        return Result::Failed;
    if (!(pages[0].flags & 1))
        return Result::NotResident;
    DWORD protect = DWORD((pages[0].flags >> 4) & 0x7ff);
    if (!runtime::pages::readable_protection(protect))
        return Result::Protection;
    size_t alike = 0;
    while (alike < WINDOW_PAGES && (pages[alike].flags & 1) && DWORD((pages[alike].flags >> 4) & 0x7ff) == protect)
        alike++;
    if (alike < pages_needed(at))
        return pages[alike].flags & 1 ? Result::TooShort : Result::NotResident;
    *out = {};
    out->BaseAddress = reinterpret_cast<void *>(base);
    out->RegionSize = alike * PAGE;
    out->State = MEM_COMMIT;
    out->Protect = protect;
    return Result::Answered;
}

inline Result answer_call(const uint8_t *image, size_t size, uintptr_t ret, QueryWorkingSetExFn query, const void *address,
                          MEMORY_BASIC_INFORMATION *out, size_t n)
{
    if (!query || !out || n != sizeof *out || size != BUILD_SIZE || ret != reinterpret_cast<uintptr_t>(image) + CALL_AT ||
        !known_build(image, size))
        return Result::Other;
    return from_working_set(query, address, out);
}

struct Totals {
    uint64_t answered = 0, not_resident = 0, protection = 0, too_short = 0, failed = 0, answered_ticks = 0, fallback_ticks = 0;
};

struct Counters {
    std::atomic<uint64_t> calls[size_t(Result::Failed) + 1] = {};
    std::atomic<uint64_t> answered_ticks{0}, fallback_ticks{0};

    void add(Result r, uint64_t ticks)
    {
        if (r == Result::Other)
            return;
        calls[size_t(r)].fetch_add(1, std::memory_order_relaxed);
        (r == Result::Answered ? answered_ticks : fallback_ticks).fetch_add(ticks, std::memory_order_relaxed);
    }

    Totals totals() const
    {
        auto of = [&](Result r) { return calls[size_t(r)].load(std::memory_order_relaxed); };
        return {of(Result::Answered),
                of(Result::NotResident),
                of(Result::Protection),
                of(Result::TooShort),
                of(Result::Failed),
                answered_ticks.load(std::memory_order_relaxed),
                fallback_ticks.load(std::memory_order_relaxed)};
    }
};

}
