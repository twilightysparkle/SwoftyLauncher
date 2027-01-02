#pragma once
// career.season_rollover: the pre-season start deadline (1 January) builds the game's settings and takes today's year
// being the settings' first season (2024) for a career in its first season, which skips the change of season. A career
// of an earlier season (a season pack's) then stays on 1 January 2024 with no 2024 season. For such a career alone the
// first season is set aside; a career that started in 2024 never has a current season before it.
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace f1m {

constexpr int64_t GAME_FIRST_SEASON = 2024;
constexpr size_t SETTINGS_FIRST_SEASON = 8;

inline bool season_before_game(int64_t current_season) { return current_season > 1900 && current_season < GAME_FIRST_SEASON; }

// SWOFTY_F1M_SEASON_ROLLOVER=0 (or off) leaves the game as it is.
inline bool season_rollover_off(const char *value)
{
    return value && (std::strcmp(value, "0") == 0 || std::strcmp(value, "off") == 0);
}

// What the pre-season start running on this thread is working on: its database, and whether its career's season was
// before 2024 when the season change was let through.
struct Preseason {
    uintptr_t dbm = 0;
    bool earlier = false;
};

// Holds `now` for one run of the pre-season start and puts back what it was, however the run is left.
class PreseasonScope {
public:
    PreseasonScope(Preseason &now, uintptr_t dbm) : now_(now), outer_(now) { now_ = {dbm, false}; }
    ~PreseasonScope() { now_ = outer_; }
    PreseasonScope(const PreseasonScope &) = delete;
    PreseasonScope &operator=(const PreseasonScope &) = delete;

private:
    Preseason &now_;
    Preseason outer_;
};

// The flag the pre-season start gives ResetAvailableSponsorPackages: "the season is 2024", read after the change, which
// makes it leave team 32 without packages because a new career made them just before. A career that reaches 2024 from an
// earlier season has none made, so for it the flag is cleared.
inline bool keep_first_season_flag(const Preseason &run, uintptr_t dbm, bool flag)
{
    return flag && !(run.earlier && run.dbm == dbm);
}

constexpr int64_t CUSTOM_TEAM = 32;

// career.board_objectives: the pre-season start's two board objective generators also leave team 32 out when the season
// is a career's first, because a new career made its objectives itself. A career that reaches 2024 from an earlier
// season has none made: without a 2024 season objective its board counts every race as far below target.
inline bool make_first_season_objective(const Preseason &run, uintptr_t dbm, int64_t season, int64_t skipped, int64_t team)
{
    return run.earlier && run.dbm == dbm && season == skipped && team == CUSTOM_TEAM;
}

} // namespace f1m
