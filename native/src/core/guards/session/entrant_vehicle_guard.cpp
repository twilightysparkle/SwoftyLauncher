#include "core/guards/guard.hpp"
#include "core/guards/session/entrant_vehicle_logic.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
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
// The parser is one caller of Ent_Pack_VehicleRef among many. The track data reader (Game_TrackDataRecord_Ctor) passes
// it TrackSafetyCarData.safety_car_vehicle the same way, and a key with no row there faults at boot too
// (F1_25.exe+0xc94d29e on Steam build 26566308). Not every name with no row faults: an empty end slot gives id 0, and
// callers keep that. So once the site is armed the guard also wraps the function and hooks its read of the slot
// (S_STAT_READ). Only a read that would fault is changed: it reads an empty slot, the caller gets the empty ref, and the
// track reader gets one of the game's own safety cars instead. The function and the track reader's return address come
// from the reader's call (S_TRACK_CAR, S_TRACK_RETURN).
//
// SWOFTY_ENTRANT_VEHICLE_GUARD=0 turns all of it off.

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

    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool readable(uint64_t a, size_t n) { return mem::readable(static_cast<uintptr_t>(a), n); }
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

const runtime::Sig S_TRACK_CAR{"Ent_Pack_VehicleRef", ev::TRACK_CALL,         0x25069b0,         runtime::Sig::rel32,
                               ev::TRACK_CALL_AT,     ev::TRACK_CALL_DISP_AT, ev::TRACK_CALL_LEN};
const runtime::Sig S_TRACK_RETURN{
    "site_Game_TrackData_SafetyCarRefReturn", ev::TRACK_CALL, 0x2e47bdd, runtime::Sig::addr, 0, ev::TRACK_CALL_END, 0};

const runtime::Sig S_STAT_READ{
    "site_Ent_Pack_VehicleRef_StatRead", ev::STAT_READ, 0xcca2c8d, runtime::Sig::addr, 0, ev::STAT_READ_AT, 0, ".data1"};

safetyhook::InlineHook h_pack;
safetyhook::MidHook h_read;
const uint64_t EMPTY_SLOT = 0;
thread_local bool bad_read = false;
uintptr_t track_return = 0;
guards::FirstKeys<std::string, ev::LOG_LIMIT> looked_up{"vehicles"};

void stat_read(safetyhook::Context &c)
{
    Game game;
    if (!ev::faults(game, c.rax))
        return;
    c.rax = reinterpret_cast<uintptr_t>(&EMPTY_SLOT);
    bad_read = true;
}

uint32_t *pack_vehicle_ref(uint32_t *out, const char *name)
{
    bad_read = false;
    uint32_t *packed = h_pack.call<uint32_t *>(out, name);
    if (!bad_read)
        return packed;
    const uintptr_t caller = reinterpret_cast<uintptr_t>(__builtin_return_address(0));
    const bool safety_car = caller == track_return;
    Game game;
    std::string vehicle;
    if (!name || !game.text(reinterpret_cast<uint64_t>(name), vehicle))
        vehicle = "(unreadable)";
    const char *stock = safety_car ? ev::stock_car(game) : nullptr;
    if (auto line = looked_up.note(std::to_string(caller) + "=" + vehicle)) {
        if (stock)
            swofty::log("[session] entrant vehicle: a track's safety car names vehicle '%s', which has no entrants.vehicles "
                        "row (the addon that adds it is off or gone, or an import replaced its rows); the game's %s is used%s",
                        vehicle.c_str(), stock, line.tail);
        else
            swofty::log("[session] entrant vehicle: %s (return address F1_25.exe+0x%llx) looks up vehicle '%s', which has "
                        "no entrants.vehicles row; it gets no vehicle%s",
                        safety_car ? "a track's safety car" : "the game",
                        (unsigned long long)(caller - swofty::api->module_base()), vehicle.c_str(), line.tail);
    }
    if (stock) {
        bad_read = false;
        packed = h_pack.call<uint32_t *>(out, stock);
        if (!bad_read)
            return packed;
    }
    *out = ev::EMPTY_REF;
    return out;
}

void wrap_lookup()
{
    const uintptr_t pack = runtime::find(S_TRACK_CAR, "entrant vehicle guard", "session");
    track_return = runtime::find(S_TRACK_RETURN, "entrant vehicle guard", "session");
    const uintptr_t read = runtime::find(S_STAT_READ, "entrant vehicle guard", "session");
    // A target outside the game's image would be a misread call, and hooking it would fault.
    MEMORY_BASIC_INFORMATION page{};
    const bool in_game = pack && VirtualQuery(reinterpret_cast<const void *>(pack), &page, sizeof page) &&
                         reinterpret_cast<uintptr_t>(page.AllocationBase) == swofty::api->module_base();
    if (!in_game || !track_return || !read) {
        swofty::log("[session] entrant vehicle guard: the vehicle lookup is not found on this build, so only entrant rows "
                    "are guarded");
        return;
    }
    auto placed = runtime::loader::install(h_read, read, S_STAT_READ.what, stat_read);
    if (placed)
        placed = runtime::loader::install(h_pack, pack, S_TRACK_CAR.what, reinterpret_cast<void *>(&pack_vehicle_ref));
    if (!placed) {
        swofty::log("[session] entrant vehicle guard: the lookup hook failed: %s", placed.error.c_str());
        return;
    }
    swofty::log("[session] entrant vehicle guard armed: every vehicle lookup of a name with no row is answered without a fault");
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
                            .on_armed = wrap_lookup,
                        }};

}
