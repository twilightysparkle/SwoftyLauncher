// Host test for per_package.hpp and the box fuel plan of data_session.cpp (fuel_plan.hpp): entry targets by track,
// venue or the id's last code, a variant package inheriting its base's entries with its own winning, and the
// writes and put-back order of the fuel plan over a fake data set. native/test/run_tests.sh track_lists builds and runs it.
#include "fixture.hpp"

#include "core/apply/tracks/fuel_plan.hpp"

int main()
{
    trk::Base base = cs_base();
    std::vector<std::pair<std::string, Value>> recs = {
        {"cs/f1_2016/hockenheim",
         Value::object({{"venue", Value("venue/albert_park")}, {"fuel", Value::object({{"burn_per_lap", Value(1.9)}})}})},
        {"cs/f1_2016/monaco", Value::object({{"offered", Value(false)}})},
        {"cs/f1_2016/sochi", Value::object({{"venue", Value("venue/sochi?")}})},
        {"cs/f1_2016/okay", Value::object({{"track", Value("mod.okayama/okayama")}, {"order", Value(2)}})},
        {"cs/f1_2016_v10/melbourne", Value::object({{"fuel", Value::object({{"burn_per_lap", Value(2.1)}})}})},
        {"cs/f1_2016_v10/monaco", Value::object({{"offered", Value(true)}, {"fuel", Value()}})}};
    trk::Entries e = trk::resolve_entries(base, recs);
    expect(e.by_track.size() == 3, "three targets: Melbourne, Monaco and Okayama");
    expect(e.of("game/melbourne") && e.of("game/melbourne")->id == "cs/f1_2016_v10/melbourne" && e.of("game/melbourne")->burn &&
               *e.of("game/melbourne")->burn > 2.09f,
           "the variant's own entry for a target wins over its base's (venue/albert_park resolves to Melbourne)");
    expect(e.of("game/monaco") && e.of("game/monaco")->offered && !e.of("game/monaco")->burn,
           "the variant offers Monaco again; a null fuel writes nothing");
    expect(e.of("mod.okayama/okayama") && e.of("mod.okayama/okayama")->order == 2, "an entry by track id keeps its order");
    expect(e.lines.size() == 1 &&
               e.lines[0] == "[tracks] cs/f1_2016/sochi: no track for venue/sochi? (optional); nothing applied",
           "an entry whose venue has no track is skipped with a line");
    expect(trk::entry_of_package("cs/f1_2016/monaco", "cs/f1_2016") &&
               !trk::entry_of_package("cs/f1_2016_v10/monaco", "cs/f1_2016") &&
               !trk::entry_of_package("cs/f1_2016", "cs/f1_2016") && !trk::entry_of_package("cs/f1_2016/a/b", "cs/f1_2016"),
           "a package's entries are the ids one level under it");

    std::vector<std::pair<std::string, Value>> all = {
        {"cs/f1_2016/bahrain", Value::object({{"package", Value("cs/f1_2016")}, {"order", Value(1)}})},
        {"ig9.checks/monaco",
         Value::object({{"package", Value("cs/f1_2017")}, {"fuel", Value::object({{"burn_per_lap", Value(2.5)}})}})},
        {"ig9.checks/melbourne", Value::object({{"package", Value("cs/f1_2016")}, {"offered", Value(false)}})},
        {"cs/f1_2016_v10/melbourne", Value::object({{"package", Value("cs/f1_2016_v10")}, {"offered", Value(true)}})}};
    std::vector<std::pair<std::string, Value>> got = trk::chain_records(all, {"cs/f1_2017"});
    expect(got.size() == 1 && got[0].first == "ig9.checks/monaco",
           "a record of another addon whose package field names the box is one of its entries");
    trk::Entries other = trk::resolve_entries(base, got);
    expect(other.of("game/monaco") && other.of("game/monaco")->burn && *other.of("game/monaco")->burn > 2.49f,
           "its target is the base track its key names, with its fuel");
    got = trk::chain_records(all, {"cs/f1_2016_v10", "cs/f1_2016"});
    expect(got.size() == 3 && got[0].first == "cs/f1_2016/bahrain" && got[1].first == "ig9.checks/melbourne" &&
               got[2].first == "cs/f1_2016_v10/melbourne",
           "the base package's entries (its own and others naming it) come before the variant's");
    trk::Entries chained = trk::resolve_entries(base, got);
    expect(chained.of("game/melbourne")->offered && chained.of("game/bahrain")->order == 1,
           "the variant's own entry wins over another addon's entry for its base");
    expect(trk::entry_for("x/y", Value::object({{"package", Value("cs/f1_2016")}}), "cs/f1_2016") &&
               !trk::entry_for("x/y", Value::object({{"package", Value("cs/f1_2017")}}), "cs/f1_2016") &&
               trk::entry_for("cs/f1_2016/a", Value::object({}), "cs/f1_2016"),
           "an entry is a package's by its id or by its package field");

    trk::fuel::Set set;
    set.tracks.push_back({0, 0x1000, 0x10, "melbourne", {}});
    set.tracks.push_back({1, 0x2000, 0x20, "monaco", {}});
    set.tracks[0].fuel.burn = 1.3f;
    set.tracks[0].fuel.count = 1;
    set.tracks[1].fuel.burn = 1.1f;
    set.tracks[1].fuel.count = 1;
    std::vector<trk::FuelWrite> plan = trk::plan_box_fuel(base, e, {&set}, "");
    expect(plan.size() == 1 && plan[0].object == 0x1000 && plan[0].after.burn > 2.09f && plan[0].before.burn < 1.31f &&
               plan[0].entry == "cs/f1_2016_v10/melbourne",
           "the box's burn per lap goes to its track in the set the session reads");
    plan = trk::plan_box_fuel(base, e, {&set}, "monaco");
    expect(plan.empty(), "only the session's track is written when it is known");
    set.tracks[0].fuel.burn = 2.1f;
    plan = trk::plan_box_fuel(base, e, {&set}, "melbourne");
    expect(plan.empty(), "a track already at the box's value is not written");
    set.tracks[0].fuel.count = 9;
    set.tracks[0].fuel.burn = 1.3f;
    plan = trk::plan_box_fuel(base, e, {&set}, "");
    expect(plan.empty(), "a track whose fuel rows don't read as fuel is not written");

    set.tracks[0].fuel.count = 1;
    set.tracks[0].fuel.burn = 1.74f;
    std::vector<trk::FuelWrite> data_plan;
    std::map<std::string, std::string> seeded_only;
    if (trk::burn_from_addon(seeded_only))
        trk::plan_burn(data_plan, set, "melbourne", 1.30f, "game/melbourne/f1_2026");
    expect(data_plan.empty(), "a seeded track.data record no addon changed plans no burn write over another writer's value");
    std::map<std::string, std::string> changed = {{"/fuel/burn_per_lap", "mod.hockenheim"}};
    if (trk::burn_from_addon(changed))
        trk::plan_burn(data_plan, set, "melbourne", 1.62f, "game/melbourne/f1_2026");
    expect(data_plan.size() == 1 && data_plan[0].after.burn > 1.61f && data_plan[0].before.burn > 1.73f,
           "a record an addon changed still writes its burn");
    expect(trk::burn_from_addon({{"", "a"}}) && trk::burn_from_addon({{"/fuel", "a"}}) && !trk::burn_from_addon({{"/laps", "a"}}),
           "an origin on the record, its fuel or the burn counts; one on another field does not");
    expect(trk::burn_from_addon({}, "mod.okayama") && !trk::burn_from_addon({}, "game"),
           "an addon's own track.data record counts with no origins; the game's seeded one does not");

    // pit.speed_limit per box (pre-1994 boxes: no limit, written as a high value)
    std::vector<std::pair<std::string, Value>> precs = {
        {"cs/f1_1960/melbourne", Value::object({{"pit", Value::object({{"speed_limit", Value(300)}})}})},
        {"cs/f1_1960/monaco", Value::object({{"pit", Value::object({{"speed_limit", Value(0)}})}})}};
    trk::Entries pe = trk::resolve_entries(base, precs);
    expect(pe.of("game/melbourne")->pit_speed && *pe.of("game/melbourne")->pit_speed == 300.f && !pe.of("game/monaco")->pit_speed,
           "pit.speed_limit is read per entry; 0 or out of range writes nothing");
    std::map<uintptr_t, float> mem = {{0x1000 + trk::kPitSpeed, 80.f}, {0x2000 + trk::kPitSpeed, 60.f}};
    auto rd = [&](uintptr_t at, float &v) {
        auto it = mem.find(at);
        if (it == mem.end())
            return false;
        v = it->second;
        return true;
    };
    trk::fuel::Set set2 = set;
    std::vector<trk::PitWrite> pplan = trk::plan_box_pit(base, pe, {&set, &set2}, "", rd);
    expect(pplan.size() == 1 && pplan[0].object == 0x1000 && pplan[0].before == 80.f && pplan[0].after == 300.f,
           "the box's pit speed limit goes to its track once per track object, keeping the game's value");
    expect(trk::plan_box_pit(base, pe, {&set}, "monaco", rd).empty(), "only the session's track when it is known");
    mem[0x1000 + trk::kPitSpeed] = 300.f;
    expect(trk::plan_box_pit(base, pe, {&set}, "", rd).empty(), "a track already at the box's limit is not written");
    mem[0x1000 + trk::kPitSpeed] = -1.f;
    expect(trk::plan_box_pit(base, pe, {&set}, "", rd).empty(), "a value that is not a pit speed limit is left alone");

    // laps per box: TrackDataTrack +0xe0 -> value slot -> record; the record's int list (begin +0x10, end +0x18)
    std::vector<std::pair<std::string, Value>> lrecs = {{"cs/f1_1950/melbourne", Value::object({{"laps", Value(90)}})},
                                                        {"cs/f1_1950/monaco", Value::object({{"laps", Value(0)}})}};
    trk::Entries le = trk::resolve_entries(base, lrecs);
    expect(le.of("game/melbourne")->laps == 90 && !le.of("game/monaco")->laps && !trk::laps_of(Value(1000)) &&
               !trk::laps_of(Value("58")) && trk::laps_of(Value(1)) == 1,
           "laps is read per entry; 0, above 999 or not a whole number writes nothing");
    std::map<uintptr_t, uintptr_t> ptrs = {{0x1000 + trk::kLapsSlot, 0x5000},
                                           {0x5000, 0x6000},
                                           {0x6000 + trk::kListBegin, 0x7000},
                                           {0x6000 + trk::kListEnd, 0x700c}};
    std::map<uintptr_t, int32_t> ints = {{0x7000, 58}, {0x7004, 58}, {0x7008, 30}};
    auto rp = [&](uintptr_t at, uintptr_t &v) {
        auto it = ptrs.find(at);
        if (it == ptrs.end())
            return false;
        v = it->second;
        return true;
    };
    auto ri = [&](uintptr_t at, int32_t &v) {
        auto it = ints.find(at);
        if (it == ints.end())
            return false;
        v = it->second;
        return true;
    };
    trk::fuel::Set dset = set, dset2 = set, sprint = set;
    dset.formats = dset2.formats = 1u << trk::fuel::kFormatDefault;
    sprint.formats = 1u << trk::fuel::kFormatSprint;
    std::vector<trk::LapsWrite> lplan = trk::plan_box_laps(base, le, {&dset, &dset2, &sprint}, "", rp, ri);
    expect(lplan.size() == 2 && lplan[0].at == 0x7000 && lplan[1].at == 0x7004 && lplan[0].before == 58 && lplan[0].after == 90 &&
               lplan[0].track == "melbourne",
           "the box's laps go into the race's entries of the list once per address (a shared record is written once); "
           "an entry with another race's laps stays");
    expect(trk::plan_box_laps(base, le, {&sprint}, "", rp, ri).empty(), "a sprint set's list is left alone");
    expect(trk::plan_box_laps(base, le, {&dset}, "monaco", rp, ri).empty(), "only the session's track when it is known");
    ints[0x7000] = ints[0x7004] = 90;
    expect(trk::plan_box_laps(base, le, {&dset}, "", rp, ri).empty(), "a list already at the box's laps is not written");
    ints[0x7000] = 0;
    expect(trk::plan_box_laps(base, le, {&dset}, "", rp, ri).empty(), "a list that does not hold a lap count is left alone");
    ints[0x7000] = 58;
    ptrs[0x6000 + trk::kListEnd] = 0x7000 + 4 * 9;
    expect(trk::plan_box_laps(base, le, {&dset}, "", rp, ri).empty(), "a list longer than 8 entries is not a lap list");
    ptrs.erase(0x1000 + trk::kLapsSlot);
    expect(trk::plan_box_laps(base, le, {&dset}, "", rp, ri).empty(), "an unreadable slot writes nothing");
    expect(trk::kLapsSlot == 0xe0 && trk::kListBegin == 0x10 && trk::kListEnd == 0x18,
           "number_of_laps slot at TrackDataTrack +0xe0 (0x142e46e8c), int list begin/end at record +0x10/+0x18 (0x1445a4c80)");

    std::vector<trk::fuel::Set> stock(5);
    auto masks = [](trk::fuel::Set &x, uint32_t modes, uint32_t seasons, uint32_t formats) {
        x.modes = modes, x.seasons = seasons, x.formats = formats;
    };
    masks(stock[0], 1u << 0 | 1u << 20, 1u << 5, 1u << 0);
    masks(stock[1], 1u << 0 | 1u << 20, 1u << 5, 1u << 1);
    masks(stock[2], 1u << 0 | 1u << 20, 1u << 7, 1u << 0);
    masks(stock[3], 1u << 0 | 1u << 20, 1u << 7, 1u << 1);
    masks(stock[4], 1u << 13, 1u << 8, 1u << 0);
    trk::Query q{20, 7, true};
    std::vector<const trk::fuel::Set *> read = trk::query_sets(stock, q);
    expect(read.size() == 2 && read[0] == &stock[2] && read[1] == &stock[3],
           "the session's query (swofty_f1, season_2025) reads f1_2025 and its sprint set");
    std::vector<const trk::fuel::Set *> into = trk::box_sets(stock, 20, &q);
    expect(into.size() == 4 && into[0] == &stock[0] && into[3] == &stock[3],
           "a box's fuel goes into every set its setup mode can read, whatever the season");
    trk::Query unused{20, 0, false};
    expect(trk::query_sets(stock, unused).front() == &stock[0] && trk::box_sets(stock, 20, &unused).size() == 4,
           "a query whose season is unused reads the first swofty_f1 set, which the box's writes cover");
    trk::Query stock26{13, 8, true};
    into = trk::box_sets(stock, 20, &stock26);
    expect(into.size() == 5 && into.back() == &stock[4], "a session query in another setup mode adds the sets it reads");
    expect(trk::box_sets(stock, 20, nullptr).size() == 4 && trk::box_sets(stock, 40, nullptr).empty(),
           "at the box press, without a query: the setup mode's sets; an out-of-range mode: none");
    expect(trk::set_masks({&stock[2]}) == "modes 0x100001 seasons 0x80 formats 0x1", "the log names a set by its masks");

    std::vector<trk::FuelWrite> done = {{0x1000, "melbourne", "a", {}, {}}, {0x2000, "monaco", "b", {}, {}}};
    std::vector<uintptr_t> order;
    for (auto it = done.rbegin(); it != done.rend(); ++it)
        order.push_back(it->object);
    expect(order == std::vector<uintptr_t>{0x2000, 0x1000}, "writes are put back in reverse order");

    // tyres per box (track.per_package 1.1): TrackDataTrack +0x48 / +0x50 / +0x58 hold physical compound row pointers
    std::vector<std::pair<std::string, Value>> trecs = {
        {"cs/f1_1950/melbourne",
         Value::object({{"tyres", Value::object({{"softer", Value("harder")}, {"medium", Value("harder")}})}})},
        {"cs/f1_1950/monaco", Value::object({{"tyres", Value::object({{"softer", Value("C1")}, {"harder", Value("")}})}})},
        {"cs/f1_1950/bahrain", Value::object({{"tyres", Value::object({{"softer", Value("C 3")}, {"medium", Value(3)}})}})}};
    trk::Entries te = trk::resolve_entries(base, trecs);
    expect(te.of("game/melbourne")->tyres && (*te.of("game/melbourne")->tyres)[0] == "harder" &&
               (*te.of("game/melbourne")->tyres)[2].empty() && te.of("game/monaco")->tyres &&
               (*te.of("game/monaco")->tyres)[2].empty() && !te.of("game/bahrain")->tyres,
           "tyres is read per entry: an empty, non-string or badly named slot keeps the track's own");
    expect(trk::tyre_slot_named("softer") == 0 && trk::tyre_slot_named("harder") == 2 && trk::tyre_slot_named("C3") == -1 &&
               trk::tyre_slot_named("Harder") == -1,
           "the slot words are softer, medium and harder; anything else names a compound");
    expect(trk::tyres_name_compounds(te) && !trk::tyres_name_compounds(trk::resolve_entries(base, {trecs[0]})),
           "the core reads the seeded names only when an entry names a compound");
    std::map<uintptr_t, uintptr_t> cmem = {{0x1000 + trk::kCompounds, 0xa050}, {0x1008 + trk::kCompounds, 0xa028},
                                           {0x1010 + trk::kCompounds, 0xa000}, {0x2000 + trk::kCompounds, 0xa078},
                                           {0x2008 + trk::kCompounds, 0xa050}, {0x2010 + trk::kCompounds, 0xa028}};
    auto rc = [&](uintptr_t at, uintptr_t &v) {
        auto it = cmem.find(at);
        if (it == cmem.end())
            return false;
        v = it->second;
        return true;
    };
    std::vector<trk::fuel::Set> live(1);
    live[0].modes = 1u << trk::fuel::kModeF1;
    live[0].seasons = 1u << trk::fuel::kSeason2025;
    live[0].formats = 1u << trk::fuel::kFormatDefault;
    live[0].tracks = set.tracks;
    std::map<std::string, std::array<std::string, 3>> seeded = {{"f1_2025|melbourne", {"C3", "C2", "C1"}},
                                                                {"f1_2025|monaco", {"SuperSoft", "C3", "C2"}}};
    auto names = [&](std::string_view s, std::string_view t) -> const std::array<std::string, 3> * {
        auto it = seeded.find(std::string(s) + "|" + std::string(t));
        return it == seeded.end() ? nullptr : &it->second;
    };
    trk::CompoundRows rows = trk::compound_rows(live, names, rc);
    expect(rows.by_name.size() == 4 && rows.by_name.at("C1") == 0xa000 && rows.by_name.at("SuperSoft") == 0xa078 &&
               rows.dropped.empty(),
           "the compound rows by name come from the stock tracks' seeded names and their live pointers");
    std::set<std::string> missing;
    std::vector<trk::TyreWrite> tplan = trk::plan_box_tyres(base, te, {&live[0], &live[0]}, "", rows, {}, rc, &missing);
    expect(tplan.size() == 3 && tplan[0].object == 0x1000 && tplan[0].slot == 0 && tplan[0].before == 0xa050 &&
               tplan[0].after == 0xa000 && tplan[1].slot == 1 && tplan[1].after == 0xa000 && tplan[2].object == 0x2000 &&
               tplan[2].slot == 0 && tplan[2].before == 0xa078 && tplan[2].after == 0xa000 && missing.empty(),
           "softer and medium take the track's own harder; a named compound takes its row; each slot once per object");
    expect(trk::plan_box_tyres(base, te, {&live[0]}, "monaco", rows, {}, rc).size() == 1 &&
               trk::plan_box_tyres(base, te, {&live[0]}, "melbourne", rows, {}, rc).size() == 2,
           "only the session's track when it is known");
    std::vector<trk::TyreWrite> held = {{0x1000, 2, "melbourne", "x", "C3", 0xa000, 0xa050}};
    cmem[0x1010 + trk::kCompounds] = 0xa050;
    std::vector<trk::TyreWrite> again = trk::plan_box_tyres(base, te, {&live[0]}, "melbourne", rows, held, rc);
    expect(again.size() == 2 && again[0].after == 0xa000 && again[1].after == 0xa000,
           "a slot word reads the slot's value from before the core's own writes");
    cmem[0x1010 + trk::kCompounds] = 0xa000;
    cmem[0x1000 + trk::kCompounds] = cmem[0x1008 + trk::kCompounds] = 0xa000;
    expect(trk::plan_box_tyres(base, te, {&live[0]}, "melbourne", rows, {}, rc).empty(),
           "a slot already at the box's compound is not written");
    cmem.erase(0x1008 + trk::kCompounds);
    cmem[0x1000 + trk::kCompounds] = 0xa050;
    expect(trk::plan_box_tyres(base, te, {&live[0]}, "melbourne", rows, {}, rc).empty(),
           "a track without three readable compounds is left alone");
    cmem[0x1008 + trk::kCompounds] = 0xa028;
    trk::CompoundRows none;
    trk::plan_box_tyres(base, te, {&live[0]}, "", none, {}, rc, &missing);
    expect(missing.size() == 1 && *missing.begin() == "C1", "a compound no stock track holds is reported, not written");
    seeded["f1_2025|monaco"] = {"C3", "C2", "C1"};
    trk::CompoundRows stale = trk::compound_rows(live, names, rc);
    expect(stale.by_name.empty() && stale.dropped.size() == 3, "a name seen with two rows (or a row with two names) is dropped");
    expect(trk::kCompounds == 0x48, "TyreData compounds at TrackDataTrack +0x48 (0x142e46301), read by the slot build");

    printf("%s\n", fails ? "per_package_test: FAILED" : "per_package_test: all passed");
    return fails ? 1 : 0;
}
