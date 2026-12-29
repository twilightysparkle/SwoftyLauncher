#include "core/guards/session/tyre_vfx_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>

// Broken tyre effect list (Game_Vfx_UpdateWheelTyreInstance, which the renderer calls for each wheel of each car).
//
// The function builds a wheel's part list by walking the list at [[holder+0x40]+0x1e8]+0x48, with an unsigned count
// of (end - begin) >> 5. One report had begin 0 and an end that is not an address: the loop captures a stack trace for
// every miss and runs until the game's watchdog ends the game, inside the renderer's critical section. With a list
// that cannot be one, core returns from the call at its entry, as the function itself does for a wheel with no holder.
// Nothing is written to the game, and the list is neither followed nor changed.
//
// The entry is hooked once, by the entry probe (core/diagnostics/session_job_probe.cpp), which calls in here.
//
// The offsets in tyre_vfx_logic.hpp, the order of the checks and the returns before the loop were read on Steam 1.0.145;
// the function's code on Steam 1.0.141 and in the EA App dumps of 1.0.141 and 1.0.145 differs from it only in
// pc-relative displacements and, on EA 1.0.145, in the six bytes of the EA loader's jump at the entry. That the caller
// holds its critical section across the loop over the cars is from the 1.0.141 notes (re/db/subsystems/game.md). The
// loader checks the entry signature, not the offsets. Not seen in the game.
//
// SWOFTY_TYRE_VFX_GUARD=0 turns it off.

namespace {

namespace tv = runtime::tyre_vfx;

constinit std::atomic<bool> armed{false};
constinit std::atomic<bool> told_unread{false};
constinit tv::Told told;

struct Game {
    template <class T> bool read(uint64_t at, T &out) { return swofty::mem::read(static_cast<uintptr_t>(at), out); }
};

__attribute__((naked, noinline)) void return_at_once() { __asm__("ret"); }

}

namespace runtime {

bool tyre_vfx_wanted()
{
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_TYRE_VFX_GUARD", v, sizeof v);
    if (n && n < sizeof v && tyre_vfx::off(v)) {
        swofty::log("[session] tyre effect guard off (SWOFTY_TYRE_VFX_GUARD=%s)", v);
        return false;
    }
    return true;
}

void tyre_vfx_placed(const char *failure)
{
    if (failure) {
        swofty::log("[session] tyre effect guard off: %s", failure);
        return;
    }
    armed.store(true, std::memory_order_relaxed);
    swofty::log("[session] tyre effect guard armed: a wheel whose tyre effect list is broken is skipped instead of "
                "freezing the game");
}

uintptr_t tyre_vfx_entry(uint32_t vehicle, uint32_t wheel, uint64_t visual, uint64_t stack)
{
    if (!armed.load(std::memory_order_relaxed))
        return 0;
    Game game;
    uint64_t fifth = 0;
    tv::Check c;
    if (game.read(stack + tv::OWNER_AT_RSP, fifth))
        c = tv::check(game, vehicle, wheel, visual, fifth);
    else
        c.verdict = tv::Verdict::unread;
    if (c.verdict == tv::Verdict::run)
        return 0;
    if (c.verdict == tv::Verdict::unread) {
        if (!told_unread.load(std::memory_order_relaxed) && !told_unread.exchange(true))
            swofty::log("[session] tyre effect guard: vehicle %u, wheel %u could not be read, so the game's code runs as "
                        "before (further failed reads are not logged)",
                        vehicle, wheel);
        return 0;
    }
    if (told.first(vehicle, wheel, session_serial())) {
        uint64_t words[tv::DUMP_WORDS] = {};
        char dump[tv::DUMP_WORDS * 17 + 16] = "not readable";
        if (game.read(c.owner, words)) {
            int at = 0;
            for (uint64_t w : words)
                at += std::snprintf(dump + at, sizeof dump - at, "%s%016llx", at ? " " : "", (unsigned long long)w);
        }
        swofty::log("[session] tyre effect guard: vehicle %u, wheel %u skipped: its list %s (begin 0x%llx, end 0x%llx, "
                    "%llu items; the lists logged in play held 3, the limit is %llu). Object 0x%llx: %s",
                    vehicle, wheel, tv::shape_text(c.shape), (unsigned long long)c.begin, (unsigned long long)c.end,
                    (unsigned long long)((c.end - c.begin) >> 5), (unsigned long long)tv::MOST_ITEMS, (unsigned long long)c.owner,
                    dump);
    }
    return reinterpret_cast<uintptr_t>(&return_at_once);
}

}
