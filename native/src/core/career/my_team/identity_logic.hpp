#pragma once

#include <cmath>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>

// An adopted team's identity in the My Team setup (identity.cpp), apart from the game so the host test can run it.
// Colours: the setup record holds three colour triples, each primary, secondary, tertiary as R, G, B, A bytes; the
// team colour editor writes the team triple at +0x14 (and the livery triple at +0x2c when the livery follows the team),
// its second slot the livery triple at +0x2c, and the team wear triple sits between them at +0x20
// (Career_MyTeamColour_ApplyEditedColour 0x14225d7a0, InitDefault 0x142268640 fills all three from
// entrants.teams.default_my_team_colours). The game database keeps a team's colours as signed 0xAABBGGRR integers
// (ferrari_26 primary 0xff2d00e8 is #E8002D), so an integer's little-endian bytes are the record's R, G, B, A.
// Badge: Game_RenderBadgeViewModel_SetupBadgeData (0x141d77e70) finds the career's badge record with
// Ent_Get_Badge_Thunk([vm+0x308], &stat) (0x14246d820: kind = the key's low byte (< 3), index = its high 16 bits, list
// [entrants+0x3b8+kind*0x10] with begin +8, end +0x10, 16-byte entries holding the record at +8; the record keeps its
// key at +0x160) and hands the record's emblem colours (+0xc0, +0xc4, +0xc8) and background colours (+0x118, +0x11c,
// +0x120) to the badge's layers, as R, G, B, A bytes like the setup record (the stock emblem red reads ff5447ef). For an
// adopted team the background takes the team's three colours. The HQ wall behind the badge is the team's primary, so the
// emblem's first colour (its larger half) is the team or team wear colour with the most contrast against the primary
// when that reaches 3:1 (WCAG non-text contrast), else white or black, whichever stands out more; its second colour (the
// other half) is the next best team colour when that reaches 2:1, else the neutral left over. The third stays the
// primary. Williams (all blues) gets white and navy on its blue wall, Ferrari yellow and dark grey on red.
namespace career::my_team::identity_logic {

inline constexpr uintptr_t REC_TEAM_COLOURS = 0x14, REC_WEAR_COLOURS = 0x20, REC_LIVERY_COLOURS = 0x2c, REC_COLOURS_END = 0x38;

inline uint32_t rgba(int64_t abgr) { return uint32_t(abgr); }

struct Colours {
    int64_t team[3] = {};
    int64_t wear[3] = {};
    bool wear_valid = false;
};

inline void seed(uint8_t *rec, const Colours &c)
{
    for (int i = 0; i < 3; i++) {
        uint32_t t = rgba(c.team[i]), w = rgba(c.wear_valid ? c.wear[i] : c.team[i]);
        std::memcpy(rec + REC_TEAM_COLOURS + 4 * i, &t, sizeof t);
        std::memcpy(rec + REC_WEAR_COLOURS + 4 * i, &w, sizeof w);
        std::memcpy(rec + REC_LIVERY_COLOURS + 4 * i, &t, sizeof t);
    }
}

inline constexpr uintptr_t VM_ENTRANTS = 0x308, ENTRANTS_BADGES = 0x3b8, BADGE_LIST_STRIDE = 0x10, BADGE_ENTRY = 0x10,
                           BADGE_EMBLEM_COLOURS = 0xc0, BADGE_BG_COLOURS = 0x118, BADGE_KEY = 0x160, BADGE_RECORD_END = 0x164;

struct BadgeSlot {
    uint32_t kind = 0, index = 0;
    bool valid = false;
};

inline BadgeSlot badge_slot(uint32_t stat)
{
    BadgeSlot s;
    s.kind = stat & 0xffu;
    s.index = stat >> 16;
    s.valid = s.kind < 3 && s.index != 0x3fffu;
    return s;
}

struct BadgeColours {
    uint32_t bg[3] = {};
    uint32_t emblem[3] = {};
};

inline constexpr uint32_t WHITE = 0xffffffffu, BLACK = 0xff000000u;
inline constexpr double EMBLEM_CONTRAST = 3.0, ACCENT_CONTRAST = 2.0;

inline double luminance(uint32_t c)
{
    double l[3];
    for (int i = 0; i < 3; i++) {
        double v = double(c >> (8 * i) & 0xffu) / 255.0;
        l[i] = v <= 0.03928 ? v / 12.92 : std::pow((v + 0.055) / 1.055, 2.4);
    }
    return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
}

inline double contrast(uint32_t a, uint32_t b)
{
    double x = luminance(a), y = luminance(b);
    return x > y ? (x + 0.05) / (y + 0.05) : (y + 0.05) / (x + 0.05);
}

inline bool same_rgb(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffffffu) == 0; }

inline BadgeColours badge_colours(const Colours &c)
{
    BadgeColours b;
    for (int i = 0; i < 3; i++)
        b.bg[i] = rgba(c.team[i]);
    uint32_t wall = b.bg[0], picks[6];
    int n = 0;
    auto offer = [&](int64_t v) {
        uint32_t x = rgba(v) | 0xff000000u;
        if (same_rgb(x, wall))
            return;
        for (int i = 0; i < n; i++)
            if (same_rgb(picks[i], x))
                return;
        picks[n++] = x;
    };
    for (int i = 1; i < 3; i++)
        offer(c.team[i]);
    if (c.wear_valid)
        for (int i = 0; i < 3; i++)
            offer(c.wear[i]);
    auto best = [&](uint32_t skip, bool skipping) {
        int at = -1;
        for (int i = 0; i < n; i++)
            if ((!skipping || !same_rgb(picks[i], skip)) && (at < 0 || contrast(picks[i], wall) > contrast(picks[at], wall)))
                at = i;
        return at;
    };
    uint32_t neutral = contrast(WHITE, wall) >= contrast(BLACK, wall) ? WHITE : BLACK;
    int first = best(0, false);
    b.emblem[0] = first >= 0 && contrast(picks[first], wall) >= EMBLEM_CONTRAST ? picks[first] : neutral;
    int second = best(b.emblem[0], true);
    uint32_t other = same_rgb(b.emblem[0], neutral) ? (neutral == WHITE ? BLACK : WHITE) : neutral;
    b.emblem[1] = second >= 0 && contrast(picks[second], wall) >= ACCENT_CONTRAST ? picks[second] : other;
    b.emblem[2] = wall;
    return b;
}

}
