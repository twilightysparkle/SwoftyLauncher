// The table version 4 operations' logic on the host: set_seat's planner (seat_plan.hpp), set_car_number's
// rules (number_plan.hpp) and set_track_fuel's named data sets, burn writes and track filter (fuel_logic.hpp).

#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

#include "core/career/ops/driver_rows.hpp"
#include "core/career/ops/fuel_logic.hpp"
#include "core/career/ops/number_plan.hpp"
#include "core/career/ops/seat_plan.hpp"

using namespace career::ops;

static int failures = 0;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                                             \
            ++failures;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static uint32_t key(uint32_t stat) { return stat << 16; }
static plan::Row race(uint32_t d, int team, int pos, bool player = false) { return {key(d), team, pos, true, player}; }
static plan::Row free_agent(uint32_t d) { return {key(d), -1, -1, false, false}; }
static plan::Row reserve(uint32_t d, int team) { return {key(d), team, -1, false, false}; }

static std::vector<plan::Row> grid()
{
    return {race(5, 476, 0), race(6, 476, 1), race(7, 484, 0),  race(8, 484, 1), race(1, 477, 0, true),
            race(2, 477, 1), free_agent(30),  reserve(31, 476), free_agent(32),  free_agent(32)};
}

static void test_seats()
{
    using seat::Holder;
    auto g = grid();
    seat::Plan p = seat::plan(g, 30, 476, 0);
    CHECK(p.refusal.empty() && !p.unchanged && p.what == Holder::released && p.holder == 5 && p.from_team == -1);
    CHECK(p.player_team == 477);

    p = seat::plan(g, 7, 476, 1);
    CHECK(p.refusal.empty() && p.what == Holder::swapped && p.holder == 6 && p.from_team == 484 && p.from_seat == 0);

    p = seat::plan(g, 6, 476, 0);
    CHECK(p.refusal.empty() && p.what == Holder::swapped && p.holder == 5 && p.from_team == 476 && p.from_seat == 1);

    p = seat::plan(g, 5, 476, 0);
    CHECK(p.refusal.empty() && p.unchanged);

    CHECK(seat::plan(g, 1, 476, 0).refusal == "the player is never moved");
    CHECK(seat::plan(g, 30, 477, 0).refusal == "the player's seat is never given away");
    CHECK(seat::plan(g, 31, 484, 0).refusal.find("reserve") != std::string::npos);
    CHECK(seat::plan(g, 99, 476, 0).refusal == "the driver has no career row");
    CHECK(seat::plan(g, 32, 476, 0).refusal == "the driver has more than one career row");
    CHECK(seat::plan(g, 30, 476, 2).refusal == "seat must be 0 or 1");
    CHECK(seat::plan(g, 30, -1, 0).refusal == "no team for the seat");

    p = seat::plan(g, 30, 486, 0);
    CHECK(p.refusal.empty() && p.what == Holder::none && p.holder == -1);
    CHECK(seat::plan(g, 7, 486, 0).refusal.find("left empty") != std::string::npos);

    CHECK(std::strcmp(seat::name(Holder::released), "released") == 0 && std::strcmp(seat::name(Holder::none), "none") == 0);
}

static void test_seats_without_a_position()
{
    using seat::Holder;
    std::vector<plan::Row> g = {race(147, 483, 1),
                                {key(28), 483, -1, true, false},
                                free_agent(7),
                                race(58, 477, 0),
                                {0x00070001, 477, 1, true, true},
                                race(5, 476, 0),
                                race(6, 476, 1),
                                free_agent(30)};

    seat::Plan p = seat::plan(g, 7, 483, 0);
    CHECK(p.refusal.empty() && p.what == Holder::released && p.holder == 28);

    p = seat::plan(g, 5, 483, 0);
    CHECK(p.refusal.empty() && p.what == Holder::swapped && p.holder == 28 && p.from_team == 476 && p.from_seat == 0);

    g[0].position = -1;
    CHECK(seat::plan(g, 7, 483, 0).holder == 147);
    CHECK(seat::plan(g, 7, 483, 1).holder == 28);

    g[1].car = false;
    p = seat::plan(g, 7, 483, 0);
    CHECK(p.refusal.empty() && p.what == Holder::none && p.holder == -1);

    g[4] = {0x00070001, 477, -1, true, true};
    CHECK(seat::plan(g, 30, 477, 1).refusal == "the player's seat is never given away");
}

static void test_drivers_without_a_number()
{
    using seat::Holder;
    std::vector<plan::Row> g = {race(1, 100, 1), race(2, 100, -1), race(3, 101, 0), race(4, 101, 1), free_agent(9)};

    seat::Plan p = seat::plan(g, 1, 100, 0);
    CHECK(p.refusal.empty() && p.what == Holder::swapped && p.holder == 2 && p.from_team == 100 && p.from_seat == 1);

    p = seat::plan(g, 2, 101, 0);
    CHECK(p.refusal.empty() && p.what == Holder::swapped && p.holder == 3 && p.from_team == 100 && p.from_seat == 0);

    p = seat::plan(g, 2, 100, 0);
    CHECK(p.refusal.empty() && !p.unchanged && p.what == Holder::none && p.holder == -1);

    g = {race(1, 100, 0), race(2, 100, 0), free_agent(8)};
    CHECK(seat::plan(g, 8, 100, 1).holder == 2 && seat::plan(g, 8, 100, 0).holder == 2);
    g[1].contracted = true;
    CHECK(seat::plan(g, 8, 100, 1).holder == 1 && seat::plan(g, 8, 100, 0).holder == 1);

    g = {race(1, 100, -1), race(2, 100, -1), free_agent(9)};
    g[0].contracted = true;
    CHECK(seat::plan(g, 9, 100, 0).holder == 2 && seat::plan(g, 9, 100, 1).holder == 2);
    g[0].contracted = false;
    g[1].contracted = true;
    CHECK(seat::plan(g, 9, 100, 0).holder == 1 && seat::plan(g, 9, 100, 1).holder == 1);

    g = {race(1, 100, -1), free_agent(9)};
    CHECK(seat::plan(g, 9, 100, 0).holder == -1 && plan::seat_of(g, 0) == 0);
}

static void test_a_created_drivers_seat()
{
    plan::Row created{key(7) | 1, 100, 1, true, false};
    std::vector<plan::Row> g = {race(1, 100, 0), created, free_agent(9), race(3, 101, 0), race(4, 101, 1)};
    CHECK(seat::plan(g, 9, 100, 1).refusal == "the seat's driver is a created driver, who is never released");
    CHECK(seat::plan(g, 3, 100, 1).refusal == "the seat's driver is a created driver, who is never released");
    g.push_back(race(7, 102, 0));
    CHECK(seat::plan(g, 9, 100, 1).refusal == "the seat's driver is a created driver, who is never released");
    CHECK(seat::plan(g, 9, 100, 0).holder == 1);
}

// A Silly Season new-season batch from a player's log: the season change had put the player (created driver, stat 4)
// at Red Bull and left a stand-in in his McLaren car, with one McLaren and one Ferrari car unusable as seat 2.
// apply_plan() is execute()'s line-up composition (lineup.cpp) over plan rows.
static constexpr int kMercedes = 0, kFerrari = 1, kRedBull = 2, kWilliams = 3, kForceIndia = 4, kRenault = 5, kToroRosso = 6,
                     kHaas = 7, kMcLaren = 8, kSauber = 9;

static int pick_row(const std::vector<plan::Row> &g, uint32_t stat)
{
    std::vector<career::ops::rows::Row> view;
    for (auto &r : g)
        view.push_back({r.driver, r.team < 0});
    return career::ops::rows::pick(view, stat);
}

static void apply_plan(std::vector<plan::Row> &g, const seat::Plan &p)
{
    std::vector<plan::Placed> wanted = {{pick_row(g, p.driver), p.team, p.seat}};
    if (p.what == seat::Holder::swapped)
        wanted.push_back({pick_row(g, static_cast<uint32_t>(p.holder)), p.from_team, p.from_seat});
    plan::Screen screened = plan::screen(g, wanted, true);
    if (screened.refused)
        return;
    const std::vector<plan::Placed> &moving = screened.moving;
    std::vector<int> leaving;
    if (p.what == seat::Holder::released)
        leaving.push_back(pick_row(g, static_cast<uint32_t>(p.holder)));
    plan::Trim extra = plan::trim(g, plan::kept_rows(g, moving, {}), leaving);
    leaving.insert(leaving.end(), extra.releases.begin(), extra.releases.end());
    for (auto &m : moving) {
        plan::Row &r = g[static_cast<size_t>(m.row)];
        r.team = m.team;
        r.position = m.seat;
        r.car = true;
    }
    for (auto &m : extra.renumber)
        g[static_cast<size_t>(m.row)].position = m.seat;
    for (int i : leaving) {
        plan::Row &r = g[static_cast<size_t>(i)];
        CHECK(plan::releasable(r));
        r = {r.driver, -1, -1, false, r.human, false};
    }
    for (auto &r : g)
        r.contracted = r.car;
}

static bool drives(const std::vector<plan::Row> &g, uint32_t driver_key, int team)
{
    for (auto &r : g)
        if (r.driver == driver_key)
            return r.car && r.team == team;
    return false;
}

struct Pair {
    int first, second;
};

static void season_batch(Pair mclaren, Pair ferrari, int player_seat, bool atiyeh_contracted, bool murray_contracted)
{
    const uint32_t player = key(4) | 1;
    std::vector<plan::Row> g;
    auto drive = [&](uint32_t stat, int team, int pos) { g.push_back({key(stat), team, pos, true, false, true}); };
    drive(54, kRenault, 1);
    drive(58, kFerrari, ferrari.first);
    drive(0, kMcLaren, mclaren.first);
    drive(9, kMercedes, 1);
    drive(2, kMercedes, 0);
    drive(19, kForceIndia, 0);
    drive(136, kForceIndia, 1);
    drive(59, kRenault, 0);
    drive(10, kHaas, 0);
    drive(94, kRedBull, 0);
    drive(62, kHaas, 1);
    drive(80, kWilliams, 0);
    drive(161, kSauber, 1);
    drive(22, kFerrari, ferrari.second);
    g.back().contracted = murray_contracted;
    drive(30, kMcLaren, mclaren.second);
    g.back().contracted = atiyeh_contracted;
    drive(145, kSauber, 0);
    drive(160, kToroRosso, 1);
    drive(169, kToroRosso, 0);
    drive(163, kWilliams, 1);
    g.push_back({player, kRedBull, player_seat, true, true, true});
    for (uint32_t stat : {4, 50, 113, 148, 208, 209, 146, 175, 172, 17})
        g.push_back(free_agent(stat));

    struct Call {
        uint32_t stat;
        int team, seat;
    };
    const Call calls[] = {{4, kMcLaren, 1},      {50, kFerrari, 1},  {113, kRedBull, 0}, {62, kMercedes, 0}, {59, kForceIndia, 0},
                          {148, kForceIndia, 1}, {208, kRenault, 0}, {209, kRenault, 1}, {146, kHaas, 0},    {175, kHaas, 1},
                          {172, kToroRosso, 0},  {17, kWilliams, 1}, {54, kSauber, 0}};
    for (auto &c : calls) {
        seat::Plan p = seat::plan(g, c.stat, c.team, c.seat);
        CHECK(p.refusal.empty());
        if (p.refusal.empty() && !p.unchanged)
            apply_plan(g, p);
    }

    for (int team = 0; team < 10; ++team) {
        int cars = 0, seats = 0;
        for (auto &r : g)
            if (r.car && r.team == team) {
                ++cars;
                seats |= r.position >= 0 ? 1 << r.position : 0;
            }
        CHECK(cars == 2);
        CHECK(team == kRedBull ? (seats & 1) != 0 : seats == 3);
    }
    CHECK(drives(g, player, kRedBull) && drives(g, key(113), kRedBull));
    CHECK(drives(g, key(4), kMcLaren) && drives(g, key(50), kFerrari));
    CHECK(drives(g, key(0), kMcLaren) != drives(g, key(30), kMcLaren));
    CHECK(drives(g, key(58), kFerrari) != drives(g, key(22), kFerrari));
    bool stand_in_numbered_alone = mclaren.first < 0 && mclaren.second == 0;
    if (!atiyeh_contracted)
        CHECK(drives(g, key(0), kMcLaren) == !stand_in_numbered_alone);
}

static void test_a_season_batch()
{
    const Pair numbers[] = {{0, -1}, {-1, 0}, {-1, -1}, {0, 0}};
    for (const Pair &m : numbers)
        for (const Pair &f : numbers)
            for (int player_seat : {1, -1})
                for (bool atiyeh : {false, true})
                    for (bool murray : {false, true}) {
                        int before = failures;
                        season_batch(m, f, player_seat, atiyeh, murray);
                        if (failures != before) {
                            std::printf("  mclaren %d/%d ferrari %d/%d player %d contracted %d %d\n", m.first, m.second, f.first,
                                        f.second, player_seat, atiyeh, murray);
                            return;
                        }
                    }
}

static void test_a_swap_next_to_an_unnumbered_player()
{
    std::vector<plan::Row> g = {race(1, 100, 0), race(2, 100, 1), race(3, 101, -1), {key(4) | 1, 101, -1, true, true}};
    g[0].contracted = g[1].contracted = g[2].contracted = true;
    seat::Plan p = seat::plan(g, 3, 100, 0);
    CHECK(p.refusal.empty() && p.what == seat::Holder::swapped && p.holder == 1 && p.from_team == 101);
    std::vector<plan::Row> before = g;
    apply_plan(g, p);
    for (size_t i = 0; i < g.size(); ++i)
        CHECK(g[i].team == before[i].team && g[i].position == before[i].position && g[i].car == before[i].car);

    plan::Screen s = plan::screen(g, {{2, 100, 0}, {0, 101, p.from_seat}}, true);
    CHECK(s.refused && s.moving.empty() && s.held[0] < 0 && s.held[1] == 3);
    s = plan::screen(g, {{2, 100, 0}, {0, 101, p.from_seat}}, false);
    CHECK(!s.refused && s.moving.size() == 1 && s.moving[0].row == 2);

    for (int seat : {0, 1})
        CHECK(plan::blocked(g, 2, 101, seat, {{2, 101, seat}}) < 0);
    CHECK(plan::blocked(g, 0, 101, 0, {{0, 101, 0}}) >= 0 || plan::blocked(g, 0, 101, 1, {{0, 101, 1}}) >= 0);
}

static void test_a_repeated_number_on_the_other_seat()
{
    std::vector<plan::Row> g = {race(1, 100, 0), race(2, 100, 1), race(3, 100, 1), free_agent(9)};
    CHECK(plan::occupant(g, 100, 0, 3) == 0);
    CHECK(seat::plan(g, 9, 100, 0).holder == 1);
    CHECK(plan::occupant(g, 100, 1, 3) != 0);
    g[0].position = 1;
    CHECK(plan::occupant(g, 100, 0, 3) == 2);
}

static void test_numbers()
{
    using numbers::Error;
    std::vector<numbers::Row> rows = {
        {key(5), 44, true}, {key(6), 63, true}, {key(30), numbers::kNone, false}, {key(31), 14, true}};
    numbers::Plan p = numbers::plan(rows, key(5), 7, false);
    CHECK(p.error == Error::none && p.row == 0 && p.swap_with == -1 && !p.unchanged);
    CHECK(numbers::plan(rows, key(5), 44, false).unchanged);
    CHECK(numbers::plan(rows, key(5), 63, false).error == Error::taken);
    p = numbers::plan(rows, key(5), 63, true);
    CHECK(p.error == Error::none && p.swap_with == 1);
    CHECK(numbers::plan(rows, key(30), 63, true).error == Error::nothing_to_give);
    CHECK(numbers::plan(rows, key(30), 9, false).error == Error::none);
    CHECK(numbers::plan(rows, key(5), 0, false).error == Error::bad_value);
    CHECK(numbers::plan(rows, key(5), 100, false).error == Error::bad_value);
    CHECK(numbers::plan(rows, key(5), 7.5, false).error == Error::bad_value);
    CHECK(numbers::plan(rows, key(99), 7, false).error == Error::no_entrant);

    std::vector<numbers::Row> with_player = rows;
    with_player.push_back({rows::key_of_id(16388), 12, true});
    p = numbers::plan(with_player, rows::key_of_id(16388), 33, false);
    CHECK(p.error == Error::none && p.row == 4 && !p.unchanged);
    CHECK(numbers::plan(with_player, rows::key_of_id(16388), 44, true).swap_with == 0);

    std::vector<numbers::Row> two_rows = {
        {key(5), 44, true}, {key(6), 63, true}, {key(5), numbers::kNone, false}, {key(31), 14, true}};
    p = numbers::plan(two_rows, key(5), 63, true);
    CHECK(p.error == Error::none && p.row == 0 && p.swap_with == 1);
    p = numbers::plan(two_rows, key(5), 9, false);
    CHECK(p.error == Error::none && p.row == 0);
    CHECK(numbers::plan(two_rows, key(5), 44, false).unchanged);
    CHECK(numbers::plan(two_rows, key(5), 63, false).error == Error::taken);
    two_rows.push_back({key(5), 20, true});
    CHECK(numbers::plan(two_rows, key(5), 9, false).error == Error::no_entrant);
}

static void test_driver_ids()
{
    CHECK(rows::driver_id(0) && rows::driver_id(16382) && rows::driver_id(16387) && rows::driver_id(16388));
    CHECK(rows::driver_id(0xfffe) && !rows::driver_id(0x3fff) && !rows::driver_id(0x7fff) && !rows::driver_id(0x10000));
    CHECK(rows::key_of_id(16388) == ((4u << 16) | 1u) && rows::key_of_id(208) == (208u << 16));
    std::vector<rows::Row> view = {{key(5), false}, {rows::key_of_id(16388), false}};
    CHECK(rows::pick(view, 4, 1) == 1 && rows::pick(view, 4) == rows::kNone && rows::pick(view, 5) == 0);
}

static fuel::Track track(uint32_t index, uintptr_t object, uintptr_t record, const char *name, float burn, uint64_t rows)
{
    fuel::Track t;
    t.index = index;
    t.object = object;
    t.record = record;
    t.name = name;
    t.fuel.burn = burn;
    t.fuel.count = rows;
    t.fuel.one_shot = burn * 3.5f;
    return t;
}

static void test_fuel_sets()
{
    CHECK(fuel::table_named("f1_2025") == &fuel::kSource && fuel::table_named("f1_2026") == &fuel::kTarget);
    CHECK(fuel::table_named("sprint_f1_2025") == &fuel::kSprintSource &&
          fuel::table_named("sprint_f1_2026") == &fuel::kSprintTarget);
    CHECK(!fuel::table_named("classic") && !fuel::table_named(""));

    fuel::Fuel f;
    f.burn = 1.30f;
    f.count = 1;
    f.full_quali = 4.5f;
    fuel::Fuel b = fuel::with_burn(f, 1.74f);
    CHECK(b.burn == 1.74f && b.count == 1 && b.full_quali == 4.5f && !fuel::same(f, b));

    fuel::Set dst, src;
    dst.tracks = {track(0, 0x100, 0x10, "melbourne", 1.30f, 1), track(1, 0x200, 0x20, "silverstone", 1.31f, 1),
                  track(2, 0x300, 0x30, "imola", 1.61f, 1)};
    src.tracks = {track(0, 0x400, 0x10, "melbourne", 1.74f, 1), track(1, 0x500, 0x20, "silverstone", 1.88f, 1),
                  track(2, 0x600, 0x99, "imola", 1.61f, 1)};
    size_t skipped = 0;
    auto all = fuel::plan_track(dst, src, "*", skipped);
    CHECK(all.size() == 2 && skipped == 1);
    auto mel = fuel::plan_track(dst, src, "melbourne", skipped);
    CHECK(mel.size() == 1 && mel[0].dst->name == "melbourne" && mel[0].src->fuel.burn == 1.74f);
    CHECK(fuel::merged(mel[0].dst->fuel, mel[0].src->fuel).burn == 1.74f);
    CHECK(fuel::plan_track(dst, src, "monaco", skipped).empty());
}

static void test_driver_rows()
{
    using rows::Row;
    auto k = [](uint32_t d) { return key(d); };
    std::vector<Row> one{{k(5), false}, {k(94), true}};
    CHECK(rows::pick(one, 94) == 1 && rows::pick(one, 5) == 0 && rows::pick(one, 7) == rows::kNone);
    std::vector<Row> seat_and_free{{k(9), false}, {k(94), false}, {k(94), true}};
    CHECK(rows::pick(seat_and_free, 94) == 1);
    std::vector<Row> free_first{{k(94), true}, {k(9), false}, {k(94), false}};
    CHECK(rows::pick(free_first, 94) == 2);
    std::vector<Row> two_free{{k(94), true}, {k(94), true}};
    CHECK(rows::pick(two_free, 94) == 0);
    std::vector<Row> two_seats{{k(94), false}, {k(94), true}, {k(94), false}};
    CHECK(rows::pick(two_seats, 94) == rows::kAmbiguous);
    std::vector<Row> variant{{k(94) | 1u, false}, {k(94), true}};
    CHECK(rows::pick(variant, 94) == 1);
}

int main()
{
    test_driver_rows();
    test_seats();
    test_seats_without_a_position();
    test_drivers_without_a_number();
    test_a_created_drivers_seat();
    test_a_season_batch();
    test_a_swap_next_to_an_unnumbered_player();
    test_a_repeated_number_on_the_other_seat();
    test_numbers();
    test_driver_ids();
    test_fuel_sets();
    if (failures) {
        std::printf("ops_logic_test: %d failure(s)\n", failures);
        return 1;
    }
    std::printf("ops_logic_test: set_seat plans (swap, release, empty seat, refusals), set_car_number rules, track fuel "
                "data sets, burn and track filter: ok\n");
    return 0;
}
