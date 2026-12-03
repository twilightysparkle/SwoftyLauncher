// Host-native unit test for the My Team overview's tile rules (native/src/core/career/my_team/overview_logic.hpp):
// tile names, the done flag offsets the overview reads (setup record +0x3c owner, +0x3d team, +0x3e corporate, +0x3f
// race gear), that a hidden tile counts as done for the tiles after it, and the team picker's naming rule
// (picker_logic.hpp: the live label and display text, else the season grid's entry, never a "?(7)" placeholder).
// Built and run by native/test/run_tests.sh my_team_overview.

#include "core/career/my_team/overview_logic.hpp"
#include "core/career/my_team/identity_logic.hpp"
#include <cstring>
#include "core/career/my_team/picker_logic.hpp"

#include <cstdio>

namespace ol = career::my_team::overview_logic;
namespace pl = career::my_team::picker_logic;
namespace il = career::my_team::identity_logic;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

int main()
{
    CHECK(ol::tile_index("owner") == 0);
    CHECK(ol::tile_index("team") == 2);
    CHECK(ol::tile_index("corporate") == 3);
    CHECK(ol::tile_index("race_gear") == 4);
    CHECK(ol::tile_index("advance") == -1);
    CHECK(ol::tile_index("Team") == -1);
    CHECK(ol::tile_index(nullptr) == -1);

    CHECK(ol::done_flag(0) == 0x3c);
    CHECK(ol::done_flag(2) == 0x3d);
    CHECK(ol::done_flag(3) == 0x3e);
    CHECK(ol::done_flag(4) == 0x3f);
    CHECK(!ol::has_flag(1));
    CHECK(ol::has_flag(3));
    CHECK(!ol::has_flag(5));

    bool fresh[ol::TILE_COUNT] = {false, false, false, false, false};
    CHECK(ol::enabled(0, fresh, 0));
    CHECK(!ol::enabled(0, fresh, 1));

    bool owner_background[ol::TILE_COUNT] = {true, true, false, false, false};
    uint32_t team_corporate = 1u << 2 | 1u << 3;
    CHECK(!ol::enabled(0, owner_background, 4));
    CHECK(ol::enabled(team_corporate, owner_background, 4));
    CHECK(!ol::enabled(team_corporate, owner_background, ol::TILE_ADVANCE));
    bool all_but_hidden[ol::TILE_COUNT] = {true, true, false, false, true};
    CHECK(ol::enabled(team_corporate, all_but_hidden, ol::TILE_ADVANCE));

    uint32_t adopted = team_corporate | 1u << 4;
    bool owner_background_only[ol::TILE_COUNT] = {true, true, false, false, false};
    CHECK(ol::enabled(adopted, owner_background_only, ol::TILE_ADVANCE));
    bool owner_done[ol::TILE_COUNT] = {true, false, false, false, false};
    CHECK(!ol::enabled(adopted, owner_done, ol::TILE_ADVANCE));

    CHECK(ol::question_index("owner") == 0);
    CHECK(ol::question_index("facilities") == 1);
    CHECK(ol::question_index("car_development") == 2);
    CHECK(ol::question_index("cash") == 3);
    CHECK(ol::question_index("rnd") == -1);
    CHECK(ol::question_index(nullptr) == -1);
    CHECK(!ol::skippable(0) && ol::skippable(1) && ol::skippable(2) && !ol::skippable(3) && !ol::skippable(4));
    CHECK(ol::REC_ANSWERS + 8 * ol::QUESTION_COUNT == 0x260);
    uint32_t both = 1u << 1 | 1u << 2;
    CHECK(ol::shown_question(both, 1) == 3);
    CHECK(ol::shown_question(both, 2) == 3);
    CHECK(ol::shown_question(both, 3) == 3);
    CHECK(ol::shown_question(both, 0) == 0);
    CHECK(ol::shown_question(1u << 2, 1) == 1);
    CHECK(ol::shown_question(1u << 2, 2) == 3);
    CHECK(ol::shown_question(0xfu, 3) == 3);
    CHECK(ol::shown_question(0xfu, 4) == 4);

    bool owner_only[ol::TILE_COUNT] = {true, false, false, false, false};
    CHECK(!ol::enabled(team_corporate, owner_only, 4));
    CHECK(ol::enabled(1u << 1, owner_only, 2));

    CHECK(ol::hidden(team_corporate, 2));
    CHECK(!ol::hidden(team_corporate, 4));
    CHECK(!ol::hidden(0xffffffffu, 7));

    {
        const char *grid = "[{\"team\":7,\"label\":\"haas\",\"name\":\"MoneyGram Haas F1 Team\",\"drivers\":[]},"
                           "{\"team\":2,\"label\":\"ferrari\",\"name\":\"Scuderia Ferrari HP\",\"drivers\":[]}]";
        pl::Named g7 = pl::grid_entry(grid, 7), g9 = pl::grid_entry(grid, 9);
        CHECK(g7.label == "haas" && g7.name == "MoneyGram Haas F1 Team");
        CHECK(g9.label.empty() && g9.name.empty());
        CHECK(pl::grid_entry("not json", 7).label.empty());
        pl::Named live{"haas", "MoneyGram Haas F1 Team"};
        CHECK(pl::picked(live, {}).name == "MoneyGram Haas F1 Team");
        CHECK(pl::picked({"", "?(7)"}, g7).label == "haas");
        CHECK(pl::picked({"", "?(7)"}, g7).name == "MoneyGram Haas F1 Team");
        CHECK(pl::picked({"haas", "haas"}, g7).name == "MoneyGram Haas F1 Team");
        CHECK(pl::picked({"haas", "haas"}, {}).name == "haas");
        CHECK(pl::picked({"", "?(7)"}, {}).name.empty());
        CHECK(pl::picked({"?", ""}, {"", "?(7)"}).label.empty());
    }

    {
        CHECK(il::rgba(int32_t(0xff2d00e8u)) == 0xff2d00e8u);
        uint8_t rec[il::REC_COLOURS_END] = {};
        il::Colours c;
        c.team[0] = int32_t(0xff2d00e8u);
        c.team[1] = int32_t(0xff40ecffu);
        c.team[2] = int32_t(0xff2e2e2eu);
        il::seed(rec, c);
        const uint8_t team[12] = {0xe8, 0x00, 0x2d, 0xff, 0xff, 0xec, 0x40, 0xff, 0x2e, 0x2e, 0x2e, 0xff};
        CHECK(std::memcmp(rec + il::REC_TEAM_COLOURS, team, sizeof team) == 0);
        CHECK(std::memcmp(rec + il::REC_WEAR_COLOURS, team, sizeof team) == 0);
        CHECK(std::memcmp(rec + il::REC_LIVERY_COLOURS, team, sizeof team) == 0);
        CHECK(rec[0] == 0 && rec[0x13] == 0);
        c.wear_valid = true;
        c.wear[0] = int32_t(0xff0f1fe1u);
        il::seed(rec, c);
        CHECK(rec[il::REC_WEAR_COLOURS] == 0xe1 && rec[il::REC_WEAR_COLOURS + 1] == 0x1f &&
              rec[il::REC_WEAR_COLOURS + 2] == 0x0f);
        CHECK(rec[il::REC_TEAM_COLOURS] == 0xe8);
        il::BadgeSlot slot = il::badge_slot(0x00000001u);
        CHECK(slot.valid && slot.kind == 1 && slot.index == 0);
        slot = il::badge_slot(0x00050002u);
        CHECK(slot.valid && slot.kind == 2 && slot.index == 5);
        CHECK(!il::badge_slot(0x3fff0000u).valid);
        CHECK(!il::badge_slot(0x00000003u).valid);
        il::Colours ferrari;
        const uint32_t ft[3] = {0xff2d00e8u, 0xff40ecffu, 0xff2e2e2eu}, fw[3] = {0xff0f1fe1u, 0xff40ecffu, 0xff2e2e2eu};
        for (int i = 0; i < 3; i++) {
            ferrari.team[i] = int32_t(ft[i]);
            ferrari.wear[i] = int32_t(fw[i]);
        }
        ferrari.wear_valid = true;
        il::BadgeColours bc = il::badge_colours(ferrari);
        CHECK(bc.bg[0] == 0xff2d00e8u && bc.bg[1] == 0xff40ecffu && bc.bg[2] == 0xff2e2e2eu);
        CHECK(bc.emblem[0] == 0xff40ecffu && bc.emblem[1] == 0xff2e2e2eu && bc.emblem[2] == 0xff2d00e8u);
        il::Colours williams;
        const uint32_t wt[3] = {0xffd86818u, 0xffbf1d00u, 0xff651b1bu}, ww[3] = {0xff692c2cu, 0xffbf1d00u, 0xff651b1bu};
        for (int i = 0; i < 3; i++) {
            williams.team[i] = int32_t(wt[i]);
            williams.wear[i] = int32_t(ww[i]);
        }
        williams.wear_valid = true;
        CHECK(il::contrast(0xff651b1bu, 0xffd86818u) < il::EMBLEM_CONTRAST);
        CHECK(il::contrast(il::WHITE, 0xffd86818u) > il::contrast(il::BLACK, 0xffd86818u));
        bc = il::badge_colours(williams);
        CHECK(bc.emblem[0] == il::WHITE && bc.emblem[1] == 0xff651b1bu && bc.emblem[2] == 0xffd86818u);
        il::Colours flat;
        for (int i = 0; i < 3; i++)
            flat.team[i] = int32_t(0xff808080u);
        bc = il::badge_colours(flat);
        CHECK(bc.emblem[0] == il::BLACK && bc.emblem[1] == il::WHITE);
        CHECK(il::contrast(il::WHITE, il::BLACK) > 20.9 && il::contrast(il::WHITE, il::BLACK) < 21.1);
        CHECK(il::BADGE_BG_COLOURS + 12 <= il::BADGE_RECORD_END && il::BADGE_KEY + 4 == il::BADGE_RECORD_END);
    }

    if (g_fail)
        return 1;
    std::printf("my_team_overview: ok\n");
    return 0;
}
