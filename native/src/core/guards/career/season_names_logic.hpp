#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

// A finished season's team names (season_names.cpp), without the game. A season results row names its team by the
// game's team key, so it shows whatever that team is called now; the career.season record of the season's year says
// which team identity held the key's career slot then.

namespace runtime::season_names {

using swofty::json::Value;

constexpr uint32_t MOST_SEASONS = 128;

// Whether a row is one whose name may be replaced: an earlier season's, for which the game writes a team name.
inline bool past(bool shows_current_season, bool writes_no_name, uint32_t season, uint32_t current)
{
    return !shows_current_season && !writes_no_name && season < current && current < MOST_SEASONS;
}

// How a career's years run, as its owner said: from `start`, one a season, or `start` every season.
struct Clock {
    int start = 0;
    bool single = false;
};

struct Year {
    int year = 0;
    bool worked_out = false;
};

// The year of the earlier season `season`. `recorded(i)` is the year reported for season index i, 0 for none; a
// recorded year always counts. Otherwise the clock gives it: never later than the current season's recorded year
// (a career can stay in its last year), and only when every recorded year agrees with it. 0 when not certain.
template <class Recorded> Year year_of(uint32_t season, uint32_t current, const Clock *clock, Recorded &&recorded)
{
    if (const int year = recorded(int(season)))
        return {year, false};
    if (!clock || clock->start <= 0 || season >= current || current >= MOST_SEASONS)
        return {};
    const int now = recorded(int(current));
    if (!now)
        return {};
    auto by_clock = [&](uint32_t i) { return clock->single ? clock->start : std::min(clock->start + int(i), now); };
    for (uint32_t i = 0; i <= current; ++i)
        if (const int year = recorded(int(i)); year && year != by_clock(i))
            return {};
    return {by_clock(season), true};
}

// Whether the championship the recorded years are counted by is in the season the screen calls current; `counted` is
// -1 when it can't be read.
inline bool same_season(int counted, uint32_t current) { return counted >= 0 && uint32_t(counted) == current; }

// Whether `caller` may say how the loaded career's years run: only the addon that owns its data group, with a start
// year that can be one.
enum class ClockCall { ok, invalid, late, refused };

inline ClockCall clock_call(std::string_view career, std::string_view owner, std::string_view caller, int start_year)
{
    if (start_year < 1950 || start_year > 2100)
        return ClockCall::invalid;
    if (career.empty())
        return ClockCall::late;
    return owner == caller && !owner.empty() ? ClockCall::ok : ClockCall::refused;
}

// The career slot, from 1, of a team key: a database team's (kind 0) stat id in the data group's slot table
// (career::set_slots); 0 for none.
inline int slot_of(uint32_t team_key, const std::vector<uint32_t> &slot_teams)
{
    if (team_key & 0xff)
        return 0;
    for (size_t i = 0; i < slot_teams.size(); ++i)
        if (slot_teams[i] && slot_teams[i] == team_key >> 16)
            return int(i + 1);
    return 0;
}

// What the season record's team in `slot` is called: its identity's names.title as the game's team row holds it (a
// lang key, or a literal). `identity(id)` is that team.identity record, or a null value for one that isn't there. The
// first alternative of the slot's team ref that is there counts. One of the game's own teams counts only ahead of
// the ref's constructor/ id, where it is the team that season races (the 2025 season's are the game's); after it,
// it is only a fallback slot row. Empty for no such slot or alternative.
template <class Identity> std::string name_of(const Value &season, int slot, Identity &&identity)
{
    const swofty::json::Array *teams = season["teams"].if_array();
    if (!teams || slot <= 0)
        return {};
    for (const Value &team : *teams) {
        if (!team["slot"].is_int() || team["slot"].as_int() != slot)
            continue;
        std::string_view chain = team["team"].as_string();
        bool past_constructor = false;
        while (!chain.empty()) {
            const size_t bar = chain.find('|');
            std::string id(chain.substr(0, bar));
            chain = bar == std::string_view::npos ? std::string_view() : chain.substr(bar + 1);
            if (!id.empty() && id.back() == '?')
                id.pop_back();
            if (id.empty() || (past_constructor && id.rfind("game/", 0) == 0))
                continue;
            past_constructor = past_constructor || id.rfind("constructor/", 0) == 0;
            const Value record = identity(id);
            if (!record.is_object())
                continue;
            const Value &title = record["names"]["title"];
            if (title.is_string())
                return std::string(title.as_string());
            return title.is_object() ? std::string(title["literal"].as_string()) : std::string();
        }
        return {};
    }
    return {};
}

}
