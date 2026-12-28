#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

// A career can name a team with no loaded record: one an add-on seated, with the add-on off, or the player's own team
// after a save was put back without it. R&D and session readers take the record with no null test. The guard's sites as
// the core's hooks see them.

namespace runtime::absent_team {

constexpr uint64_t TABLES = 0x2c8, TABLE_BEGIN = 0x08, TABLE_END = 0x10, ENTRY = 0x10, ENTRY_RECORD = 0x08;
constexpr uint64_t COUNT = 0x38, ENTRIES = 0x40, TARGET = 0x1d4;
constexpr std::size_t STRIDE = 0x14, MAX_ENTRIES = 20, COLOUR = 0x57c, BLANK_SIZE = 0x768;
constexpr uint32_t GREY = 0xff808080u, NONE = 0x3fff0000u;

// The graph's loop: mov r10,[r10+8]; shl r8,4; mov r8,[r10+r8+8]; mov r8d,[r8+0x57c], hooked at its first
// instruction with r10 = the team table and r8 = the stat id.
constexpr const char *LOOP_PATTERN = "4D 8B 52 08 49 C1 E0 04 4F 8B 44 02 08 45 8B 80 7C 05 00 00";
constexpr uintptr_t LOOP_COLOUR_LOAD = 13;
// The graph's player row: mov ebx,[rcx+0x57c], rcx 0 when the game's own lookup found nothing.
constexpr const char *PLAYER_PATTERN = "41 C6 41 28 01 41 89 D2 8B 99 7C 05 00 00";
constexpr uintptr_t PLAYER_ANCHOR = 8;
// The comparison panel builder's first test, rcx = the comparison component.
constexpr const char *PANEL_PATTERN = "80 B9 EB 01 00 00 00 0F 84 ?? ?? ?? ?? 48 89 CE 48 8D 51 20 E8 ?? ?? ?? ?? 48 8D 6E 40";

// The player team's colour call of OnGaragesAssigned: add rdx,0x564; mov rcx,r14; call; hooked at the add with rdx = the
// record. Without one the call is left out.
constexpr const char *GARAGE_PATTERN = "48 81 C2 64 05 00 00 4C 89 F1 E8 ?? ?? ?? ?? 48 8B 44 24 58";
constexpr uintptr_t GARAGE_SKIP = 15;
// The session livery's team colours: mov ecx,[rax+0x56c] and on, rax = the record. Without one it goes where the game
// goes for no team, with the default colours it has set.
constexpr const char *LIVERY_PATTERN = "8B 88 6C 05 00 00 89 4C 24 38 48 8B 80 64 05 00 00 48 89 44 24 30 44 89 7C 24 40";
constexpr uintptr_t LIVERY_SKIP = 22;
// The race crew's clothes: the same shape at +0x578, with the same way past it.
constexpr const char *CLOTHES_PATTERN = "8B 88 78 05 00 00 89 4C 24 30 48 8B 80 70 05 00 00 48 89 44 24 28";
constexpr uintptr_t CLOTHES_SKIP = 22;
// The grid's lead engineer: xor edx,edx; mov rcx,rsi; xor r8d,r8d; call, hooked past the first with rdx = the record.
// The function it calls reads the record, so without one there is no engineer.
constexpr const char *ENGINEER_PATTERN = "31 D2 48 89 F1 45 31 C0 E8 ?? ?? ?? ?? C5 F8 28 86 A0 04 00 00";
constexpr uintptr_t ENGINEER_ANCHOR = 2, ENGINEER_SKIP = 11;
// Where the garage caller keeps its place in the entrant list, the key in an entrant, and the cutscene's team key.
constexpr uint64_t CALLER_ENTRANT = 0x58, ENTRANT_TEAM = 0x58, CUTSCENE_TEAM = 0x31a;

inline uint32_t team_index(uint32_t key) { return key > 0xffff ? key >> 16 : key; }

template <class Context> bool skip_without(uint64_t record, Context &c, uintptr_t site, uintptr_t skip)
{
    if (record)
        return false;
    c.rip = site + skip;
    return true;
}

// Whether a team table has no record for a stat id. A table that can't be read is left to the game.
template <class Game> bool missing_in(Game &game, uint64_t table, uint64_t stat)
{
    if (!table)
        return true;
    uint64_t begin = 0, end = 0, record = 0;
    if (!game.u64(table + TABLE_BEGIN, begin) || !game.u64(table + TABLE_END, end))
        return false;
    if (end < begin || stat >= (end - begin) / ENTRY)
        return true;
    return game.u64(begin + stat * ENTRY + ENTRY_RECORD, record) && !record;
}

template <class Game> bool missing(Game &game, uint64_t manager, uint32_t team)
{
    uint32_t set = team & 0xff;
    if (set > 2)
        return true;
    uint64_t table = 0;
    return game.u64(manager + TABLES + set * ENTRY, table) && missing_in(game, table, team >> 16);
}

template <class Game, class Context> bool loop_site(Game &game, Context &c, uintptr_t site, const void *blank)
{
    if (!missing_in(game, c.r10, c.r8))
        return false;
    c.r8 = reinterpret_cast<uintptr_t>(blank);
    c.rip = site + LOOP_COLOUR_LOAD;
    return true;
}

template <class Context> bool player_site(Context &c, const void *blank)
{
    if (c.rcx)
        return false;
    c.rcx = reinterpret_cast<uintptr_t>(blank);
    return true;
}

// Takes the entries of teams with no record out of the comparison before its panel is built: the rest move up and
// the freed slots get the refresh's own empty entry. Returns how many left, their team keys in gone, and sets target
// to the key of the compared-against team when it is one of them.
template <class Game, class Context>
std::size_t panel_site(Game &game, Context &c, uint32_t (&gone)[MAX_ENTRIES], uint32_t &target)
{
    target = NONE;
    uint64_t comparison = c.rcx, manager = 0, count = 0;
    uint8_t entries[MAX_ENTRIES][STRIDE];
    if (!game.u64(comparison, manager) || !manager || !game.u64(comparison + COUNT, count) || !count || count > MAX_ENTRIES ||
        !game.read(comparison + ENTRIES, entries, count * STRIDE))
        return 0;
    std::size_t kept = 0, left = 0;
    for (std::size_t i = 0; i < count; ++i) {
        uint32_t team = 0;
        std::memcpy(&team, entries[i], sizeof team);
        if (missing(game, manager, team)) {
            gone[left++] = team;
            continue;
        }
        if (kept != i)
            std::memcpy(entries[kept], entries[i], STRIDE);
        ++kept;
    }
    if (!left)
        return 0;
    for (std::size_t i = kept; i < count; ++i) {
        std::memset(entries[i], 0, STRIDE);
        std::memcpy(entries[i], &NONE, sizeof NONE);
        std::memcpy(entries[i] + 4, &NONE, sizeof NONE);
    }
    uint64_t now = kept;
    if (!game.write(comparison + ENTRIES, entries, count * STRIDE) || !game.write(comparison + COUNT, &now, sizeof now))
        return 0;
    uint32_t wanted = 0;
    if (game.read(comparison + TARGET, &wanted, sizeof wanted))
        for (std::size_t i = 0; i < left; ++i)
            if ((gone[i] & 0xffff00ffu) == (wanted & 0xffff00ffu))
                target = gone[i];
    return left;
}

}
