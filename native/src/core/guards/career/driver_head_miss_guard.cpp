#include "core/guards/career/driver_head_miss_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <string>

// Driver head guard (the entrants.drivers row reader at F1_25.exe+0x2465740 on Steam build 26566308).
//
// The reader fills one entrants.drivers.driver_N row. For its head field it calls 0x1445a5440 with the table spec in rcx
// (rbx), an output path in rdx (rdi) and the label in r8 (the head field's string); that function walks the rows of the
// spec's table for the one whose _metadata_ hashes to the label. 0x1445a5440 serves every table, so it is not hooked. When
// no row matches it writes "Invalid" into the output path. The reader then looks "<path>.stat_id" up with 0x1445a5560, takes
// the value pointer from the result with no check that the key was found and reads [value+8] (F1_25.exe+0x2467762): the
// not-found result is the 8 bytes after the table's slots, so the value is a control word and the read faults on a
// non-canonical address (reading 0xffffffffffffffff). A driver row that names a head with no row, such as nico_rosberg when
// no add-on adds that head, ends the boot about 45 s after the core loads.
//
// The hook sits on the instruction after that call (mov rcx,rdi). A path that is not "Invalid" runs the game's code
// unchanged. A miss calls 0x1445a5440 again, with the same spec and output, for the stand-in head the build step gives a
// headless row (heads::STAND_IN, male_ls222), so the game's own stat id lookup then reads that row. If the stand-in has no
// row either, the hook skips the stat id lookup and the head stat id stays 0, as when a row has no stat_id. The first
// misses are logged with the driver row and the label.
//
// Both function addresses come from the rel32 of the two calls at the site, which must land in the game's image.
//
// The menu driver's spawn has the same kind of miss one level up: a career driver with no look record has no head group,
// and the spawn reads the group it did not find (F1_25.exe+0x1b33ba, reading 0x38). Such a driver is given the table's
// first group, which is not the driver's own look.
//
// SWOFTY_DRIVER_HEAD_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace dh = runtime::driver_head_miss;

const runtime::Sig S_HEAD_LOOKUP{"site_Entrants_DriverHeadRowLookup",
                                 "45 31 C9 E8 ?? ?? ?? ?? 48 89 F9 48 8D 15 ?? ?? ?? ?? 45 31 C0 E8 ?? ?? ?? ?? 48 8B 00 48 "
                                 "85 C0 74 06 8B 70 08 C1 E6 10 89 B4 24 E0 14 00 00",
                                 0x2467748,
                                 runtime::Sig::addr,
                                 0,
                                 8,
                                 0};

const runtime::Sig S_HEAD_GROUP{
    "site_Entrants_MenuDriverHeadGroupTest", dh::GROUP_PATTERN, 0x1b33af, runtime::Sig::addr, 0, dh::GROUP_ANCHOR, 0};

using RowFinder = void *(*)(void *spec, void *out, const char *label, uint8_t *found);
using KeyFinder = uintptr_t *(*)(void *path, const char *field, uint64_t flags);

RowFinder find_row = nullptr;
KeyFinder find_key = nullptr;
uintptr_t skip_at = 0;
std::atomic<size_t> said{0};
safetyhook::MidHook h_lookup, h_group;
std::atomic<bool> group_said{false};

struct Game {
    uint64_t find(uint64_t path, const char *field)
    {
        return reinterpret_cast<uint64_t>(find_key(reinterpret_cast<void *>(path), field, 0));
    }

    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    std::string text(uint64_t a, size_t max)
    {
        std::string s;
        for (size_t i = 0; i < max; i++) {
            char ch = 0;
            if (!mem::read(static_cast<uintptr_t>(a + i), ch) || !ch)
                break;
            s += ch;
        }
        return s;
    }
};

void head_lookup(safetyhook::Context &c)
{
    uint64_t first = 0;
    if (!mem::read(static_cast<uintptr_t>(c.rdi), first) || !dh::missed(first))
        return;
    Game game;
    dh::Miss miss = dh::describe(game, c.r13);
    find_row(reinterpret_cast<void *>(c.rbx), reinterpret_cast<void *>(c.rdi), dh::STAND_IN, nullptr);
    uint64_t now = 0;
    miss.worn = mem::read(static_cast<uintptr_t>(c.rdi), now) && !dh::missed(now);
    if (!miss.worn) {
        c.rsi = 0;
        c.rip = skip_at;
    }
    if (said.fetch_add(1) < dh::LOG_LIMIT)
        swofty::log("[drivers] %s", dh::line(miss).c_str());
}

void menu_group(safetyhook::Context &c)
{
    Game game;
    if (dh::stock_group(game, c) && !group_said.exchange(true))
        swofty::log("[drivers] menu driver: head group %u is not in the table (a driver with no look record?); it wears the "
                    "first group",
                    unsigned(c.rax));
}

void arm_group()
{
    uintptr_t at = runtime::find(S_HEAD_GROUP, "career", "career");
    if (!at)
        return;
    runtime::loader::Installed r = runtime::loader::install(h_group, at, S_HEAD_GROUP.what, menu_group);
    if (!r) {
        swofty::log("[drivers] menu driver guard: the hook failed: %s", r.error.c_str());
        return;
    }
    swofty::log("[drivers] menu driver guard armed: a driver with no head group is given the first one instead of faulting");
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_DRIVER_HEAD_GUARD", v)) {
        swofty::log("[drivers] head guard off (SWOFTY_DRIVER_HEAD_GUARD=%s)", v);
        return;
    }
    arm_group();
    uintptr_t at = runtime::find(S_HEAD_LOOKUP, "career", "career");
    if (!at)
        return;
    int32_t head_rel = 0, key_rel = 0;
    if (!mem::read(at - 4, head_rel) || !mem::read(at + dh::KEY_CALL_REL, key_rel)) {
        swofty::log("[drivers] head guard off: the lookup site is not readable");
        return;
    }
    uintptr_t row = at + head_rel;
    uintptr_t key = at + dh::KEY_CALL_NEXT + key_rel;
    if (!mem::readable(row, 1) || !mem::readable(key, 1)) {
        swofty::log("[drivers] head guard off: the lookup functions are not where they were proven to be");
        return;
    }
    find_row = reinterpret_cast<RowFinder>(row);
    find_key = reinterpret_cast<KeyFinder>(key);
    skip_at = at + dh::SKIP_FROM_SITE;
    runtime::loader::Installed r = runtime::loader::install(h_lookup, at, S_HEAD_LOOKUP.what, head_lookup);
    if (!r) {
        swofty::log("[drivers] head guard: the hook failed: %s", r.error.c_str());
        return;
    }
    swofty::log("[drivers] head guard armed: a driver row whose head has no driver head row wears the stand-in head instead of "
                "faulting");
}

}

SWOFTY_HOOK_GUARD(driver_head_miss, "driver head guard", setup)
