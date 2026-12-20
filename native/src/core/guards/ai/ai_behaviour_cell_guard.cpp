#include "core/guards/ai/ai_behaviour_cell_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// AI behaviour test block cell guard (re/db/functions.tsv Ai_BehaviourTestBlock_Evaluate).
//
// The evaluator reads a game database cell through the car's AI object, [[rec+0x40]+0x10], and tests the byte at
// +0x28 of the record the cell holds. A car whose AI object has no cell record, seen on crew8006's Spa Francorchamps
// Reverse (a car of an online race after the first lap, or after a red flag), leaves the record 0 and
// cmp byte [rdx+0x28],0 at F1_25.exe+0x625991 faults reading 0x28 on an AI job thread.
//
// At the load of the record a missing one continues at the je that follows the test, the path the game takes for a
// record whose byte is 0. The first skip is logged.
//
// The site is found by byte scan and the je's target is read from its displacement. SWOFTY_AI_BEHAVIOUR_CELL_GUARD=0
// turns it off.

namespace {

const runtime::Sig S_LOAD{"site_Ai_BehaviourTestBlock_CellLoad",
                          "48 8B 54 24 78 48 8B 12 80 7A 28 00 0F 84 ?? ?? ?? ?? 4C 8B 4E 54 4D 89 CC",
                          0x62594e,
                          runtime::Sig::addr,
                          0,
                          5,
                          0};

runtime::ai_behaviour_cell::Tally tally;
safetyhook::MidHook h_load;
uintptr_t site_at = 0;
uintptr_t zero_target = 0;

void cell_load(safetyhook::Context &c)
{
    if (!runtime::ai_behaviour_cell::missing(reinterpret_cast<const void *>(c.rdx)))
        return;
    c.rip = zero_target;
    if (tally.first())
        swofty::log("[ai] behaviour cell: a car's AI object has no cell record for its behaviour test block; the block "
                    "takes its zero path for it");
}

uintptr_t site()
{
    site_at = runtime::find(S_LOAD, "behaviour cell guard", "ai");
    if (!site_at) {
        swofty::log("[ai] behaviour cell guard off: needs %s, which this build does not resolve", S_LOAD.what);
        return 0;
    }
    zero_target = runtime::ai_behaviour_cell::zero_branch(site_at, reinterpret_cast<const uint8_t *>(site_at + 7));
    if (!zero_target) {
        swofty::log("[ai] behaviour cell guard off: %s is not followed by the expected je", S_LOAD.what);
        return 0;
    }
    return site_at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[ai] behaviour cell guard",
    .env = "SWOFTY_AI_BEHAVIOUR_CELL_GUARD",
    .site = site,
    .destination = cell_load,
    .hook = h_load,
    .armed = "a car whose AI object has no cell record for its behaviour test block takes the block's zero path "
             "instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(ai_behaviour_cell, "ai behaviour cell guard", spec)
