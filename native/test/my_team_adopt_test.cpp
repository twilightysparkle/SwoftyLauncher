#include "core/career/my_team/adopt_logic.hpp"
#include "core/career/my_team/create_report_logic.hpp"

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

using namespace career::my_team::adopt_logic;

static bool released(const Plan &p, uint32_t driver)
{
    for (uint32_t d : p.release)
        if (same_driver(d, driver))
            return true;
    return false;
}

static bool has(const std::string &text, const char *part) { return text.find(part) != std::string::npos; }

static void creation_report()
{
    namespace cr = career::my_team::create_report;
    cr::Facts good;
    good.engine = 31;
    good.stock_engines = std::vector<uint8_t>{30, 31, 32};
    good.stock_cars = 3;
    good.driver = driver_key(20);
    good.driver_listed = good.row_before = good.row_after = true;
    good.rows_before = good.rows_after = 85;
    good.humans = 1;
    CHECK(cr::stock_match(good) == true && !cr::broken(good), "a creation with a human row is not broken");
    CHECK(cr::line(good) == "engine 31, stock My Team car with it: yes (3 with engines [30 31 32]); driver 00140000, in the "
                            "driver table: yes, has an entrant row: yes before, yes after; entrant rows 85 before, 85 after, "
                            "human rows 1",
          "the line names the engine, the stock cars, the driver's key and the rows");

    cr::Facts engine = good;
    engine.engine = 150;
    engine.humans = 0;
    CHECK(cr::broken(engine) && has(cr::cause(engine), "no stock My Team car"), "an engine no stock car has is named");
    engine.engine = cr::NO_ENGINE;
    CHECK(cr::stock_match(engine) == false && has(cr::cause(engine), "no engine was picked") &&
              has(cr::line(engine), "engine none picked"),
          "no engine picked is named");

    cr::Facts driver = good;
    driver.humans = 0;
    driver.row_after = false;
    CHECK(cr::broken(driver) && has(cr::cause(driver), "no row in the entrant list"), "a database driver without a row is named");
    driver.driver = driver_key(3) | 1;
    CHECK(has(cr::cause(driver), "cause not found"), "a created driver needs no row of his own, so that is not the cause");
    driver.driver_listed = false;
    CHECK(has(cr::cause(driver), "not in the driver table"), "a driver outside the driver table is named");

    cr::Facts partial = good;
    partial.engine = 150;
    partial.stock_engines = std::vector<uint8_t>{30, 31};
    CHECK(!cr::stock_match(partial) && has(cr::line(partial), "with it: unread") && has(cr::line(partial), "1 unread"),
          "a stock car whose engine did not read leaves the match open");

    cr::Facts unread;
    CHECK(!cr::broken(unread), "rows that did not read are not called a broken career");
    CHECK(has(cr::cause(unread), "cause not found"), "values that did not read are no cause");
    CHECK(has(cr::line(unread), "engine unread") && has(cr::line(unread), "driver unread") && !has(cr::line(unread), ": no"),
          "a value that did not read is written as unread, never as no");
    unread.humans = 0;
    CHECK(cr::broken(unread), "no human row is broken even when nothing else read");
}

int main()
{
    creation_report();
    const uint32_t ferrari = team_key(5), mclaren = team_key(2);
    const uint32_t leclerc = driver_key(10), hamilton = driver_key(11), player = driver_key(900) | 1, market = driver_key(60);
    const uint32_t ferrari_car = 7u << 16, created_car = (40u << 16) | 1;

    std::vector<Seat> built = {
        {mclaren, driver_key(20), 3u << 16, false}, {ferrari, leclerc, ferrari_car, false},
        {ferrari, hamilton, ferrari_car, false},    {ferrari, player, created_car, true},
        {ferrari, market, created_car, false},
    };
    Plan p = plan(built, ferrari, hamilton, created_car);
    CHECK(p.player == 3 && same_driver(p.player_driver, player), "the player's row is the human row on the adopted team");
    CHECK(p.seat == 1, "the seat is the first real driver's row with the team's database car");
    CHECK(same_driver(p.keep, hamilton), "the requested teammate keeps his seat");
    CHECK(p.release.size() == 2 && released(p, leclerc) && released(p, market),
          "the other real driver and the market teammate the game added are released");
    CHECK(!released(p, driver_key(20)), "another team's drivers are untouched");

    Plan any = plan(built, ferrari, NONE, created_car);
    CHECK(same_driver(any.keep, leclerc) && released(any, hamilton), "with no teammate requested the seat row's driver stays");

    Plan missing = plan(built, ferrari, driver_key(99), created_car);
    CHECK(same_driver(missing.keep, leclerc), "a teammate who is not on the team falls back to the seat row's driver");

    std::vector<Seat> seeded = {
        {ferrari, leclerc, created_car, false},
        {ferrari, hamilton, ferrari_car, false},
        {ferrari, player, created_car, true},
    };
    Plan s = plan(seeded, ferrari, leclerc, created_car);
    CHECK(s.seat == 1 && same_driver(s.keep, leclerc) && s.release.size() == 1 && released(s, hamilton),
          "a teammate the setup seeded onto the created car keeps the seat and takes the real car from the other row");

    const uint32_t no_team = 0x3fff0000u;
    std::vector<Seat> displaced = {
        {ferrari, leclerc, ferrari_car, false},
        {no_team, hamilton, no_team, false},
        {ferrari, player, ferrari_car, true},
        {mclaren, driver_key(20), 3u << 16, false},
    };
    Plan d = plan(displaced, ferrari, hamilton, created_car);
    CHECK(d.recruit == 1 && same_driver(d.keep, hamilton) && d.seat == 0 && d.release.size() == 1 && released(d, leclerc),
          "a requested teammate the game unseated for the player comes back and the other real driver leaves");
    std::vector<Seat> elsewhere = {
        {ferrari, leclerc, ferrari_car, false}, {mclaren, hamilton, 3u << 16, false}, {ferrari, player, ferrari_car, true}};
    Plan e = plan(elsewhere, ferrari, hamilton, created_car);
    CHECK(e.recruit == 1 && e.seated_elsewhere && same_driver(e.keep, hamilton) && e.seat == 0 && e.release.size() == 1 &&
              released(e, leclerc),
          "a requested teammate who drives for another team moves to the adopted team and the other real driver leaves");
    CHECK(!released(e, hamilton), "the moved teammate is not released");
    CHECK(!d.seated_elsewhere, "a teamless recruit is not marked as seated elsewhere");

    const uint32_t mclaren_race = 3u << 16;
    std::vector<Seat> both = {
        {mclaren, hamilton, mclaren_race, false, true}, {mclaren, driver_key(21), mclaren_race, false},
        {mclaren, hamilton, mclaren_race, false},       {ferrari, leclerc, ferrari_car, false},
        {ferrari, player, ferrari_car, true},
    };
    Plan race_first = plan(both, ferrari, hamilton, created_car);
    CHECK(race_first.recruit == 2, "a race row is taken before a reserve row of the same driver");
    std::vector<Seat> reserve_only = {
        {mclaren, hamilton, no_team, false, true}, {ferrari, leclerc, ferrari_car, false}, {ferrari, player, ferrari_car, true}};
    Plan from_reserve = plan(reserve_only, ferrari, hamilton, created_car);
    CHECK(from_reserve.recruit == 0 && from_reserve.seated_elsewhere,
          "a reserve row on another team is taken when it is the only row");

    std::vector<Seat> own_and_elsewhere = {{ferrari, leclerc, ferrari_car, false},
                                           {ferrari, hamilton, ferrari_car, false},
                                           {mclaren, hamilton, mclaren_race, false},
                                           {ferrari, player, ferrari_car, true}};
    Plan own = plan(own_and_elsewhere, ferrari, hamilton, created_car);
    CHECK(own.recruit < 0 && !own.seated_elsewhere && same_driver(own.keep, hamilton) && own.seat == 0,
          "a teammate who already has a row on the team keeps it and nothing is taken from another team");

    std::vector<Seat> teamless_and_elsewhere = {{ferrari, leclerc, ferrari_car, false},
                                                {no_team, hamilton, no_team, false},
                                                {mclaren, hamilton, mclaren_race, false},
                                                {ferrari, player, ferrari_car, true}};
    Plan teamless_first = plan(teamless_and_elsewhere, ferrari, hamilton, created_car);
    CHECK(teamless_first.recruit == 1 && !teamless_first.seated_elsewhere,
          "a teamless row is preferred to a row on another team");

    std::vector<Seat> human_elsewhere = {
        {ferrari, leclerc, ferrari_car, false}, {mclaren, hamilton, mclaren_race, true}, {ferrari, player, ferrari_car, true}};
    CHECK(plan(human_elsewhere, ferrari, hamilton, created_car).recruit < 0, "another team's human row is never taken");

    std::vector<Seat> unknown = {{ferrari, leclerc, ferrari_car, false},
                                 {mclaren, driver_key(20), mclaren_race, false},
                                 {ferrari, player, ferrari_car, true}};
    Plan none_there = plan(unknown, ferrari, hamilton, created_car);
    CHECK(none_there.recruit < 0 && same_driver(none_there.keep, leclerc),
          "a teammate with no row at all falls back to the seat row's driver");

    std::vector<Seat> reserves = {
        {ferrari, leclerc, ferrari_car, false},
        {ferrari, hamilton, ferrari_car, false},
        {ferrari, driver_key(40), no_team, false, true},
        {ferrari, player, ferrari_car, true},
    };
    Plan r = plan(reserves, ferrari, hamilton, created_car);
    CHECK(r.release.size() == 1 && released(r, leclerc) && !released(r, driver_key(40)),
          "the team's reserve driver stays on the team; only the other race driver is released");

    Drivers mate1 = drivers(leclerc, hamilton, hamilton);
    CHECK(same_driver(mate1.player, leclerc) && same_driver(mate1.teammate, hamilton),
          "with the seat 1 driver picked as teammate the player races as the seat 0 driver");
    Drivers mate0 = drivers(leclerc, hamilton, leclerc);
    CHECK(same_driver(mate0.player, hamilton) && same_driver(mate0.teammate, leclerc),
          "with the seat 0 driver picked as teammate the player races as the seat 1 driver");
    Drivers nomate = drivers(leclerc, hamilton, NONE);
    CHECK(same_driver(nomate.player, leclerc) && same_driver(nomate.teammate, hamilton),
          "with no teammate picked the player takes seat 0 and seat 1 stays");
    Drivers outside = drivers(leclerc, hamilton, driver_key(99));
    CHECK(same_driver(outside.player, leclerc) && same_driver(outside.teammate, hamilton),
          "a teammate from outside the team leaves the player in seat 0");
    Drivers asked = drivers(leclerc, hamilton, driver_key(99), driver_key(98));
    CHECK(same_driver(asked.player, driver_key(98)) && same_driver(asked.teammate, driver_key(99)),
          "a requested driver is the player and the requested teammate stays, both from outside the team");
    Drivers asked_alone = drivers(leclerc, hamilton, NONE, driver_key(98));
    CHECK(same_driver(asked_alone.player, driver_key(98)) && same_driver(asked_alone.teammate, leclerc),
          "a requested driver with no teammate keeps the seat 0 driver as the teammate");
    Drivers asked_seat0 = drivers(leclerc, hamilton, NONE, leclerc);
    CHECK(same_driver(asked_seat0.player, leclerc) && same_driver(asked_seat0.teammate, hamilton),
          "a requested driver already in seat 0 keeps the seat 1 driver as the teammate");
    Drivers asked_same = drivers(leclerc, hamilton, driver_key(98), driver_key(98));
    CHECK(same_driver(asked_same.player, driver_key(98)) && same_driver(asked_same.teammate, leclerc),
          "a teammate who is the requested driver falls back to a seat driver");
    Drivers lone = drivers(no_team, hamilton, leclerc);
    CHECK(same_driver(lone.player, hamilton) && none(lone.teammate), "a team with one race driver makes him the player");

    std::vector<Seat> no_car = {{ferrari, player, created_car, true}, {ferrari, market, created_car, false}};
    CHECK(plan(no_car, ferrari, NONE, created_car).seat < 0, "with no real car on the team there is no seat to copy");

    CHECK(existing(0, "ferrari") && existing(0, "williams_26"), "a database grid team is an existing team");
    CHECK(!existing(0, "konnersport") && !existing(0, "zenith_25"), "the stock team icons are not adopted teams");
    CHECK(!existing(1, "ferrari"), "a created team is not an existing team");

    CHECK(adoption_json(5, "ferrari", 11, "lewis \"lh\"", "f1_career_2025", "pending") ==
              "{\"team\":5,\"team_label\":\"ferrari\",\"teammate\":11,\"teammate_label\":\"lewis \\\"lh\\\"\","
              "\"data_group\":\"f1_career_2025\",\"state\":\"pending\"}",
          "the adoption JSON carries the team, the teammate, the group and the state");
    CHECK(adoption_json(5, "ferrari", NONE, "", "f1_career_2026", "loaded").find("teammate") == std::string::npos,
          "no teammate field without a teammate");
    CHECK(adoption_json(5, "ferrari", NONE, "", "f1_career_2026", "loaded").find("driver") == std::string::npos,
          "no driver field without a requested driver");
    CHECK(adoption_json(483, "haas_26", 339, "sw18_ericsson", "g", "pending", 301, "sw14_kobayashi")
                  .find(",\"driver\":301,\"driver_label\":\"sw14_kobayashi\"") != std::string::npos,
          "the adoption JSON carries a requested driver");

    std::vector<GridTeam> grid;
    add_seat(grid, {5, "ferrari", "Ferrari", {}}, {10, "charles_leclerc", "Charles Leclerc"});
    add_seat(grid, {2, "mclaren", "McLaren", {}}, {20, "lando_norris", "Lando Norris"});
    add_seat(grid, {5, "ferrari", "Ferrari", {}}, {11, "lewis_hamilton", "Lewis Hamilton"});
    add_seat(grid, {5, "ferrari", "Ferrari", {}}, {11, "lewis_hamilton", "Lewis Hamilton"});
    add_seat(grid, {NONE, "", "", {}}, {30, "free_agent", "Free Agent"});
    CHECK(grid.size() == 2 && grid[0].label == "ferrari" && grid[0].drivers.size() == 2 && grid[1].drivers.size() == 1,
          "the grid groups seats by team in list order, each driver once, and skips a seat with no team");
    CHECK(grid_json({grid[1]}) == "[{\"team\":2,\"label\":\"mclaren\",\"name\":\"McLaren\",\"drivers\":[{\"driver\":20,\"label\":"
                                  "\"lando_norris\",\"name\":\"Lando Norris\"}]}]",
          "the grid JSON lists each team with its drivers");
    CHECK(grid_json({{NONE, "x", "X", {}}}).find("\"team\":null") != std::string::npos, "an unresolved stat is null");

    std::vector<std::string> labels = {"ferrari_26", "mclaren_26", "ferrari"};
    CHECK(closest(labels, "ferrari") == "ferrari" && closest(labels, "mclaren") == "mclaren_26" &&
              closest({"lewis_hamilton"}, "hamilton") == "lewis_hamilton" && closest(labels, "audi").empty(),
          "a test adoption's label finds the grid's label: the same, a prefix, then a part");

    CHECK(other_seat(0x0100, 0, 0) == 0x0101 && other_seat(0x0101, 1, 0) == 0x0101 && other_seat(0x0101, 1, 1) == 0x0100 &&
              other_seat(0x0000, -1, 0) == 0x0101 && other_seat(0x0000, -1, 1) == 0x0100 && other_seat(0x0100, 0, -1) == 0x0100,
          "the teammate takes the other seat when his clashes with the player's or he has none");

    std::vector<Offer> offers = {{31, 7950000, false, 0.0f}, {12, 8070000, false, 0.0f}, {40, 8050000, false, 0.0f}};
    CHECK(first_offer(offers) == 1, "the first title sponsor offered is the one with the highest signing bonus");
    CHECK(offer_bonus({5, 8000000, true, 0.25f}) == 10000000 && offer_bonus({5, 8070400, true, 0.0f}) == 8070000 &&
              offer_bonus({5, 8070400, false, 0.0f}) == 8070400,
          "a signing bonus with a modifier list is scaled by modifier 7 and rounded to thousands");
    std::vector<Offer> scaled = {{1, 8000000, true, 0.0f}, {2, 7000000, true, 0.25f}};
    CHECK(first_offer(scaled) == 1, "the offers are ranked by the scaled bonus");
    std::vector<Offer> tie = {{7, 8000000, false, 0.0f}, {8, 8000000, false, 0.0f}, {-1, 9000000, false, 0.0f}};
    CHECK(first_offer(tie) == 0, "a tie goes to the earlier offer and an offer with no id is skipped");
    CHECK(first_offer({}) < 0, "no offers, no title sponsor");
    std::vector<Offer> locked = {{11, 8089000, true, 0.0f, true}, {12, 8070000, true, 0.0f}, {13, 7950000, true, 0.0f}};
    CHECK(first_offer(locked) == 1, "a sponsor the Corporate screen does not offer (+0x110 set) is never signed");
    CHECK(first_offer({{11, 8089000, true, 0.0f, true}}) < 0, "only locked sponsors, no title sponsor");

    CHECK(waived(DRIVER_SIGNING_BONUS, 0x2000, 0x2000, 0x2360) && waived(16, 0x21b0, 0x2000, 0x2360),
          "a driver signing bonus on the adopted team's accounts is waived");
    CHECK(!waived(17, 0x2000, 0x2000, 0x2360) && !waived(9, 0x2000, 0x2000, 0x2360) && !waived(3, 0x2000, 0x2000, 0x2360),
          "salaries, the power unit deal and the sponsor's signing bonus are not waived");
    CHECK(!waived(16, 0x2360, 0x2000, 0x2360) && !waived(16, 0x1e50, 0x2000, 0x2360),
          "another team's driver signing bonus is not waived");
    CHECK(!waived(16, 0x2000, 0, 0) && !waived(16, 0, 0, 0), "with no adopted start open nothing is waived");

    CHECK(!started({21, 26, 3, 9, 27}) && !started({}),
          "a ledger with only the start's entries (initial cash, entry bonus, sponsor signing, engine deal) is a start");
    CHECK(started({21, 26, 3, 4, 2, 11, 17}) && started({3, 17}),
          "a ledger with a week's payments (sponsor, corporate income, running costs, salaries) is past the start");
    std::vector<Threshold> tiers = {{500.0f, 1.0f}, {1500.0f, 2.0f}, {2500.0f, 3.0f}, {4000.0f, 4.0f}};
    CHECK(reached(tiers, 3500.0f, {}) == std::vector<size_t>({0, 1, 2}),
          "a renown of 3500 has reached every threshold up to 2500");
    CHECK(reached(tiers, 3500.0f, {500.0f, 2500.0f}) == std::vector<size_t>({1}), "a passed threshold is not reached again");
    CHECK(reached(tiers, 400.0f, {}).empty() && reached({}, 3500.0f, {}).empty(),
          "below the first threshold, or with no map, nothing is reached");
    std::vector<Sponsor> sponsors = {{0, 0, 0.0f}, {31, 0, 2.0f}, {58, 0, 2.0f}, {6, 0, 2.0f}, {41, 1, 2.0f}, {22, 0, 3.0f}};
    CHECK(discoverable(sponsors, 2.0f, {0, 58}) == std::vector<int16_t>({31, 6}),
          "a tier's title sponsors the team has no record of can be discovered");
    CHECK(discoverable(sponsors, 3.0f, {22}).empty() && discoverable(sponsors, 4.0f, {}).empty(),
          "a tier the team has all of, or one with no sponsor, has none to discover");

    const uint32_t forceindia = 30u << 16, created = (0x2au << 16) | 1u, real_row = 0u, no_row = NO_KEY;
    KitState adopted_live;
    adopted_live.live_read = adopted_live.live_existing = true;
    adopted_live.live_team = forceindia;
    adopted_live.latched = true;
    adopted_live.latched_team = forceindia;
    adopted_live.row_read = true;
    adopted_live.human_customisation = real_row;
    CHECK(kit_skip(adopted_live, forceindia) == KitSkip::adopted, "the adopted team's livery pass is skipped by the live read");
    CHECK(kit_skip(adopted_live, created) == KitSkip::none,
          "another team's pass in an adopted career runs when the player's row holds a customisation");
    KitState building = adopted_live;
    building.building = true;
    building.live_read = false;
    CHECK(kit_skip(building, created) == KitSkip::building, "any team's pass is skipped while an adopted career is created");
    KitState transition = adopted_live;
    transition.live_read = false;
    transition.live_existing = false;
    CHECK(kit_skip(transition, forceindia) == KitSkip::latched,
          "the latched adoption skips the adopted team's pass when the live read fails");
    CHECK(kit_skip(transition, created) == KitSkip::none, "the latched adoption does not skip another team's pass");
    transition.row_read = false;
    CHECK(kit_skip(transition, created) == KitSkip::unread,
          "an adopted career whose player's row does not read skips a pass for any team");
    KitState season2 = adopted_live;
    season2.human_customisation = no_row;
    CHECK(kit_skip(season2, created) == KitSkip::no_customisation && kit_skip(season2, forceindia) == KitSkip::adopted,
          "a row with no customisation skips the pass whatever key the game passes");
    KitState stock;
    stock.live_read = true;
    stock.live_team = created;
    stock.row_read = true;
    stock.human_customisation = real_row;
    CHECK(kit_skip(stock, created) == KitSkip::none, "a stock My Team career with a customisation keeps the game's own pass");
    KitState stock_unread = stock;
    stock_unread.row_read = false;
    CHECK(kit_skip(stock_unread, created) == KitSkip::none, "a stock career whose row does not read keeps the game's pass");
    stock.human_customisation = no_row;
    CHECK(kit_skip(stock, created) == KitSkip::no_customisation,
          "a stock career row with none customisation would fault, so it is skipped");

    {
        // A quick player: the team is picked, then the career being built loads, then the wizard creates it.
        const uintptr_t wizard = 0x1000;
        Adoption state, dropped, pick;
        pick.pending = true;
        pick.team = 477;
        pick.wizard = wizard;
        pick.option = 0x20;
        state = pick;
        CHECK(career_loaded(state, dropped, true, false) == Loaded::building && state.pending && state.team == 477,
              "the career being created loads after the team pick and the pick is kept");
        CHECK(for_create(state, dropped, wizard).team == 477, "and the creation takes the picked team");
        CHECK(career_loaded(state, dropped, true, true) == Loaded::dropped && !state.pending, "a saved career drops the pick");
        CHECK(for_create(state, dropped, wizard).team == 477 && !for_create(state, dropped, 0x2000).pending &&
                  !for_create(state, dropped, 0).pending,
              "only the wizard that picked gets a dropped pick back");
        state = pick;
        CHECK(career_loaded(state, dropped, false, false) == Loaded::dropped, "a Driver Career drops the pick");
        state = pick;
        state.path = "created team";
        CHECK(career_loaded(state, dropped, true, false) == Loaded::done && !state.pending &&
                  !for_create(state, dropped, wizard).pending,
              "a load after the creation ends the adoption for good");
        CHECK(career_loaded(state, dropped, true, false) == Loaded::nothing, "with nothing pending a load does nothing");
    }

    if (failures)
        printf("%d failure(s)\n", failures);
    else
        printf("all passed\n");
    return failures ? 1 : 0;
}
