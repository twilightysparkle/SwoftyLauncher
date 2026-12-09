// Host unit test for the stat ids a database row holds: a kept id that a row of the loaded database holds moves to a
// free id (ids::Store::recheck_kept and settle_ids), the box world pools take the ids under the highest, and the
// pool scan names a stat id that two rows hold.
#include "core/apply/content/boot.hpp"
#include "core/apply/content/boot_ahead.hpp"
#include "core/apply/ids.hpp"

#include <cstdio>
#include <map>

using namespace swofty_core;
namespace content = apply::content;
namespace ids = apply::ids;
namespace bw = apply::content::box_world;

static int failures = 0;

static void check(bool ok, const std::string &what)
{
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what.c_str());
    failures += !ok;
}

static const char *DAY = "2026-12-09";

using Row = std::map<std::string, std::string>;

struct Db {
    std::map<std::string, std::string> keys;

    void rows(const std::string &table, const std::string &row, const std::vector<Row> &rows)
    {
        keys[table + "._" + row + "_instancecount_"] = std::to_string(rows.size());
        for (std::size_t i = 0; i < rows.size(); i++)
            for (auto &[f, v] : rows[i])
                keys[table + "." + row + "_" + std::to_string(i) + "." + f] = v;
    }

    std::map<std::string, content::PoolScan> scan() const
    {
        auto text = [this](const std::string &path) -> std::optional<std::string> {
            auto it = keys.find(path);
            return it == keys.end() ? std::nullopt : std::optional<std::string>(it->second);
        };
        std::map<std::string, content::PoolScan> out;
        for (auto &s : content::scan_pools(text))
            out[s.registry] = s;
        return out;
    }
};

static Row season(const char *label, int id) { return {{"_metadata_", label}, {"statId", std::to_string(id)}}; }

static Row layer(const char *label, int id, const char *modes, const char *seasons)
{
    return {{"_metadata_", label}, {"statId", std::to_string(id)}, {"game_setup_modes", modes}, {"seasons", seasons}};
}

static Db profile_db()
{
    Db d;
    d.rows("game_setup.seasons", "season",
           {season("season_2023", 5), season("season_2024", 6), season("season_2025", 7), season("season_2026", 8),
            season("sw_2011", 16), season("sw12", 15), season("sw_2010", 24), season("sw_2009", 25), season("sw_2008", 26)});
    d.rows("track_data.track_layers", "TrackLayer",
           {layer("f1", 0, "f1", "season_2025"), layer("f1_26", 11, "f1_26", "season_2026"),
            layer("myteam_26", 12, "", "season_2026"), layer("f2_26", 13, "f2", "season_2026"),
            layer("sw09_world", 25, "swofty_f1", "sw_2009"), layer("sw12_world", 15, "swofty_f1", "sw_2012"),
            layer("f1_swp", 15, "f1_swp", "sw_2012")});
    d.rows("game_setup.branding", "game_setup_branding",
           {{{"_metadata_", "f1"}, {"stat_id", "0"}},
            {{"_metadata_", "f1_26"}, {"stat_id", "10"}},
            {{"_metadata_", "f2_26"}, {"stat_id", "12"}}});
    return d;
}

static void pools_take_the_gaps()
{
    auto scans = profile_db().scan();
    auto &seasons = scans[bw::SEASON_IDS];
    check(content::pool_text(seasons).find("9-14, 17-23, 27-31") != std::string::npos,
          "the season pool holds the ids under the highest: " + content::pool_text(seasons));
    check(!seasons.holes.empty() && seasons.holes.front().first == bw::SEASON_POOL_FIRST,
          "and starts above the stock database's highest season");
    auto &layers = scans[bw::LAYER_IDS];
    check(!layers.holes.empty() && layers.holes.front().first == bw::LAYER_POOL_FIRST && layers.holes.front().second == 14,
          "the layer pool starts above stock layer 13 and leaves 15 and 25 out");
    check(layers.holes.back().second == bw::LAYER_ID_MAX, "and runs to the ceiling");
    auto &branding = scans[bw::BRANDING_IDS];
    check(!branding.holes.empty() && branding.holes.front().first == bw::BRANDING_POOL_FIRST,
          "the branding pool starts above stock branding 12");
}

static Row scenario(const char *label, int id) { return {{"_metadata_", label}, {"statId", std::to_string(id)}}; }

static bool reaches_status(const std::string &line) { return line.rfind(content::CLASH_PREFIX, 0) == 0; }

static void duplicates_are_named()
{
    auto scans = profile_db().scan();
    auto &layers = scans[bw::LAYER_IDS];
    check(layers.duplicates.size() == 1 && layers.duplicates[0].id == 15, "the layer table holds stat id 15 twice");
    check(layers.duplicates[0].shared.empty(), "two modes that differ share nothing");
    std::string line = content::duplicate_line(layers, layers.duplicates[0]);
    check(line == "stat-id twin: table track_data.track_layers holds stat id 15 twice (rows sw12_world, f1_swp); no mode and "
                  "season finds both, so nothing is doubled",
          "layers on one id in different modes and seasons (2012 + Progressive) get the calm twin line: " + line);
    check(!reaches_status(line) && line.find("clash") == std::string::npos, "and it never reaches the status");

    Db same = profile_db();
    same.rows("game_setup.seasons", "season", {season("sw09_season", 25), season("box_season", 25), season("other", 9)});
    same.rows("game_setup.game_setup_modes", "game_setup_mode",
              {{{"_metadata_", "f1"}, {"stat_id", "0"}}, {{"_metadata_", "swofty_f1"}, {"stat_id", "20"}}});
    same.rows("track_data.track_layers", "TrackLayer",
              {layer("sw09_world", 25, "swofty_f1", "sw09_season"), layer("box_world", 25, "swofty_f1", "box_season")});
    auto again_scans = same.scan();
    auto &again = again_scans[bw::LAYER_IDS];
    check(again.duplicates.size() == 1 && again.duplicates[0].shared == "mode id 20 (swofty_f1) and season id 25 (sw09_season)",
          "two layers whose seasons are different labels with the same stat id share the season bit: " +
              (again.duplicates.empty() ? std::string() : again.duplicates[0].shared));
    check(again_scans[bw::SEASON_IDS].duplicates.size() == 1, "and the season table's own twin is named too");
    check(reaches_status(content::duplicate_line(again, again.duplicates[0])) &&
              content::duplicate_line(again, again.duplicates[0]).find("both answer") != std::string::npos,
          "a layer pair that shares a query is a clash line with the status");
    auto &season_dup = again_scans[bw::SEASON_IDS];
    check(!season_dup.duplicates.empty() && reaches_status(content::duplicate_line(season_dup, season_dup.duplicates[0])),
          "a season duplicate is a clash line with the status");
    Db scen = profile_db();
    scen.rows("game_setup.scenarios", "scenario", {scenario("a", 20), scenario("b", 20)});
    auto scen_scans = scen.scan();
    check(!scen_scans[content::SCENARIO_IDS].duplicates.empty() &&
              reaches_status(
                  content::duplicate_line(scen_scans[content::SCENARIO_IDS], scen_scans[content::SCENARIO_IDS].duplicates[0])),
          "a duplicate in another table is a clash line with the status");
    Db wrong_field = same;
    for (auto it = wrong_field.keys.begin(); it != wrong_field.keys.end();)
        it = it->first.rfind("game_setup.game_setup_modes.", 0) == 0 ? wrong_field.keys.erase(it) : std::next(it);
    wrong_field.rows("game_setup.game_setup_modes", "game_setup_mode", {{{"_metadata_", "swofty_f1"}, {"statId", "20"}}});
    check(wrong_field.scan()[bw::LAYER_IDS].duplicates[0].shared.empty(),
          "a mode row keyed statId is not read: the baseline database's mode rows use stat_id (f1_26 is 13)");
    Db apart = same;
    apart.rows("track_data.track_layers", "TrackLayer",
               {layer("sw09_world", 25, "swofty_f1", "sw09_season"), layer("box_world", 25, "swofty_f1", "other")});
    auto apart_scans = apart.scan();
    check(apart_scans[bw::LAYER_IDS].duplicates.size() == 1 && apart_scans[bw::LAYER_IDS].duplicates[0].shared.empty(),
          "layers on different season ids share no query");
    check(content::duplicate_line(again, again.duplicates[0]).find("that world is doubled") != std::string::npos,
          "and the line says so, with the ids: " + content::duplicate_line(again, again.duplicates[0]));
    check(scans[bw::SEASON_IDS].duplicates.empty(), "a table with no repeated id says nothing");
}

static void the_games_own_twin_is_not_a_clash()
{
    Db db = profile_db();
    db.rows("game_setup.scenarios", "scenario", {scenario("f1", 0), scenario("f1_world", 14), scenario("f1a_mp", 14)});
    check(db.scan()[content::SCENARIO_IDS].duplicates.empty(), "the stock f1_world and f1a_mp twin on id 14 is no duplicate");
    Db reversed = profile_db();
    reversed.rows("game_setup.scenarios", "scenario", {scenario("f1a_mp", 14), scenario("f1_world", 14)});
    check(reversed.scan()[content::SCENARIO_IDS].duplicates.empty(), "in either order");
    Db third = profile_db();
    third.rows("game_setup.scenarios", "scenario", {scenario("f1_world", 14), scenario("f1a_mp", 14), scenario("sw_extra", 14)});
    auto scans = third.scan();
    auto &dups = scans[content::SCENARIO_IDS].duplicates;
    check(dups.size() == 1 && dups[0].id == 14 && dups[0].second == "sw_extra", "a third row on id 14 still reports");
    Db other = profile_db();
    other.rows("game_setup.scenarios", "scenario", {scenario("f1_world", 14), scenario("sw_extra", 14)});
    check(other.scan()[content::SCENARIO_IDS].duplicates.size() == 1, "one twin label with a stranger still reports");
    Db layers = profile_db();
    check(layers.scan()[bw::LAYER_IDS].duplicates.size() == 1, "the layer and season cases are unchanged");
}

static ids::Store kept_store(const std::map<std::string, std::map<std::string, int64_t>> &kept)
{
    ids::Store s;
    std::string json = R"({"version":1,"ids":{)";
    bool first_reg = true;
    for (auto &[reg, recs] : kept) {
        json += std::string(first_reg ? "" : ",") + "\"" + reg + "\":{";
        first_reg = false;
        bool first = true;
        for (auto &[rec, id] : recs) {
            json +=
                std::string(first ? "" : ",") + "\"" + rec + "\":{\"id\":" + std::to_string(id) + ",\"since\":\"2026-12-06\"}";
            first = false;
        }
        json += "}";
    }
    json += "}}";
    s.load(json);
    return s;
}

static void define(ids::Store &s, const std::map<std::string, content::PoolScan> &scans)
{
    for (auto &[reg, scan] : scans) {
        ids::Pool pool;
        if (!scan.holes.empty())
            pool.ranges = scan.holes;
        else if (scan.lo <= scan.hi)
            pool.ranges.push_back({scan.lo, scan.hi});
        for (auto &spec : content::POOLS)
            if (reg == spec.registry)
                pool.cap = spec.cap;
        s.define_pool(reg, pool);
        s.hold(reg, scan.used);
    }
}

static void kept_ids_the_database_holds_move()
{
    auto scans = profile_db().scan();
    ids::Store s =
        kept_store({{bw::SEASON_IDS, {{"swofty.a/sw_2010_tt", 25}, {"swofty.a/sw_2011_tt", 26}, {"swofty.a/sw_2014", 17}}},
                    {bw::LAYER_IDS, {{"swofty.a/sw_2010_tt", 25}, {"swofty.a/sw_2011_tt", 27}}}});
    define(s, scans);
    auto lines = s.recheck_kept(bw::SEASON_IDS, "", DAY);
    check(lines.size() == 2, "two kept season ids are held by database rows");
    check(s.get(bw::SEASON_IDS, "swofty.a/sw_2010_tt").id == 9 && s.get(bw::SEASON_IDS, "swofty.a/sw_2011_tt").id == 10,
          "and move to the lowest free ids");
    check(s.get(bw::SEASON_IDS, "swofty.a/sw_2014").id == 17, "a kept id no row holds stays");
    bool named = false;
    for (auto &l : lines)
        named |= l.find("swofty.a/sw_2010_tt") != std::string::npos &&
                 l.find("stat id 25 is held by sw_2009") != std::string::npos && l.find("uses 9") != std::string::npos;
    check(named, "one line names the record, the old id, the holding row and the new id: " + lines.front());
    check(s.recheck_kept(bw::SEASON_IDS, "", DAY).empty(), "a second pass moves nothing");
    auto layer_lines = s.recheck_kept(bw::LAYER_IDS, "", DAY);
    check(layer_lines.size() == 1 && s.get(bw::LAYER_IDS, "swofty.a/sw_2010_tt").id == 14 &&
              s.get(bw::LAYER_IDS, "swofty.a/sw_2011_tt").id == 27,
          "the layer kept on 25 moves to 14 and 27 stays");
    check(s.dirty(), "the store is written back");
}

static void careers_keep_their_ids_off_the_free_list()
{
    auto scans = profile_db().scan();
    ids::Store s;
    s.load(R"({"version":1,"ids":{"content.package.season":{"a/box":{"id":25}}},
        "careers":{"c1":{"content.package.season":{"a/box":25,"other/x":9,"other/y":10}}}})");
    define(s, scans);
    auto lines = s.recheck_kept(bw::SEASON_IDS, "", DAY);
    check(lines.size() == 1 && s.get(bw::SEASON_IDS, "a/box").id == 11, "a career's ids are not handed to the moved record");
}

static void no_free_id_keeps_the_id_and_says_so()
{
    Db d = profile_db();
    std::vector<Row> many;
    for (int i = 0; i <= 31; i++)
        if (i != 25)
            many.push_back(season(("s" + std::to_string(i)).c_str(), i));
    d.rows("game_setup.seasons", "season", many);
    auto scans = d.scan();
    ids::Store s = kept_store({{bw::SEASON_IDS, {{"a/box", 25}}}});
    define(s, scans);
    d.rows("game_setup.seasons", "season", {season("sw_2009", 25)});
    s.hold(bw::SEASON_IDS, {{25, "sw_2009"}});
    auto lines = s.recheck_kept(bw::SEASON_IDS, "", DAY);
    check(lines.size() == 1 && lines[0].find("no free id") != std::string::npos && s.get(bw::SEASON_IDS, "a/box").id == 25,
          "with no free id the record keeps its id and the line says so: " + (lines.empty() ? std::string() : lines[0]));
}

static void host_list_and_other_records_only()
{
    auto scans = profile_db().scan();
    ids::Store s = kept_store({{"content.package", {{"swofty.core/swofty_virtual_list", 40}, {"swofty.a/sw_2009", 41}}}});
    define(s, scans);
    s.hold("content.package", {{40, "some_list"}});
    auto lines = s.recheck_kept("content.package", "swofty.core/", DAY);
    check(lines.size() == 1 && s.get("content.package", "swofty.a/sw_2009").id == 41,
          "only the host list moves among the content.package ids; the others are rechecked by label");
}

static void two_boxes_do_not_share_a_new_id()
{
    auto scans = profile_db().scan();
    ids::Store s = kept_store({{bw::SEASON_IDS, {{"a/one", 25}, {"b/two", 26}, {"c/three", 25 + 100}}}});
    define(s, scans);
    s.recheck_kept(bw::SEASON_IDS, "", DAY);
    int64_t one = s.get(bw::SEASON_IDS, "a/one").id, two = s.get(bw::SEASON_IDS, "b/two").id;
    check(one >= 0 && two >= 0 && one != two,
          "two boxes that both move get different ids: " + std::to_string(one) + ", " + std::to_string(two));
}

static void the_swofty_pc_layout()
{
    Db d;
    d.rows("game_setup.seasons", "season",
           {season("season_2023", 5), season("season_2024", 6), season("season_2025", 7), season("season_2026", 8),
            season("sw_2011", 16), season("sw_2012", 15), season("sw_2010", 24), season("sw_2009", 25), season("sw_2008", 26)});
    d.rows("track_data.track_layers", "TrackLayer",
           {layer("f1", 0, "f1", "season_2025"), layer("f2_26", 13, "f2", "season_2026"),
            layer("sw12_world", 15, "swofty_f1", "sw_2012"), layer("f1_swp", 15, "f1_swp", "sw_2012"),
            layer("sw11_world", 16, "swofty_f1", "sw_2011"), layer("sw10_world", 24, "swofty_f1", "sw_2010"),
            layer("sw09_world", 25, "swofty_f1", "sw_2009"), layer("sw08_world", 26, "swofty_f1", "sw_2008")});
    auto scans = d.scan();
    const std::map<std::string, int64_t> boxes = {
        {"swofty.swofty-seasons-2016/sw_2016", 25},    {"swofty.swofty-seasons-2014/sw_2014", 26},
        {"swofty.swofty-seasons-2013/sw_2013", 27},    {"swofty.swofty-seasons-2012/sw_2012_tt", 28},
        {"swofty.swofty-seasons-2011/sw_2011_tt", 29}, {"swofty.swofty-seasons-2010/sw_2010_tt", 30},
        {"swofty.swofty-seasons-2008/sw_2008_tt", 31}};
    ids::Store s = kept_store({{bw::SEASON_IDS, boxes}, {bw::LAYER_IDS, boxes}});
    std::string careers = R"({"version":1,"ids":{},"careers":{"dc":{"content.package.season":{)";
    std::string layers = R"("content.package.layer":{)";
    bool first = true;
    for (auto &[record, id] : boxes) {
        careers += std::string(first ? "" : ",") + "\"" + record + "\":" + std::to_string(id);
        layers += std::string(first ? "" : ",") + "\"" + record + "\":" + std::to_string(id);
        first = false;
    }
    std::string text = careers + "}," + layers + "}}}}";
    ids::Store with_careers;
    std::string ids_part = R"({"version":1,"ids":{"content.package.season":{)";
    std::string ids_layers = R"("content.package.layer":{)";
    first = true;
    for (auto &[record, id] : boxes) {
        ids_part += std::string(first ? "" : ",") + "\"" + record + "\":" + std::to_string(id);
        ids_layers += std::string(first ? "" : ",") + "\"" + record + "\":" + std::to_string(id);
        first = false;
    }
    text = ids_part + "}," + ids_layers + "}}," + text.substr(text.find("\"careers\""));
    with_careers.load(text);
    define(with_careers, scans);
    auto season_lines = with_careers.recheck_kept(bw::SEASON_IDS, "", DAY);
    auto layer_lines = with_careers.recheck_kept(bw::LAYER_IDS, "", DAY);
    check(season_lines.size() == 2 && layer_lines.size() == 2,
          "the 2016 box (25) and the 2014 box (26) move; the other five stay");
    int64_t s16 = with_careers.get(bw::SEASON_IDS, "swofty.swofty-seasons-2016/sw_2016").id;
    int64_t s14 = with_careers.get(bw::SEASON_IDS, "swofty.swofty-seasons-2014/sw_2014").id;
    int64_t l16 = with_careers.get(bw::LAYER_IDS, "swofty.swofty-seasons-2016/sw_2016").id;
    int64_t l14 = with_careers.get(bw::LAYER_IDS, "swofty.swofty-seasons-2014/sw_2014").id;
    check(s14 == 9 && s16 == 10,
          "the 2014 box gets season 9 and the 2016 box season 10 (got " + std::to_string(s14) + ", " + std::to_string(s16) + ")");
    check(l14 == 14 && l16 == 17,
          "the 2014 box gets layer 14 and the 2016 box layer 17 (got " + std::to_string(l14) + ", " + std::to_string(l16) + ")");
    check(with_careers.get(bw::SEASON_IDS, "swofty.swofty-seasons-2013/sw_2013").id == 27 &&
              with_careers.get(bw::LAYER_IDS, "swofty.swofty-seasons-2008/sw_2008_tt").id == 31,
          "the boxes on 27 to 31 keep their ids");
    bool career_held = false;
    for (int64_t id : {s14, s16, l14, l16})
        career_held |= id >= 25 && id <= 31;
    check(!career_held, "a moved id is never one the career holds");
    check(s14 != 15 && s14 != 16 && s16 != 24, "and never a pinned id of the database");
}

static void settle_ids_runs_the_recheck()
{
    registry::Store st;
    auto scans = profile_db().scan();
    ids::Store s = kept_store({{bw::LAYER_IDS, {{"swofty.a/sw_2010_tt", 25}}}});
    define(s, scans);
    auto lines = content::settle_ids(s, st, scans, DAY);
    bool moved = false;
    for (auto &l : lines)
        moved |= l.find("swofty.a/sw_2010_tt") != std::string::npos;
    check(moved && s.get(bw::LAYER_IDS, "swofty.a/sw_2010_tt").id == 14, "settle_ids moves a kept box layer off a held id");
}

int main()
{
    pools_take_the_gaps();
    duplicates_are_named();
    the_games_own_twin_is_not_a_clash();
    kept_ids_the_database_holds_move();
    careers_keep_their_ids_off_the_free_list();
    no_free_id_keeps_the_id_and_says_so();
    host_list_and_other_records_only();
    two_boxes_do_not_share_a_new_id();
    the_swofty_pc_layout();
    settle_ids_runs_the_recheck();
    std::printf("%s\n", failures ? "FAILED" : "all kept id checks passed");
    return failures ? 1 : 0;
}
