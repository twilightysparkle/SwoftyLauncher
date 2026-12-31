#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>

// The five cards the handler builds as the Driver Contracts screen closes, one 0x30-byte block each. A card for a slot the
// career has no record for holds EMPTY; a card with a driver holds the driver's key at +0x00 and, read from the driver's entrant at +0x58,
// the team's key at +0x10.
namespace runtime::contract_talks {

constexpr uint32_t NONE = 0x3fff0000;
constexpr size_t CARDS = 5;
constexpr size_t ENTRANT_TEAM = 0x58;
constexpr int LOG_LIMIT = 3;

// The team key a stand-in entrant holds, which no team has, so that the card built from it is told apart afterwards.
constexpr uint32_t MARK = 0x5f0e11d5;

using Card = std::array<uint32_t, 12>;

constexpr size_t CARD_DRIVER = 0;
constexpr size_t CARD_TEAM = 4;
constexpr Card EMPTY = {NONE, 0, 0, 0, NONE, 0, 0, 0, 0xffffffff, 0xffffffff, 0xffffffff, 0};

struct alignas(8) Entrant {
    uint8_t bytes[ENTRANT_TEAM + 8] = {};

    constexpr Entrant()
    {
        for (size_t i = 0; i < 4; i++)
            bytes[ENTRANT_TEAM + i] = static_cast<uint8_t>(MARK >> (8 * i));
    }
};

struct Emptied {
    size_t count = 0;
    uint32_t drivers[CARDS] = {};
};

// Makes every card built from the stand-in entrant the empty card.
template <class Mem> Emptied empty_marked(Mem &mem, uint64_t cards)
{
    Emptied out;
    for (size_t i = 0; i < CARDS; i++) {
        uint64_t card = cards + i * sizeof(Card);
        Card now{};
        if (!mem.read(card, now) || now[CARD_TEAM] != MARK)
            continue;
        if (mem.write(card, EMPTY))
            out.drivers[out.count++] = now[CARD_DRIVER];
    }
    return out;
}

inline std::string line(uint32_t driver)
{
    char out[160];
    snprintf(out, sizeof out,
             "contract talks: a card names driver %08x, which the career's entrant list does not hold; the card is left empty",
             driver);
    return out;
}

}
