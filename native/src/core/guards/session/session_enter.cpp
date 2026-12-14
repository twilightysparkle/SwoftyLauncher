#include "core/guards/guard.hpp"
#include "core/guards/memory.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/session_enter_logic.hpp"
#include "core/boxes/mode_probe.hpp"
#include "core/boxes/options_store.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <vector>

// Session enter AI record guard (re/db/functions.tsv Sess_Ai_BuildVehicleRecords, F1_25.exe+0x38a0e00).
//
// Game_GameModule_OnSessionEnter calls Sess_Ai_BuildVehicleRecords, which builds one 0x188-byte record for each vehicle
// slot; later code reads the records at [manager + 0x128] by vehicle slot. For a vehicle it hashes the car's name and
// looks the hash up in the map of each asset group in [manager + 0x108], stopping at the first group without it (the
// loader's "Asset group not found" line); the nodes found go into a local vector. The record is built from the first
// node with no check that there is one (mov rax,[rax] at 0x1438a41bc). A car that no group lists leaves the vector
// null, and the session start faults reading 0x0 (Supercars and era boxes on community tracks that carry no AI asset
// groups for those cars).
//
// site_Sess_AiRecords_NameHash is the instruction after the name hash is computed (r13 = hash, rcx = manager). When
// group 0's map (an MSVC std::map: head +0 leftmost, +8 root, node left +0, right +0x10, isnil byte +0x19, key +0x20)
// lacks the hash, the guard replaces r13 with the key of the map's leftmost node, so the game's own code finds a node
// and builds a full record in the vehicle's slot; the car borrows another car's AI entry. A hash group 0 lists runs the
// game's code unchanged.
//
// SWOFTY_SESSION_ENTER_GUARD=0 turns it off. SWOFTY_SESSION_ENTER_LOG=1 logs every slot's AI record, its own or the
// one it borrows, where by default only the first borrowed ones are logged.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (session enter guard)";
constexpr const char *HASH = "site_Sess_AiRecords_NameHash";

namespace guards = swofty_core::guards;
namespace se = runtime::session_enter;

guards::LogFirst<se::LOG_FIRST> skips{"fixes"};
se::Memo memo;
constexpr uint64_t SLOW_US = 5000;
guards::LogFirst<se::LOG_FIRST> slow_logged;

bool equal_performance_on()
{
    uintptr_t find = swofty::api && swofty::api->resolve ? swofty::api->resolve("Game_OptionsStore_FindOption") : 0,
              slot = swofty::api && swofty::api->resolve ? swofty::api->resolve("g_Game_OptionsStore") : 0;
    if (!find || !slot || !swofty::mem::readable(reinterpret_cast<void *>(slot), 8))
        return false;
    void *store = *reinterpret_cast<void **>(slot), *option = nullptr;
    int index = -1;
    return runtime::options_store::find(find, store, "car_performance_state", option) == runtime::options_store::Found::ok &&
           runtime::options_store::get_index(option, index) && index == 1;
}

int32_t session_type()
{
    uintptr_t at = swofty::api && swofty::api->resolve ? swofty::api->resolve("g_Sess_TyreRulesSessionType") : 0;
    uint32_t type = 0;
    if (!at || !swofty::mem::readable(reinterpret_cast<void *>(at), 4))
        return -1;
    type = *reinterpret_cast<uint32_t *>(at);
    return type <= 64 ? int32_t(type) : -1;
}

se::EqualSweep equal;

void name_hash(SwoftyContext *c)
{
    uint32_t slot = se::slot_index(guards::read_catching_faults, nullptr, c->rsp);
    int32_t type = runtime::current_game_mode_is_time_trial() ? se::SESSION_TIME_TRIAL : session_type();
    bool on = equal_performance_on();
    uint64_t own = c->r13, want = equal.pick(slot, own, on, type);
    if (want != own) {
        c->r13 = want;
        static guards::LogFirst<se::LOG_FIRST> swaps{"equal-perf"};
        if (auto line = swaps.note())
            swofty::log("[equal-perf] vehicle slot %u (AI hash %llx) takes the AI record of slot 0's car (%llx): Equal "
                        "Performance is on (session type %d)%s",
                        slot, (unsigned long long)own, (unsigned long long)want, type, line.tail);
    } else if (on && slot == 0 && type != se::SESSION_TIME_TRIAL) {
        swofty::log("[equal-perf] Equal Performance is on (session type %d): every slot takes slot 0's AI record (%llx)", type,
                    (unsigned long long)own);
    }
    LARGE_INTEGER t0, t1, hz;
    QueryPerformanceCounter(&t0);
    se::Fix f = memo.decide(c->rcx, c->rsp, c->r13, GetTickCount64(), guards::read_catching_faults, nullptr);
    QueryPerformanceCounter(&t1);
    QueryPerformanceFrequency(&hz);
    uint64_t us = static_cast<uint64_t>(t1.QuadPart - t0.QuadPart) * 1000000 / static_cast<uint64_t>(hz.QuadPart);
    if (us >= SLOW_US && slow_logged.note()) {
        swofty::log("[session] name hash decision took %llu us (memo %d hits, %d misses)", (unsigned long long)us, memo.hits,
                    memo.misses);
    }
    static const bool every = [] {
        char v[4] = {};
        return GetEnvironmentVariableA("SWOFTY_SESSION_ENTER_LOG", v, sizeof v) && v[0] == '1';
    }();
    if (every) {
        uint32_t index = f.replace ? f.index : se::slot_index(guards::read_catching_faults, nullptr, c->rsp);
        if (f.replace)
            swofty::log("[session] AI record: vehicle slot %u (hash %llx) borrows %llx", index, (unsigned long long)c->r13,
                        (unsigned long long)f.key);
        else
            swofty::log("[session] AI record: vehicle slot %u (hash %llx) %s", index, (unsigned long long)c->r13,
                        f.decided ? "has its own" : "undecided");
    }
    if (!f.replace)
        return;
    uint64_t hash = c->r13;
    c->r13 = f.key;
    auto line = skips.note();
    if (!line)
        return;
    swofty::log("[session] vehicle slot %u (hash %llx) is in no AI asset group; using %llx for its AI record%s", f.index,
                (unsigned long long)hash, (unsigned long long)f.key, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::session_enter,
                        {
                            .set = MIXIN,
                            .name = "[session] enter guard",
                            .env = "SWOFTY_SESSION_ENTER_GUARD",
                            .needs = {HASH},
                            .mixins = {{HASH, SWOFTY_MIXIN_SITE, 100, (void *)&name_hash, nullptr}},
                            .armed = "a car that no AI asset group lists borrows an entry for its AI record",
                        }};

}
