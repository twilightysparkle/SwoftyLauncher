// Host-native unit test for the core's contract talks guard (native/src/core/guards/career/contract_talks_logic.hpp).
// Built and run by native/test/run_tests.sh contract_talks.

#include "core/guards/career/contract_talks_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

namespace ct = runtime::contract_talks;

static int failures;

static void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

struct Fake {
    std::map<uint64_t, ct::Card> cards;
    bool writable = true;

    bool read(uint64_t a, ct::Card &out)
    {
        auto it = cards.find(a);
        if (it == cards.end())
            return false;
        out = it->second;
        return true;
    }

    bool write(uint64_t a, const ct::Card &card)
    {
        if (!writable)
            return false;
        cards[a] = card;
        return true;
    }
};

static ct::Card card(uint32_t driver, uint32_t team) { return {driver, 0, 0x1111, 0x1, team, 0, 0x2222, 0x1, 3, 4, 5, 0}; }

int main()
{
    constexpr uint64_t BASE = 0x1000;
    const auto at = [](size_t i) { return BASE + i * sizeof(ct::Card); };

    expect(sizeof(ct::Card) == 0x30, "a card is 0x30 bytes");

    const ct::Entrant entrant;
    uint32_t team = 0;
    std::memcpy(&team, entrant.bytes + ct::ENTRANT_TEAM, sizeof team);
    expect(team == ct::MARK, "the stand-in entrant's team key is the mark");

    Fake mem;
    mem.cards[at(0)] = card(0x00930000, 0x00c20000);
    mem.cards[at(1)] = card(0x00c20000, ct::MARK);
    mem.cards[at(2)] = ct::EMPTY;
    mem.cards[at(3)] = card(ct::NONE, ct::MARK);
    mem.cards[at(4)] = card(0x00d00000, ct::NONE);
    ct::Emptied out = ct::empty_marked(mem, BASE);
    expect(out.count == 2, "both marked cards are emptied");
    expect(out.drivers[0] == 0x00c20000 && out.drivers[1] == ct::NONE, "the emptied cards' drivers are given");
    expect(mem.cards[at(1)] == ct::EMPTY && mem.cards[at(3)] == ct::EMPTY, "a marked card becomes the empty card");
    expect(mem.cards[at(0)] == card(0x00930000, 0x00c20000), "a card with a team is left alone");
    expect(mem.cards[at(4)] == card(0x00d00000, ct::NONE), "a card of a driver with no team is left alone");
    expect(mem.cards[at(2)] == ct::EMPTY, "an empty card stays empty");
    expect(ct::empty_marked(mem, BASE).count == 0, "a second pass finds nothing");

    Fake locked;
    locked.cards[at(1)] = card(0x00c20000, ct::MARK);
    locked.writable = false;
    expect(ct::empty_marked(locked, BASE).count == 0, "a card that cannot be written is not counted");

    Fake unreadable;
    expect(ct::empty_marked(unreadable, BASE).count == 0, "unreadable cards are left alone");

    expect(ct::line(0x00c20000).find("driver 00c20000") != std::string::npos, "the line names the driver's key");

    if (failures)
        return 1;
    std::printf("contract talks guard: ok\n");
    return 0;
}
