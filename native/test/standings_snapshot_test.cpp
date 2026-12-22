#include "core/career/standings_snapshot.hpp"

#include <swofty/fake_standings.hpp>

#include <cstdio>
#include <vector>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

using namespace career::standings;

static uint32_t key_of(uint16_t stat, uint8_t kind = 0) { return uint32_t(stat) << 16 | kind; }

static Driver driver(uint16_t stat, int32_t points, std::vector<Round> rounds)
{
    Driver d;
    d.key = key_of(stat);
    d.points = points;
    d.rounds = std::move(rounds);
    return d;
}

static Round round_of(int32_t points, std::vector<Finish> finishes) { return Round{points, std::move(finishes)}; }

// Round 1 a normal weekend (race 15), round 2 a sprint weekend (sprint 15, race 16). Driver 9 races for team 3 all
// season; driver 7 races for team 8 in round 1 and moves to team 3's sister team 5 for round 2, where he is seated now.
static Standings drivers_table()
{
    Standings s;
    s.rounds = 2;
    s.sessions = {{15}, {15, 16}};
    s.drivers.push_back(driver(9, 51, {round_of(25, {{15, 1, 0}}), round_of(26, {{15, 2, 0}, {16, 1, 0}})}));
    s.drivers.push_back(driver(7, 41, {round_of(18, {{15, 2, 0}}), round_of(23, {{15, 1, 0}, {16, 2, 0}})}));
    s.drivers.push_back(driver(4, 15, {round_of(15, {{15, 3, 0}}), round_of(0, {{15, 3, 0}, {16, 1, 3}})}));
    return s;
}

static Constructors teams_table()
{
    Constructors c;
    c.rounds = 2;
    c.teams.push_back({key_of(3), 66, {40, 26}});
    c.teams.push_back({key_of(5), 23, {0, 23}});
    c.teams.push_back({key_of(8), 18, {18, 0}});
    return c;
}

static Seat seat(uint16_t d, uint16_t team, uint8_t number) { return {key_of(d), key_of(team), number}; }

static Lineups lineups()
{
    Lineups l;
    l.now = {seat(9, 3, 1), seat(7, 5, 44), seat(4, 3, 16)};
    l.rounds = {{seat(9, 3, 1), seat(7, 8, 44), seat(4, 3, 16)}, {seat(9, 3, 1), seat(7, 5, 44), seat(4, 3, 16)}};
    l.races = {15, 16};
    return l;
}

static Where where()
{
    Where w;
    w.mode = SWOFTY_CAREER_DRIVER;
    w.year = 2026;
    w.season_index = 1;
    w.round = 2;
    w.rounds = 2;
    w.player_driver = key_of(7);
    w.player_team = key_of(5);
    return w;
}

static void test_drivers()
{
    Snapshot s = snapshot(drivers_table(), teams_table(), lineups(), where());
    CHECK(s.drivers.size() == 3 && s.drivers[0].driver == 9 && s.drivers[0].position == 1 && s.drivers[0].points == 51,
          "the drivers keep the game's order and totals");
    CHECK(s.drivers[0].round_points[0] == 25 && s.drivers[0].round_points[1] == 26 && s.drivers[0].round_points[2] == 0,
          "each round's points fill round_points");
    CHECK(s.drivers[0].wins == 2 && s.drivers[0].podiums == 2, "a main-race win counts, in a sprint weekend the race");
    CHECK(s.drivers[1].wins == 0 && s.drivers[1].podiums == 2, "a sprint win is not a win");
    CHECK(s.drivers[2].wins == 0 && s.drivers[2].podiums == 1, "a finish with a status that does not score counts for nothing");
    CHECK(s.drivers[1].team == 5 && s.drivers[1].race_number == 44, "a seated driver names his team and number now");
    CHECK(s.drivers[1].flags == SWOFTY_STANDINGS_PLAYER && s.drivers[0].flags == 0, "the player's row is flagged");
}

static void test_constructors()
{
    Snapshot s = snapshot(drivers_table(), teams_table(), lineups(), where());
    CHECK(s.constructors.size() == 3 && s.constructors[0].team == 3 && s.constructors[0].driver == SWOFTY_STANDINGS_NONE &&
              s.constructors[0].points == 66 && s.constructors[0].round_points[1] == 26,
          "the constructors keep the game's order, totals and rounds");
    CHECK(s.constructors[0].wins == 2 && s.constructors[0].podiums == 3, "a team counts its drivers' wins and podiums");
    CHECK(s.constructors[2].team == 8 && s.constructors[2].podiums == 1 && s.constructors[1].podiums == 1,
          "a moved driver's podium counts for the team he raced for in that round");
    CHECK(s.constructors[1].flags == SWOFTY_STANDINGS_PLAYER, "the player's team is flagged");
}

static void test_season()
{
    Snapshot s = snapshot(drivers_table(), teams_table(), lineups(), where());
    CHECK(s.season.round == 2 && s.season.rounds == 2 && s.season.year == 2026 && s.season.season_index == 1,
          "the season says where the career is");
    CHECK(s.season.scored == 2 && s.season.raced == 2 && (s.season.flags & SWOFTY_STANDINGS_COMPLETE),
          "the last round's race having results completes the season");
    CHECK(s.season.drivers == 3 && s.season.constructors == 3, "the season counts the rows");

    Standings d = drivers_table();
    d.sessions[1] = {15};
    d.drivers[0].rounds[1].finishes.pop_back();
    Snapshot t = snapshot(d, teams_table(), lineups(), where());
    CHECK(t.season.raced == 1 && !(t.season.flags & SWOFTY_STANDINGS_COMPLETE) && t.drivers[0].wins == 1,
          "after a sprint only, the round's race has not run");
}

static void test_fallbacks()
{
    Lineups l = lineups();
    l.races.clear();
    l.now = {seat(9, 3, 1), seat(4, 3, 16)};
    Snapshot s = snapshot(drivers_table(), teams_table(), l, where());
    CHECK(s.drivers[0].wins == 2, "with the weekends unread the round's last results session is its race");
    CHECK(s.drivers[1].team == 5 && s.drivers[1].race_number == 44, "a driver off the grid names his last round's team");

    Standings d = drivers_table();
    d.sessions = {{3}, {3, 4}};
    for (Driver &dr : d.drivers)
        for (size_t r = 0; r < dr.rounds.size(); r++)
            for (Finish &f : dr.rounds[r].finishes)
                f.session = f.session == 15 ? 3 : 4;
    Snapshot t = snapshot(d, teams_table(), lineups(), where());
    CHECK(t.drivers[0].wins == 2 && t.season.raced == 2, "results with no race session ids take the last one");
}

static void test_shared_stat_id()
{
    Standings d;
    d.rounds = 1;
    d.sessions = {{15}};
    d.drivers.push_back(driver(3, 25, {round_of(25, {{15, 1, 0}})}));
    d.drivers.push_back(driver(3, 18, {round_of(18, {{15, 2, 0}})}));
    d.drivers[1].key = key_of(3, 1);
    Constructors c;
    c.rounds = 1;
    c.teams.push_back({key_of(3), 25, {25}});
    c.teams.push_back({key_of(3, 1), 18, {18}});
    Lineups l;
    l.now = {{key_of(3), key_of(3), 14}, {key_of(3, 1), key_of(3, 1), 3}};
    l.rounds = {l.now};
    l.races = {15};
    Where w = where();
    w.player_driver = key_of(3, 1);
    w.player_team = key_of(3, 1);
    Snapshot s = snapshot(d, c, l, w);
    CHECK(s.drivers[0].driver == 3 && s.drivers[1].driver == 3 && s.drivers[0].driver_kind == SWOFTY_STANDINGS_KIND_DATABASE &&
              s.drivers[1].driver_kind == 2,
          "a database and a created driver with one stat id differ by kind");
    CHECK(s.drivers[0].race_number == 14 && s.drivers[1].race_number == 3 && s.drivers[0].wins == 1 && s.drivers[1].wins == 0 &&
              s.drivers[1].podiums == 1,
          "each takes his own seat and finishes");
    CHECK(!s.drivers[0].flags && s.drivers[1].flags == SWOFTY_STANDINGS_PLAYER, "only the player's own row is flagged");
    CHECK(s.constructors[0].wins == 1 && s.constructors[0].podiums == 1 && s.constructors[1].wins == 0 &&
              s.constructors[1].podiums == 1 && !s.constructors[0].flags && s.constructors[1].flags == SWOFTY_STANDINGS_PLAYER,
          "each driver's podium counts for his own team");
    CHECK(s.constructors[0].driver_kind == SWOFTY_STANDINGS_KIND_UNKNOWN, "a constructors row names no driver kind");
    CHECK(blank_row().driver_kind == SWOFTY_STANDINGS_KIND_UNKNOWN, "a row without the field reads as not known");
}

static void test_same_and_copy()
{
    Snapshot a = snapshot(drivers_table(), teams_table(), lineups(), where());
    Snapshot b = a;
    b.season.seq = 9;
    CHECK(same(a, b), "seq alone is no change");
    b.drivers[2].points++;
    CHECK(!same(a, b), "a changed row is a change");
    std::vector<SwoftyStandingsRow> out(2);
    uint32_t count = 0;
    CHECK(copy_rows(a.drivers, out.data(), 2, &count) == SWOFTY_ASSET_OK && count == 3 && out[1].driver == 7,
          "copy_rows fills up to cap and reports every row");
    CHECK(copy_rows(a.drivers, nullptr, 0, &count) == SWOFTY_ASSET_OK && count == 3, "a null buffer asks for the count");
    CHECK(copy_rows(a.drivers, nullptr, 1, &count) == SWOFTY_ASSET_INVALID, "a null buffer with a cap is invalid");
}

static void test_sdk_fake()
{
    namespace st = swofty::standings;
    CHECK(!st::season() && st::drivers().empty() && !st::available(), "no table answers empty");
    swofty::fake::Standings fake;
    fake.season().round = 3;
    fake.season().rounds = 24;
    fake.add_driver(9, 3, 1, {25, 18}).wins = 1;
    fake.add_driver(7, 5, 44, {18, 25}).flags = SWOFTY_STANDINGS_PLAYER;
    fake.add_constructor(3, {40, 33});
    fake.install();
    std::vector<st::Row> d = st::drivers();
    CHECK(st::available() && d.size() == 2 && d[0].points == 43 && d[1].position == 2, "the fake serves its rows");
    CHECK(st::points_in(d[0], 2) == 18 && st::points_after(d[0], 1) == 25 && st::points_after(d[0], 2) == 43 &&
              st::points_in(d[0], 0) == 0,
          "points_in and points_after read the rounds");
    CHECK(st::is_player(d[1]) && st::find_driver(d, 7) == &d[1] && !st::find_driver(d, 1), "find_driver and is_player");
    std::optional<st::Season> s = st::season();
    CHECK(s && s->round == 3 && s->drivers == 2 && s->constructors == 1 && !st::complete(*s), "the fake's season");
    CHECK(st::constructors().size() == 1 && st::find_team(st::constructors(), 3), "the fake's constructors");
    fake.set_loaded(false);
    CHECK(!st::season() && st::drivers().empty(), "a fake with no career answers empty");
    fake.uninstall();
    CHECK(!st::season(), "an uninstalled fake answers nothing");
}

static int late_points(SwoftyPointsSystem *) { return SWOFTY_ASSET_LATE; }

static void test_points_system()
{
    namespace st = swofty::standings;
    CHECK(!st::points_system(), "no table: no points system");
    swofty::fake::Standings fake;
    fake.install();
    CHECK(!st::points_system(), "a session that scores nothing: no points system");
    fake.set_points_system({10, 8, 6, 5, 4, 3, 2, 1}, {8, 7, 6}, 1, SWOFTY_POINTS_FROM_BOX);
    std::snprintf(fake.points_system().box, SWOFTY_POINTS_BOX_MAX, "swofty.progressive/1960");
    fake.points_system().preset = 7;
    fake.set_loaded(false);
    std::optional<st::PointsSystem> p = st::points_system();
    CHECK(p && p->race.size() == 8 && p->race[0] == 10 && p->sprint.size() == 3 && p->sprint[2] == 6 &&
              p->fastest_lap_bonus == 1 && p->fastest_lap_limit == 10 && p->source == st::points_from_box && p->preset == 7 &&
              p->box == "swofty.progressive/1960",
          "the points system reads through the fake, with no career loaded");
    CHECK(st::points_for(p->race, 1) == 10 && st::points_for(p->race, 8) == 1 && st::points_for(p->race, 9) == 0 &&
              st::points_for(p->race, 0) == 0 && st::points_for(p->sprint, 3) == 6,
          "points_for reads a table by position and gives 0 outside it");
    CHECK(st::fastest_lap_points(*p, 10) == 1 && st::fastest_lap_points(*p, 11) == 0 && st::fastest_lap_points(*p, 0) == 0,
          "the fastest lap's point goes to a finish inside the limit");
    fake.set_points_system({25, 18});
    p = st::points_system();
    CHECK(p && p->sprint.empty() && p->fastest_lap_limit == 0 && st::fastest_lap_points(*p, 1) == 0 && p->box.empty(),
          "a system with no sprint and no fastest lap point");
    fake.clear_points_system();
    CHECK(!st::points_system(), "a cleared fake answers late");
    fake.uninstall();

    SwoftyStandings old{};
    old.version = 1;
    old.points_system = late_points;
    st::detail::set_table(&old);
    CHECK(!st::points_system(), "a table of version 1 is never asked for the points system");
    old.version = 2;
    CHECK(!st::points_system(), "a late core answers nothing");
    st::detail::set_table(nullptr);
}

int main()
{
    test_drivers();
    test_constructors();
    test_season();
    test_fallbacks();
    test_shared_stat_id();
    test_same_and_copy();
    test_sdk_fake();
    test_points_system();
    if (failures) {
        printf("%d failure(s)\n", failures);
        return 1;
    }
    printf("all standings snapshot checks passed\n");
    return 0;
}
