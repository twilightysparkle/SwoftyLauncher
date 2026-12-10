#include "core/guards/ai/ai_vehicle_slots_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/memory.hpp"
#include "core/hooks/guard.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// AI vehicle slot guard (re/db/functions.tsv Sess_Build_AiSystem, site_Sess_AiVehicleRegisterCall).
//
// Sess_Build_AiSystem registers one AI vehicle recordable for each vehicle of the session, the safety car included,
// with Sess_Recordable_Register(registry, name, AIRecordable, id, holder). The name is g_Sess_AiVehicleNameTable[idx],
// a table of 30 offsets ("AIVehicle_0" to "AIVehicle_29"), and the id is idx + 0x3d. Vehicle 31 reads the bytes of
// the first name as its offset and the register body faults on that name; past it the ids run into ResourcePoints
// (0x5b) and the other recordables up to 0x8f, and the replay reader and the AI teardown find recordables by their id.
//
// At the call (rcx = registry, rdx = name, r8 = AIRecordable with +0x10 idx and +0x11 id, r9d = id, sil = idx) a
// vehicle past the 30th gets a name of the core's ("AIVehicle_30" on) and the first id from 0x90 up that no
// recordable of the registry holds; no static caller registers an id past 0x8f. The id goes into r9d and the
// AIRecordable, whose +0x11 the AI teardown unregisters. Vehicles 1 to 30 keep the game's names and ids.
//
// SWOFTY_AI_VEHICLE_SLOTS_GUARD=0 turns it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (AI vehicle slot guard)";
constexpr const char *CALL = "site_Sess_AiVehicleRegisterCall";

namespace guards = swofty_core::guards;
namespace avs = runtime::ai_vehicle_slots;

guards::LogFirst<avs::LOG_FIRST> renamed{"vehicles"};
guards::LogFirst<1> odd;

void register_call(SwoftyContext *c)
{
    avs::Fix f = avs::decide(c->rcx, c->rsi, c->r9, guards::read_catching_faults, nullptr);
    if (f.outcome == avs::Outcome::stock)
        return;
    if (f.outcome != avs::Outcome::renamed) {
        const char *why = f.outcome == avs::Outcome::full ? "has no spare id left" : "does not match its id";
        if (odd.note())
            swofty::log("[ai] vehicle slot %u (register id 0x%02x) %s; left to the game", f.index, f.stock_id, why);
        return;
    }
    c->rdx = reinterpret_cast<uintptr_t>(f.name);
    c->r9 = (c->r9 & ~uintptr_t(0xff)) | f.id;
    bool stored = false;
    uint8_t index = 0;
    if (c->r8 && guards::read_catching_faults(c->r8 + avs::RECORDABLE_INDEX_AT, &index, 1, nullptr) && index == f.index)
        stored = swofty_core::hooks::guard::copy_memory(reinterpret_cast<void *>(c->r8 + avs::RECORDABLE_ID_AT), &f.id, 1);
    auto line = renamed.note();
    if (!line)
        return;
    swofty::log("[ai] vehicle slot %u is past the game's 30 names: %s, recordable id 0x%02x, teardown id %s%s", f.index, f.name,
                f.id, stored ? "stored" : "not stored", line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::ai_vehicle_slots,
                        {
                            .set = MIXIN,
                            .name = "[ai] vehicle slot guard",
                            .env = "SWOFTY_AI_VEHICLE_SLOTS_GUARD",
                            .needs = {CALL},
                            .mixins = {{CALL, SWOFTY_MIXIN_SITE, 100, (void *)&register_call, nullptr}},
                            .armed = "AI vehicles past the game's 30 get a name and a spare recordable id of their own",
                        }};

}
