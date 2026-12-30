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
// +0x28 of the record the cell holds, at two loads of its own. A car whose AI object has no cell record, seen on
// crew8006's Spa Francorchamps Reverse (a car of an online race after the first lap, or after a red flag), leaves the
// record 0 and cmp byte [rdx+0x28],0 at F1_25.exe+0x625991 faults reading 0x28 on an AI job thread. The second load,
// taken for other states of the car, faulted the same way at F1_25.exe+0x625df8 in a race on a Bugatti Au Mans map
// editor track.
//
// At each load of the record a missing one continues at the target of the je that follows that test, the path the game
// takes for a record whose byte is 0. The second load also gets the r14d of 7 the game sets between it and its test.
// The first skip at each load is logged.
//
// Each site is found by its own byte scan, so one that does not resolve leaves the other armed, and each je's target is
// read from its displacement. SWOFTY_AI_BEHAVIOUR_CELL_GUARD=0 turns both off.

namespace {

const runtime::Sig S_LOAD{"site_Ai_BehaviourTestBlock_CellLoad",
                          "48 8B 54 24 78 48 8B 12 80 7A 28 00 0F 84 ?? ?? ?? ?? 4C 8B 4E 54 4D 89 CC",
                          0x62594e,
                          runtime::Sig::addr,
                          0,
                          5,
                          0};

const runtime::Sig S_SECOND{"site_Ai_BehaviourTestBlock_SecondCellLoad",
                            "48 8B 54 24 78 48 8B 12 41 BE 07 00 00 00 80 7A 28 00 0F 84 ?? ?? ?? ?? 4C 8B 4E 54 4D 89 CC",
                            0x625daf,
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
                    "takes its zero path for it (first load)");
}

runtime::ai_behaviour_cell::Tally second_tally;
safetyhook::MidHook h_second;
uintptr_t second_zero_target = 0;

void second_load(safetyhook::Context &c)
{
    if (!runtime::ai_behaviour_cell::skip_second(c, second_zero_target))
        return;
    if (second_tally.first())
        swofty::log("[ai] behaviour cell: a car's AI object has no cell record for its behaviour test block; the block "
                    "takes its zero path for it (second load)");
}

uintptr_t second_site()
{
    uintptr_t at = runtime::find(S_SECOND, "behaviour cell guard", "ai");
    if (!at) {
        swofty::log("[ai] behaviour cell guard, second load off: needs %s, which this build does not resolve", S_SECOND.what);
        return 0;
    }
    uintptr_t je = at + runtime::ai_behaviour_cell::SECOND_JE;
    second_zero_target = runtime::ai_behaviour_cell::je_target(je, reinterpret_cast<const uint8_t *>(je));
    if (!second_zero_target) {
        swofty::log("[ai] behaviour cell guard, second load off: %s is not followed by the expected je", S_SECOND.what);
        return 0;
    }
    return at;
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

const swofty_core::guards::MidHookSpec second_spec{
    .name = "[ai] behaviour cell guard, second load",
    .env = "SWOFTY_AI_BEHAVIOUR_CELL_GUARD",
    .site = second_site,
    .destination = second_load,
    .hook = h_second,
    .armed = "a car with no cell record also takes the block's zero path at the evaluator's second load of it",
};

const swofty_core::guards::MidHookSpec spec{
    .name = "[ai] behaviour cell guard",
    .env = "SWOFTY_AI_BEHAVIOUR_CELL_GUARD",
    .site = site,
    .destination = cell_load,
    .hook = h_load,
    .armed = "a car whose AI object has no cell record for its behaviour test block takes the block's zero path "
             "instead of faulting",
    .also = &second_spec,
};

}

SWOFTY_MID_HOOK_GUARD(ai_behaviour_cell, "ai behaviour cell guard", spec)
