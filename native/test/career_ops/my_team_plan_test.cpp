// The My Team line-up guard and pending-record plan (native/src/core/career/ops/my_team_plan.hpp) on the host.

#include <cstdio>
#include <vector>

#include "core/career/ops/my_team_plan.hpp"

using namespace career::ops::my_team;

static int failures = 0;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                                             \
            ++failures;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static uint32_t key(uint32_t stat) { return stat << 16; }

int main()
{
    std::vector<Row> rows = {{key(1), key(10), false},
                             {key(2), key(11), false},
                             {key(3), key(50), true},
                             {key(4), key(50), false},
                             {key(5), kNoTeam, false}};
    Guard g = guard_of(rows);
    CHECK(g.has_player && same_key(g.player_team, key(50)));
    CHECK(!on_player_team(g, rows[0]));
    CHECK(on_player_team(g, rows[2]));
    CHECK(on_player_team(g, rows[3]));
    CHECK(!on_player_team(g, rows[4]));
    CHECK(is_player_team(g, key(50)) && !is_player_team(g, key(10)) && !is_player_team(g, kNoTeam));
    CHECK(!guard_of({rows[0], rows[1]}).has_player);

    std::vector<Seated> seated = {{key(1), key(11)}, {key(2), key(10)}, {key(5), key(10)}};
    std::vector<uint32_t> released = {key(6)};
    uint32_t nt = 0;
    CHECK(move_act({key(1), key(10), false}, seated, released, nt) == Act::retarget && nt == key(11));
    CHECK(move_act({key(2), key(10), false}, seated, released, nt) == Act::keep);
    CHECK(move_act({key(6), key(10), false}, seated, released, nt) == Act::drop);
    CHECK(move_act({key(9), key(10), false}, seated, released, nt) == Act::keep);

    CHECK(quote_act({key(1), key(0), false}, seated, g) == Act::drop);
    CHECK(quote_act({key(1), key(0), true}, seated, g) == Act::keep);
    CHECK(quote_act({key(9), key(0), false}, seated, g) == Act::keep);
    std::vector<Seated> onto_player = {{key(7), key(50)}};
    CHECK(quote_act({key(7), key(0), false}, onto_player, g) == Act::keep);

    if (failures)
        return 1;
    std::printf("my_team_plan_test: player-team guard (human row, teammate, free agents), pending move retarget/keep/drop, "
                "quote drop only for AI seats and never an accepted offer: ok\n");
    return 0;
}
