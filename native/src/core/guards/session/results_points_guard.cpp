#include "core/guards/mid_hook.hpp"
#include "core/guards/session/results_points_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Session results points guard (re/db/functions.tsv Game_SessionResults_PopulateTable).
//
// The results screen's table builder reads each entrant's points for the session from the career's per-weekend stat
// table. For a Race or Sprint results view it searches the weekend's stat categories for the one whose type is 15
// (Race) or 16 (Race 2 / Sprint), the record kept in rdi, and then, for every result row, walks that record's
// {id, value} entries (the vector at +0x08..+0x10) for the row's entrant. No category is stored for a session in which
// nothing was scored, as with the Custom Points System add-on's "No points" sprint, so the search leaves rdi 0 and the
// walk's first read (mov rdx,[r8+8] at F1_25.exe+0x183742d, reading 0x8) faults when the results screen opens, or when
// advancing from it.
//
// At the store of the record (site_Game_SessionResults_PointsRecordStore) a missing record is replaced with a block of
// zeros, whose empty entry vector sends every row down the game's own path for an entrant with no entry: no points. A
// record that was found runs the game's code unchanged. The first replacement is logged.
//
// The site is found by byte scan. SWOFTY_RESULTS_POINTS_GUARD=0 turns it off.

namespace {

const runtime::Sig S_STORE{"site_Game_SessionResults_PointsRecordStore",
                           "48 89 BC 24 D8 00 00 00 4E 8D 3C 34 49 81 C7 80 0E 00 00 31 ED C5 C8 57 F6",
                           0x1835bba,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};

alignas(16) uint8_t empty_record[runtime::results_points::BLOCK_BYTES] = {};
runtime::results_points::Tally tally;
safetyhook::MidHook h_store;

void record_store(safetyhook::Context &c)
{
    if (!runtime::results_points::missing(c.rdi))
        return;
    c.rdi = runtime::results_points::record_to_read(c.rdi, reinterpret_cast<uint64_t>(empty_record));
    if (tally.first())
        swofty::log("[session] results points: the results table has no points record for this session (nothing was "
                    "scored in it, as with a sprint set to no points); its rows show no points instead of faulting");
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_STORE, "results points guard", "session");
    if (!at)
        swofty::log("[session] results points guard off: needs %s, which this build does not resolve", S_STORE.what);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] results points guard",
    .env = "SWOFTY_RESULTS_POINTS_GUARD",
    .site = site,
    .destination = record_store,
    .hook = h_store,
    .armed = "a session whose results table has no points record shows no points instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(results_points, "session results points guard", spec)
