#include "core/guards/mid_hook.hpp"
#include "core/guards/session/decal_set_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Decal set guard (the decal filter of the decal service's regenerate request at F1_25.exe+0x142a18c on Steam build
// 26566308, +0x14299ac on the KB build).
//
// A saved car keeps each sticker as a decal set id and a projection area id. The request drops a decal with no set or with
// an area the car does not have, but takes one whose set the database does not hold (an addon that added the set is off).
// Its asset group then has an empty path, and the bake the start screen waits for never finishes.
//
// The hook sits on the filter's first test and asks the game's own catalogue for the decal's record, as the asset group
// batch does. Without a record the decal goes the way the game sends one it ignores: it is left out of the request. The
// decal and the save are not written, so the sticker is back once the addon is on.
//
// The catalogue's offsets are proven by the bytes of the lookup the same function makes for the livery; without both
// sites the guard installs nothing. SWOFTY_DECAL_SET_GUARD=0 turns it off.

namespace {

namespace ds = runtime::decal_set;
namespace mem = swofty::mem;

const runtime::Sig S_CHECK{"site_Game_DecalRequest_SetCheck",
                           "66 83 78 12 FF 74 4E 48 8B 0D ?? ?? ?? ?? 48 8B 91 C8 02 00 00",
                           0x14299ac,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};

const runtime::Sig S_LOOKUP{
    "site_Game_DecalRequest_CatalogueLookup",
    "48 8B 87 98 00 00 00 8B 4B 10 89 8C 24 A8 00 00 00 48 8D 15 ?? ?? ?? ?? 48 89 94 24 A0 00 00 00 48 8B 80 50 02 "
    "00 00 0F B6 C9 48 C1 E1 04 48 8B 4C 08 38 40 B6 01 48 85 C9 74 ?? 48 8B 01 48 8D 94 24 A0 00 00 00 FF 50 08",
    0x14298b8,
    runtime::Sig::addr,
    0,
    0,
    0};

constexpr uintptr_t JE_AFTER_CHECK = 5;

safetyhook::MidHook h_check;
uintptr_t ignored_at = 0;
swofty_core::guards::FirstKeys<uint32_t, 32> said("missing sets");

const auto read = [](uint64_t at, auto &to) { return mem::read(static_cast<uintptr_t>(at), to); };

bool find_record(uint64_t provider, const ds::Query &query, uint64_t &record)
{
    using Find = void *(*)(void *, const ds::Query *);
    uint64_t table = 0, fn = 0;
    if (!read(provider, table) || !read(table + sizeof(uint64_t), fn) || !fn)
        return false;
    record = reinterpret_cast<uint64_t>(reinterpret_cast<Find>(fn)(reinterpret_cast<void *>(provider), &query));
    return true;
}

void check_set(safetyhook::Context &c)
{
    const ds::Check out = ds::check(read, find_record, c.rdi, c.rax);
    if (!out.missing)
        return;
    uint8_t vehicle = 0;
    read(c.rdi + ds::SERVICE_VEHICLE, vehicle);
    if (const swofty_core::guards::Line line = said.note(uint32_t(out.set) << 8 | vehicle))
        swofty::log("[session] decal set guard: warning: car %u has a saved sticker of decal set %u, which is not in the "
                    "database (is the addon that adds it off?); the car loads without it and the save is not changed%s",
                    unsigned(vehicle), unsigned(out.set), line.tail);
    c.rip = ignored_at;
}

uintptr_t site()
{
    const uintptr_t at = runtime::find(S_CHECK, "decal set guard", "session");
    uint8_t je[2] = {};
    if (at && runtime::find(S_LOOKUP, "decal set guard", "session") && mem::read(at + JE_AFTER_CHECK, je))
        ignored_at = static_cast<uintptr_t>(ds::je_target(at + JE_AFTER_CHECK, je));
    if (!ignored_at) {
        swofty::log("[session] decal set guard off: the decal request's filter is not as it was proven to be on this build");
        return 0;
    }
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] decal set guard",
    .env = "SWOFTY_DECAL_SET_GUARD",
    .site = site,
    .destination = check_set,
    .hook = h_check,
    .armed = "a saved sticker whose decal set is not in the database is left off the car",
};

}

SWOFTY_MID_HOOK_GUARD(decal_set, "decal set guard", spec)
