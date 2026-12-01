#include "core/guards/career/team_move_sort_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <mutex>

// AI team-move sort guard (the std::sort comparator in the AI team-move simulation at F1_25.exe+0xd7c0b0, which sorts the
// teams by their ranking; the comparator is F1_25.exe+0x24e27b0 on Steam build 26566308).
//
// The comparator looks up each side's team key (hi16 the team id, lo8 its index) in the per-team ranking (0x1407c4610,
// an optional<int> written through rcx: the int at +0, has_value at +4) and returns a < b, but throws the game's bad
// optional access (0x14029b020, fast fail 5 at F1_25.exe+0x29b16c) when either optional is empty. A career with a team that
// has no ranking entry then ends when the player signs a contract and continues, in the CONTRACT_RENEWAL pass.
//
// The lookups finish with the first side's optional at [rsp+0x40] (flag [rsp+0x44]) and the second's at [rsp+0x38] (flag
// [rsp+0x3c]) before the flag test at +0xa1. When either flag is clear the guard answers for the comparator: an empty
// ranking sorts after every present one and two empty rankings compare equal, a strict weak ordering that leaves the
// teams with entries in the game's own order, and resumes at the comparator's epilogue (+0xba) with the answer in rax. When
// both are present the game's own code runs. The first side's key is only in edi until the second lookup reuses it, so a
// second hook at +0x5a, after the first lookup, keeps it for the line.
//
// Both sites are found by the byte scan of the comparator's whole body (the rip-relative call operands masked), which matches
// once on Steam 1.0.145 and once on the EA App 1.0.145 dump.
//
// SWOFTY_TEAM_MOVE_SORT_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ts = runtime::team_move_sort;

constexpr char COMPARATOR[] =
    "41 57 41 56 41 54 56 57 53 48 83 EC 48 4C 89 C6 4C 8B 39 49 8B 47 10 4C 8B 20 48 8B 02 8B 38 49 8B 07 49 8B 5F 08 4C 8B "
    "30 48 8D 8B 30 10 00 00 48 8B 83 30 10 00 00 FF 90 A0 00 00 00 4C 89 64 24 28 48 89 44 24 20 48 8D 4C 24 40 4C 89 F2 49 "
    "89 D8 41 89 F9 E8 ?? ?? ?? ?? 49 8B 47 10 4C 8B 30 48 8B 06 8B 30 49 8B 07 49 8B 7F 08 48 8B 18 48 8D 8F 30 10 00 00 48 "
    "8B 87 30 10 00 00 FF 90 A0 00 00 00 4C 89 74 24 28 48 89 44 24 20 48 8D 4C 24 38 48 89 DA 49 89 F8 41 89 F1 E8 ?? ?? ?? "
    "?? 80 7C 24 44 00 74 20 80 7C 24 3C 00 74 19 8B 44 24 40 3B 44 24 38 0F 9C C0 48 83 C4 48 5B 5F 5E 41 5C 41 5E 41 5F C3";

const runtime::Sig S_FIRST_KEY{"team_move_sort_first_key", COMPARATOR, 0x24e280a, runtime::Sig::addr, 0, 0x5a, 0};

const runtime::Sig S_COMPARE{"team_move_sort_compare", COMPARATOR, 0x24e2851, runtime::Sig::addr, 0, 0xa1, 0};

uintptr_t exit_at = 0;
std::mutex lock;
ts::SortLog sort_log;
thread_local uint32_t first_key = 0;
safetyhook::MidHook h_first_key;
safetyhook::MidHook h_compare;

void ranking(uintptr_t frame, uint64_t value_at, uint64_t has_at, ts::Ranking &out)
{
    int32_t value = 0;
    uint8_t has = 0;
    std::memcpy(&value, reinterpret_cast<const void *>(frame + value_at), sizeof value);
    std::memcpy(&has, reinterpret_cast<const void *>(frame + has_at), sizeof has);
    out.value = value;
    out.has = has != 0;
}

void note(uint32_t key)
{
    ts::Note n;
    {
        std::lock_guard<std::mutex> g(lock);
        n = sort_log.missing(key, GetTickCount64());
    }
    if (n.log)
        swofty::log("[career] %s", ts::describe(key, n).c_str());
}

void first_lookup(safetyhook::Context &c) { first_key = static_cast<uint32_t>(c.rdi); }

void compare(safetyhook::Context &c)
{
    ts::Ranking a, b;
    ranking(c.rsp, ts::FIRST_VALUE, ts::FIRST_HAS, a);
    ranking(c.rsp, ts::SECOND_VALUE, ts::SECOND_HAS, b);
    if (ts::both(a, b))
        return;
    if (!a.has)
        note(first_key);
    if (!b.has)
        note(static_cast<uint32_t>(c.rsi));
    c.rax = ts::less(a, b) ? 1 : 0;
    c.rip = exit_at;
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_TEAM_MOVE_SORT_GUARD", v)) {
        swofty::log("[career] team-move sort guard off (SWOFTY_TEAM_MOVE_SORT_GUARD=%s)", v);
        return;
    }
    uintptr_t first = runtime::find(S_FIRST_KEY, "career", "career");
    uintptr_t compare_at = runtime::find(S_COMPARE, "career", "career");
    if (!first || !compare_at || compare_at - first != ts::COMPARE_AT - ts::FIRST_KEY_AT) {
        swofty::log("[career] team-move sort guard off: the comparator is not found on this build");
        return;
    }
    exit_at = compare_at + ts::EXIT_FROM_COMPARE;
    runtime::loader::Installed f = runtime::loader::install(h_first_key, first, S_FIRST_KEY.what, first_lookup);
    if (!f) {
        swofty::log("[career] team-move sort guard: the first hook failed: %s", f.error.c_str());
        return;
    }
    runtime::loader::Installed r = runtime::loader::install(h_compare, compare_at, S_COMPARE.what, compare);
    if (!r) {
        h_first_key.reset();
        swofty::log("[career] team-move sort guard: the hook failed: %s", r.error.c_str());
        return;
    }
    swofty::log("[career] team-move sort guard armed: a team with no ranking entry sorts last in the AI team-move simulation "
                "instead of throwing");
}

}

SWOFTY_HOOK_GUARD(team_move_sort, "team-move sort guard", setup)
