#include "core/guards/career/podium_nationality_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Podium nationality guard (re/bindings/game/site_Game_Podium*Nationality*.json).
//
// The podium's TV screens (Game_PodiumBaseCutSceneScript_SpawnTVScreens, places one to three) and
// Game_Pod2019FirstScript_Initialise (the winner again) index the entrants system's nationality table with a driver's
// nationality id and copy the row's flag material name, with no bounds test. A driver who keeps a nationality from an
// add-on that is not loaded, San Marino of More Nationalities for one, is past the table's end there and the game dies
// in Ne_String_Reserve as the podium is set up (F1_25.exe+0x2b57c6 on Steam 1.0.145).
//
// At each of the four reads the guard changes only the index in the register, to British, when the id has no row. No
// record of the driver or the table is written, so nothing reaches a save, and the scene plays as it would for a
// British driver: that flag on the screens and the podium. An id that has a row, an add-on's included, is left alone.
//
// SWOFTY_PODIUM_NATIONALITY_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace pn = runtime::podium_nationality;

constexpr const char *FIRST = "site_Game_PodiumScreens_NationalityRow1st";
constexpr const char *SECOND = "site_Game_PodiumScreens_NationalityRow2nd";
constexpr const char *THIRD = "site_Game_PodiumScreens_NationalityRow3rd";
constexpr const char *WINNER = "site_Game_PodiumScript_WinnerNationalityRow";

// The first read's code loads the session's global this far before it: mov rcx, [rip + disp32]; mov rcx, [rcx + 0x290].
constexpr uintptr_t GLOBAL_LOAD = 0x19;
constexpr uint8_t SYSTEM_READ[] = {0x48, 0x8b, 0x89, 0x90, 0x02, 0x00, 0x00};

uintptr_t first_at = 0, session_global = 0;
guards::LogFirst<pn::LOG_FIRST> swapped{"swaps"};
thread_local pn::Driver places[pn::PLACES];

bool read(uint64_t at, uint64_t &out) { return mem::read(static_cast<uintptr_t>(at), out); }

pn::Driver driver_of(uint64_t record)
{
    pn::Driver d;
    d.known = record && mem::read(static_cast<uintptr_t>(record), d.key);
    return d;
}

// `begin` is the table the game is about to index; a table that is not the entrants system's is left alone.
void row(uint64_t &index, uint64_t begin, size_t place, const pn::Driver &driver)
{
    uint64_t session = 0, system = 0;
    pn::Table t;
    if (!read(session_global, session) || !read(session + pn::SYSTEM, system) || !read(system + pn::ROWS_BEGIN, t.begin) ||
        !read(system + pn::ROWS_END, t.end) || t.begin != begin)
        return;
    const uint64_t id = index;
    const pn::Pick p = pn::pick(read, t, id);
    if (p.why == pn::Why::ok)
        return;
    index = p.id;
    auto line = swapped.note();
    if (!line)
        return;
    char text[256];
    swofty::log("[podium] nationality guard: %s%s", pn::line(text, sizeof text, place, driver, id, t, p), line.tail);
}

// The three records are still in their registers here, and here only.
void first_place(SwoftyContext *c)
{
    places[0] = driver_of(c->rdi);
    places[1] = driver_of(c->rbx);
    places[2] = driver_of(c->rax);
    row(c->rdx, c->rcx, 0, places[0]);
}

void second_place(SwoftyContext *c) { row(c->rdx, c->rcx, 1, places[1]); }

void third_place(SwoftyContext *c) { row(c->rax, c->rcx, 2, places[2]); }

void winner(SwoftyContext *c) { row(c->rax, c->rcx, 0, {}); }

class NationalityGuard : public guards::SiteGuard {
public:
    using guards::SiteGuard::SiteGuard;

private:
    bool admit() override
    {
        const uintptr_t at = first_at - GLOBAL_LOAD;
        uint8_t code[7 + sizeof SYSTEM_READ];
        if (mem::read(at, code) && code[0] == 0x48 && code[1] == 0x8b && code[2] == 0x0d &&
            !std::memcmp(code + 7, SYSTEM_READ, sizeof SYSTEM_READ)) {
            int32_t rel;
            std::memcpy(&rel, code + 3, sizeof rel);
            session_global = at + 7 + intptr_t(rel);
            return true;
        }
        swofty::log("[podium] nationality guard off: %s is not the code it reads", FIRST);
        return false;
    }
};

NationalityGuard guard{guards::CoreSetId::podium_nationality,
                       {
                           .set = "swofty_core.dll (podium nationality guard)",
                           .name = "[podium] nationality guard",
                           .env = "SWOFTY_PODIUM_NATIONALITY_GUARD",
                           .keeps = {{FIRST, &first_at}},
                           .needs = {FIRST, SECOND, THIRD, WINNER},
                           .mixins = {{FIRST, SWOFTY_MIXIN_SITE, 100, (void *)&first_place, nullptr},
                                      {SECOND, SWOFTY_MIXIN_SITE, 100, (void *)&second_place, nullptr},
                                      {THIRD, SWOFTY_MIXIN_SITE, 100, (void *)&third_place, nullptr},
                                      {WINNER, SWOFTY_MIXIN_SITE, 100, (void *)&winner, nullptr}},
                           .armed = "a podium driver whose nationality has no row is shown as British instead of "
                                    "faulting",
                       }};

}
