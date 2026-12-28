#include "core/boxes/picker/career_rebuild_logic.hpp"
#include "core/guards/env.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <utility>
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

namespace {

using namespace era_picker::career_rebuild;

struct Plan {
    bool career = false;
    std::string key, why;
    bool game_rules = false;
};

struct Game {
    Rules<Plan> rules;
    Season now{"dc-1", "f1_career_x", 2008, 0x1000, false, 1};
    std::string record = "box", why = "box stock/f1: no rule a career runs";
    std::vector<std::string> said;
    bool write_adds_records = false;
    int looked_up = 0, written = 0, put_backs = 0;
    bool game_rules = false;

    Gate gate() const { return {true, false}; }
    Season season() const { return now; }
    Plan look_up()
    {
        looked_up++;
        return {true, record, why, game_rules};
    }
    void write(const Plan &)
    {
        written++;
        now.records += write_adds_records;
    }
    void nothing(const Plan &) {}
    void put_back() { put_backs++; }
    void say(const std::string &line) { said.push_back(line); }

    Step rebuild(bool season_changed = false) { return rules.rebuild(*this, true, season_changed, "x"); }
    void rebuilds()
    {
        for (int i = 0; i < 60; i++)
            rebuild();
    }
};

void run_of_rebuilds()
{
    Game g;
    g.write_adds_records = true;
    CHECK(g.rebuild(true) == Step::apply, "a season's start puts its rules in");
    g.rebuilds();
    CHECK(g.looked_up == 1 && g.written == 1, "and 60 rebuilds after it neither look the season up nor write it again");

    Game none;
    none.record.clear();
    none.rebuilds();
    CHECK(none.looked_up == 1 && !none.written, "a season with nothing to put in is looked up once");

    CHECK(none.said.size() == 1 && none.said[0] == "x: the career season puts no rule in (box stock/f1: no rule a career runs)",
          "and its reason is said once");
    none.why = "no season is for 2009";
    none.now.year = 2009;
    none.rebuilds();
    CHECK(none.said.size() == 2 && none.said[1].find("no season is for 2009") != std::string::npos,
          "and again when the reason changes");

    g.rules.dropped();
    g.rebuilds();
    CHECK(g.looked_up == 2 && g.written == 2, "rules the game dropped go back in with one lookup");

    g.record = "changed";
    g.now.records++;
    g.rebuilds();
    CHECK(g.looked_up == 3 && g.written == 3, "a season record an add-on changed is read again, once");

    g.now.year = 2009;
    g.record = "next";
    g.rebuilds();
    CHECK(g.looked_up == 4 && g.written == 4, "another year is another lookup");

    Game load;
    load.rules.hold(load.look_up());
    load.rules.session_load(load);
    load.rebuilds();
    CHECK(load.looked_up == 2 && load.written == 1, "after a session load the rebuilds look once and keep its rules");

    load.rules.hold(load.look_up());
    CHECK(load.rules.rebuild(load, false, true, "x") == Step::busy, "a rebuild during a session load leaves it alone");
    load.record = "after";
    load.rules.session_load(load);
    CHECK(load.written == 1, "and the load still has its own plan");

    CHECK(load.rules.unload(), "an unload has rules to put back");
    load.rules.dropped();
    const int before = load.looked_up;
    load.rebuilds();
    CHECK(load.looked_up == before + 1 && load.written == 2, "a career loaded again looks its season up again");
}

void next_season(Game &g, bool game_rules)
{
    g.record.clear();
    g.game_rules = game_rules;
    g.now.year++;
    g.rebuild(true);
    g.rebuilds();
}

void season_without_rules()
{
    Game g;
    g.rebuild(true);
    next_season(g, true);
    CHECK(g.put_backs == 1, "a season with no rules of its own puts the last season's back, once");
    g.record = "box";
    g.now.year++;
    g.rebuild(true);
    CHECK(g.written == 2, "and a later season's rules go in again");

    Game never;
    next_season(never, true);
    CHECK(!never.put_backs, "a career that never had rules put in is left alone");

    Game dropped;
    dropped.rebuild(true);
    dropped.rules.dropped();
    next_season(dropped, true);
    CHECK(!dropped.put_backs, "so is one whose rules a box press or a put back already took out");

    Game unsure;
    unsure.rebuild(true);
    next_season(unsure, false);
    CHECK(!unsure.put_backs, "a season that names rules it cannot put in yet keeps what is in");
}

namespace sr = runtime::standings_recount;

// A career's standings as the game keeps them: finishing positions stay, a rebuild counts them with the points the setup
// mode holds then.
struct Standings {
    static constexpr uint64_t LIST = 0x5208, VTABLE = 0x14566;
    Game game;
    sr::Recount recount;
    std::vector<int> finished{1, 3, 6};
    bool extras = false, hq = true, answers_without_rules = false;
    int total = 0, rebuilds = 0;

    Standings()
    {
        game.record.clear();
        game.why = "no career is loaded";
    }

    void rebuild(uint64_t list = LIST)
    {
        const Step s = game.rebuild();
        rebuilds++;
        total = 0;
        for (int p : finished)
            total += points(p);
        recount.rebuilt({list, VTABLE, extras}, answers_without_rules ? sr::Rules::out : counted(s));
    }

    int points(int position) const
    {
        static constexpr int modern[] = {25, 18, 15, 12, 10, 8, 6, 4, 2, 1}, y2008[] = {10, 8, 6, 5, 4, 3, 2, 1, 0, 0};
        return (game.rules.in() ? y2008 : modern)[position - 1];
    }

    void season_known()
    {
        game.record = "box";
        game.rebuild(true);
    }

    sr::Act frame(uint64_t current = LIST)
    {
        const sr::Act act = hq ? recount.take({current, VTABLE, false}, game.rules.in()) : sr::Act::wait;
        if (act == sr::Act::rebuild)
            rebuild();
        return act;
    }

    void frames()
    {
        for (int i = 0; i < 60; i++)
            frame();
    }

    void unload()
    {
        game.rules.unload();
        game.rules.dropped();
        game.record.clear();
        recount.unload();
    }
};

void points_after_the_standings()
{
    Standings s;
    s.rebuild();
    s.frames();
    CHECK(s.total == 48 && s.rebuilds == 1, "standings built before the career's year is known count modern points");
    s.season_known();
    CHECK(s.total == 48, "and putting the season's points in alone leaves them so");
    s.hq = false;
    s.frames();
    CHECK(s.rebuilds == 1, "nothing is built outside a settled Team HQ");
    s.hq = true;
    s.frames();
    CHECK(s.total == 19 && s.rebuilds == 2, "in Team HQ the game builds them once more, with the season's points");

    s.unload();
    s.rebuild();
    CHECK(s.total == 48, "loading the career again counts modern points again");
    s.season_known();
    s.frames();
    CHECK(s.total == 19 && s.rebuilds == 4, "and is put right once more");

    Standings right;
    right.season_known();
    right.rebuild();
    right.frames();
    CHECK(right.total == 19 && right.rebuilds == 1, "standings built with the points in are left alone");

    Standings healed;
    healed.rebuild();
    healed.season_known();
    healed.rebuild();
    healed.frames();
    CHECK(healed.rebuilds == 2, "so are standings the game built again itself");

    Standings loop;
    loop.answers_without_rules = true;
    loop.rebuild();
    loop.season_known();
    loop.frames();
    CHECK(loop.rebuilds == 2, "a rebuild that counts without the rules again brings no third");

    Standings extra;
    extra.extras = true;
    extra.rebuild();
    extra.season_known();
    CHECK(extra.frame() == sr::Act::extras && extra.frame() == sr::Act::wait && extra.rebuilds == 1,
          "standings holding points of the game's own stay, and that is said once");

    Standings other;
    other.rebuild(0x9208);
    other.season_known();
    other.frames();
    CHECK(other.rebuilds == 1, "another championship's standings are not the career's");

    CHECK(counted(Step::busy) == sr::Rules::unchanged && counted(Step::off) == sr::Rules::unchanged,
          "a rebuild inside a session load, or with the rules off, owes nothing");
}

struct Flow {
    std::map<std::string, std::pair<uint32_t, uint64_t>> states;
    uint64_t now = 100000;

    void set(const char *name, uint32_t status) { states[name] = {status, now}; }
    void enter_hq()
    {
        set("StateTeamHQ", 2);
        set("StateTeamHQUpdate", 2);
    }
    void leave_hq(const char *to)
    {
        states.clear();
        set(to, 1);
    }
    bool ready(bool due = true) const
    {
        return sr::team_hq_ready(
            [&](const char *name, uint64_t &age) {
                auto it = states.find(name);
                age = it == states.end() ? 0 : now - it->second.second;
                return it == states.end() ? 0u : it->second.first;
            },
            due);
    }
};

void season_end()
{
    Flow flow;
    Standings s;
    auto frame = [&] {
        s.hq = flow.ready();
        s.frame();
        flow.now += 16;
    };
    s.rebuild();
    s.season_known();
    flow.set("StateTeamHQ", 1);
    frame();
    CHECK(s.rebuilds == 1, "Team HQ loading brings no rebuild");
    flow.enter_hq();
    frame();
    CHECK(s.total == 19 && s.rebuilds == 2, "Team HQ's first frame does, so a season ended in the next one ends right");
    flow.leave_hq("StateTeamHQToSession");
    frame();
    flow.leave_hq("StateTeamHQUpdate");
    flow.enter_hq();
    frame();
    frame();
    CHECK(s.rebuilds == 2, "and going back into Team HQ brings no second");

    Standings late;
    late.rebuild();
    late.season_known();
    flow.leave_hq("StateTeamHQToSession");
    late.hq = flow.ready();
    late.frame();
    CHECK(late.rebuilds == 1, "leaving Team HQ brings none");
}

void team_hq()
{
    Flow flow;
    flow.set("StateTeamHQUpdate", 2);
    CHECK(!flow.ready(), "with Team HQ's own state not seen, its update must settle");
    flow.now += 749;
    CHECK(!flow.ready(), "for 750 ms");
    flow.now += 1;
    CHECK(flow.ready() && !flow.ready(false), "and is looked at only when due");
    flow.enter_hq();
    CHECK(flow.ready(false), "with it updating, the first frame will do");
    bool any = false;
    for (const char *busy : {"StateTeamHQTimeAdvance", "StateTeamHQToSession", "StateTeamHQEndOfSeason", "StateTeamHQSeasonBreak",
                             "StateLoadSession", "StateSession", "StateUnloadSession"}) {
        flow.set(busy, 1);
        any = any || flow.ready();
        flow.states.erase(busy);
    }
    CHECK(!any, "a session, its load or unload, a time advance and a season's end all hold it back");
    for (uint32_t status : {0u, 1u, 3u}) {
        flow.set("StateTeamHQUpdate", status);
        any = any || flow.ready();
    }
    CHECK(!any, "so does Team HQ entering or leaving");

    sr::Recount r;
    r.rebuilt({1, 2, false}, sr::Rules::out);
    r.first_update(500);
    CHECK(r.first_update(900) == 500, "the log counts from Team HQ's first update");
    r.unload();
    CHECK(r.first_update(900) == 900, "and anew for the next career");
}

using Records = std::vector<sr::sd::Record>;

// A session's records: the drivers `order` in finishing order, with `points` from first place on.
Records scored(const std::vector<uint32_t> &order, const std::vector<int32_t> &points)
{
    Records out;
    for (size_t i = 0; i < order.size(); i++)
        out.push_back({order[i] << 16 | 1, i < points.size() ? points[i] : 0});
    return out;
}

std::vector<sr::sd::PointsRound> rounds(const Records &records, uint32_t id = 15) { return {{{id, records}}}; }

void order_around_the_rebuild()
{
    const std::vector<int32_t> modern{25, 18, 15, 12, 10, 8, 6, 4, 2, 1}, y2009{10, 8, 6, 5, 4, 3, 2, 1};
    const std::vector<uint32_t> order{7, 532, 528, 545, 542, 14, 531, 538, 560, 551, 544};
    CHECK(sr::order_changes(rounds(scored(order, modern)), rounds(scored(order, y2009))).empty(),
          "2009 points with the same results change no order");

    std::vector<uint32_t> swapped = order;
    std::swap(swapped[4], swapped[9]);
    const std::string said = sr::order_changes(rounds(scored(order, modern)), rounds(scored(swapped, y2009)));
    CHECK(said.starts_with("1 session(s): round 1 session 15 drivers ") && said.find(" 542") != std::string::npos &&
              said.find(" 551") != std::string::npos && said.find(" 545") == std::string::npos,
          "fifth and tenth exchanged is named, with the first four right and left out");
    CHECK(sr::order_changes(rounds(scored(order, modern)), rounds(scored(swapped, modern))).find(" 542") != std::string::npos,
          "with the same points too");

    std::vector<uint32_t> tail = order;
    std::swap(tail[9], tail[10]);
    CHECK(sr::order_changes(rounds(scored(order, modern)), rounds(scored(tail, modern))) ==
              "1 session(s): round 1 session 15 drivers 544 551",
          "a driver who scores without having scored is named with the one he passed");

    Records lap = scored(order, modern);
    lap[9].points += 1;
    CHECK(sr::order_changes(rounds(lap), rounds(scored(order, y2009))).empty(),
          "a fastest lap's point that made two level does not");

    Records adjusted = scored(order, y2009);
    adjusted.push_back({544u << 16 | 1, 10});
    CHECK(sr::order_changes(rounds(scored(order, modern)), rounds(adjusted)).find(" 544") != std::string::npos,
          "points an add-on adds in the rebuild are named");
    auto apart = rounds(scored(order, y2009));
    apart[0].push_back({0, {{544u << 16 | 1, 10}, {7u << 16 | 1, -10}}});
    CHECK(sr::order_changes(rounds(scored(order, modern)), apart) == "1 session(s): round 1 session 0 drivers 7 544",
          "so are those in a session of their own");

    std::vector<sr::sd::PointsRound> many, moved;
    for (int i = 0; i < 6; i++) {
        many.push_back({{15, scored(order, modern)}});
        moved.push_back({{15, scored(swapped, modern)}});
    }
    const std::string six = sr::order_changes(many, moved);
    CHECK(six.starts_with("6 session(s): ") && six.ends_with("; ...") && six.find("round 5") == std::string::npos,
          "and a long list is cut after four sessions");
}

// Memory that reads only inside its bytes.
struct Bytes {
    std::vector<uint8_t> at = std::vector<uint8_t>(0x400);
    void put(uint64_t where, uint64_t v) { std::memcpy(&at[where], &v, sizeof v); }
};

bool read_bytes(uint64_t from, void *out, size_t n, void *user)
{
    auto &b = static_cast<Bytes *>(user)->at;
    if (from >= b.size() || n > b.size() - from)
        return false;
    std::memcpy(out, &b[from], n);
    return true;
}

void scores_that_do_not_read()
{
    Bytes b;
    std::vector<sr::sd::PointsRound> out;
    CHECK(sr::read_scores(0x100, read_bytes, &b, out) && out.empty(), "a season without a round reads as empty");
    b.put(0x120, 0x200);
    b.put(0x128, 0x210);
    CHECK(!sr::read_scores(0x100, read_bytes, &b, out), "half a round does not read");
    CHECK(!sr::read_scores(0x100000, read_bytes, &b, out), "nor does memory that isn't there");
}
}

static void recount_switch()
{
    namespace recount = runtime::standings_recount;
    int asked = 0;
    auto layout = [&] { return ++asked > 0; };
    auto on = [](const char *value) { return !swofty_core::guards::switch_off(value); };
    for (const char *value : {"0", "off"})
        CHECK(!recount::armed(on(value), layout), "SWOFTY_STANDINGS_RECOUNT=0 turns the recount off");
    CHECK(!asked, "and the layout isn't looked up");
    for (const char *value : {static_cast<const char *>(nullptr), "", "1", "on"})
        CHECK(recount::armed(on(value), layout), "without that the recount is on");
    CHECK(!recount::armed(true, [] { return false; }), "but not on a build whose layout doesn't hold");
}

int main()
{
    Facts f;
    CHECK(step(f) == Step::not_career && !runs(step(f)), "a rebuild outside a career puts nothing in");
    f.career = true;
    f.has_rules = true;
    CHECK(step(f) == Step::apply && runs(step(f)), "a career rebuild with its season known puts the season's rules in first");
    f.applied = true;
    CHECK(step(f) == Step::keep && !runs(step(f)), "a rebuild after the rules are in keeps them");
    f.applied = false;
    f.has_rules = false;
    CHECK(step(f) == Step::nothing && !runs(step(f)), "a rebuild whose season has nothing to put in writes nothing");
    f.has_rules = true;
    f.lock_free = false;
    CHECK(step(f) == Step::busy && !runs(step(f)), "a rebuild inside a session load leaves the rules to the load");
    f.lock_free = true;
    f.off = true;
    CHECK(step(f) == Step::off && line(step(f), "x").empty(), "SWOFTY_CAREER_RULES=0 puts nothing in and says nothing");

    run_of_rebuilds();
    season_without_rules();
    points_after_the_standings();
    season_end();
    team_hq();
    order_around_the_rebuild();
    scores_that_do_not_read();
    recount_switch();
    return failures ? 1 : 0;
}
