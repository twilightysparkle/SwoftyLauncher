#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/humans_first_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstdio>
#include <cstring>

// Humans first guard (re/bindings/game/site_Game_ChampionshipMode_ParticipantOrder.json).
//
// A session's vehicle ids are its participant indices. Every Grand Prix, career, My Team and story session is a
// GameModeChampionship, whose participant builder (Game_ChampionshipGameMode_BuildSessionSettings, vtable slot +0xd8)
// first collects an order vector of entrant record pointers on its stack ([rsp+0x88..+0x90)): the season list's
// entrants, then the ones each championship component adds. It then walks that vector, gives each entry that resolves
// the next participant index (written to the matching session entrant's +0x82) and builds its participant, and the
// cars are made in that order, each taking the next vehicle id. A human entrant (flag 0x10 at +0x4b) can come late
// in that order, and in a field of 60 it would get an id past what the stock readers of vehicle ids take (UDP and the
// HUD stop at 22 to 26).
//
// At site_Game_ChampionshipMode_ParticipantOrder, where the walk starts, the guard moves the human entries to the
// front of the order vector when it holds more than 27 entries, the humans and the AIs each keeping their order, so
// the humans take ids 0 and up. A session of 27 cars or fewer keeps the game's order and its ids unchanged.
//
// Every peer of a LAN or crossplay room builds its own participants (the MP mode at the game mode's +0xf80
// NetworkSubsystem +0xd8 +0x750, 1 or 2), so there the walk keeps the game's order and the guard logs that it did.
//
// SWOFTY_HUMANS_FIRST=0 turns it off; =force reorders at any field size, for a measurement only.

namespace {

namespace guards = swofty_core::guards;
namespace hf = runtime::humans_first;

constexpr const char *MIXIN = "swofty_core.dll (humans first guard)";
constexpr const char *SITE = "site_Game_ChampionshipMode_ParticipantOrder";

constexpr uintptr_t STACK_ORDER = 0x88, STACK_MODE = 0x60;
constexpr uintptr_t MODE_NETWORK = 0xf80, NETWORK_MP = 0xd8, MP_MODE = 0x750, ENTRANT_FLAGS = 0x4b;
constexpr size_t MAX_MOVES = 8;

guards::LogFirst<8> reordered{"sessions"};
guards::LogFirst<4> rooms{"room sessions"};

bool forced()
{
    static const bool on = [] {
        char v[16] = {};
        return GetEnvironmentVariableA("SWOFTY_HUMANS_FIRST", v, sizeof v) && !std::strcmp(v, "force");
    }();
    return on;
}

uint8_t mp_mode(uintptr_t mode)
{
    uintptr_t network = 0, mp = 0;
    uint8_t value = 0;
    if (!mode || !swofty::mem::read(mode + MODE_NETWORK, network) || !network)
        return 0;
    if (!swofty::mem::read(network + NETWORK_MP, mp) || !mp || !swofty::mem::read(mp + MP_MODE, value))
        return 0;
    return value;
}

void participant_order(SwoftyContext *c)
{
    uintptr_t order[2] = {}, mode = 0;
    if (!swofty::mem::read(c->rsp + STACK_ORDER, order) || !order[0] || order[1] <= order[0] || (order[1] - order[0]) % 8)
        return;
    size_t n = (order[1] - order[0]) / 8;
    if (n > hf::MAX_ENTRIES || !swofty::mem::readable(order[0], n * 8))
        return;
    uintptr_t items[hf::MAX_ENTRIES];
    uint8_t flags[hf::MAX_ENTRIES] = {};
    std::memcpy(items, reinterpret_cast<const void *>(order[0]), n * 8);
    for (size_t i = 0; i < n; i++)
        if (items[i])
            swofty::mem::read(items[i] + ENTRANT_FLAGS, flags[i]);
    swofty::mem::read(c->rsp + STACK_MODE, mode);
    hf::Walk w = hf::survey(flags, n, mp_mode(mode), forced());
    hf::Order o = hf::order(w);
    if (o == hf::Order::room) {
        if (auto line = rooms.note())
            swofty::log("[cap] humans first: this session is a %s room, so its %zu cars keep the game's order and a "
                        "human may get a vehicle id past %zu%s",
                        w.mp_mode == 1 ? "LAN" : "crossplay", hf::cars(w), hf::STOCK_CARS - 1, line.tail);
        return;
    }
    if (o != hf::Order::humans_first)
        return;
    hf::Move moves[MAX_MOVES];
    size_t moved = hf::humans_to_front(items, flags, n, moves, MAX_MOVES);
    if (!moved)
        return;
    std::memcpy(reinterpret_cast<void *>(order[0]), items, n * 8);
    char text[128] = {};
    int k = 0;
    for (size_t i = 0; i < moved && i < MAX_MOVES && k < int(sizeof text) - 16; i++)
        k += std::snprintf(text + k, sizeof text - size_t(k), "%s%u->%u", i ? ", " : "", unsigned(moves[i].from),
                           unsigned(moves[i].to));
    if (auto line = reordered.note())
        swofty::log("[cap] humans first: %zu cars, %zu of %zu humans moved to the front of the participant order "
                    "(position old->new, the vehicle id when every entry before it resolves): %s%s",
                    n, moved, w.humans, text, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::humans_first,
                        {
                            .set = MIXIN,
                            .name = "[cap] humans first guard",
                            .env = "SWOFTY_HUMANS_FIRST",
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&participant_order, nullptr}},
                            .armed = "a session of more than 27 cars gives its human drivers the first vehicle ids "
                                     "instead of the last, outside LAN and crossplay rooms",
                        }};

}
