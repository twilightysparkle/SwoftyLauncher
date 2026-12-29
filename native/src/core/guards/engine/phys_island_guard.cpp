#include "core/guards/engine/phys_island_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Physics island count guard (the start of the two island solvers, F1_25.exe+0x40f78f0 and +0x40f7ed0 on Steam build
// 26566308).
//
// An island keeps a singly linked list of its constraints (head +0x0, tail +0x8, entry +0x18 next) and of its bodies
// (head +0x10, tail +0x18, body +0x308 next), with a count of each (+0x44, +0x40). Both solvers take the island in rdx
// and walk the two lists by count with no null check, so a list that ends early is read through a null link (report
// 11363: 16 constraints counted, 15 reachable).
//
// At each solver's start both lists are walked to their end. A count past what is reachable is lowered to it and the
// tail set to the last node reached. A list that does not end in 8192 nodes is searched for its cycle and the node that
// closes it gets a null next, since the step's later walks stop only at a null. A count is never raised, and a healthy
// island is only read.
//
// Islands are solved on several threads at once: the hook takes no lock and allocates nothing.
//
// SWOFTY_PHYS_ISLAND_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace pi = runtime::phys_island;

constexpr char STEP_BODIES[] =
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC E8 00 00 00 C5 78 29 BC 24 D0 00 00 00 C5 78 29 B4 24 C0 00 00 00 C5 78 "
    "29 AC 24 B0 00 00 00 C5 78 29 A4 24 A0 00 00 00 C5 78 29 9C 24 90 00 00 00 C5 78 29 94 24 80 00 00 00 C5 78 29 4C 24 "
    "70 C5 78 29 44 24 60 C5 F8 29 7C 24 50 C5 F8 29 74 24 40 44 89 CE 48 89 CF 44 8B 42 40 44 89 81 F0 00 00 00 8B 42 44 "
    "C5 F8 57 C0 C5 F8 11 81 F4 00 00 00 48 8B 0A 48 85 C9 0F 84 9F 00 00 00 85 C0 0F 8E 97 00 00 00 45 31 C0 EB 12 66 0F "
    "1F 44 00 00 48 8B 49 18 49 FF C0 4C 39 C0 74 79 4C 8B 8F C8 00 00 00 4B 89 0C C1 80";

constexpr char CONTACT_ROWS[] =
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC D8 00 00 00 C5 78 29 BC 24 C0 00 00 00 C5 78 29 B4 24 B0 00 00 00 C5 78 "
    "29 AC 24 A0 00 00 00 C5 78 29 A4 24 90 00 00 00 C5 78 29 9C 24 80 00 00 00 C5 78 29 54 24 70 C5 78 29 4C 24 60 C5 78 "
    "29 44 24 50 C5 F8 29 7C 24 40 C5 F8 29 74 24 30 31 FF 83 B9 28 01 00 00 00 0F 84 F6 06 00 00 48 89 CE 44 8B 4A 40 44 "
    "3B 89 8C 00 00 00 0F 87 E2 06 00 00 8B 8E 90 00 00 00 39 4A 44 0F 87 D3 06 00 00 44 89 8E F0 00 00 00 8B 42 44 BF 01 "
    "00 00 00 39 C8 0F 87 BC 06 00 00 C5 F8 28 F2 C5 F8 57 C0 C5 F8 11 86 F4 00 00 00 31 C9 48 85 C0 0F 84 E8 00 00 00 4C "
    "8B 02 4D 85 C0 0F 84 DC 00 00 00 45 31 C9 31 C9 EB 35 66 66 2E 0F 1F 84 00 00 00 00 00 4C 8B 96 D8 00 00 00 4C 63 9E "
    "F8 00 00 00 4B 89 0C DA FF 86 F8 00 00 00 B1 01 4D 8B 40 18";

const runtime::Sig S_STEP_BODIES{"phys_island_step_bodies", STEP_BODIES, 0x40f78f0};
const runtime::Sig S_CONTACT_ROWS{"phys_island_contact_rows", CONTACT_ROWS, 0x40f7ed0};

pi::Tally tally;
safetyhook::MidHook h_step_bodies, h_contact_rows;

void report(uintptr_t island, const pi::Island &i, char solver)
{
    const pi::Tally::Verdict v = tally.hit(i, runtime::session_serial());
    if (!v.log)
        return;
    const bool constraints = i.constraints.hit();
    const pi::Result &r = constraints ? i.constraints : i.bodies;
    swofty::log("[physics] island count guard: %s list %s: counted %u, reachable %u (island 0x%llx, solver %c); hits since "
                "load: %llu constraint, %llu body (logged once per session)",
                constraints ? "constraint" : "body", r.looped ? "looped" : "short", r.counted, r.reached,
                (unsigned long long)island, solver, (unsigned long long)v.constraints, (unsigned long long)v.bodies);
}

void check(uintptr_t island, char solver)
{
    const pi::Island i = pi::trim_island(island);
    if (i.hit())
        report(island, i, solver);
}

void step_bodies(safetyhook::Context &c) { check(c.rdx, 'A'); }

void contact_rows(safetyhook::Context &c) { check(c.rdx, 'B'); }

bool armed(const runtime::loader::Installed &r)
{
    if (!r)
        swofty::log("[physics] island count guard off: the hook failed: %s", r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_PHYS_ISLAND_GUARD", v)) {
        swofty::log("[physics] island count guard off (SWOFTY_PHYS_ISLAND_GUARD=%s)", v);
        return;
    }
    const uintptr_t a = runtime::find(S_STEP_BODIES, "physics", "physics");
    const uintptr_t b = runtime::find(S_CONTACT_ROWS, "physics", "physics");
    if (!a || !b) {
        swofty::log("[physics] island count guard off: %s is not found on this build",
                    !a ? S_STEP_BODIES.what : S_CONTACT_ROWS.what);
        return;
    }
    if (!armed(runtime::loader::install(h_step_bodies, a, S_STEP_BODIES.what, step_bodies)))
        return;
    if (!armed(runtime::loader::install(h_contact_rows, b, S_CONTACT_ROWS.what, contact_rows))) {
        h_step_bodies = {};
        return;
    }
    swofty::log("[physics] island count guard armed: a physics island's constraint and body counts are held to what its "
                "lists reach before it is solved");
}

}

namespace runtime {

void phys_island_exit()
{
    uint64_t constraints = 0, bodies = 0;
    if (tally.total(constraints, bodies))
        swofty::log("[physics] island count guard: %llu constraint and %llu body list(s) trimmed since load",
                    (unsigned long long)constraints, (unsigned long long)bodies);
}

}

SWOFTY_HOOK_GUARD(phys_island, "physics island count guard", setup)
