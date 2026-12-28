// Host-native unit test for the absent team guard (native/src/core/guards/career/absent_team_logic.hpp): what each of
// its three sites does with a team that has no record, and that its signatures match the game's bytes where the
// sites expect their instructions.
// Built and run by native/test/run_tests.sh absent_team.

#include "core/guards/career/absent_team_logic.hpp"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace at = runtime::absent_team;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Game {
    std::map<uint64_t, uint8_t> bytes;

    void put(uint64_t a, const void *from, size_t n)
    {
        for (size_t i = 0; i < n; i++)
            bytes[a + i] = static_cast<const uint8_t *>(from)[i];
    }
    void word(uint64_t a, uint64_t v) { put(a, &v, sizeof v); }
    bool read(uint64_t a, void *out, size_t n)
    {
        for (size_t i = 0; i < n; i++) {
            auto it = bytes.find(a + i);
            if (it == bytes.end())
                return false;
            static_cast<uint8_t *>(out)[i] = it->second;
        }
        return true;
    }
    bool read_only = false;
    bool write(uint64_t a, const void *from, size_t n)
    {
        if (read_only)
            return false;
        put(a, from, n);
        return true;
    }
    bool u64(uint64_t a, uint64_t &out) { return read(a, &out, sizeof out); }
};

struct Context {
    uintptr_t rcx = 0, r8 = 0, r10 = 0, rip = 0;
};

constexpr uint64_t MANAGER = 0x10000, TABLE = 0x20000, BEGIN = 0x30000, COMPARISON = 0x40000, SLOTS = 487;

static Game game_with(std::vector<uint32_t> loaded)
{
    Game g;
    g.word(MANAGER + at::TABLES, TABLE);
    g.word(TABLE + at::TABLE_BEGIN, BEGIN);
    g.word(TABLE + at::TABLE_END, BEGIN + SLOTS * at::ENTRY);
    for (uint64_t stat = 0; stat < SLOTS; stat++)
        g.word(BEGIN + stat * at::ENTRY + at::ENTRY_RECORD, 0);
    for (uint32_t stat : loaded)
        g.word(BEGIN + stat * at::ENTRY + at::ENTRY_RECORD, 0x9000 + stat);
    return g;
}

static void loop_and_player()
{
    Game g = game_with({476});
    uint8_t blank[at::BLANK_SIZE] = {};
    for (uint64_t stat : {uint64_t(130), uint64_t(535)}) {
        Context c;
        c.r10 = TABLE, c.r8 = stat, c.rip = 0x5000;
        expect(at::loop_site(g, c, 0x5000, blank) && c.r8 == reinterpret_cast<uintptr_t>(blank) &&
                   c.rip == 0x5000 + at::LOOP_COLOUR_LOAD,
               "graph loop: no record, the colour load reads the blank record");
    }
    Context none;
    none.r8 = 476;
    expect(at::loop_site(g, none, 0x5000, blank), "graph loop: no table");
    Context present;
    present.r10 = TABLE, present.r8 = 476, present.rip = 0x5000;
    expect(!at::loop_site(g, present, 0x5000, blank) && present.r8 == 476 && present.rip == 0x5000,
           "graph loop: a loaded team runs the game's code unchanged");

    Context player;
    expect(at::player_site(player, blank) && player.rcx == reinterpret_cast<uintptr_t>(blank),
           "graph player row: null is replaced");
    player.rcx = 0x9000;
    expect(!at::player_site(player, blank) && player.rcx == 0x9000, "graph player row: a record is kept");
}

static void panel()
{
    Game g = game_with({476, 477});
    uint8_t entries[at::MAX_ENTRIES][at::STRIDE] = {};
    uint32_t keys[] = {130u << 16, 476u << 16, 535u << 16, 477u << 16};
    for (size_t i = 0; i < 4; i++) {
        std::memcpy(entries[i], &keys[i], 4);
        entries[i][8] = uint8_t(i + 1);
    }
    g.word(COMPARISON, MANAGER);
    g.word(COMPARISON + at::COUNT, 4);
    g.put(COMPARISON + at::ENTRIES, entries, sizeof entries);
    Context c;
    c.rcx = COMPARISON;
    uint32_t gone[at::MAX_ENTRIES] = {}, target = 0;
    expect(at::panel_site(g, c, gone, target) == 2 && gone[0] == keys[0] && gone[1] == keys[2], "panel: two teams leave");
    uint64_t count = 0;
    g.u64(COMPARISON + at::COUNT, count);
    uint8_t after[4][at::STRIDE];
    g.read(COMPARISON + at::ENTRIES, after, sizeof after);
    uint32_t first = 0, second = 0, freed = 0;
    std::memcpy(&first, after[0], 4);
    std::memcpy(&second, after[1], 4);
    std::memcpy(&freed, after[2], 4);
    expect(count == 2 && first == keys[1] && second == keys[3] && after[1][8] == 4 && freed == at::NONE,
           "panel: the rest move up in order and the freed slots are empty entries");
    expect(at::panel_site(g, c, gone, target) == 0, "panel: nothing more to drop");
}

static Game comparison_of(const std::vector<uint32_t> &keys, uint32_t wanted)
{
    Game g = game_with({476, 477});
    uint8_t entries[at::MAX_ENTRIES][at::STRIDE] = {};
    for (size_t i = 0; i < keys.size(); i++)
        std::memcpy(entries[i], &keys[i], 4);
    g.word(COMPARISON, MANAGER);
    g.word(COMPARISON + at::COUNT, keys.size());
    g.put(COMPARISON + at::ENTRIES, entries, sizeof entries);
    g.put(COMPARISON + at::TARGET, &wanted, sizeof wanted);
    return g;
}

static void target_and_everyone()
{
    Context c;
    c.rcx = COMPARISON;
    uint32_t gone[at::MAX_ENTRIES] = {}, target = 0;
    uint64_t count = 0;

    Game g = comparison_of({476u << 16, 130u << 16, 477u << 16}, 130u << 16);
    expect(at::panel_site(g, c, gone, target) == 1 && target == 130u << 16, "panel: the compared-against team is absent");

    g = comparison_of({476u << 16, 130u << 16}, 476u << 16);
    expect(at::panel_site(g, c, gone, target) == 1 && target == at::NONE, "panel: a loaded target is not reported");

    g = comparison_of({130u << 16, 535u << 16}, 130u << 16);
    expect(at::panel_site(g, c, gone, target) == 2 && g.u64(COMPARISON + at::COUNT, count) && count == 0 && target == 130u << 16,
           "panel: every team absent leaves an empty list");

    g = comparison_of({130u << 16}, 130u << 16);
    g.read_only = true;
    expect(at::panel_site(g, c, gone, target) == 0 && g.u64(COMPARISON + at::COUNT, count) && count == 1 && target == at::NONE,
           "panel: a comparison that can't be written is left alone");
}

static bool matches(const char *pattern, const std::vector<uint8_t> &code)
{
    size_t i = 0;
    for (const char *p = pattern; *p; i++) {
        if (i >= code.size())
            return false;
        if (*p != '?' && std::strtoul(p, nullptr, 16) != code[i])
            return false;
        p += 2;
        while (*p == ' ')
            p++;
    }
    return true;
}

static std::vector<uint8_t> from(const std::vector<uint8_t> &code, size_t at_byte, size_t n)
{
    return {code.begin() + at_byte, code.begin() + at_byte + n};
}

static void signatures()
{
    const std::vector<uint8_t> loop{0x4d, 0x8b, 0x52, 0x08, 0x49, 0xc1, 0xe0, 0x04, 0x4f, 0x8b,
                                    0x44, 0x02, 0x08, 0x45, 0x8b, 0x80, 0x7c, 0x05, 0x00, 0x00};
    expect(matches(at::LOOP_PATTERN, loop) &&
               from(loop, at::LOOP_COLOUR_LOAD, 7) == std::vector<uint8_t>{0x45, 0x8b, 0x80, 0x7c, 0x05, 0x00, 0x00},
           "graph loop: the continue address is the colour load");
    const std::vector<uint8_t> player{0x41, 0xc6, 0x41, 0x28, 0x01, 0x41, 0x89, 0xd2, 0x8b, 0x99, 0x7c, 0x05, 0x00, 0x00};
    expect(matches(at::PLAYER_PATTERN, player) &&
               from(player, at::PLAYER_ANCHOR, 6) == std::vector<uint8_t>{0x8b, 0x99, 0x7c, 0x05, 0x00, 0x00},
           "graph player row: the site is the colour load");
    const std::vector<uint8_t> builder{0x80, 0xb9, 0xeb, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x84, 0x1c, 0x3b, 0x00, 0x00, 0x48, 0x89,
                                       0xce, 0x48, 0x8d, 0x51, 0x20, 0xe8, 0xd4, 0xc5, 0x97, 0x02, 0x48, 0x8d, 0x6e, 0x40};
    expect(matches(at::PANEL_PATTERN, builder), "panel: the site is the builder's first test");
    const std::vector<uint8_t> garage{0x48, 0x81, 0xc2, 0x64, 0x05, 0x00, 0x00, 0x4c, 0x89, 0xf1,
                                      0xe8, 0xaf, 0x31, 0x00, 0x00, 0x48, 0x8b, 0x44, 0x24, 0x58};
    expect(matches(at::GARAGE_PATTERN, garage) && garage[at::GARAGE_SKIP] == 0x48 && garage[at::GARAGE_SKIP - 5] == 0xe8,
           "garage colours: the way past lands after the call");
    const std::vector<uint8_t> livery{0x8b, 0x88, 0x6c, 0x05, 0x00, 0x00, 0x89, 0x4c, 0x24, 0x38, 0x48, 0x8b, 0x80, 0x64,
                                      0x05, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x30, 0x44, 0x89, 0x7c, 0x24, 0x40};
    expect(matches(at::LIVERY_PATTERN, livery) && livery[at::LIVERY_SKIP] == 0x44,
           "session colours: the way past is the game's no-team store");
    const std::vector<uint8_t> clothes{0x8b, 0x88, 0x78, 0x05, 0x00, 0x00, 0x89, 0x4c, 0x24, 0x30, 0x48,
                                       0x8b, 0x80, 0x70, 0x05, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x28};
    expect(matches(at::CLOTHES_PATTERN, clothes) && clothes.size() == at::CLOTHES_SKIP,
           "crew clothes: the way past follows the two reads");
    const std::vector<uint8_t> engineer{0x31, 0xd2, 0x48, 0x89, 0xf1, 0x45, 0x31, 0xc0, 0xe8, 0x00, 0x00,
                                        0x00, 0x00, 0xc5, 0xf8, 0x28, 0x86, 0xa0, 0x04, 0x00, 0x00};
    expect(matches(at::ENGINEER_PATTERN, engineer) && engineer[at::ENGINEER_ANCHOR + at::ENGINEER_SKIP] == 0xc5,
           "lead engineer: the way past lands after the call");
}

static void session_readers()
{
    Context c;
    expect(!at::skip_without(0x1234, c, 0x100, at::GARAGE_SKIP) && c.rip == 0, "a team with a record is left to the game");
    expect(at::skip_without(0, c, 0x100, at::GARAGE_SKIP) && c.rip == 0x10f, "without one the call is left out");
    expect(at::team_index(0x00050001) == 5 && at::team_index(5) == 5, "a team is named by its index");
}

int main()
{
    loop_and_player();
    panel();
    target_and_everyone();
    signatures();
    session_readers();
    return failed ? 1 : 0;
}
