#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>

namespace runtime::podium_nationality {

constexpr int LOG_FIRST = 8;
constexpr size_t PLACES = 3;

// The entrants system is [global] + SYSTEM; its nationality slots run from +ROWS_BEGIN to +ROWS_END, indexed by the
// nationality's stat id. A slot is 16 bytes with the row object at +8, null for an id with no row; the podium reads
// the object's flag material name at +FLAG.
constexpr uint64_t SYSTEM = 0x290;
constexpr uint64_t ROWS_BEGIN = 0x3e8;
constexpr uint64_t ROWS_END = 0x3f0;
constexpr uint64_t SLOT = 0x10;
constexpr uint64_t SLOT_ROW = 0x08;
constexpr uint64_t FLAG = 0x20;

// A driver's nationality is a byte.
constexpr uint64_t IDS = 256;
constexpr uint64_t BRITISH = 10;

struct Table {
    uint64_t begin = 0;
    uint64_t end = 0;
};

enum class Why { ok, past_table, empty_slot, no_flag, unreadable };

inline uint64_t rows(const Table &t)
{
    if (!t.begin || t.end < t.begin || (t.end - t.begin) % SLOT)
        return 0;
    const uint64_t n = (t.end - t.begin) / SLOT;
    return n > IDS * 16 ? 0 : n;
}

// Nothing of a slot past the table's end is read: whatever lies there is not a row.
template <class Read> Why check(Read read, const Table &t, uint64_t id)
{
    if (id >= rows(t))
        return Why::past_table;
    uint64_t row = 0, flag = 0;
    if (!read(t.begin + id * SLOT + SLOT_ROW, row))
        return Why::unreadable;
    if (!row)
        return Why::empty_slot;
    if (!read(row + FLAG, flag))
        return Why::unreadable;
    return flag ? Why::ok : Why::no_flag;
}

struct Pick {
    Why why = Why::ok;
    bool replace = false;
    uint64_t id = 0;
};

// British in place of an id with no row, else the table's first row. With no row at all the id is left alone.
template <class Read> Pick pick(Read read, const Table &t, uint64_t id)
{
    Pick p{check(read, t, id), false, id};
    if (p.why == Why::ok || !rows(t))
        return p;
    if (check(read, t, BRITISH) == Why::ok)
        return {p.why, true, BRITISH};
    for (uint64_t i = 0; i < rows(t) && i < IDS; ++i)
        if (check(read, t, i) == Why::ok)
            return {p.why, true, i};
    return p;
}

// A driver record's first dword: the key's type in the low half, the stat id in the high.
struct Driver {
    bool known = false;
    uint32_t key = 0;
};

inline const char *line(char *out, size_t size, size_t place, const Driver &driver, uint64_t id, const Table &t, const Pick &p)
{
    static constexpr const char *PLACE[PLACES] = {"1st", "2nd", "3rd"};
    char who[64] = "";
    if (driver.known)
        snprintf(who, sizeof who, " (driver key type %u, id %u)", unsigned(driver.key & 0xffff), unsigned(driver.key >> 16));
    char wrong[96];
    if (p.why == Why::past_table)
        snprintf(wrong, sizeof wrong, "is past the table of %llu ids", static_cast<unsigned long long>(rows(t)));
    else
        snprintf(wrong, sizeof wrong, "%s",
                 p.why == Why::empty_slot ? "has no row in the table"
                 : p.why == Why::no_flag  ? "has a row with no flag"
                                          : "has a row that cannot be read");
    char then[64];
    if (p.replace)
        snprintf(then, sizeof then, "the scene uses nationality id %llu", static_cast<unsigned long long>(p.id));
    else
        snprintf(then, sizeof then, "there is no row to use instead");
    snprintf(out, size, "%s place%s has nationality id %llu, which %s; %s", PLACE[place < PLACES ? place : 0], who,
             static_cast<unsigned long long>(id), wrong, then);
    return out;
}

}
