#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::team_move_sort {

constexpr uintptr_t FIRST_KEY_AT = 0x5a;
constexpr uintptr_t COMPARE_AT = 0xa1;
constexpr uintptr_t EXIT_FROM_COMPARE = 0x19;
constexpr uint64_t FIRST_VALUE = 0x40;
constexpr uint64_t FIRST_HAS = 0x44;
constexpr uint64_t SECOND_VALUE = 0x38;
constexpr uint64_t SECOND_HAS = 0x3c;
constexpr size_t MAX_KEYS = 8;
constexpr uint64_t SORT_GAP_MS = 1500;
constexpr int LOG_LIMIT = 24;

struct Ranking {
    int32_t value = 0;
    bool has = false;
};

inline bool both(const Ranking &a, const Ranking &b) { return a.has && b.has; }

inline bool less(const Ranking &a, const Ranking &b)
{
    if (!a.has)
        return false;
    if (!b.has)
        return true;
    return a.value < b.value;
}

inline uint32_t team_id(uint32_t key) { return key >> 16; }

inline uint32_t team_index(uint32_t key) { return key & 0xff; }

struct Note {
    bool log = false;
    size_t nth = 0;
    uint64_t guarded = 0;
};

class SortLog {
public:
    Note missing(uint32_t key, uint64_t now_ms)
    {
        if (!started || now_ms - last_ms > SORT_GAP_MS)
            n = 0;
        started = true;
        last_ms = now_ms;
        guarded_total++;
        Note out;
        out.guarded = guarded_total;
        for (size_t i = 0; i < n; i++)
            if (keys[i] == key)
                return out;
        if (n >= MAX_KEYS || logged >= LOG_LIMIT)
            return out;
        keys[n++] = key;
        logged++;
        out.log = true;
        out.nth = n;
        return out;
    }

private:
    uint32_t keys[MAX_KEYS] = {};
    size_t n = 0;
    uint64_t last_ms = 0;
    uint64_t guarded_total = 0;
    int logged = 0;
    bool started = false;
};

inline std::string describe(uint32_t key, const Note &note)
{
    char out[256];
    snprintf(out, sizeof out,
             "team-move sort: team key 0x%08x (id %u, index %u) has no ranking entry; sorted last (missing key %zu of this "
             "sort, %llu comparison(s) guarded since load)",
             key, team_id(key), team_index(key), note.nth, (unsigned long long)note.guarded);
    return out;
}

}
