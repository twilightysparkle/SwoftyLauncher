#pragma once

#include "core/apply/content/box_world.hpp"

#include <swofty/json.hpp>

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

// Turns the effective records of the content registries (content.package, era.box, vehicle,
// vehicle.package, engine_sound) into the database changes the game needs, in the operation format of
// a database operation file (add-row, set, list-append, put-record): the same rows Classic Seasons'
// build operations make. Pure: the stock records a copy reads come from a Source, so the host test
// runs it against the stock database file and the core against the database the game loads. Stat ids
// come from a StatIds callback: a record's explicit stat_id is pinned, "auto" is allocated from the
// table's pool (scan_pools). Without a callback an explicit stat_id is written as it is, and a copy without
// one keeps the build operations' rule (the table's highest id plus one).

namespace swofty_core::apply::content {

using Value = swofty::json::Value;

struct Stock {
    int tag = -1;
    std::string text;
};

using Source = std::function<std::optional<Stock>(const std::string &key)>;
using Lookup = std::function<const Value *(const std::string &registry, const std::string &id)>;
using StatIds = std::function<int64_t(const std::string &registry, const std::string &id, int64_t pin)>;
using Read = std::function<std::optional<std::string>(const std::string &path)>;

inline constexpr const char *SCENARIO_IDS = "content.package.scenario";
inline constexpr const char *LEADERBOARD_IDS = "content.package.leaderboard";
inline constexpr const char *LEADERBOARD_TABLE = "leaderboards";
inline constexpr const char *LEADERBOARD_ROWS = "leaderboards.leaderboard_descriptor";
inline constexpr const char *LEADERBOARD_SOURCE = "classic";

struct Redirect {
    std::string path, file, addon, id;
};

struct Group {
    std::string group, tmpl, erp, file, addon, id;
    std::vector<std::string> common;
    std::string registry = "livery";
};

struct Folder {
    std::string game_dir, file, addon, id;
};

struct GarageArt {
    std::string id, addon, package, team, folder, root, game_path;
    std::string registry = "team.garage"; // or track.sponsors / content.box_assets (box_assets_lower.hpp)
    std::string kind, archive;            // content.box_assets: what it dresses; a ready archive of the addon instead of a folder
    std::string box;                      // kind scene: the box (entrant list) whose sessions read the archive first
    bool srgb = true;
    std::vector<std::string> vehicles, groups, prefixes; // prefixes: the eaid names the archive may hold (empty: any)
};

struct Owned {
    std::string label, id;
    bool owned = true;
};

struct Box {
    std::string id, entrant_list, title, image, literal;
    int order = 0;
    std::string time_trial;
    uint32_t only = 0;
};

struct LogoImage {
    std::string array, key, file, stock, context, addon, id, team;
    bool fallback = false;
};

struct Plan {
    std::string owner;
    std::vector<std::string> owners;
    Value ops = Value::array();
    Value fields = Value::object();
    std::vector<Redirect> redirects;
    std::vector<Box> boxes;
    std::vector<Group> groups;
    std::vector<Folder> folders;
    std::vector<Owned> owned;
    std::vector<LogoImage> logos;
    std::vector<GarageArt> garages;
    std::vector<std::pair<std::string, std::string>> texts;
    std::vector<std::string> lines;
    std::vector<std::string> status;
    std::vector<std::string> virtual_lists;
    // The row label of a car that keeps its donor's files (lower_vehicle).
    std::string donor_files;
    std::size_t keys = 0;
    std::size_t refused = 0;
};

inline constexpr const char *AUDIO_BUNDLES = "audio.audio_bundle_settings.audio_bundle_settings";
inline constexpr const char *AUDIO_CARS = "audio.audio_car_data";
inline constexpr const char *VEHICLES = "entrants.vehicles.vehicle";
inline constexpr const char *PACKAGES = "entrants.vehicles.vehicle_packages.vehicle_package";
inline constexpr const char *SETUP_PRESETS = "car_setup.presets.vehicle_package_setups";
inline constexpr const char *ENTRANTS = "entrants.entrant_lists.entrants.entrant";
inline constexpr const char *STANDINGS = "entrants.standings.standings";
inline constexpr const char *LISTS = "entrants.entrant_lists.entrant_list";
// The list the core fills on a press of a box whose entrant list is virtual (era_picker.cpp, VIRTUAL_HOST).
inline constexpr const char *VIRTUAL_HOST_LIST = "swofty_virtual_list";
inline constexpr const char *SCENARIOS = "game_setup.scenarios.scenario";
inline constexpr const char *SETUP_ROW = "entrants.entrant_setup_modes.entrant_setup_mode";
// The lists one entrant setup mode field (entrant_lists, selectable_entrant_lists) can name. The game's parser
// (Sess_Parse_EntrantSetupMode) appends each name into a 32-slot array with no bound check: a 33rd name lands on
// the count, and Sess_Register_EntrantSetupMode's copy then crashes the boot (F1_25.exe+0x537b1a6 on 1.0.145).
inline constexpr std::size_t SETUP_MODE_LISTS = 32;
inline constexpr const char *CATEGORY = "options_system.options.multiplayer.options_folder_2.option[_metadata_=category]";

inline constexpr const char *AUDIO_CAR_FIELDS[] = {"_metadata_",
                                                   "bundle_name",
                                                   "detonations_category",
                                                   "safety_car",
                                                   "cabin_radio",
                                                   "left_right_panning",
                                                   "frontwing_offset_x",
                                                   "frontwing_offset_y",
                                                   "frontwing_offset_z",
                                                   "rearwing_offset_x",
                                                   "rearwing_offset_y",
                                                   "rearwing_offset_z",
                                                   "windscreen_offset_x",
                                                   "windscreen_offset_y",
                                                   "windscreen_offset_z",
                                                   "engine_offset_x",
                                                   "engine_offset_y",
                                                   "engine_offset_z",
                                                   "engine_rotation_y",
                                                   "exhaust_offset_x",
                                                   "exhaust_offset_y",
                                                   "exhaust_offset_z",
                                                   "exhaust_rotation_y",
                                                   "cabin_offset_x",
                                                   "cabin_offset_y",
                                                   "cabin_offset_z",
                                                   "cabin_rotation_y",
                                                   "gearbox_offset_x",
                                                   "gearbox_offset_y",
                                                   "gearbox_offset_z",
                                                   "gearbox_rotation_y",
                                                   "braking_slowdown",
                                                   "engine_braking_scale",
                                                   "exhaust_braking_scale",
                                                   "engine_downshift_load_lag",
                                                   "exhaust_downshift_load_lag",
                                                   "engine_torque_throttle_mixer",
                                                   "exhaust_torque_throttle_mixer",
                                                   "judder_wobble_scale",
                                                   "surface_load_wobble_scale",
                                                   "off_load_decell_attenuation_idle",
                                                   "off_load_decell_attenuation_redline",
                                                   "throttle_blend_power_base"};

inline constexpr const char *AUDIO_BUNDLE_FIELDS[] = {"_metadata_", "bundle_name", "era", "engine", "exhaust", "cabin"};
inline constexpr const char *SCENARIO_FIELDS[] = {"_metadata_", "display_name", "entrant_list",           "game_setup_mode",
                                                  "race_class", "statId",       "use_custom_vehicle_spec"};
inline constexpr const char *CATEGORY_FIELDS[] = {
    "_metadata_", "confirmation_dialogue", "description_override", "game_value", "is_default",
    "loc_tag",    "loc_tag_alternate",     "vr_is_default"};

// Records a copied row adds, by the table it copies in (the fields of the stock rows the copies come from,
// from tools/gamedb/catalog/keys.tsv.gz and the operation files' field lists).
inline std::size_t row_keys(const std::string &table)
{
    static const std::map<std::string, std::size_t> sizes = {
        {"audio.audio_bundle_settings", 6},
        {"entrants.vehicles", 40},
        {"entrants.vehicles.vehicle_packages", 30},
        {"car_setup.presets", 421},
        {"entrants.entrant_lists.entrants", 12},
        {"entrants.standings", 23},
        {"entrants.entrant_lists", 190},
        {"game_setup.scenarios", 7},
        {"drs.drs_allowed_lap", 8},
        {"leaderboards", 3},
        {"game_setup.branding", 90},
        {"game_modes", 187},
        {"championships", 87},
        {"options_system.options.multiplayer.options_folder_2.option[_metadata_=category]", 8}};
    auto it = sizes.find(table);
    return it == sizes.end() ? 16 : it->second;
}

inline std::string key_of(std::string_view id)
{
    auto slash = id.rfind('/');
    return std::string(slash == std::string_view::npos ? id : id.substr(slash + 1));
}

inline std::string addon_of(std::string_view id)
{
    auto slash = id.rfind('/');
    return slash == std::string_view::npos ? std::string() : std::string(id.substr(0, slash));
}

inline constexpr const char *NATIONALITIES = "entrants.nationality.nationality";
inline constexpr const char *DEFAULT_NATIONALITY = "default";

// The game resolves a driver's or team's nationality label to its entrants.nationality row while it loads the
// entrants, and a label with no row there reads a junk record and crashes the game on the way to the main menu.
inline std::string nationality_of(const Read &read, const std::string &label)
{
    if (!read("entrants.nationality._nationality_instancecount_"))
        return label;
    return read(std::string(NATIONALITIES) + "[_metadata_=" + label + "]._metadata_") ? label : std::string(DEFAULT_NATIONALITY);
}

inline std::string title_text(const Value &t)
{
    if (t.is_string())
        return std::string(t.as_string());
    if (t.is_object() && t["literal"].is_string())
        return std::string(t["literal"].as_string());
    return {};
}

inline int64_t pin_of(const Value &rec)
{
    return rec["stat_id"].is_int() && rec["stat_id"].as_int() >= 0 ? rec["stat_id"].as_int() : -1;
}

inline std::optional<int64_t> stat_of(const StatIds &stat, const char *registry, const std::string &id, int64_t pin)
{
    if (!stat)
        return pin >= 0 ? std::optional<int64_t>(pin) : std::nullopt;
    int64_t got = stat(registry, id, pin);
    return got >= 0 ? std::optional<int64_t>(got) : std::nullopt;
}

inline constexpr int64_t VEHICLE_PACKAGE_MAX = 254;
inline constexpr int64_t VEHICLE_PACKAGE_POOL_FIRST = 59;
// The game keeps a vehicle id in the high word of its (id << 16) | kind keys and in 14 bits where it packs one
// (0x3fff means none), as it does a driver id, so vehicle ids run to 16382 like driver ids.
inline constexpr int64_t VEHICLE_STAT_MAX = 16382;
// A team id is packed the same way: the entrant record keeps it in the high word of +0x58 with 0x3fff for no
// team, and team keys are ((id & 0x3fff) << 16) | id >> 14 (EntrantRecord, FacilityTeamData, TeamRenownData in re/db).
// 1023 was the old pool end, which a 76-season profile (about 890 added teams) runs past.
inline constexpr int64_t TEAM_STAT_MAX = 16382;

inline std::string text(const Value &v)
{
    if (v.is_string())
        return std::string(v.as_string());
    if (v.is_bool())
        return v.as_bool() ? "True" : "False";
    if (v.is_int())
        return std::to_string(v.as_int());
    if (v.is_double()) {
        char buf[64];
        std::snprintf(buf, sizeof buf, "%.17g", v.as_double());
        for (int p = 1; p <= 17; p++) {
            char shorter[64];
            std::snprintf(shorter, sizeof shorter, "%.*g", p, v.as_double());
            if (std::strtod(shorter, nullptr) == v.as_double())
                return shorter;
        }
        return buf;
    }
    return {};
}

inline std::string stem(std::string_view path)
{
    auto slash = path.find_last_of("/\\");
    std::string_view name = slash == std::string_view::npos ? path : path.substr(slash + 1);
    auto dot = name.rfind('.');
    return std::string(dot == std::string_view::npos ? name : name.substr(0, dot));
}

inline std::string hex(std::string_view s)
{
    static constexpr char digits[] = "0123456789abcdef";
    std::string out;
    out.reserve(s.size() * 2);
    for (unsigned char c : s) {
        out += digits[c >> 4];
        out += digits[c & 15];
    }
    return out;
}

inline void add_fields(Plan &plan, const char *table, const char *const *names, std::size_t n)
{
    Value list = Value::array();
    for (std::size_t i = 0; i < n; i++)
        list.push_back(Value(names[i]));
    plan.fields[table] = std::move(list);
}

inline Value add_row(const std::string &table, const std::string &from, Value set)
{
    return Value::object({{"op", "add-row"}, {"table", table}, {"from", from}, {"set", std::move(set)}});
}

inline Value set_op(const std::string &select, const std::string &field, const std::string &value)
{
    return Value::object({{"op", "set"}, {"select", select}, {"field", field}, {"value", value}});
}

inline Value append_op(const std::string &select, const std::string &field, const std::string &value)
{
    return Value::object({{"op", "list-append"}, {"select", select}, {"field", field}, {"value", value}});
}

inline void push_op(Plan &plan, Value op)
{
    plan.owners.push_back(plan.owner);
    plan.ops.push_back(std::move(op));
}

inline void push_row(Plan &plan, const std::string &table, const std::string &from, Value set)
{
    plan.keys += row_keys(table);
    push_op(plan, add_row(table, from, std::move(set)));
}

inline std::string bundle_name(const Value &sound)
{
    const Value &b = sound["bundle"];
    if (b.is_string())
        return stem(b.as_string());
    if (b.is_object() && b["stock"].is_string())
        return stem(b["stock"].as_string());
    return {};
}

inline void lower_engine_sound(const std::string &id, const Value &rec, Plan &plan)
{
    plan.owner = addon_of(id);
    const Value &b = rec["bundle"];
    std::string name = bundle_name(rec);
    if (name.empty()) {
        plan.lines.push_back("engine_sound " + id + ": no bundle; nothing applied");
        plan.refused++;
        return;
    }
    if (b.is_object()) {
        plan.lines.push_back("engine_sound " + id + ": stock bundle " + name + "; the game's row is used as is");
        return;
    }
    std::string from = rec["settings_from"].is_string() ? key_of(rec["settings_from"].as_string()) : name;
    Value set = Value::object({{"_metadata_", name}, {"bundle_name", name}});
    push_row(plan, "audio.audio_bundle_settings", std::string(AUDIO_BUNDLES) + "[_metadata_=" + from + "]", std::move(set));
    add_fields(plan, AUDIO_BUNDLES, AUDIO_BUNDLE_FIELDS, std::size(AUDIO_BUNDLE_FIELDS));
    plan.redirects.push_back({"audio/2025/bundles/" + name + ".bdl", std::string(b.as_string()), addon_of(id), id});
    plan.lines.push_back("engine_sound " + id + ": bundle " + name + ", settings from " + from);
}

inline constexpr const char *PACKAGE_SLOTS_FULL =
    "car package slots are full, so some cars show as the car they are based on, without their own liveries. Turn off "
    "a season addon to get them back";

inline void lower_vehicle_package(const std::string &id, const Value &rec, Plan &plan, const StatIds &stat = {})
{
    plan.owner = addon_of(id);
    std::string label = key_of(id);
    std::string donor = rec["donor"].is_string() ? key_of(rec["donor"].as_string()) : "f1_2025";
    std::string setups = rec["setups_from"].is_string() ? key_of(rec["setups_from"].as_string()) : donor;
    Value set = Value::object({{"_metadata_", label}});
    for (const char *field : {"resource_path", "blob_shadow_decal", "driver_animation_set", "ai_package_folder"})
        if (rec[field].is_string())
            set[field] = rec[field];
    set["has_cockpit_halo"] = rec["halo"].is_bool() ? text(rec["halo"]) : std::string("True");
    if (rec["aero_2026"].is_bool())
        set["is_26_aero_regulations"] = text(rec["aero_2026"]);
    auto sid = stat_of(stat, "vehicle.package", id, pin_of(rec));
    if ((!sid && stat) || (sid && *sid > VEHICLE_PACKAGE_MAX)) {
        plan.lines.push_back("vehicle.package " + id + ": " +
                             (sid ? "stat id " + std::to_string(*sid) : std::string("no stat id")) + " is outside 0-" +
                             std::to_string(VEHICLE_PACKAGE_MAX) +
                             ", which is all the game keeps for a vehicle package; the package is left out and its "
                             "cars keep the package of the car they are based on");
        if (!sid)
            plan.status.push_back(PACKAGE_SLOTS_FULL);
        plan.refused++;
        return;
    }
    if (sid)
        set["stat_id"] = std::to_string(*sid);
    push_row(plan, "entrants.vehicles.vehicle_packages", std::string(PACKAGES) + "[_metadata_=" + donor + "]", std::move(set));
    push_row(plan, "car_setup.presets", std::string(SETUP_PRESETS) + "[_metadata_=" + setups + "_vehicle_package]",
             Value::object({{"_metadata_", label + "_vehicle_package"}}));
    plan.lines.push_back("vehicle.package " + id + ": row " + label + " from " + donor + ", setups from " + setups +
                         (sid ? ", stat id " + std::to_string(*sid) : std::string()));
}

using Dropped = std::set<std::string>;

inline std::string drop_key(const char *registry, const std::string &id) { return std::string(registry) + "|" + id; }

inline void lower_vehicle(const std::string &id, const Value &rec, const Lookup &lookup, const Source &source, Plan &plan,
                          const StatIds &stat = {}, const Dropped *dropped = nullptr)
{
    plan.owner = addon_of(id);
    std::string label = rec["label"].is_string() ? std::string(rec["label"].as_string()) : key_of(id);
    if (!rec["donor"].is_string()) {
        plan.lines.push_back("vehicle " + id + ": no donor; nothing applied");
        plan.refused++;
        return;
    }
    std::string donor = key_of(rec["donor"].as_string());
    Value set = Value::object({{"_metadata_", label}});
    if (rec["performance_tier"].is_number())
        set["performance_tier"] = text(rec["performance_tier"]);
    if (rec["tyre_wear_scale"].is_number())
        set["tyre_wear_scale"] = text(rec["tyre_wear_scale"]);
    std::string left_out;
    bool keeps_donor = false;
    if (rec["package"].is_string()) {
        if (dropped && dropped->count(std::string(rec["package"].as_string()))) {
            left_out = std::string(rec["package"].as_string());
            keeps_donor = true;
        } else
            set["vehicle_package"] = key_of(rec["package"].as_string());
    } else
        keeps_donor = dropped && dropped->count(drop_key("files", donor));
    if (rec["drs_capable"].is_bool())
        set["drs_capable"] = text(rec["drs_capable"]);
    if (rec["engine"].is_string())
        set["engine"] = key_of(rec["engine"].as_string());
    const Value &ai = rec["ai"]["asset_filename"];
    if (!keeps_donor && ai.is_string() && ai.as_string() != "auto")
        set["asset_filename"] = ai;
    auto sid = stat_of(stat, "vehicle", id, pin_of(rec));
    if ((!sid && stat) || (sid && *sid > VEHICLE_STAT_MAX)) {
        plan.lines.push_back(
            "vehicle " + id + ": " + (sid ? "stat id " + std::to_string(*sid) : std::string("no stat id")) + " is outside 0-" +
            std::to_string(VEHICLE_STAT_MAX) +
            ", which is all the game keeps for a vehicle; the car is left out, and so is every entrant list that uses it");
        plan.refused++;
        return;
    }
    if (sid)
        set["stat_id"] = std::to_string(*sid);
    push_row(plan, "entrants.vehicles", std::string(VEHICLES) + "[_metadata_=" + donor + "]", std::move(set));
    if (keeps_donor)
        plan.donor_files = label;
    std::string line =
        "vehicle " + id + ": row " + label + " from " + donor + (sid ? ", stat id " + std::to_string(*sid) : std::string());
    if (!left_out.empty())
        line += ", package " + left_out + " is left out, so it keeps the package of " + donor;
    if (keeps_donor)
        line += "; no livery, garage or box files are written for it";
    const Value &sound_id = rec["engine_sound"];
    if (sound_id.is_string() && rec["audio_switch"].is_string() && rec["audio_from"].is_string()) {
        const Value *sound = lookup("engine_sound", std::string(sound_id.as_string()));
        std::string bundle = sound ? bundle_name(*sound) : std::string();
        std::string to = std::string(AUDIO_CARS) + "." + std::string(rec["audio_switch"].as_string()) + ".";
        std::string from = std::string(AUDIO_CARS) + "." + std::string(rec["audio_from"].as_string()) + ".";
        std::size_t copied = 0;
        for (const char *field : AUDIO_CAR_FIELDS) {
            auto stock = source(from + field);
            if (!stock)
                continue;
            std::string value = stock->text;
            if (std::string_view(field) == "_metadata_")
                value = std::string(rec["audio_switch"].as_string());
            else if (std::string_view(field) == "bundle_name" && !bundle.empty())
                value = bundle + ".bdl";
            push_op(plan,
                    Value::object({{"op", "put-record"}, {"key", to + field}, {"type", stock->tag}, {"value", hex(value)}}));
            copied++;
        }
        plan.keys += copied;
        line += ", sound " + (bundle.empty() ? std::string("(missing)") : bundle) + " on " +
                std::string(rec["audio_switch"].as_string()) + " (" + std::to_string(copied) + " audio records)";
        if (!sound || bundle.empty())
            plan.refused++;
    }
    plan.lines.push_back(line);
}

inline std::string vehicle_label(const Value &team, const Lookup &lookup)
{
    if (!team["vehicle"].is_string())
        return {};
    const Value *v = lookup("vehicle", std::string(team["vehicle"].as_string()));
    if (v && (*v)["label"].is_string())
        return std::string((*v)["label"].as_string());
    return key_of(team["vehicle"].as_string());
}

// The label a package team's team record gives its entrants.teams row: a team.identity's row is labelled with its
// key, a game/ team is the game's own row, a constructor/ ref is the team that provides it (empty when none does).
using ConstructorTeams = std::map<std::string, std::string>;

inline std::string package_team_record_label(const Value &team, const ConstructorTeams *constructors)
{
    if (!team["team"].is_string() || team["team"].as_string().empty())
        return {};
    std::string ref(team["team"].as_string());
    if (ref.rfind("constructor/", 0) == 0) {
        if (!constructors)
            return {};
        auto it = constructors->find(ref.substr(12));
        return it == constructors->end() ? std::string() : key_of(it->second);
    }
    return key_of(ref);
}

// The entrants.teams rows a package's entrants and standings name, one per team, and what is wrong with them. A team
// names its team record's row; a team with no team record names the row labelled like its car, as Classic Seasons'
// teams do, and so does a team whose record's row the game can't see while its car's row is there. The game reads an
// entrant's team row without checking it exists, so a team with neither row would crash the entrant list parser at
// boot: those teams refuse the package, in one line that names them all, since a refused record logs only its last
// line. A team with no team record whose car is an addon's own is only reported when its row is missing: the addon's
// database operations add rows like that (Classic Seasons' cs<year>_ rows), after or outside what the core can see.
// A car without its row is only reported. A row past its table's instance count counts as missing, and each
// table is checked only when the database holds it.
struct PackageTeams {
    std::vector<std::string> labels, missing, notes;
};

inline PackageTeams package_teams(const Value &teams, const Lookup &lookup, const Read &read,
                                  const ConstructorTeams *constructors)
{
    PackageTeams out;
    bool have_teams = read && read("entrants.teams._team_instancecount_").has_value();
    bool have_vehicles = read && read("entrants.vehicles._vehicle_instancecount_").has_value();
    auto seen = [&](const std::string &label) {
        return !have_teams || (!label.empty() && read("entrants.teams.team[_metadata_=" + label + "]._metadata_"));
    };
    for (std::size_t t = 0; t < teams.size(); t++) {
        const Value &team = teams[t];
        std::string head = "team " + std::string(team["key"].as_string());
        std::string vehicle = vehicle_label(team, lookup);
        std::string own = package_team_record_label(team, constructors);
        bool named = team["team"].is_string() && !team["team"].as_string().empty();
        std::string label = named ? own : vehicle;
        if (named && (own.empty() || !seen(own)) && !vehicle.empty() && seen(vehicle)) {
            out.notes.push_back(head + ": its team " + std::string(team["team"].as_string()) + " gives no entrants.teams row" +
                                (own.empty() ? std::string() : " (" + own + ")") + " the game sees; it uses its car's row " +
                                vehicle);
            label = vehicle;
        }
        bool addons_car = !named && team["vehicle"].is_string() && team["vehicle"].as_string().rfind("game/", 0) != 0;
        if (addons_car && !seen(label))
            out.notes.push_back(
                head + " names entrants.teams row " + label +
                ", which the game database does not hold yet; its addon's database operations are expected to add it");
        else if (!seen(label))
            out.missing.push_back(head + (label.empty()
                                              ? std::string(" names no entrants.teams row")
                                              : " names entrants.teams row " + label + ", which the game database lacks"));
        if (have_vehicles && !vehicle.empty() && !read(std::string(VEHICLES) + "[_metadata_=" + vehicle + "]._metadata_"))
            out.notes.push_back(head + " names entrants.vehicles row " + vehicle + ", which the game database lacks");
        out.labels.push_back(label);
    }
    return out;
}

// A package's private "database" block names the rows its own entrant list gets (entrant_prefix, standings,
// scenario_stat_id). A variant inherits its base's block with a new entrant list: when the block's entrant_list is
// another list, those names are made from the variant's entrant list and its scenario gets an id from the pool.
using PersonMap = std::map<std::string, std::string>;

inline std::string package_driver_id(std::string_view ref, const PersonMap *persons)
{
    if (persons && ref.rfind("person/", 0) == 0) {
        auto it = persons->find(std::string(ref));
        if (it != persons->end())
            return it->second;
    }
    return std::string(ref);
}

inline std::string record_label(const Lookup &lookup, const char *reg, std::string_view id)
{
    const Value *v = lookup(reg, std::string(id));
    if (v && (*v)["label"].is_string() && !(*v)["label"].as_string().empty())
        return std::string((*v)["label"].as_string());
    return key_of(id);
}

inline std::string package_driver(const Lookup &lookup, std::string_view ref, const PersonMap *persons)
{
    return record_label(lookup, "driver.identity", package_driver_id(ref, persons));
}

inline std::string package_look(const Lookup &lookup, std::string_view ref, const PersonMap *persons)
{
    const Value *d = lookup("driver.identity", package_driver_id(ref, persons));
    if (!d || !(*d)["look"].is_string() || (*d)["look"].as_string().empty())
        return {};
    return record_label(lookup, "driver.look", (*d)["look"].as_string());
}

inline std::string title_tag(const std::string &entrant_list) { return "lng_swofty_era_" + entrant_list; }

// The rows of a child table that a row the package copies holds (its _<child>_instancecount_), when a Read sees the
// database; without one the count is unknown and the copy keeps the source's children only.
inline std::optional<std::size_t> child_rows(const Read &read, const std::string &row, const char *child)
{
    if (!read)
        return std::nullopt;
    auto n = read(row + "._" + child + "_instancecount_");
    if (!n || n->empty())
        return std::nullopt;
    char *end = nullptr;
    unsigned long long v = std::strtoull(n->c_str(), &end, 10);
    if (!end || *end)
        return std::nullopt;
    return static_cast<std::size_t>(v);
}

struct Board {
    std::string label;
    bool stock = false;
};

inline std::string board_word(std::string_view s)
{
    std::string out;
    for (char c : s)
        out += (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ? c : (c >= 'A' && c <= 'Z') ? char(c + 32) : '_';
    return out;
}

// The Time Trial leaderboard a package's entrant list points at: its own descriptor row by default ("box"), one shared
// by the addon's packages ("addon" or "group:<name>"), or a row the game ships ("stock:<label>"). None when the
// package's database block sets the list's leaderboard itself.
inline std::optional<Board> board_of(const std::string &id, const Value &rec)
{
    const Value &set = rec["database"]["entrant_list_set"];
    if (set.is_object() && set["leaderboard"].is_string())
        return std::nullopt;
    std::string mode = rec["leaderboard"].is_string() ? std::string(rec["leaderboard"].as_string()) : "box";
    std::string addon = board_word(addon_of(id));
    if (mode.rfind("stock:", 0) == 0 && mode.size() > 6)
        return Board{mode.substr(6), true};
    if (mode == "addon")
        return Board{"swofty_addon_" + addon, false};
    if (mode.rfind("group:", 0) == 0 && mode.size() > 6)
        return Board{"swofty_group_" + addon + "_" + board_word(mode.substr(6)), false};
    std::string list = rec["entrant_list"].is_string() ? std::string(rec["entrant_list"].as_string()) : key_of(id);
    return Board{"swofty_" + board_word(list), false};
}

inline std::string dropped_ref(const Value &rec, const Dropped *dropped)
{
    if (!dropped || dropped->empty())
        return {};
    const Value &entries = rec["teams"];
    for (std::size_t t = 0; t < entries.size(); t++)
        for (const char *registry : {"team.identity", "vehicle"}) {
            const Value &ref = entries[t][std::string_view(registry) == "vehicle" ? "vehicle" : "team"];
            if (ref.is_string() && dropped->count(drop_key(registry, std::string(ref.as_string()))))
                return std::string(registry == std::string_view("vehicle") ? "vehicle " : "team ") + std::string(ref.as_string());
        }
    return {};
}

inline bool weekend_mode_name_ok(std::string_view s)
{
    if (s.empty() || s.size() > 63)
        return false;
    for (char c : s)
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_'))
            return false;
    return true;
}

inline constexpr const char *SETUP_MODES_ROW = "game_setup.game_setup_modes.game_setup_mode";

// rules.weekend_mode names a helper game_setup_modes row that no game mode lists. Sess_Apply_ContentAvailability marks
// a setup mode available only when an available game mode's game_setup_modes field (or a content set's
// game_setup_mode_override) names it and the content set's available_game_setup_modes lists it (0x1413e6995..
// 0x1413e6e46); Sess_Load_GameSetupModes (0x142a148f0) parses only rows whose available is true (0x142a14a1c..
// 0x142a14a2d) and nothing clears it. So the helper row gets available=True here and is parsed into the setup mode
// store the era picker reads. A row that does not exist is left alone with a line: the package still applies.
inline void lower_weekend_mode(const std::string &id, const Value &rec, const std::string &host, const Read &read, Plan &plan)
{
    const Value &w = rec["rules"]["weekend_mode"];
    if (!w.is_string() || !weekend_mode_name_ok(w.as_string()) || w.as_string() == host)
        return;
    std::string name(w.as_string());
    std::string row = std::string(SETUP_MODES_ROW) + "[_metadata_=" + name + "]";
    std::optional<std::string> now = read ? read(row + ".available") : std::nullopt;
    if (!now) {
        plan.lines.push_back("content.package " + id + ": weekend mode " + name +
                             " has no game_setup_modes row with an available field; the box keeps " + host + "'s weekend");
        return;
    }
    std::string v = *now;
    for (char &c : v)
        c = char(std::tolower(static_cast<unsigned char>(c)));
    if (v == "true")
        return;
    push_op(plan, set_op(row, "available", "True"));
    plan.lines.push_back("content.package " + id + ": weekend mode " + name +
                         " made available, so the game parses it into its setup mode store");
}

// The rows of a box's own world (box_world.hpp): a season row copied from the list's season with an id from the
// content.package.season pool, the season on every seasons list that holds the list's season, a layer row for the
// box's setup mode and season copied from f1_26 or myteam_26 with an id from the content.package.layer pool, and the
// season on the list row. A box whose list's world already holds its teams gets nothing.
inline void lower_box_world(const std::string &id, const std::string &list, const std::string &mode, std::size_t teams,
                            const std::string &list_from, Value &row, const Read &read, const StatIds &stat, Plan &plan)
{
    const Value &set = row;
    std::string season = set["season"].is_string()
                             ? std::string(set["season"].as_string())
                             : (read ? read(std::string(LISTS) + "[_metadata_=" + list_from + "].season").value_or("") : "");
    box_world::Choice c = box_world::choose(list, mode, teams, season, read);
    if (!c.line.empty())
        plan.lines.push_back("content.package " + id + ": " + c.line);
    if (!c.apply)
        return;
    auto season_id = stat_of(stat, box_world::SEASON_IDS, id, -1);
    auto layer_id = season_id ? stat_of(stat, box_world::LAYER_IDS, id, -1) : std::nullopt;
    if (!season_id || !layer_id) {
        std::string line = "content.package " + id + ": no free " +
                           std::string(season_id ? "track layer id (" + std::to_string(box_world::LAYER_POOL_FIRST) + " to " +
                                                       std::to_string(box_world::LAYER_ID_MAX) + ")"
                                                 : "season id (" + std::to_string(box_world::SEASON_POOL_FIRST) + " to " +
                                                       std::to_string(box_world::SEASON_ID_MAX) + ")") +
                           ": every id is held by a database row, kept for another record or used by a career; its " +
                           std::to_string(teams) + " teams keep the world as it is";
        plan.lines.push_back(line);
        plan.status.push_back(line);
        return;
    }
    push_row(plan, box_world::SEASONS,
             std::string(box_world::SEASONS) + "." + box_world::SEASON_ROW + "[_metadata_=" + c.from_season + "]",
             Value::object({{"_metadata_", c.season}, {"statId", std::to_string(*season_id)}}));
    for (auto &r : c.appends)
        push_op(plan, append_op(r, "seasons", c.season));
    push_row(
        plan, box_world::LAYERS,
        std::string(box_world::LAYERS) + "." + box_world::LAYER_ROW + "[_metadata_=" + c.from->layer + "]",
        Value::object(
            {{"_metadata_", c.layer}, {"statId", std::to_string(*layer_id)}, {"game_setup_modes", mode}, {"seasons", c.season}}));
    row["season"] = c.season;
    plan.lines.push_back(
        "content.package " + id + ": " + std::to_string(teams) + " teams, " +
        (c.now < 0 ? std::string("no layer gives its list a world") : "its world holds " + std::to_string(c.now) + " garages") +
        ": season " + c.season + " (statId " + std::to_string(*season_id) + "), layer " + c.layer + " (" + c.from->world + ", " +
        std::to_string(c.from->garages) + " garages, statId " + std::to_string(*layer_id) + "), " +
        std::to_string(c.appends.size()) + " season lists");
}

// The box's list's season: the list row's own (entrant_list_set), else its source list's.
inline std::string list_season(const Value &row, const std::string &list_from, const Read &read)
{
    if (row["season"].is_string())
        return std::string(row["season"].as_string());
    return read ? read(std::string(LISTS) + "[_metadata_=" + list_from + "].season").value_or("") : "";
}

// The record's "world" block (content.package 1.7) as box_world::Own; name empty when it has none.
inline box_world::Own own_world_of(const Value &rec)
{
    box_world::Own own;
    const Value &w = rec["world"];
    if (!w.is_object() || !w["name"].is_string())
        return own;
    own.name = std::string(w["name"].as_string());
    if (w["season"].is_string())
        own.share = std::string(w["season"].as_string());
    if (w["from"].is_string())
        own.from_layer = std::string(w["from"].as_string());
    const Value &b = w["branding"];
    own.branding = b.is_object();
    if (own.branding && b["from"].is_string())
        own.from_branding = std::string(b["from"].as_string());
    return own;
}

// Whether a content.package world block gets its season and branding row without SWOFTY_BOX_OWN_WORLDS: it names a
// season or a branding block (one with a name only is a world and nothing else, which waits for the flag).
inline bool season_without_archive(const Value &world)
{
    return world.is_object() && (world["season"].is_string() || world["branding"].is_object());
}

// The rows of a box that names its world (box_world.hpp, choose_named): the shared season with an id from the
// content.package.season pool (keyed world:<season>), the season on every seasons list that holds the list's
// season, a layer row for the box's setup mode and that season whose worldAssetGroup and worldEri name the box's
// world, a branding row with the record's timing tower logo when it has a branding block, and the season on the list
// row. A later box that names the same season adds no rows and takes the season. archive false (SWOFTY_BOX_OWN_WORLDS
// off): the layer row keeps the world of the row it copies and no track folder is looked at, so the box gets its
// season and branding row on the stock world.
inline void lower_named_world(const std::string &id, const Value &rec, const std::string &mode, std::size_t teams,
                              const std::string &list_from, Value &row, const Read &read, const StatIds &stat, Plan &plan,
                              const box_world::WorldTracks *tracks, bool archive = true)
{
    namespace bw = box_world;
    bw::Own own = own_world_of(rec);
    bw::Named c = bw::choose_named(teams, list_season(row, list_from, read), own, read, tracks ? *tracks : bw::WorldTracks());
    if (!c.line.empty())
        plan.lines.push_back("content.package " + id + ": " + c.line);
    if (!c.apply)
        return;
    std::optional<int64_t> season_id, layer_id, branding_id;
    if (c.new_season)
        season_id = stat_of(stat, bw::SEASON_IDS, "world:" + c.share, -1);
    if (c.new_layer)
        layer_id = stat_of(stat, bw::LAYER_IDS, "world:" + c.share, -1);
    if ((c.new_season && !season_id) || (c.new_layer && !layer_id)) {
        plan.lines.push_back("content.package " + id + ": world " + c.name + ": no free " +
                             std::string(c.new_season && !season_id ? "season id (0 to 31)" : "track layer id (0 to 255)") +
                             "; the box keeps the world its list's layers load (the boxes of one era can share a season: "
                             "world.season)");
        return;
    }
    if (c.new_branding) {
        branding_id = stat_of(stat, bw::BRANDING_IDS, "world:" + c.share, -1);
        if (!branding_id) {
            plan.lines.push_back("content.package " + id + ": world " + c.name +
                                 ": no free branding id; the box keeps the branding of " + c.from_season);
            c.new_branding = false;
            c.branding.clear();
        }
    }
    if (c.new_season) {
        push_row(plan, bw::SEASONS, std::string(bw::SEASONS) + "." + bw::SEASON_ROW + "[_metadata_=" + c.from_season + "]",
                 Value::object({{"_metadata_", c.season}, {"statId", std::to_string(*season_id)}}));
        for (auto &r : c.appends)
            push_op(plan, append_op(r, "seasons", c.season));
    }
    if (c.new_layer) {
        Value layer = Value::object(
            {{"_metadata_", c.layer}, {"statId", std::to_string(*layer_id)}, {"game_setup_modes", mode}, {"seasons", c.season}});
        if (archive) {
            layer["worldAssetGroup"] = bw::world_group(c.name);
            layer["worldEri"] = bw::world_eri(c.name);
        }
        push_row(plan, bw::LAYERS, std::string(bw::LAYERS) + "." + bw::LAYER_ROW + "[_metadata_=" + c.from_layer + "]",
                 std::move(layer));
    }
    if (c.new_branding) {
        const Value &b = rec["world"]["branding"];
        Value set = Value::object({{"_metadata_", c.branding},
                                   {"stat_id", std::to_string(*branding_id)},
                                   {"game_setup_modes", mode},
                                   {"seasons", c.season}});
        if (b["timing_tower_logo"].is_string())
            set["timing_tower_logo_texture_path"] = std::string(b["timing_tower_logo"].as_string());
        if (b["broadcast_show_f1_logo"].is_bool())
            set["broadcast_show_f1_logo"] = std::string(b["broadcast_show_f1_logo"].as_bool() ? "True" : "False");
        if (b["team_select_title"].is_string())
            set["team_select_mini_title"] = std::string(b["team_select_title"].as_string());
        push_row(plan, bw::BRANDING, std::string(bw::BRANDING) + "." + bw::BRANDING_ROW + "[_metadata_=" + c.from_branding + "]",
                 std::move(set));
    }
    row["season"] = c.season;
    std::string where;
    if (!archive) {
        where = "on " + c.from_layer + "'s world (SWOFTY_BOX_OWN_WORLDS=1 loads " + c.name + ")";
    } else if (!c.checked) {
        where = "the track folders were not looked at";
    } else {
        for (auto &t : c.tracks)
            where += (where.empty() ? "" : ", ") + t;
        where = std::to_string(c.tracks.size()) + " track(s) hold it (" + where + "); the box's track list leaves out the rest";
    }
    std::string season_part =
        c.new_season ? " (statId " + std::to_string(*season_id) + ", " + std::to_string(c.appends.size()) + " season lists)"
                     : std::string(" (shared, made by an earlier box)");
    std::string layer_part = c.new_layer ? " (from " + c.from_layer + ", statId " + std::to_string(*layer_id) +
                                               (archive ? ", " + bw::world_eri(c.name) : std::string()) + ")"
                                         : std::string(" (shared)");
    std::string branding_part;
    if (!c.branding.empty())
        branding_part = ", branding " + c.branding +
                        (c.new_branding ? " (from " + c.from_branding + ", stat_id " + std::to_string(*branding_id) + ")"
                                        : std::string(" (shared)"));
    plan.lines.push_back("content.package " + id + ": world " + c.name + ": season " + c.season + season_part + ", layer " +
                         c.layer + layer_part + branding_part + "; " + where);
}

// A season can publish a second list with one driver per team for Time Trial. When both
// packages have the same title, the lobby would offer two indistinguishable race categories.
inline bool paired_time_trial(const std::string &id, const Value &rec, const Lookup &lookup)
{
    if (!lookup || !id.ends_with("_tt") || !rec["entrant_list"].as_string().ends_with("_tt"))
        return false;
    const Value *race = lookup("content.package", id.substr(0, id.size() - 3));
    return race && (*race)["entrant_list"].is_string() &&
           std::string((*race)["entrant_list"].as_string()) + "_tt" == rec["entrant_list"].as_string() &&
           (*race)["title"] == rec["title"] && (*race)["season"] == rec["season"];
}

// box_worlds: give a box with more teams than its world has garages a world of its own (box_world.hpp). own_worlds
// (SWOFTY_BOX_OWN_WORLDS=1): a box whose record names a world gets that one instead (lower_named_world); tracks lists
// the track folders that hold it. Without it a record whose world names a season or branding block gets those on the
// stock world (season_without_archive). piece: a virtual list only composed lists read (boot.hpp, composed_pieces),
// which takes no scenario, category value or leaderboard.
inline void lower_package(const std::string &id, const Value &rec, const Lookup &lookup, Plan &plan, const StatIds &stat = {},
                          const PersonMap *wear = nullptr, const Read &read = {}, const ConstructorTeams *constructors = nullptr,
                          const Dropped *dropped = nullptr, bool box_worlds = false, bool own_worlds = false,
                          const box_world::WorldTracks *tracks = nullptr, bool piece = false)
{
    plan.owner = addon_of(id);
    if (std::string gone = dropped_ref(rec, dropped); !gone.empty()) {
        plan.lines.push_back("content.package " + id + ": " + gone +
                             " has no stat id and is left out; the entrant list is left out with it");
        plan.refused++;
        return;
    }
    const Value &db = rec["database"];
    std::string list = std::string(rec["entrant_list"].as_string());
    std::string title = title_text(rec["title"]);
    if (title.empty())
        title = list;
    std::string mode = rec["setup_mode"].is_string() ? std::string(rec["setup_mode"].as_string()) : "swofty_f1";
    bool own = !db["entrant_list"].is_string() || db["entrant_list"].as_string() == list;
    std::string prefix = own && db["entrant_prefix"].is_string() ? std::string(db["entrant_prefix"].as_string()) : list + "-";
    std::string standings = own && db["standings"].is_string() ? std::string(db["standings"].as_string()) : list + "_teams";
    int64_t scenario_pin = own && db["scenario_stat_id"].is_int() ? db["scenario_stat_id"].as_int() : -1;
    if (!own)
        plan.lines.push_back("content.package " + id + ": its database block is " + std::string(db["entrant_list"].as_string()) +
                             "'s; its own rows are " + prefix + "<driver> and " + standings);
    std::size_t seats = 0;
    const Value &teams = rec["teams"];
    PackageTeams rows = package_teams(teams, lookup, read, constructors);
    if (!rows.missing.empty()) {
        std::string all;
        for (auto &m : rows.missing)
            all += (all.empty() ? "" : "; ") + m;
        plan.lines.push_back(
            "content.package " + id + ": " + all +
            "; not applied, so the game can boot (give the team a team.identity record, or its vehicle a team_from)");
        plan.refused++;
        return;
    }
    for (auto &m : rows.notes)
        plan.lines.push_back("content.package " + id + ": " + m);
    for (std::size_t t = 0; t < teams.size(); t++)
        seats += teams[t]["drivers"].size();
    bool wide = seats > 20;
    std::string list_from = db["entrant_list_from"].is_string() ? std::string(db["entrant_list_from"].as_string()) : "f1_2025";
    std::string standings_from =
        db["standings_from"].is_string() ? std::string(db["standings_from"].as_string()) : "f1_teams_2024";
    for (std::size_t t = 0; t < teams.size(); t++) {
        const Value &team = teams[t];
        for (std::size_t s = 0; s < team["drivers"].size(); s++) {
            const Value &seat = team["drivers"][s];
            std::string driver = package_driver(lookup, seat["driver"].as_string(), wear);
            std::string look;
            if (seat["look"].is_string())
                look = key_of(seat["look"].as_string());
            else if (db["looks"].is_object())
                look = std::string(db["looks"][std::string(team["key"].as_string()) + "/" + driver].as_string());
            if (look.empty())
                look = package_look(lookup, seat["driver"].as_string(), wear);
            push_row(plan, "entrants.entrant_lists.entrants", std::string(ENTRANTS) + "[_metadata_=max_verstappen]",
                     Value::object({{"_metadata_", prefix + driver},
                                    {"driver", driver},
                                    {"driver_customisation", look},
                                    {"car_number", text(seat["number"])}}));
        }
    }
    push_row(plan, "entrants.standings", std::string(STANDINGS) + "[_metadata_=" + standings_from + "]",
             Value::object({{"_metadata_", standings}}));
    std::string own_standings = std::string(STANDINGS) + "[_metadata_=" + standings + "]";
    auto standing_rows = child_rows(read, std::string(STANDINGS) + "[_metadata_=" + standings_from + "]", "team_reference");
    for (std::size_t t = 0; t < teams.size(); t++) {
        const std::string &label = rows.labels[t];
        if (standing_rows && *standing_rows && t >= *standing_rows) {
            plan.keys += 2;
            push_op(plan, add_row(own_standings, own_standings + ".team_reference_0",
                                  Value::object({{"_metadata_", std::string(teams[t]["key"].as_string())}, {"team", label}})));
            continue;
        }
        push_op(plan, set_op(own_standings + ".team_reference_" + std::to_string(t), "team", label));
    }
    if (standing_rows && *standing_rows && teams.size() > *standing_rows)
        plan.lines.push_back("content.package " + id + ": standings " + standings + " has " + std::to_string(teams.size()) +
                             " teams; " + standings_from + " holds " + std::to_string(*standing_rows) + ", the rest are added");
    if (standing_rows && teams.size() && teams.size() < *standing_rows) {
        push_op(plan, set_op(own_standings, "_team_reference_instancecount_", std::to_string(teams.size())));
        plan.lines.push_back("content.package " + id + ": standings " + standings + " has " + std::to_string(teams.size()) +
                             " teams; " + standings_from + " holds " + std::to_string(*standing_rows) +
                             ", the rest are left out");
    }
    Value row = Value::object({{"_metadata_", list},
                               {"display_name", title},
                               {"previous_season_team_standings", standings},
                               {"previous_season_driver_standings", ""}});
    if (db["entrant_list_set"].is_object())
        for (auto &[field, value] : *db["entrant_list_set"].if_object())
            row[field] = value;
    std::optional<int64_t> board_id;
    std::optional<Board> board = piece ? std::nullopt : board_of(id, rec);
    if (board) {
        row["leaderboard"] = board->label;
        std::string at = std::string(LEADERBOARD_ROWS) + "[_metadata_=" + board->label + "]";
        if (!board->stock && !(read && read(at + ".stat_id"))) {
            Value descriptor = Value::object({{"_metadata_", board->label}});
            board_id = stat_of(stat, LEADERBOARD_IDS, board->label, -1);
            if (board_id)
                descriptor["stat_id"] = std::to_string(*board_id);
            push_row(plan, LEADERBOARD_TABLE, std::string(LEADERBOARD_ROWS) + "[_metadata_=" + LEADERBOARD_SOURCE + "]",
                     std::move(descriptor));
        }
    }
    // A virtual list (content.package "virtual_list": true) is moved above the table's count after every record is
    // lowered (settle_virtual_lists in boot.hpp): it takes no stat id and is not offered under its setup mode.
    bool virt = rec["virtual_list"].is_bool() && rec["virtual_list"].as_bool();
    if (virt)
        plan.virtual_lists.push_back(list);
    if (box_worlds && !virt && rec["world"].is_object() && (own_worlds || season_without_archive(rec["world"])))
        lower_named_world(id, rec, mode, teams.size(), list_from, row, read, stat, plan, own_worlds ? tracks : nullptr,
                          own_worlds);
    const Value &listed = row;
    bool named = listed["season"].is_string() && listed["season"].as_string().rfind("swofty_world_", 0) == 0;
    if (box_worlds && !virt && mode == box_world::SETUP_MODE && !named)
        lower_box_world(id, list, mode, teams.size(), list_from, row, read, stat, plan);
    auto list_id = virt ? std::optional<int64_t>() : stat_of(stat, "content.package", id, pin_of(rec));
    if (list_id)
        row["stat_id"] = std::to_string(*list_id);
    if (wide)
        push_op(plan, set_op(std::string(SETUP_ROW) + "[_metadata_=" + mode + "]", "max_entrants", std::to_string(seats)));
    push_row(plan, "entrants.entrant_lists", std::string(LISTS) + "[_metadata_=" + list_from + "]", std::move(row));
    std::string own_list = std::string(LISTS) + "[_metadata_=" + list + "]";
    auto list_rows = child_rows(read, std::string(LISTS) + "[_metadata_=" + list_from + "]", "entrant");
    std::size_t slot = 0;
    for (std::size_t t = 0; t < teams.size(); t++) {
        const Value &team = teams[t];
        const std::string &label = rows.labels[t];
        std::string vehicle = vehicle_label(team, lookup);
        for (std::size_t s = 0; s < team["drivers"].size(); s++, slot++) {
            std::string driver = package_driver(lookup, team["drivers"][s]["driver"].as_string(), wear);
            std::string at = own_list + ".entrant_" + std::to_string(slot);
            char pos[16];
            std::snprintf(pos, sizeof pos, "_driver_0%zu", s + 1);
            std::initializer_list<std::pair<const char *, std::string>> fields = {{"_metadata_", vehicle + pos},
                                                                                  {"team", label},
                                                                                  {"vehicle", vehicle},
                                                                                  {"entrant_reference", prefix + driver},
                                                                                  {"team_position", std::to_string(s)},
                                                                                  {"car_number", "255"},
                                                                                  {"driver", ""},
                                                                                  {"driver_customisation", ""}};
            if (list_rows && *list_rows && slot >= *list_rows) {
                Value set = Value::object();
                for (auto &[field, value] : fields)
                    set[field] = value;
                plan.keys += 10;
                push_op(plan, add_row(own_list, own_list + ".entrant_0", std::move(set)));
                continue;
            }
            for (auto &[field, value] : fields)
                push_op(plan, set_op(at, field, value));
        }
    }
    if (list_rows && *list_rows && slot > *list_rows)
        plan.lines.push_back("content.package " + id + ": entrant list " + list + " has " + std::to_string(slot) + " entrants; " +
                             list_from + " holds " + std::to_string(*list_rows) + ", the rest are added");
    if (list_rows && slot && slot < *list_rows) {
        push_op(plan, set_op(own_list, "_entrant_instancecount_", std::to_string(slot)));
        plan.lines.push_back("content.package " + id + ": entrant list " + list + " has " + std::to_string(slot) + " entrants; " +
                             list_from + " holds " + std::to_string(*list_rows) + ", the rest are left out");
    }
    std::optional<int64_t> scenario_id;
    if (!piece) {
        Value scenario =
            Value::object({{"_metadata_", list}, {"display_name", title}, {"entrant_list", list}, {"game_setup_mode", mode}});
        scenario_id = stat_of(stat, SCENARIO_IDS, id, scenario_pin);
        if (scenario_id)
            scenario["statId"] = std::to_string(*scenario_id);
        push_row(plan, "game_setup.scenarios", std::string(SCENARIOS) + "[_metadata_=f1]", std::move(scenario));
    }
    if (!piece && !paired_time_trial(id, rec, lookup)) {
        std::string category_tag = title;
        if (title.rfind("lng_", 0) != 0) {
            category_tag = title_tag(list);
            plan.texts.emplace_back(category_tag, title);
        }
        push_row(plan, CATEGORY, std::string(CATEGORY) + ".value[_metadata_=f1_2025]",
                 Value::object({{"_metadata_", list}, {"game_value", list}, {"loc_tag", category_tag}}));
    }
    for (const char *field : {"entrant_lists", "selectable_entrant_lists"})
        if (!virt)
            push_op(plan, append_op(std::string(SETUP_ROW) + "[_metadata_=" + mode + "]", field, list));
    std::vector<std::string> sets;
    if (db["content_sets"].is_array())
        for (std::size_t i = 0; i < db["content_sets"].size(); i++)
            sets.emplace_back(db["content_sets"][i].as_string());
    else
        sets = {"2025", "2026"};
    if (virt)
        sets.clear();
    for (auto &cs : sets)
        push_op(plan,
                append_op("content_sets.content_set[_metadata_=" + cs + "].available_entrant_lists_0", "entrant_lists", list));
    lower_weekend_mode(id, rec, mode, read, plan);
    add_fields(plan, SCENARIOS, SCENARIO_FIELDS, std::size(SCENARIO_FIELDS));
    add_fields(plan, (std::string(CATEGORY) + ".value").c_str(), CATEGORY_FIELDS, std::size(CATEGORY_FIELDS));
    plan.lines.push_back(
        "content.package " + id + ": entrant list " + list + ", " + std::to_string(seats) + " entrants in " + mode +
        (list_id ? ", stat id " + std::to_string(*list_id) : std::string()) +
        (board ? ", leaderboard " + board->label + (board_id ? " (stat id " + std::to_string(*board_id) + ")" : std::string())
               : std::string()) +
        (scenario_id ? ", scenario stat id " + std::to_string(*scenario_id) : std::string()) +
        (piece ? ", a piece of a composed list (no scenario, category value or leaderboard)" : std::string()));
}

using BaseImage = std::function<std::string(const std::string &package)>;

inline constexpr std::size_t BOX_TIME_TRIAL_CARS = 23;

inline void lower_box(const std::string &id, const Value &rec, const Lookup &lookup, Plan &plan, const BaseImage &base_image = {})
{
    std::string package = rec["package"].is_string() ? std::string(rec["package"].as_string()) : std::string();
    const Value *pkg = package.empty() ? nullptr : lookup("content.package", package);
    if (!pkg || !(*pkg)["entrant_list"].is_string()) {
        plan.lines.push_back("era.box " + id + ": its package is missing; no box");
        plan.refused++;
        return;
    }
    Box box;
    box.id = id;
    box.entrant_list = std::string((*pkg)["entrant_list"].as_string());
    std::string title = title_text(rec["title"]);
    if (title.empty())
        title = title_text((*pkg)["title"]);
    if (title.empty())
        title = box.entrant_list;
    if (title.rfind("lng_", 0) == 0) {
        box.title = title;
    } else {
        box.title = title_tag(box.entrant_list);
        box.literal = title;
    }
    box.image = std::string(rec["image"].as_string());
    if (box.image.empty() && base_image)
        box.image = base_image(package);
    box.order = int(rec["order"].as_int());
    const Value &tt = rec["time_trial"]["entrant_list"];
    if (tt.is_string() && tt.as_string() != box.entrant_list)
        box.time_trial = std::string(tt.as_string());
    std::string only = rec["only"].is_string() ? std::string(rec["only"].as_string()) : std::string();
    box.only = only == "grand_prix" ? 1 : only == "time_trial" ? 2 : 0;
    std::size_t seats = 0;
    for (std::size_t t = 0; t < (*pkg)["teams"].size(); t++)
        seats += (*pkg)["teams"][t]["drivers"].size();
    if (box.only != 1 && box.time_trial.empty() && seats > BOX_TIME_TRIAL_CARS)
        plan.lines.push_back("era.box " + id + ": its package's " + std::to_string(seats) +
                             " cars are more than a Time Trial session holds (" + std::to_string(BOX_TIME_TRIAL_CARS) +
                             "); the Time Trial picker leaves the box off until it names a time_trial entrant_list");
    plan.boxes.push_back(box);
}

// The stat-id pools of the content registries: the ids above every row the table holds when the game loads, up to
// the table's ceiling, and the rows that hold each id below it. The vehicle.package pool is instead every id from
// VEHICLE_PACKAGE_POOL_FIRST (above the game's own packages, so below it stays untouched) up to the ceiling that no row
// holds, so an addon that pins ids at the top (ByDaniX 2010 holds 230 to 254) leaves the ids under them.
struct PoolSpec {
    const char *registry, *table, *row, *field;
    int64_t cap;
    int64_t first = 0;
};

// vehicle.package and scenario ids stop at 254: the game keeps them in a byte, and the launcher stops 1.5 operations there too.
inline constexpr PoolSpec POOLS[] = {
    {"vehicle", "entrants.vehicles", "vehicle", "stat_id", VEHICLE_STAT_MAX},
    {"vehicle.package", "entrants.vehicles.vehicle_packages", "vehicle_package", "stat_id", VEHICLE_PACKAGE_MAX},
    {"content.package", "entrants.entrant_lists", "entrant_list", "stat_id", 255},
    {SCENARIO_IDS, "game_setup.scenarios", "scenario", "statId", 254},
    {LEADERBOARD_IDS, LEADERBOARD_TABLE, "leaderboard_descriptor", "stat_id", 255},
    {"team.identity", "entrants.teams", "team", "stat_id", TEAM_STAT_MAX},
    {box_world::SEASON_IDS, box_world::SEASONS, box_world::SEASON_ROW, "statId", box_world::SEASON_ID_MAX,
     box_world::SEASON_POOL_FIRST},
    {box_world::LAYER_IDS, box_world::LAYERS, box_world::LAYER_ROW, "statId", box_world::LAYER_ID_MAX,
     box_world::LAYER_POOL_FIRST},
    {box_world::BRANDING_IDS, box_world::BRANDING, box_world::BRANDING_ROW, "stat_id", box_world::BRANDING_ID_MAX,
     box_world::BRANDING_POOL_FIRST},
};

struct DuplicateId {
    int64_t id = -1;
    std::string first, second, shared;
};

struct PoolScan {
    std::string registry, table;
    int64_t lo = 0, hi = -1;
    std::map<int64_t, std::string> used;
    std::vector<std::pair<int64_t, int64_t>> holes;
    std::vector<DuplicateId> duplicates;
};

struct StockTwin {
    const char *table, *a, *b;
};

// The game ships these two rows with one stat id, so the scan does not call them a clash.
inline constexpr StockTwin STOCK_TWINS[] = {{"game_setup.scenarios", "f1_world", "f1a_mp"}};

inline bool stock_twin(std::string_view table, std::string_view x, std::string_view y)
{
    for (auto &t : STOCK_TWINS)
        if (table == t.table && ((x == t.a && y == t.b) || (x == t.b && y == t.a)))
            return true;
    return false;
}

inline constexpr const char *CLASH_PREFIX = "stat-id clash: ";

inline constexpr const char *TWIN_PREFIX = "stat-id twin: ";

inline bool is_twin(const PoolScan &scan, const DuplicateId &d)
{
    return scan.registry == box_world::LAYER_IDS && d.shared.empty();
}

inline std::string duplicate_line(const PoolScan &scan, const DuplicateId &d)
{
    std::string rows =
        "table " + scan.table + " holds stat id " + std::to_string(d.id) + " twice (rows " + d.first + ", " + d.second + ")";
    if (is_twin(scan, d))
        return std::string(TWIN_PREFIX) + rows + "; no mode and season finds both, so nothing is doubled";
    return std::string(CLASH_PREFIX) + rows +
           (d.shared.empty() ? std::string()
                             : "; both answer " + d.shared + ", so one query finds both and that world is doubled");
}

inline std::vector<std::string> comma_items(const std::string &text)
{
    std::vector<std::string> out;
    std::size_t at = 0;
    while (at <= text.size()) {
        std::size_t end = text.find(',', at);
        if (end == std::string::npos)
            end = text.size();
        std::string item = text.substr(at, end - at);
        while (!item.empty() && item.front() == ' ')
            item.erase(item.begin());
        while (!item.empty() && item.back() == ' ')
            item.pop_back();
        if (!item.empty())
            out.push_back(item);
        at = end + 1;
    }
    return out;
}

using LabelIds = std::map<std::string, int64_t>;

inline std::string shared_of(const std::string &modes_a, const std::string &seasons_a, const std::string &modes_b,
                             const std::string &seasons_b, const LabelIds &mode_ids, const LabelIds &season_ids)
{
    auto bits = [](const std::string &list, const LabelIds &ids) {
        std::map<int64_t, std::string> out;
        for (auto &label : comma_items(list)) {
            auto it = ids.find(label);
            if (it == ids.end())
                continue;
            int64_t id = it->second;
            auto &name = out[id];
            name += (name.empty() ? "" : "/") + label;
        }
        return out;
    };
    auto common = [&bits](const std::string &a, const std::string &b, const LabelIds &ids, const char *what) {
        std::string out;
        auto other = bits(b, ids);
        for (auto &[id, name] : bits(a, ids))
            if (other.count(id))
                out += (out.empty() ? "" : ", ") + std::string(what) + " id " + std::to_string(id) + " (" + name + ")";
        return out;
    };
    std::string mode = common(modes_a, modes_b, mode_ids, "mode"), season = common(seasons_a, seasons_b, season_ids, "season");
    return mode.empty() || season.empty() ? std::string() : mode + " and " + season;
}

inline void set_holes(PoolScan &scan, int64_t first, int64_t last, const std::function<bool(int64_t)> &usable)
{
    scan.holes.clear();
    int64_t run = -1;
    for (int64_t i = first; i <= last + 1; i++) {
        bool free = i <= last && usable(i) && !scan.used.count(i);
        if (free && run < 0)
            run = i;
        if (!free && run >= 0) {
            scan.holes.push_back({run, i - 1});
            run = -1;
        }
    }
    scan.lo = scan.holes.empty() ? last + 1 : scan.holes.front().first;
    scan.hi = scan.holes.empty() ? last : scan.holes.back().second;
}

inline std::vector<PoolScan> scan_pools(const std::function<std::optional<std::string>(const std::string &)> &text)
{
    std::vector<PoolScan> out;
    auto label_ids = [&text](const std::string &table, const std::string &row, const char *field) {
        LabelIds ids;
        auto count = text(table + "._" + row + "_instancecount_");
        int64_t rows = count ? std::strtoll(count->c_str(), nullptr, 10) : 0;
        for (int64_t i = 0; i < rows; i++) {
            std::string at = table + "." + row + "_" + std::to_string(i) + ".";
            auto label = text(at + "_metadata_"), id = text(at + field);
            if (label && id && !id->empty())
                ids.emplace(*label, std::strtoll(id->c_str(), nullptr, 10));
        }
        return ids;
    };
    LabelIds season_ids = label_ids(box_world::SEASONS, box_world::SEASON_ROW, "statId");
    LabelIds mode_ids = label_ids("game_setup.game_setup_modes", "game_setup_mode", "stat_id");
    for (auto &spec : POOLS) {
        PoolScan scan{spec.registry, spec.table, 0, -1, {}};
        std::string base = std::string(spec.table) + "." + spec.row + "_";
        auto count = text(std::string(spec.table) + "._" + spec.row + "_instancecount_");
        int64_t rows = count ? std::strtoll(count->c_str(), nullptr, 10) : 0;
        int64_t top = -1;
        std::map<int64_t, int64_t> row_of;
        for (int64_t i = 0; i < rows; i++) {
            auto v = text(base + std::to_string(i) + "." + spec.field);
            if (!v || v->empty())
                continue;
            int64_t id = std::strtoll(v->c_str(), nullptr, 10);
            auto label = text(base + std::to_string(i) + "._metadata_");
            std::string name = label ? *label : base + std::to_string(i);
            if (auto held = row_of.find(id); held != row_of.end()) {
                if (stock_twin(spec.table, scan.used[id], name))
                    continue;
                DuplicateId d{id, scan.used[id], name, {}};
                std::string at = base + std::to_string(held->second) + ".", now = base + std::to_string(i) + ".";
                auto field = [&text](const std::string &path) { return text(path).value_or(std::string()); };
                d.shared = shared_of(field(at + "game_setup_modes"), field(at + "seasons"), field(now + "game_setup_modes"),
                                     field(now + "seasons"), mode_ids, season_ids);
                scan.duplicates.push_back(std::move(d));
            } else {
                row_of[id] = i;
                scan.used[id] = name;
            }
            top = std::max(top, id);
        }
        scan.lo = top + 1;
        scan.hi = spec.cap;
        if (std::string_view(spec.registry) == "vehicle.package")
            set_holes(scan, VEHICLE_PACKAGE_POOL_FIRST, spec.cap, [](int64_t) { return true; });
        else if (spec.first > 0)
            set_holes(scan, spec.first, spec.cap, [](int64_t) { return true; });
        out.push_back(std::move(scan));
    }
    return out;
}

}
