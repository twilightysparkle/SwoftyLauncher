// Host-native unit test for the core's podium nationality guard
// (native/src/core/guards/career/podium_nationality_logic.hpp).
// Built and run by native/test/run_tests.sh podium_nationality.

#include "core/guards/career/podium_nationality_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <map>
#include <string>

namespace pn = runtime::podium_nationality;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Game {
    static constexpr uint64_t ROWS = 0x3b0000000, OBJECTS = 0x3c0000000;
    std::map<uint64_t, uint64_t> memory;
    uint64_t highest = 0;
    pn::Table table;

    explicit Game(uint64_t ids) : table{ROWS, ROWS + ids * pn::SLOT}
    {
        for (uint64_t i = 0; i < ids; ++i)
            memory[ROWS + i * pn::SLOT + pn::SLOT_ROW] = 0;
    }

    void add(uint64_t id, uint64_t flag = 0x3d0000000)
    {
        memory[ROWS + id * pn::SLOT + pn::SLOT_ROW] = OBJECTS + id * 0x30;
        memory[OBJECTS + id * 0x30 + pn::FLAG] = flag;
    }

    auto read()
    {
        return [this](uint64_t at, uint64_t &out) {
            if (at > highest && at < OBJECTS)
                highest = at;
            const auto found = memory.find(at);
            if (found == memory.end())
                return false;
            out = found->second;
            return true;
        };
    }
};

int main()
{
    Game stock(92);
    stock.add(1);
    stock.add(pn::BRITISH);
    stock.add(77);
    // What lies past the table: heap that looks like a slot.
    stock.memory[Game::ROWS + 176 * pn::SLOT + pn::SLOT_ROW] = 0x3b8640000;
    stock.memory[0x3b8640000 + pn::FLAG] = 0x145bf0878;

    pn::Pick p = pn::pick(stock.read(), stock.table, 176);
    expect(p.why == pn::Why::past_table && p.replace && p.id == pn::BRITISH, "San Marino without its add-on shows as British");
    expect(stock.highest < stock.table.end, "nothing past the table is read");
    p = pn::pick(stock.read(), stock.table, 77);
    expect(p.why == pn::Why::ok && !p.replace && p.id == 77, "a stock nationality is left alone");
    p = pn::pick(stock.read(), stock.table, 50);
    expect(p.why == pn::Why::empty_slot && p.id == pn::BRITISH, "an id with no row inside the table is replaced");
    expect(pn::check(stock.read(), stock.table, 92) == pn::Why::past_table, "the table's end is past it");

    Game added(249);
    added.add(pn::BRITISH);
    added.add(176);
    p = pn::pick(added.read(), added.table, 176);
    expect(p.why == pn::Why::ok && !p.replace && p.id == 176, "San Marino with More Nationalities on stays");

    Game no_british(92);
    no_british.add(5, 0);
    no_british.add(7);
    p = pn::pick(no_british.read(), no_british.table, 176);
    expect(p.replace && p.id == 7, "without British the first row with a flag is used");
    p = pn::pick(no_british.read(), no_british.table, 5);
    expect(p.why == pn::Why::no_flag && p.id == 7, "a row with no flag is replaced");

    Game empty(0);
    p = pn::pick(empty.read(), empty.table, 176);
    expect(!p.replace && p.id == 176, "a table with no rows is left alone");
    expect(pn::rows({Game::ROWS, Game::ROWS - 16}) == 0 && pn::rows({Game::ROWS, Game::ROWS + 8}) == 0 && pn::rows({}) == 0,
           "a table that makes no sense has no rows");

    char text[256];
    const pn::Driver driver{true, 0x00070002};
    p = pn::pick(stock.read(), stock.table, 176);
    expect(std::string(pn::line(text, sizeof text, 0, driver, 176, stock.table, p)) ==
               "1st place (driver key type 2, id 7) has nationality id 176, which is past the table of 92 ids; "
               "the scene uses nationality id 10",
           "the line names the place, the ids and what was wrong");
    p = pn::pick(empty.read(), empty.table, 176);
    expect(std::string(pn::line(text, sizeof text, 2, {}, 176, empty.table, p)) ==
               "3rd place has nationality id 176, which is past the table of 0 ids; there is no row to use instead",
           "and when nothing can stand in");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
