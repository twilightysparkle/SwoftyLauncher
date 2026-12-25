#include "core/career/rnd/rnd_logic.hpp"

#include <cstdio>
#include <cstring>
#include <string>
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

using namespace career::rnd;

struct Fake {
    static constexpr uint64_t BASE = 0x100000;
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x40000);
    uint64_t next = BASE + 0x1000;

    uint64_t alloc(size_t n)
    {
        uint64_t at = next;
        next += (n + 15) & ~size_t(15);
        return at;
    }
    template <class T> void put(uint64_t at, T v) { memcpy(&bytes[at - BASE], &v, sizeof v); }
    void span(uint64_t field, uint64_t b, uint64_t e)
    {
        put(field, b);
        put(field + 8, e);
    }
    uint64_t cstr(const char *s)
    {
        uint64_t at = alloc(strlen(s) + 1);
        memcpy(&bytes[at - BASE], s, strlen(s) + 1);
        return at;
    }
    Mem mem() { return Mem{read, this}; }
    static bool read(uint64_t at, void *out, size_t n, void *user)
    {
        auto *f = static_cast<Fake *>(user);
        if (at < BASE || at + n > BASE + f->bytes.size())
            return false;
        memcpy(out, &f->bytes[at - BASE], n);
        return true;
    }
};

static constexpr uint32_t key(uint16_t stat, uint8_t kind = 0) { return uint32_t(stat) << 16 | kind; }

struct StateRow {
    uint8_t state;
    uint8_t adaptation = 0;
    bool enabled = true, locked = false;
};

static void inst(Fake &f, uint64_t at, uint32_t hash, uint8_t dept, const char *name, std::vector<StateRow> states,
                 uint16_t rs = NO_DAY, uint16_t re = NO_DAY)
{
    f.put<uint64_t>(at + INST_NAME, f.cstr(name));
    f.put<uint32_t>(at + INST_HASH, hash);
    f.put<int32_t>(at + INST_COST, 100);
    f.put<int32_t>(at + INST_COST_DEV, 50);
    f.put<int32_t>(at + INST_DAYS, 10);
    f.put<int32_t>(at + INST_DAYS_DEV, 5);
    f.put<uint8_t>(at + INST_DEPT, dept);
    f.put<uint8_t>(at + INST_ROW, TEAM_ROW);
    f.put<uint16_t>(at + INST_RES_START, rs);
    f.put<uint16_t>(at + INST_RES_END, re);
    f.put<uint16_t>(at + INST_DEV_START, NO_DAY);
    f.put<uint16_t>(at + INST_DEV_END, NO_DAY);
    uint64_t s = f.alloc(states.size() * STATE_SIZE + 1);
    for (size_t i = 0; i < states.size(); ++i) {
        uint64_t e = s + i * STATE_SIZE;
        f.put<uint32_t>(e + STATE_OWNER, 0x00320000);
        f.put<uint16_t>(e + STATE_DAY, uint16_t(i));
        f.put<uint8_t>(e + STATE_STATE, states[i].state);
        f.put<uint8_t>(e + STATE_ADAPT, states[i].adaptation);
        f.put<uint8_t>(e + STATE_ENABLED, states[i].enabled);
        f.put<uint8_t>(e + STATE_LOCKED, states[i].locked);
    }
    f.span(at + INST_STATES, s, s + states.size() * STATE_SIZE);
}

static void test_walk()
{
    Fake f;
    uint64_t comp = f.alloc(0x2d0), time = f.alloc(0x2c0);
    f.put<uint64_t>(comp + COMP_TIME, time);
    f.put<uint32_t>(time + TIME_MINUTES, 40 * MINUTES_PER_DAY + 30);

    uint64_t mine = f.alloc(UP_SIZE), ai = f.alloc(UP_SIZE), empty = f.alloc(UP_SIZE);
    f.put<uint8_t>(mine + UP_MODE, 1);
    f.put<uint32_t>(mine + UP_KEY, key(7, 1));
    f.put<uint64_t>(mine + UP_TREE_COUNT, 1);
    f.put<uint8_t>(ai + UP_MODE, 1);
    f.put<uint32_t>(ai + UP_KEY, key(3));
    f.put<uint64_t>(ai + UP_TREE_COUNT, 1);
    f.put<uint32_t>(empty + UP_KEY, key(9));
    f.put<uint64_t>(empty + UP_TREE_COUNT, 0);

    uint64_t list = f.alloc(4 * INST_SIZE);
    inst(f, list, 0x1111, 0, "Front Wing", {{Unavailable}, {Available}});
    inst(f, list + INST_SIZE, 0x2222, 3, "Turbo", {{Available}, {InProgress}}, 36, 46);
    inst(f, list + 2 * INST_SIZE, 0x3333, DEPT_TYRES, "Thermal", {{Invalid, 0, false}});
    inst(f, list + 3 * INST_SIZE, 0x4444, 1, "Floor", {{Available}, {PendingDevelopment}, {InDevelopment}, {PendingFitting, 1}});
    f.span(mine + UP_TREES + TREE_INSTANCES, list, list + 4 * INST_SIZE);
    uint64_t ai_list = f.alloc(INST_SIZE);
    inst(f, ai_list, 0x5555, 2, "Gearbox", {{Completed}});
    f.span(ai + UP_TREES + TREE_INSTANCES, ai_list, ai_list + INST_SIZE);

    uint64_t ups = f.alloc(3 * 8);
    f.put<uint64_t>(ups, mine);
    f.put<uint64_t>(ups + 8, ai);
    f.put<uint64_t>(ups + 16, empty);
    f.span(comp + COMP_UPGRADES, ups, ups + 3 * 8);

    std::vector<Entrant> es = {{key(3), 0x00110000, false}, {key(7, 1), 0x00320000, true}, {key(3), 0x00120000, false}};
    Ctx c;
    std::string why;
    CHECK(load(f.mem(), comp, es, c, why), "the upgrade models load");
    CHECK(c.day == 40 && c.teams.size() == 2, "the day is minutes / 1440 and a team with no tree is left out");
    CHECK(c.have_player && c.player_team == key(7, 1) && c.teams[0].player && c.teams[0].owner == 0x00320000,
          "the player's team is owned by the human driver");
    CHECK(!c.teams[1].player && c.teams[1].owner == 0x00110000, "an AI team is owned by its first entrant");
    CHECK(c.humans == 1, "the career has one player");
    Ctx none, two;
    CHECK(load(f.mem(), comp, {es[0], es[2]}, none, why) && none.humans == 0 && !none.have_player && none.teams.size() == 2,
          "a career whose player is not entered yet still reads, with no player");
    CHECK(load(f.mem(), comp, {es[1], {key(3), 0x00110000, true}}, two, why) && two.humans == 2 && !two.have_player,
          "a two-player career has two players and no single one");
    CHECK(find_team(c, -1) == &c.teams[0] && find_team(c, key(3)) == &c.teams[1] && !find_team(c, key(4)),
          "teams are found by -1 (the player's) or their key");

    std::string j = upgrades_json(f.mem(), c, c.teams[0], true);
    CHECK(j.find("\"upgrade\":4369,\"car\":0,\"name\":\"Front Wing\",\"department\":\"aerodynamics\",\"department_id\":0,"
                 "\"state\":\"available\",\"state_id\":1,\"fitted\":false") != std::string::npos,
          "an upgrade lists its department, state and fitted");
    CHECK(j.find("\"car\":0,\"name\":\"Turbo\",\"department\":\"powertrain\",\"department_id\":3,\"state\":\"in_progress\","
                 "\"state_id\":2,"
                 "\"fitted\":false,\"start_day\":36,\"end_day\":46,\"progress\":0.4") != std::string::npos,
          "research in progress shows its days and progress");
    CHECK(j.find("Thermal") == std::string::npos, "a Tyres upgrade the Tyres addon has not enabled is not listed");
    CHECK(j.find("\"state\":\"pending_fitting\",\"state_id\":8") != std::string::npos &&
              j.find("\"adaptation\":1") != std::string::npos && j.find("\"reason\":\"adaptation_pending\"") != std::string::npos,
          "an upgrade waiting on adaptation says so");
    CHECK(j.find("{\"team\":458753,\"team_stat\":7,\"player\":true,\"mode\":1,\"owner\":3276800,\"day\":40,"
                 "\"lifecycle\":\"research_develop_fit\",\"upgrades\":[") == 0,
          "the upgrades JSON leads with the team");
    std::string t = teams_json(f.mem(), c, true);
    CHECK(t.find("{\"team\":196608,\"team_stat\":3,\"player\":false,\"mode\":1,\"owner\":1114112,\"counts\":{\"total\":1,"
                 "\"unavailable\":0,\"available\":0,\"in_progress\":0,\"pending_development\":0,\"in_development\":0,"
                 "\"pending_fitting\":0,\"completed\":1") != std::string::npos,
          "the teams JSON counts each team's states");

    Request r;
    CHECK(parse_request("{\"name\":\"Turbo\"}", r, why), "a request by name");
    auto is = pick(f.mem(), c.teams[0], r);
    CHECK(is.size() == 1 && is[0].hash == 0x2222, "pick by name");
    CHECK(parse_request("{\"all\":true,\"department\":\"chassis\"}", r, why), "a request for a department");
    is = pick(f.mem(), c.teams[0], r);
    CHECK(is.size() == 1 && is[0].hash == 0x4444, "pick a department");
    CHECK(parse_request("{\"team\":196608,\"upgrade\":21845,\"days\":12}", r, why) && r.team == key(3) && r.days == 12,
          "a request for an AI team's upgrade with a length");
    is = pick(f.mem(), c.teams[1], r);
    CHECK(is.size() == 1 && owner_for(c.teams[1], last_of(f.mem(), is[0].at)) == 0x00320000,
          "the owner is the upgrade's last state owner when it has one");
}

static void test_plan()
{
    Last l;
    l.ok = true;
    l.count = 1;
    l.state = Available;
    CHECK(plan(l, Stage::Research, true).act == Act::StartResearch, "available starts research");
    l.state = InProgress;
    CHECK(plan(l, Stage::Research, true).act == Act::RestartResearch, "research in progress restarts");
    l.state = PendingDevelopment;
    CHECK(plan(l, Stage::Research, true).act == Act::Done, "researched is the research stage in the develop lifecycle");
    CHECK(plan(l, Stage::Develop, true).act == Act::StartDevelop, "researched starts development");
    CHECK(plan(l, Stage::Develop, false).act == Act::Stop, "no development without the develop lifecycle");
    l.state = PendingFitting;
    CHECK(plan(l, Stage::Develop, true).act == Act::Done, "developed is the develop stage");
    l.state = Failed;
    CHECK(plan(l, Stage::Research, true).act == Act::StartResearch, "failed research starts again");
    l.dev_history = true;
    CHECK(plan(l, Stage::Develop, true).act == Act::StartDevelop, "failed development develops again");
    l.state = Unavailable;
    l.locked = true;
    CHECK(std::string(plan(l, Stage::Research, true).why) == "facility_locked", "a facility lock stops it");
    l.locked = false;
    CHECK(std::string(plan(l, Stage::Research, true).why) == "prerequisites", "prerequisites stop it");
    l.state = Completed;
    CHECK(plan(l, Stage::Research, false).act == Act::Done, "completed is done in the research-only lifecycle");
    l.count = 0;
    CHECK(std::string(plan(l, Stage::Research, true).why) == "no_state", "an upgrade with no state");
}

static void test_requests()
{
    Request r;
    std::string why;
    CHECK(parse_request("{\"upgrade\":5}", r, why) && r.team == -1 && r.upgrade == 5 && !r.days, "the player's team by default");
    CHECK(parse_request("{\"team\":\"player\",\"all\":true}", r, why) && r.all && r.dept == -1, "all upgrades");
    CHECK(parse_request("{\"all\":true,\"department\":3}", r, why) && r.dept == 3, "a department by number");
    CHECK(!parse_request("{}", r, why), "a request names an upgrade");
    CHECK(!parse_request("{\"upgrade\":5,\"name\":\"x\"}", r, why), "one upgrade, one way");
    CHECK(!parse_request("{\"upgrade\":5,\"days\":400}", r, why), "days is 0..365");
    CHECK(!parse_request("{\"upgrade\":5,\"department\":\"aero\"}", r, why), "an unknown department");
    CHECK(!parse_request("{\"upgrade\":5,\"department\":1}", r, why), "a department goes with all");
    CHECK(!parse_request("{\"team\":-3,\"upgrade\":5}", r, why), "a team key is not negative");
    CHECK(!parse_request("[1]", r, why), "a request is an object");
    CHECK(parse_request("{\"upgrade\":5,\"car\":1}", r, why) && r.car == 1, "one car");
    CHECK(!parse_request("{\"upgrade\":5,\"car\":2}", r, why), "car is 0 or 1");
    CHECK(nothing_moved({"prerequisites", "", "prerequisites", "facility_locked"}) ==
              "prerequisites: 2 upgrades; facility_locked: 1 upgrade",
          "the reasons nothing moved, most common first");
    CHECK(nothing_moved({"", ""}) == "every upgrade is already there", "nothing to move");
}

int main()
{
    test_walk();
    test_plan();
    test_requests();
    printf("%s (%d failure(s))\n", failures ? "FAILED" : "passed", failures);
    return failures ? 1 : 0;
}
