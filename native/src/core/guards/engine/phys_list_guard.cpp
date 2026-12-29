#include "core/guards/engine/phys_island_logic.hpp"
#include "core/guards/engine/phys_list_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <tlhelp32.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

// Physics body list guard (the island merge at F1_25.exe+0x4107580 and the world step's body walk at F1_25.exe+0x445d470
// on Steam build 26566308).
//
// Two hangs in a physics world's intrusive body lists ended rooms of one player three times (reports 672, 679, 680): one
// thread walks a list that has a cycle, every other thread waits on it, the game logs that the signal timed out and the
// watchdog ends it. The solver's island merge appends the second body of a contact to the first body's island list with no
// check that the two are different bodies, so a contact with one body on both ends links the body to itself (body +0x308
// next); the next merge that moves the island walks it for ever (0x4107984). The world step walks the world body list
// (body +0x310 next, node at +0x458) calling each body's listener (0x445d907) and does the same on a cycle there.
//
// Three hooks. In the merge, a contact whose two bodies are the same body is taken down the game's own path for a contact
// with one body (the second body null). Where the merge walks the list of an island it folds into another (two walks),
// the list is walked first, bounded at 4096 nodes; one that does not end is searched for its cycle and the node that
// closes it gets a null next, and the body count of the island it was folded into, which had both counts added already,
// is lowered to what its list reaches. The world step does the same with the world body list, bounded at 65536 nodes. The
// first time each case fires, and again no more than every two minutes, the line names it with the pointers and the
// add-on modules loaded, so the add-on that feeds the bad pair can be told.
//
// SWOFTY_PHYS_LIST_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace pl = runtime::phys_list;

constexpr char MERGE[] =
    "41 B4 01 31 DB 83 F8 FF 0F 85 ?? ?? ?? ?? E9 ?? ?? ?? ?? 48 8B 5E 10 48 85 DB 74 D6 8B 87 44 04 00 00 39 E8 0F 85 ?? ?? "
    "?? ?? 39 AB 44 04 00 00 0F 85 ?? ?? ?? ??";

constexpr char FOLD_A[] =
    "49 89 0F 48 8B 48 08 48 85 C9 74 04 49 89 4F 08 8B 48 44 41 01 4F 44 8B 48 40 41 01 4F 40 48 8B 48 10 48 85 C9 74 12 66 "
    "90 4C 89 79 30 48 8B 89 08 03 00 00 48 85 C9 75 F0 48 C7 40 40 00 00 00 00 C5 F8 57 C0";

constexpr char FOLD_B[] =
    "48 89 08 48 8B 4B 08 48 85 C9 74 04 48 89 48 08 8B 4B 44 01 48 44 8B 4B 40 01 48 40 48 8B 4B 10 48 85 C9 74 18 0F 1F 84 "
    "00 00 00 00 00 48 89 41 30 48 8B 89 08 03 00 00 48 85 C9 75 F0";

constexpr char WORLD[] =
    "48 8B 40 08 8B 88 F8 00 00 00 48 83 F9 01 0F 87 ?? ?? ?? ?? 48 8B 84 C8 98 00 00 00 48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 90 "
    "58 04 00 00 48 85 D2 75 1F E9 ?? ?? ?? ??";

const runtime::Sig S_MERGE{"phys_list_merge_bodies", MERGE, 0x41075cb, runtime::Sig::addr, 0, 19, 0};
const runtime::Sig S_FOLD_A{"phys_list_fold_a", FOLD_A, 0x4107975, runtime::Sig::addr, 0, 30, 0};
const runtime::Sig S_FOLD_B{"phys_list_fold_b", FOLD_B, 0x4107a0f, runtime::Sig::addr, 0, 28, 0};
const runtime::Sig S_WORLD{"phys_list_world_walk", WORLD, 0x445d8d1, runtime::Sig::addr, 0, 37, 0};

constexpr uintptr_t ONE_BODY_BEFORE_MERGE = 0x21;

uintptr_t one_body_at = 0;
std::mutex lock;
pl::Limiter limiter;
safetyhook::MidHook h_merge, h_fold_a, h_fold_b, h_world;

uintptr_t load(uintptr_t at) { return *reinterpret_cast<const uintptr_t *>(at); }

void store(uintptr_t at, uintptr_t v) { *reinterpret_cast<uintptr_t *>(at) = v; }

std::string loaded_addons()
{
    std::vector<std::string> paths;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, GetCurrentProcessId());
    if (snap != INVALID_HANDLE_VALUE) {
        MODULEENTRY32 m;
        m.dwSize = sizeof m;
        for (BOOL ok = Module32First(snap, &m); ok; ok = Module32Next(snap, &m))
            paths.emplace_back(m.szExePath);
        CloseHandle(snap);
    }
    return pl::addon_names(paths);
}

void report(pl::Case c, pl::Context x)
{
    pl::Limiter::Verdict v;
    {
        std::lock_guard<std::mutex> g(lock);
        v = limiter.hit(c, GetTickCount64());
    }
    if (!v.log)
        return;
    x.total = v.total;
    x.suppressed = v.suppressed;
    swofty::log("[physics] %s", pl::describe(c, x, loaded_addons()).c_str());
}

void merge(safetyhook::Context &c)
{
    uintptr_t entry = c.rsi;
    uintptr_t a = c.rdi;
    if (!pl::same_body(a, load(entry + pl::CONTACT_BODY_B)))
        return;
    pl::Context x;
    x.entry = entry;
    x.a = x.b = a;
    x.stamp = *reinterpret_cast<const uint32_t *>(a + pl::BODY_STAMP);
    report(pl::Case::same_body, x);
    c.rip = one_body_at;
}

auto island_step = [](uintptr_t n) { return load(n + pl::ISLAND_NEXT); };
auto island_cut = [](uintptr_t n) { store(n + pl::ISLAND_NEXT, 0); };

void fold(uintptr_t island, uintptr_t into)
{
    uintptr_t head = load(island + pl::ISLAND_HEAD);
    pl::Cycle cy = pl::repair(head, island_step, island_cut, pl::ISLAND_CAP);
    if (!cy.found)
        return;
    runtime::phys_island::trim(into, runtime::phys_island::BODIES);
    pl::Context x;
    x.island = island;
    x.head = head;
    x.cycle = cy;
    report(pl::Case::island_cycle, x);
}

void fold_a(safetyhook::Context &c) { fold(c.rax, c.r15); }

void fold_b(safetyhook::Context &c) { fold(c.rbx, c.rax); }

auto world_step = [](uintptr_t body) {
    uintptr_t next = load(body + pl::WORLD_NEXT);
    if (!next)
        return uintptr_t(0);
    uintptr_t node = load(next + pl::WORLD_NODE);
    return node ? load(node + pl::NODE_BODY) : uintptr_t(0);
};
auto world_cut = [](uintptr_t body) { store(body + pl::WORLD_NEXT, 0); };

void world(safetyhook::Context &c)
{
    uintptr_t node = load(c.rax + pl::WORLD_NODE);
    if (!node)
        return;
    uintptr_t head = load(node + pl::NODE_BODY);
    pl::Cycle cy = pl::repair(head, world_step, world_cut, pl::WORLD_CAP);
    if (!cy.found)
        return;
    pl::Context x;
    x.island = c.rax;
    x.head = head;
    x.cycle = cy;
    report(pl::Case::world_cycle, x);
}

bool armed(const runtime::loader::Installed &r)
{
    if (!r)
        swofty::log("[physics] list guard: the hook failed: %s", r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_PHYS_LIST_GUARD", v)) {
        swofty::log("[physics] list guard off (SWOFTY_PHYS_LIST_GUARD=%s)", v);
        return;
    }
    const runtime::Sig *sigs[] = {&S_MERGE, &S_FOLD_A, &S_FOLD_B, &S_WORLD};
    uintptr_t at[4] = {};
    for (size_t i = 0; i < 4; i++) {
        at[i] = runtime::find(*sigs[i], "physics", "physics");
        if (!at[i]) {
            swofty::log("[physics] list guard off: %s is not found on this build", sigs[i]->what);
            return;
        }
    }
    one_body_at = at[0] - ONE_BODY_BEFORE_MERGE;
    int n = 0;
    n += armed(runtime::loader::install(h_merge, at[0], S_MERGE.what, merge));
    n += armed(runtime::loader::install(h_fold_a, at[1], S_FOLD_A.what, fold_a));
    n += armed(runtime::loader::install(h_fold_b, at[2], S_FOLD_B.what, fold_b));
    n += armed(runtime::loader::install(h_world, at[3], S_WORLD.what, world));
    if (n == 4)
        swofty::log("[physics] list guard armed: a contact with one body on both ends merges as a one-body contact, and a "
                    "physics body list with a cycle is cut where it closes instead of hanging the step");
}

}

SWOFTY_HOOK_GUARD(phys_list, "physics list guard", setup)
