#include "core/guards/guard.hpp"
#include "core/guards/tracks/track_limit_logic.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// Track limit guard: more than 64 tracks (re/db/subsystems/tracks.md#track-list-64).
//
// The game makes the benchmark's track option at boot, with a row and a bit of a std::bitset<64> for every track that
// has track data. Three places take the 64 for granted:
//   1. The bit of the 65th track throws Ne_Std_ThrowInvalidBitsetPosition (0x142ae87c7), a black screen after the EA
//      logo. A track past the bits gets its row and no bit.
//   2. The list of an option's values (0x142ab5ca0) tests one bit per row, so past 64 rows it reads the memory after the
//      mask, and it writes the values to the caller's stack, which has room for 64. With 89 rows the benchmark settings
//      closed the game. Every caller gets the first 64 rows, except the settings row that draws the choice
//      (Game_SettingsViewModel_FillOptionValueList), which gets every row.
//   3. Game_Option_ClampValueIndex turns an index from 64 up into none and reports an option error, so a track past 64
//      could be shown and not chosen. An index that names a row is returned as it is.
// An option with 64 rows or fewer takes the game's own way through all three. Restrictions are bits of the same mask, so
// they can't lock a row past 64; the benchmark's track option has none.
//
// The launcher puts more than 64 listed tracks in a build only for an exe these signatures were proven on (TrackRoom in
// packages/core/src/games/f1_25/tracks/lists.rs) and only when SWOFTY_TRACK_LIMIT_GUARD is 1 or on. It is off by default.
// The build then writes track_limit into swofty/assets.json, and without that key the guard does nothing. A build that
// has the key and is started with SWOFTY_TRACK_LIMIT_GUARD=0 stops at the black screen.

namespace {

namespace guards = swofty_core::guards;
namespace tl = runtime::track_limit;

const runtime::Sig S_TRACK_BIT{"site_Game_BenchmarkTrackOption_TrackBit",
                               "83 F8 40 0F 83 ?? ?? ?? ?? 48 8B 4C 24 38 48 0F AB C1 48 89 4C 24 38 FF C0 E9", 0x2ae87c7};
const runtime::Sig S_VALUE_LIST{
    "Game_Option_ListValues",
    "41 B1 01 E8 ?? ?? ?? ?? 48 8B 84 24 F0 04 00 00 48 85 C0 0F 84 ?? ?? ?? ?? 48 C1 E0 04 48 01 E0 48 05 F0 "
    "00 00 00 48 89 84 24 E0 00 00 00",
    0x2ab5ca0,
    runtime::Sig::rel32,
    3,
    4,
    5};
// The store of the list's end, once its start is in rbx.
const runtime::Sig S_LIST_END{
    "site_Game_SettingsViewModel_OptionValuesEnd",
    "41 B1 01 E8 ?? ?? ?? ?? 48 8B 84 24 F0 04 00 00 48 85 C0 0F 84 ?? ?? ?? ?? 48 C1 E0 04 48 01 E0 48 05 F0 "
    "00 00 00 48 89 84 24 E0 00 00 00",
    0x1dc8283,
    runtime::Sig::addr,
    0,
    0x26};
const runtime::Sig S_INDEX{"site_Game_Option_ClampMaskedIndex",
                           "83 FF 40 73 ?? 48 8B 86 60 01 00 00 48 0F A3 F8 73 ?? 89 F8 48 83 C4 48", 0x2abb3db};

safetyhook::MidHook h_bit, h_end, h_index;
safetyhook::InlineHook h_list;
uintptr_t next_track = 0, index_allowed = 0;
std::atomic<bool> told{false};

// The option whose values this thread listed last, when it has more rows than bits.
thread_local uintptr_t listed = 0;
// The settings row reads its list while it fills itself, and filling can refresh another row on the way.
tl::Value lists[4][tl::MAX_ROWS];
std::atomic<unsigned> next_list{0};

tl::Rows rows_of(uintptr_t option)
{
    return tl::rows(*reinterpret_cast<const uintptr_t *>(option + tl::OPTION_ROWS),
                    *reinterpret_cast<const uintptr_t *>(option + tl::OPTION_ROWS_END));
}

void track_bit(safetyhook::Context &c)
{
    if (uint32_t(c.rax) >= tl::BITS)
        c.rip = next_track;
}

tl::ValueList *value_list(uintptr_t option, tl::ValueList *out, uint32_t mode, uint8_t with_current)
{
    const tl::Rows rows = rows_of(option);
    listed = rows.past_bits() ? option : 0;
    if (!rows.past_bits())
        return h_list.call<tl::ValueList *>(option, out, mode, with_current);
    out->count = 0;
    if (rows.count > tl::MAX_ROWS)
        return out;
    // The game puts the count at +0x400 once the values are written, over the index of the 65th.
    tl::Value every[tl::MAX_ROWS + 1] = {};
    auto *list = reinterpret_cast<tl::ValueList *>(every);
    h_list.call<tl::ValueList *>(option, list, mode, with_current);
    tl::keep_masked(*out, every, list->count);
    return out;
}

void list_end(safetyhook::Context &c)
{
    if (!listed)
        return;
    const tl::Rows rows = rows_of(listed);
    tl::Value *every = lists[next_list++ % 4];
    const size_t n = tl::every_row(every, *reinterpret_cast<const tl::ValueList *>(c.rbx), rows);
    if (!n)
        return;
    c.rbx = reinterpret_cast<uintptr_t>(every);
    c.rax = reinterpret_cast<uintptr_t>(every + n);
    if (!told.exchange(true))
        swofty::log("[tracks] track limit guard: a settings row lists %zu of its option's %zu values, past the 64 the game has "
                    "room for",
                    n, rows.count);
}

void value_index(safetyhook::Context &c)
{
    if (tl::names_row(uint32_t(c.rdi), rows_of(c.rsi)))
        c.rip = index_allowed;
}

void setup()
{
    // A build that doesn't ask for more than the game's 64 tracks leaves the game as it is, and the log says nothing.
    if (!tl::wanted(runtime::config()[tl::ASSETS_KEY].num(0)))
        return;
    char v[16] = {};
    if (guards::env_off("SWOFTY_TRACK_LIMIT_GUARD", v)) {
        swofty::log("[tracks] track limit guard off (SWOFTY_TRACK_LIMIT_GUARD=%s)", v);
        return;
    }
    const uintptr_t bit = runtime::find(S_TRACK_BIT, "track limit guard", "tracks");
    const uintptr_t list = runtime::find(S_VALUE_LIST, "track limit guard", "tracks");
    const uintptr_t end = runtime::find(S_LIST_END, "track limit guard", "tracks");
    const uintptr_t index = runtime::find(S_INDEX, "track limit guard", "tracks");
    if (!bit || !list || !end || !index) {
        swofty::log("[tracks] track limit guard off: the 64-track checks are not found on this build");
        return;
    }
    next_track = bit + tl::NEXT_TRACK_AT;
    index_allowed = index + tl::INDEX_ALLOWED_AT;
    // The boot's check goes last: without the others, a game that got past it would fault in the benchmark settings.
    auto placed = runtime::loader::install(h_list, list, S_VALUE_LIST.what, reinterpret_cast<void *>(&value_list));
    if (placed)
        placed = runtime::loader::install(h_index, index, S_INDEX.what, value_index);
    if (placed)
        placed = runtime::loader::install(h_end, end, S_LIST_END.what, list_end);
    if (placed)
        placed = runtime::loader::install(h_bit, bit, S_TRACK_BIT.what, track_bit);
    if (!placed) {
        swofty::log("[tracks] track limit guard: the hook failed: %s", placed.error.c_str());
        return;
    }
    swofty::log("[tracks] track limit guard armed: the game starts with more than 64 tracks, and the benchmark lists them all");
}

}

SWOFTY_HOOK_GUARD(track_limit, "track limit guard", setup)
