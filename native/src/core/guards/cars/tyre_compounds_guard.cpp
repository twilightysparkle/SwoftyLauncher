#include "core/guards/cars/tyre_compounds_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/memory.hpp"
#include "core/live/entrant_ids.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Tyre compounds guard (Live_TyreSlots_Build_Thunk, F1_25.exe+0x2ea0ad0 on Steam 26566308).
//
// Every reader of a car's tyre slot table has it filled by one function from the car's own compound class and the
// session track's three dry compounds. An F2-layout class (Medium, Harder, Wet) at a track whose data names F1 compounds
// loses both dry options, so only Wet is left. Readers look an option up, then its fallback (option >= 3 ? 4 : 1), and use
// a null slot when neither is there: the lap time estimate per compound a practice or qualifying session makes for each car
// when it starts (Sess_PitDecision_EvaluateCompoundTimes) faulted reading 0x18 at F1_25.exe+0xf0684db in a room with
// Vector Karts, whose cars are built on the F2 car, and the race strategy code has the same lookup.
//
// The guard hands the function the compounds tyre_compounds_logic.hpp chooses from the class's own track data, so the
// table holds the dry options with compounds of the class, whose wear and grip the car's own tyre data has. The game's
// track data is not written, and a class that holds the track's compounds gets the game's own selection.
//
// SWOFTY_TYRE_COMPOUNDS_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace live = swofty_core::live;
namespace mem = swofty::mem;
namespace tc = runtime::tyre_compounds;

const runtime::Sig S_BUILD{"Live_TyreSlots_Build_Thunk",
                           "49 83 C0 48 4D 89 86 88 00 00 00 4C 89 F2 E8 ?? ?? ?? ?? EB 0B 49 C7 86 88 00 00 00 00 00 00 00",
                           0x2e9e540,
                           runtime::Sig::rel32,
                           0xe,
                           0xf,
                           5};
const runtime::Sig S_TRACK_DATA{"k_Trk_TrackDataSystemKey",
                                "48 8D 05 ?? ?? ?? ?? 48 89 44 24 50 48 8D 54 24 50 48 89 D9 E8 ?? ?? ?? ?? 48 C1 E0 04 48 03 "
                                "43 18 48 3B 43 20 74 06 48 8B 70 08 EB 02 31 F6 48 8B 87 C0 00 00 00",
                                0x6080ce8,
                                runtime::Sig::riprel,
                                0,
                                3,
                                7};
constexpr const char *GAME_MANAGER = "g_Game_Manager";
constexpr int LOG_FIRST = 8;

safetyhook::InlineHook h_build;
uintptr_t manager = 0, track_data_key = 0;
guards::LogFirst<LOG_FIRST> logged{"tables"};

struct Mem {
    bool read(uintptr_t a, void *out, size_t n) const { return guards::read_if_readable(a, out, n, nullptr); }
    template <class T> bool get(uintptr_t a, T &out) const { return read(a, &out, sizeof out); }
};

int compound_id(uint64_t compound)
{
    uint8_t id = 0;
    return compound && mem::read(uintptr_t(compound), id) ? int(id) : -1;
}

void build(void *compound_class, void *slots, const void *selection)
{
    thread_local live::entrant_ids::SystemSlot slot;
    uintptr_t system = live::entrant_ids::system_by_key(Mem{}, manager, track_data_key, slot);
    tc::Choice c = tc::choose(uint64_t(compound_class), uint64_t(selection), system, guards::read_if_readable, nullptr);
    if (!c.dropped) {
        h_build.call<void>(compound_class, slots, selection);
        return;
    }
    h_build.call<void>(compound_class, slots, static_cast<const void *>(c.compounds.data()));
    if (auto line = logged.note())
        swofty::log("[tyres] compounds guard: a car's compound class has none of the track's compounds for %u dry option(s); "
                    "%s (softer %d, medium %d, harder %d)%s",
                    unsigned(__builtin_popcount(c.dropped)),
                    c.replaced ? "the class's own track data names them instead"
                               : "no track data of the class names them, so each takes its first compound",
                    compound_id(c.compounds[0]), compound_id(c.compounds[1]), compound_id(c.compounds[2]), line.tail);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_TYRE_COMPOUNDS_GUARD", v)) {
        swofty::log("[tyres] compounds guard off (SWOFTY_TYRE_COMPOUNDS_GUARD=%s)", v);
        return;
    }
    uintptr_t at = runtime::find(S_BUILD, "compounds guard", "tyres");
    if (!at) {
        swofty::log("[tyres] compounds guard off: needs %s, which this build does not resolve", S_BUILD.what);
        return;
    }
    manager = uintptr_t(swofty::api->resolve(GAME_MANAGER));
    track_data_key = runtime::find(S_TRACK_DATA, "compounds guard", "tyres");
    runtime::loader::Installed r = runtime::loader::install(h_build, at, S_BUILD.what, reinterpret_cast<void *>(&build));
    if (!r) {
        swofty::log("[tyres] compounds guard: %s: the hook failed: %s", S_BUILD.what, r.error.c_str());
        return;
    }
    swofty::log("[tyres] compounds guard armed: a car whose compound class lacks the track's compounds keeps its dry tyres, "
                "track data %s",
                manager && track_data_key ? "read" : "not read");
}

}

SWOFTY_HOOK_GUARD(tyre_compounds, "tyre compounds guard", setup)
