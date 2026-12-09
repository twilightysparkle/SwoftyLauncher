#include "core/career/ops/power_units.hpp"

#include <cstring>
#include <string>
#include <vector>

#include "core/career/ops/entrants.hpp"
#include "core/career/ops/power_units_logic.hpp"
#include "core/career/ops/tables.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/pages.hpp"
#include "core/runtime/runtime.hpp"

// The power-unit records of the career's EngineManagementComponent after a seat move (power_units_logic.hpp).
//
// The component keeps one 0xa60-byte record per car at +0x2a0..+0x2a8: driver key +0x00, team key +0x04, then the seven
// part holders. The Vehicle workstation (Sess_PuPanel_BuildComponents) finds a driver's record by his key and lists
// nothing without one. The game re-hands a team's records to the drivers now holding its cars itself (0x1411cd810, vtable
// +0xf8, per the Career Editor's reading; no KB binding names it), from an event begin and from
// MessageDriverMovesFinalised, but the component does not take that message in Team HQ, so a move made there leaves the
// arriving driver without a record. This re-keys the records the way that walk does. Writes are gated on
// runtime::verified_build(); on another build the plan is logged and nothing is written.
namespace career::ops::live {

namespace {

constexpr const char *kClass = "EngineManagementComponent";
constexpr uintptr_t kDescName = 0x08;
constexpr uintptr_t kDescStride = 0x08;
constexpr uintptr_t kDescReach = 0x400;

bool names_class(uintptr_t desc)
{
    uintptr_t name = 0;
    std::string s;
    return mem::read(desc + kDescName, name) && name && mem::c_string(name, s, 64) && s == kClass;
}

uintptr_t descriptor()
{
    static uintptr_t found = 0;
    if (found)
        return found;
    uintptr_t anchor = bind("k_Career_EngineSuppliersComponentDesc");
    if (!anchor)
        return 0;
    for (uintptr_t d = 0; d <= kDescReach && !found; d += kDescStride)
        if (names_class(anchor - d))
            found = anchor - d;
        else if (names_class(anchor + d))
            found = anchor + d;
    return found;
}

uintptr_t engine_management()
{
    const SwoftyCareer *c = runtime::career_table();
    uintptr_t desc = descriptor();
    auto p =
        desc && c && c->component_by_desc ? reinterpret_cast<uintptr_t>(c->component_by_desc(reinterpret_cast<void *>(desc))) : 0;
    return p && mem::object_like(p) ? p : 0;
}

bool read_records(uintptr_t comp, uintptr_t &first, std::vector<pu::Record> &out)
{
    uintptr_t b = 0, e = 0;
    if (!mem::read(comp + pu::kRecordsBegin, b) || !mem::read(comp + pu::kRecordsEnd, e) || !b || e < b ||
        (e - b) % pu::kRecordSize || (e - b) / pu::kRecordSize > pu::kMaxRecords)
        return false;
    first = b;
    out.clear();
    for (uintptr_t r = b; r < e; r += pu::kRecordSize) {
        pu::Record x;
        if (!mem::read(r + pu::kRecordDriver, x.driver) || !mem::read(r + pu::kRecordTeam, x.team))
            return false;
        out.push_back(x);
    }
    return true;
}

bool write_driver(uintptr_t at, uint32_t key)
{
    if (!runtime::pages::read_write_span(at, sizeof key))
        return false;
    std::memcpy(reinterpret_cast<void *>(at), &key, sizeof key);
    return true;
}

std::vector<pu::Seat> seats_of(uintptr_t e)
{
    std::vector<pu::Seat> out;
    std::vector<Row> rows;
    if (!entrant_rows(e, rows))
        return out;
    for (auto &r : rows) {
        bool car = has_car(r.rec) && !teamless(r.rec);
        out.push_back({driver_of(r.rec), car ? r.rec.team_stat_id : pu::kNoKey, car});
    }
    return out;
}

std::string &last_report()
{
    static std::string text;
    return text;
}

void say(const std::string &text) { swofty::log("[career] %s", text.c_str()); }

}

PowerUnits follow_power_units(const char *why)
{
    PowerUnits res;
    uintptr_t e = entity();
    uintptr_t comp = e ? engine_management() : 0;
    uintptr_t first = 0;
    std::vector<pu::Record> records;
    if (!comp || !read_records(comp, first, records)) {
        if (e)
            say(std::string("power units (") + why + "): " + kClass + " or its records are not readable");
        return res;
    }
    res.found = true;
    auto seats = seats_of(e);
    labels();
    pu::Label drivers = [](uint32_t s) { return driver_name(s); }, teams = [](uint32_t s) { return team_name(s); };
    bool write = runtime::verified_build();
    auto moves = pu::plan(seats, records);
    std::vector<pu::Record> now = records;
    size_t done = 0;
    for (auto &m : moves) {
        std::string line = pu::move_line(why, m, now, drivers, teams);
        if (write && write_driver(first + m.record * pu::kRecordSize + pu::kRecordDriver, m.driver)) {
            now[m.record].driver = m.driver;
            ++done;
            say(line);
        } else {
            say(line + (write ? " (the write failed)" : " (not written: this build's record layout is not proven)"));
        }
    }
    res.moved = done;
    auto missing = pu::unpowered(seats, now);
    res.missing = missing.size();
    std::string report;
    if (done || !moves.empty())
        report = pu::summary_line(why, done, missing.size(), write);
    if (!missing.empty())
        report += (report.empty() ? "" : "\n") + pu::diagnostics_line(why, seats, now, missing, drivers, teams);
    if (!report.empty() && report != last_report()) {
        size_t at = 0;
        while (at <= report.size()) {
            size_t nl = report.find('\n', at);
            say(report.substr(at, nl == std::string::npos ? std::string::npos : nl - at));
            if (nl == std::string::npos)
                break;
            at = nl + 1;
        }
    }
    last_report() = report;
    return res;
}

void repair_power_units_on_hub() { follow_power_units("career load"); }

}
