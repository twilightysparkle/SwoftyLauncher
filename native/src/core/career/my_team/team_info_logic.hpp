#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

#include <swofty_api.h>

// What my_team::team() reads from the player's TeamRecord in the EntrantsSystem (team_sets[kind], indexed by stat id),
// apart from the game so the host test can run it. A created team's record (kind 1) holds the typed name as its
// display names and the setup's colours (Career_MyTeamSetup_CreateTeamAndVehicle 0x140c2e560); a database team's holds
// lang keys as names, so only its colours are taken. A colour's bytes are R, G, B, A.
namespace career::my_team::team_info_logic {

using Read = bool (*)(uintptr_t at, void *to, size_t n);

inline constexpr size_t FIRST_SIZE = offsetof(SwoftyMyTeamInfo, team_short_name);
inline constexpr uint32_t MAX_KINDS = 3, MAX_TEAMS = 4096;
inline constexpr size_t TEAM_SETS = 0x2c0, SET_STRIDE = 0x10, SET_SLOTS = 0x8, SLOTS_BEGIN = 0x8, SLOTS_END = 0x10,
                        SLOT_STRIDE = 0x10, SLOT_RECORD = 0x8;
inline constexpr size_t NAME = 0xb0, SHORT_NAME = 0x1e0, PRIMARY = 0x564, SECONDARY = 0x568, MENU = 0x57c;

inline uint32_t rgb(uint32_t bytes) { return (bytes & 0xff) << 16 | (bytes & 0xff00) | (bytes >> 16 & 0xff); }

inline uintptr_t record_of(uintptr_t entrants, uint32_t key, Read read)
{
    uint32_t kind = key & 0xff, index = key >> 16;
    uintptr_t slots = 0, begin = 0, end = 0, record = 0;
    if (!entrants || kind >= MAX_KINDS || !read(entrants + TEAM_SETS + kind * SET_STRIDE + SET_SLOTS, &slots, sizeof slots) ||
        !slots || !read(slots + SLOTS_BEGIN, &begin, sizeof begin) || !read(slots + SLOTS_END, &end, sizeof end) || !begin ||
        end <= begin)
        return 0;
    size_t count = (end - begin) / SLOT_STRIDE;
    if (count > MAX_TEAMS || index >= count || !read(begin + index * SLOT_STRIDE + SLOT_RECORD, &record, sizeof record))
        return 0;
    return record;
}

// The string a `char *` field points at, cut to whole UTF-8 sequences; false leaves `out` empty.
template <size_t N> inline bool text(uintptr_t field, char (&out)[N], Read read)
{
    std::memset(out, 0, N);
    uintptr_t at = 0;
    if (!read(field, &at, sizeof at) || !at)
        return false;
    size_t n = 0;
    char c = 0;
    for (; n < N; n++) {
        if (!read(at + n, &c, 1)) {
            std::memset(out, 0, N);
            return false;
        }
        if (!c)
            break;
        if (n < N - 1)
            out[n] = c;
    }
    if (n >= N) {
        size_t cut = N - 1;
        for (; cut; cut--) {
            if (!read(at + cut, &c, 1) || (static_cast<unsigned char>(c) & 0xc0) != 0x80)
                break;
        }
        std::memset(out + cut, 0, N - cut);
    }
    return true;
}

inline void fill(SwoftyMyTeamInfo &info, uintptr_t entrants, uint32_t key, Read read)
{
    uintptr_t record = record_of(entrants, key, read);
    if (!record)
        return;
    if ((key & 0xff) == 1) {
        text(record + NAME, info.team_name, read);
        text(record + SHORT_NAME, info.team_short_name, read);
    }
    uint32_t primary = 0, secondary = 0, menu = 0;
    if (read(record + PRIMARY, &primary, sizeof primary) && read(record + SECONDARY, &secondary, sizeof secondary) &&
        read(record + MENU, &menu, sizeof menu)) {
        info.primary_colour = rgb(primary);
        info.secondary_colour = rgb(secondary);
        info.menu_colour = rgb(menu);
        info.flags |= SWOFTY_MY_TEAM_COLOURS;
    }
}

// Copies as much of `full` as the caller's struct holds. A caller built before the colours never sees their flag.
inline void copy_out(SwoftyMyTeamInfo *out, SwoftyMyTeamInfo &full)
{
    size_t n = out->size < sizeof full ? out->size : sizeof full;
    if (n < sizeof full)
        full.flags &= ~uint32_t(SWOFTY_MY_TEAM_COLOURS);
    std::memcpy(reinterpret_cast<char *>(out) + sizeof out->size, reinterpret_cast<char *>(&full) + sizeof full.size,
                n - sizeof out->size);
}

}
