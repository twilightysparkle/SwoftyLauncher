// Host-native unit test for the core's driver head guard (native/src/core/guards/career/driver_head_miss_logic.hpp).
// Built and run by native/test/run_tests.sh driver_head_miss.

#include "core/guards/career/driver_head_miss_logic.hpp"

#include <cstdio>
#include <map>
#include <string>

namespace dh = runtime::driver_head_miss;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Fake {
    std::map<std::string, uint64_t> cells;
    std::map<uint64_t, uint64_t> q;
    std::map<uint64_t, std::string> strings;

    uint64_t find(uint64_t, const char *field)
    {
        auto it = cells.find(field);
        return it == cells.end() ? 0 : it->second;
    }

    bool u64(uint64_t a, uint64_t &out)
    {
        auto it = q.find(a);
        if (it == q.end())
            return false;
        out = it->second;
        return true;
    }

    std::string text(uint64_t a, size_t)
    {
        auto it = strings.find(a);
        return it == strings.end() ? "" : it->second;
    }

    void field(const char *name, uint64_t cell, uint64_t value, uint64_t data, const char *s)
    {
        cells[name] = cell;
        q[cell] = value;
        q[value + dh::VALUE_STRING] = data;
        strings[data] = s;
    }
};

struct Regs {
    uint64_t rcx = 0, r14 = 0;
};

static void menu_group()
{
    Fake g;
    g.q[0x1000 + dh::GROUPS_BEGIN] = 0x8000;
    g.q[0x1000 + dh::GROUPS_END] = 0x8000 + 2 * dh::GROUP_SIZE;
    Regs found{0x8040, 0x1000};
    expect(!dh::stock_group(g, found) && found.rcx == 0x8040, "a driver with a head group keeps it");
    Regs none{0, 0x1000};
    expect(dh::stock_group(g, none) && none.rcx == 0x8000, "without one the menu driver wears the first");
    g.q[0x1000 + dh::GROUPS_END] = 0x8000;
    Regs empty{0, 0x1000};
    expect(!dh::stock_group(g, empty) && empty.rcx == 0, "an empty table is left to the game");
}

int main()
{
    menu_group();
    expect(dh::missed(0x64696c61766e49ull), "the Invalid path is a miss");
    expect(!dh::missed(0x7274 | (0x6e65ull << 16)), "a row path is not");
    expect(!dh::missed(0), "an empty path is not");

    Fake g;
    g.field("head", 0x1000, 0x2000, 0x3000, "nico_rosberg");
    g.field("_metadata_", 0x1100, 0x2100, 0x3100, "driver_103");
    dh::Miss m = dh::describe(g, 0x5000);
    expect(m.label == "nico_rosberg" && m.row == "driver_103", "the label and the row are read");
    m.worn = true;
    std::string worn = dh::line(m);
    expect(worn.find("driver_103") != std::string::npos && worn.find("nico_rosberg") != std::string::npos &&
               worn.find(dh::STAND_IN) != std::string::npos && worn.find("wears the stand-in") != std::string::npos,
           "the line names the row, the label and the stand-in");
    m.worn = false;
    expect(dh::line(m).find("left at 0") != std::string::npos, "a missing stand-in says the stat id is 0");

    Fake none;
    dh::Miss u = dh::describe(none, 0x5000);
    expect(u.label.empty() && u.row.empty() && dh::line(u).find("(unread)") != std::string::npos,
           "unreadable fields log as unread");

    Fake junk;
    junk.field("head", 0x1000, 0x2000, 0x3000, "\x01\x02");
    expect(dh::describe(junk, 1).label.empty(), "a non-text buffer is not printed");
    expect(std::string(dh::STAND_IN) == "male_ls222", "the stand-in is the build step's");
    return failed ? 1 : 0;
}
