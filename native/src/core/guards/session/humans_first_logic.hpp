#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime::humans_first {

// Entrant +0x4b: set (0x10) on a human's entrant record.
constexpr uint8_t HUMAN = 0x10;

// The most cars a session holds while the stock readers of vehicle ids (UDP, the HUD, telemetry) take every one.
constexpr size_t STOCK_CARS = 27;

// The most entries the guard reorders; a longer order vector keeps the game's order.
constexpr size_t MAX_ENTRIES = 256;

enum class Order { game, humans_first, room };

struct Walk {
    size_t humans = 0;
    size_t ais = 0;
    // A human entry comes after an AI entry in the participant order.
    bool human_after_ai = false;
    // NetSub +0xd8 +0x750: 0 online (and offline), 1 LAN, 2 crossplay.
    uint8_t mp_mode = 0;
    // SWOFTY_HUMANS_FIRST=force: reorder at any field size (a measurement, never a default).
    bool force = false;
};

constexpr size_t cars(const Walk &w) { return w.humans + w.ais; }

constexpr bool in_room(uint8_t mp_mode) { return mp_mode == 1 || mp_mode == 2; }

// The order the participants are built in: the game's, unless the session holds more than STOCK_CARS cars (or
// force) and a human would follow an AI; a LAN or crossplay room keeps the game's order, since every peer builds its
// own participants and a peer that did not reorder would give the same car another id.
constexpr Order order(const Walk &w)
{
    if (!w.humans || !w.ais || !w.human_after_ai)
        return Order::game;
    if (!w.force && cars(w) <= STOCK_CARS)
        return Order::game;
    return in_room(w.mp_mode) ? Order::room : Order::humans_first;
}

inline Walk survey(const uint8_t *flags, size_t n, uint8_t mp_mode, bool force)
{
    Walk w;
    w.mp_mode = mp_mode;
    w.force = force;
    for (size_t i = 0; i < n; i++) {
        if (flags[i] & HUMAN) {
            w.humans++;
            w.human_after_ai = w.human_after_ai || w.ais;
        } else
            w.ais++;
    }
    return w;
}

struct Move {
    uint16_t from;
    uint16_t to;
};

// Moves the human entries of `items` to the front, humans and AIs each keeping their order, and records each human
// that moved (at most `max_moves`). Returns how many humans moved.
inline size_t humans_to_front(uintptr_t *items, const uint8_t *flags, size_t n, Move *moves, size_t max_moves)
{
    if (n > MAX_ENTRIES)
        return 0;
    uintptr_t ais[MAX_ENTRIES];
    size_t h = 0, a = 0, moved = 0;
    for (size_t i = 0; i < n; i++) {
        if (!(flags[i] & HUMAN)) {
            ais[a++] = items[i];
            continue;
        }
        if (h != i) {
            if (moved < max_moves)
                moves[moved] = {uint16_t(i), uint16_t(h)};
            moved++;
        }
        items[h++] = items[i];
    }
    for (size_t i = 0; i < a; i++)
        items[h + i] = ais[i];
    return moved;
}

}
