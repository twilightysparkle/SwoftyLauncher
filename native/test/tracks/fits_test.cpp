// Host test for fits.hpp and facts_file.hpp: the frozen fit rules (garages, grid clamped to the install's grid size,
// AI folders and difficulties, Time Trial), the world choice by setup mode and season, missing facts, the guard's
// popup text and a box made from a content.package record. native/test/run_tests.sh track_lists builds and runs it.
#include "fixture.hpp"
#include "core/apply/tracks/broadcast.hpp"

#include <map>

int main()
{
    {
        auto source = swofty::json::parse(R"({
            "version":1,"tail":"</race>","sections":[{"stock":"<race>","occupied":[13,39],"tracks":{
                "game/donor":{"code":"donor","actions":"<stock/>"},
                "a/map":{"code":"ring","actions":"<map/>"},
                "b/old":{"code":"old","actions":"<older/>"},
                "c/dropped":{"code":"dropped","actions":"<absent/>"}
            }}]})");
        auto b = base_of({track("game/donor", "donor"), track("a/map", "ring", {}, trk::Kind::record),
                          track("b/old", "old", {}, trk::Kind::older)});
        b.tracks[0].stat_id = 14; // A stock track stays untouched even without its own sequence.
        b.tracks[1].stat_id = 254;
        b.tracks[2].stat_id = 43;
        auto race = trk::race_broadcast(b, source);
        expect(race.count == 2 && race.xml.starts_with("<race>") && race.xml.ends_with("</race>") &&
                   race.xml.contains("<map/>") && race.xml.contains("<older/>") && !race.xml.contains("<stock/>") &&
                   !race.xml.contains("<absent/>") && race.xml.contains("value=\"254\"") && race.xml.contains("value=\"43\""),
               "broadcast binds active track records and track.add packages with their assigned stat IDs");
        b.tracks[1].stat_id = 39;
        expect(trk::race_broadcast(b, source).count == 1, "an existing stock sequence is never doubled");
        b.tracks[1].stat_id = 43;
        expect(!trk::race_broadcast(b, source).count, "an ambiguous ID never claims a broadcast");
        b.tracks[1].stat_id = 255;
        b.tracks[2].code = "changed";
        expect(!trk::race_broadcast(b, source).count, "an invalid ID and a stale code get no shots");
        auto broken = swofty::json::parse(R"({"version":1,"tail":"end","sections":[{"stock":"start","tracks":{}}]})");
        expect(trk::race_broadcast(b, broken).xml.empty(), "missing stock IDs leave the original script in place");
        source["version"] = Value(2);
        expect(trk::race_broadcast(b, source).xml.empty(), "an unknown broadcast plan keeps stock coverage");
    }
    std::string why;
    trk::Facts facts = trk::parse_facts(FACTS, &why);
    expect(facts.loaded && facts.grid_size == 22 && facts.layers.size() == 3 && facts.tracks.size() == 6,
           "track-facts.json parses: grid size, three layers, six tracks");
    expect(!trk::parse_facts(R"({"version": 2})", &why).loaded && why.find("version 2") != std::string::npos,
           "a version 2 file is not read");
    expect(!trk::parse_facts("[1]", &why).loaded, "a file that isn't an object is not read");
    {
        trk::Facts v = trk::parse_facts(
            R"({"version":1,"profile":"p","tracks":{"ring":{"video":"track_map/swofty/mod.x/ring.bk2"},"plain":{}}})", &why);
        const trk::TrackFacts *ring = v.track("ring"), *plain = v.track("plain");
        expect(ring && ring->video == "track_map/swofty/mod.x/ring.bk2" && plain && plain->video.empty(),
               "a track's video is read from the facts, and is empty without one");
    }
    std::string line;
    expect(!trk::facts_profile_matches(facts, "Other", &line) &&
               line == "[tracks] track-facts.json is for profile Classic Seasons; this build is Other: no facts",
           "a file for another profile gives no facts, with the C2 line");
    expect(trk::facts_profile_matches(facts, "Classic Seasons", nullptr) && trk::facts_profile_matches(facts, "", nullptr),
           "the same profile, or no index profile, reads the facts");

    trk::Base base = cs_base();
    trk::BoxInfo box = cs2016();
    expect(trk::worlds_for(facts, box) == std::vector<std::string>{"f1"}, "swofty_f1 in season_2016 loads the f1 world");
    trk::BoxInfo no_season = box;
    no_season.season.clear();
    expect(trk::worlds_for(facts, no_season) == std::vector<std::string>{"f1_26", "f1"},
           "without a season every swofty_f1 layer's world counts");
    trk::BoxInfo unknown_season = box;
    unknown_season.season = "season_1990";
    expect(trk::worlds_for(facts, unknown_season).size() == 2, "a season no layer names falls back to every layer");

    trk::Fit f = trk::fits(box, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(f.ok && f.no_facts.empty(), "Melbourne fits the 11-team 2016 box");

    f = trk::fits(box, *base.by_code("igora_drive"), trk::Mode::grand_prix, &facts);
    expect(f.ok, "an 11-team box fits a 10-garage world: a team without a garage runs from the pit lane");

    f = trk::fits(box, *base.by_code("monaco"), trk::Mode::grand_prix, &facts);
    expect(!f.ok && f.rule == trk::Rule::grid && f.reason == "its swofty_f1 world has 20 grid slots; the box runs 22 cars",
           "a 22-car box and a 20-slot world");
    trk::BoxInfo big = cs2016(12);
    f = trk::fits(big, *base.by_code("okayama"), trk::Mode::grand_prix, &facts);
    expect(f.ok, "a 24-car box clamped to the install's 22 fits a 24-slot world");
    f = trk::fits(big, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(f.ok, "a 12-team box fits an 11-garage world");
    trk::BoxInfo grid_only = cs2016();
    grid_only.cars = 24;
    f = trk::fits(grid_only, *base.by_code("bahrain"), trk::Mode::grand_prix, &facts);
    expect(f.ok, "24 cars clamp to the install grid of 22: a 22-slot world fits");

    trk::BoxInfo era = cs2016(10);
    era.own_world = "e1950";
    era.world_checked = true;
    era.world_tracks = {"melbourne"};
    expect(trk::worlds_for(facts, era) == std::vector<std::string>{"e1950"}, "a box that names its world loads that one");
    expect(trk::fits(era, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts).ok,
           "a track whose folder holds the box's world fits");
    f = trk::fits(era, *base.by_code("bahrain"), trk::Mode::grand_prix, nullptr);
    expect(!f.ok && f.rule == trk::Rule::world && f.what == "e1950" &&
               f.reason.find("environment_package/tracks/bahrain/wep/bahrain_e1950.erp") != std::string::npos,
           "a track without the archive is left out, facts or none");
    era.world_checked = false;
    expect(trk::fits(era, *base.by_code("bahrain"), trk::Mode::grand_prix, nullptr).ok,
           "when the core did not look, the world rule passes");

    trk::BoxInfo f1990 = cs2016(10);
    f1990.package = "swofty.f1-1990/f1_1990";
    for (auto &c : f1990.ai)
        c = {c.team, "f1_1990", "f1_1990_car"};
    f = trk::fits(f1990, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(f.ok, "F1 1990 fits a track with its AI folder and difficulty");
    f = trk::fits(f1990, *base.by_code("bahrain"), trk::Mode::grand_prix, &facts);
    expect(!f.ok && f.rule == trk::Rule::ai && f.reason == "no AI data for f1_1990/f1_1990_car (team_0)",
           "F1 1990 is left out of a track without its AI folder");
    trk::Facts no_diff = facts;
    no_diff.tracks["melbourne"].ai_difficulties = {"f1_2025"};
    f = trk::fits(f1990, *base.by_code("melbourne"), trk::Mode::grand_prix, &no_diff);
    expect(!f.ok && f.rule == trk::Rule::difficulties && f.reason == "no ai_track_difficulties for f1_1990",
           "an AI folder without the package's difficulty is left out");
    trk::BoxInfo literal = cs2016(10);
    for (auto &c : literal.ai)
        c = {c.team, "f1_1990", "g3_car", "f1_1990/f1_1990_car"};
    expect(trk::fits(literal, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts).ok,
           "a car whose ai.asset_data row reads another folder's AI data fits where that data is");
    for (auto &c : literal.ai)
        c.data = "f1_2026_vehicle_package/mercedes";
    f = trk::fits(literal, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(!f.ok && f.rule == trk::Rule::ai && f.reason == "no AI data for f1_2026_vehicle_package/mercedes (team_0)",
           "and is left out where it is not, though its own folder name is never looked for");
    trk::BoxInfo added = literal;
    for (auto &c : added.ai) {
        c.folder = "swy_gt3";
        c.data = "f1_1990/f1_1990_car";
    }
    f = trk::fits(added, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(!f.ok && f.rule == trk::Rule::difficulties && f.reason == "no ai_track_difficulties for swy_gt3",
           "a package folder the track facts don't list has no difficulties there");
    added.difficulties = [](const std::string &folder, const std::string &code) {
        return folder == "swy_gt3" && code == "melbourne";
    };
    expect(trk::fits(added, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts).ok,
           "unless the live database holds them at that track (a package the core adds at boot)");
    expect(trk::record_present(SWOFTY_ASSET_OK, true), "a record db get reads is in the live database");
    expect(trk::record_present(SWOFTY_ASSET_UNAVAILABLE, true),
           "a number list record (get answers unavailable) is in the live database while it is up");
    expect(!trk::record_present(SWOFTY_ASSET_UNAVAILABLE, false), "no record is there while the database is down");
    expect(!trk::record_present(SWOFTY_ASSET_INVALID, true), "a missing record (get answers invalid) is not there");

    f = trk::fits(box, *base.by_code("okayama"), trk::Mode::time_trial, &facts);
    expect(f.ok, "D5: a track made for 1.5 runs Time Trial");
    expect(trk::fits(box, *base.by_code("okayama"), trk::Mode::time_trial, nullptr).ok,
           "a track made for 1.5 runs Time Trial without facts too");
    trk::Facts no_world = facts;
    no_world.tracks["okayama"].time_trial = false;
    no_world.tracks["okayama"].time_trial_why = "its files hold none of the worlds the game's track layers load";
    f = trk::fits(box, *base.by_code("okayama"), trk::Mode::time_trial, &no_world);
    expect(!f.ok && f.rule == trk::Rule::time_trial &&
               f.reason == "no Time Trial support (its files hold none of the worlds the game's track layers load)",
           "a track whose facts say time_trial false is left out of Time Trial with the facts' reason");
    expect(trk::fits(box, *base.by_code("okayama"), trk::Mode::grand_prix, &no_world).ok,
           "time_trial false in the facts leaves Grand Prix alone");
    trk::Facts parsed_tt = trk::parse_facts(R"({"version": 1, "grid_size": 22, "layers": [], "tracks": {
        "a": {"worlds": {}, "time_trial": false, "time_trial_why": "no world"}, "b": {"worlds": {}}}})");
    expect(!parsed_tt.track("a")->time_trial && parsed_tt.track("a")->time_trial_why == "no world" &&
               parsed_tt.track("b")->time_trial && parsed_tt.track("b")->time_trial_why.empty(),
           "the facts' time_trial and time_trial_why parse; time_trial defaults to true");
    f = trk::fits(box, *base.by_code("bahrain24"), trk::Mode::time_trial, &facts);
    expect(!f.ok && f.rule == trk::Rule::time_trial, "a record track with time_trial false is left out of Time Trial");
    trk::BaseTrack tt = *base.by_code("bahrain24");
    tt.time_trial = true;
    expect(trk::fits(box, tt, trk::Mode::time_trial, &facts).ok, "a record track with time_trial true runs Time Trial");
    trk::Facts record_no_world = facts;
    record_no_world.tracks["bahrain24"].time_trial = false;
    expect(!trk::fits(box, tt, trk::Mode::time_trial, &record_no_world).ok,
           "a record track with time_trial true but no world Time Trial loads is left out");
    expect(trk::fits(box, *base.by_code("melbourne"), trk::Mode::time_trial, &facts).ok, "a stock track runs Time Trial");

    f = trk::fits(box, *base.by_code("melbourne_reverse"), trk::Mode::grand_prix, &facts);
    expect(f.ok && f.no_facts.size() == 1 && f.no_facts.front() == "no facts for melbourne_reverse",
           "a track with no facts passes and says so");
    f = trk::fits(box, *base.by_code("igora_drive"), trk::Mode::grand_prix, nullptr);
    expect(f.ok && f.no_facts.front() == "no track-facts.json", "no facts file: every rule passes");
    trk::BoxInfo other_mode = box;
    other_mode.setup_mode = "f2_mode";
    f = trk::fits(other_mode, *base.by_code("igora_drive"), trk::Mode::grand_prix, &facts);
    expect(f.ok && f.no_facts.front() == "no track layer for setup mode f2_mode", "a setup mode with no layer passes");
    trk::Facts built = trk::parse_facts(R"({"version": 1, "grid_size": 22, "layers": [
        {"label": "f1", "setup_modes": ["f1"], "seasons": ["season_2023", "season_2024", "season_2025"], "world": "f1"},
        {"label": "f1_26", "setup_modes": ["f1_26"], "seasons": ["season_2026"], "world": "f1_26"},
        {"label": "swofty_f1", "setup_modes": ["swofty_f1"], "seasons": ["season_2023", "season_2024", "season_2025"], "world": "f1_26"}],
      "tracks": {
        "melbourne": {"worlds": {"f1": {"grid": 22, "garages": 10, "pit_boxes": 10}, "f1_26": {"grid": 22, "garages": 11, "pit_boxes": 11}}},
        "igora_drive": {"worlds": {"f1": {"grid": 22, "garages": 10, "pit_boxes": 10}, "f1_26": {"grid": 22, "garages": 10, "pit_boxes": 10}}}}})");
    trk::BoxInfo cs = cs2016();
    cs.season = "season_2025";
    expect(trk::worlds_for(built, cs) == std::vector<std::string>{"f1_26"},
           "Classic Seasons' swofty_f1 layer (a copy of f1_26) gives an 11-team box the f1_26 world, not f1");
    expect(trk::fits(cs, *base.by_code("melbourne"), trk::Mode::grand_prix, &built).ok,
           "an 11-team box fits a stock track's 11-garage f1_26 world");
    f = trk::fits(cs, *base.by_code("igora_drive"), trk::Mode::grand_prix, &built);
    expect(f.ok, "a track whose f1_26 world has 10 garages fits an 11-team box");
    trk::Facts no_layer = built;
    no_layer.layers.pop_back();
    f = trk::fits(cs, *base.by_code("igora_drive"), trk::Mode::grand_prix, &no_layer);
    expect(f.ok && f.no_facts.front() == "no track layer for setup mode swofty_f1",
           "facts without a swofty_f1 layer pass the world rules and say so; the core doesn't guess a layer");

    trk::BoxInfo own = cs2016();
    own.season = "swofty_box_f1_2016";
    own.layer = "f1_26";
    expect(trk::worlds_for(built, own) == std::vector<std::string>{"f1_26"},
           "a box with a world of its own loads that world alone");
    expect(trk::fits(own, *base.by_code("melbourne"), trk::Mode::grand_prix, &built).ok,
           "an 11-team box with its own f1_26 world fits Melbourne's 11 garages");
    f = trk::fits(own, *base.by_code("igora_drive"), trk::Mode::grand_prix, &built);
    expect(!f.ok && f.rule == trk::Rule::garages && f.have == 10 && f.need == 11 &&
               f.reason == "its f1_26 world has 10 garages; the box runs 11 teams",
           "garages: a box with its own world leaves out a track whose world has fewer garages than its teams");
    trk::Decision pit = trk::decide(base.by_code("igora_drive"), own, trk::Mode::grand_prix, f, "");
    expect(!pit.ok && pit.body.rfind("Its pit lane holds 10 teams. ", 0) == 0 && pit.body.find(" runs 11.") != std::string::npos,
           "the guard's popup for garages");
    own.layer = "myteam_26";
    expect(trk::worlds_for(built, own) == std::vector<std::string>{"f1_26_myteam"},
           "a layer the facts don't list loads the stock row's world");
    f = trk::fits(own, *base.by_code("melbourne"), trk::Mode::grand_prix, &built);
    expect(f.ok && !f.no_facts.empty() && f.no_facts.front() == "no f1_26_myteam world",
           "a track without facts for the box's world passes and says so");
    std::map<std::string, std::string> layer_rows = {
        {"track_data.track_layers.TrackLayer_40.worldEri", "eri/f1_26"},
        {"track_data.track_layers.TrackLayer_2.worldEri", "eri/f1"},
        {"track_data.track_layers.TrackLayer_9.worldEri", "eri/f1_26"},
        {"track_data.track_layers.TrackLayer[_metadata_=swofty_box_f1_2016_world].worldEri", "eri/f1"}};
    std::map<std::string, uint64_t> layer_labels = {{"swofty_box_f1_2016_world", 40}, {"f1", 2}, {"f1_26", 9}};
    trk::ListDb layer_db;
    layer_db.text = [&layer_rows](const std::string &path) -> std::optional<std::string> {
        auto it = layer_rows.find(path);
        return it == layer_rows.end() ? std::nullopt : std::optional<std::string>(it->second);
    };
    layer_db.row = [&layer_labels](const std::string &table, const std::string &label) -> std::optional<uint64_t> {
        auto it = layer_labels.find(label);
        if (table != "track_data.track_layers#TrackLayer" || it == layer_labels.end())
            return std::nullopt;
        return it->second;
    };
    expect(trk::own_layer(layer_db, "swofty_box_f1_2016") == "f1_26" && trk::own_layer(layer_db, "season_2025").empty() &&
               trk::own_layer(layer_db, "swofty_box_other").empty() && trk::own_layer({}, "swofty_box_f1_2016").empty(),
           "a box's own layer is the stock row whose worldEri its layer row carries, the rows found by index");

    trk::BoxInfo stock;
    stock.package = "game/f1_2026";
    f = trk::fits(stock, *base.by_code("igora_drive"), trk::Mode::grand_prix, &facts);
    expect(f.ok && !f.no_facts.empty(), "a stock box without a record: unknown cars pass");
    trk::BoxInfo half = box;
    half.ai[3].folder.clear();
    f = trk::fits(half, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts);
    expect(f.ok && f.no_facts.size() == 1 && f.no_facts.front() == "the AI folder of team_3",
           "a car whose AI folder is unknown passes and is named");

    trk::Decision d = trk::decide(base.by_code("igora_drive"), box, trk::Mode::grand_prix,
                                  trk::fits(box, *base.by_code("igora_drive"), trk::Mode::grand_prix, &facts), "");
    expect(d.ok && d.line == "[tracks] guard: mod.miami24/igora_drive in swofty.classic-seasons-2016/f1_2016 (grand_prix): fits",
           "more teams than garages is no reason to refuse a track");
    d = trk::decide(base.by_code("monaco"), box, trk::Mode::grand_prix,
                    trk::fits(box, *base.by_code("monaco"), trk::Mode::grand_prix, &facts), "Monaco");
    expect(!d.ok && d.body == "Its grid holds 20 cars. F1 2016 runs 22.", "the grid popup");
    d = trk::decide(base.by_code("okayama"), box, trk::Mode::time_trial,
                    trk::fits(box, *base.by_code("okayama"), trk::Mode::time_trial, &facts), "");
    expect(d.ok, "D5: the guard lets a track made for 1.5 run Time Trial");
    d = trk::decide(base.by_code("bahrain24"), box, trk::Mode::time_trial,
                    trk::fits(box, *base.by_code("bahrain24"), trk::Mode::time_trial, &facts), "");
    expect(!d.ok && d.title == "Sepang can't run in F1 2016" && d.body == "It has no Time Trial support.",
           "a record track without time_trial: the guard's Time Trial popup");
    d = trk::decide(base.by_code("melbourne"), box, trk::Mode::grand_prix,
                    trk::fits(box, *base.by_code("melbourne"), trk::Mode::grand_prix, &facts), "");
    expect(d.ok && d.line.find(": fits") != std::string::npos, "a fitting track is allowed");
    d = trk::decide(nullptr, box, trk::Mode::grand_prix, {}, "mystery");
    expect(d.ok && d.line.find("not in the track base; allowed") != std::string::npos, "a track outside the base is allowed");

    std::map<std::string, Value> recs;
    recs["vehicle|cs/ferrari_2016"] = Value::object({{"label", Value("ferrari_2016")},
                                                     {"donor", Value("game/ferrari_25")},
                                                     {"package", Value("cs/pkg_2016")},
                                                     {"ai", Value::object({{"asset_filename", Value("auto")}})}});
    recs["vehicle.package|cs/pkg_2016"] = Value::object({{"ai_package_folder", Value("f1_2016")}});
    recs["vehicle|cs/mclaren_2016"] =
        Value::object({{"label", Value("mclaren_2016")}, {"ai", Value::object({{"asset_filename", Value("mclaren_car")}})}});
    trk::Lookup lookup = [&](const std::string &reg, const std::string &id) -> const Value * {
        auto it = recs.find(reg + "|" + id);
        return it == recs.end() ? nullptr : &it->second;
    };
    std::map<std::string, std::string> db = {
        {"entrants.vehicles.vehicle[_metadata_=ferrari_2016].asset_filename", "ferrari_car"},
        {"entrants.vehicles.vehicle[_metadata_=mclaren_2016].vehicle_package", "f1_2025"},
        {"entrants.vehicles.vehicle_packages.vehicle_package[_metadata_=f1_2025].ai_package_folder", "f1_2025"},
        {"entrants.entrant_lists.entrant_list[_metadata_=cs_2016].season", "not_this"},
        {"entrants.entrant_lists.entrant_list_5.season", "season_2016"}};
    trk::TextRead read = [&](const std::string &p) -> std::optional<std::string> {
        auto it = db.find(p);
        return it == db.end() ? std::nullopt : std::optional<std::string>(it->second);
    };
    Value pkg = Value::object(
        {{"entrant_list", Value("cs_2016")},
         {"season", Value(2016)},
         {"title", Value::object({{"literal", Value("F1 2016")}})},
         {"teams",
          Value::array({Value::object({{"key", Value("ferrari")},
                                       {"vehicle", Value("cs/ferrari_2016")},
                                       {"drivers", Value::array({Value::object({}), Value::object({}), Value::object({})})}}),
                        Value::object({{"key", Value("mclaren")}, {"vehicle", Value("cs/mclaren_2016")}}),
                        Value::object({{"key", Value("haas")}})})}});
    trk::BoxInfo made = trk::box_from_package("cs/f1_2016", pkg, lookup, read);
    expect(made.title == "F1 2016" && made.setup_mode == "swofty_f1" && made.season.empty() && made.teams == 3 && made.cars == 7,
           "a box from a package record: title, default setup mode, teams and cars (no seats: two); no season without "
           "the live database");
    expect(made.ai.size() == 3 && made.ai[0].folder == "f1_2016" && made.ai[0].asset == "ferrari_car" &&
               made.ai[1].folder == "f1_2025" && made.ai[1].asset == "mclaren_car" && made.ai[2].folder.empty(),
           "each car's AI folder from its package record or the database rows, its asset from the record or its row");
    expect(made.ai[0].data.empty() && made.ai[1].data.empty() && !made.difficulties,
           "a box read without the live database follows no ai.asset_data row and has no live difficulties");
    std::map<std::string, uint64_t> ai_labels = {{"ai.asset_data.f1_2016#asset_data|ferrari_car", 0},
                                                 {"ai.asset_data.f1_2025#asset_data|mclaren_car", 3},
                                                 {"tracks|melbourne", 7},
                                                 {"entrants.entrant_lists|cs_2016", 5}};
    trk::ListDb live;
    live.text = read;
    live.row = [&](const std::string &t, const std::string &l) -> std::optional<uint64_t> {
        auto it = ai_labels.find(t + "|" + l);
        return it == ai_labels.end() ? std::nullopt : std::optional<uint64_t>(it->second);
    };
    live.has = [&](const std::string &k) { return db.count(k) > 0; };
    db["ai.asset_data.f1_2016.asset_data_0.track_data_file_path"] =
        "environment_package/tracks/<track_name>/ai/<vehicle_package>/<team_name>/";
    db["ai.asset_data.f1_2025.asset_data_3.track_data_file_path"] =
        "environment_package/tracks/<track_name>/ai/f1_2026_vehicle_package/mercedes/";
    db["ai.asset_data.f1_2025.asset_data[_metadata_=mclaren_car].track_data_file_path"] =
        "environment_package/tracks/<track_name>/ai/not/this/";
    made = trk::box_from_package("cs/f1_2016", pkg, lookup, read, {}, live);
    expect(made.season.empty() && made.own_world.empty() && made.layer.empty(),
           "a box that names no world leaves its list's season unread, as in game before");
    expect(made.ai[0].data == "f1_2016/ferrari_car" && made.ai[1].data == "f1_2026_vehicle_package/mercedes",
           "the ai.asset_data row, found by index: a stock-shaped one reads its own folder, one with literal folders "
           "reads those");
    db["ai.asset_data.f1_2025.asset_data_3.track_data_file_path"] = "somewhere/else/";
    expect(trk::box_from_package("cs/f1_2016", pkg, lookup, read, {}, live).ai[1].data.empty(),
           "a path with no ai/ folders gives none, and the guard checks the package folder as before");
    {
        Value named = pkg;
        named["world"] = Value::object({{"name", Value("gt3")}});
        db["entrants.entrant_lists.entrant_list_5.season"] = "swofty_world_gt3";
        swofty_core::apply::content::box_world::WorldTracks held =
            [](const std::string &world) -> std::optional<std::vector<std::string>> {
            return world == "gt3" ? std::optional<std::vector<std::string>>(std::vector<std::string>{"melbourne"}) : std::nullopt;
        };
        trk::BoxInfo own = trk::box_from_package("cs/f1_2016", named, lookup, read, held, live);
        expect(own.season == "swofty_world_gt3" && own.own_world == "gt3" && own.world_checked &&
                   own.world_tracks == std::vector<std::string>{"melbourne"},
               "a box that names its world: its list's season from the row found by index, the world and the tracks "
               "that hold it");
        expect(trk::fits(own, *base.by_code("melbourne"), trk::Mode::grand_prix, nullptr).ok &&
                   trk::fits(own, *base.by_code("bahrain"), trk::Mode::grand_prix, nullptr).rule == trk::Rule::world,
               "so the guard leaves out a track whose folder lacks it");
        expect(trk::box_from_package("cs/f1_2016", named, lookup, read, held).own_world.empty(),
               "without the live database the season, and so the world, stays unread");
        db["entrants.entrant_lists.entrant_list_5.season"] = "season_2016";
        expect(trk::box_from_package("cs/f1_2016", named, lookup, read, held, live).own_world.empty(),
               "and a list in another season keeps the box off its world");
    }
    db["tracks.Track_7.ai_track_difficulties.f1_2016.difficulty_ratio"] = "";
    expect(made.difficulties && made.difficulties("f1_2016", "melbourne") && !made.difficulties("f1_2025", "melbourne") &&
               !made.difficulties("f1_2016", "bahrain"),
           "a package folder's live difficulties at a track, read from the track's row by index");

    std::map<std::string, int64_t> rows = {{"game_setup.game_setup_modes|swofty_f1|stat_id", 20},
                                           {"game_setup.game_setup_modes|f1|stat_id", 1},
                                           {"game_setup.game_setup_modes|broken|stat_id", 300}};
    std::vector<std::string> asked;
    trk::CellRead cell = [&](const std::string &t, const std::string &l, const std::string &f) -> std::optional<int64_t> {
        asked.push_back(t + "|" + l + "|" + f);
        auto it = rows.find(asked.back());
        return it == rows.end() ? std::nullopt : std::optional<int64_t>(it->second);
    };
    expect(trk::setup_mode_stat_of(cell, "swofty_f1") == 20 && trk::setup_mode_stat_of(cell, "f1") == 1 &&
               asked.front() == "game_setup.game_setup_modes|swofty_f1|stat_id",
           "a setup mode's stat id comes from its row by label, as an int (IG11: the [_metadata_=] text read missed it)");
    expect(trk::setup_mode_stat_of(cell, "f1_26") == -1 && trk::setup_mode_stat_of(cell, "broken") == -1 &&
               trk::setup_mode_stat_of(cell, "") == -1 && trk::setup_mode_stat_of({}, "swofty_f1") == -1,
           "no row, an id past 255, no mode or no database: -1");

    std::map<std::string, std::string> texts;
    std::map<std::string, int64_t> ints;
    std::map<std::string, uint64_t> labels;
    auto put_table = [&](const char *table, const char *row, const std::vector<std::string> &names) {
        ints[std::string(table) + "._" + row + "_instancecount_"] = int64_t(names.size());
        for (size_t i = 0; i < names.size(); ++i) {
            labels[std::string(table) + "|" + names[i]] = i;
            texts[trk::db_row_path(table, row, i) + "._metadata_"] = names[i];
        }
    };
    put_table("game_setup.game_setup_modes", "game_setup_mode", {"f1", "swofty_f1", "bdx_2012_mode", "cs_mode"});
    texts["game_setup.game_setup_modes.game_setup_mode_0.entrant_setup_modes"] = "f1";
    texts["game_setup.game_setup_modes.game_setup_mode_1.entrant_setup_modes"] = "swofty_f1";
    texts["game_setup.game_setup_modes.game_setup_mode_2.entrant_setup_modes"] = "bdx_2012_mode";
    texts["game_setup.game_setup_modes.game_setup_mode_3.entrant_setup_modes"] = "swofty_f1";
    put_table("entrants.entrant_setup_modes", "entrant_setup_mode", {"f1", "swofty_f1", "bdx_2012_mode"});
    texts["entrants.entrant_setup_modes.entrant_setup_mode_0.entrant_lists"] = "f1_2025";
    texts["entrants.entrant_setup_modes.entrant_setup_mode_1.entrant_lists"] = "cs_f1_2016, bdx_s5_2012,ref_box";
    texts["entrants.entrant_setup_modes.entrant_setup_mode_2.entrant_lists"] = "bdx_s5_2012";
    put_table("entrants.entrant_lists", "entrant_list", {"f1_2025", "bdx_s5_2012", "cs_f1_2016", "ref_box", "f1_2026"});
    auto entrants = [&](uint64_t list, const std::vector<std::string> &teams) {
        std::string row = trk::db_row_path("entrants.entrant_lists", "entrant_list", list);
        ints[row + "._entrant_instancecount_"] = int64_t(teams.size());
        for (size_t k = 0; k < teams.size(); ++k)
            texts[row + ".entrant_" + std::to_string(k) + ".team"] = teams[k];
    };
    std::vector<std::string> grid2012;
    for (int t = 700; t < 712; ++t)
        grid2012.insert(grid2012.end(), {"team_" + std::to_string(t), "team_" + std::to_string(t)});
    entrants(1, grid2012);
    texts["entrants.entrant_lists.entrant_list_1.season"] = "season_2025";
    entrants(2, {"a", "a", "b", "b", "c", "c"});
    entrants(3, {"custom", ""});
    texts["entrants.entrant_lists.entrant_list_3.entrant_list_references"] = "f1_2026";
    entrants(4, {"x", "x", "y", "y"});
    trk::ListDb ldb;
    ldb.text = [&](const std::string &k) -> std::optional<std::string> {
        auto it = texts.find(k);
        return it == texts.end() ? std::nullopt : std::optional<std::string>(it->second);
    };
    ldb.integer = [&](const std::string &k) -> std::optional<int64_t> {
        auto it = ints.find(k);
        return it == ints.end() ? std::nullopt : std::optional<int64_t>(it->second);
    };
    ldb.row = [&](const std::string &t, const std::string &l) -> std::optional<uint64_t> {
        auto it = labels.find(t + "|" + l);
        return it == labels.end() ? std::nullopt : std::optional<uint64_t>(it->second);
    };
    expect(trk::db_names(" a, b ,,c ") == std::vector<std::string>{"a", "b", "c"} && trk::db_names("").empty(),
           "a database list splits on commas and drops blanks");
    trk::BoxInfo b2012 = trk::box_from_list("bdx_s5_2012", ldb);
    expect(b2012.package == "game/bdx_s5_2012" && b2012.setup_mode == "bdx_2012_mode" && b2012.season == "season_2025" &&
               b2012.teams == 12 && b2012.cars == 24,
           "an era box with no record (F1 2012 Season): its own setup mode before swofty_f1, the list's season, 12 teams "
           "and 24 cars from its entrant rows");
    trk::BoxInfo bcs = trk::box_from_list("cs_f1_2016", ldb);
    expect(bcs.setup_mode == "swofty_f1" && bcs.teams == 3 && bcs.cars == 6 && bcs.season.empty(),
           "a list only swofty_f1's entrant setup mode offers runs under swofty_f1, not another mode sharing it; its "
           "teams count once each");
    trk::BoxInfo bref = trk::box_from_list("ref_box", ldb);
    expect(bref.teams == 3 && bref.cars == 6, "entrant_list_references are walked first and their entrants counted");
    trk::BoxInfo none_box = trk::box_from_list("f1_2026", ldb);
    expect(none_box.setup_mode == "swofty_f1" && none_box.teams == 2 && none_box.cars == 4 && !none_box.unread.empty(),
           "a list no setup mode offers keeps the default mode and says so; its counts are still read");
    texts.erase("entrants.entrant_lists.entrant_list_3.entrant_list_references");
    texts["entrants.entrant_lists.entrant_list_3.entrant_list_references"] = "gone";
    expect(trk::box_from_list("ref_box", ldb).teams == -1, "a reference to a list that isn't there leaves the counts unknown");
    expect(trk::box_from_list("bdx_s5_2012", {}).teams == -1, "no database: unknown counts");

    trk::Facts mugello = trk::parse_facts(R"({"version": 1, "grid_size": 24, "layers": [
        {"label": "swofty_f1", "setup_modes": ["swofty_f1"], "seasons": ["season_2025"], "world": "f1_26"},
        {"label": "bdx_s5_track_24", "setup_modes": ["bdx_2012_mode"], "seasons": ["season_2025", "season_2026"], "world": "2012"}],
      "tracks": {
        "melbourne": {"worlds": {"f1_26": {"grid": 22, "garages": 11, "pit_boxes": 11}, "2012": {"grid": 24, "garages": 12, "pit_boxes": 12}}},
        "igora_drive": {"worlds": {"f1_26": {"grid": 22, "garages": 11, "pit_boxes": 11}, "2012": {"grid": 24, "garages": 10, "pit_boxes": 10}}},
        "okayama": {"worlds": {"f1_26": {"grid": 24, "garages": 11, "pit_boxes": 11}}}}})");
    f = trk::fits(b2012, *base.by_code("melbourne"), trk::Mode::grand_prix, &mugello);
    expect(f.ok && f.no_facts.empty(), "the 12-team 2012 box fits a stock track whose 2012 world has 12 garages");
    f = trk::fits(b2012, *base.by_code("igora_drive"), trk::Mode::grand_prix, &mugello);
    expect(f.ok, "the 12-team 2012 box fits a 10-garage 2012 world");

    texts["entrants.entrant_setup_modes.entrant_setup_mode_2.entrant_lists"] = "cs_f1_2016";
    trk::BoxInfo n33y = trk::box_from_list("bdx_s5_2012", ldb);
    expect(n33y.setup_mode == "swofty_f1" && n33y.teams == 12 && n33y.cars == 24 && n33y.derived,
           "a box only the host's entrant setup mode offers (the n33y 2012 box): counts still read");
    f = trk::fits(n33y, *base.by_code("okayama"), trk::Mode::grand_prix, &mugello);
    expect(f.ok && f.no_facts.empty(), "n33y: 12 teams and 24 cars at a community track with 11 garages and 24 grid slots fit");
    texts["entrants.entrant_lists.entrant_list_1.season"] = "season_2025";
    ints.erase("entrants.entrant_lists.entrant_list_1._entrant_instancecount_");
    trk::BoxInfo unread = trk::box_from_list("bdx_s5_2012", ldb);
    expect(unread.teams == -1 && unread.cars == -1 && !unread.unread.empty(), "an unreadable count is reported");
    f = trk::fits(unread, *base.by_code("okayama"), trk::Mode::grand_prix, &mugello);
    expect(f.ok, "unreadable counts on a list-derived box: the grid rule assumes the install's grid and the track holds it");
    f = trk::fits(b2012, *base.by_code("okayama"), trk::Mode::grand_prix, &mugello);
    expect(!f.ok && f.rule == trk::Rule::world &&
               f.reason == "its files hold no 2012 world, which the box's bdx_2012_mode layer loads",
           "a community track without the box's world, which other tracks hold: the world rule refuses it");
    d = trk::decide(base.by_code("okayama"), b2012, trk::Mode::grand_prix, f, "");
    expect(!d.ok && d.title == "Okayama can't run in game/bdx_s5_2012" &&
               d.body == "It has no 2012 world, the one game/bdx_s5_2012 loads." &&
               d.line == "[tracks] guard: mod.okayama/okayama in game/bdx_s5_2012 (grand_prix): refused (its files hold no "
                         "2012 world, which the box's bdx_2012_mode layer loads)",
           "the world rule's popup and refusal line");
    trk::Facts unscanned = mugello;
    unscanned.tracks["melbourne"].worlds.erase("2012");
    unscanned.tracks["igora_drive"].worlds.erase("2012");
    f = trk::fits(b2012, *base.by_code("okayama"), trk::Mode::grand_prix, &unscanned);
    expect(f.ok && f.no_facts.front() == "no 2012 world",
           "a world no track holds (facts from a launcher that didn't scan it) has no facts and passes");
    f = trk::fits(bcs, *base.by_code("okayama"), trk::Mode::grand_prix, &mugello);
    expect(f.ok, "a box whose world the track holds isn't touched by the world rule");

    {
        trk::Base career = cs_base();
        for (auto &t : career.tracks)
            if (t.code == "okayama")
                t.career_only = true;
        trk::BaseTrack *only = nullptr;
        for (auto &t : career.tracks)
            if (t.code == "okayama")
                only = &t;
        for (trk::Mode mode : {trk::Mode::grand_prix, trk::Mode::time_trial})
            for (trk::BoxInfo b : {cs2016(), cs2016(12), bcs}) {
                f = trk::fits(b, *only, mode, &mugello);
                expect(!f.ok && f.rule == trk::Rule::career_only && f.reason == "career only",
                       std::string("a career-only track fits no box: ") + trk::mode_name(mode) + " in " + b.package);
            }
        d = trk::decide(only, bcs, trk::Mode::grand_prix, trk::fits(bcs, *only, trk::Mode::grand_prix, &mugello), "");
        expect(!d.ok && d.title == "Okayama can't run in " + bcs.package && d.body == "It is raced in careers only." &&
                   d.line == "[tracks] guard: mod.okayama/okayama in " + bcs.package + " (grand_prix): refused (career only)",
               "the guard's popup and refusal line for a career-only track");
        f = trk::fits(cs2016(), *career.by_code("melbourne"), trk::Mode::grand_prix, &mugello);
        expect(f.ok, "the other tracks are not touched by career_only");
    }

    printf("%s\n", fails ? "fits_test: FAILED" : "fits_test: all passed");
    return fails ? 1 : 0;
}
