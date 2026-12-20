#include "core/guards/engine/ui_walk_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// UI layout tree walk guard (the walk at F1_25.exe+0x4169bf0 on Steam build 26566308).
//
// The game flattens a screen's UI tree into 16-byte slots whose child indices are 16 bits and walks the slots with a stack
// of 256 entries. A tree of more than 65536 slots wraps its indices back to the start of the tree, the walk follows them
// round and round, and the push that finds the stack full ends the game with Ne_FatalAbort (F1_25.exe+0x416d09d; report 829
// of 7bwr, banjimino 1583515029527859271, skyandswamp 661). HUD customisation lays the whole HUD out in one tree, so it is
// the screen that goes over first when add-ons put boards on the standings (TV Timing Tower with Project Halo).
//
// At the abort the walk ends the way it does when it has run out of nodes (the epilogue at +0x416cfdc) instead of
// aborting, so the screen keeps the part of its tree the walk reached and the game keeps running. The first three stops and
// every 600th after are logged. The launcher's warning names the add-ons to turn off to fit the tree.
//
// The abort is found by byte scan and the exit is checked by its bytes. SWOFTY_UI_WALK_GUARD=0 turns it off.

namespace {

const runtime::Sig S_ABORT{
    "site_Ui_LayoutTree_Walk_StackFull",
    "C5 78 28 BC 24 30 0B 00 00 48 81 C4 48 0B 00 00 5B 5D 5F 5E 41 5C 41 5D 41 5E 41 5F C3 E8 ?? ?? ?? ??",
    0x416d09d,
    runtime::Sig::addr,
    0,
    29,
    0};

runtime::ui_walk::Tally tally;
safetyhook::MidHook h_abort;
uintptr_t exit_at = 0;

void stack_full(safetyhook::Context &c)
{
    uint64_t n = 0;
    if (tally.hit(n))
        swofty::log("[ui] walk guard: a UI tree's walk filled its stack of 256 entries, which ends the game; it stops walking "
                    "that tree instead (stop %llu). A tree of more than 65536 slots does this: turn off the add-ons that "
                    "add boards to the standings, such as TV Timing Tower or Project Halo",
                    (unsigned long long)n);
    c.rip = exit_at;
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_ABORT, "ui walk guard", "ui");
    if (!at) {
        swofty::log("[ui] walk guard off: needs %s, which this build does not resolve", S_ABORT.what);
        return 0;
    }
    uintptr_t back = at - runtime::ui_walk::EXIT_BEFORE_ABORT;
    if (!swofty::mem::readable(back, sizeof runtime::ui_walk::EXIT_BYTES)) {
        swofty::log("[ui] walk guard off: the walk's exit is not readable");
        return 0;
    }
    exit_at = runtime::ui_walk::exit_site(at, reinterpret_cast<const uint8_t *>(back));
    if (!exit_at) {
        swofty::log("[ui] walk guard off: %s is not preceded by the walk's exit", S_ABORT.what);
        return 0;
    }
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[ui] walk guard",
    .env = "SWOFTY_UI_WALK_GUARD",
    .site = site,
    .destination = stack_full,
    .hook = h_abort,
    .armed = "a UI tree walk that fills its stack stops walking that tree instead of ending the game",
};

}

SWOFTY_MID_HOOK_GUARD(ui_walk, "ui walk guard", spec)
