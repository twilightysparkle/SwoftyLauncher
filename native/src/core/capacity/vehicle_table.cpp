#include "core/capacity/vehicle_table.hpp"

#include "core/capacity/relocate.hpp"
#include "core/capacity/vehicle_table_logic.hpp"
#include "core/runtime/loader/hook_install.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <safetyhook.hpp>

#include <cstdint>
#include <cstdio>

// The vehicle table plan and its mirror (vehicle_table_logic.hpp). The plan's `finish` hooks the game's two writers of the
// table, both under the critical section at 0x146ce86a8 on the KB build:
//   site_Car_RegisterVehicleId (mov [rdi+0xe8], al): al = the new car's id (the count before it), rdi = its CarLive;
//     the count byte and the slot are written by the next instructions.
//   site_Car_VehicleTableRemove (mov [count], al): the freed slot already holds the last car, whose id is now cl; al =
//     the new count; the old last slot is cleared by the next instructions.
// Each hook first checks that the game's 32 slots and count still mirror the block (nothing else wrote either), then
// writes the mirror. The table emptying (session end) logs a summary of the checks; the first remove of a session logs
// which ids the player's cars hold (CarLive +0x124 is_ai), since .data1 code reads the player's car by its id.

namespace {

namespace cap = swofty_core::capacity;
namespace vt = swofty_core::capacity::vehicle_table;

constexpr const char *TABLE = "g_Sess_VehicleTable";
constexpr const char *COUNT = "g_Sess_VehicleCount";
constexpr const char *ADD = "site_Car_RegisterVehicleId";
constexpr const char *REMOVE = "site_Car_VehicleTableRemove";
constexpr uint64_t CAR_IS_AI = 0x124;
constexpr int LOGGED_MISMATCHES = 4;
constexpr const char *PLAYER_PAST = "; a player's id is past the game's 32 slots, so the .data1 code that reads the player's car "
                                    "by its id (force feedback, difficulty, race engineer variables) does not see it";

constinit vt::Mirror mirror;
constinit vt::Block block;
constinit safetyhook::MidHook *add_hook = nullptr;
constinit safetyhook::MidHook *remove_hook = nullptr;

struct Session {
    uint32_t adds = 0, removes = 0, most = 0, checks = 0, mismatches = 0;
    bool past_logged = false, player_logged = false;
};

constinit Session session;
constinit int mismatches_logged = 0;
constinit bool odd_logged = false;
constinit bool overflow_logged = false;

void note_mismatch(const char *when, uint32_t id, int slot)
{
    session.mismatches++;
    if (mismatches_logged++ >= LOGGED_MISMATCHES)
        return;
    if (slot == int(vt::GAME_SLOTS)) {
        swofty::log("[cap] vehicle table mirror: at the %s of id %u the game's count is %u, the block's %u clamped to 32 is %u",
                    when, id, unsigned(*mirror.count), unsigned(*block.count), vt::clamp(*block.count));
        return;
    }
    unsigned long long game = mirror.slots[slot], ours = block.slots[slot];
    swofty::log("[cap] vehicle table mirror: at the %s of id %u the game's slot %d holds 0x%llx, the block's 0x%llx", when, id,
                slot, game, ours);
}

void check(const char *when, uint32_t id, int skip)
{
    session.checks++;
    int at = vt::mismatch(mirror, block, skip);
    if (at >= 0)
        note_mismatch(when, id, at);
}

void log_players(uint32_t count)
{
    session.player_logged = true;
    char ids[96] = {};
    size_t used = 0;
    int players = 0;
    for (uint32_t j = 0; j < count && j < cap::VEHICLES; j++) {
        uint8_t is_ai = 1;
        uint64_t car = block.slots[j];
        if (!car || !swofty::mem::read(uintptr_t(car + CAR_IS_AI), is_ai) || is_ai)
            continue;
        players++;
        if (used < sizeof ids - 8)
            used += size_t(std::snprintf(ids + used, sizeof ids - used, "%s%u", used ? ", " : "", j));
    }
    bool past = false;
    for (uint32_t j = vt::GAME_SLOTS; j < count && j < cap::VEHICLES; j++) {
        uint8_t is_ai = 1;
        uint64_t car = block.slots[j];
        past |= car && swofty::mem::read(uintptr_t(car + CAR_IS_AI), is_ai) && !is_ai;
    }
    if (!players) {
        swofty::log("[cap] vehicle table: none of the %u cars is a player's (is_ai) at the session's first remove", count);
        return;
    }
    const char *what = players > 1 ? "cars have ids" : "car has id";
    swofty::log("[cap] vehicle table: the player's %s %s of %u%s", what, ids, count, past ? PLAYER_PAST : "");
}

void on_add(safetyhook::Context &c)
{
    uint32_t id = uint8_t(c.rax);
    uint64_t car = c.rdi;
    if (id != *block.count && !odd_logged) {
        odd_logged = true;
        swofty::log("[cap] vehicle table mirror: the adder gives id %u while the block counts %u", id, unsigned(*block.count));
    }
    if (id >= cap::VEHICLES && !overflow_logged) {
        overflow_logged = true;
        swofty::log("[cap] vehicle table: car id %u is past the block's %u slots; the game stores it past the block", id,
                    cap::VEHICLES);
    }
    check("add", id, -1);
    vt::on_add(mirror, id, car);
    session.adds++;
    if (id + 1 > session.most)
        session.most = id + 1;
    if (id >= vt::GAME_SLOTS && !session.past_logged) {
        session.past_logged = true;
        swofty::log("[cap] vehicle table: car id %u added; ids %u and up live in the core block only, the game's %u slots "
                    "(which .data1 code reads) hold ids 0 to %u",
                    id, vt::GAME_SLOTS, vt::GAME_SLOTS, vt::GAME_SLOTS - 1);
    }
}

void on_remove(safetyhook::Context &c)
{
    uint32_t count = uint8_t(c.rax), freed = uint8_t(c.rcx);
    if (count + 1 != *block.count && !odd_logged) {
        odd_logged = true;
        swofty::log("[cap] vehicle table mirror: the remover makes the count %u while the block counts %u", count,
                    unsigned(*block.count));
    }
    if (!session.player_logged)
        log_players(*block.count);
    check("remove", freed, int(freed));
    vt::on_remove(mirror, block, count);
    session.removes++;
    if (count)
        return;
    swofty::log("[cap] vehicle table mirror: the table emptied after %u adds and %u removes, at most %u cars at once (%u past "
                "the game's %u slots); the game's slots and count matched the block's at %u of %u checks",
                session.adds, session.removes, session.most, session.most > vt::GAME_SLOTS ? session.most - vt::GAME_SLOTS : 0,
                vt::GAME_SLOTS, session.checks - session.mismatches, session.checks);
    session = {};
}

safetyhook::MidHook *place(uint64_t at, const char *what, safetyhook::MidHookFn fn)
{
    auto *h = new safetyhook::MidHook;
    runtime::loader::Installed r = runtime::loader::install(*h, uintptr_t(at), what, fn);
    if (r)
        return h;
    swofty::log("[cap] vehicle table mirror: %s", r.why.c_str());
    delete h;
    return nullptr;
}

bool keep_mirror(uint64_t owner, uint64_t at)
{
    uint64_t adder = swofty::api->resolve(ADD), remover = swofty::api->resolve(REMOVE);
    if (!adder || !remover) {
        swofty::log("[cap] vehicle table mirror: %s does not resolve", adder ? REMOVE : ADD);
        return false;
    }
    mirror = {reinterpret_cast<uint64_t *>(owner + vt::TABLE_AT), reinterpret_cast<uint8_t *>(owner + vt::COUNT_AT)};
    block = {reinterpret_cast<const uint64_t *>(at + vt::TABLE_AT), reinterpret_cast<const uint8_t *>(at + vt::COUNT_AT)};
    add_hook = place(adder, ADD, on_add);
    remove_hook = add_hook ? place(remover, REMOVE, on_remove) : nullptr;
    if (!remove_hook) {
        // The adder's hook may have run: it stays allocated, disabled.
        if (add_hook)
            (void)add_hook->disable();
        return false;
    }
    unsigned long long a = adder, r = remover;
    swofty::log("[cap] vehicle table mirror: the game's %u slots and count follow the block's from the adder (0x%llx) and "
                "the remover (0x%llx)",
                vt::GAME_SLOTS, a, r);
    return true;
}

}

namespace swofty_core::capacity {

constinit const Plan vehicle_table_plan{
    .name = "vehicle table",
    .env = "SWOFTY_CAP_VEHICLE_TABLE",
    .owner = Owner::image(COUNT, vt::TABLE_AT + vt::GAME_SLOTS * 8),
    .moves = vt::MOVES,
    .accessors = {},
    .scans = vt::SCANS,
    .finish = keep_mirror,
};

VehicleTable live_vehicle_table()
{
    if (uint64_t at = block_of(vehicle_table_plan))
        return {at + vt::TABLE_AT, at + vt::COUNT_AT};
    uint64_t table = swofty::api->resolve(TABLE), count = swofty::api->resolve(COUNT);
    if (!table || !count)
        return {};
    return {table, count};
}

}
