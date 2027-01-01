// Host unit test for career saves: the index model (career_saves_logic.hpp) and the SDK's career::saves calls
// over the in-memory fake table (fake_saves.hpp). native/test/run_tests.sh career_saves builds and runs it.
#include "core/career/calendar_hash_logic.hpp"
#include "core/career/calendar_needs_logic.hpp"
#include "core/career/career_look_logic.hpp"
#include "core/career/career_saves_logic.hpp"
#include "core/career/grid_needs_logic.hpp"
#include "core/career/save_splice_logic.hpp"
#include "core/career/slot_weekends_logic.hpp"
#include "core/career/sponsor_codes_logic.hpp"

#include <swofty/fake_saves.hpp>

#include <cstdio>
#include <cstring>
#include <iterator>
#include <fstream>
#include <map>
#include <set>
#include <type_traits>
#include <vector>

namespace cn = career::calendar_needs;
namespace cs = career::saves;
using swofty::json::Value;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static void grid_drivers()
{
    namespace gn = career::grid_needs;
    constexpr uintptr_t ENTITY = 0x100000, ROWS = 0x200000;
    const gn::Entrants layout{0x10, 0x18, 0x10, 0x0, 0x8};
    std::map<uintptr_t, uint32_t> words;
    uint64_t end = ROWS;
    auto row = [&](uint32_t driver, uint32_t vehicle) {
        words[uintptr_t(end)] = driver;
        words[uintptr_t(end) + 8] = vehicle;
        end += 0x10;
    };
    auto read = [&](uintptr_t at, auto &v) {
        if (at == ENTITY + 0x10 || at == ENTITY + 0x18) {
            v = static_cast<std::remove_reference_t<decltype(v)>>(at == ENTITY + 0x10 ? ROWS : end);
            return true;
        }
        if (!words.count(at))
            return false;
        v = static_cast<std::remove_reference_t<decltype(v)>>(words[at]);
        return true;
    };
    row(321u << 16, 5u << 16);
    row(410u << 16, 6u << 16);
    row(14u << 16, 7u << 16);
    row(327u << 16, gn::NO_KEY << 16);
    row((353u << 16) | 1, 8u << 16);
    auto grid = gn::drivers(ENTITY, layout, read);
    expect(grid && *grid == std::set<int64_t>{14, 321, 410}, "the grid is the database drivers with a car");

    const std::string ids = R"({"ids":{"driver.identity":{"a.s2013/webber":{"id":321},"a.s2014/sutil":{"id":327},)"
                            R"("a.prog/webber":{"id":900}}},"careers":{"c:1":{"driver.identity":{"a.pinned/x":410}}}})";
    const auto registry = gn::registry_owners(ids, "c:1");
    const auto rows = cn::row_owners(R"({"rows":{"a.rows/entrants.drivers.driver/y":{"id":14}}})", "p", gn::ROWS);
    expect(rows.has_value(), "row-ids.json reads");
    const std::set<std::string> all{"a.s2013", "a.pinned", "a.rows"};
    expect(gn::addons(*grid, registry, *rows, all) == all, "with every addon on, each grid driver names its own");
    expect(gn::addons(*grid, registry, *rows, {}) == all, "with them off the ids still name them");
    expect(gn::addons({900, 2}, registry, *rows, all) == std::set<std::string>{"a.prog"},
           "a career on its mode's own drivers names no season, and a stock driver nothing");
    words.erase(ROWS + 8);
    expect(!gn::drivers(ENTITY, layout, read), "a grid that does not read says nothing");

    cs::Index ix;
    ix.load("");
    ix.grid("m:1", {"a.s2013", "a.s2014"});
    ix.grid("m:1", {"a.s2014"});
    const std::string once = ix.to_json();
    expect(once.find("a.s2013") == std::string::npos && once.find("a.s2014") != std::string::npos,
           "an addon whose drivers left the grid is dropped");
    expect(once.find("addons") == std::string::npos, "grid drivers are not needs");
    ix.grid("m:1", {});
    expect(ix.to_json().find("grid") == std::string::npos, "a grid with no addon drivers keeps no list");
}

static void index_model()
{
    cs::Index ix;
    expect(ix.load(""), "an empty file loads as an empty index");
    ix.set_text("m:1", "mode", "driver_career");
    ix.set_text("m:1", "driver", "Max");
    ix.set_text("m:1", "driver", "");
    ix.set_int("m:1", "season", 2016);
    ix.need("m:1", {"a.b", "^1.0.0", "its calendar"});
    ix.need("m:1", {"a.b", "", "again"});
    ix.need("m:1", {"c.d", "", ""});
    ix.saved("m:1", 1700);
    std::string text = ix.to_json();
    cs::Index back;
    expect(back.load(text) && back.size() == 1, "the index reads back");
    const Value *c = back.find("m:1");
    expect(c && (*c)["driver"].as_string() == "Max" && (*c)["season"].as_int() == 2016,
           "fields survive; an empty value is not written");
    expect(c && (*c)["addons"].size() == 2 && (*c)["addons"][0]["need"].as_string() == "^1.0.0" &&
               (*c)["addons"][0]["why"].as_string() == "again",
           "a repeated need updates the addon's row and keeps the range");
    expect(c && (*c)["last_saved"].as_int() == 1700 && (*c)["status"].as_string() == "present", "saved stamps the time");
    expect(cs::Index().load("{\"careers\":[{\"career\":\"x\",\"profile\":\"p\",\"match\":{\"driver\":1}},{\"nope\":1}]}"),
           "the launcher's shape loads");
    cs::Index launcher;
    launcher.load("{\"careers\":[{\"career\":\"x\",\"profile\":\"p\",\"match\":{\"driver\":1}},{\"nope\":1}]}");
    launcher.set_text("x", "mode", "my_team");
    expect(launcher.size() == 1 && (*launcher.find("x"))["profile"].as_string() == "p" &&
               (*launcher.find("x"))["match"]["driver"].as_int() == 1,
           "fields the core does not own stay, and a record without an id is dropped");
    expect(!cs::Index().load("garbage"), "garbage is refused");
}

static void missing_and_back()
{
    cs::Index ix;
    ix.touch("a");
    ix.touch("b");
    ix.touch("c");
    auto gone = ix.reconcile({"a", "c"});
    expect(gone.size() == 1 && gone[0] == "b", "reconcile names the career the load did not find");
    expect(ix.reconcile({"a", "c"}).empty(), "a career already missing is not named again");
    expect(ix.missing_ids() == std::vector<std::string>{"b"}, "missing_ids lists it");
    ix.reconcile({"a", "b", "c"});
    expect(ix.missing_ids().empty(), "a career that comes back is present again");
    ix.reconcile({"a"});
    cs::Index fx;
    fx.touch("driver_career:00000000000000ab");
    fx.touch("driver_career_progressive:00000000000000cd");
    fx.touch("my_team:7");
    fx.touch("driver_career:new1");
    auto here = fx.found_in({"00000000000000ab", "7"});
    expect(here.size() == 3 && here.count("driver_career:00000000000000ab") && here.count("my_team:7") &&
               here.count("driver_career:new1") && !here.count("driver_career_progressive:00000000000000cd"),
           "found_in matches a career by its slot key and keeps a provisional one");
    Value only = swofty::json::parse(ix.only_json(ix.missing_ids()));
    expect(only["careers"].size() == 2, "only_json holds the missing records");
}

static void saves_keep_their_title()
{
    struct Player {
        std::string driver, team;
    } player{"game/lewis_hamilton", ""};
    cs::Index ix;
    const char *id = "driver_career:00000000000000a1";
    auto save = [&](const std::string &driver, const std::string &team) {
        cs::Who who = cs::who_of(driver, team, &player);
        ix.set_text(id, "driver", who.driver);
        ix.set_text(id, "team", who.team);
        ix.set_text(id, "label", cs::label_of("g", who.driver, who.team, 2026));
    };
    save("", "");
    const Value *row = ix.find(id);
    expect(row && !row->contains("driver") && !row->contains("team") && (*row)["label"].as_string() == "g, 2026",
           "the player's driver id is no career's driver and is not in its label");
    save("Max", "RB");
    save("", "");
    row = ix.find(id);
    expect(row && (*row)["driver"].as_string() == "Max" && (*row)["team"].as_string() == "RB",
           "a save with nothing described keeps the described names");
    player.team = "someone.season/team";
    expect(cs::who_of("", "", &player).team == "someone.season/team" && cs::who_of("", "RB", &player).team == "RB",
           "the player's team fills only an undescribed one");
}

static void data_files()
{
    expect(cs::safe_name("f1:7/../x") == "f1%3a7%2f..%2fx", "a career id becomes one safe folder name");
    expect(cs::data_file("m:1", "a.b") == "careers/data/m%3a1/a.b.json", "data file path");
    expect(cs::addon_id("swofty.progressive") && !cs::addon_id("../x") && !cs::addon_id("a/b") && !cs::addon_id(""), "addon ids");
    expect(!cs::plain_id("a/b") && cs::plain_id("driver_career:7731"), "career ids");
    std::string wrapped = cs::wrap_data(3, swofty::json::parse("{\"k\":[1,2]}"));
    uint32_t v = 0;
    std::string value;
    expect(cs::unwrap_data(wrapped, v, value) && v == 3 && value == "{\"k\":[1,2]}", "data round-trips with its version");
    expect(!cs::unwrap_data("{\"data\":1}", v, value) && !cs::unwrap_data("nope", v, value),
           "a file without a version is refused");
    expect(cs::label_of("g", "Max", "RB", 2016) == "g: Max, RB, 2016", "label");
    expect(cs::addon_of_file("a.b.json") == "a.b" && cs::addon_of_file(".json").empty() && cs::addon_of_file("a.b").empty() &&
               cs::addon_of_file("..x.json").empty(),
           "a data folder entry names its addon");
    std::vector<cs::AddonData> list;
    std::string why;
    expect(cs::import_entries(R"({"a.b":{"version":3,"data":{"k":1}},"c.d":{"version":0,"data":null}})", list, why) &&
               list.size() == 2 && list[0].addon == "a.b" && list[0].version == 3 && list[0].data["k"].as_int() == 1 &&
               list[1].data.is_null(),
           "an import reads {addon: {version, data}}");
    expect(cs::export_json(list) == R"({"a.b":{"version":3,"data":{"k":1}},"c.d":{"version":0,"data":null}})",
           "an export writes the same shape");
    expect(!cs::import_entries(R"({"a.b":{"data":1}})", list, why) &&
               !cs::import_entries(R"({"a.b":{"version":-1,"data":1}})", list, why) &&
               !cs::import_entries(R"({"../x":{"version":1,"data":1}})", list, why) && !cs::import_entries("[]", list, why) &&
               !cs::import_entries(R"({"a.b":{"version":1}})", list, why),
           "an entry without a version or data, or with no addon id, refuses the whole import");
}

static void sdk_over_fake()
{
    using namespace swofty;
    namespace career = swofty::career;
    expect(!career::saves::available() && career::saves::index().empty() && career::saves::current().empty(),
           "without a table nothing is available");
    expect(career::saves::need("a.b") == career::Result::unavailable, "need is unavailable without a table");
    {
        fake::Saves saves;
        saves.install();
        expect(career::saves::available(), "the fake table is available");
        expect(career::saves::current().empty(), "no career loaded");
        saves.load("m:1", "driver_career", "g1");
        expect(career::saves::current() == "m:1", "current is the loaded career");
        expect(career::saves::need("a.b", "^1.2.0", "its calendar") == career::Result::ok, "need");
        career::saves::Description d;
        d.driver = "Max";
        d.season = 2016;
        d.round = 4;
        expect(career::saves::describe(d) == career::Result::ok, "describe");
        auto e = career::saves::find("m:1");
        expect(e && e->driver == "Max" && e->season == 2016 && e->round == 4 && e->content == "g1" && e->mode == "driver_career",
               "the index entry has what was described");
        expect(e && !e->addons.empty() && e->addons[0].id == "a.b" && e->addons[0].range == "^1.2.0" &&
                   e->addons[0].why == "its calendar",
               "the entry lists the need");
        auto mine = career::saves::data("a.b");
        expect(!mine.get("m:1"), "no data yet");
        expect(mine.set_current(json::parse("{\"x\":1}"), 2) == career::Result::ok, "set_current");
        auto got = mine.get_current();
        expect(got && got->version == 2 && got->value["x"].as_int() == 1, "get returns the version and the value");
        expect(career::saves::data("c.d").get("m:1") == std::nullopt, "another addon's data is separate");
        expect(mine.set("zzz", json::parse("1")) == career::Result::refused,
               "data for a career the index does not know is refused");
        expect(mine.set("m:1", json::parse("{}")) == career::Result::ok && mine.get("m:1")->version == 1,
               "the default version is 1");
        saves.save();
        expect(career::saves::find("m:1")->last_saved == saves.clock(), "save stamps last_saved");
        expect(career::saves::missing().empty(), "nothing missing yet");
        saves.drop("m:1");
        auto m = career::saves::missing();
        expect(m.size() == 1 && m[0].career == "m:1" && m[0].status == "missing", "a dropped career is listed missing");
        expect(mine.remove("m:1") == career::Result::ok && !mine.get("m:1"), "remove");
        saves.load("m:3");
        expect(career::saves::data("a.b").set("m:3", json::parse("{\"x\":1}"), 4) == career::Result::ok &&
                   career::saves::data("c.d").set("m:3", json::parse("[2]")) == career::Result::ok,
               "two addons keep data for a career");
        expect(career::saves::data_list("m:3") == std::vector<std::string>{"a.b", "c.d"}, "data_list names them");
        auto all = career::saves::data_export("m:3");
        expect(all && (*all)["a.b"]["version"].as_int() == 4 && (*all)["a.b"]["data"]["x"].as_int() == 1 &&
                   (*all)["c.d"]["data"][0].as_int() == 2,
               "data_export holds each addon's version and data");
        expect(career::saves::data_import("m:3", json::parse(R"({"e.f":{"version":1,"data":true}})")) == career::Result::ok &&
                   career::saves::data_list("m:3").size() == 3,
               "data_import adds what it names");
        expect(career::saves::data_import("m:3", json::parse(R"({"a.b":{"version":5,"data":{"x":2}}})"), true) ==
                       career::Result::ok &&
                   career::saves::data_list("m:3") == std::vector<std::string>{"a.b"} &&
                   career::saves::data("a.b").get("m:3")->version == 5,
               "with replace it also removes the addons it does not name");
        expect(career::saves::data_import("m:3", json::parse(R"({"a.b":{"data":1}})")) == career::Result::invalid,
               "a bad entry writes nothing");
        expect(career::saves::data_import("zzz", json::parse("{}")) == career::Result::refused,
               "an import for a career the index does not know is refused");
        std::string big(5000, 'x');
        saves.load("m:2");
        expect(career::saves::describe({.label = big}) == career::Result::ok && career::saves::find("m:2")->label == big,
               "a long index grows the buffer");
    }
    expect(!career::saves::available(), "the table goes with the fake");
}

static cs::SlotRead slot(uint64_t id, uint64_t guid, uint16_t driver = 0, uint8_t flags = 0, bool details = true,
                         uint64_t date = 1761600000)
{
    cs::SlotRead r;
    r.id = id;
    r.guid = guid;
    r.details = details;
    r.driver = driver;
    r.team = 7;
    r.flags = flags;
    r.season = 2;
    r.weekend = 4;
    r.date = date;
    r.name = "Slot";
    return r;
}

static cs::ListContext ctx(const char *session, bool load, bool complete = true)
{
    cs::ListContext c;
    c.session = session;
    c.at_load = load;
    c.complete = complete;
    c.now_ms = 5;
    return c;
}

static void slot_list()
{
    cs::Index ix;
    auto r = ix.apply_list({slot(1, 0xa1), slot(2, 0xb2), slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", true));
    expect(r.added.size() == 3 && ix.size() == 3, "a first list adds every save slot");
    expect(ix.knows("driver_career:00000000000000a1") && ix.knows("my_team:00000000000000c3"),
           "a new slot is named by its kind and its slot key");
    const Value *a = ix.find("driver_career:00000000000000a1");
    expect(a && (*a)["slot_season"].as_int() == 3 && (*a)["slot_weekend"].as_int() == 4 &&
               (*a)["last_played"].as_int() == 1761600000 && (*a)["team_raw"].as_int() == 7 &&
               (*a)["status"].as_string() == "present" && (*a)["mode"].as_string() == "driver_career",
           "the details are recorded; the season shows as the game's number");
    r = ix.apply_list({slot(1, 0xa1), slot(2, 0xb2), slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", false));
    expect(!r.changed && r.added.empty() && r.deleted.empty() && r.missing.empty(), "an unchanged list changes nothing");
    r = ix.apply_list({slot(1, 0xa1), slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", false));
    expect(r.deleted.size() == 1 && r.deleted[0] == "driver_career:00000000000000b2" && r.missing.empty(),
           "a slot gone since a list of this session is deleted-in-game");
    expect((*ix.find("driver_career:00000000000000b2"))["status"].as_string() == "deleted", "and carries the deleted state");
    r = ix.apply_list({slot(1, 0xa1), slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", true));
    expect(!r.changed, "a deleted career is not reported again");
    r = ix.apply_list({slot(1, 0xa1), slot(2, 0xb2), slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", true));
    expect(r.back.size() == 1 && (*ix.find("driver_career:00000000000000b2"))["status"].as_string() == "present",
           "a slot that comes back is present again");

    cs::Index old;
    old.load(ix.to_json());
    r = old.apply_list({slot(1, 0xa1)}, ctx("s2", true));
    expect(r.missing.size() == 2 && r.deleted.empty() &&
               (*old.find("my_team:00000000000000c3"))["status"].as_string() == "missing",
           "a slot gone since a list of an earlier session is missing, not deleted");
    r = old.apply_list({slot(1, 0xa1)}, ctx("s2", false));
    expect(r.deleted.empty() && r.missing.empty(), "a career already missing stays missing");

    cs::Index part;
    part.apply_list({slot(1, 0xa1), slot(2, 0xb2)}, ctx("s1", true));
    r = part.apply_list({slot(1, 0xa1)}, ctx("s1", true, false));
    expect(!r.changed && (*part.find("driver_career:00000000000000b2"))["status"].as_string() == "present",
           "an incomplete walk marks nothing gone");

    cs::Index sw;
    sw.apply_list({slot(1, 0xa1), slot(2, 0xb2)}, ctx("s1", true));
    r = sw.apply_list({slot(8, 0xd8)}, ctx("s1", true));
    expect(r.missing.size() == 2 && r.deleted.empty(),
           "a load that shares no career with this session's list is another profile: missing");
    cs::Index none;
    none.apply_list({slot(1, 0xa1)}, ctx("s1", true));
    r = none.apply_list({}, ctx("s1", false));
    expect(r.deleted.size() == 1, "deleting the only career is deleted-in-game");

    cs::Index prov;
    prov.touch("driver_career:new1");
    r = prov.apply_list({slot(1, 0xa1)}, ctx("s1", true));
    expect(r.missing.empty() && (*prov.find("driver_career:new1"))["status"].as_string() == "present",
           "a provisional career is kept");

    cs::Index nm;
    nm.apply_list({slot(1, 0xa1, 5)}, ctx("s1", true));
    nm.set_text("driver_career:00000000000000a1", "driver", "Oscar");
    nm.apply_list({slot(1, 0xa1, 5)}, ctx("s1", false));
    expect((*nm.find("driver_career:00000000000000a1"))["driver"].as_string() == "Oscar",
           "a known driver name stays while the driver id is the same");
    nm.apply_list({slot(1, 0xa1, 6)}, ctx("s1", false));
    expect(!nm.find("driver_career:00000000000000a1")->contains("driver"), "a name is dropped when the driver id changed");

    cs::Index ad;
    ad.apply_list({slot(1, 0xa1)}, ctx("s1", true));
    expect(ad.adopt("progressive.driver_career:00000000000000a1") && ad.size() == 1 &&
               ad.knows("progressive.driver_career:00000000000000a1") && !ad.adopt("driver_career:new1"),
           "the loaded career's id replaces the slot list's name for it");
    {
        const Value &rec = *ad.find("progressive.driver_career:00000000000000a1");
        const swofty::json::Array *from = rec["renamed_from"].if_array();
        expect(from && from->size() == 1 && (*from)[0].as_string() == "driver_career:00000000000000a1" &&
                   !rec.contains("source") && rec["slot"].as_string() == "00000000000000a1",
               "the record keeps the slot list's id in renamed_from, so the vault knows it is one career");
    }
    r = ad.apply_list({slot(1, 0xa1)}, ctx("s1", false));
    expect(!r.changed && !r.deleted.size(), "and the next list matches it by its slot key");
    expect(!ad.adopt("progressive.driver_career:00000000000000a1") &&
               ad.find("progressive.driver_career:00000000000000a1")->operator[]("renamed_from").if_array()->size() == 1,
           "a second load of the career renames nothing");

    {
        const char *loaded = "progressive.driver_career:00000000000000b2";
        cs::Index named;
        named.apply_list({slot(2, 0xb2)}, ctx("s1", true));
        expect(named.adopt(loaded), "the load names the career and takes over the slot list's record");
        named.need(loaded, {"a.b", "", "a career.loaded handler's need"});
        named.set_text(loaded, "driver", "Oscar");
        expect(named.size() == 1 && (*named.find(loaded))["addons"].size() == 1 &&
                   (*named.find(loaded))["driver"].as_string() == "Oscar",
               "a handler's need or describe after the name lands on that record");
        cs::Index early;
        early.apply_list({slot(2, 0xb2)}, ctx("s1", true));
        early.need(loaded, {"a.b", "", "a need before the name"});
        expect(!early.adopt(loaded) && early.size() == 2,
               "a write before the name would leave the slot list's record behind, so the name comes first");
    }

    {
        const char *prov = "f1_career_sw_progressive.driver_career:new1";
        cs::Index hl;
        hl.load(
            "{\"careers\":[{\"career\":\"f1_career_sw_progressive.driver_career:new1\",\"label\":\"f1_career_sw_progressive, "
            "2012\","
            "\"content\":\"f1_career_sw_progressive\",\"content_record\":\"swofty.swofty-seasons-progressive/sw_progressive\","
            "\"mode\":\"driver_career\",\"season\":2012,\"last_saved\":1761600000196,\"status\":\"present\","
            "\"addons\":[{\"id\":\"swofty.swofty-seasons-progressive\",\"why\":\"career content f1_career_sw_progressive\"}]}]}");
        r = hl.apply_list({slot(1, 0xa1)}, ctx("s1", true));
        const Value *row = hl.find("driver_career:00000000000000a1");
        expect(r.healed == 1 && hl.size() == 1 && !hl.knows(prov) && row &&
                   (*row)["content"].as_string() == "f1_career_sw_progressive" && (*row)["season"].as_int() == 2012 &&
                   (*row)["slot"].as_string() == "00000000000000a1" && (*row)["source"].as_string() == "slots",
               "a slot row takes over the content of the provisional row saved at the same time");
        expect(hl.content_for_slot("00000000000000a1") == "f1_career_sw_progressive" &&
                   (*row)["addons"][0]["id"].as_string() == "swofty.swofty-seasons-progressive" &&
                   (*row)["renamed_from"][0].as_string() == prov,
               "the resume list finds the career's data group by the slot key, and the add-on it needs");
        r = hl.apply_list({slot(1, 0xa1)}, ctx("s1", false));
        expect(r.healed == 0 && !r.changed, "a healed index changes nothing on the next list");
        expect(hl.adopt("f1_career_sw_progressive.driver_career:00000000000000a1") && hl.size() == 1 &&
                   hl.find("f1_career_sw_progressive.driver_career:00000000000000a1") != nullptr,
               "and the loaded career's id still takes over that row");

        cs::Index early;
        early.load("{\"careers\":[{\"career\":\"driver_career:new1\",\"content\":\"g\",\"mode\":\"driver_career\","
                   "\"last_saved\":1761500000000}]}");
        r = early.apply_list({slot(1, 0xa1)}, ctx("s1", true));
        expect(r.healed == 0 && early.size() == 2, "a provisional row saved at another time is not taken for the slot");

        cs::Index two;
        two.load("{\"careers\":[{\"career\":\"driver_career:new1\",\"content\":\"g\",\"mode\":\"driver_career\","
                 "\"last_saved\":1761600000000}]}");
        r = two.apply_list({slot(1, 0xa1), slot(2, 0xb2)}, ctx("s1", true));
        expect(r.healed == 0 && two.size() == 3, "two slots saved at the same time are ambiguous: nothing is linked");

        cs::Index twin;
        twin.load("{\"careers\":[{\"career\":\"driver_career:new1\",\"content\":\"g\",\"mode\":\"driver_career\","
                  "\"last_saved\":1761600000000},{\"career\":\"driver_career:new2\",\"content\":\"h\","
                  "\"mode\":\"driver_career\",\"last_saved\":1761600001000}]}");
        r = twin.apply_list({slot(1, 0xa1)}, ctx("s1", true));
        expect(r.healed == 0 && twin.size() == 3, "two provisional rows for one slot are ambiguous: nothing is linked");

        cs::Index live;
        live.load("{\"careers\":[{\"career\":\"driver_career:new1\",\"content\":\"g\",\"mode\":\"driver_career\","
                  "\"last_saved\":1761600000000}]}");
        cs::ListContext c = ctx("s1", false);
        c.current = "driver_career:new1";
        r = live.apply_list({slot(1, 0xa1)}, c);
        expect(r.healed == 0 && live.knows("driver_career:new1"),
               "the loaded career's own provisional row is left to the rename");
    }

    {
        cs::Index pr;
        pr.apply_list({slot(1, 0xa1)}, ctx("s1", true));
        pr.set_text("f1_career_sw_progressive.driver_career:new1", "content", "f1_career_sw_progressive");
        pr.set_text("f1_career_sw_progressive.driver_career:new1", "mode", "driver_career");
        pr.need("f1_career_sw_progressive.driver_career:new1", {"p.q", "", "career content"});
        pr.saved("f1_career_sw_progressive.driver_career:new1", 1761600000000);
        expect(pr.promote("f1_career_sw_progressive.driver_career:new1",
                          "f1_career_sw_progressive.driver_career:00000000000000a1") &&
                   pr.size() == 1 && !pr.knows("f1_career_sw_progressive.driver_career:new1"),
               "the first save's rename folds the provisional row into the slot list's row");
        const Value *row = pr.find("f1_career_sw_progressive.driver_career:00000000000000a1");
        expect(row && (*row)["content"].as_string() == "f1_career_sw_progressive" &&
                   (*row)["slot"].as_string() == "00000000000000a1" && !row->contains("source") && (*row)["addons"].size() == 1 &&
                   (*row)["renamed_from"].size() == 2,
               "the real id keeps the content, the add-ons and the slot's details, and lists what it was");
        r = pr.apply_list({slot(1, 0xa1)}, ctx("s1", false));
        expect(!r.changed && pr.size() == 1, "and the next list matches it by its slot key");

        cs::Index lone;
        lone.touch("driver_career:new1");
        lone.set_text("driver_career:new1", "content", "g");
        expect(lone.promote("driver_career:new1", "driver_career:00000000000000a1") && lone.size() == 1 &&
                   lone.knows("driver_career:00000000000000a1") &&
                   !lone.promote("driver_career:new1", "driver_career:00000000000000a1"),
               "a provisional row with no slot row is renamed to the real id");
    }

    {
        cs::Index flip;
        const char *old_id = "mt-00000001-00920000", *new_id = "mt-00000001-002e0000";
        flip.set_text(old_id, "mode", "my_team");
        flip.saved(old_id, 5);
        expect(flip.promote(old_id, new_id) && flip.knows(new_id) && !flip.knows(old_id),
               "a my team row under the teammate seat's key is promoted to the lowest seat's key");
        auto ids = flip.ids_of(old_id);
        expect(ids.size() == 2 && ids[0] == new_id && ids[1] == old_id,
               "the old key resolves to the current id, whose own data is read first and the old key's after it");
        ids = flip.ids_of(new_id);
        expect(ids.size() == 2 && ids[0] == new_id && ids[1] == old_id, "and the current id lists the old key to fall back to");
        expect(flip.ids_of("mt-00000001-00ee0000").size() == 1, "an unknown id resolves to itself");
    }

    cs::Index tk;
    tk.apply_list({slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", true));
    for (const char *id : {"mt-00000001-00d00000", "mt-00000001-00bc0000"}) {
        tk.set_text(id, "mode", "my_team");
        tk.saved(id, 5);
    }
    r = tk.apply_list({slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", false));
    expect(r.missing.empty() && r.deleted.empty() && tk.missing_ids().empty(),
           "tracker-key ids of a my team career whose slot is listed are not missing");
    tk.find("mt-00000001-00d00000")->operator[]("status") = Value("missing");
    r = tk.apply_list({slot(3, 0xc3, 9, cs::FLAG_MY_TEAM)}, ctx("s1", false));
    expect(r.changed && tk.missing_ids().empty(), "and one already marked missing is present again");
    r = tk.apply_list({slot(1, 0xa1)}, ctx("s2", true));
    expect(r.missing.size() == 3, "with no my team slot listed they are missing");

    cs::Index nd;
    r = nd.apply_list({slot(1, 0xa1, 0, 0x41), slot(2, 0xb2, 0, 0, false), slot(3, 0xc3, 0, 0x40), slot(4, 0xd4, 0, 0x01),
                       slot(5, 0xe5, 0, 0, true, 0)},
                      ctx("s1", true));
    expect(nd.size() == 0 && r.added.empty() && !r.changed,
           "hidden slots, slots without readable details and slots with no date are not careers");

    cs::Index fx;
    std::vector<cs::SlotRead> all;
    for (int i = 0; i < 24; i++) {
        uint8_t flags = i % 4 == 0 ? 0x40 : i % 4 == 1 ? 0x01 : 0;
        uint64_t date = i % 4 == 2 ? 0 : 1761600000;
        all.push_back(slot(100 + i, 0x1000 + i, 0, flags, i % 4 != 3, date));
    }
    all[5] = slot(105, 0x2005, 11, 0, true, 1761600000);
    all[12] = slot(112, 0x2012, 12, 0, true, 1761000000);
    all[20] = slot(120, 0x2020, 13, cs::FLAG_MY_TEAM, true, 1760000000);
    r = fx.apply_list(all, ctx("s1", true));
    expect(fx.size() == 3 && r.added.size() == 3 && fx.knows("driver_career:0000000000002005") &&
               fx.knows("driver_career:0000000000002012") && fx.knows("my_team:0000000000002020"),
           "24 slots of which 3 are real careers list exactly those 3, each named by its own flags");
    r = fx.apply_list(all, ctx("s1", false));
    expect(!r.changed && r.deleted.empty() && r.missing.empty(), "and the same list again changes nothing");

    cs::Index junk;
    junk.touch("driver_career:0000000000001007")["source"] = Value("slots");
    junk.touch("driver_career:0000000000002005")["source"] = Value("slots");
    r = junk.apply_list(all, ctx("s1", true));
    expect(!junk.knows("driver_career:0000000000001007") && junk.knows("driver_career:0000000000002005") && r.changed,
           "a slot-listed entry that is not a career is dropped from an older index");

    cs::Index real;
    real.set_text("driver_career:0000000000001007", "label", "Kept");
    r = real.apply_list(all, ctx("s1", true));
    expect(real.knows("driver_career:0000000000001007") && r.deleted.empty() && r.missing.empty() &&
               (*real.find("driver_career:0000000000001007"))["status"].as_string() == "present",
           "a snapshotted career whose slot turns hidden or empty is not reported gone");
}

static void online_careers()
{
    const std::string online = "f1_career_2025.online:3", prov = "f1_career_2025.online:new1";
    cs::Index ix;
    ix.apply_list({slot(3, 0), slot(1, 0xa1)}, ctx("s1", true));
    ix.set_text(online, "mode", "online_career");
    ix.saved(online, 5);
    ix.touch(online)["status"] = Value("present");
    expect(ix.knows("driver_career:3") && ix.knows(online) && ix.size() == 3,
           "an online career's record stands apart from a save slot whose key is its shared id");
    expect(ix.career_for_slot("3") == "driver_career:3" && !ix.adopt(online),
           "a slot lookup never answers with the online career, which adopts no slot row");
    auto r = ix.apply_list({slot(1, 0xa1)}, ctx("s1", false));
    expect((*ix.find(online))["status"].as_string() == "present" && r.deleted.size() == 1 && r.deleted[0] == "driver_career:3",
           "the slot list never marks an online career deleted");
    r = ix.apply_list({slot(8, 0xd8)}, ctx("s2", true));
    expect((*ix.find(online))["status"].as_string() == "present" && !ix.missing_ids().empty(),
           "nor missing: its record is not a save slot's");

    ix.set_text(prov, "content", "f1_career_2025");
    ix.set_text(prov, "mode", "driver_career");
    ix.saved(prov, 1761600000000);
    ix.apply_list({slot(4, 0, 0, 0, true, 1761600000)}, ctx("s2", false));
    expect(ix.knows(prov) && ix.knows("driver_career:4"),
           "a new online career's provisional record is not healed into a save slot saved at the same time");
    const std::string named = "f1_career_2025.online:4";
    expect(ix.promote(prov, named) && ix.knows(named) && !ix.knows(prov) && ix.knows("driver_career:4"),
           "its shared id renames it, never into the save slot whose key matches the shared id");
    auto ids = ix.ids_of(prov);
    expect(ids.size() == 2 && ids[0] == named && ids[1] == prov, "the provisional id resolves to the shared id");
}

static void looks()
{
    cs::Index ix;
    auto look = [&] { return swofty::json::parse(ix.to_json())["careers"].if_array()->front()["look_raw"]; };
    ix.set_look("driver_career:1", 1783u << 16);
    expect(look().is_int() && look().as_int() == 1783, "the driver's look is recorded by its stat id");
    ix.set_look("driver_career:1", 1783u << 16 | 1);
    expect(!look().is_int(), "a look made in the game names no row");
    ix.set_look("driver_career:1", 5u << 16);
    expect(look().as_int() == 5, "a stock look is recorded too");
    ix.set_look("driver_career:1", 0x3fff0000u);
    expect(!look().is_int(), "a driver with no look records none");
}

static std::string why_of(cs::Index &ix, const std::string &career, const std::string &addon)
{
    if (const Value *c = ix.find(career))
        if (const swofty::json::Array *list = (*c)["addons"].if_array())
            for (const Value &a : *list)
                if (a["id"].as_string() == addon)
                    return std::string(a["why"].as_string());
    return "not listed";
}

static void calendar_hash()
{
    namespace ch = career::calendar_hash;
    expect(ch::name_hash("a") == 0xe40c292cu && ch::name_hash("austria") == 0xa342d090u, "the name hash is FNV-1a-32");
    ch::Rows rows{{0, {"austria"}}, {1, {"baku"}}, {2, {"w2"}}, {3, {"w3"}}, {4, {"w4"}}, {5, {"w5"}}};
    const uint32_t austria = ch::name_hash("austria"), gone = ch::name_hash("gone");
    ch::Saved saved{{0, austria}, {1, 11}, {2, 12}, {3, 13}, {4, 14}, {900, gone}, {555, 77}};
    ch::Result r = ch::compare(saved, {austria, 11, 12, 13, 14, gone, 99}, rows);
    expect(r.weekends == 6 && r.equal == 1 && r.differ == 4 && r.no_row == 1 && r.not_saved == 1,
           "the saved numbers of the race weekends are compared with the live rows");
    expect(r.differing.find("stat id 1: saved 0000000b") != std::string::npos && r.differing.find("(w3)") != std::string::npos &&
               r.differing.find("(w4)") == std::string::npos,
           "at most three that differ are shown");
}

static void calendar_needs()
{
    const char *ids = R"({"version":2,"rows":{
        "x.cal/schedule.activities.activity_race_weekend/r1":{"id":200},
        "x.other/schedule.activities.activity_race_weekend/r2":{"id":201},
        "x.track/tracks.Track/delhi":{"id":150},
        "x.cal/schedule.all_track_events.fixed_event/r1":{"id":202}},
        "profiles":{"p":{"rows":{"x.cal/schedule.activities.activity_race_weekend/r1":{"id":210}}}}})";
    cn::Owners rows = *cn::row_owners(ids, "p", cn::ACTIVITY_ROWS);
    expect(rows.size() == 2 && rows.count(210) && rows.count(201) && !rows.count(200),
           "activity owners come from the race weekend rows, with the profile's ids");
    expect(cn::row_owners(ids, "q", cn::ACTIVITY_ROWS)->count(200) == 1, "another profile reads the install's ids");
    expect((*cn::row_owners(ids, "p", cn::TRACK_ROWS))[150] == cn::Owners::mapped_type{{"x.track", {"delhi"}}},
           "a track row names its addon and label");
    expect(!cn::row_owners("not json", "p", cn::ACTIVITY_ROWS) && !cn::row_owners("{}", "p", cn::ACTIVITY_ROWS) &&
               !cn::row_owners("", "p", cn::ACTIVITY_ROWS),
           "a row-ids.json that does not read is not read, so it removes nothing");

    std::set<std::string> out;
    cn::Owners two{{7, {{"a.on", {}}, {"b.off", {}}}}, {8, {{"swofty.core", {}}}}, {9, {{"c.unlisted", {}}}}};
    cn::add_owners(out, two, 7, {"a.on"});
    cn::add_owners(out, two, 8, {"a.on"});
    cn::add_owners(out, two, 9, {"a.on"});
    cn::add_owners(out, two, 10, {"a.on"});
    expect(out == std::set<std::string>{"a.on", "c.unlisted"},
           "of two owners the one that is on counts; the core and unknown ids add nothing");

    cn::Session session = cn::session_of(R"({"profile":"p","addons":[{"id":"a.on"},{"id":"b.off","enabled":false}]})");
    expect(session.profile == "p" && session.active == std::set<std::string>{"a.on"}, "settings.json gives the addons on");

    // Two weekends hold ids that row-ids.json gives an addon the session has off; another addon wrote those ids itself.
    cn::Owners taken{{814, {{"x.off", {"off_melbourne"}}}},
                     {815, {{"x.off", {"off_losail"}}}},
                     {816, {{"x.on", {"on_delhi"}}}},
                     {900, {{"x.on", {"on_monza"}}}}};
    std::map<std::string, int64_t> live{{"their_istanbul", 814}, {"their_portimao", 815}, {"on_delhi", 700}, {"on_monza", 900}};
    auto live_id = [&](const std::string &label) -> std::optional<int64_t> {
        auto it = live.find(label);
        if (it == live.end())
            return std::nullopt;
        return it->second;
    };
    auto named = [&](int64_t id) {
        std::set<std::string> found;
        cn::add_row_owners(found, taken, id, {"x.on", "x.writer"}, live_id);
        return found;
    };
    expect(named(814).empty() && named(815).empty(), "an id another addon took does not name the listed addon that is off");
    live["off_melbourne"] = 814;
    expect(named(814).empty(), "an addon that is off is never named");
    expect(named(816).empty(), "an addon that is on is not named for an id its listed row does not have");
    expect(named(900) == std::set<std::string>{"x.on"}, "the addon that is on and holds the id with its own row is named");

    {
        std::string why(cs::CALENDAR_WHY), track(cs::CALENDAR_TRACK_WHY);
        cs::Index saved;
        saved.load("");
        std::vector<cs::SlotRead> slot(1);
        slot[0].id = 7;
        slot[0].details = true;
        slot[0].date = 100;
        cs::ListContext ctx;
        saved.apply_list(slot, ctx);
        const std::string id = "driver_career:7";
        saved.calendar_needs(id, why, true, {"x.off", "x.on", "x.both"}, {});
        saved.calendar_needs(id, track, true, {"x.both", "x.track"}, {});
        const int64_t at_load = saved.last_played(id);
        expect(at_load == 100, "the slot list gives the career's save date");
        expect(saved.calendar_saved_without(id, at_load, {"x.on"}).empty(), "a save that did not write the slot keeps needs");
        slot[0].date = 200;
        saved.apply_list(slot, ctx);
        expect(saved.calendar_saved_without(id, 0, {"x.on"}).empty(), "with no date at load the needs stay");
        expect(saved.calendar_saved_without(id, at_load, {"x.on"}) == std::vector<std::string>{"x.off"},
               "a career saved without the addon no longer needs it for its race calendar");
        expect(why_of(saved, id, "x.off") == "not listed" && why_of(saved, id, "x.on") == why &&
                   why_of(saved, id, "x.both") == track && why_of(saved, id, "x.track") == track,
               "an addon that was on and a track need stay");
    }

    cs::Index ix;
    ix.load("");
    ix.need("m:1", {"own.car", "", "the career's team, car or driver"});
    ix.need("m:1", {"old.guess", "", "a track its sessions loaded"});
    std::set<std::string> active{"x.cal", "own.car", "old.guess"};
    std::string why(cs::CALENDAR_WHY);
    cs::NeedChange change = ix.calendar_needs("m:1", why, true, {"x.cal", "own.car", "old.guess"}, active);
    expect(change.added == std::vector<std::string>{"old.guess", "x.cal"} && change.removed.empty(),
           "new owners and a guessed need are listed");
    expect(why_of(ix, "m:1", "x.cal") == why && why_of(ix, "m:1", "old.guess") == why &&
               why_of(ix, "m:1", "own.car") == "the career's team, car or driver",
           "a proven reason stays");
    expect(ix.calendar_needs("m:1", why, true, {"x.cal", "old.guess"}, active).added.empty(), "the same calendar adds nothing");
    ix.calendar_needs("m:1", why, true, {}, {"own.car"});
    expect(why_of(ix, "m:1", "x.cal") == why, "with the addon off its entries are gone and the need stays");
    ix.calendar_needs("m:1", why, false, {}, active);
    expect(why_of(ix, "m:1", "x.cal") == why, "a calendar that was not read changes nothing");
    change = ix.calendar_needs("m:1", why, true, {}, active);
    expect(change.removed.size() == 2 && why_of(ix, "m:1", "x.cal") == "not listed" &&
               why_of(ix, "m:1", "own.car") != "not listed",
           "an addon that is on and owns no entry any more is no longer a calendar need");
    ix.need("m:3", {"own.car", "", "the career's team, car or driver"});
    ix.calendar_needs("m:3", why, true, {"own.car"}, active);
    expect(ix.to_json().find("\"calendar\":") != std::string::npos, "a proven need notes that it is a calendar need too");
    ix.calendar_needs("m:3", why, true, {}, active);
    expect(ix.to_json().find("\"calendar\":") == std::string::npos, "the note goes with the calendar entry");
    std::string track(cs::CALENDAR_TRACK_WHY);
    ix.calendar_needs("m:4", track, true, {"x.cal"}, active);
    ix.calendar_needs("m:4", why, true, {"x.cal"}, active);
    change = ix.calendar_needs("m:4", track, true, {}, active);
    expect(change.removed.empty() && why_of(ix, "m:4", "x.cal") == why,
           "a track need that ends leaves the race dates need noted on it");
    expect(ix.calendar_needs("m:4", why, true, {}, active).removed == std::vector<std::string>{"x.cal"},
           "which goes when the dates do");
    ix.calendar_needs("m:2", why, true, {}, active);
    expect(ix.to_json().find("null") == std::string::npos, "a career with no calendar need gets no empty addons field");
}

static void calendar_walk()
{
    std::map<uintptr_t, uint64_t> mem;
    auto read = [&](uintptr_t at, auto &v) {
        auto it = mem.find(at);
        if (it == mem.end())
            return false;
        std::memcpy(&v, &it->second, sizeof v);
        return true;
    };
    // The walk takes nothing below the first 64 KB for a pointer.
    constexpr uintptr_t B = 0x100000;
    constexpr uintptr_t COMPONENT = B + 0x1000, SEASON = B + 0x2000;
    mem[COMPONENT + 0x410] = SEASON, mem[COMPONENT + 0x418] = SEASON + 0x80, mem[COMPONENT + 0x428] = 0;
    mem[SEASON + 0x40] = B + 0x3000, mem[SEASON + 0x48] = B + 0x30c8;
    mem[SEASON + 0x60] = B + 0x4000, mem[SEASON + 0x68] = B + 0x40d8;
    auto calendar = [&](uintptr_t at, uintptr_t slots, uint16_t id, uint8_t type, uintptr_t node) {
        mem[at + 0x50] = slots, mem[at + 0x58] = slots + 0x10;
        mem[slots + 0x8] = node, mem[node + 0x10] = node + 0x100;
        mem[node + 0x100 + 0x10] = type, mem[node + 0x100 + 0x8] = id;
    };
    calendar(B + 0x3000, B + 0x5000, 201, 0x0a, B + 0x6000);
    calendar(B + 0x4000, B + 0x7000, 210, 0x0a, B + 0x8000);
    auto ids = [&] { return cn::weekend_ids(COMPONENT, read); };
    auto whole = [&] { expect(ids() == std::set<uint16_t>{201, 210}, "driver and team calendars give their weekends"); };
    whole();
    mem[B + 0x8000 + 0x10] = B + 0x9000;
    expect(!ids(), "a Def that does not read gives no calendar at all, not the rest of it");
    mem[B + 0x8000 + 0x10] = B + 0x8100;
    whole();
    mem[B + 0x8000 + 0x10] = 0x643b08b6, mem[0x643b08b6 + 0x10] = 0x0a, mem[0x643b08b6 + 0x8] = 7;
    expect(!ids(), "nor does a misaligned one that reads");
    mem[B + 0x8000 + 0x10] = B + 0x8100;
    whole();
    mem[SEASON + 0x68] = B + 0x40d9;
    expect(!ids(), "nor does a list that is not whole records");
    mem[SEASON + 0x68] = B + 0x40d8;
    whole();
    mem[B + 0x8100 + 0x10] = 0x0c;
    expect(ids() == std::set<uint16_t>{201}, "a season break is not a race date");
    expect(cn::weekend_ids(0, read) == std::set<uint16_t>{}, "no schedule component, nothing");
    expect(cn::may_remove(10, 10) && cn::may_remove(11, 10), "a calendar with a weekend for every round may end a need");
    expect(!cn::may_remove(9, 10) && !cn::may_remove(1, 0), "a partly built one, or unknown rounds, may only add");
}

static void sponsor_list()
{
    cs::Index ix;
    auto held = [&] { return swofty::json::dump((*ix.find("m:1"))["sponsors"]); };
    ix.sponsors("m:1", {"stock", "acme"}, {"stock", "acme"});
    expect(held() == R"(["acme","stock"])", "the team's sponsors are listed");
    ix.sponsors("m:1", {"stock"}, {"stock"});
    expect(held() == R"(["acme","stock"])", "one the game no longer defines stays: it drops the record while loading");
    ix.sponsors("m:1", {"stock"}, {"stock", "acme"});
    expect(held() == R"(["stock"])", "one it defines and the team lacks goes");
}

static void sponsor_walk()
{
    namespace sc = career::sponsor_codes;
    std::map<uintptr_t, uint8_t> mem;
    auto put = [&](uintptr_t at, const auto &v) {
        const uint8_t *p = reinterpret_cast<const uint8_t *>(&v);
        for (size_t i = 0; i < sizeof v; ++i)
            mem[at + i] = p[i];
    };
    auto text = [&](uintptr_t at, const std::string &s) {
        for (size_t i = 0; i <= s.size(); ++i)
            mem[at + i] = uint8_t(s.c_str()[i]);
    };
    int reads = 0, fail_at = 0;
    auto read = [&](uintptr_t at, auto &v) {
        if (++reads == fail_at)
            return false;
        uint8_t *p = reinterpret_cast<uint8_t *>(&v);
        for (size_t i = 0; i < sizeof v; ++i) {
            auto it = mem.find(at + i);
            if (it == mem.end())
                return false;
            p[i] = it->second;
        }
        return true;
    };
    constexpr uintptr_t B = 0x100000, ENTITY = B, COMPONENT = B + 0x1000, ENTRANT = B + 0x2000, DEFS = B + 0x3000,
                        DEF = B + 0x4000, TEAM = B + 0x5000, RECORD = B + 0x6000, NAME = B + 0x7000, OTHER = B + 0x7100;
    const sc::Entrants layout{0x10, 0x18, 0x20, 0x4, 0x8};
    const uint32_t mine = 476u << 16 | 1, human = sc::HUMAN_FLAG, computer = 0;
    put(ENTITY + 0x10, uint64_t(ENTRANT)), put(ENTITY + 0x18, uint64_t(ENTRANT + 0x40));
    put(ENTRANT + 0x4, computer), put(ENTRANT + 0x24, human), put(ENTRANT + 0x28, mine);
    put(COMPONENT + sc::DEFS, uint64_t(DEFS)), put(COMPONENT + sc::DEFS + 8, uint64_t(DEFS + 16));
    put(DEFS, uint64_t(DEF)), put(DEFS + 8, uint64_t(DEF + 0x100));
    put(DEF + sc::DEF_CODE, uint64_t(NAME)), put(DEF + 0x100 + sc::DEF_CODE, uint64_t(OTHER));
    text(NAME, "acme"), text(OTHER, "stock");
    put(COMPONENT + sc::TEAMS, uint64_t(TEAM)), put(COMPONENT + sc::TEAMS + 8, uint64_t(TEAM + sc::TEAM_SIZE));
    put(TEAM + sc::TEAM_KEY, mine);
    put(TEAM + sc::RECORDS, uint64_t(RECORD)), put(TEAM + sc::RECORDS + 8, uint64_t(RECORD + sc::RECORD_SIZE));
    put(RECORD + sc::RECORD_CODE, uint64_t(NAME));

    sc::Codes codes;
    auto walk = [&] {
        reads = 0;
        return sc::walk(ENTITY, COMPONENT, layout, read, codes);
    };
    expect(!walk() && codes.recorded == std::vector<std::string>{"acme"} &&
               codes.defined == std::vector<std::string>({"acme", "stock"}),
           "the player's sponsor codes and every defined one");
    const int total = reads;
    bool all = true;
    for (fail_at = 1; fail_at <= total; ++fail_at)
        all = all && walk() && codes.recorded.empty() && codes.defined.empty();
    fail_at = 0;
    expect(all, "a read that fails anywhere gives up the whole walk");
    mem.erase(NAME + 4);
    expect(walk() && codes.defined.empty(), "a code whose terminator does not read is not taken cut off");
    text(NAME, std::string(sc::MAX_CODE, 'a'));
    expect(walk() && codes.defined.empty(), "nor is one with no terminator in reach");
    text(NAME, "acme");
    expect(!walk(), "and it reads again");
    expect(sc::walk(ENTITY, 0, layout, read, codes) != nullptr, "a career without the component says nothing");
}

static void look_walk()
{
    std::map<uintptr_t, uint64_t> mem;
    auto read = [&](uintptr_t at, auto &v) {
        auto it = mem.find(at);
        if (it == mem.end())
            return false;
        std::memcpy(&v, &it->second, sizeof v);
        return true;
    };
    auto in_image = [](uintptr_t p) { return p >= 0x140000000 && p < 0x150000000; };
    const career::look::Layout L{0x10, 0x20, 0x30, 0x40, 0x50, 0x58, 0x4, 0x8, 0x20, 4, 1};
    constexpr uintptr_t SLOT = 0x200000, MANAGER = 0x210000, CONTEXT = 0x220000, HOLDER = 0x230000, ENTITY = 0x240000,
                        RECORDS = 0x250000;
    mem[SLOT] = MANAGER, mem[MANAGER + 0x10] = CONTEXT, mem[CONTEXT + 0x20] = HOLDER, mem[HOLDER + 0x30] = ENTITY;
    mem[ENTITY] = 0x140001000, mem[ENTITY + 0x40] = 0x140002000;
    mem[ENTITY + 0x50] = RECORDS, mem[ENTITY + 0x58] = RECORDS + 0x40;
    mem[RECORDS + 0x4] = 0, mem[RECORDS + 0x24] = 1, mem[RECORDS + 0x28] = 0x00070000;
    uint32_t look = 5;
    auto walk = [&] { return career::look::human_look(SLOT, L, read, in_image, look); };
    expect(walk() && look == 0x00070000, "the human driver's look is read");
    look = 5;
    mem.erase(RECORDS + 0x4);
    expect(!walk() && look == 5, "an entrant that does not read gives no look, and the last one stays");
    mem[RECORDS + 0x4] = 0;
    mem[HOLDER + 0x30] = ENTITY + 6;
    expect(!walk(), "nor does a misaligned championship");
    mem[HOLDER + 0x30] = ENTITY;
    mem[ENTITY] = 0x643b08b0;
    expect(!walk(), "nor one that is not a game object");
    mem[ENTITY] = 0x140001000;
    mem[ENTITY + 0x58] = RECORDS + 0x48;
    expect(!walk(), "nor a list that is not whole records");
    mem[ENTITY + 0x58] = RECORDS + 0x40;
    mem[RECORDS + 0x4] = 1, mem[RECORDS + 0x8] = 0x00080000;
    expect(!walk(), "nor two human drivers");
}

// The crash of report 11440 was a calendar read on a save worker. The handler needs the game to run, so this reads its
// source.
static void saving_reads_no_calendar()
{
    std::ifstream file("../src/core/career/career_saves.cpp");
    std::string source{std::istreambuf_iterator<char>(file), {}};
    auto body = [&](const char *head) {
        size_t from = source.find(head);
        return from == std::string::npos ? std::string() : source.substr(from, source.find("\n}\n", from) - from);
    };
    expect(!source.empty(), "career_saves.cpp is there to read");
    std::string saving = body("void career_saves_saving()"), loaded = body("int on_loaded(");
    expect(body("void note_slot_weekends(").find("|| host_row_ids())") != std::string::npos,
           "slot dates are not counted with a room host's row ids");
    expect(loaded.find("calendar_owners()") != std::string::npos, "a career's calendar is read when it loads");
    expect(!saving.empty() && saving.find("calendar_") == std::string::npos, "and not while it saves");
    std::string sponsors = body("bool loaded_sponsors(");
    expect(loaded.find("loaded_sponsors(codes)") != std::string::npos &&
               loaded.find("index_.sponsors(current_id, codes.recorded, codes.defined)") != std::string::npos,
           "a career's sponsors are read and listed when it loads");
    expect(saving.find("sponsor") == std::string::npos, "and not while it saves");
    expect(sponsors.find("runtime::guarded_copy") != std::string::npos && sponsors.find("mem::read") == std::string::npos,
           "they are read with guarded copies");
}

static void file_key(std::vector<uint8_t> &out, const std::string &key)
{
    out.push_back(uint8_t(key.size()));
    out.insert(out.end(), key.begin(), key.end());
    for (char c : std::string("pbag"))
        out.push_back(uint8_t(c));
}

static std::vector<uint8_t> file_bag(const std::vector<std::pair<std::string, std::vector<uint8_t>>> &children)
{
    std::vector<uint8_t> out(16, 0);
    out[0] = 1;
    out[8] = uint8_t(children.size());
    for (const auto &[name, body] : children) {
        file_key(out, name);
        out.insert(out.end(), body.begin(), body.end());
    }
    return out;
}

static std::vector<uint8_t> save_file(const std::vector<std::string> &containers)
{
    std::vector<std::pair<std::string, std::vector<uint8_t>>> children;
    for (const std::string &name : containers)
        children.push_back({name, file_bag({})});
    return file_bag({{"containers", file_bag(children)}});
}

struct Session {
    cs::Index index;
    career::save_splice::Store store;
    career::save_splice::ProfileRoot root;

    cs::ListResult load(const std::vector<uint8_t> &file, const std::vector<cs::SlotRead> &slots,
                        const std::vector<uint8_t> &kept = {})
    {
        const auto read = [&](std::vector<uint8_t> &bytes) {
            bytes = file;
            return true;
        };
        if (root.at_load(0x7ff6a0001020, true, read) != career::save_splice::Load::profile)
            return {};
        store.begin_load();
        if (!kept.empty())
            store.add("gm_driver_career_c24", kept);
        return index.apply_list(slots, ctx("s1", true));
    }
};

static void mid_session_loads()
{
    const std::vector<uint8_t> profile = save_file({"gm_driver_career", "options_options", "gm_my_team"});
    const std::vector<uint8_t> mid_session = save_file({"gm_driver_career", "gm_my_team"});
    const std::vector<cs::SlotRead> both = {slot(1, 0xa1), slot(2, 0xb2)};
    const std::vector<uint8_t> kept(100, 7);

    Session s;
    s.load(profile, both, kept);
    const std::string before = s.index.to_json();
    cs::ListResult r = s.load(mid_session, {});
    expect(r.missing.empty() && r.deleted.empty() && !r.changed, "a mid-session load marks no career missing or deleted");
    expect(s.index.to_json() == before, "and leaves the career list as the profile load left it");
    expect(s.store.size() == 1 && s.store.total() == kept.size(), "and keeps the profile's kept containers");
    expect(career::save_splice::pick(s.store.kept(), {"gm_driver_career", "options_options"}).size() == 1,
           "a profile save after it writes them back");
    r = s.index.apply_list(both, ctx("s1", false));
    expect(r.missing.empty() && r.deleted.empty(), "and lists every career again");

    r = s.load(profile, {slot(1, 0xa1)});
    expect(r.deleted.size() == 1 && r.missing.empty(), "a profile load with one career gone still marks it");

    Session later;
    later.index.load(before);
    r = later.index.apply_list({slot(1, 0xa1)}, ctx("s2", true));
    expect(r.missing.size() == 1, "a later session's profile load with one career gone marks it missing");

    Session none;
    none.index.load(before);
    r = none.load(profile, {});
    expect(r.missing.size() + r.deleted.size() == 2, "a profile load with no careers marks every one");

    const std::vector<uint8_t> no_containers = file_bag({});
    expect(!career::save_splice::other_saves_file(no_containers.data(), no_containers.size()),
           "a file without a containers bag counts as the profile");
    expect(!career::save_splice::other_saves_file(mid_session.data(), mid_session.size() - 1),
           "and so does one that does not read whole");
}

static void slot_weekends()
{
    namespace sw = career::slot_weekends;
    namespace ch = career::calendar_hash;
    using Bytes = std::vector<uint8_t>;
    auto put = [](Bytes &b, uint64_t v, int n) {
        for (int i = 0; i < n; i++)
            b.push_back(uint8_t(v >> (8 * i)));
    };
    auto value = [&](const char (&type)[5], uint64_t v, int n) {
        Bytes b;
        put(b, career::bag_scan::fourcc(type), 4);
        put(b, v, n);
        return b;
    };
    auto body = [&](const std::vector<std::pair<std::string, Bytes>> &entries) {
        Bytes b;
        put(b, 1, 8);
        put(b, entries.size(), 8);
        for (const auto &[key, typed] : entries) {
            b.push_back(uint8_t(key.size()));
            b.insert(b.end(), key.begin(), key.end());
            b.insert(b.end(), typed.begin(), typed.end());
        }
        return b;
    };
    auto bag = [&](const std::vector<std::pair<std::string, Bytes>> &entries) {
        Bytes b;
        put(b, career::bag_scan::PBAG, 4);
        Bytes inner = body(entries);
        b.insert(b.end(), inner.begin(), inner.end());
        return b;
    };
    auto list = [&](const std::vector<Bytes> &items) {
        Bytes b;
        put(b, career::bag_scan::fourcc("plst"), 4);
        put(b, 1, 8);
        put(b, items.size(), 8);
        for (const Bytes &item : items)
            b.insert(b.end(), item.begin(), item.end());
        return b;
    };
    auto activity = [&](uint16_t stat, const char *label) {
        return bag({{"stat", value("ui16", stat, 2)}, {"number", value("ui32", ch::name_hash(label), 4)}});
    };

    const ch::Rows rows{{0, {"austria"}}, {6, {"melbourne"}}};
    const sw::Keys keys = sw::keys_of(rows);
    const Bytes driver = list({activity(0, "austria"), activity(6, "melbourne"), activity(90, "filming_day")});
    const Bytes data = body({{"drivers", list({bag({{"a", driver}}), bag({{"a", driver}})})},
                             {"track", value("ui32", ch::name_hash("austria"), 4)},
                             {"apart", bag({{"stat", value("ui16", 6, 2)}})},
                             {"other", activity(6, "austria")}});
    expect(sw::count(data.data(), data.size(), keys) == std::optional<size_t>(2),
           "slot data: each race weekend once, a lone hash, stat id or wrong pair is none");
    expect(sw::count(data.data(), data.size() - 1, keys) == std::nullopt, "slot data: a cut bag is not read");
    const Bytes none = body({{"drivers", list({})}});
    expect(sw::count(none.data(), none.size(), keys) == std::optional<size_t>(0), "slot data: none");

    sw::Counts counts;
    expect(counts.of("k", data.data(), data.size(), keys) == std::optional<size_t>(2) && counts.walked == 1,
           "counts: first read");
    expect(counts.of("k", data.data(), data.size(), keys) == std::optional<size_t>(2) && counts.walked == 1,
           "counts: the same bytes are not walked again");
    Bytes other = data;
    other.back() ^= 1;
    counts.of("k", other.data(), other.size(), keys);
    expect(counts.walked == 2, "counts: changed bytes of the same size are walked");
    expect(counts.of("k", other.data(), other.size(), sw::Keys{}) == std::optional<size_t>(0) && counts.walked == 3,
           "counts: other rows are walked");

    bool said_time = false;
    expect(sw::say_time(1, said_time) && !sw::say_time(19, said_time) && sw::say_time(21, said_time),
           "count time: once, then only when slow");

    sw::Tracker t;
    auto said = [](const std::vector<std::string> &lines, const char *what) {
        for (const std::string &l : lines)
            if (l.find(what) != std::string::npos)
                return true;
        return false;
    };
    auto lines = t.note({{"k", "slot one", 17}, {"e", "slot two", 0}}, true);
    expect(lines.size() == 2 && said(lines, "slot one: 17 race weekend(s) in its save data at profile load"),
           "dates log: every slot at the first load");
    expect(t.note({{"k", "slot one", 17}, {"e", "slot two", 0}}, false).empty(), "dates log: nothing changed, nothing said");
    lines = t.note({{"k", "slot one", 0}, {"e", "slot two", 0}}, false);
    expect(lines.size() == 2 && said(lines, sw::LOST) && said(lines, "it had 17 at the profile load"),
           "dates log: a save that loses them all warns");
    expect(t.note({{"k", "slot one", 0}}, false).empty(), "dates log: one warning");
    lines = t.note({{"k", "slot one", 0}, {"e", "slot two", 0}}, true);
    expect(lines.size() == 2 && !said(lines, sw::LOST), "dates log: a load that reads none says so, with no warning");
    expect(!said(t.note({{"k", "slot one", 0}}, false), sw::LOST), "dates log: none at the load, no warning");
    lines = t.note({{"n", "slot new", 5}}, false);
    expect(lines.size() == 1 && !said(lines, sw::LOST), "dates log: a career made in this session");
    expect(said(t.note({{"n", "slot new", 0}}, false), sw::LOST), "dates log: its dates lost later warn too");
    expect(said(t.note({{"u", "slot odd", std::nullopt}}, true), "did not read"), "dates log: unread data is said");
    expect(!said(t.note({{"u", "slot odd", 0}}, false), sw::LOST), "dates log: unread at load is no count");
}

int main()
{
    index_model();
    grid_drivers();
    missing_and_back();
    slot_list();
    online_careers();
    looks();
    saves_keep_their_title();
    data_files();
    sdk_over_fake();
    calendar_hash();
    slot_weekends();
    calendar_needs();
    calendar_walk();
    look_walk();
    saving_reads_no_calendar();
    sponsor_list();
    sponsor_walk();
    mid_session_loads();
    printf("career saves: %d failed\n", fails);
    return fails ? 1 : 0;
}
