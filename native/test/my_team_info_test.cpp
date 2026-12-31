#include "core/career/my_team/team_info_logic.hpp"

#include <cstdio>
#include <cstring>
#include <initializer_list>

namespace tl = career::my_team::team_info_logic;

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s (line %d)\n", msg, __LINE__);                                                                       \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace {

bool read(uintptr_t at, void *to, size_t n)
{
    if (at < 0x10000)
        return false;
    std::memcpy(to, reinterpret_cast<const void *>(at), n);
    return true;
}

template <class T> uintptr_t addr(T &v) { return reinterpret_cast<uintptr_t>(&v); }

template <class T> void put(unsigned char *at, T v) { std::memcpy(at, &v, sizeof v); }

struct World {
    unsigned char entrants[0x300]{};
    unsigned char slots[2][0x18]{};
    unsigned char entries[2][2 * tl::SLOT_STRIDE]{};
    unsigned char records[2][0x580]{};
    char name[32] = "Apex Racing";
    char lang[32] = "team_name_ferrari";

    World()
    {
        for (int kind = 0; kind < 2; kind++) {
            put(entries[kind] + tl::SLOT_STRIDE + tl::SLOT_RECORD, addr(records[kind]));
            put(slots[kind] + tl::SLOTS_BEGIN, addr(entries[kind]));
            put(slots[kind] + tl::SLOTS_END, addr(entries[kind]) + sizeof entries[kind]);
            put(entrants + tl::TEAM_SETS + kind * tl::SET_STRIDE + tl::SET_SLOTS, addr(slots[kind]));
            put(records[kind] + tl::PRIMARY, 0xff2d00e8u);
            put(records[kind] + tl::SECONDARY, 0xff332211u);
            put(records[kind] + tl::MENU, 0xfff000a0u);
        }
        names(0, lang);
        names(1, name);
    }

    void names(int kind, char *text)
    {
        put(records[kind] + tl::NAME, reinterpret_cast<uintptr_t>(text));
        put(records[kind] + tl::SHORT_NAME, reinterpret_cast<uintptr_t>(text));
    }
};

}

int main()
{
    World w;
    constexpr uint32_t CREATED = 1u << 16 | 1, DATABASE = 1u << 16;

    SwoftyMyTeamInfo info{};
    tl::fill(info, addr(w.entrants), CREATED, read);
    CHECK(!std::strcmp(info.team_name, "Apex Racing") && !std::strcmp(info.team_short_name, "Apex Racing"),
          "a created team gets its typed name and short name");
    CHECK(info.primary_colour == 0xe8002du && info.secondary_colour == 0x112233u && info.menu_colour == 0xa000f0u,
          "colours are read as R, G, B, A bytes and given as 0xRRGGBB");
    CHECK(info.flags == SWOFTY_MY_TEAM_COLOURS, "the colour flag is set");

    info = {};
    std::snprintf(info.team_name, sizeof info.team_name, "%s", "Ferrari");
    tl::fill(info, addr(w.entrants), DATABASE, read);
    CHECK(!std::strcmp(info.team_name, "Ferrari") && !info.team_short_name[0] && info.primary_colour == 0xe8002du,
          "a database team keeps its resolved name and gets colours only");

    for (uint32_t key : {uint32_t(2u << 16 | 1), uint32_t(1u << 16 | 2), uint32_t(1u << 16 | 3)}) {
        info = {};
        tl::fill(info, addr(w.entrants), key, read);
        CHECK(!info.team_name[0] && !info.flags, "a key outside the team tables gives nothing");
    }

    char long_name[80];
    std::memset(long_name, 'a', sizeof long_name);
    long_name[62] = '\xc3';
    long_name[63] = '\xa9';
    long_name[79] = 0;
    w.names(1, long_name);
    info = {};
    tl::fill(info, addr(w.entrants), CREATED, read);
    CHECK(std::strlen(info.team_name) == 62, "a long name is cut before a split UTF-8 sequence");

    static_assert(tl::FIRST_SIZE == 216);
    SwoftyMyTeamInfo full{};
    full.size = sizeof full;
    full.flags = SWOFTY_MY_TEAM_EXISTING | SWOFTY_MY_TEAM_COLOURS;
    std::snprintf(full.team_name, sizeof full.team_name, "%s", "Apex Racing");
    full.primary_colour = 0xe8002d;

    unsigned char old[sizeof(SwoftyMyTeamInfo)];
    std::memset(old, 0x5a, sizeof old);
    auto *out = reinterpret_cast<SwoftyMyTeamInfo *>(old);
    out->size = tl::FIRST_SIZE;
    SwoftyMyTeamInfo copy = full;
    tl::copy_out(out, copy);
    bool untouched = true;
    for (size_t i = tl::FIRST_SIZE; i < sizeof old; i++)
        untouched = untouched && old[i] == 0x5a;
    CHECK(out->size == tl::FIRST_SIZE && out->flags == SWOFTY_MY_TEAM_EXISTING && !std::strcmp(out->team_name, "Apex Racing") &&
              untouched,
          "an older caller gets the older fields and nothing past them");

    SwoftyMyTeamInfo now{};
    now.size = sizeof now;
    copy = full;
    tl::copy_out(&now, copy);
    CHECK(now.flags == full.flags && now.primary_colour == 0xe8002du, "a current caller gets everything");

    return failures ? 1 : 0;
}
