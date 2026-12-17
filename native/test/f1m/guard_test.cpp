// Host unit test of career.guard's bookkeeping (native/f1m/core/guard.cpp): a miss of the team row getter is paired
// with the GetTeamData build from the same storage, once, and only that storage.
#include <string>
#include <vector>

#include "guard.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

int main()
{
    std::vector<std::string> lines;
    TeamGuard g;
    g.set_log([&](const std::string &s) { lines.push_back(s); });

    expect(!g.skip_build(0x1000), "nothing is skipped before a miss");
    g.missing(0x1000, 32);
    expect(g.skip_build(0x1000) && !g.skip_build(0x1000), "a miss skips the build of its storage once");
    expect(g.misses() == 1 && g.skipped() == 1, "the counts follow");
    expect(lines.size() == 1 && has(lines[0], "team 32"), "the first miss of a team id is logged with the id");

    g.missing(0x2000, 32);
    expect(lines.size() == 1, "the same team id is not logged again");
    g.missing(0x2000, 0);
    expect(lines.size() == 2 && has(lines[1], "team 0"), "another team id is");

    g.missing(0x3000, 5);
    expect(!g.skip_build(0x2000), "a later miss in other storage replaces the earlier one");
    expect(g.skip_build(0x3000), "and is the one skipped");

    g.missing(0x4000, 7);
    g.found(0x4000);
    expect(!g.skip_build(0x4000), "a row found in the same storage drops its miss");
    g.missing(0x5000, 8);
    g.found(0x6000);
    expect(g.skip_build(0x5000), "a found row elsewhere leaves it");
    expect(!g.skip_build(0), "storage 0 is never skipped");

    TeamGuard many;
    std::vector<std::string> out;
    many.set_log([&](const std::string &s) { out.push_back(s); });
    for (int64_t i = 0; i < 100; i++)
        many.missing(0x1000, i);
    expect(out.size() == TeamGuard::LOG_LIMIT, "the log stops at its limit of distinct ids");
    for (uint64_t i = 100; i < 1000; i++)
        many.missing(0x1000, 1);
    expect(out.size() == TeamGuard::LOG_LIMIT + 2 && has(out.back(), "1000 team rows missing"),
           "then one line every LOG_EVERY misses");
    return check::done("guard_test");
}
