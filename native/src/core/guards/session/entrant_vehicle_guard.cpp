#include "core/guards/guard.hpp"
#include "core/guards/session/entrant_vehicle_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <string>

// Entrant vehicle guard (re/db/functions.tsv Sess_Parse_Entrant; re/bindings/session/
// site_Sess_Parse_Entrant_VehicleRef.json, F1_25.exe+0x2454e4e on Steam build 26566308).
//
// Sess_Parse_Entrant reads one entrant row. A row that names a vehicle is turned into a vehicle ref by
// Ent_Pack_VehicleRef, which looks the name up in entrants.vehicles and reads "<row>.stat_id" without checking that
// either was found: a name with no row looks up "Invalid.stat_id" and reads the table's end slot as a pointer
// (ACCESS_VIOLATION in Ent_Pack_VehicleRef, at boot when an entrant list holds the row). A row that names no vehicle
// takes the next branch instead and stores the empty ref 0x3fff0000.
//
// site_Sess_Parse_Entrant_VehicleRef is the call's argument setup (rdx = the name, r15 = the entrant row cursor). When
// entrants.vehicles has no row for the name the guard continues at the empty-vehicle branch, 0xc bytes on, which the
// binding's pattern holds. Each list, entrant and name is logged once. A name with a row, or a database that can't be
// read, runs the game's code unchanged.
//
// SWOFTY_ENTRANT_VEHICLE_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ev = runtime::entrant_vehicle;

constexpr const char *MIXIN = "swofty_core.dll (entrant vehicle guard)";
constexpr const char *SITE = "site_Sess_Parse_Entrant_VehicleRef";

uintptr_t site = 0;
guards::FirstKeys<std::string, ev::LOG_LIMIT> logged{"entrants"};

struct Game {
    bool text(uint64_t a, std::string &out) { return mem::c_string(static_cast<uintptr_t>(a), out, ev::TEXT_CHARS); }

    ev::Row vehicle_row(const std::string &name)
    {
        const SwoftyDb *db = runtime::db_table();
        if (!db)
            return ev::Row::unknown;
        SwoftyDbCursor c{};
        int r = db->row("entrants.vehicles", name.c_str(), &c);
        if (r == SWOFTY_ASSET_OK)
            return ev::Row::present;
        return r == SWOFTY_ASSET_INVALID ? ev::Row::missing : ev::Row::unknown;
    }
};

void vehicle_ref(SwoftyContext *c)
{
    Game game;
    ev::Miss miss;
    if (!ev::missing(game, c->r15, c->rdx, miss))
        return;
    c->rip = site + ev::EMPTY_FROM_SITE;
    if (auto line = logged.note(miss.key()))
        swofty::log("[session] entrant vehicle: %s of %s names vehicle '%s', which has no entrants.vehicles row (the addon "
                    "that adds it is off or gone, or names it wrongly); the entrant is read as one that names no vehicle%s",
                    miss.entrant.c_str(), miss.list.c_str(), miss.vehicle.c_str(), line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::entrant_vehicle,
                        {
                            .set = MIXIN,
                            .name = "[session] entrant vehicle guard",
                            .env = "SWOFTY_ENTRANT_VEHICLE_GUARD",
                            .keeps = {{SITE, &site}},
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&vehicle_ref, nullptr}},
                            .armed = "an entrant whose vehicle has no entrants.vehicles row is read without a vehicle "
                                     "instead of faulting",
                        }};

}
