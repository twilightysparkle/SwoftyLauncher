#include "../src/core/diagnostics/lobby_loop_logic.hpp"

#include <cstdio>

static int failures;

static void expect(bool ok, const char *what)
{
    printf("%s  %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

int main()
{
    namespace ll = runtime::lobby_loop;
    ll::Flips browsing;
    bool told = false;
    for (uint64_t i = 0; i < 500; ++i)
        told = told || (browsing.change(uint8_t(i % 2 ? 14 : 5), i * 200) && browsing.due(i * 200));
    expect(!told && !browsing.stopped(1000000), "back and forth by hand, a press every 0.2 s, has no line");

    ll::Flips cycling;
    for (uint64_t i = 0; i < 2000; ++i)
        told = told || (cycling.change(uint8_t(i % 3), i * 7) && cycling.due(i * 7));
    expect(!told, "going round three values never returns, so has no line");

    ll::Flips guest;
    uint64_t first = 0;
    for (uint64_t i = 0; i < 100 && !first; ++i)
        if (guest.change(uint8_t(i % 2 ? 14 : 5), i * 140) && guest.due(i * 140))
            first = i;
    expect(first == ll::FLIPS + 2, "the guest's rate is told at the first return past the limit");

    ll::Flips f;
    expect(!f.change(5, 0) && !f.change(5, 1) && f.changes == 0, "the first scenario and the same one again are no change");
    int reports = 0;
    uint64_t last = 0;
    for (uint64_t i = 1; i < 6000; ++i) {
        last = i * 7;
        if (f.change(uint8_t(i % 2 ? 14 : 5), last) && f.due(last))
            ++reports;
    }
    expect(reports == ll::REPORTS, "a lobby is told at most three times");
    expect(!f.stopped(last + 9999), "a loop that flipped within ten seconds has not stopped");
    expect(f.stopped(last + 10000) && !f.stopped(last + 20000), "its stop is said once");
    std::string line = ll::flips_line(f, 2, "a.dll+0x1", "b.dll+0x2");
    expect(line.find("5 <-> 14") != std::string::npos || line.find("14 <-> 5") != std::string::npos, "both values are named");
    expect(line.find("role guest") != std::string::npos && line.find("a.dll+0x1") != std::string::npos &&
               line.find("b.dll+0x2") != std::string::npos,
           "with the role and both callers");

    ll::Level level;
    expect(level.due(31, 64) == 0 && level.due(32, 64) == 50 && level.due(33, 64) == 0, "half is said once");
    expect(level.due(60, 64) == 75 && level.due(64, 64) == 0, "three quarters too");
    ll::Level jumped;
    expect(jumped.due(60, 64) == 50 && jumped.due(60, 64) == 75 && jumped.due(1, 0) == 0, "a jump past both says both");

    return failures ? 1 : 0;
}
