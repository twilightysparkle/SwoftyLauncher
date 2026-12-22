#pragma once

#include <cstddef>
#include <cstdint>

// Who holds the critical section a thread waits for (stall_report.cpp). The wait's own argument is gone by the time a
// stack is read, but ntdll keeps the section's address in a non-volatile register or on its stack while it waits. So
// each address-like value in the waiter's registers and the top of its stack is read as an RTL_CRITICAL_SECTION, and it
// counts only when it is locked and its owner is another thread of the process. Slim locks and condition variables
// have no owner to read.

namespace runtime::stall_locks {

constexpr int kStackQwords = 64;

struct Section {
    uint64_t debug;
    int32_t lock_count;
    int32_t recursion;
    uint64_t owner;
    uint64_t semaphore;
    uint64_t spin;
};
static_assert(sizeof(Section) == 40);

inline bool address(uint64_t p) { return p >= 0x10000 && p < 0x7fffffff0000 && !(p & 7); }

// A free section's lock count is -1 on Windows and on Wine. Locked, Windows (since Vista) keeps it below -1 with bit 0
// clear. Wine (dlls/ntdll/sync.c) counts up from -1, one for each entry of the owner and one for each waiter, so with a
// thread waiting it is at least the recursion count; its owner clears the recursion count and the owner before it
// counts down.
inline bool locked(const Section &s)
{
    return s.lock_count < 0 ? !(s.lock_count & 1) : s.lock_count >= s.recursion && s.lock_count <= 0xffff;
}

inline bool held(const Section &s, uint32_t waiter, const uint32_t *tids, int n)
{
    if (!locked(s) || s.recursion < 1 || s.recursion > 0xffff || s.owner > 0xffffffffull || s.owner == waiter ||
        !(s.debug == ~0ull || s.debug == 0 || address(s.debug)))
        return false;
    for (int i = 0; i < n; i++)
        if (tids[i] == s.owner)
            return true;
    return false;
}

// The first value of v that is a held section, or -1. read(address, section) fails instead of faulting.
template <class Read>
int find(const uint64_t *v, int n, uint32_t waiter, const uint32_t *tids, int ntids, Read read, Section &out)
{
    for (int i = 0; i < n; i++) {
        bool again = false;
        for (int j = 0; j < i && !again; j++)
            again = v[j] == v[i];
        if (!again && address(v[i]) && read(v[i], out) && held(out, waiter, tids, ntids))
            return i;
    }
    return -1;
}

// Length of the ring of waits that starts and ends at thread i, or 0. owner[i] is the index of the thread that holds
// what thread i waits for, or -1.
inline int ring(const int *owner, int n, int i)
{
    int at = i;
    for (int k = 1; k <= n; k++) {
        at = at >= 0 && at < n ? owner[at] : -1;
        if (at < 0)
            return 0;
        if (at == i)
            return k;
    }
    return 0;
}

}
