#include "core/career/my_team/my_team.hpp"

#include "core/career/my_team/identity_logic.hpp"
#include "core/career/ops/tables.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <set>
#include <string>

// An adopted team's identity in the My Team setup and its Team HQ (identity_logic.hpp has the rules).
// Colours: when the setup record is made while an adoption is pending, its team, team wear and livery colour triples
// take the team's colours from the game database, so what the wizard's Team identity tile would have set (HQ stripes,
// flags, teamwear) follows the real team.
// Badge: every My Team career's HQ shows the career's render badge
// (render_badges_flow, RenderBadgeViewModel). A real team has no badge record and its UI logo slice can't be drawn in a
// render badge layer, so while an adopted career's badge is set up (Game_RenderBadgeViewModel_SetupBadgeData) its
// record's background and emblem colours take the team's colours, and they are put back when the setup returns, so the
// save keeps the stock badge. The adopted state is the core's own (adoption(): pending in the wizard, else the loaded
// career's team), so a reload shows it with no addon.

namespace career::my_team {

namespace {

namespace il = identity_logic;
namespace live = career::ops::live;
namespace guards = swofty_core::guards;
namespace mem = swofty::mem;

constexpr const char *MIXIN = "swofty_core.dll (my team badge)";
constexpr const char *SETUP_BADGE = "Game_RenderBadgeViewModel_SetupBadgeData";
constexpr int64_t MAX_ROWS = 8192;
constexpr uintptr_t MAX_BADGES = 4096;

using SetupBadge = void(void *vm, uint32_t stat);

SetupBadge *orig_setup_badge = nullptr;
std::atomic<bool> armed{false};
std::mutex logged_lock;
std::set<std::string> logged;

void log_once(const std::string &key, const std::string &line)
{
    std::lock_guard<std::mutex> g(logged_lock);
    if (logged.insert(key).second)
        swofty::log("%s", line.c_str());
}

std::string adopted_label(std::string *state = nullptr)
{
    char json[512] = {};
    size_t len = 0;
    if (adoption(json, sizeof json, &len) != SWOFTY_ASSET_OK)
        return {};
    json::Value v;
    if (!json::parse(std::string(json, len), v) || v.type != json::Value::Obj)
        return {};
    if (state)
        *state = v["state"].str();
    return v["team_label"].str();
}

int team_row(const SwoftyDb *db, const std::string &label)
{
    int64_t n = 0;
    if (!live::db_int(db, "entrants.teams._team_instancecount_", n) || n <= 0 || n > MAX_ROWS)
        return -1;
    for (int64_t i = 0; i < n; i++) {
        std::string name;
        if (live::db_text(db, "entrants.teams.team_" + std::to_string(i) + "._metadata_", name) && name == label)
            return int(i);
    }
    return -1;
}

bool team_colours(const std::string &label, il::Colours &out)
{
    const SwoftyDb *db = runtime::db_table();
    if (!db || !db->available || !db->available())
        return false;
    int r = team_row(db, label);
    if (r < 0)
        return false;
    std::string row = "entrants.teams.team_" + std::to_string(r) + ".";
    static const char *const team[3] = {"primary_colour", "secondary_colour", "tertiary_colour"};
    static const char *const wear[3] = {"team_wear_primary_colour", "team_wear_secondary_colour", "team_wear_tertiary_colour"};
    out.wear_valid = true;
    for (int i = 0; i < 3; i++) {
        if (!live::db_int(db, row + team[i], out.team[i]))
            return false;
        out.wear_valid = live::db_int(db, row + wear[i], out.wear[i]) && out.wear_valid;
    }
    return true;
}

uintptr_t badge_record(uintptr_t vm, uint32_t stat)
{
    il::BadgeSlot slot = il::badge_slot(stat);
    uintptr_t entrants = 0, list = 0, begin = 0, end = 0, rec = 0;
    if (!slot.valid || !mem::read(vm + il::VM_ENTRANTS, entrants) || !entrants ||
        !mem::read(entrants + il::ENTRANTS_BADGES + slot.kind * il::BADGE_LIST_STRIDE, list) || !list ||
        !mem::read(list + 8, begin) || !mem::read(list + 0x10, end) || !begin || end < begin ||
        (end - begin) / il::BADGE_ENTRY > MAX_BADGES || slot.index >= (end - begin) / il::BADGE_ENTRY ||
        !mem::read(begin + slot.index * il::BADGE_ENTRY + 8, rec) || !rec || !mem::readable(rec, il::BADGE_RECORD_END))
        return 0;
    uint32_t key = 0;
    if (!mem::read(rec + il::BADGE_KEY, key) || key != stat)
        return 0;
    return rec;
}

std::string hex3(const uint32_t (&v)[3])
{
    char b[32];
    snprintf(b, sizeof b, "%08x %08x %08x", v[0], v[1], v[2]);
    return b;
}

void setup_badge(void *vm, uint32_t stat)
{
    std::string state, label = armed.load() ? adopted_label(&state) : std::string();
    if (label.empty())
        return orig_setup_badge(vm, stat);
    char key[96];
    snprintf(key, sizeof key, "%08x %s", stat, label.c_str());
    il::Colours c;
    uintptr_t rec = badge_record(reinterpret_cast<uintptr_t>(vm), stat);
    if (!rec || !team_colours(label, c)) {
        log_once(key, std::string("[myteam] badge ") + key + ": " +
                          (rec ? "no colours for the team in the game database" : "no badge record for this key") +
                          "; the stock badge is drawn");
        return orig_setup_badge(vm, stat);
    }
    il::BadgeColours team = il::badge_colours(c);
    uint32_t bg[3], emblem[3];
    std::memcpy(bg, reinterpret_cast<const void *>(rec + il::BADGE_BG_COLOURS), sizeof bg);
    std::memcpy(emblem, reinterpret_cast<const void *>(rec + il::BADGE_EMBLEM_COLOURS), sizeof emblem);
    std::memcpy(reinterpret_cast<void *>(rec + il::BADGE_BG_COLOURS), team.bg, sizeof team.bg);
    std::memcpy(reinterpret_cast<void *>(rec + il::BADGE_EMBLEM_COLOURS), team.emblem, sizeof team.emblem);
    orig_setup_badge(vm, stat);
    std::memcpy(reinterpret_cast<void *>(rec + il::BADGE_BG_COLOURS), bg, sizeof bg);
    std::memcpy(reinterpret_cast<void *>(rec + il::BADGE_EMBLEM_COLOURS), emblem, sizeof emblem);
    log_once(key, "[myteam] badge " + std::string(key) + " (" + state + "): background " + hex3(team.bg) + ", emblem " +
                      hex3(team.emblem) + " for the setup (the record's " + hex3(bg) + " / " + hex3(emblem) + " put back after)");
}

class BadgeGuard final : public guards::Guard {
public:
    BadgeGuard() : Guard(guards::CoreSetId::my_team_badge) {}

private:
    void build(std::vector<runtime::CoreMixins> &out) override
    {
        char v[16] = {};
        if (guards::env_off("SWOFTY_MYTEAM_BADGE", v)) {
            swofty::log("[myteam] badge off (SWOFTY_MYTEAM_BADGE=%s): an adopted career keeps the stock badge colours", v);
            return;
        }
        if (!runtime::enabled("career", nullptr))
            return;
        if (!swofty::api->resolve(SETUP_BADGE)) {
            swofty::log("[myteam] badge off: needs %s, which this build does not resolve", SETUP_BADGE);
            return;
        }
        out.push_back({MIXIN, {{SETUP_BADGE, SWOFTY_MIXIN_WRAP, 100, (void *)&setup_badge, (void **)&orig_setup_badge}}});
    }

    void settle() override
    {
        if (!offered_set(MIXIN))
            return;
        armed = runtime::core_mixins_active(MIXIN);
        swofty::log("[myteam] badge %s",
                    guards::install_state(armed, "armed: an adopted team's HQ badge takes the team's colours"));
    }
};

BadgeGuard guard;

}

void seed_identity(uintptr_t rec)
{
    std::string state, label = adopted_label(&state);
    if (label.empty() || state != "pending")
        return;
    il::Colours c;
    if (!team_colours(label, c)) {
        swofty::log("[myteam] identity: no colours for %s in the game database; the setup keeps the My Team colours",
                    label.c_str());
        return;
    }
    if (!mem::readable(rec, il::REC_COLOURS_END))
        return;
    uint8_t block[il::REC_COLOURS_END];
    std::memcpy(block, reinterpret_cast<const void *>(rec), sizeof block);
    il::seed(block, c);
    std::memcpy(reinterpret_cast<void *>(rec + il::REC_TEAM_COLOURS), block + il::REC_TEAM_COLOURS,
                il::REC_COLOURS_END - il::REC_TEAM_COLOURS);
    swofty::log("[myteam] identity: setup colours from %s: team %08x %08x %08x, team wear %08x %08x %08x%s", label.c_str(),
                il::rgba(c.team[0]), il::rgba(c.team[1]), il::rgba(c.team[2]), il::rgba(c.wear[0]), il::rgba(c.wear[1]),
                il::rgba(c.wear[2]), c.wear_valid ? "" : " (no team wear colours; the team's)");
}

}
