// Host-native unit test for the core's AI team-move sort guard (native/src/core/guards/career/team_move_sort_logic.hpp).
// Built and run by native/test/run_tests.sh team_move_sort.

#include "core/guards/career/team_move_sort_logic.hpp"

#include <algorithm>
#include <cstdio>
#include <vector>

namespace ts = runtime::team_move_sort;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static ts::Ranking present(int32_t v) { return {v, true}; }

static ts::Ranking absent() { return {0, false}; }

int main()
{
    ts::Ranking one = present(1), two = present(2), none = absent();

    expect(ts::both(one, two), "two present rankings run the game's own comparison");
    expect(!ts::both(none, two) && !ts::both(one, none) && !ts::both(none, none),
           "a missing ranking on either side or both is taken over by the guard");

    expect(ts::less(one, two) && !ts::less(two, one) && !ts::less(one, one),
           "two present rankings order by value, as the game's a < b does");
    expect(ts::less(present(-5), present(0)), "a negative value sorts before zero");

    expect(!ts::less(none, one), "a missing first side does not sort before a present one");
    expect(ts::less(one, none), "a present first side sorts before a missing one");
    expect(!ts::less(none, none), "two missing rankings compare equal");
    expect(ts::less(present(0x7fffffff), none), "a present ranking at INT_MAX still sorts before a missing one");

    ts::Ranking stale{7, false};
    expect(!ts::less(stale, one) && ts::less(one, stale), "the value of an empty optional is ignored");

    std::vector<ts::Ranking> teams = {present(3), none, present(1), none, present(2)};
    std::sort(teams.begin(), teams.end(), ts::less);
    expect(teams[0].value == 1 && teams[1].value == 2 && teams[2].value == 3 && !teams[3].has && !teams[4].has,
           "a sort with missing rankings puts the present ones in order, then the missing ones");

    for (size_t i = 0; i < teams.size(); i++)
        for (size_t j = 0; j < teams.size(); j++) {
            bool ij = ts::less(teams[i], teams[j]), ji = ts::less(teams[j], teams[i]);
            if (ij && ji) {
                expect(false, "less is asymmetric");
                i = j = teams.size();
            }
        }

    expect(ts::team_id(0x00160003) == 0x16 && ts::team_index(0x00160003) == 3, "a key splits into team id and index");
    expect(ts::team_id(0x3fff0000) == 0x3fff && ts::team_index(0x3fff0000) == 0, "the empty key splits too");

    ts::SortLog log;
    ts::Note a = log.missing(0x00160003, 1000);
    expect(a.log && a.nth == 1 && a.guarded == 1, "the first missing key of a sort is logged");
    ts::Note again = log.missing(0x00160003, 1010);
    expect(!again.log && again.guarded == 2, "the same key again in the same sort is counted, not logged");
    ts::Note other = log.missing(0x00170001, 1020);
    expect(other.log && other.nth == 2 && other.guarded == 3, "a second missing key of the sort is logged as the second");
    ts::Note next = log.missing(0x00160003, 1020 + ts::SORT_GAP_MS + 1);
    expect(next.log && next.nth == 1 && next.guarded == 4, "a later sort logs its key again from the first");
    ts::Note edge = log.missing(0x00160003, 1020 + ts::SORT_GAP_MS + 1 + ts::SORT_GAP_MS);
    expect(!edge.log, "a gap of exactly the sort gap stays in the same sort");

    ts::SortLog flood;
    int lines = 0;
    for (uint32_t k = 0; k < 200; k++)
        if (flood.missing(k << 16, 5000 + k * 10).log)
            lines++;
    expect(lines == (int)ts::MAX_KEYS, "one sort logs at most MAX_KEYS keys");
    ts::SortLog many;
    lines = 0;
    for (uint32_t s = 0; s < 100; s++)
        if (many.missing(0x00160003, 1000000ull * s).log)
            lines++;
    expect(lines == ts::LOG_LIMIT, "a run logs at most LOG_LIMIT lines");

    std::string said = ts::describe(0x00160003, a);
    expect(said == "team-move sort: team key 0x00160003 (id 22, index 3) has no ranking entry; sorted last (missing key 1 of "
                   "this sort, 1 comparison(s) guarded since load)",
           "the line names the key, the team id and index, and the counts");

    if (failed) {
        std::printf("%d failed\n", failed);
        return 1;
    }
    std::printf("team-move sort: all checks passed\n");
    return 0;
}
