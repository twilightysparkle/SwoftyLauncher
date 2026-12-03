#include "core/career/my_team/my_team.hpp"

#include "core/career/my_team/adopt_logic.hpp"
#include "core/career/ops/tables.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mixin.hpp>

#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <vector>

// The real grid of a career data group, read from the game database: the career's entrant list (labelled as its data
// group) names its season grid first in entrant_list_references (f1_2025, f1_2026; when the references are not
// readable, the list named as the group without "career_"); each of that list's entrants is a seat {team, driver}. A
// seat with no driver names an entrant template (entrant_reference, a row of entrants.entrant_lists.entrants such as
// f1_2026-lando_norris) whose driver it takes, as the game's entrant loader does.
// Names are the game's own text for the rows' display keys in the current language.

namespace career::my_team {

namespace {

namespace live = career::ops::live;
namespace al = adopt_logic;

constexpr int64_t MAX_ROWS = 8192;

int find_row(const SwoftyDb *db, const std::string &table, const std::string &stem, const std::string &label)
{
    int64_t n = 0;
    if (!live::db_int(db, table + "._" + stem + "_instancecount_", n) || n <= 0 || n > MAX_ROWS)
        return -1;
    for (int64_t i = 0; i < n; i++) {
        std::string name;
        if (live::db_text(db, table + "." + stem + "_" + std::to_string(i) + "._metadata_", name) && name == label)
            return int(i);
    }
    return -1;
}

std::string text(const std::string &key)
{
    const SwoftyLang *l = runtime::lang_table();
    char buf[160] = {};
    size_t n = 0;
    if (key.empty() || !l || !l->text || l->text(key.c_str(), buf, sizeof buf, &n) != SWOFTY_ASSET_OK)
        return {};
    return std::string(buf, strnlen(buf, sizeof buf));
}

std::string row_text(const SwoftyDb *db, const std::string &row, const char *key)
{
    std::string k;
    return live::db_text(db, row + "." + key, k) ? text(k) : std::string();
}

std::string team_name(const SwoftyDb *db, const std::string &label)
{
    int r = find_row(db, "entrants.teams", "team", label);
    std::string t = r < 0 ? std::string() : row_text(db, "entrants.teams.team_" + std::to_string(r), "display_name");
    return t.empty() ? label : t;
}

std::string driver_name(const SwoftyDb *db, const std::string &label)
{
    int r = find_row(db, "entrants.drivers", "driver", label);
    if (r < 0)
        return label;
    std::string row = "entrants.drivers.driver_" + std::to_string(r), full = row_text(db, row, "full_name");
    if (!full.empty())
        return full;
    std::string first = row_text(db, row, "first_name"), last = row_text(db, row, "last_name");
    return first.empty() && last.empty() ? label : first + (first.empty() || last.empty() ? "" : " ") + last;
}

std::string grid_list(const SwoftyDb *db, const std::string &group)
{
    int r = find_row(db, "entrants.entrant_lists", "entrant_list", group);
    std::string refs;
    if (r < 0 ||
        !live::db_text(db, "entrants.entrant_lists.entrant_list_" + std::to_string(r) + ".entrant_list_references", refs)) {
        std::string season = group;
        if (size_t c = season.find("career_"); c != std::string::npos)
            season.erase(c, 7);
        return season;
    }
    std::string first = refs.substr(0, refs.find(','));
    return first.empty() ? group : first;
}

uint32_t stat_of(int s) { return s < 0 ? al::NONE : uint32_t(s); }

std::map<std::string, std::string> template_drivers(const SwoftyDb *db)
{
    std::map<std::string, std::string> out;
    int64_t n = 0;
    const std::string table = "entrants.entrant_lists.entrants";
    if (!live::db_int(db, table + "._entrant_instancecount_", n) || n <= 0 || n > MAX_ROWS)
        return out;
    for (int64_t i = 0; i < n; i++) {
        std::string row = table + ".entrant_" + std::to_string(i), name, driver;
        if (live::db_text(db, row + "._metadata_", name) && live::db_text(db, row + ".driver", driver))
            out[name] = driver;
    }
    return out;
}

}

std::string team_display_name(const std::string &label)
{
    static std::mutex lock;
    static std::map<std::string, std::string> names;
    {
        std::lock_guard<std::mutex> g(lock);
        if (auto it = names.find(label); it != names.end())
            return it->second;
    }
    const SwoftyDb *db = runtime::db_table();
    if (!db || !db->available || !db->available())
        return label;
    std::string name = team_name(db, label);
    std::lock_guard<std::mutex> g(lock);
    names[label] = name;
    return name;
}

int grid_teams(const char *data_group, char *json, size_t cap, size_t *len)
{
    if (!data_group || !*data_group)
        return SWOFTY_ASSET_INVALID;
    const SwoftyDb *db = runtime::db_table();
    if (!db || !db->available || !db->available())
        return SWOFTY_ASSET_LATE;
    std::string list = grid_list(db, data_group);
    int r = find_row(db, "entrants.entrant_lists", "entrant_list", list);
    int64_t n = 0;
    std::string base = "entrants.entrant_lists.entrant_list_" + std::to_string(r);
    if (r < 0 || !live::db_int(db, base + "._entrant_instancecount_", n) || n <= 0 || n > MAX_ROWS)
        return SWOFTY_ASSET_INVALID;
    std::vector<al::GridTeam> teams;
    std::map<std::string, std::string> templates;
    bool templates_read = false;
    for (int64_t i = 0; i < n; i++) {
        std::string row = base + ".entrant_" + std::to_string(i), team, driver, ref;
        if (!live::db_text(db, row + ".team", team))
            continue;
        if (!live::db_text(db, row + ".driver", driver) && live::db_text(db, row + ".entrant_reference", ref)) {
            if (!templates_read)
                templates = template_drivers(db), templates_read = true;
            if (auto it = templates.find(ref); it != templates.end())
                driver = it->second;
        }
        if (driver.empty())
            continue;
        al::GridTeam t{stat_of(live::resolve_team("game/" + team)), team, team_name(db, team), {}};
        al::GridDriver d{stat_of(live::resolve_driver("game/" + driver)), driver, driver_name(db, driver)};
        al::add_seat(teams, t, d);
    }
    if (teams.empty()) {
        std::string key = base + ".entrant_0.team";
        const char *raw = nullptr;
        SwoftyDbValue v{};
        int at = db->string_at(key.c_str(), &raw), got = db->get(key.c_str(), &v);
        swofty::log("[myteam] grid: %s (list %s, entrant list %d) has %lld entrant(s) but no seat read; %s: string_at %d "
                    "\"%s\", get %d tag %u",
                    data_group, list.c_str(), r, (long long)n, key.c_str(), at, raw ? raw : "", got, unsigned(v.tag));
    }
    std::string out = al::grid_json(teams);
    if (len)
        *len = out.size();
    if (!json || cap < out.size() + 1)
        return SWOFTY_TOO_SMALL;
    std::memcpy(json, out.c_str(), out.size() + 1);
    return SWOFTY_ASSET_OK;
}

}
