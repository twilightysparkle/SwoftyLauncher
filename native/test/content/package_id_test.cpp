#include "core/apply/content/boot_ahead.hpp"
#include "core/apply/content/boot.hpp"
#include "core/apply/content/box_assets_lower.hpp"
#include "core/apply/ids.hpp"

#include <cstdio>
#include <map>

using namespace swofty_core;
using swofty::json::Value;
namespace content = apply::content;
namespace ids = apply::ids;

static int failures = 0;

static void check(bool ok, const std::string &what)
{
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what.c_str());
    failures += !ok;
}

static const char *TABLE = "entrants.vehicles.vehicle_packages";

static std::map<std::string, std::string> table_with(const std::vector<int64_t> &stat_ids)
{
    std::map<std::string, std::string> db;
    db[std::string(TABLE) + "._vehicle_package_instancecount_"] = std::to_string(stat_ids.size());
    for (std::size_t i = 0; i < stat_ids.size(); i++) {
        std::string at = std::string(TABLE) + ".vehicle_package_" + std::to_string(i);
        db[at + ".stat_id"] = std::to_string(stat_ids[i]);
        db[at + "._metadata_"] = "row" + std::to_string(i);
    }
    return db;
}

static content::PoolScan scan_of(const std::map<std::string, std::string> &db)
{
    auto text = [&db](const std::string &path) -> std::optional<std::string> {
        auto it = db.find(path);
        return it == db.end() ? std::nullopt : std::optional<std::string>(it->second);
    };
    for (auto &s : content::scan_pools(text))
        if (s.registry == "vehicle.package")
            return s;
    return {};
}

static void load_pool(const content::PoolScan &scan)
{
    ids::store().clear();
    ids::Pool pool;
    if (!scan.holes.empty())
        pool.ranges = scan.holes;
    else if (scan.lo <= scan.hi)
        pool.ranges.push_back({scan.lo, scan.hi});
    ids::store().define_pool(scan.registry, pool);
    ids::store().hold(scan.registry, scan.used);
}

static content::StatIds allocator()
{
    return [](const std::string &registry, const std::string &id, int64_t pin) -> int64_t {
        if (pin >= 0)
            return ids::store().pin(registry, id, pin, "2026-11-06").id;
        return ids::store().allocate(registry, id, "2026-11-06").id;
    };
}

// A car built on the stock ferrari, whose package is `package`, lowered as the boot lowers it, then a livery, a garage
// item and a box asset of another addon for it: none may name a file, since its paths would be the stock car's.
static void writes_nothing(const Value &package_record, const std::string &why)
{
    const std::string pkg_id = "a.cars/gp2", car_id = "a.cars/car";
    content::Dropped dropped;
    content::Plan p;
    content::lower_vehicle_package(pkg_id, package_record, p, allocator());
    check(p.ops.size() == 0 && p.refused == 1, why + ": the package is left out");
    dropped.insert(pkg_id);

    const Value car = Value::object({{"label", Value("gp2_car")},
                                     {"donor", Value("game/ferrari")},
                                     {"package", Value(pkg_id)},
                                     {"ai", Value::object({{"asset_filename", Value("gp2_asset")}})}});
    const Value box = Value::object(
        {{"teams",
          Value::array({Value::object({{"key", Value("one")}, {"team", Value("game/one")}, {"vehicle", Value(car_id)}})})}});
    content::Lookup lookup = [&](const std::string &registry, const std::string &id) -> const Value * {
        if (registry == "vehicle" && id == car_id)
            return &car;
        return registry == "content.package" && id == "a.cars/box" ? &box : nullptr;
    };
    content::Source source = [](const std::string &) -> std::optional<content::Stock> { return std::nullopt; };
    content::Plan v;
    content::lower_vehicle(car_id, car, lookup, source, v, {}, &dropped);
    check(v.donor_files == "gp2_car", why + ": the car keeps the donor's files");
    dropped.insert(content::drop_key("files", v.donor_files));

    const std::string row = std::string(content::VEHICLES) + "[_metadata_=gp2_car]";
    const std::map<std::string, std::string> db = {{row + ".vehicle_package", "f1_2025"},
                                                   {row + ".asset_filename", "ferrari"},
                                                   {std::string(content::PACKAGES) + "[_metadata_=f1_2025].resource_path",
                                                    "f1_2025_vehicle_package/teams/[FILENAME]/wep/[FILENAME]"}};
    content::Read read = [&](const std::string &path) -> std::optional<std::string> {
        auto it = db.find(path);
        return it == db.end() ? std::nullopt : std::optional<std::string>(it->second);
    };
    check(content::car_paths("gp2_car", read).ok(), why + ": without the guard its paths would be the stock ferrari's");

    content::Plan livery, garage, assets;
    content::lower_livery("b.liveries/look", Value::object({{"archive", Value("look.erp")}, {"textures", Value("look")}}),
                          {car_id}, lookup, read, livery, {}, nullptr, &dropped);
    check(livery.groups.empty() && livery.folders.empty() && livery.redirects.empty() && livery.ops.size() == 0,
          why + ": a livery writes and redirects nothing");
    content::lower_garage("b.liveries/garage",
                          Value::object({{"package", Value("a.cars/box")}, {"entry", Value("one")}, {"textures", Value("g")}}),
                          lookup, read, garage, &dropped);
    check(garage.garages.empty() && garage.refused == 1, why + ": nor does its garage art");
    content::lower_box_assets("b.liveries/kit", Value::object({{"package", Value("a.cars/box")}, {"textures", Value("kit")}}),
                              lookup, read, assets, &dropped);
    check(assets.garages.empty() && assets.refused == 1, why + ": nor a box asset");
}

static Value package(int64_t pin = -1)
{
    Value rec = Value::object(
        {{"donor", Value("game/f1_2025")}, {"resource_path", Value("sw_2022_vehicle_package/teams/[FILENAME]/wep/[FILENAME]")}});
    if (pin >= 0)
        rec["stat_id"] = Value(pin);
    return rec;
}

static bool wrote_stat_id(const content::Plan &p, int64_t want)
{
    for (std::size_t i = 0; i < p.ops.size(); i++) {
        const Value &op = p.ops[i];
        if (op["op"].as_string() == std::string("add-row") && op["set"]["stat_id"].is_string() &&
            std::string(op["set"]["stat_id"].as_string()) == std::to_string(want))
            return true;
    }
    return false;
}

int main()
{
    const std::string id = "swofty.swofty-seasons-2022/ferrari";
    {
        std::vector<int64_t> full;
        for (int64_t i = 0; i <= 254; i++)
            full.push_back(i);
        content::PoolScan scan = scan_of(table_with(full));
        check(scan.lo == 255 && scan.hi == 254, "a table that holds id 254 leaves an empty pool");
        load_pool(scan);
        ids::Result r = ids::store().allocate("vehicle.package", id, "2026-11-06");
        check(r.id < 0 && r.how == "full", "an unpinned package finds no id in the empty pool");
        check(r.line.find("the pool  is") == std::string::npos && r.line.find("no free id") != std::string::npos,
              "and the refusal names the pool instead of printing an empty name");
        content::Plan p;
        content::lower_vehicle_package(id, package(), p, allocator());
        check(p.ops.size() == 0 && p.refused == 1, "the package lowers to no rows and counts as refused");
        check(!p.lines.empty() && p.lines.back().find(id) != std::string::npos &&
                  p.lines.back().find("left out") != std::string::npos,
              "and the line names the record");
    }
    {
        content::PoolScan scan = scan_of(table_with({0, 1, 2, 70, 138}));
        check(scan.lo == 59 && scan.hi == 254 && scan.holes.size() == 3,
              "a table with room leaves the ids from 59 up that no row holds");
        load_pool(scan);
        content::Plan p;
        content::lower_vehicle_package(id, package(), p, allocator());
        check(p.refused == 0 && p.ops.size() == 2 && wrote_stat_id(p, 59), "an unpinned package takes the first free id, 59");
    }
    std::vector<int64_t> stock;
    for (int64_t i = 2; i <= 58; i++)
        stock.push_back(i);
    {
        content::PoolScan scan = scan_of(table_with(stock));
        check(scan.holes.size() == 1 && scan.holes[0] == std::make_pair<int64_t, int64_t>(59, 254),
              "the stock table leaves 59 to 254, as before");
        load_pool(scan);
        ids::Result a = ids::store().allocate("vehicle.package", id, "2026-11-06");
        ids::Result b = ids::store().allocate("vehicle.package", id + "2", "2026-11-06");
        check(a.id == 59 && b.id == 60, "and a fresh profile gets 59, 60 in order");
    }
    {
        std::vector<int64_t> pinned = stock;
        for (int64_t i = 230; i <= 254; i++)
            pinned.push_back(i);
        content::PoolScan scan = scan_of(table_with(pinned));
        check(scan.holes.size() == 1 && scan.holes[0] == std::make_pair<int64_t, int64_t>(59, 229),
              "ids pinned at 230 to 254 leave 59 to 229");
        check(scan.lo == 59 && scan.hi == 229, "and the pool's bounds say so");
        load_pool(scan);
        content::Plan p;
        content::lower_vehicle_package(id, package(), p, allocator());
        check(p.refused == 0 && wrote_stat_id(p, 59), "a package then takes 59 instead of being refused");
        check(apply::content::pool_text(scan).find("59-229 (171 free;") == 0 &&
                  apply::content::pool_text(scan).find("highest 254") != std::string::npos,
              "and the pool line gives the free count and the table's highest id");
    }
    {
        content::PoolScan scan = scan_of(table_with({2, 3, 6, 58}));
        check(scan.holes.size() == 1 && scan.holes[0].first == 59, "a hole inside the stock range (4, 5, 7 to 57) is not used");
    }
    {
        content::PoolScan scan = scan_of(table_with({2, 58, 60, 61, 70}));
        check(scan.holes.size() == 3 && scan.holes[0] == std::make_pair<int64_t, int64_t>(59, 59) &&
                  scan.holes[1] == std::make_pair<int64_t, int64_t>(62, 69) && scan.holes[2].first == 71,
              "holes above 58 between rows are used");
        load_pool(scan);
        ids::Result a = ids::store().allocate("vehicle.package", id, "2026-11-06");
        ids::Result b = ids::store().allocate("vehicle.package", id + "2", "2026-11-06");
        check(a.id == 59 && b.id == 62, "and are handed out lowest first");
    }
    {
        load_pool(scan_of(table_with(stock)));
        ids::store().pin("vehicle.package", "other/pkg", 59, "2026-11-06");
        ids::Result r = ids::store().allocate("vehicle.package", id, "2026-11-06");
        check(r.id == 60, "an id ids.json already gave to another record is skipped");
    }
    {
        std::vector<int64_t> top;
        for (int64_t i = 59; i <= 254; i++)
            top.push_back(i);
        content::PoolScan scan = scan_of(table_with(top));
        check(scan.holes.empty() && scan.lo == 255 && scan.hi == 254,
              "a table that holds every id from 59 up leaves no pool, whatever is free below");
        load_pool(scan);
        ids::Result r = ids::store().allocate("vehicle.package", id, "2026-11-06");
        check(r.id < 0 && r.how == "full" && r.line.find("refused") != std::string::npos, "and a package is refused as before");
    }
    {
        std::map<std::string, std::string> db = table_with({0, 1, 2, 150});
        content::PoolScan scan = scan_of(db);
        check(scan.used.count(150) && scan.used[150] == "row3", "an id another addon's add-row gave is in the scan");
        ids::store().clear();
        ids::Pool pool;
        pool.ranges.push_back({148, 152});
        ids::store().define_pool("vehicle.package", pool);
        ids::store().hold("vehicle.package", {{148, "a"}, {149, "b"}, {150, "c"}, {151, "d"}});
        ids::Result r = ids::store().allocate("vehicle.package", id, "2026-11-06");
        check(r.id == 152, "ids the database holds are skipped by the allocator");
        ids::Result more = ids::store().allocate("vehicle.package", id + "2", "2026-11-06");
        check(more.id < 0, "and when they are all held the allocator refuses");
    }
    {
        load_pool(scan_of(table_with({0, 1, 2})));
        content::Plan p;
        content::lower_vehicle_package(id, package(300), p, allocator());
        check(p.ops.size() == 0 && p.refused == 1, "a pin above 254 is left out");
        content::Plan q;
        content::lower_vehicle_package(id, package(200), q, allocator());
        check(q.refused == 0 && wrote_stat_id(q, 200), "a pin inside the byte is written as it is");
    }
    {
        content::Plan p;
        content::lower_vehicle_package(id, package(), p);
        check(p.refused == 0 && p.ops.size() == 2, "the planning pass, with no allocator, still counts the package's rows");
    }
    {
        Value car = Value::object({{"label", Value("sw22_ferrari")},
                                   {"donor", Value("game/ferrari")},
                                   {"package", Value(id)},
                                   {"ai", Value::object({{"asset_filename", Value("sw22_car")}})}});
        content::Lookup lookup = [](const std::string &, const std::string &) -> const Value * { return nullptr; };
        content::Source source = [](const std::string &) -> std::optional<content::Stock> { return std::nullopt; };
        auto package_of = [&](const content::Dropped *dropped) {
            content::Plan p;
            content::lower_vehicle("swofty.swofty-seasons-2022/ferrari_car", car, lookup, source, p, {}, dropped);
            for (std::size_t i = 0; i < p.ops.size(); i++)
                if (p.ops[i]["op"].as_string() == std::string("add-row")) {
                    check(p.ops[i]["set"]["asset_filename"].is_string() == p.ops[i]["set"]["vehicle_package"].is_string(),
                          "the car's own AI asset goes in only with its own package");
                    return std::make_pair(p.ops[i]["set"]["vehicle_package"].is_string(), p.lines.back());
                }
            return std::make_pair(false, std::string());
        };
        auto kept = package_of(nullptr);
        check(kept.first, "a vehicle names its package");
        content::Dropped dropped = {id};
        auto fell = package_of(&dropped);
        check(!fell.first && fell.second.find("left out") != std::string::npos,
              "a vehicle whose package was left out keeps its donor's package");
    }
    const std::map<int64_t, std::string> held = {{59, "vehicle_package_92"}};
    auto boot = [&](const std::string &kept, int64_t hi) {
        ids::store().clear();
        ids::store().load(R"({"version":1,"ids":{"vehicle.package":{)" + kept + "}}}");
        ids::store().define_pool("vehicle.package", {{{59, hi}}});
        ids::store().hold("vehicle.package", held);
    };
    const std::string three = R"("a/gp2":{"id":59},"b/one":{"id":60},"c/two":{"id":61})";
    {
        boot(three, 61);
        ids::Result r = ids::store().recheck("vehicle.package", "a/gp2", "gp2", "2026-12-31");
        check(r.id < 0 && r.how == "full" && r.line.find("no free id, so it gives up 59") != std::string::npos,
              "with every id taken, a package kept on a database row's id gives it up: " + r.line);
        check(ids::store().get("vehicle.package", "a/gp2").id < 0 && ids::store().dirty(), "and no longer holds it");
        content::Plan p;
        content::lower_vehicle_package("a/gp2", package(), p, allocator());
        check(p.ops.size() == 0 && p.refused == 1, "so the package is left out");
        check(p.status.size() == 1 && p.status[0] == content::PACKAGE_SLOTS_FULL, "and the player is told why");
        check(ids::store().get("vehicle.package", "b/one").id == 60 && ids::store().get("vehicle.package", "c/two").id == 61,
              "while the packages without a clash keep their ids");
    }
    {
        boot(R"("a/gp2":{"id":59},"b/one":{"id":60})", 61);
        ids::Result r = ids::store().recheck("vehicle.package", "a/gp2", "gp2", "2026-12-31");
        check(r.id == 61 && r.how == "moved", "with one id free the package moves to it");
        check(ids::store().get("vehicle.package", "b/one").id == 60, "and the other keeps its id");
    }
    {
        boot(R"("b/one":{"id":60},"c/two":{"id":61})", 61);
        const std::string before = ids::store().dump();
        ids::store().recheck("vehicle.package", "b/one", "one", "2026-12-31");
        ids::store().recheck("vehicle.package", "c/two", "two", "2026-12-31");
        check(ids::store().dump() == before && !ids::store().dirty(), "a full pool with no clash changes nothing");
    }
    {
        boot(three, 61);
        ids::Result r = ids::store().pin("vehicle.package", "d/pinned", 59, "2026-12-31", "pinned");
        check(r.id < 0 && r.how == "full", "a pinned package on a row's id with no id free gets none");
        check(ids::store().pin("vehicle.package", "d/pinned", 59, "2026-12-31").id < 0,
              "nor when the boot asks again without the row's name");
        ids::store().hold("vehicle.package", {});
        check(ids::store().pin("vehicle.package", "d/pinned", 59, "2026-12-31").id == 59,
              "and gets its id back once no row holds it");
    }
    {
        boot(three, 61);
        ids::store().set_live("vehicle.package", {"a/gp2", "b/one"});
        ids::Result r = ids::store().recheck("vehicle.package", "a/gp2", "gp2", "2026-12-31");
        check(r.id == 61 && r.how == "moved", "with the pool full a moved package takes the id of a record that is off");
        check(ids::store().get("vehicle.package", "c/two").id < 0, "which gives it up");
    }
    {
        boot("", 61);
        ids::store().reserve({{"vehicle.package", {60, 61}}});
        check(ids::store().spare_json(R"({"vehicle.package":[60,61]})"), "two reserved ids are listed");
        int got = 0;
        for (int turn = 0; turn < 8; turn++) {
            const std::string p = turn % 2 ? "b" : "a";
            ids::store().set_live("vehicle.package", {p + "/one", p + "/two"});
            const int64_t one = ids::store().allocate("vehicle.package", p + "/one", "2026-12-31").id;
            const int64_t two = ids::store().allocate("vehicle.package", p + "/two", "2026-12-31").id;
            got += (one == 60 || one == 61) && (two == 60 || two == 61) && one != two;
        }
        check(got == 8, "two profiles by turns each get the borrowed ids every time: " + std::to_string(got));
        check(ids::store().ids_of("vehicle.package").size() == 2, "and ids.json never holds more than the two");
        ids::store().set_live("vehicle.package", {"b/two", "c/more", "d/late"});
        check(ids::store().allocate("vehicle.package", "c/more", "2026-12-31").id == 60,
              "a record whose add-on is off gives its borrowed id to a new one");
        check(ids::store().allocate("vehicle.package", "d/late", "2026-12-31").id < 0,
              "while the borrowers that are on keep theirs");
    }
    {
        auto full = [&](const std::string &kept, const std::string &spare) {
            boot(kept, 63);
            ids::store().reserve({{"vehicle.package", {62, 63}}});
            if (!spare.empty())
                check(ids::store().spare_json(spare), "the launcher's list of ids to give away reads");
        };
        const std::string one = R"("b/one":{"id":60},"c/two":{"id":61})";
        full(one, "");
        check(ids::store().allocate("vehicle.package", "d/new", "2026-12-31").id < 0,
              "a reserved row id is not given away unless the launcher lists it");
        full(one, R"({"vehicle.package":[59,63,62]})");
        ids::Result r = ids::store().allocate("vehicle.package", "d/new", "2026-12-31");
        check(r.id == 63 && r.line.find("not in this build") != std::string::npos,
              "a full pool takes the first listed id no row and no record holds: " + r.line);
        check(ids::store().allocate("vehicle.package", "e/next", "2026-12-31").id == 62, "then the next one");
        check(ids::store().allocate("vehicle.package", "f/last", "2026-12-31").id < 0, "and then there is none");
        check(ids::store().pin("vehicle.package", "d/new", 63, "2026-12-31").id == 63, "a borrowed id is kept");
        ids::store().hold("vehicle.package", {{59, "vehicle_package_92"}, {63, "the_addon_back"}});
        ids::Result back = ids::store().recheck("vehicle.package", "d/new", "new", "2026-12-31");
        check(back.id < 0 && ids::store().get("vehicle.package", "d/new").id < 0,
              "when the row's add-on is back the borrower gives the id up: " + back.line);
        full(R"("b/one":{"id":60})", R"({"vehicle.package":[63]})");
        check(ids::store().allocate("vehicle.package", "d/new", "2026-12-31").id == 61,
              "an id nothing keeps is used before a reserved one");
    }
    {
        load_pool(scan_of(table_with({0, 1, 2})));
        writes_nothing(package(300), "a pin above 254");
        ids::store().clear();
        ids::store().define_pool("vehicle.package", {{{59, 59}}});
        ids::store().pin("vehicle.package", "c/taken", 59, "2026-12-31");
        writes_nothing(package(), "a full pool and a new record");
        ids::store().clear();
        ids::store().define_pool("vehicle.package", {{{59, 59}}});
        ids::store().hold("vehicle.package", {{59, "vehicle_package_92"}});
        ids::store().pin("vehicle.package", "a.cars/gp2", 59, "2026-12-31", "gp2");
        writes_nothing(package(59), "a pinned id a row holds");
    }
    {
        ids::store().clear();
        ids::store().define_pool("vehicle.package", {{{59, 59}}});
        ids::store().pin("vehicle.package", "off/pkg", 59, "2026-12-31");
        ids::store().hold("vehicle.package", {{60, "vehicle_package_92"}});
        ids::store().set_live("vehicle.package", {"d/pinned"});
        ids::Result r = ids::store().pin("vehicle.package", "d/pinned", 60, "2026-12-31", "pinned");
        check(r.id == 59 && r.how == "moved" && ids::store().get("vehicle.package", "off/pkg").id < 0,
              "a pinned package takes the id of an addon that is off, as an allocation would");
    }
    return failures ? 1 : 0;
}
