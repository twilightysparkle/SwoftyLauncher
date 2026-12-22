#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// The game's GLOBAL_SMALL_ALLOCS pool (NeMemorySmallblockAllocatorLockfree, Steam 1.0.145 layout): the game's allocations of
// up to 0x300 bytes come from one 1 GiB reservation. [pool+0xc8] is its base address, [pool+0xd0] its size and [pool+0xd8]
// how much of it is committed, an offset from the base and not an address: commitMoreBlocks (0x396ec90) refuses to grow when
// [+0xd8] + 1 MiB > [+0xd0]. The game commits the first 570 MiB at start. When the pool is full the allocator (0x396dfd0)
// calls commitMoreBlocks again and again until another thread frees a block, so the thread that asks can spin for ever. The
// stack of the first failure is whoever asked next, which need not be what filled the pool.
//
// The census names what fills it. The pool is cut into 8 MiB segments of 16 KiB pages, and one page serves one block size.
// The first page of a segment holds a 0x20-byte header per page, by page index, and taking a page writes its block size there
// (u16 at +0x8, 0x396e6a7). A page that never served a block has size 0.
// A page the game gave back keeps its last size, so a count is an upper bound until the pool is full.
namespace runtime::small_pool {

constexpr uint64_t kBase = 0xc8;
constexpr uint64_t kCapacity = 0xd0;
constexpr uint64_t kCommitted = 0xd8;
constexpr uint64_t kMaxCapacity = 1ull << 36;
constexpr uint64_t kSegment = 0x800000;
constexpr uint64_t kPage = 0x4000;
constexpr uint64_t kHeader = 0x20;
constexpr uint64_t kPagesPerMiB = 0x100000 / kPage;
constexpr uint32_t kMaxBlock = 0x300;
constexpr uint32_t kClasses = 36;
constexpr uint32_t kShown = 8;

using Read = bool (*)(uint64_t at, void *out, size_t n);

enum class Verdict : uint8_t { ok, unread, shape };

struct Reading {
    Verdict verdict = Verdict::unread;
    uint64_t base = 0;
    uint64_t capacity = 0;
    uint64_t committed = 0;
};

inline Reading capture(Read read, uint64_t pool)
{
    Reading r;
    if (!pool || !read || !read(pool + kBase, &r.base, 8) || !read(pool + kCapacity, &r.capacity, 8) ||
        !read(pool + kCommitted, &r.committed, 8))
        return r;
    bool shaped = r.base && r.capacity && r.capacity <= kMaxCapacity && r.committed <= r.capacity;
    r.verdict = shaped ? Verdict::ok : Verdict::shape;
    return r;
}

inline int line(const Reading &r, const char *when, char *out, size_t cap)
{
    if (r.verdict == Verdict::ok)
        return std::snprintf(out, cap, "GLOBAL_SMALL_ALLOCS pool: %llu of %llu MiB committed at %s",
                             (unsigned long long)(r.committed >> 20), (unsigned long long)(r.capacity >> 20), when);
    return std::snprintf(out, cap, "GLOBAL_SMALL_ALLOCS pool: %s at %s",
                         r.verdict == Verdict::shape ? "the fields do not look like the pool" : "not readable", when);
}

// The allocator's size classes (0x396e003): steps of 8 up to 0x40, then eight classes per doubling. kClasses when the size is
// not one a page can have.
inline uint32_t class_of(uint32_t block)
{
    if (!block || block > kMaxBlock)
        return kClasses;
    uint32_t d = block - 1, e = 0;
    while (d >> (e + 7))
        e++;
    uint32_t shift = e + 3;
    return ((d >> shift) + 1) << shift == block ? (d >> shift) + e * 8 : kClasses;
}

struct Census {
    Verdict verdict = Verdict::unread;
    uint32_t pages[kClasses] = {};
    uint16_t block[kClasses] = {};
    uint32_t unused = 0;
};

inline Census census(Read read, const Reading &r)
{
    Census c;
    if (r.verdict != Verdict::ok)
        return c;
    if (r.base % kSegment) {
        c.verdict = Verdict::shape;
        return c;
    }
    constexpr uint64_t kBatch = 64;
    uint8_t headers[kBatch * kHeader];
    for (uint64_t segment = 0; segment < r.committed; segment += kSegment) {
        uint64_t left = (r.committed - segment) / kPage;
        uint64_t pages = left < kSegment / kPage ? left : kSegment / kPage;
        for (uint64_t first = 0; first < pages; first += kBatch) {
            uint64_t n = pages - first < kBatch ? pages - first : kBatch;
            if (!read(r.base + segment + first * kHeader, headers, size_t(n * kHeader)))
                return c;
            for (uint64_t i = first ? 0 : 1; i < n; i++) {
                const uint8_t *h = headers + i * kHeader;
                uint16_t block;
                std::memcpy(&block, h + 0x8, sizeof block);
                if (!block) {
                    c.unused++;
                    continue;
                }
                uint32_t cls = class_of(block);
                if (cls == kClasses) {
                    c.verdict = Verdict::shape;
                    return c;
                }
                c.block[cls] = block;
                c.pages[cls]++;
            }
        }
    }
    c.verdict = Verdict::ok;
    return c;
}

inline int census_line(const Census &c, const char *when, char *out, size_t cap)
{
    if (c.verdict != Verdict::ok)
        return std::snprintf(out, cap, "GLOBAL_SMALL_ALLOCS pages by block size: %s at %s",
                             c.verdict == Verdict::shape ? "the page headers do not look like the pool's" : "not readable", when);
    int len = std::snprintf(out, cap, "GLOBAL_SMALL_ALLOCS pages by block size at %s: never used %u MiB", when,
                            uint32_t(c.unused / kPagesPerMiB));
    bool told[kClasses] = {};
    for (uint32_t k = 0; k < kShown && len >= 0 && size_t(len) < cap; k++) {
        uint32_t top = kClasses;
        for (uint32_t i = 0; i < kClasses; i++)
            if (!told[i] && c.pages[i] && (top == kClasses || c.pages[i] > c.pages[top]))
                top = i;
        if (top == kClasses)
            break;
        told[top] = true;
        len += std::snprintf(out + len, cap - size_t(len), ", %u bytes %u MiB", uint32_t(c.block[top]),
                             uint32_t(c.pages[top] / kPagesPerMiB));
    }
    return len;
}

}
