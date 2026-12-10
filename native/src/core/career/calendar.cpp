#include "core/runtime/runtime.hpp"

#include <swofty/mixin.hpp>

#include <mutex>
#include <string>
#include <vector>

#include "core/apply/tracks/base.hpp"
#include "core/career/calendar_logic.hpp"
#include "core/registry/table.hpp"

// A data career's calendar (docs/std/systems/career.md "Calendars"). Every career content that has a calendar races it
// through one game setup mode, swofty_career (addons/swoftymod/db/core.json). That mode has one track list,
// swofty_career_calendar, a copy of the 2026 list with every 2026 race weekend, and three season length rows that name it.
// Before a career is created, and at each Team HQ of a data-only career, the core writes the content's calendar into
// that list in place: the count of its rounds, each round's race weekend event in order, and the rows' track counts. A
// round whose venue no installed track provides, or whose track has no race weekend event in the game, is left out.

namespace {

namespace reg = swofty_core::registry;
namespace t = swofty_core::apply::tracks;
namespace cal = career::calendar;
using runtime::GamedbCell;

std::mutex mu;
std::string applied_group;
std::string applied_text;

std::string data_group_of(const reg::Record &r)
{
    reg::Store &st = reg::store();
    std::string group = std::string(r.value["data_group"].as_string());
    if (group.empty() && r.value["mode"].is_string()) {
        reg::Record mode = st.get("career.mode", std::string(r.value["mode"].as_string()));
        if (mode.status == reg::Status::ok)
            group = std::string(mode.value["data_group"].as_string());
    }
    return group;
}

std::string calendar_ref(const std::string &group)
{
    reg::Store &st = reg::store();
    for (auto &id : st.list("career.content", "")) {
        reg::Record r = st.get("career.content", id);
        if (r.status != reg::Status::ok || data_group_of(r) != group)
            continue;
        if (r.value["calendar"].is_string() && !r.value["calendar"].as_string().empty())
            return std::string(r.value["calendar"].as_string());
    }
    std::string ref;
    int first = 0;
    reg::Context ctx = st.context();
    ctx.data_group = group;
    for (auto &id : st.list("career.season", "")) {
        reg::Record r = st.get_live("career.season", id, ctx);
        if (r.status != reg::Status::ok || r.value["data_group"].as_string() != group || !r.value["calendar"].is_string())
            continue;
        int year = r.value["year"].is_int() ? int(r.value["year"].as_int()) : 0;
        if (ref.empty() || year < first)
            ref = std::string(r.value["calendar"].as_string()), first = year;
    }
    return ref;
}

std::vector<std::string> known_events()
{
    std::vector<std::string> out;
    GamedbCell n;
    if (!runtime::gamedb_read_row(cal::TABLE, cal::SOURCE_LIST, "_fixed_event_reference_instancecount_", n) || !n.is_int)
        return out;
    for (int64_t i = 0; i < n.i && i < 64; i++) {
        GamedbCell c;
        if (runtime::gamedb_read_row(cal::TABLE, cal::SOURCE_LIST, cal::field_event(size_t(i)), c) && !c.text.empty())
            out.push_back(c.text);
    }
    return out;
}

bool apply(const std::string &group, bool force, const char *why)
{
    std::lock_guard<std::mutex> g(mu);
    if (!force && group == applied_group)
        return true;
    std::string ref = calendar_ref(group);
    if (ref.empty())
        return false;
    reg::Record rec = reg::store().get("career.calendar", ref);
    if (rec.status != reg::Status::ok) {
        swofty::log("[career] calendar %s of data group %s: no career.calendar record; the game's own calendar stays (%s)",
                    ref.c_str(), group.c_str(), why);
        return false;
    }
    std::vector<cal::Round> rounds;
    const auto &listed = rec.value["rounds"];
    for (size_t i = 0; i < listed.size(); i++) {
        const auto &r = listed[i];
        rounds.push_back({r["round"].is_int() ? int(r["round"].as_int()) : int(i) + 1, std::string(r["venue"].as_string())});
    }
    const t::Base &base = t::base();
    if (!base.ready) {
        swofty::log("[career] calendar %s of data group %s: the track registry is not ready (%s)", ref.c_str(), group.c_str(),
                    why);
        return false;
    }
    std::vector<std::string> known = known_events();
    if (known.empty()) {
        swofty::log("[career] calendar %s of data group %s: the game's %s list is unreadable (%s)", ref.c_str(), group.c_str(),
                    cal::SOURCE_LIST, why);
        return false;
    }
    cal::Plan plan = cal::plan(rounds, known, [&](const std::string &venue) {
        const t::BaseTrack *tr = base.resolve(venue);
        return cal::Resolved{tr != nullptr, tr ? tr->code : std::string()};
    });
    if (plan.events.empty()) {
        swofty::log("[career] calendar %s of data group %s: no round has a venue and a race weekend event; the game's own "
                    "calendar stays (%s)",
                    ref.c_str(), group.c_str(), cal::summary(plan, rounds.size()).c_str());
        return false;
    }
    std::vector<GamedbCell> cells;
    GamedbCell count;
    count.field = "_fixed_event_reference_instancecount_", count.is_int = true, count.i = int64_t(plan.events.size());
    cells.push_back(count);
    for (size_t i = 0; i < plan.events.size(); i++) {
        GamedbCell c;
        c.field = cal::field_event(i), c.text = plan.events[i];
        cells.push_back(c);
    }
    std::string error;
    if (!runtime::gamedb_write_row(cal::TABLE, cal::LIST, cells, error)) {
        swofty::log("[career] calendar %s of data group %s: the list was not written: %s", ref.c_str(), group.c_str(),
                    error.c_str());
        return false;
    }
    for (const char *row : cal::LENGTH_ROWS) {
        GamedbCell len;
        len.field = "max_num_tracks", len.is_int = true, len.i = int64_t(plan.events.size());
        if (!runtime::gamedb_write_row(cal::LENGTH_TABLE, row, {len}, error)) {
            swofty::log("[career] calendar %s of data group %s: season length row %s was not written: %s", ref.c_str(),
                        group.c_str(), row, error.c_str());
            return false;
        }
    }
    std::string codes;
    for (auto &c : plan.codes)
        codes += (codes.empty() ? "" : " ") + c;
    std::string text = ref + ": " + cal::summary(plan, rounds.size()) + ": " + codes;
    applied_group = group;
    if (force || text != applied_text)
        swofty::log("[career] calendar of data group %s (%s): %s", group.c_str(), why, text.c_str());
    applied_text = text;
    return true;
}

}

namespace runtime {

bool career_calendar_apply(const std::string &data_group, const char *why) { return apply(data_group, false, why); }

void career_calendar_pressed(const std::string &data_group)
{
    if (!data_group.empty())
        apply(data_group, true, "career tile pressed");
}

}
