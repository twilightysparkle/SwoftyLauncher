#include "core/boxes/picker/career_rebuild_logic.hpp"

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
    return failures ? 1 : 0;
}
