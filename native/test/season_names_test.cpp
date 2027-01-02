#include "core/guards/career/season_names_logic.hpp"

#include <cstdio>
#include <map>
#include <string>
#include <vector>

namespace sn = runtime::season_names;
using sn::Value;

namespace {

int failed = 0;

void check(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        ++failed;
    }
}

Value team(int slot, const char *ref)
{
    Value t = Value::object();
    t["slot"] = Value(slot);
    t["team"] = Value(ref);
    return t;
}

Value identity(const Value &title)
{
    Value names = Value::object();
    names["title"] = title;
    Value r = Value::object();
    r["names"] = names;
    return r;
}

}

int main()
{
    const std::vector<uint32_t> slots{169, 167, 0, 185};
    check(sn::slot_of(169u << 16, slots) == 1, "the first slot's team");
    check(sn::slot_of(185u << 16, slots) == 4, "a later slot's team");
    check(sn::slot_of((169u << 16) | 1, slots) == 0, "a custom team with the same number is not the database team");
    check(sn::slot_of(0, slots) == 0, "no stat id takes no slot, an empty slot included");
    check(sn::slot_of(200u << 16, slots) == 0, "a team outside the table");
    check(sn::slot_of(169u << 16, {}) == 0, "a career with no slot table");

    check(sn::past(false, false, 0, 1), "an earlier season");
    check(!sn::past(true, false, 0, 1), "a row the game builds for the current season");
    check(!sn::past(false, true, 0, 1), "a row the game writes no team name for");
    check(!sn::past(false, false, 1, 1), "the current season");
    check(!sn::past(false, false, 2, 1), "a season not reached");
    check(!sn::past(false, false, 0, 0xffffffffu), "a current season that cannot be one");

    std::map<int, int> years{{2, 2010}};
    auto recorded = [&](int i) { return years.count(i) ? years[i] : 0; };
    const sn::Clock from2008{2008, false}, single2010{2010, true};
    auto is = [&](uint32_t season, uint32_t current, const sn::Clock *clock, int year, bool worked_out) {
        const sn::Year y = sn::year_of(season, current, clock, recorded);
        return y.year == year && y.worked_out == worked_out;
    };
    check(is(0, 2, &from2008, 2008, true), "a year a season from the start year");
    check(is(1, 2, &from2008, 2009, true), "the season after the first");
    check(is(0, 2, &single2010, 2010, true), "a single season career keeps its year");
    check(is(0, 2, nullptr, 0, false), "no clock: only recorded years");
    years[0] = 2008;
    check(is(0, 2, nullptr, 2008, false), "a recorded year needs no clock");
    check(is(1, 2, &single2010, 0, false), "a recorded year against the clock leaves the others unknown");
    check(is(0, 2, &single2010, 2008, false), "a recorded year wins over the clock");
    years = {};
    check(is(0, 2, &from2008, 0, false), "no current year: nothing caps the clock");
    years = {{20, 2026}};
    const sn::Clock from2015{2015, false};
    check(is(10, 20, &from2015, 2025, true), "the last season before the cap");
    check(is(15, 20, &from2015, 2026, true), "a career that stays in its last year");
    years = {{2, 2012}};
    check(is(0, 2, &from2008, 0, false), "a clock the current year contradicts");

    check(sn::same_season(1, 1), "the championship the years are counted by");
    check(!sn::same_season(0, 1), "another championship's season");
    check(!sn::same_season(-1, 0xffffffffu), "no championship read");

    check(sn::clock_call("career", "pack", "pack", 2008) == sn::ClockCall::ok, "the data group's owner");
    check(sn::clock_call("career", "pack", "other", 2008) == sn::ClockCall::refused, "another addon");
    check(sn::clock_call("career", "", "", 2008) == sn::ClockCall::refused, "a career no addon owns");
    check(sn::clock_call("", "pack", "pack", 2008) == sn::ClockCall::late, "no career loaded");
    check(sn::clock_call("career", "pack", "pack", 1949) == sn::ClockCall::invalid, "a year before the first season");
    check(sn::clock_call("career", "pack", "pack", 2101) == sn::ClockCall::invalid, "a year too far on");

    Value teams = Value::array();
    teams.push_back(team(1, "pack/old_one|game/mercedes|constructor/old_one?"));
    teams.push_back(team(2, "missing/pack|constructor/two|game/ferrari?"));
    teams.push_back(team(3, "game/williams"));
    teams.push_back(team(4, "missing/pack?"));
    teams.push_back(team(6, "game/sauber|constructor/two?"));
    teams.push_back(team(7, "missing/pack|constructor/nobody|game/mercedes?"));
    teams.push_back(team(8, "missing/pack|game/ferrari|constructor/two?"));
    Value season = Value::object();
    season["teams"] = teams;

    Value literal = Value::object();
    literal["literal"] = Value("Constructor Two");
    auto records = [&](const std::string &id) {
        if (id == "pack/old_one")
            return identity(Value("lng_pack_old_one"));
        if (id == "constructor/two")
            return identity(literal);
        if (id.rfind("game/", 0) == 0)
            return identity(Value("lng_team_today"));
        return Value();
    };
    check(sn::name_of(season, 1, records) == "lng_pack_old_one", "the pack's name for that year");
    check(sn::name_of(season, 2, records) == "Constructor Two", "the next name when the pack is not there");
    check(sn::name_of(season, 3, records) == "lng_team_today", "a game team as the season's own");
    check(sn::name_of(season, 6, records) == "lng_team_today", "the season's game team before its constructor");
    check(sn::name_of(season, 7, records).empty(), "a fallback slot row is not that year's team");
    check(sn::name_of(season, 8, records) == "lng_team_today", "the season's game team when the pack is not there");
    check(sn::name_of(season, 4, records).empty(), "no identity there");
    check(sn::name_of(season, 5, records).empty(), "no such slot");
    check(sn::name_of(Value(), 1, records).empty(), "no season record");

    if (!failed)
        std::printf("season names: ok\n");
    return failed ? 1 : 0;
}
