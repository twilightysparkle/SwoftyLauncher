#include "core/apply/moments.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/session/car_engine_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <string>

// Car engine guard (re/db/functions.tsv Sess_Load_VehicleAiConfig; re/bindings/session/
// site_Sess_Load_VehicleAiConfig_EngineFind.json, F1_25.exe+0x25059ec on Steam build 26566308).
//
// Sess_Load_VehicleAiConfig builds a car's AI config at boot, for every available entrants.vehicles row, and again when a
// career loads its My Team cars. It looks the row's engine label up in entrants.engines and reads "stat_id" without
// checking that either was found: a missing row reads the map's info bytes; that faults unless slots 8-15 are all empty
// (ACCESS_VIOLATION at F1_25.exe+0x2505a14). A row without a stat_id reads the same. An engine supplier addon leaves such a car behind when the engine it names is switched off.
//
// site_Sess_Load_VehicleAiConfig_EngineFind is the lookup's argument setup (r8 = the label, rbp = the vehicle row). When
// entrants.engines has no row with a stat_id for the label the guard points r8 at the stock Ferrari engine of the car's season, for this
// lookup only. No database record is written. The loader does put the stand-in's stat id into the car's AI config.
// A career reads a team's supplier from its car each time and keeps none per team, so the car's own engine comes back with
// its addon; department schedule and upgrade progress worked out meanwhile was not traced.
//
// SWOFTY_CAR_ENGINE_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ce = runtime::car_engine;
namespace cn = career::calendar_needs;

constexpr const char *MIXIN = "swofty_core.dll (car engine guard)";
constexpr const char *SITE = "site_Sess_Load_VehicleAiConfig_EngineFind";

guards::FirstKeys<std::string, ce::LOG_LIMIT> logged{"cars"};

struct Game {
    bool text(uint64_t a, std::string &out) { return mem::c_string(static_cast<uintptr_t>(a), out, ce::TEXT_CHARS); }

    ce::Row engine_row(const std::string &label)
    {
        const SwoftyDb *db = runtime::db_table();
        if (!db)
            return ce::Row::unknown;
        SwoftyDbCursor c{};
        int r = db->row("entrants.engines", label.c_str(), &c);
        if (r == SWOFTY_ASSET_OK) {
            SwoftyDbValue stat{};
            r = db->cell(&c, "stat_id", &stat);
        }
        if (r == SWOFTY_ASSET_OK)
            return ce::Row::present;
        return r == SWOFTY_ASSET_INVALID ? ce::Row::missing : ce::Row::unknown;
    }

    std::string field(const std::string &row, const char *name)
    {
        const SwoftyDb *db = runtime::db_table();
        const char *s = nullptr;
        if (!db || db->string_at((row + "." + name).c_str(), &s) != SWOFTY_ASSET_OK || !s)
            return {};
        return s;
    }
};

std::string owners_of(const std::string &car)
{
    cn::Session session = cn::session_of(runtime::settings_json_text());
    auto rows = cn::row_owners(swofty_core::apply::moments::registry_file("row-ids.json"), session.profile, ce::VEHICLE_ROWS);
    return rows ? ce::owners(*rows, car, session.active) : std::string();
}

void engine_find(SwoftyContext *c)
{
    Game game;
    ce::Miss miss;
    if (!ce::missing(game, c->rbp, c->r8, miss))
        return;
    c->r8 = reinterpret_cast<uintptr_t>(miss.stand_in);
    if (auto line = logged.note(miss.car)) {
        const std::string addon = owners_of(miss.car);
        swofty::log("[session] car engine: vehicle '%s' (addon %s) needs engine '%s', which has no entrants.engines row "
                    "with a stat_id (the addon or the engine is switched off); it runs with the stock '%s' engine's stat "
                    "id%s. A career reads the supplier from the car, so its own engine comes back with it; engine upgrade "
                    "progress made meanwhile may be affected%s",
                    miss.car.c_str(), addon.empty() ? "unknown" : addon.c_str(), miss.engine.c_str(), miss.stand_in,
                    miss.season_known ? "" : " (the car's season could not be read)", line.tail);
    }
}

guards::SiteGuard guard{guards::CoreSetId::car_engine,
                        {
                            .set = MIXIN,
                            .name = "[session] car engine guard",
                            .env = "SWOFTY_CAR_ENGINE_GUARD",
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&engine_find, nullptr}},
                            .armed = "a car whose engine has no entrants.engines row runs with a stock engine instead of "
                                     "faulting",
                        }};

}
