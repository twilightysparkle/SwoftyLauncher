#include "core/guards/mid_hook.hpp"
#include "core/guards/session/track_probe_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Track probe set guard (re/db/functions.tsv Game_TrackRecord_BuildProbeAssetGroupPath).
//
// While it collects a track's asset requests the game looks up the track's probe set for the session and then that set's
// entry for one index, read from the local player's entrant (inferred: the team's position). The set holds a vector of
// entry pointers (begin +0x28, end +0x30) and the index is not compared with it: with a 13th team the entry at 12 is
// null and the load faults reading it (F1_25.exe+0x2e4c2a6 on the KB build, seen at a grid reveal with a 26-car grid).
//
// At the load of the vector's begin (rax = the index, r15 = the set) a missing entry takes the exit the function takes
// for a track with no probe set, which returns an empty path that the caller skips.
//
// The site is found by byte scan; the exit is read from the branch to it before the site.
// SWOFTY_TRACK_PROBE_GUARD=0 turns it off.

namespace {

namespace tp = runtime::track_probe;

const runtime::Sig S_ENTRY{"site_Game_TrackRecord_ProbeSetEntry",
                           "48 8B 43 08 4C 3B 78 78 0F 84 ?? ?? ?? ?? 48 8B 40 40 4C 8B 40 10 48 89 D9 48 89 F2 E8 ?? ?? "
                           "?? ?? 89 F8 49 8B 4F 28 48 8B 04 C1 48 8B 58 10",
                           0x2e4c29e,
                           runtime::Sig::addr,
                           0,
                           0x23,
                           0};

uintptr_t exit_at = 0;
tp::Tally tally;
safetyhook::MidHook h_entry;

void probe_entry(safetyhook::Context &c)
{
    const auto *set = reinterpret_cast<const uint8_t *>(c.r15);
    uintptr_t begin = *reinterpret_cast<const uintptr_t *>(set + 0x28);
    uintptr_t end = *reinterpret_cast<const uintptr_t *>(set + 0x30);
    if (!tp::missing(c.rax, begin, end))
        return;
    if (tally.first())
        swofty::log("[session] track probe set: no entry at index %llu (the set has %llu); the track loads without that "
                    "asset group",
                    (unsigned long long)c.rax, (unsigned long long)((end - begin) / sizeof(uintptr_t)));
    c.rip = exit_at;
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_ENTRY, "track probe set guard", "session");
    if (!at) {
        swofty::log("[session] track probe set guard off: needs %s, which this build does not resolve", S_ENTRY.what);
        return 0;
    }
    int32_t rel = 0;
    std::memcpy(&rel, reinterpret_cast<const void *>(at - 0x19), sizeof rel);
    exit_at = tp::empty_exit(at, rel);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] track probe set guard",
    .env = "SWOFTY_TRACK_PROBE_GUARD",
    .site = site,
    .destination = probe_entry,
    .hook = h_entry,
    .armed = "a team with no probe entry on a track loads it without that asset group instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(track_probe, "track probe set guard", spec)
