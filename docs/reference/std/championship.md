---
title: Championship standings
description: The loaded career's drivers' and constructors' championships and the running session's points system, from any thread, with swofty/standings.hpp.
---

# Championship standings

The standings library gives the loaded career's current season: the drivers' and the constructors' championships in the game's order with the game's totals, each row's wins, podiums and points per round, and where the season is. The core reads them about once a second while a Driver Career or My Team career is loaded, and every call copies from that snapshot. The calls are cheap and work from any thread, a paint callback included. A title card, a points chart over the season or a "P3 in the championship" strap are a few lines. `points_system()` gives the points table the running session scores by, so a projection of the live race uses the career's own points instead of 25-18-15.

```cpp [native/src/champion.cpp]
#include <swofty/events.hpp>
#include <swofty/mixin.hpp>
#include <swofty/standings.hpp>

namespace standings = swofty::standings;

static void frame(double, void *)
{
    std::optional<standings::Season> s = standings::season();
    if (!s)
        return; // no career loaded, Grand Prix, or a core without the standings
    if (standings::complete(*s)) {
        std::vector<standings::Row> d = standings::drivers();
        if (!d.empty())
            swofty::log("[champion] driver %u (team %u, #%u) is champion with %d points and %d wins", d[0].driver,
                        d[0].team, d[0].race_number, d[0].points, d[0].wins);
    }
}

// points after each round of the top five drivers, for a chart
static void chart(const standings::Season &s)
{
    std::vector<standings::Row> d = standings::drivers();
    for (size_t i = 0; i < d.size() && i < 5; i++)
        for (int round = 1; round <= s.scored; round++)
            swofty::log("[chart] P%d after round %d: %d", d[i].position, round, standings::points_after(d[i], round));
}

SWOFTY_ON_LOAD
{
    swofty::events::on_frame(frame);
}
```

- **Header:** `swofty/standings.hpp`, namespace `swofty::standings`; host test fake `swofty/fake_standings.hpp`
- **Table:** the core export `SwoftyCoreStandings` (`SwoftyStandings`, table version 3; `points_system` is new in 2, `driver_kind` in 3); `SWOFTY_API_VERSION` is unchanged
- **Feature:** `career`, stable
- **Thread:** any thread; every call copies the core's snapshot

```cpp
namespace swofty::standings {

using Row = SwoftyStandingsRow;
using Season = SwoftyStandingsSeason;

bool available();                             // the core serves the standings on this build
std::optional<Season> season();               // where the season is
std::vector<Row> drivers();                   // the drivers' championship, leader first
std::vector<Row> constructors();              // the constructors' championship, leader first

bool is_player(const Row &r);                 // the player's driver or team
bool has_team(const Row &r);
bool complete(const Season &s);               // the last round's main race has results
int32_t points_in(const Row &r, int round);   // round is 1-based
int32_t points_after(const Row &r, int round);
const Row *find_driver(const std::vector<Row> &rows, uint32_t driver);
const Row *find_team(const std::vector<Row> &rows, uint32_t team);

struct PointsSystem {
    uint32_t source;                          // points_from_game or points_from_box
    int32_t preset;                           // the game's preset index; -1 from a box or when not known
    std::vector<int32_t> race, sprint;        // points per position, first place first; sprint empty with no sprint
    int32_t fastest_lap_bonus;                // 0 with no fastest lap point
    int32_t fastest_lap_limit;                // the lowest finishing position that earns it; 0 with none
    std::string box;                          // the box's rules.points id when source is points_from_box
};

std::optional<PointsSystem> points_system();  // the running session's; nothing with no session, or a core below table version 2
int32_t points_for(const std::vector<int32_t> &table, int position);          // 1-based; 0 outside the table
int32_t fastest_lap_points(const PointsSystem &p, int position);

}
```

## What a call answers

Every call answers empty with no career loaded (Grand Prix and the other modes included), before the core's first read of a career, on a core without the standings and on a build the read is not proven on. Steam 1.0.145, EA App 1.0.145 and the KB build are proven. While the career is busy (a line-up update, the step between two seasons) the calls keep answering the last read.

```cpp
struct SwoftyStandingsSeason {
    uint64_t seq;            // changes whenever the snapshot does
    uint32_t mode;           // SWOFTY_CAREER_DRIVER or SWOFTY_CAREER_MY_TEAM
    int32_t year;            // the season's year as the career's content reported it, 0 when none did
    int32_t season_index;    // 0 the career's first season
    int32_t round;           // 1-based: the weekend the career is at, the next race to run
    int32_t rounds;          // the season's weekend count; round and rounds are 0 while it has no built weekends
    int32_t scored;          // rounds with points or results
    int32_t raced;           // rounds whose main race has results
    uint32_t flags;          // SWOFTY_STANDINGS_COMPLETE: the last round's main race has results
    uint32_t drivers, constructors;   // the row counts
};

struct SwoftyStandingsRow {
    uint32_t driver;         // driver stat id; SWOFTY_STANDINGS_NONE in a constructors row
    uint32_t team;           // team stat id; SWOFTY_STANDINGS_NONE when the driver has no team
    int32_t position;        // 1-based
    int32_t points;          // the game's total
    int32_t wins, podiums;   // main-race finishes in first and in the top three
    uint8_t race_number;     // 0 when it is not known, and in constructors rows
    uint8_t flags;           // SWOFTY_STANDINGS_PLAYER
    uint8_t driver_kind;     // SWOFTY_STANDINGS_KIND_*, see Stat ids; 0 in constructors rows and on an older core
    int32_t round_points[SWOFTY_STANDINGS_MAX_ROUNDS];   // the points each round gave, calendar order
};
```

- **Order and totals:** the game's own tables. The drivers' totals include the [dropped scores](/std/systems/career#progressive-s-career-mode) rule; the constructors' count every result.
- **Before the first scored session:** `drivers()` is empty and `constructors()` holds the game's season-start order, every team on 0 points.
- **When a race counts:** the game adds a race to its tables when the session results screen opens; for a simulated race that is after the rewards screens. The next read, within a second, has it.
- **Rounds:** `round_points` holds a round's points sessions added up, the sprint included. A round past `SWOFTY_STANDINGS_MAX_ROUNDS` (32) counts in `points` only.
- **Wins and podiums:** finishes in the round's main race with a status that scores. The main race is the last race session of the weekend, so a sprint weekend's sprint is neither a win nor a podium.
- **Driver rows:** `team` and `race_number` are the driver's career row while he has a seat, else the team and number of the last round he raced.
- **Constructors rows:** a team's wins and podiums are those of the drivers it fielded in each round, from the weekend's own line-up, so a driver who changes team mid-season leaves his earlier podiums with his old team.
- **Stat ids:** `driver` and `team` are the game's stat ids, the upper 16 bits of its keys: the `stat_id` of the `entrants.drivers` and `entrants.teams` rows, as the [career operations](/std/systems/career) use them.
- **Driver kind:** a stat id is unique only within one of the game's driver tables, so two rows can hold the same `driver` (a created driver numbered 3 beside a database driver numbered 3). `driver_kind` is the table plus one: `SWOFTY_STANDINGS_KIND_DATABASE` (1) is a driver of the game database, a higher value a driver the game made at runtime, and `SWOFTY_STANDINGS_KIND_UNKNOWN` (0) a core below table version 3. Identify a driver by `driver` and `driver_kind` together; `find_driver` returns the first row with the stat id, whatever its kind.
- **Joining the session's car:** for a database driver the live state's `driver_id` is the same id. `driver_id` carries no kind, so join only database rows, `row.driver_kind == SWOFTY_STANDINGS_KIND_DATABASE && live::car_detail(v)->driver_id == row.driver`, and find the player's row with `standings::is_player`.

The core logs each change in the number of raced rounds, with both tables:

```text
[standings] season 0 (year 2026) round 4 of 24: 3 round(s) scored, 3 raced; main races 15,15,16,15,...
[standings] drivers: P1 d9 t3 #1 68 (2w 3p), P2 d7 t5 #44 50 (1w 3p), ...
[standings] constructors: P1 t3 102 (2w 4p), P2 t5 77 (1w 3p), ...
```

## The points system

`points_system()` answers for the session that is running, in every mode that scores a race: a Grand Prix, a Driver Career or My Team session, a box's session. It needs no career. A projection reads the table once per session and adds each driver's points for his running position.

```cpp
#include <swofty/standings.hpp>

namespace standings = swofty::standings;

int projected(int total, int position, bool fastest_lap)
{
    std::optional<standings::PointsSystem> p = standings::points_system();
    if (!p)
        return total; // no session, or a core without the points system
    total += standings::points_for(p->race, position);
    return fastest_lap ? total + standings::fastest_lap_points(*p, position) : total;
}
```

- **Race and sprint:** the points per finishing position, first place first, with the trailing zeros cut. `race.size()` is the positions that score; a sprint weekend's `sprint` is its sprint's table, empty with no sprint.
- **Fastest lap:** `fastest_lap_bonus` is the point it adds and `fastest_lap_limit` the lowest finishing position that earns it (10 in the game's rule). Both are 0 when the system has none.
- **Source:** `points_from_game` is one of the game's own presets, `preset` its index in the game's list. `points_from_box` is the preset a box's `rules.points` (a [`session.points`](/std/systems/sessions#rules-per-box) record) added, and `box` is the points rule's id. A career's season box and a pressed Grand Prix box both give it.
- **Nothing:** before the session is running, after it unloads, in Time Trial, and when the game's setup does not read whole.

The core reads the preset the session's setup mode holds when the session starts, after the box's rules are in, so it is the preset the game scores by. The main race is the last race session of a non-sprint weekend, else of a sprint weekend; the sprint is the first race session of a sprint weekend that lists two. A box's points apply to the non-sprint weekends only, so a sprint weekend scores by the mode's own.

## Test it on the host

`swofty/fake_standings.hpp` installs a fake core table, so the code above runs without the game and an element's preview has a season to draw.

```cpp
#include <swofty/fake_standings.hpp>

swofty::fake::Standings fake;
fake.season().round = 3;
fake.season().rounds = 24;
fake.season().scored = fake.season().raced = 2;
fake.add_driver(9, 3, 1, {25, 18}).wins = 1;      // driver stat 9, team stat 3, #1: 43 points
fake.add_driver(7, 5, 44, {18, 25}).wins = 1;
fake.add_constructor(3, {40, 33});
fake.add_constructor(5, {33, 40});
fake.install();

assert(swofty::standings::drivers().front().points == 43);
assert(swofty::standings::points_after(swofty::standings::drivers()[1], 1) == 18);
fake.set_loaded(false);                          // as with no career loaded
assert(!swofty::standings::season());

fake.set_points_system({10, 8, 6, 5, 4, 3, 2, 1}, {}, 1);   // race, sprint, fastest lap point
assert(swofty::standings::points_for(swofty::standings::points_system()->race, 2) == 8);
fake.clear_points_system();                      // as with no session
assert(!swofty::standings::points_system());
```

## The C table

```c
typedef struct SwoftyStandings {
    uint32_t version;                                                     /* SWOFTY_STANDINGS_VERSION, 3 */
    int (*available)(void);
    int (*season)(SwoftyStandingsSeason *out);
    int (*drivers)(SwoftyStandingsRow *out, uint32_t cap, uint32_t *count);
    int (*constructors)(SwoftyStandingsRow *out, uint32_t cap, uint32_t *count);
    int (*points_system)(SwoftyPointsSystem *out);                        /* version 2 */
} SwoftyStandings;

const SwoftyStandings *SwoftyCoreStandings(void);   /* swofty_core.dll export */
```

`drivers` and `constructors` copy up to `cap` rows into `out` and set `*count` to the row count; `out` may be NULL with `cap` 0 to ask for the count. `points_system` fills `*out` with `source`, `preset`, `race_count`, `sprint_count`, `fastest_lap_bonus`, `fastest_lap_limit`, `race` and `sprint` (up to `SWOFTY_POINTS_MAX_PLACES`, 32, each) and `box` (`SWOFTY_POINTS_BOX_MAX`, 64 bytes), and returns `SWOFTY_ASSET_LATE` while no session runs. A table whose `version` is below 2 ends at `constructors`. Every other call returns `SWOFTY_ASSET_LATE` with no career loaded and before the first read, and `SWOFTY_ASSET_UNAVAILABLE` on a build the read is not proven on.

## What it reads

The core reads the season at the championship's `season_index` on the flow thread:

- **Drivers:** the season's standings (`F1SeasonStandings`, Season +0x2a8), as [Standings](./standings) reads them.
- **Constructors:** the same model at Season +0x3b8: the latest session of the cumulative table (+0x40) for the order and the totals, the points sessions (+0x20) for each round, and the season-start order (+0xd8) while nothing is scored.
- **Who raced where:** the career's entrant rows for the seats now, and each weekend's own line-up copy (+0x20, rows of 0x88 bytes) for the team a driver raced for in that round. The weekend's sessions name its main race (the last of ids 15 to 17).

Every read is a guarded copy (`swofty::mem::read`); a vector that does not read whole keeps the last snapshot. The constructors' offsets and the weekend's line-up copy are read by instructions equal on each proven build (`re/tools/sigport.py --witness`; see `career_ops.cpp`).
