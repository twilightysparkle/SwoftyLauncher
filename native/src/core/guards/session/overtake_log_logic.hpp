#pragma once
#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::overtake_log {

inline constexpr uint64_t STATE_MAX = 0xffff;
inline constexpr uint64_t COUNT_BYTES = 8;
inline constexpr uint64_t ENTRY_BYTES = 13;
inline constexpr size_t GAME_LISTS = 26;
inline constexpr size_t MAX_LISTS = 64;

struct Entry {
    uint8_t other;
    uint32_t a, b, c;
};
static_assert(sizeof(Entry) == 0x10);

struct List {
    uint64_t count;
    void *alloc;
    Entry *begin, *end, *cap;
};
static_assert(sizeof(List) == 0x28);

inline uint64_t held(const List &l) { return l.begin && l.end > l.begin ? uint64_t(l.end - l.begin) : 0; }

inline bool readable_shape(size_t lists) { return lists >= GAME_LISTS && lists <= MAX_LISTS; }

inline uint64_t state_bytes(size_t lists, uint64_t entries) { return COUNT_BYTES * (1 + lists) + ENTRY_BYTES * entries; }

// The most entries whose keyframe state still has a size of 16 bits.
inline uint64_t entry_limit(size_t lists)
{
    const uint64_t counts = state_bytes(lists, 0);
    return counts < STATE_MAX ? (STATE_MAX - counts) / ENTRY_BYTES : 0;
}

inline uint64_t total(const uint64_t *counts, size_t n)
{
    uint64_t sum = 0;
    for (size_t i = 0; i < n; i++)
        sum = counts[i] > UINT64_MAX - sum ? UINT64_MAX : sum + counts[i];
    return sum;
}

// The largest per-car count that keeps the sum of min(count, level) within the limit: a car below it keeps every entry.
inline uint64_t level(const uint64_t *counts, size_t n, uint64_t limit)
{
    uint64_t lo = 0, hi = limit;
    while (lo < hi) {
        const uint64_t mid = lo + (hi - lo + 1) / 2;
        uint64_t sum = 0;
        for (size_t i = 0; i < n; i++)
            sum += std::min(counts[i], mid);
        if (sum <= limit)
            lo = mid;
        else
            hi = mid - 1;
    }
    return lo;
}

// Copies the lists to `shadow` with counts the state has room for; false when every entry fits and nothing changes.
inline bool limit(const List *lists, size_t n, List *shadow, uint64_t &entries, uint64_t &per_car)
{
    if (!readable_shape(n))
        return false;
    uint64_t counts[MAX_LISTS];
    for (size_t i = 0; i < n; i++)
        counts[i] = lists[i].count;
    entries = total(counts, n);
    const uint64_t most = entry_limit(n);
    if (entries <= most)
        return false;
    for (size_t i = 0; i < n; i++)
        counts[i] = std::min(counts[i], held(lists[i]));
    per_car = level(counts, n, most);
    for (size_t i = 0; i < n; i++) {
        shadow[i] = lists[i];
        shadow[i].count = std::min(counts[i], per_car);
    }
    return true;
}

// What the game's keyframe writer does after it: a list longer than its count (a flashback set it back) is cut to it,
// and a count past the end of its list is lowered to the entries it has.
inline void trim(List *lists, size_t n)
{
    for (size_t i = 0; i < n; i++)
        if (lists[i].count < held(lists[i]))
            lists[i].end = lists[i].begin + lists[i].count;
        else
            lists[i].count = held(lists[i]);
}

inline bool too_large(uint64_t pos, uint64_t base) { return pos > base && pos - base > STATE_MAX; }

struct Once {
    std::atomic<bool> on{false};

    bool enter() { return !on.exchange(true, std::memory_order_relaxed); }
    void leave() { on.store(false, std::memory_order_relaxed); }
};

inline std::string limited_line(uint64_t entries, size_t lists, uint64_t per_car)
{
    char out[256];
    std::snprintf(out, sizeof out,
                  "[replay] overtake log: %llu overtakes need %llu bytes of replay state, more than the %llu a replay can hold; "
                  "replay and flashback keep the first %llu of each car",
                  static_cast<unsigned long long>(entries), static_cast<unsigned long long>(state_bytes(lists, entries)),
                  static_cast<unsigned long long>(STATE_MAX), static_cast<unsigned long long>(per_car));
    return out;
}

inline std::string dropped_line(const std::string &recordable, uint64_t state, int64_t cars)
{
    char out[256], count[24] = "?";
    if (cars >= 0)
        std::snprintf(count, sizeof count, "%lld", static_cast<long long>(cars));
    std::snprintf(out, sizeof out,
                  "[replay] keyframe: %s wrote %llu bytes with %s cars in the session, more than the %llu a replay can hold; its "
                  "state is left out of this keyframe",
                  recordable.empty() ? "?" : recordable.c_str(), static_cast<unsigned long long>(state), count,
                  static_cast<unsigned long long>(STATE_MAX));
    return out;
}

}
