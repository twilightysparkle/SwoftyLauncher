#include "core/apply/database.hpp"
#include "core/apply/facts.hpp"
#include "core/apply/ids.hpp"
#include "core/apply/room.hpp"
#include "core/apply/scheduler.hpp"
#include "core/registry/table.hpp"

#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <fstream>
#include <map>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <tuple>
#include <vector>

namespace ap = swofty_core::apply;
namespace reg = swofty_core::registry;
using swofty::json::Value;

namespace {

int failures = 0, checks = 0;

void check(bool ok, const std::string &what)
{
    checks++;
    if (!ok) {
        failures++;
        std::printf("FAIL: %s\n", what.c_str());
    }
}

std::vector<std::string> calls, logs;

struct TestApplier : ap::Applier {
    std::string name;
    reg::Applies kind;
    std::size_t keys;
    std::string seen;

    TestApplier(std::string n, reg::Applies k, std::size_t keys_ = 0) : name(std::move(n)), kind(k), keys(keys_) {}
    const char *registry() const override { return name.c_str(); }
    reg::Applies applies() const override { return kind; }
    void prepare(reg::Store &) override { calls.push_back(name + ".prepare"); }
    std::size_t database_keys(reg::Store &) override
    {
        calls.push_back(name + ".keys");
        return keys;
    }
    void boot(reg::Store &, ap::Report &r) override
    {
        calls.push_back(name + ".boot");
        if (ap::db::staging().set("mod.a", name, "test.row.a", "int", "1"))
            r.applied++;
        else
            r.refused++;
        if (name == "t.boot2")
            r.summary = "1 test row";
    }
    void activate(reg::Store &st, const reg::Context &c, ap::Report &r) override
    {
        calls.push_back(name + ".activate " + (c.content.empty() ? std::string("-") : c.content.front()));
        reg::Record rec = st.get(name, "game/pkg");
        seen = rec.status == reg::Status::ok ? swofty::json::dump(rec.value["n"]) : "none";
        r.applied++;
        r.lines.push_back("pkg n = " + seen);
    }
    void deactivate(reg::Store &, ap::Report &r) override
    {
        calls.push_back(name + ".deactivate");
        r.put_back++;
    }
    void session_load(reg::Store &, const reg::Context &c, ap::Report &r) override
    {
        calls.push_back(name + ".session " + c.session_type);
        r.applied++;
    }
    void session_end(reg::Store &, ap::Report &r) override
    {
        calls.push_back(name + ".session_end");
        r.put_back++;
    }
    void install_read(reg::Store &, ap::Report &) override { calls.push_back(name + ".read"); }
};

std::string joined(const std::vector<std::string> &v)
{
    std::string s;
    for (auto &x : v)
        s += (s.empty() ? "" : " | ") + x;
    return s;
}

bool logged(const std::string &needle)
{
    for (auto &l : logs)
        if (l.find(needle) != std::string::npos)
            return true;
    return false;
}

void declare(reg::Store &st, const std::string &name, reg::Applies a)
{
    reg::Def d;
    d.name = name;
    d.applies = a;
    st.declare_def(d);
}

void test_sizing()
{
    namespace rm = ap::room;
    check(rm::grows_at(rm::STOCK_SLOTS) == 838860, "2^20 slots grow at 838,860");
    check(rm::grows_at(uint64_t(1) << 21) == 1677721, "2^21 slots grow at 1,677,721");
    check(rm::slots_for(742857) == rm::STOCK_SLOTS, "the stock file sizes 2^20");
    check(rm::slots_for(838860) == rm::STOCK_SLOTS, "838,860 records still fit 2^20");
    check(rm::slots_for(838861) == (uint64_t(1) << 21), "838,861 records size 2^21");
    check(rm::slots_for(843179) == (uint64_t(1) << 21), "the 1.5.11 file route's 843,179 records size 2^21");
    check(rm::slots_for(1677722) == (uint64_t(1) << 22), "1,677,722 records size 2^22");
    check(rm::slots_for(0) == 8 && rm::slots_for(6) == 8 && rm::slots_for(7) == 16, "the smallest map is 8 slots");
    auto t = rm::target(742857, 84112, 103984);
    check(t.slack == 9405 && t.want == 742857 + 84112 + 103984 + 32 + 4096 + 9405 && !t.capped,
          "the target adds edits, records, probes, margin and 5% of the addons' records as slack");
    check(t.want == 944486, "W7's example target is 935,081 plus 9,405 slack");
    check(rm::slots_for(t.want) == (uint64_t(1) << 21), "W7's example reserves 2^21");
    auto big = rm::target(742857, 900000, 200000);
    check(big.capped && big.want == rm::CAP && big.capped_from == 742857 + 900000 + 200000 + 32 + 4096 + 55000,
          "the target is capped at 1,677,721");
    check(rm::slots_for(big.want) == (uint64_t(1) << 21), "the cap never asks for 2^22");
    auto small = rm::target(742857, 10, 0);
    check(small.slack == 1 && rm::slots_for(small.want) == rm::STOCK_SLOTS, "a small profile keeps the stock 2^20 map");
    auto none = rm::target(742857, 0, 0);
    check(none.slack == 0 && none.want == 742857 + 32 + 4096, "nothing planned adds no slack");

    auto near = rm::target(773261, 0, 61213);
    check(773261 + 61213 + 32 + 4096 == 838602 && rm::slots_for(838602) == rm::STOCK_SLOTS,
          "1121flatpunto45l's plan without slack reserved for 838,602, 258 short of the growth point, and kept 2^20");
    check(near.slack == 3061 && near.want == 841663 && rm::slots_for(near.want) == (uint64_t(1) << 21),
          "with slack the same plan sizes up to 2^21");
    check(rm::left(uint64_t(1) << 21, 773261) - rm::PROBE_RECORDS >= 61528,
          "the sized map holds the 61,528 keys the boot asked for, 315 past the plan");
    check(rm::left(rm::STOCK_SLOTS, 773261) - rm::PROBE_RECORDS == 61471 && 61471 < 61528,
          "the unsized map left 61,471, short of the 61,528 asked");
    auto frog = rm::target(838858 - 32 - 4096 - 60000, 0, 60000);
    check(rm::slots_for(frog.want) == (uint64_t(1) << 21), "frogofbread's 838,858 reservation sizes up with slack");
    for (uint64_t keys : {uint64_t(20000), uint64_t(61213), uint64_t(90000)}) {
        uint64_t file = rm::grows_at(rm::STOCK_SLOTS) - 32 - 4096 - keys;
        for (uint64_t under : {uint64_t(0), uint64_t(1), uint64_t(258), keys / 50}) {
            auto at = rm::target(file - under, 0, keys);
            uint64_t slots = rm::slots_for(at.want);
            check(slots == (uint64_t(1) << 21) && rm::left(slots, file - under) - rm::PROBE_RECORDS >= keys + keys / 50,
                  "a plan of " + std::to_string(keys) + " keys " + std::to_string(under) +
                      " under the growth point sizes up and leaves room for a 2% undercount");
        }
        auto below = rm::target(file - keys / 10, 0, keys);
        check(rm::slots_for(below.want) == rm::STOCK_SLOTS &&
                  rm::left(rm::STOCK_SLOTS, file - keys / 10) - rm::PROBE_RECORDS >= keys + below.slack,
              "a plan of " + std::to_string(keys) + " keys that keeps 2^20 still leaves room for its slack");
    }
    check(rm::left(rm::STOCK_SLOTS, 742857) == 838860 - 742857 - 4096, "the unsized room is about 92,000 records");
    check(rm::left(8, 100) == 0, "a full map has no room");
}

void test_budget()
{
    namespace rm = ap::room;
    auto b = rm::admit(100, {{"a", 40, 50}, {"b", 70, 70}, {"c", 60, 61}, {"d", 0, 5}});
    check(b.addons.size() == 4, "every addon gets a verdict");
    check(b.addons[0].admitted && !b.addons[1].admitted && b.addons[2].admitted && b.addons[3].admitted,
          "whole addons are admitted in load order while each fits what is left: " + std::to_string(b.addons[0].admitted) +
              std::to_string(b.addons[1].admitted) + std::to_string(b.addons[2].admitted) + std::to_string(b.addons[3].admitted));
    check(b.admitted_keys == 100 && b.refused_keys == 70 && b.asked_keys == 170, "the budget counts asked, admitted, refused");
    auto none = rm::admit(0, {{"a", 1, 1}, {"b", 0, 3}});
    check(!none.addons[0].admitted && none.addons[1].admitted, "an addon that only overwrites always fits");

    auto fits = rm::admit_whole(200, {{"a", 40, 50}, {"b", 70, 70}, {"c", 0, 5}});
    check(fits.admitted_keys == 110 && fits.refused_keys == 0 && fits.addons[0].admitted && fits.addons[1].admitted &&
              fits.addons[2].admitted,
          "a boot whose rows fit is admitted whole");
    std::vector<rm::AddonAsk> asks = {{"swofty.swofty-seasons-2015", 6783, 6800},
                                      {"swofty.swofty-seasons-2023", 5263, 5300},
                                      {"swofty.swofty-seasons-2024", 5036, 5062},
                                      {"swofty.core", 0, 12}};
    auto old_way = rm::admit(12000, asks);
    check(old_way.addons[0].admitted && !old_way.addons[1].admitted && old_way.addons[2].admitted && old_way.addons[3].admitted,
          "per addon, the room refuses one addon of a laid-out boot and applies the others around its rows");
    auto whole = rm::admit_whole(12000, asks);
    bool any = false;
    for (auto &v : whole.addons)
        any = any || v.admitted;
    check(!any && whole.admitted_keys == 0 && whole.refused_keys == 6783 + 5263 + 5036,
          "past the room, no addon of a laid-out boot is applied, not even one that only overwrites a count");
}

void test_room_json()
{
    namespace rm = ap::room;
    rm::Report r;
    r.pe_timestamp = 1789118616;
    r.presize = "applied";
    r.profile = "Classic";
    r.loaded = true;
    r.slots = uint64_t(1) << 21;
    r.file_records = 742857;
    r.reserved_for = 935081;
    r.older_asked = 84112;
    r.older_new = 80120;
    r.registry_asked = 103984;
    r.registry_new = 103984;
    r.addons["swofty.f1-1990"] = {15020, 15020};
    r.probes = 7;
    r.count = 926968;
    r.info_inc = 32;
    Value v = rm::to_json(r);
    check(v["version"].as_int() == 1 && v["presize"].as_string() == "applied", "room.json carries version and presize");
    check(v["profile"].as_string() == "Classic", "room.json carries the profile");
    check(v["slots"].as_int() == 2097152 && v["grows_at"].as_int() == 1677721, "room.json carries slots and grows_at");
    check(v["room"].as_int() == 1677721 - 926968 - 4096, "room = grows_at - count - margin");
    check(v["registry"]["addons"]["swofty.f1-1990"]["applied"].as_int() == 15020, "room.json lists each addon");
    check(v["older_edits"]["new_keys"].as_int() == 80120, "room.json counts older edits' new keys");
    check(rm::line(r).find("value map sized for 1,677,721 records before load (older addons' edits 84,112; 1.6 "
                           "records 103,984)") != std::string::npos,
          "the room line says what it sized for: " + rm::line(r));
    r.slack = 9405;
    r.reserved_for = 944486;
    r.registry_planned = 103669;
    r.registry_counted = 103984;
    Value sized = rm::to_json(r);
    check(sized["slack"].as_int() == 9405 && sized["registry"]["planned_keys"].as_int() == 103669 &&
              sized["registry"]["counted_keys"].as_int() == 103984,
          "room.json carries the slack and the planned and counted keys");
    check(rm::line(r).find("; sizing: planned 103,669 1.6 key(s), boot asked 103,984 (+315); reserved for 944,486 "
                           "(9,405 slack) past the game's own growth point 838,860: sized up") != std::string::npos,
          "the room line gives planned vs asked and the sizing decision: " + rm::line(r));
    rm::Report kept = r;
    kept.presize = "not_needed";
    kept.slots = rm::STOCK_SLOTS;
    kept.reserved_for = 838602;
    kept.slack = 0;
    kept.registry_planned = 61213;
    kept.registry_counted = 61528;
    check(rm::line(kept).find("planned 61,213 1.6 key(s), boot asked 61,528 (+315); reserved for 838,602 (0 slack) "
                              "within the game's own growth point 838,860: not sized up") != std::string::npos,
          "and says when it kept the game's size: " + rm::line(kept));
    rm::Report empty;
    Value e = rm::to_json(empty);
    check(e["presize"].as_string() == "not_needed" && e["profile"].as_string() == "default" && !e.contains("slots"),
          "a boot with nothing to size reports not_needed and no map numbers");
    check(rm::line(empty).find("nothing to size") != std::string::npos, "the empty room line");
    rm::Report un;
    un.presize = "unavailable";
    un.reason = "signature";
    un.loaded = true;
    un.slots = rm::STOCK_SLOTS;
    un.count = 81240;
    check(rm::line(un).find("pre-size unavailable (signature); 81,240 of 838,860 records used") != std::string::npos,
          "the unavailable room line: " + rm::line(un));
}

void test_ids_reserved()
{
    ap::ids::Store s;
    s.define_pool("team.identity", {{{502, 506}}});
    std::string rows = R"({"rows":{"a.f1-1990/entrants.teams.team/mclaren":{"id":502,"from":"seeded"},)"
                       R"("a.f1-1990/entrants.vehicles.vehicle/car":{"id":503,"from":"seeded"}},)"
                       R"("profiles":{"p":{"rows":{"b.x/entrants.teams.team/t":{"id":503,"from":"moved"}}}}})";
    check(s.reserve_json(rows), "row-ids.json parses");
    check(s.reserved("team.identity", 502) && s.reserved("team.identity", 503), "team ids kept as rows are reserved");
    check(!s.reserved("team.identity", 504) && !s.reserved("vehicle", 502), "other ids and tables are not");
    auto a = s.allocate("team.identity", "x/a", "d");
    check(a.id == 504, "the pool skips ids row-ids.json keeps");
    check(!s.reserve_json("[1]"), "a file that is not an object is refused");
}

void test_ids()
{
    test_ids_reserved();
    ap::ids::Store s;
    s.define_pool("vehicle", {{{515, 517}}});
    auto a = s.allocate("vehicle", "x/a", "2026-10-28");
    auto b = s.allocate("vehicle", "x/b", "2026-10-28");
    check(a.id == 515 && b.id == 516, "ids come from the pool in order");
    check(a.line.find("pool 515-517, 2 free after this") != std::string::npos, "the allocation line: " + a.line);
    check(s.allocate("vehicle", "x/a", "2026-10-29").id == 515, "a record keeps its id");
    ap::ids::Store t;
    check(t.load(s.dump()), "ids.json round-trips");
    check(t.get("vehicle", "x/b").id == 516 && t.get("vehicle", "x/b").how == "kept", "ids.json keeps ids across boots");
    t.define_pool("vehicle", {{{515, 517}}});
    auto map = t.map_for_career("career1");
    check(map["vehicle"]["x/a"] == 515 && map["vehicle"]["x/b"] == 516, "a career's map lists the live ids");
    t.set_live("vehicle", {"x/c"});
    check(t.allocate("vehicle", "x/c", "d").id == 517, "a new record takes a never-used id first");
    check(t.allocate("vehicle", "x/d", "d").id == -1, "ids a career uses are never reused, even for removed records");
    t.forget_career("career1");
    auto d = t.allocate("vehicle", "x/d", "d");
    check(d.id == 515 && d.how == "reclaimed", "an id is reused once no record and no career uses it");
    check(t.get("vehicle", "x/a").id == -1, "the reclaimed record loses its entry");
    ap::ids::Store u;
    u.define_pool("vehicle", {{{515, 520}}});
    u.allocate("vehicle", "x/a", "d");
    ap::ids::CareerMap synced{{"vehicle", {{"x/a", 515}, {"x/z", 518}, {"x/y", 515}}}};
    auto clashes = u.adopt("career2", synced, "d");
    check(clashes.size() == 1 && clashes[0].record == "x/y" && clashes[0].holder == "x/a",
          "a saved id another record holds stops the adopt and names both records");
    check(u.get("vehicle", "x/z").id == 518, "a free saved id is taken");
    check(u.allocate("vehicle", "x/new", "d").id == 516, "a taken saved id is not handed out again");
    auto pin = u.pin("vehicle", "x/explicit", 519, "d");
    check(pin.id == 519 && pin.how == "explicit", "an explicit stat_id is kept");
    check(u.allocate("vehicle", "x/next", "d").id == 517, "an explicit id is not allocated to others");
    ap::ids::Store none;
    check(none.allocate("vehicle", "x/a", "d").id == -1, "no pool, no id");
}

void test_ids_ahead()
{
    ap::ids::Store live;
    live.define_pool("vehicle", {{{515, 520}}});
    live.allocate("vehicle", "x/a", "d");
    uint64_t g = live.generation();
    live.get("vehicle", "x/a");
    live.dump();
    live.dirty();
    live.size();
    check(live.generation() == g, "reading the stat-id store leaves its generation where it was");
    live.allocate("vehicle", "x/a", "d");
    check(live.generation() == g, "an allocation that keeps an id is a read too");
    live.map_for_career("a career");
    g = live.generation();
    ap::ids::Store ahead(live);
    check(ahead.generation() == g && ahead.dump() == live.dump() && ahead.dump().find("a career") != std::string::npos,
          "a copy carries the contents, careers included, and the generation");
    ahead.allocate("vehicle", "x/b", "d");
    ahead.set_live("vehicle", {"x/a", "x/b"});
    check(ahead.generation() != g && live.generation() == g && live.get("vehicle", "x/b").id == -1,
          "work on the copy moves the copy's generation and leaves the store alone");
    std::string made = ahead.dump();
    check(live.commit(std::move(ahead), g) && live.dump() == made && live.get("vehicle", "x/b").id == 516,
          "the copy is committed while the store has not moved since it was taken");
    check(live.generation() != g, "and the commit moves the store's generation");
    ap::ids::Store late(live);
    uint64_t at = live.generation();
    late.allocate("vehicle", "x/c", "d");
    for (int change = 0; change < 4; change++) {
        ap::ids::Store other(live);
        uint64_t since = other.generation();
        other.allocate("vehicle", "x/d", "d");
        if (change == 0)
            live.saved();
        else if (change == 1)
            live.allocate("vehicle", "x/e", "d");
        else if (change == 2)
            live.define_pool("track", {{{1, 2}}});
        else
            live.forget_career("none");
        std::string kept = live.dump();
        check(!live.commit(std::move(other), since) && live.dump() == kept && live.get("vehicle", "x/d").id == -1,
              "a copy is not committed once the store moved after it was taken, and the store stays whole (change " +
                  std::to_string(change) + ")");
    }
    check(!live.commit(std::move(late), at) && live.get("vehicle", "x/c").id == -1 && live.get("vehicle", "x/e").id >= 0,
          "nor is an older copy, and the store keeps its own changes");
}

void test_database_ids()
{
    const std::map<int64_t, std::string> db15{{508, "mercedes_2025"}, {509, "bdx_s5_car_mclaren_3"}, {510, "bdx_s5_car_ferrari"}};
    ap::ids::Store s;
    s.define_pool("vehicle", {{{509, 1023}}});
    auto none = s.pin("vehicle", "cs/ferrari", 509, "d", "cs17_ferrari");
    check(none.id == 509 && none.how == "explicit" && none.line.find("[registry] ids:") == std::string::npos,
          "no database rows held: the pin is the id, as before");
    std::string before = s.dump();
    check(before.find("\"pin\"") == std::string::npos, "ids.json gains no field when nothing moves");
    s.map_for_career("c509");

    s.define_pool("vehicle", {{{511, 1023}}});
    s.hold("vehicle", db15);
    s.pin("vehicle", "cs/mclaren", 511, "d", "cs17_mclaren");
    auto moved = s.pin("vehicle", "cs/ferrari", 509, "d", "cs17_ferrari");
    check(moved.id == 512 && moved.how == "moved",
          "a pin on an id a database row holds takes the next free id, past another record's pin: " + std::to_string(moved.id));
    check(moved.line == "[registry] ids: cs/ferrari pinned vehicle stat id 509 is held by bdx_s5_car_mclaren_3 from the "
                        "database; uses 512",
          "the move line: " + moved.line);
    check(s.pin("vehicle", "cs/ferrari", 509, "d").id == 512, "a later lookup without the label gets the moved id");
    check(s.pin("vehicle", "cs/ferrari", 509, "d", "cs17_ferrari").id == 512, "the moved id is stable");
    ap::ids::Store own;
    own.define_pool("vehicle", {{{511, 1023}}});
    own.hold("vehicle", db15);
    check(own.pin("vehicle", "bdx/mclaren", 509, "d", "bdx_s5_car_mclaren_3").id == 509,
          "a pin on the row with its own label keeps the id");
    check(s.allocate("vehicle", "cs/auto", "d").id == 513, "an automatic id skips the moved one");

    ap::ids::Store t;
    check(t.load(s.dump()) && t.pin("vehicle", "cs/ferrari", 509, "d").id == 512,
          "ids.json keeps a moved id, so a lookup before the boot's database scan gets it");
    t.define_pool("vehicle", {{{511, 1023}}});
    t.hold("vehicle", db15);
    check(t.pin("vehicle", "cs/ferrari", 509, "d", "cs17_ferrari").id == 512, "and the next boot keeps it");

    auto c = t.adopt("c509", {{"vehicle", {{"cs/ferrari", 509}}}}, "d");
    check(c.size() == 1 && c[0].holder == "bdx_s5_car_mclaren_3" &&
              c[0].line.find("this install gives it 512 and bdx_s5_car_mclaren_3 from the database holds 509") !=
                  std::string::npos,
          "a career saved with the pinned id names the database row that holds it");
    t.map_for_career("c512");
    t.hold("vehicle", {{508, "mercedes_2025"}});
    t.define_pool("vehicle", {{{509, 1023}}});
    auto back = t.pin("vehicle", "cs/ferrari", 509, "d", "cs17_ferrari");
    check(back.id == 509 && back.how == "explicit", "with the older addon gone the record gets its pin back");
    check(t.adopt("c509", {{"vehicle", {{"cs/ferrari", 509}}}}, "d").empty(),
          "and the career that saved 509 resolves through its map again");
    check(t.allocate("vehicle", "cs/other", "d").id == 510 && t.allocate("vehicle", "cs/more", "d").id == 514,
          "the moved id stays reserved for the career that saved it");

    ap::ids::Store pk;
    pk.define_pool("vehicle.package", {{{1, 254}}});
    for (int i = 0; i < 3; i++)
        pk.allocate("vehicle.package", "cs/pkg_" + std::to_string(i), "d");
    check(pk.map_for_career("c1").count("vehicle.package") == 0, "a career's map leaves out vehicle packages");
    ap::ids::Store pl;
    pl.define_pool("vehicle.package", {{{1, 254}}});
    check(pl.load("{\"version\":1,\"ids\":{},\"careers\":{\"c1\":{\"vehicle.package\":{\"cs/gone\":1}}}}") &&
              pl.allocate("vehicle.package", "cs/new", "d").id == 1,
          "a package id only a career lists is free");
    check(pl.adopt("c2", {{"vehicle.package", {{"cs/old", 2}}}}, "d").empty() && pl.dump().find("cs/old") == std::string::npos,
          "adopting a career keeps none of its package ids");

    ap::ids::Store k;
    k.define_pool("vehicle", {{{509, 1023}}});
    k.allocate("vehicle", "cs/auto", "d");
    k.define_pool("vehicle", {{{511, 1023}}});
    k.hold("vehicle", db15);
    auto re = k.recheck("vehicle", "cs/auto", "cs17_auto", "d");
    check(re.id == 511 && re.how == "moved" &&
              re.line == "[registry] ids: cs/auto kept vehicle stat id 509 is held by bdx_s5_car_mclaren_3 from the "
                         "database; uses 511",
          "an automatic id kept on a database row's id moves too: " + re.line);
    check(k.recheck("vehicle", "cs/auto", "cs17_auto", "d").how == "kept", "once");
    ap::ids::Store full;
    full.define_pool("vehicle", {{{511, 511}}});
    full.hold("vehicle", db15);
    full.pin("vehicle", "x/a", 511, "d", "a");
    auto stuck = full.pin("vehicle", "x/b", 509, "d", "b");
    check(stuck.id == 509 && stuck.line.find("has no free id, so it keeps 509") != std::string::npos,
          "a full pool keeps the pin and says so: " + stuck.line);
}

void test_scheduler()
{
    reg::Store &st = reg::store();
    st.set_order({"mod.a", "mod.b"});
    declare(st, "t.boot1", reg::Applies::boot);
    declare(st, "t.boot2", reg::Applies::boot);
    declare(st, "t.content", reg::Applies::content);
    declare(st, "t.session", reg::Applies::session);
    declare(st, "t.read", reg::Applies::read);
    declare(st, "content.package", reg::Applies::content);
    declare(st, "t.stored", reg::Applies::boot);
    declare(st, "t.empty", reg::Applies::boot);
    declare(st, "career.season", reg::Applies::read);
    st.add_base("t.stored", "one", Value::object({{"n", Value(1)}}));
    st.add_base("t.stored", "two", Value::object({{"n", Value(2)}}));
    st.add_base("career.season", "y2017", Value::object({{"year", Value(2017)}}));
    st.add_base("t.content", "pkg", Value::object({{"n", Value(0)}}));
    std::string id;
    st.add("mod.a", "content.package", "f1_2017", Value::object({{"entrant_list", Value("cs_f1_2017")}, {"season", Value(2017)}}),
           &id);
    check(id == "mod.a/f1_2017", "the test package is added: " + id);
    reg::Change ch;
    ch.patch = Value::object({{"entrant_list", Value("cs_f1_2017_v10")}});
    st.variant("mod.b", "content.package", "f1_2017_v10", "mod.a/f1_2017", ch, &id);
    reg::LayerSpec L;
    L.addon = "mod.b";
    L.registry = "t.content";
    L.id = "game/pkg";
    L.in = Value::array({Value::object({{"content", Value("mod.a/f1_2017")}})});
    L.change.patch = Value::object({{"n", Value(7)}});
    uint32_t handle = 0;
    check(st.layer(L, &handle) == SWOFTY_ASSET_OK, "an .in layer is registered");
    st.add_base("t.session", "tt", Value::object({{"on", Value(false)}}));
    reg::LayerSpec T;
    T.addon = "mod.a";
    T.registry = "t.session";
    T.id = "game/tt";
    T.in = Value::array({Value::object({{"mode", Value("time_trial")}})});
    T.change.patch = Value::object({{"on", Value(true)}});
    check(st.layer(T, &handle) == SWOFTY_ASSET_OK, "an .in(mode(time_trial)) layer is registered");
    st.end_register();

    ap::clear_appliers();
    auto &b1 = ap::make<TestApplier>("t.boot1", reg::Applies::boot, 3);
    ap::make<TestApplier>("t.content", reg::Applies::content);
    ap::make<TestApplier>("t.boot2", reg::Applies::boot, 4);
    ap::make<TestApplier>("t.session", reg::Applies::session);
    ap::make<TestApplier>("t.read", reg::Applies::read);
    check(ap::appliers().size() == 5, "add() keeps every applier");

    ap::Scheduler s(st);
    s.set_log([](const std::string &l) { logs.push_back(l); });
    std::vector<reg::Context> facts;
    int season_index = -1, year_index = -1;
    s.set_facts([&](const reg::Context &c, const std::string &, int index, int dated) {
        facts.push_back(c);
        season_index = index;
        year_index = dated;
    });
    calls.clear();
    check(s.plan_boot() == 7, "the plan sums database_keys of the boot appliers");
    check(s.plan_boot() == 7 && joined(calls) == "t.boot1.prepare | t.boot2.prepare | t.boot1.keys | t.boot2.keys",
          "every boot applier prepares before any database_keys, then database_keys runs once per boot applier, in order: " +
              joined(calls));
    check(s.boot_work(), "keys make boot work");
    calls.clear();
    ap::db::staging().open([](const std::string &p) { return p == "stock.row"; });
    check(ap::db::staging().exists("stock.row") && !ap::db::staging().exists("x"), "the staging answers exists");
    s.run_boot();
    auto rows = ap::db::staging().close();
    check(joined(calls) == "t.boot1.boot | t.boot2.boot", "boot runs every boot applier once, in order: " + joined(calls));
    check(rows.size() == 2 && rows[0].registry == "t.boot1", "boot appliers stage database rows");
    s.run_boot();
    check(calls.size() == 2, "boot runs once");
    calls.clear();
    s.run_boot();
    ap::Scheduler late(st);
    late.run_boot();
    check(b1.name == "t.boot1", "the applier stays alive");
    check(logged("[apply] t.boot1 boot: 1 applied, 0 put back, 0 refused"), "each applier logs its moment");
    check(logged("[apply] boot: 2 applier(s); 2 applied"), "the boot moment logs a summary");
    check(logged("[registry] applied at boot: t.boot1 1, t.boot2 1 (1 test row)"),
          "the boot moment logs one [registry] line with each registry's count and summary");

    check(logged("[registry] t.stored: 2 record(s); this core applies nothing from it"),
          "a registry with records and no applier is logged once at boot");
    int stored_lines = 0;
    for (auto &l : logs)
        stored_lines += l.find("[registry] t.stored:") != std::string::npos;
    check(stored_lines == 1, "the line is logged once however often boot runs: " + std::to_string(stored_lines));
    check(!logged("[registry] t.empty:") && !logged("[registry] career.season:") && !logged("[registry] t.boot1:"),
          "no line for a registry without records, one the core reads, or one with an applier");

    calls.clear();
    logs.clear();
    s.content_picked("cs_f1_2017");
    check(joined(calls) == "t.content.activate mod.a/f1_2017", "a box press activates its package: " + joined(calls));
    check(logged("pkg n = 7"), "an .in(content) layer applies while its content is active");
    check(st.context().content.size() == 1 && st.context().has_year && st.context().year == 2017,
          "the store's context carries the content and its year");
    check(!facts.empty() && facts.back().content.front() == "mod.a/f1_2017", "the event facts follow the moment");
    calls.clear();
    s.content_picked("cs_f1_2017_v10");
    check(joined(calls) == "t.content.deactivate | t.content.activate mod.b/f1_2017_v10",
          "another box puts the first back before it applies: " + joined(calls));
    check(st.context().content.size() == 2 && st.context().content[1] == "mod.a/f1_2017",
          "the content chain includes the variant's base");
    check(logged("pkg n = 7"), "content() matches the variant chain");
    calls.clear();
    s.content_picked("f1_2025");
    check(joined(calls) == "t.content.deactivate | t.content.activate -", "a stock box ends the addon content");
    check(logged("pkg n = 0"), "the .in layer is off once its content ends");
    check(st.context().content.empty(), "a stock box has no 1.6 content");

    auto tt_on = [&] { return st.get("t.session", "game/tt").value["on"].as_bool(); };
    check(!tt_on(), "the time trial layer is off before any mode is known");
    logs.clear();
    s.content_picked("f1_2025", "time_trial");
    check(st.context().mode == "time_trial" && tt_on(), "a Time Trial box press applies the .in(mode(time_trial)) layer");
    check(logged("[apply] facts: mode time_trial, session none, track none"), "the box press logs its facts");
    check(!facts.empty() && facts.back().mode == "time_trial", "the event facts carry the mode");
    s.session_load(ap::SessionFacts{"time_trial", "time_trial", "time_trial", "game/monza"});
    check(logged("[apply] facts: mode time_trial, session time_trial, track game/monza"),
          "a Time Trial session load logs mode, session and track");
    check(st.context().session_type == "time_trial" && st.context().track == "game/monza" && s.session_name() == "time_trial",
          "the session facts reach the store's context");
    s.session_end("the session ended");
    check(st.context().session_type.empty() && st.context().track.empty() && s.session_name().empty(),
          "a session end clears the session facts");
    s.content_picked("f1_2025", "grand_prix");
    check(st.context().mode == "grand_prix" && !tt_on(), "a Grand Prix box press leaves the time trial layer off");
    s.session_load(ap::SessionFacts{"grand_prix", "qualifying", "qualifying_2", "game/monza"});
    check(logged("[apply] facts: mode grand_prix, session qualifying (qualifying_2), track game/monza"),
          "a Grand Prix qualifying load logs the session's own name");
    s.session_end("the session ended");
    s.content_picked("f1_2025", "");
    check(st.context().mode == "unknown" && !tt_on(), "an unread mode is unknown, never grand_prix");
    s.content_picked("f1_2025", "time_trial");
    s.content_picked("f1_2025");
    check(st.context().mode == "time_trial", "a box press without a mode source keeps the mode");

    calls.clear();
    s.career_loaded("f1_career_progressive/6f3e9a", "driver_career", "f1_career_progressive");
    check(joined(calls) == "t.content.deactivate | t.content.activate -", "a career load puts back and activates");
    check(st.context().career == "f1_career_progressive/6f3e9a" && st.context().data_group == "f1_career_progressive" &&
              st.context().mode == "driver_career",
          "the career's context reaches the store");
    calls.clear();
    check(!st.context().has_year && s.career_dated(2016, 0) && st.context().has_year && st.context().year == 2016 &&
              year_index == 0 && calls.empty(),
          "a career loaded in a season that already started takes its year without running an applier");
    check(!s.career_dated(2016, 0) && !s.career_dated(0, 0), "a repeated date or no year changes nothing");
    calls.clear();
    s.career_season(2017, 1);
    check(st.context().has_year && st.context().year == 2017 && year_index == 1, "a season start sets the year and its index");
    check(joined(calls) == "t.content.deactivate | t.content.activate -", "a season start re-applies content");
    calls.clear();
    s.session_load("race", "game/monza");
    check(joined(calls) == "t.session.session race", "a session load runs the session appliers");
    check(st.context().session_type == "race" && st.context().track == "game/monza", "the session's context");
    calls.clear();
    s.session_load("qualifying", "");
    check(joined(calls) == "t.session.session_end | t.session.session qualifying",
          "a second session load ends the first: " + joined(calls));
    calls.clear();
    s.content_picked("f1_2025", "time_trial");
    check(st.context().mode == "driver_career" && !tt_on(), "a box press never overrides a loaded career's mode");
    s.session_load(ap::SessionFacts{"grand_prix", "practice", "practice_1", "game/imola"});
    check(st.context().mode == "driver_career" &&
              logged("[apply] facts: mode driver_career, session practice (practice_1), track game/imola"),
          "a career practice keeps the career's mode");
    s.session_end("StateUnloadSession");

    // A Progressive career weekend played through the in-session menu (a launcher 1.10.24 report): StateLoadSession
    // loads practice 1 and the game then starts practice 3, qualifying and the race on the loaded track without another
    // StateLoadSession. Each start reads the weekend again and names its own session.
    calls.clear();
    logs.clear();
    std::size_t published = facts.size();
    check(s.session_enter(ap::SessionFacts{"driver_career", "practice", "practice_1", "game/texas"}, true) &&
              joined(calls) == "t.session.session practice" && s.session_name() == "practice_1",
          "StateLoadSession loads the weekend's first session and runs the session appliers: " + joined(calls));
    calls.clear();
    check(!s.session_enter(ap::SessionFacts{"driver_career", "practice", "practice_1", "game/texas"}, false) && calls.empty() &&
              s.session_name() == "practice_1",
          "the game's session enter of the session StateLoadSession loaded runs no applier again: " + joined(calls));
    published = facts.size();
    check(!s.session_enter(ap::SessionFacts{"driver_career", "practice", "practice_3", "game/texas"}, false) && calls.empty() &&
              s.session_name() == "practice_3" && st.context().session_type == "practice" &&
              logged("[apply] facts: mode driver_career, session practice (practice_3), track game/texas"),
          "the weekend's next session takes its own name, not practice_1, and runs no applier: " + s.session_name());
    check(facts.size() == published + 1 && facts.back().session_type == "practice", "the session start publishes the facts once");
    check(!s.session_started(ap::SessionFacts{"driver_career", "practice", "practice_3", "game/texas"}) &&
              facts.size() == published + 1,
          "the same session read again changes nothing");
    s.session_enter(ap::SessionFacts{"driver_career", "qualifying", "qualifying_one_shot", ""}, false);
    check(st.context().session_type == "qualifying" && s.session_name() == "qualifying_one_shot" &&
              st.context().track == "game/texas",
          "qualifying takes its name; a read without a track keeps the loaded track");
    s.session_enter(ap::SessionFacts{"driver_career", "race", "race", "game/texas"}, false);
    check(st.context().session_type == "race" && s.session_name() == "race" && facts.back().session_type == "race" &&
              logged("[apply] facts: mode driver_career, session race, track game/texas"),
          "the race of the loaded weekend is a race");
    check(calls.empty(), "no later start of the loaded weekend runs an applier: " + joined(calls));
    s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/texas"});
    check(s.session_name() == "race", "StateSession updating with the same read keeps the race");
    check(s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/texas", 1}) && season_index == 1,
          "a late championship season read republishes the same race for title lookups");
    check(!s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/texas", 1}),
          "the same season and race keep the current lookup cache");
    check(s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/texas", 2}) && season_index == 2,
          "a changed season invalidates the previous race title even at the same track");
    s.session_enter(ap::SessionFacts{"driver_career", "", "", "game/texas"}, false);
    check(st.context().session_type.empty() && s.session_name().empty() && st.context().track == "game/texas" &&
              facts.back().session_type.empty(),
          "a read that names no session leaves it unknown, never the last session's name");
    s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/brazil"});
    check(st.context().session_type.empty() && s.session_name().empty() && st.context().track == "game/texas" &&
              logged("[apply] session start: the weekend names track game/brazil, not the loaded game/texas; the "
                     "session is left unknown"),
          "a read that names another track is not the loaded session's: the session stays unknown on the loaded track");
    calls.clear();
    s.session_end("StateUnloadSession");
    check(joined(calls) == "t.session.session_end" && s.session_name().empty() && st.context().track.empty(),
          "the track unload ends the weekend's session: " + joined(calls));
    check(!s.session_started(ap::SessionFacts{"driver_career", "race", "race", "game/texas"}) &&
              st.context().session_type.empty() && s.session_name().empty(),
          "no session loaded: a session start read changes nothing");
    calls.clear();
    check(s.session_enter(ap::SessionFacts{"driver_career", "practice", "practice_1", "game/brazil"}, true) &&
              joined(calls) == "t.session.session practice" && s.session_name() == "practice_1" &&
              st.context().track == "game/brazil",
          "the next weekend's StateLoadSession loads it again: " + joined(calls));
    s.session_end("StateUnloadSession");
    calls.clear();
    check(s.session_enter(ap::SessionFacts{"grand_prix", "race", "race", "game/monza"}, false) &&
              s.session_enter(ap::SessionFacts{"grand_prix", "race", "race", "game/monza"}, false) &&
              joined(calls) == "t.session.session race | t.session.session_end | t.session.session race",
          "a session entered without StateLoadSession loads at every session enter, as before: " + joined(calls));
    s.session_end("StateUnloadSession");
    s.session_load(ap::SessionFacts{"driver_career", "practice", "practice_2", "", 4});
    check(season_index == 4, "loading a later season publishes its index immediately");
    s.session_started(ap::SessionFacts{"driver_career", "practice", "practice_2", "game/melbourne", 4});
    check(st.context().track == "game/melbourne" && s.session_name() == "practice_2",
          "a session loaded before the track read takes the track a later read names");
    calls.clear();
    s.career_unloaded();
    check(season_index == -1, "a career unload clears the session's season index");
    check(joined(calls) == "t.session.session_end | t.content.deactivate", "a career unload ends the session and puts back");
    check(st.context().mode.empty() && logged("[apply] facts: mode unknown, session none, track none"),
          "a career unload leaves the mode unknown");
    check(st.context().career.empty() && !st.context().has_year && st.context().content.empty(),
          "the career's context is cleared");
    check(!s.career_dated(2018, 2) && !st.context().has_year && year_index == -1, "no career loaded: a year dates nothing");
    s.career_loaded("stock", "driver_career", "f1_career_2025");
    s.career_season(2025, 0);
    s.session_load(ap::SessionFacts{"driver_career", "race", "race", "game/monza", 1});
    check(season_index == 1 && year_index == 0 && facts.back().year == 2025,
          "the first year's date stays tied to index zero when the next stock season has no record");
    check(s.career_dated(2025, 1) && year_index == 1, "a held year can be confirmed for another index");
    s.career_dated(2017, 0);
    s.content_picked("cs_f1_2017");
    check(facts.back().year == 2017 && year_index == -1, "a package year has no dependency on a past career report");
    s.content_picked("f1_2025");
    check(facts.back().year == 2017 && year_index == 0, "leaving the package restores the career clock's index");
    s.career_unloaded();
    calls.clear();
    s.install_read();
    s.install_read();
    check(joined(calls) == "t.read.read", "the read path installs once");
    calls.clear();
    s.deactivate("nothing active");
    check(calls.empty(), "nothing active, nothing to put back");
}

void test_facts()
{
    namespace f = swofty_core::apply::facts;
    const std::pair<const char *, const char *> modes[] = {
        {"time_trial", "time_trial"},
        {"solo_testing", "time_trial"},
        {"grand_prix_23", "grand_prix"},
        {"grand_prix_splitscreen", "split_screen"},
        {"driver_career_26", "driver_career"},
        {"driver_career_25", "driver_career"},
        {"driver_career_24", "driver_career"},
        {"career_23", "driver_career"},
        {"my_team_career_26", "my_team"},
        {"my_team_career_24", "my_team"},
        {"story_mode", "story"},
        {"story_mode_zenith", "story"},
        {"event_mode", "f1_world"},
        {"championships", "f1_world"},
        {"rewind_event_mode", "f1_world"},
        {"F1CG_solo_battles", "f1_world"},
        {"career_25_online", "online_career"},
        {"career_23_online", "online_career"},
        {"career_26_online", "online_career"},
        {"career_wizard_online", "unknown"},
        {"career__online", "unknown"},
        {"gm_career_26_online", "unknown"},
        {"grand_prix_online", "unknown"},
        {"challenge_career_25", "unknown"},
        {"benchmark", "unknown"},
        {"dev", "unknown"},
        {"", "unknown"},
        {"grand_prix", "unknown"},
        {"time_trial_x", "unknown"},
    };
    for (auto &[label, want] : modes)
        check(f::mode_of(label) == want, std::string("game mode ") + label + " is " + want + ", got " + f::mode_of(label));
    for (auto &[label, want] : modes)
        check(std::string(want) != "grand_prix" || std::string(label) == "grand_prix_23",
              std::string("only the Grand Prix row is grand_prix: ") + label);

    using K = f::ModeKind;
    const std::tuple<bool, bool, const char *, K> kinds[] = {
        {true, true, "time_trial", K::time_trial},
        {true, true, "my_team", K::career},
        {true, true, "driver_career", K::career},
        {true, true, "grand_prix", K::other},
        {true, true, "split_screen", K::other},
        {true, true, "story", K::other},
        {true, true, "f1_world", K::other},
        {true, true, "unknown", K::unknown},
        {true, true, "", K::unknown},
        {true, false, "time_trial", K::unknown},
        {false, true, "time_trial", K::unknown},
        {true, true, "something_new", K::unknown},
        {true, true, "online_career", K::career},
    };
    for (auto &[context, holder, mode, want] : kinds)
        check(f::mode_kind(context, holder, mode) == want,
              std::string("mode kind of ") + mode + (context ? "" : " without a context") +
                  (holder ? "" : " without a mode object") + " is " + f::mode_kind_name(want));
    for (auto &[label, want] : modes)
        check(f::mode_kind(true, true, f::mode_of(label)) != K::other || std::string(want) != "unknown",
              std::string("an unlisted mode never counts as another mode: ") + label);

    check(f::box_mode(f::mode_of("career_25_online"), true) == "driver_career" &&
              f::box_mode(f::mode_of("career_27_online"), true) == "driver_career",
          "the box sites run an online career in a room whose addon set is known as a Driver Career");
    for (auto &[label, want] : modes)
        check(f::box_mode(f::mode_of(label), false) == want,
              std::string("outside a room with a known addon set the box sites run ") + label + " as " + want + ", unchanged");
    for (auto &[label, want] : modes)
        check(std::string(want) == "online_career" || f::box_mode(f::mode_of(label), true) == want,
              std::string("a room changes no mode but the online career's: ") + label);

    auto is = [](uint32_t id, bool sprint, const char *type, const char *session) {
        f::Session s = f::session_of(id, sprint);
        check(s.type == type && s.session == session, "session id " + std::to_string(id) + (sprint ? " (sprint weekend)" : "") +
                                                          " is " + type + "/" + session + ", got " + s.type + "/" + s.session);
    };
    is(1, false, "practice", "practice_1");
    is(2, false, "practice", "practice_2");
    is(3, false, "practice", "practice_3");
    is(4, false, "practice", "practice_short");
    is(5, false, "qualifying", "qualifying_1");
    is(6, false, "qualifying", "qualifying_2");
    is(7, false, "qualifying", "qualifying_3");
    is(9, false, "qualifying", "qualifying_one_shot");
    is(10, true, "qualifying", "sprint_shootout_1");
    is(14, true, "qualifying", "sprint_shootout_one_shot");
    is(15, false, "race", "race");
    is(15, true, "sprint", "sprint");
    is(16, true, "race", "race_2");
    is(17, false, "race", "race_3");
    is(18, false, "time_trial", "time_trial");
    is(0, false, "", "");
    is(19, false, "", "");
    check(f::current_session(15, false, false).type == "race" &&
              f::current_session(9, false, false).session == "qualifying_one_shot",
          "a current session that has not run is named");
    check(f::current_session(15, false, true).type.empty() && f::current_session(15, false, true).session.empty() &&
              f::current_session(1, false, true).session.empty(),
          "a complete current session names no session: the game has not moved on to the one that starts");
    using Start = f::SessionStart;
    check(f::session_start(true, false, false) == Start::load && f::session_start(true, true, true) == Start::load,
          "StateLoadSession loads the session");
    check(f::session_start(false, true, true) == Start::facts,
          "a later start of a session StateLoadSession loaded only takes the weekend's session");
    check(f::session_start(false, false, true) == Start::load && f::session_start(false, true, false) == Start::load &&
              f::session_start(false, false, false) == Start::load,
          "a start with no session loaded through StateLoadSession loads it");
    check(f::sprint_weekend({1, 10, 11, 12, 15, 5, 6, 7, 16}) && !f::sprint_weekend({1, 2, 3, 5, 6, 7, 15}),
          "a weekend with a sprint shootout is a sprint weekend");

    std::vector<f::TrackRecord> tracks = {{"game/monza", 11}, {"mod.t/hockenheim", 44}, {"mod.u/monza_retro", 11}};
    check(f::track_of(11, "monza", tracks) == "mod.u/monza_retro", "an addon track record carrying the stat id wins");
    check(f::track_of(11, "monza", {{"game/monza", 11}}) == "game/monza", "a stock track record matches by stat id");
    check(f::track_of(7, "silverstone", tracks) == "game/silverstone", "no record: game/<tracks row label>");
    check(f::track_of(7, "", tracks).empty() && f::track_of(-1, "x", tracks).empty() && f::track_of(0xff, "x", tracks).empty(),
          "no label or no stat id: no track");
    check(f::line("time_trial", "race", "race", "game/monza") == "[apply] facts: mode time_trial, session race, track game/monza",
          "the facts line: " + f::line("time_trial", "race", "race", "game/monza"));
    check(f::line("", "", "", "") == "[apply] facts: mode unknown, session none, track none", "an empty facts line");
}

void test_stat_id_and_reports(const std::string &dir)
{
    reg::Store &st = reg::store();
    declare(st, "vehicle", reg::Applies::boot);
    ap::ids::Store ids;
    ids.define_pool("vehicle", {{{515, 538}}});
    std::string id;
    reg::Store fresh;
    reg::Def d;
    d.name = "vehicle";
    d.applies = reg::Applies::boot;
    fresh.declare_def(d);
    fresh.set_order({"mod.a"});
    fresh.add("mod.a", "vehicle", "ferrari", Value::object({{"label", Value("f")}}), &id);
    fresh.add("mod.a", "vehicle", "mclaren", Value::object({{"stat_id", Value(530)}}), &id);
    int64_t out = -1;
    std::string line;
    check(ap::stat_id(fresh, ids, "vehicle", "mod.a/ferrari", &out, "d", &line) == SWOFTY_ASSET_OK && out == 515,
          "stat_id allocates from the pool");
    check(line.find("vehicle mod.a/ferrari -> 515") != std::string::npos, "the stat id line: " + line);
    check(ap::stat_id(fresh, ids, "vehicle", "mod.a/mclaren", &out, "d", &line) == SWOFTY_ASSET_OK && out == 530,
          "an explicit stat_id is the record's id");
    check(ap::stat_id(fresh, ids, "vehicle", "mod.a/none", &out, "d", nullptr) != SWOFTY_ASSET_OK && out == -1,
          "a missing record has no stat id");
    ids.hold("vehicle", {{530, "older_mclaren"}});
    auto moved = ids.pin("vehicle", "mod.a/mclaren", 530, "d", "mclaren");
    check(moved.how == "moved" && ap::stat_id(fresh, ids, "vehicle", "mod.a/mclaren", &out, "d", nullptr) == SWOFTY_ASSET_OK &&
              out == moved.id && out != 530,
          "an addon asking for a moved record's stat id gets the id its rows carry");

    int r = reg::write_reports(dir, [](Value &, Value &conflicts) {
        conflicts["status"] = Value::object({{"mod.a", Value::array({Value("12 vehicle record(s) refused")})}});
    });
    check(r == SWOFTY_ASSET_OK, "the reports are written");
    std::ifstream f(dir + "/conflicts.json");
    std::stringstream ss;
    ss << f.rdbuf();
    Value c = swofty::json::parse(ss.str(), nullptr);
    check(c["status"]["mod.a"][0].as_string() == "12 vehicle record(s) refused", "conflicts.json carries status lines");
    check(c["registry"].is_array(), "conflicts.json keeps its registry list");
    std::ifstream e(dir + "/effective.json");
    check(bool(e), "effective.json is written next to it");
}

}

void test_file_route_boot()
{
    reg::reset_store();
    reg::Store &st = reg::store();
    st.set_order({"bydanix.f1-2012-season"});
    declare(st, "t.teams", reg::Applies::boot);
    declare(st, "t.none", reg::Applies::boot);
    std::string id;
    st.add("bydanix.f1-2012-season", "t.teams", "bdx_s5_team_hrt", Value::object({{"n", Value(1)}}), &id);
    st.end_register();
    ap::clear_appliers();
    ap::make<TestApplier>("t.teams", reg::Applies::boot, 0);
    ap::make<TestApplier>("t.none", reg::Applies::boot, 0);
    ap::Scheduler s(st);
    s.set_log([](const std::string &l) { logs.push_back(l); });
    check(s.plan_boot() == 0 && s.boot_work(),
          "an addon's boot record with no new database key still makes boot work: with no runtime database edits (the "
          "file route) the core hooks the database load for it");
    ap::db::staging().open([](const std::string &) { return true; });
    calls.clear();
    s.run_boot();
    auto rows = ap::db::staging().close();
    bool teams_row = false;
    for (auto &r : rows)
        teams_row |= r.registry == "t.teams";
    check(teams_row, "and its boot applier stages its rows on that load");

    reg::reset_store();
    reg::Store &bare = reg::store();
    declare(bare, "t.none", reg::Applies::boot);
    bare.end_register();
    ap::clear_appliers();
    ap::make<TestApplier>("t.none", reg::Applies::boot, 0);
    ap::Scheduler idle(bare);
    idle.plan_boot();
    check(!idle.boot_work(), "a profile without boot records has no boot work, so the core leaves the database load alone");

    reg::reset_store();
    reg::Store &seeded = reg::store();
    declare(seeded, "t.track", reg::Applies::boot);
    reg::Def venue;
    venue.name = "t.venue";
    venue.applies = reg::Applies::boot;
    venue.shared = true;
    venue.provider_registry = "t.track";
    venue.provides = "/provides";
    venue.resolved = "/track";
    venue.shared_prefix = "venue";
    seeded.declare_def(venue);
    seeded.add_base("t.venue", "albert_park", Value::object({{"name", Value("Albert Park")}, {"track", Value()}}));
    seeded.add_base("t.track", "melbourne", Value::object({{"provides", Value::array({Value("venue/albert_park")})}}));
    seeded.end_register();
    check(seeded.list("t.venue", "") == std::vector<std::string>{"venue/albert_park"},
          "the core's venue resolves through its stock provider");
    ap::clear_appliers();
    ap::make<TestApplier>("t.track", reg::Applies::boot, 0);
    ap::make<TestApplier>("t.venue", reg::Applies::boot, 0);
    ap::Scheduler core_only(seeded);
    core_only.set_log([](const std::string &l) { logs.push_back(l); });
    logs.clear();
    core_only.plan_boot();
    check(!core_only.boot_work() && logged("[apply] t.venue boot: 0 new database key(s) planned; no addon records or layers"),
          "the core's own records in a shared registry (venue/<key>) are not addon content and make no boot work");
    ap::clear_appliers();
}

struct Gate {
    std::mutex mu;
    std::condition_variable cv;
    bool entered = false, open = false;

    void enter()
    {
        std::unique_lock l(mu);
        entered = true;
        cv.notify_all();
        cv.wait_for(l, std::chrono::seconds(10), [&] { return open; });
    }
    bool wait_entered()
    {
        std::unique_lock l(mu);
        return cv.wait_for(l, std::chrono::seconds(10), [&] { return entered; });
    }
    void release()
    {
        {
            std::lock_guard l(mu);
            open = true;
        }
        cv.notify_all();
    }
};

struct ReadKeys : ap::Applier {
    std::string name;
    bool may = true;
    Gate *gate = nullptr;
    std::thread::id counted_on;
    int counted = 0, forgot = 0;

    explicit ReadKeys(std::string n) : name(std::move(n)) {}
    const char *registry() const override { return name.c_str(); }
    reg::Applies applies() const override { return reg::Applies::boot; }
    bool counts_off_thread() const override { return true; }
    bool may_count(reg::Store &) override { return may; }
    void forget_count() override { forgot++; }
    std::size_t database_keys(reg::Store &st) override
    {
        counted_on = std::this_thread::get_id();
        counted++;
        if (gate)
            gate->enter();
        std::size_t n = 0;
        for (auto &id : st.list(name, "")) {
            reg::Record r = st.get(name, id);
            if (r.status == reg::Status::ok && r.value["keys"].is_int())
                n += std::size_t(r.value["keys"].as_int());
        }
        return n;
    }
};

struct WriteKeys : ap::Applier {
    std::string name;
    std::size_t keys;
    std::thread::id counted_on;

    WriteKeys(std::string n, std::size_t k) : name(std::move(n)), keys(k) {}
    const char *registry() const override { return name.c_str(); }
    reg::Applies applies() const override { return reg::Applies::boot; }
    std::size_t database_keys(reg::Store &st) override
    {
        counted_on = std::this_thread::get_id();
        st.add_base(name, "made_while_counting", Value::object({{"keys", Value(0)}}));
        return keys;
    }
};

reg::Store &plan_store(bool layer)
{
    reg::reset_store();
    reg::Store &st = reg::store();
    st.set_order({"mod.a", "mod.b"});
    declare(st, "t.rows", reg::Applies::boot);
    declare(st, "t.made", reg::Applies::boot);
    std::string id;
    st.add("mod.a", "t.rows", "x", Value::object({{"keys", Value(5)}}), &id);
    st.add("mod.b", "t.rows", "y", Value::object({{"keys", Value(7)}}), &id);
    if (layer) {
        reg::LayerSpec L;
        L.addon = "mod.b";
        L.registry = "t.rows";
        L.id = "mod.a/x";
        L.change.patch = Value::object({{"keys", Value(50)}});
        uint32_t handle = 0;
        st.layer(L, &handle);
    }
    st.end_register();
    return st;
}

std::vector<std::string> plan_lines()
{
    std::vector<std::string> out;
    for (auto &l : logs)
        if (l.rfind("[apply] t.", 0) == 0 || l.rfind("[apply] boot plan:", 0) == 0)
            out.push_back(l);
    return out;
}

void test_plan_off_thread()
{
    std::thread::id main = std::this_thread::get_id();

    reg::Store &a = plan_store(false);
    ap::clear_appliers();
    ap::make<ReadKeys>("t.rows");
    ap::make<WriteKeys>("t.made", 2);
    ap::Scheduler on(a);
    on.set_log([](const std::string &l) { logs.push_back(l); });
    logs.clear();
    std::size_t here = on.plan_boot();
    std::vector<std::string> here_lines = plan_lines();
    bool here_work = on.boot_work();

    reg::Store &b = plan_store(false);
    ap::clear_appliers();
    auto &rows = ap::make<ReadKeys>("t.rows");
    auto &made = ap::make<WriteKeys>("t.made", 2);
    Gate gate;
    rows.gate = &gate;
    ap::Scheduler off(b);
    off.set_log([](const std::string &l) { logs.push_back(l); });
    logs.clear();
    off.start_plan(true);
    check(gate.wait_entered() && made.counted_on == main && rows.counted_on != main,
          "the applier that writes the store counts on the calling thread; the read-only one counts on a worker");
    check(off.boot_may_work() && plan_lines().empty(),
          "while the worker counts, the hook test already says the boot has work, and no plan line is logged yet");
    gate.release();
    std::size_t there = off.planned_keys();
    check(there == here && here == 14 && off.boot_work() == here_work,
          "the plan counted off the thread sums to what the plan on one thread counts (" + std::to_string(here) + ")");
    check(plan_lines() == here_lines, "and it logs the same plan lines in the same order: " + joined(plan_lines()));
    check(logged("ms: boot plan count off the thread (1)") && logged("ms: boot plan wait for the count off the thread") &&
              logged("ms: boot plan counts on this thread (1)") && logged("ms: boot plan prepare (2)"),
          "step lines for the prepare, the counts on this thread, the worker and the wait");
    check(rows.counted == 1 && rows.forgot == 0 && !logged("counted again"), "an unchanged store is not counted again");

    reg::Store &c = plan_store(true);
    ap::clear_appliers();
    auto &guarded = ap::make<ReadKeys>("t.rows");
    ap::make<WriteKeys>("t.made", 0);
    Gate held;
    guarded.gate = &held;
    ap::Scheduler moved(c);
    moved.set_log([](const std::string &l) { logs.push_back(l); });
    logs.clear();
    moved.start_plan(true);
    bool in_count = held.wait_entered();
    int cleared = c.clear_layer("mod.b", "t.rows", "mod.a/x", reg::Scope::global);
    held.release();
    std::size_t recounted = moved.planned_keys();
    check(in_count && cleared == SWOFTY_ASSET_OK && recounted == 12 && guarded.forgot == 1 && guarded.counted == 2 &&
              guarded.counted_on == main &&
              logged("[apply] boot plan: the registry changed after the count off the thread started; counted again on "
                     "this thread"),
          "a store write while the worker counts (a clear_layer after the register pass) is seen at the wait: the plan is "
          "counted again on the waiting thread, over the changed store (" +
              std::to_string(recounted) + ")");

    reg::reset_store();
    reg::Store &bare = reg::store();
    declare(bare, "t.rows", reg::Applies::boot);
    declare(bare, "t.made", reg::Applies::boot);
    bare.end_register();
    ap::clear_appliers();
    auto &none = ap::make<ReadKeys>("t.rows");
    none.may = false;
    ap::make<WriteKeys>("t.made", 0);
    ap::Scheduler idle(bare);
    idle.set_log([](const std::string &l) { logs.push_back(l); });
    logs.clear();
    idle.start_plan(true);
    check(!idle.boot_may_work() && none.counted == 1 && none.counted_on == main && !idle.boot_work() &&
              logged("ms: boot plan counts on this thread, none can count a key (1)"),
          "with no addon content and no applier that may count a key, the hook test says no boot work, and nothing "
          "counts on a worker");

    reg::reset_store();
    reg::Store &older = reg::store();
    declare(older, "t.rows", reg::Applies::boot);
    declare(older, "t.made", reg::Applies::boot);
    older.end_register();
    ap::clear_appliers();
    auto &quiet = ap::make<ReadKeys>("t.rows");
    quiet.may = false;
    ap::make<WriteKeys>("t.made", 3);
    ap::Scheduler counted(older);
    counted.start_plan(true);
    check(counted.boot_may_work() && counted.boot_work() && counted.planned_keys() == 3 && quiet.counted_on == main,
          "keys counted on this thread with no addon content (the tracks made for 1.5 in older-tracks.json) make the "
          "hook test say boot work");

    reg::reset_store();
    reg::Store &stock = reg::store();
    declare(stock, "t.rows", reg::Applies::boot);
    declare(stock, "t.made", reg::Applies::boot);
    stock.add_base("t.rows", "stock", Value::object({{"keys", Value(4)}}));
    stock.end_register();
    ap::clear_appliers();
    auto &base = ap::make<ReadKeys>("t.rows");
    Gate wait;
    base.gate = &wait;
    ap::make<WriteKeys>("t.made", 0);
    ap::Scheduler maybe(stock);
    maybe.start_plan(true);
    bool counting = wait.wait_entered();
    bool early = maybe.boot_may_work();
    wait.release();
    bool work = maybe.boot_work();
    check(counting && early && work && maybe.planned_keys() == 4,
          "an off-thread applier that may count makes the hook test say boot work before its count ends, even with no "
          "addon content");

    reg::Store &sync = plan_store(false);
    ap::clear_appliers();
    auto &first = ap::make<ReadKeys>("t.rows");
    auto &second = ap::make<WriteKeys>("t.made", 2);
    ap::Scheduler one(sync);
    one.start_plan(false);
    check(first.counted_on == main && second.counted_on == main && one.boot_may_work() && one.planned_keys() == 14,
          "start_plan(false), the SWOFTY_PLAN_SYNC=1 path, counts every applier on the calling thread");
    ap::clear_appliers();
}

struct SeesGeneration : ap::Applier {
    ap::Scheduler *sched = nullptr;
    bool change = false;
    uint64_t seen = 0, store_at = 0;
    const char *registry() const override { return "t.gen"; }
    reg::Applies applies() const override { return reg::Applies::boot; }
    void boot(reg::Store &st, ap::Report &) override
    {
        if (change)
            st.add_base("t.gen", "late", Value::object());
        seen = sched->boot_generation();
        store_at = st.generation();
    }
};

void test_boot_generation()
{
    const char *what[] = {"the boot's own publish, which changed nothing, is left out of the generation its appliers see",
                          "a store change after the publish is not left out", "nor is a publish that changed the context"};
    for (int k = 0; k < 3; k++) {
        reg::reset_store();
        reg::Store &st = reg::store();
        declare(st, "t.gen", reg::Applies::boot);
        st.end_register();
        if (k == 2) {
            reg::Context c = st.context();
            c.career = "a career";
            st.set_context(c);
        }
        ap::clear_appliers();
        auto &a = ap::make<SeesGeneration>();
        ap::Scheduler s(st);
        a.sched = &s;
        a.change = k == 1;
        uint64_t before = st.generation();
        s.run_boot();
        bool ok = k == 0 ? a.seen == before && a.store_at == before + 1 : a.seen == a.store_at && a.seen != before;
        check(ok, std::string(what[k]) + " (before " + std::to_string(before) + ", seen " + std::to_string(a.seen) + ", store " +
                      std::to_string(a.store_at) + ")");
        if (k == 0) {
            st.add_base("t.gen", "after", Value::object());
            check(s.boot_generation() == st.generation(), "once the store moves after the boot, it is the store's own");
        }
    }
    ap::clear_appliers();
}

int main(int argc, char **argv)
{
    std::string dir = argc > 1 ? argv[1] : ".";
    test_sizing();
    test_budget();
    test_room_json();
    test_ids();
    test_ids_ahead();
    test_database_ids();
    test_scheduler();
    test_facts();
    test_stat_id_and_reports(dir);
    test_file_route_boot();
    test_plan_off_thread();
    test_boot_generation();
    std::printf("apply: %d check(s), %d failure(s)\n", checks, failures);
    return failures ? 1 : 0;
}
