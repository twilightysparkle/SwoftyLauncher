#include "rows_test.hpp"

#include <algorithm>
#include <cstdlib>
#include <vector>

namespace {

void declare(const std::string &regs, const char *content_version)
{
    const SwoftyRegistry *t = registry::table();
    const std::pair<const char *, const char *> schemas[] = {
        {"engine_sound", "1.0"}, {"vehicle.package", "1.0"},           {"vehicle", "1.1"},
        {"livery", "1.0"},       {"content.package", content_version}, {"era.box", "1.2"}};
    for (auto &[name, version] : schemas) {
        std::string schema = slurp(regs + "/" + name + "/" + version + ".json");
        t->declare(name, SwoftyText{schema.data(), schema.size()});
    }
}

// The stock rows an addon car's package and vehicle clone from: f1_2025's package (its setups preset) and
// mercedes_2025 in it, both unavailable as in the game's database.
void car_rows(Db &db)
{
    db.put("entrants.vehicles.vehicle_0.available", 5, "False");
    db.put("entrants.vehicles.vehicle_0.vehicle_package", 4, "f1_2025");
    db.put("entrants.vehicles.vehicle_0.asset_filename", 2, "mercedes");
    const std::string pkg0 = "entrants.vehicles.vehicle_packages.vehicle_package_0";
    db.put("entrants.vehicles.vehicle_packages._vehicle_package_instancecount_", 0, "1");
    db.put(pkg0 + "._metadata_", 4, "f1_2025");
    db.put(pkg0 + ".resource_path", 2, "f1_2025_vehicle_package/teams/[FILENAME]/wep/[FILENAME]");
    db.put(pkg0 + ".ai_package_folder", 2, "f1_2025_vehicle_package");
    db.put(pkg0 + ".available", 5, "False");
    db.put(pkg0 + ".has_cockpit_halo", 5, "True");
    db.put(pkg0 + ".stat_id", 0, "24");
    db.put("car_setup.presets._vehicle_package_setups_instancecount_", 0, "1");
    db.put("car_setup.presets.vehicle_package_setups_0._metadata_", 4, "f1_2025_vehicle_package");
}

std::string cars_json(const char *mod, const char *prefix, std::initializer_list<const char *> keys)
{
    std::string json = std::string(R"("vehicle.package": { "gt": { "donor": "game/f1_2025",
        "resource_path": "gt_vehicle_package/teams/[FILENAME]/wep/[FILENAME]", "ai_package_folder": "gt_vehicle_package" } },
      "vehicle": {)");
    bool first = true;
    for (auto *key : keys) {
        json += std::string(first ? "" : ",") + " \"" + key + R"(": { "label": ")" + prefix + key +
                R"(", "donor": "game/mercedes_2025", "package": ")" + mod + R"(/gt" })";
        first = false;
    }
    return json + " }";
}

content::Expansion expand_on(Db &db, registry::Store &st, apply::ids::Store &ids)
{
    auto text = [&](const std::string &path) -> std::optional<std::string> {
        auto r = db.base()(content::gvdb::fnv64(path));
        return r ? std::optional<std::string>(r->text) : std::nullopt;
    };
    std::map<std::string, content::PoolScan> scans;
    for (auto &scan : content::scan_all_pools(text)) {
        ids.define_pool(scan.registry, {{{scan.lo, scan.hi}}});
        scans[scan.registry] = scan;
    }
    content::settle_ids(ids, st, scans, "test");
    content::StatIds stat = [&](const std::string &reg, const std::string &id, int64_t pin) -> int64_t {
        return pin >= 0 ? ids.pin(reg, id, pin, "test").id : ids.allocate(reg, id, "test").id;
    };
    content::Expansion x(db.base());
    content::expand(st, x, stat);
    return x;
}

std::string package(const std::string &list, bool virt, const std::string &vehicle, const std::string &from_lists)
{
    return R"({ "title": "lng_x", "entrant_list": ")" + list + R"(", "season": 1960, "stat_id": "auto", )" +
           (virt ? R"("virtual_list": true, )" : "") + (from_lists.empty() ? "" : R"("from_lists": [)" + from_lists + "], ") +
           R"("teams": [ { "key": "mercedes", "vehicle": )" + (vehicle.empty() ? "null" : "\"" + vehicle + "\"") + R"(,
             "drivers": [ { "driver": "game/lewis_hamilton", "number": 44, "look": null } ] } ],
             "database": { "entrant_list": ")" +
           list + R"(", "scenario_stat_id": null, "content_sets": ["2025"],
             "looks": { "mercedes/lewis_hamilton": "x" } } })";
}

std::string dump(const content::Expansion &x)
{
    std::vector<std::string> lines;
    for (auto &w : x.engine.writes())
        lines.push_back(w.path + "\t" + std::to_string(w.tag) + "\t" + w.text + "\t" + w.registry);
    std::sort(lines.begin(), lines.end());
    std::string all;
    for (auto &l : lines)
        all += l + "\n";
    return all;
}

}

// Virtual boxes as 1.10 composed them lower to the rows they lowered to before a list the game loads could be
// composed (content/composed/virtual_pin.txt, written by origin/main's lowering at 1.10.128 with
// COMPOSED_PIN_WRITE=<path>): boxes an era.box opens, one made of other virtual lists, and that one's pieces, which no
// box opens and whose cars only they name.
void composed_pin_tests(const std::string &regs)
{
    registry::reset_store();
    auto &st = registry::store();
    st.set_order({"mod.vp"});
    st.set_validator(&registry::schema_validator());
    declare(regs, "1.10");
    std::string json = "{ " + cars_json("mod.vp", "vp_", {"car_a", "car_b"}) + R"(,
      "content.package": { "real": )" +
                       package("vp_real", false, "", "") + R"(, "one": )" + package("vp_one", true, "", "") + R"(, "two": )" +
                       package("vp_two", true, "", "") + R"(, "pick_a": )" + package("vp_pick_a", true, "mod.vp/car_a", "") +
                       R"(, "pick_b": )" + package("vp_pick_b", true, "mod.vp/car_b", "") + R"(, "mix": )" +
                       package("vp_mix", true, "", R"("vp_pick_a", "vp_pick_b", "vp_one")") + R"( },
      "era.box": { "one": { "package": "mod.vp/one" }, "two": { "package": "mod.vp/two" },
                   "mix": { "package": "mod.vp/mix" }, "real": { "package": "mod.vp/real" } } })";
    check(registry::load_data_file("mod.vp", "registry/content.json", json) == SWOFTY_ASSET_OK,
          "the pinned virtual boxes register");
    st.end_register();
    Db db;
    stock_package_rows(db);
    car_rows(db);
    apply::ids::Store ids;
    auto x = expand_on(db, st, ids);
    std::string now = dump(x);
    if (const char *out = std::getenv("COMPOSED_PIN_WRITE")) {
        std::ofstream(out, std::ios::binary) << now;
        std::printf("      composed pin written to %s (%zu bytes)\n", out, now.size());
        return;
    }
    std::string pinned = slurp("content/composed/virtual_pin.txt");
    check(!pinned.empty() && now == pinned, "virtual boxes and their composed lists lower to the pinned rows, byte for byte" +
                                                (now == pinned ? std::string() : "\n--- now ---\n" + now));
}

// A box on a list the game loads, composed of pieces only it names (no era.box opens them), beside a virtual box
// composed as in 1.10 of a list no box opens either.
void composed_list_tests(const std::string &regs)
{
    registry::reset_store();
    auto &st = registry::store();
    st.set_order({"mod.cl"});
    st.set_validator(&registry::schema_validator());
    declare(regs, "1.11");
    std::string box = package("cl_box", false, "mod.cl/car_c", R"("cl_piece_a", "cl_piece_b")");
    box.insert(box.rfind('}'), R"(, "drivers_by_seat": true )");
    std::string json = "{ " + cars_json("mod.cl", "cl_", {"car_a", "car_b", "car_c", "car_d"}) + R"(,
      "content.package": { "box": )" +
                       box + R"(, "piece_a": )" + package("cl_piece_a", true, "mod.cl/car_a", "") + R"(, "piece_b": )" +
                       package("cl_piece_b", true, "mod.cl/car_b", "") + R"(, "piece_c": )" +
                       package("cl_piece_c", true, "mod.cl/car_d", "") + R"(, "vbox": )" +
                       package("cl_vbox", true, "", R"("cl_piece_c")") + R"( },
      "era.box": { "box": { "package": "mod.cl/box" }, "vbox": { "package": "mod.cl/vbox" } } })";
    check(registry::load_data_file("mod.cl", "registry/content.json", json) == SWOFTY_ASSET_OK,
          "the composed list records register, drivers_by_seat with them");
    st.end_register();
    Db db;
    stock_package_rows(db);
    car_rows(db);
    apply::ids::Store ids;
    auto x = expand_on(db, st, ids);
    auto &e = x.engine;
    std::string all;
    for (auto &l : x.lines["content.package"])
        all += l + "\n";
    auto field = [&](const std::string &select, const char *name) -> std::string {
        auto at = e.resolve(select);
        return at ? e.text(*at + "." + name).value_or("(none)") : "(no row)";
    };
    auto vehicle = [&](const char *label) { return std::string(content::VEHICLES) + "[_metadata_=" + label + "]"; };
    std::string cars;
    for (const char *reg : {"vehicle", "vehicle.package"})
        for (auto &l : x.lines[reg])
            cars += l + "\n";
    check(field(vehicle("cl_car_b"), "available") == "True",
          "an added car that only the pieces of a loaded composed list name is set available (" +
              field(vehicle("cl_car_b"), "available") + ")\n" + cars);
    check(field(vehicle("cl_car_a"), "available") == "False",
          "the first virtual list's car is left to the game, which loads it in the host's copy of that list");
    check(field(vehicle("cl_car_c"), "available") == "False", "an added car a loaded list names is left to the game");
    check(field(vehicle("cl_car_d"), "available") == "False",
          "an added car of a list a virtual box composes is left as 1.10 left it");
    check(field(vehicle("mercedes_2025"), "available") == "False", "a stock car is never set available");
    check(field(std::string(content::PACKAGES) + "[_metadata_=gt]", "available") == "True",
          "the added package of those cars is set available");
    check(field(std::string(content::PACKAGES) + "[_metadata_=f1_2025]", "available") == "False",
          "the stock package is left as it is");
    check(all.find("composed lists: 1 vehicle(s) and 1 package(s) only their pieces name set available") != std::string::npos,
          "the availability is logged");
    auto scenario = [&](const char *list) {
        return e.resolve(std::string(content::SCENARIOS) + "[_metadata_=" + list + "]").has_value();
    };
    auto category = [&](const char *list) {
        return e.resolve(std::string(content::CATEGORY) + ".value[_metadata_=" + list + "]").has_value();
    };
    auto board = [&](const char *list) {
        return e.resolve(std::string(content::LEADERBOARD_ROWS) + "[_metadata_=swofty_" + list + "]").has_value();
    };
    check(!scenario("cl_piece_a") && !scenario("cl_piece_b") && !category("cl_piece_a") && !category("cl_piece_b"),
          "pieces of a loaded composed list get no scenario row or category value");
    check(!board("cl_piece_a") && !board("cl_piece_b"), "pieces of a loaded composed list get no leaderboard");
    check(scenario("cl_piece_c") && category("cl_piece_c") && board("cl_piece_c"),
          "a list a virtual box composes keeps them, as in 1.10");
    check(scenario("cl_box") && category("cl_box") && scenario("cl_vbox") && category("cl_vbox"),
          "the composed boxes, loaded or virtual, keep theirs");
    check(all.find("a piece of a composed list (no scenario, category value or leaderboard)") != std::string::npos,
          "a piece says so in its line");
    std::set<std::string> counted;
    auto n = e.instance_count("entrants.entrant_lists", "entrant_list").value_or(0);
    for (int64_t i = 0; i < n; i++)
        counted.insert(e.text("entrants.entrant_lists.entrant_list_" + std::to_string(i) + "._metadata_").value_or(""));
    check(counted.count("cl_box") && !counted.count("cl_piece_a") && !counted.count("cl_piece_b") && !counted.count("cl_vbox") &&
              counted.count(content::VIRTUAL_HOST_LIST),
          "the loaded composed box stays counted, the virtual lists move above the count");
}

// Pieces a pick swaps in later ("piece": true): a virtual list no from_lists names is still a piece, with no scenario,
// category value or leaderboard, and its car set available; one an era.box opens stays a box.
void marked_piece_tests(const std::string &regs)
{
    registry::reset_store();
    auto &st = registry::store();
    st.set_order({"mod.mp"});
    st.set_validator(&registry::schema_validator());
    declare(regs, "1.11");
    auto marked = [](std::string pkg) {
        pkg.insert(pkg.rfind('}'), R"(, "piece": true )");
        return pkg;
    };
    std::string json = "{ " + cars_json("mod.mp", "mp_", {"car_a", "car_b", "car_c"}) + R"(,
      "content.package": { "box": )" +
                       package("mp_box", false, "mod.mp/car_c", R"("mp_piece_a")") + R"(, "piece_a": )" +
                       marked(package("mp_piece_a", true, "mod.mp/car_a", "")) + R"(, "spare": )" +
                       marked(package("mp_spare", true, "mod.mp/car_b", "")) + R"(, "opened": )" +
                       marked(package("mp_opened", true, "", "")) + R"( },
      "era.box": { "box": { "package": "mod.mp/box" }, "opened": { "package": "mod.mp/opened" } } })";
    check(registry::load_data_file("mod.mp", "registry/content.json", json) == SWOFTY_ASSET_OK, "pieces marked piece register");
    st.end_register();
    Db db;
    stock_package_rows(db);
    car_rows(db);
    apply::ids::Store ids;
    auto x = expand_on(db, st, ids);
    auto &e = x.engine;
    auto scenario = [&](const char *list) {
        return e.resolve(std::string(content::SCENARIOS) + "[_metadata_=" + list + "]").has_value();
    };
    auto category = [&](const char *list) {
        return e.resolve(std::string(content::CATEGORY) + ".value[_metadata_=" + list + "]").has_value();
    };
    auto board = [&](const char *list) {
        return e.resolve(std::string(content::LEADERBOARD_ROWS) + "[_metadata_=swofty_" + list + "]").has_value();
    };
    check(!scenario("mp_spare") && !category("mp_spare") && !board("mp_spare"),
          "a marked piece no from_lists names gets no scenario row, category value or leaderboard");
    check(!scenario("mp_piece_a") && !category("mp_piece_a"), "a marked piece the box names is a piece too");
    check(scenario("mp_opened") && category("mp_opened"), "a marked list an era.box opens stays a box");
    auto at = e.resolve(std::string(content::VEHICLES) + "[_metadata_=mp_car_b]");
    check(at && e.text(*at + ".available").value_or("") == "True", "the car only a marked piece names is set available");
}
