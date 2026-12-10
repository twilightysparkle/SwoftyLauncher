// Host-native unit test for the humans first guard's order (native/src/core/guards/session/humans_first_logic.hpp).
// Built and run by native/test/run_tests.sh humans_first.

#include "core/guards/session/humans_first_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <vector>

namespace hf = runtime::humans_first;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static std::vector<uint8_t> field(size_t n, std::vector<size_t> humans)
{
    std::vector<uint8_t> flags(n, 0x03);
    for (size_t h : humans)
        flags[h] = 0x10;
    return flags;
}

int main()
{
    {
        auto f = field(20, {8});
        hf::Walk w = hf::survey(f.data(), f.size(), 0, false);
        expect(w.humans == 1 && w.ais == 19 && w.human_after_ai, "a stock Grand Prix has one human after AIs");
        expect(hf::order(w) == hf::Order::game, "a stock Grand Prix keeps the game's order");
        w.force = true;
        expect(hf::order(w) == hf::Order::humans_first, "force reorders a stock field");
        w.mp_mode = 1;
        expect(hf::order(w) == hf::Order::room, "force does not reorder a room");
    }
    {
        auto f = field(27, {26});
        expect(hf::order(hf::survey(f.data(), f.size(), 0, false)) == hf::Order::game, "27 cars keep the game's order");
        f = field(28, {27});
        expect(hf::order(hf::survey(f.data(), f.size(), 0, false)) == hf::Order::humans_first, "28 cars put the humans first");
    }
    {
        auto f = field(60, {59});
        hf::Walk w = hf::survey(f.data(), f.size(), 0, false);
        expect(hf::cars(w) == 60 && hf::order(w) == hf::Order::humans_first, "a 60-car field puts its human first");
        w.mp_mode = 1;
        expect(hf::order(w) == hf::Order::room, "a LAN room keeps the game's order");
        w.mp_mode = 2;
        expect(hf::order(w) == hf::Order::room, "a crossplay room keeps the game's order");
    }
    {
        auto f = field(60, {0});
        expect(hf::order(hf::survey(f.data(), f.size(), 0, false)) == hf::Order::game,
               "a human already first keeps the game's order");
        f = field(60, {});
        expect(hf::order(hf::survey(f.data(), f.size(), 0, false)) == hf::Order::game,
               "a field with no human keeps the game's order");
    }
    {
        auto f = field(6, {2, 5});
        std::vector<uintptr_t> items = {100, 101, 102, 103, 104, 105};
        hf::Move moves[4];
        size_t moved = hf::humans_to_front(items.data(), f.data(), items.size(), moves, 4);
        expect(moved == 2, "two humans move");
        expect(items == std::vector<uintptr_t>({102, 105, 100, 101, 103, 104}), "humans go first and each group keeps its order");
        expect(moves[0].from == 2 && moves[0].to == 0 && moves[1].from == 5 && moves[1].to == 1,
               "each human's old and new position is recorded");
    }
    {
        auto f = field(4, {0, 3});
        std::vector<uintptr_t> items = {200, 201, 202, 203};
        hf::Move moves[4];
        size_t moved = hf::humans_to_front(items.data(), f.data(), items.size(), moves, 4);
        expect(moved == 1 && moves[0].from == 3 && moves[0].to == 1, "a human already in place is not counted as moved");
        expect(items == std::vector<uintptr_t>({200, 203, 201, 202}), "the second human follows the first");
    }
    {
        std::vector<uint8_t> f(hf::MAX_ENTRIES + 1, 0x10);
        std::vector<uintptr_t> items(f.size(), 1);
        expect(hf::humans_to_front(items.data(), f.data(), items.size(), nullptr, 0) == 0,
               "an order longer than MAX_ENTRIES is left alone");
    }

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
