#pragma once

#include "core/diagnostics/crash/stall_order_logic.hpp"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iterator>

// The load-stall report's second look at the threads not in a wait (stall_report.cpp): kSamples instruction pointers each,
// kSampleMs apart. A thread in the ring wait also has its ring printed. That wait takes the next entry of a ring and
// pauses until nothing else holds it (rdi the ring, +0x1c the last index, +0x28..+0x30 the entries, an entry's count at
// +0x20); two boots never got past it while the asset loader never finished a file. The loop is told by its bytes at the
// instruction pointer, never by an address. Nothing is written and no count is changed.

namespace runtime::stall_spin {

constexpr int kThreads = 8;
constexpr int kSamples = 3;
constexpr uint32_t kSampleMs = 1000;
constexpr size_t kShownEntries = 32;
constexpr uint64_t kMaxEntries = 65536;

// From the entry's count read to the jump back to the pause; -1 is any byte.
constexpr int kLoop[] = {0x8b, 0x43, 0x20, 0x48, 0x89, 0xd9, 0x83, 0xf8, 0x01, 0x0f, 0x8e, -1,
                         -1,   -1,   -1,   0xf3, 0x90, 0x48, 0x8b, 0x47, 0x28, 0x4a, 0x8b, 0x1c,
                         0xf0, 0xf0, 0xff, 0x43, 0x20, 0xf0, 0xff, 0x49, 0x20, 0x75, 0xdd};
// With the release of the entry left behind and the jump after it.
constexpr size_t kLoopSize = std::size(kLoop) + 8;

// kLoop as a pattern for the scan that says whether this build has the loop.
inline constexpr const char *kLoopPattern =
    "8B 43 20 48 89 D9 83 F8 01 0F 8E ?? ?? ?? ?? F3 90 48 8B 47 28 4A 8B 1C F0 F0 FF 43 20 F0 FF 49 20 75 DD";

// kSamples rounds over `k` threads. `sample(j, rip, rdi)` is false for a thread that could not be read, one that has
// ended among them: `gone` takes it and the others go on.
template <class Sample, class Shown, class Gone, class Pause, class Stop>
void sample_rounds(int k, Sample &&sample, Shown &&shown, Gone &&gone, Pause &&pause, Stop &&stop)
{
    for (int round = 0; round < kSamples; round++) {
        if (round)
            pause();
        for (int j = 0; j < k && !stop(); j++) {
            uint64_t rip = 0, rdi = 0;
            if (sample(j, rip, rdi))
                shown(j, round, rip, rdi);
            else
                gone(j, round);
        }
    }
}

// `read(at, out, n)` copies n bytes or says no.
template <class Read> bool in_loop(Read &&read, uint64_t ip)
{
    constexpr size_t kBefore = kLoopSize - 1, kWindow = kBefore + std::size(kLoop);
    uint8_t b[kWindow];
    if (ip < kBefore || !read(ip - kBefore, b, kWindow))
        return false;
    for (size_t start = 0; start <= kBefore; start++) {
        size_t i = 0;
        while (i < std::size(kLoop) && (kLoop[i] < 0 || b[start + i] == kLoop[i]))
            i++;
        if (i == std::size(kLoop))
            return true;
    }
    return false;
}

struct Entry {
    bool read = false;
    uint64_t at = 0, vtable = 0;
    uint32_t count = 0;
};

struct Ring {
    uint64_t at = 0, begin = 0, end = 0, total = 0;
    uint32_t last = 0;
    bool last_read = false, list = false;
    size_t shown = 0;
    Entry entry[kShownEntries];
};

template <class T, class Read> bool fetch(Read &read, uint64_t at, T &v)
{
    return at && at + sizeof(T) > at && read(at, &v, sizeof(T));
}

template <class Read> void read_ring(Read &&read, uint64_t at, Ring &r)
{
    r = Ring{};
    r.at = at;
    r.last_read = fetch(read, at + 0x1c, r.last);
    if (!fetch(read, at + 0x28, r.begin) || !fetch(read, at + 0x30, r.end) || r.end < r.begin || (r.end - r.begin) % 8 ||
        (r.end - r.begin) / 8 > kMaxEntries)
        return;
    r.list = true;
    r.total = (r.end - r.begin) / 8;
    for (; r.shown < r.total && r.shown < kShownEntries; r.shown++) {
        Entry &e = r.entry[r.shown];
        if (!fetch(read, r.begin + r.shown * 8, e.at))
            break;
        e.read = fetch(read, e.at, e.vtable) && fetch(read, e.at + 0x20, e.count);
    }
}

inline size_t ring_text(const Ring &r, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("    ring rdi 0x%llx", (unsigned long long)r.at);
    if (r.last_read)
        o.put(", [rdi+0x1c] %u", r.last);
    else
        o.put(", [rdi+0x1c] not readable");
    if (!r.list) {
        o.put(", the entry list [rdi+0x28..0x30] is not readable or not a list (0x%llx to 0x%llx)\n", (unsigned long long)r.begin,
              (unsigned long long)r.end);
        return o.size();
    }
    o.put(", entry list [rdi+0x28..0x30] 0x%llx to 0x%llx: %llu\n", (unsigned long long)r.begin, (unsigned long long)r.end,
          (unsigned long long)r.total);
    for (size_t i = 0; i < r.shown; i++) {
        const Entry &e = r.entry[i];
        if (e.read)
            o.put("      [%zu] 0x%llx, vtable 0x%llx, count +0x20 %u\n", i, (unsigned long long)e.at,
                  (unsigned long long)e.vtable, e.count);
        else
            o.put("      [%zu] 0x%llx, not readable\n", i, (unsigned long long)e.at);
    }
    if (r.shown < r.total)
        o.put("      %llu more not shown\n", (unsigned long long)(r.total - r.shown));
    return o.size();
}

// The threads to sample: those in the ring wait first, then the other threads not in a wait, game code ahead.
inline int pick(const stall_order::Thread *t, const bool *loop, int n, int (&out)[kThreads])
{
    int k = 0;
    for (int i = 0; i < n && k < kThreads; i++)
        if (t[i].read && loop[i])
            out[k++] = i;
    for (int pass = 0; pass < 2; pass++)
        for (int i = 0; i < n && k < kThreads; i++)
            if (t[i].read && !loop[i] && !t[i].waiting && t[i].game == (pass == 0))
                out[k++] = i;
    return k;
}

}
