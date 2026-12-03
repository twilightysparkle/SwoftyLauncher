#include "core/career/my_team/economy_logic.hpp"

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

using namespace career::my_team::econ;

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

static void test_bank()
{
    Fake f;
    uint64_t bank = f.alloc(0x2b0);
    uint64_t accts = f.alloc(2 * BANK_ACCOUNT_SIZE);
    f.span(bank + BANK_ACCOUNTS, accts, accts + 2 * BANK_ACCOUNT_SIZE);
    f.put<uint32_t>(accts + ACCOUNT_KEY, key(3));
    uint64_t a = accts + BANK_ACCOUNT_SIZE;
    f.put<uint32_t>(a + ACCOUNT_KEY, key(42, 1) | 0x1000);
    uint64_t subs = f.alloc(2 * SUB_SIZE);
    f.span(a + ACCOUNT_SUBS, subs, subs + 2 * SUB_SIZE);
    f.put<uint8_t>(subs + SUB_CATEGORY, CATEGORY_TEAM_CASH);
    f.put<int32_t>(subs + SUB_BALANCE, 5000000);
    f.put<int32_t>(subs + SUB_MINIMUM, -100);
    f.put<uint8_t>(subs + SUB_SIZE + SUB_CATEGORY, 2);
    f.put<int32_t>(subs + SUB_SIZE + SUB_BALANCE, 250000);
    uint64_t tx = f.alloc(3 * TX_SIZE);
    f.span(subs + SUB_HISTORY, tx, tx + 3 * TX_SIZE);
    for (int i = 0; i < 3; ++i) {
        f.put<uint8_t>(tx + i * TX_SIZE + TX_TYPE, uint8_t(i == 2 ? TX_MY_TEAM_REWARD : 21));
        f.put<int32_t>(tx + i * TX_SIZE + TX_AMOUNT, 1000 * (i + 1));
        f.put<uint32_t>(tx + i * TX_SIZE + TX_TIME, uint32_t(MINUTES_PER_DAY * (10 + i) + 5));
    }
    Account acct;
    CHECK(bank_account(f.mem(), bank, key(42, 1), acct), "the player's account is found by team key, kind and stat id");
    CHECK(acct.balance() == 5250000, "the balance is the sum of the sub-accounts");
    CHECK(acct.cash_subs() == 1 && acct.cash_sub() && acct.cash_sub()->minimum == -100, "one team cash sub-account");
    auto h = history(f.mem(), *acct.cash_sub(), 2);
    CHECK(h.size() == 2 && h[1].type == TX_MY_TEAM_REWARD && h[1].amount == 3000 && h[1].day == 12,
          "history returns the last records with day numbers");
    CHECK(!bank_account(f.mem(), bank, key(42, 0), acct), "another kind is another account");
    f.put<int32_t>(subs + SUB_SIZE + SUB_BALANCE, 2147483647);
    bank_account(f.mem(), bank, key(42, 1), acct);
    CHECK(acct.balance() == int32_t(uint32_t(int64_t(5000000) + 2147483647)), "the sum wraps as the game's i32");
    f.span(bank + BANK_ACCOUNTS, accts, accts + BANK_ACCOUNT_SIZE + 1);
    CHECK(!bank_account(f.mem(), bank, key(3), acct), "a list that is not whole accounts fails");
    CHECK(bank_account_id(key(42, 1)) == ((1u << 14) | 42), "the bank account id packs kind << 14 | stat id");
    CHECK(TX_NAME_COUNT == 31 && std::string(TX_NAMES[27]) == "my_team_reward", "transaction type names");
}

static uint64_t make_node(Fake &f, uint64_t vt, uint32_t stat, uint8_t state, int32_t phase, uint8_t purchased, const char *name)
{
    uint64_t n = f.alloc(NODE_SIZE);
    f.put<uint64_t>(n, vt);
    f.put<uint8_t>(n + NODE_STATE, state);
    f.put<uint32_t>(n + NODE_STAT, stat);
    f.put<int32_t>(n + NODE_PHASE, phase);
    f.put<int32_t>(n + NODE_COST, 1000 * phase);
    f.put<int32_t>(n + NODE_DAYS, 10);
    f.put<int32_t>(n + NODE_WORKFORCE, 10 * phase);
    f.put<int32_t>(n + NODE_DAYS_LEFT, purchased ? 4 : 0);
    f.put<uint8_t>(n + NODE_PURCHASED, purchased);
    f.put<uint64_t>(n + NODE_NAME, f.cstr(name));
    return n;
}

static void pairs(Fake &f, uint64_t field, std::vector<uint64_t> objs, uint64_t ctrl)
{
    uint64_t p = f.alloc(objs.size() * PAIR);
    for (size_t i = 0; i < objs.size(); ++i) {
        f.put<uint64_t>(p + i * PAIR, objs[i]);
        f.put<uint64_t>(p + i * PAIR + 8, ctrl);
    }
    f.span(field, p, p + objs.size() * PAIR);
}

static void test_facilities()
{
    Fake f;
    const uint64_t vt = 0x14aaa0000;
    uint64_t ctrl = f.alloc(16), dead = f.alloc(16);
    f.put<int32_t>(ctrl + CTRL_USES, 1);
    f.put<int32_t>(dead + CTRL_USES, 0);

    uint64_t root = make_node(f, vt, 100, NODE_COMPLETE, 1, 1, "eng_1");
    uint64_t child = make_node(f, vt, 101, NODE_UNLOCKED, 2, 1, "eng_2");
    uint64_t grand = make_node(f, vt, 102, NODE_LOCKED, 3, 0, "eng_3");
    uint64_t other = make_node(f, 0x14bbb0000, 103, NODE_COMPLETE, 4, 1, "not a node");
    uint64_t gone = make_node(f, vt, 104, NODE_COMPLETE, 4, 1, "expired");
    pairs(f, root + NODE_CHILDREN, {child, root}, ctrl);
    pairs(f, child + NODE_CHILDREN, {grand}, ctrl);
    uint64_t tree = f.alloc(0x28);
    pairs(f, tree + TREE_NODES, {root, other}, ctrl);
    uint64_t gone_list = f.alloc(16);
    pairs(f, gone_list, {gone}, dead);

    uint64_t eng = f.alloc(FAC_OBJECT_SIZE), corp = f.alloc(FAC_OBJECT_SIZE);
    f.put<uint8_t>(eng + FAC_TYPE, 0);
    f.put<uint64_t>(eng + FAC_TREE, tree);
    f.put<int32_t>(eng + FAC_WORKFORCE, 12);
    f.put<uint8_t>(eng + FAC_WORKFORCE_SET, 1);
    f.put<int32_t>(eng + FAC_HIGHEST, 2);
    f.put<int32_t>(eng + FAC_BASE_WORKFORCE, 160);
    uint64_t th = f.alloc(4 * 4);
    f.put<uint32_t>(th, 0);
    f.put<uint32_t>(th + 4, 175);
    f.put<uint32_t>(th + 8, 190);
    f.put<uint32_t>(th + 12, 600);
    f.span(eng + FAC_THRESHOLDS, th, th + 16);
    uint64_t career = f.alloc(0x2d8), entries = f.alloc(2 * TEAM_ATTRS_SIZE), attrs = f.alloc(0x40);
    uint64_t def_other = f.alloc(0x18), def_wf = f.alloc(0x18), inst_other = f.alloc(0x80), inst_wf = f.alloc(0x80);
    f.put<uint64_t>(def_other, f.cstr("PersonnelWorkforce"));
    f.put<uint64_t>(def_wf, f.cstr("EngineeringWorkforce"));
    f.put<float>(def_wf + ATTR_DEF_MAX, 150.0f);
    f.put<uint8_t>(def_wf + ATTR_DEF_HAS_MAX, 1);
    f.put<uint64_t>(inst_other, def_other);
    f.put<uint64_t>(inst_wf, def_wf);
    f.put<float>(inst_wf + ATTR_VALUE, 152.6f);
    pairs(f, attrs + ATTRS_LIST, {inst_other, inst_wf}, ctrl);
    f.put<uint8_t>(entries, 1);
    f.put<uint16_t>(entries + 2, 3);
    f.put<uint8_t>(entries + TEAM_ATTRS_SIZE, 1);
    f.put<uint16_t>(entries + TEAM_ATTRS_SIZE + 2, 7);
    f.put<uint64_t>(entries + TEAM_ATTRS_SIZE + TEAM_ATTRS_OBJ, attrs);
    f.put<uint64_t>(entries + TEAM_ATTRS_SIZE + TEAM_ATTRS_CTRL, ctrl);
    f.span(career + CAREER_TEAM_ATTRS, entries, entries + 2 * TEAM_ATTRS_SIZE);
    f.put<uint64_t>(eng + FAC_CAREER, career);
    f.put<uint32_t>(eng + FAC_KEY, key(7, 1));
    f.put<uint64_t>(eng + FAC_ATTRIBUTE, f.cstr("EngineeringWorkforce"));
    uint64_t corp_tree = f.alloc(0x28);
    uint64_t corp_node = make_node(f, vt, 200, NODE_UNLOCKED, 1, 0, "corp_1");
    pairs(f, corp_tree + TREE_NODES, {corp_node}, ctrl);
    f.put<uint8_t>(corp + FAC_TYPE, 2);
    f.put<uint64_t>(corp + FAC_TREE, corp_tree);

    uint64_t data_me = f.alloc(0x80), data_ai = f.alloc(0x80);
    pairs(f, data_me + FAC_DATA_LIST, {eng, corp}, ctrl);
    f.put<uint32_t>(data_me + FAC_DATA_TEAM, key(7, 1));
    pairs(f, data_ai + FAC_DATA_LIST, {corp}, ctrl);
    f.put<uint32_t>(data_ai + FAC_DATA_TEAM, key(3));
    uint64_t e_me = f.alloc(16), e_ai = f.alloc(16);
    f.put<uint64_t>(e_me + FAC_ENTRY_DATA, data_me);
    f.put<uint64_t>(e_ai + FAC_ENTRY_DATA, data_ai);

    uint64_t comp = f.alloc(0x2d0);
    uint64_t slots = f.alloc(4 * 8 + 4);
    uint64_t ctrlb = slots + 4 * 8;
    f.put<uint64_t>(slots + 8, e_ai);
    f.put<uint64_t>(slots + 24, e_me);
    f.put<uint8_t>(ctrlb + 1, 0x11);
    f.put<uint8_t>(ctrlb + 3, 0x22);
    f.put<uint64_t>(comp + FAC_SLOTS, slots);
    f.put<uint64_t>(comp + FAC_CTRL, ctrlb);
    f.put<uint64_t>(comp + FAC_COUNT, 2);

    std::vector<TeamFacilities> teams;
    std::string why;
    CHECK(read_facilities(f.mem(), comp, vt, key(7, 1), true, teams, why), "the facilities map reads");
    CHECK(teams.size() == 2 && teams[1].player && !teams[0].player, "the player's team is the one with its key");
    const Facility *e = teams[1].find(0);
    CHECK(e && e->nodes.size() == 3, "the walk follows children once each and skips other vtables");
    CHECK(e && e->level() == 1 && e->workforce_set && e->workforce_cap == 12 && e->highest_phase == 2,
          "level is the highest completed phase");
    CHECK(e && e->nodes[1].building() && std::string(e->nodes[1].status()) == "building" && e->nodes[1].name == "eng_2",
          "an unlocked purchased node is building");
    CHECK(e && std::string(e->nodes[2].status()) == "locked", "a locked node");
    auto pass = level_pass(*e, 2);
    CHECK(pass.size() == 1 && pass[0] == 1, "a level 2 pass completes the unlocked phase 2 node");
    CHECK(level_pass(*e, 1).empty(), "a level 1 pass has nothing left");
    CHECK(e && e->capacity() == 170 && e->phase() == 1 && e->next_phase_at() == 175,
          "the cap is the base workforce plus completed upgrades and the Phase counts the thresholds it reaches");
    CHECK(e && e->has_used && e->workforce_used == 150.0, "workforce in use is the team attribute, clamped");
    CHECK(phase_pass(*e, 2).empty(), "a Phase 2 pass does not build an upgrade above the current Phase");
    Facility g;
    g.base_workforce = 160;
    g.thresholds = {0, 215, 300, 600};
    auto node = [](uint8_t state, int32_t phase, int32_t wf) {
        Node n;
        n.state = state;
        n.phase = phase;
        n.workforce = wf;
        return n;
    };
    g.nodes = {node(NODE_UNLOCKED, 2, 50), node(NODE_UNLOCKED, 1, 30), node(NODE_UNLOCKED, 1, 30), node(NODE_UNLOCKED, 1, 30),
               node(NODE_LOCKED, 1, 30)};
    auto ph = phase_pass(g, 2);
    CHECK(ph.size() == 2 && ph[0] == 1 && ph[1] == 2, "a Phase 2 pass builds Phase 1 upgrades until the cap reaches 215");
    CHECK(phase_pass(g, 1).empty(), "a facility already at the Phase builds nothing");
    std::string j = facilities_json(teams, false);
    CHECK(j.find("{\"team\":7,\"team_kind\":1,\"facilities\":[{\"facility\":\"engineering\",\"phase\":1,"
                 "\"workforce\":{\"used\":150,\"cap\":170},\"next_phase_at\":175,\"level\":1,") == 0,
          "facilities JSON leads with the player's team and its facilities in Team HQ's terms");
    CHECK(j.find("\"building\":[{\"node\":101,\"name\":\"eng_2\",\"days\":10,\"days_left\":4}]") != std::string::npos,
          "facilities JSON lists the builds in progress");
    CHECK(j.find("{\"team\":3,\"team_kind\":0,\"player\":false,\"phases\":{\"corporate\":0},\"levels\":{\"corporate\":0}}") !=
              std::string::npos,
          "facilities JSON has every team's levels");

    f.put<uint64_t>(comp + FAC_COUNT, 3);
    CHECK(!read_facilities(f.mem(), comp, vt, key(7, 1), true, teams, why) && teams.empty(),
          "a count that does not match the control bytes fails");
    f.put<uint64_t>(comp + FAC_COUNT, 2);
    f.put<uint64_t>(comp + FAC_CTRL, slots);
    CHECK(!read_facilities(f.mem(), comp, vt, key(7, 1), true, teams, why), "an empty slot range fails");
}

static void test_sponsors_renown_costcap()
{
    Fake f;
    uint64_t comp = f.alloc(0x2b0);
    uint64_t recs = f.alloc(2 * SPONSOR_TEAM_SIZE);
    f.span(comp + SPONSOR_TEAMS, recs, recs + 2 * SPONSOR_TEAM_SIZE);
    f.put<uint32_t>(recs + SPONSOR_TEAM_KEY, key(1));
    uint64_t mine = recs + SPONSOR_TEAM_SIZE;
    f.put<uint32_t>(mine + SPONSOR_TEAM_KEY, key(9, 1));
    uint64_t list = f.alloc(2 * SPONSOR_SIZE);
    f.span(mine + SPONSOR_LIST, list, list + 2 * SPONSOR_SIZE);
    f.put<uint16_t>(list + SPONSOR_STAT, 11);
    f.put<uint8_t>(list + SPONSOR_SLOT, 1);
    f.put<uint8_t>(list + SPONSOR_ACTIVE, 1);
    uint64_t p = list + SPONSOR_SIZE;
    f.put<uint16_t>(p + SPONSOR_STAT, 12);
    f.put<uint64_t>(p + SPONSOR_NAME, f.cstr("kompass"));
    f.put<uint8_t>(p + SPONSOR_SLOT, 0);
    f.put<uint8_t>(p + SPONSOR_ACTIVE, 1);
    f.put<int32_t>(p + SPONSOR_XP, 250);
    uint64_t lv = f.alloc(3 * LEVEL_SIZE);
    f.span(p + SPONSOR_LEVELS, lv, lv + 3 * LEVEL_SIZE);
    f.put<int32_t>(lv + LEVEL_THRESHOLD, 100);
    f.put<int32_t>(lv + LEVEL_SIZE + LEVEL_THRESHOLD, 200);
    f.put<int32_t>(lv + 2 * LEVEL_SIZE + LEVEL_THRESHOLD, 400);
    std::vector<Sponsor> s;
    CHECK(read_sponsors(f.mem(), comp, key(9, 1), s) && s.size() == 2, "the player's sponsor record reads");
    const Sponsor *prim = primary_sponsor(s);
    CHECK(prim && prim->id == 12 && prim->name == "kompass" && prim->level == 2 && prim->max_loyalty == 400,
          "the primary sponsor is the active slot 0 entry, with its loyalty level");
    CHECK(!read_sponsors(f.mem(), comp, key(5), s), "a team without a record");

    uint64_t data = f.alloc(0x140), cfg = f.alloc(0x18), tiers = f.alloc(16);
    f.put<float>(data + RENOWN_POINTS, 3500.0f);
    f.put<uint64_t>(data + RENOWN_CONFIG, cfg);
    f.span(cfg + RENOWN_TIERS, tiers, tiers + 16);
    uint32_t t[4] = {0, 1000, 3500, 7500};
    for (int i = 0; i < 4; ++i)
        f.put<uint32_t>(tiers + 4 * i, t[i]);
    Renown r;
    CHECK(read_renown(f.mem(), data, r) && r.points == 3500.0 && r.level == 3 && r.tiers.size() == 4,
          "renown level counts the tiers the points reach");

    uint64_t cc = f.alloc(0x2f0);
    uint64_t slots = f.alloc(2 * 8 + 2);
    uint64_t team = f.alloc(0x40);
    f.put<uint16_t>(team, bank_account_id(key(9, 1)));
    f.put<uint64_t>(slots + 8, team);
    f.put<uint8_t>(slots + 16 + 1, 1);
    f.put<uint64_t>(cc + COSTCAP_SLOTS, slots);
    f.put<uint64_t>(cc + COSTCAP_CTRL, slots + 16);
    uint64_t ss = f.alloc(2 * 8 + 2), s1 = f.alloc(0x18), s0 = f.alloc(0x18);
    f.put<int32_t>(s1, 1);
    f.put<int32_t>(s1 + SEASON_EXPENSES, 900);
    f.put<int32_t>(s1 + SEASON_CAP, 140000000);
    f.put<float>(s1 + SEASON_MODIFIER, 1.0f);
    f.put<int32_t>(s0, 0);
    f.put<float>(s0 + SEASON_MODIFIER, 1.0f);
    f.put<uint64_t>(ss, s1);
    f.put<uint64_t>(ss + 8, s0);
    f.put<uint8_t>(ss + 16, 1);
    f.put<uint8_t>(ss + 17, 1);
    f.put<uint64_t>(team + COSTCAP_TEAM_SEASONS, ss);
    f.put<uint64_t>(team + COSTCAP_TEAM_SEASONS + 8, ss + 16);
    std::vector<Season> seasons;
    bool found = false;
    CHECK(read_cost_cap(f.mem(), cc, key(9, 1), seasons, found) && found && seasons.size() == 2 && seasons[1].id == 1 &&
              seasons[1].expenses == 900 && seasons[1].cap == 140000000,
          "the cost cap seasons of the player's bank account, sorted");
    CHECK(read_cost_cap(f.mem(), cc, key(4), seasons, found) && !found, "another team has no cost cap record");
}

static void test_requests()
{
    FacilityRequest r;
    std::string why;
    CHECK(parse_facility_request("{\"facility\":\"personnel\",\"level\":3}", r, why) && r.type == 1 && r.level == 3,
          "a level request");
    CHECK(parse_facility_request("{\"facility\":2,\"level\":1}", r, why) && r.type == 2, "a facility by number");
    CHECK(parse_facility_request("{\"complete\":true}", r, why) && r.type == -1 && r.complete, "complete everything");
    CHECK(parse_facility_request("{\"facility\":\"engineering\",\"complete\":true,\"node\":101}", r, why) && r.node == 101,
          "complete one node");
    CHECK(!parse_facility_request("{\"level\":2}", r, why), "a level needs a facility");
    CHECK(!parse_facility_request("{\"facility\":\"engineering\",\"level\":5}", r, why), "level is 1..4");
    CHECK(!parse_facility_request("{\"facility\":\"garage\",\"level\":2}", r, why), "an unknown facility");
    CHECK(!parse_facility_request("{\"facility\":\"engineering\"}", r, why), "a request with nothing to do");
    CHECK(!parse_facility_request("{\"facility\":0,\"level\":2,\"complete\":true}", r, why), "level and complete together");
    CHECK(!parse_facility_request("{\"node\":5}", r, why), "node needs complete");
    CHECK(parse_facility_request("{\"facility\":\"engineering\",\"phase\":3}", r, why) && r.type == 0 && r.phase == 3 && !r.level,
          "a phase request");
    CHECK(!parse_facility_request("{\"phase\":3}", r, why), "a phase needs a facility");
    CHECK(!parse_facility_request("{\"facility\":0,\"phase\":0}", r, why), "phase is 1 or more");
    CHECK(!parse_facility_request("{\"facility\":0,\"phase\":2,\"level\":2}", r, why), "phase and level together");
    CHECK(!parse_facility_request("[1]", r, why), "not an object");

    char buf[8];
    size_t len = 0;
    CHECK(!fits("0123456789", buf, sizeof buf, &len) && len == 10, "too small reports the length needed");
    CHECK(fits("0123", buf, sizeof buf, &len) && len == 4 && std::string(buf) == "0123", "fits copies with the terminator");

    json::Value v;
    json::parse("{\"facility\":\"engineering\",\"level\":2,\"x\":[true,null,0.5]}", v);
    CHECK(request_text(v) == "{\"facility\":\"engineering\",\"level\":2,\"x\":[true,null,0.5]}",
          "an object set value goes back to JSON text");
    json::parse("\"{\\\"complete\\\":true}\"", v);
    CHECK(request_text(v) == "{\"complete\":true}", "a string set value is the request as it is");

    Json w;
    w.begin_object();
    w.key("a").num(3500.0).key("b").num(0.125).key("s").str("q\"\\\n").key("n").null();
    w.key("l").begin_array().integer(1).integer(-2).end_array();
    w.end_object();
    CHECK(w.text() == "{\"a\":3500,\"b\":0.125,\"s\":\"q\\\"\\\\\\u000a\",\"n\":null,\"l\":[1,-2]}", "the JSON writer");
}

int main()
{
    test_bank();
    test_facilities();
    test_sponsors_renown_costcap();
    test_requests();
    printf("%s (%d failure(s))\n", failures ? "FAILED" : "passed", failures);
    return failures ? 1 : 0;
}
