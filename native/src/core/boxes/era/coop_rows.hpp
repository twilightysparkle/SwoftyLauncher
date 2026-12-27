#pragma once

#include "core/boxes/era/continue_pick.hpp"
#include "core/boxes/era/session_trace.hpp"
#include "core/boxes/era/time_trial.hpp"

#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <string_view>

namespace runtime::era {

// How many of a Co-op career's teams and cars this PC does not have (diagnostic, read only). The save names both by the
// stat ids of the PC that saved it, so with other add-on numbers the entrants of the running game mode (+0x2e0) name rows
// the entrants system (+0xf78) has no record for. Its tables hold one 0x10-byte slot per stat id with the record at +8,
// kind 0 (the database's rows) first. A record that is there can still be another season's: this counts only what is
// missing, in the list as it is at that moment. It does not say the list is complete.
constexpr size_t MGR_ENTRANTS_SYSTEM = 0xf78;
// 1 while the game changes the list (from its code).
constexpr size_t MGR_LIST_CHANGING = 0x2f8;
constexpr size_t TEAM_TABLES = 0x2c8;
constexpr size_t VEHICLE_TABLES = 0x328;
constexpr size_t ROW_SLOTS_BEGIN = 0x8;
constexpr size_t ROW_SLOTS_END = 0x10;
constexpr size_t ROW_SLOT = 0x10;
constexpr size_t ROW_SLOT_RECORD = 0x8;
constexpr size_t COOP_ROW_IDS = 24;
// A career's list holds its reserves and free agents beside the race seats: 77 to 212 entrants in players' logs, where a
// grid's own list stops at MAX_LIST_ENTRANTS. Only this check reads that far.
constexpr size_t MAX_CAREER_ENTRANTS = 1024;

struct RowCount {
    size_t named = 0, missing = 0, unread = 0;
    std::set<uint16_t> ids;
};

struct CoopRows {
    int64_t entrants = -1;
    // The list's size in bytes, -1 when it could not be read.
    int64_t bytes = -1;
    // The byte at MGR_LIST_CHANGING, -1 when it could not be read.
    int changing = -1;
    RowCount teams, cars;
};

// `read(address, value)` reads one value of the game's memory and says whether it could.
template <class Read> void count_row(Read &read, uintptr_t entrant, size_t ref, uintptr_t system, size_t tables, RowCount &out)
{
    uint8_t kind = 0;
    uint16_t id = NO_TEAM;
    if (!read(entrant + ref - 2, kind) || !read(entrant + ref, id)) {
        ++out.unread;
        return;
    }
    // A custom team or car is no row of the database, and an empty seat names none.
    if (kind || id == NO_TEAM)
        return;
    ++out.named;
    uintptr_t table = 0, begin = 0, end = 0, record = 0;
    if (!system || !read(system + tables, table) || !table || !read(table + ROW_SLOTS_BEGIN, begin) ||
        !read(table + ROW_SLOTS_END, end) || !begin || end < begin || (end - begin) % ROW_SLOT) {
        ++out.unread;
        return;
    }
    if (id < (end - begin) / ROW_SLOT) {
        if (!read(begin + id * ROW_SLOT + ROW_SLOT_RECORD, record)) {
            ++out.unread;
            return;
        }
        if (record)
            return;
    }
    ++out.missing;
    out.ids.insert(id);
}

template <class Read> CoopRows coop_rows(Read read, uintptr_t manager)
{
    CoopRows out;
    uintptr_t begin = 0, end = 0, system = 0;
    uint8_t changing = 0;
    if (read(manager + MGR_LIST_CHANGING, changing))
        out.changing = changing;
    if (!read(manager + MGR_SESSION_BEGIN, begin) || !read(manager + MGR_SESSION_END, end))
        return out;
    out.bytes = int64_t(end - begin);
    out.entrants = entrant_count(begin, end, MAX_CAREER_ENTRANTS);
    if (!read(manager + MGR_ENTRANTS_SYSTEM, system))
        system = 0;
    for (int64_t i = 0; i < out.entrants; ++i) {
        uintptr_t entrant = begin + size_t(i) * ENTRANT_RECORD;
        count_row(read, entrant, ENTRANT_TEAM, system, TEAM_TABLES, out.teams);
        count_row(read, entrant, ENTRANT_VEHICLE_ID, system, VEHICLE_TABLES, out.cars);
    }
    return out;
}

inline std::string row_count_text(const RowCount &c, std::string_view what)
{
    if (!c.named && !c.unread)
        return std::string(what) + " not checked (no entrant names one)";
    std::string out = std::to_string(c.missing) + " of " + std::to_string(c.named) + " " + std::string(what);
    size_t n = 0;
    for (uint16_t id : c.ids) {
        if (n == COOP_ROW_IDS) {
            out += " and " + std::to_string(c.ids.size() - n) + " more";
            break;
        }
        out += (n++ ? "," : " (") + std::to_string(id);
    }
    if (n)
        out += ")";
    if (c.unread)
        out += " [" + std::to_string(c.unread) + " not read]";
    return out;
}

inline std::string changing_text(int changing)
{
    return ", list being changed: " + (changing < 0    ? std::string("not read")
                                       : changing == 0 ? std::string("no")
                                       : changing == 1 ? std::string("yes")
                                                       : "unknown value " + std::to_string(changing));
}

inline std::string coop_rows_line(std::string_view where, const CoopRows &r)
{
    std::string line = "co-op rows " + std::string(where) + ": ";
    if (r.entrants <= 0)
        return line + "not checked: no entrants found (list of " +
               (r.bytes < 0 ? std::string("unknown size") : std::to_string(r.bytes) + " bytes") + ")" + changing_text(r.changing);
    return line + "entrants " + count_text(r.entrants) + ", not loaded on this PC: " + row_count_text(r.teams, "teams") + ", " +
           row_count_text(r.cars, "cars") + changing_text(r.changing);
}

}
