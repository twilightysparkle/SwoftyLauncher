#include "core/guards/career/cutscene_driver_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>

// Cutscene driver guard (re/bindings/game/Game_Entrants_FindDriverStatIdByEntrant.json).
//
// The celebration, parc ferme, podium and TV screen scripts ask for the driver record of a place in the finishing
// order and read it without a check. A car whose entrant has no driver record there is a null pointer, and the game
// dies reading 0 (a pit lane celebration at F1_25.exe+0x36936f).
//
// The guard wraps the lookup. For those calls only, a null answer becomes the record of another car of the same scene,
// which should keep the scene running; it may then show the wrong driver. Callers that test the answer get null as
// before. It has not been seen in game.
//
// The lookup does not answer null for every bad place: past the scene's list, or for a place with no car or no entrant,
// it looks up key {0, place} and may give a valid record of the wrong driver. The guard leaves that answer alone.
//
// SWOFTY_CUTSCENE_DRIVER_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace cd = runtime::cutscene_driver;

constexpr const char *LOOKUP = "Game_Entrants_FindDriverStatIdByEntrant";

// Where the lookup loads its two globals, and the offsets it reads the scene's order and the entrants through.
constexpr size_t ORDER_LOAD = 0x08, ENTRANTS_LOAD = 0x42;
constexpr uint8_t ORDER_CODE[] = {0x48, 0x8b, 0x90, 0xb0, 0x00, 0x00, 0x00};
constexpr uint8_t ENTRANTS_CODE[] = {0x48, 0x8b, 0x80, 0xc0, 0x00, 0x00, 0x00, 0x48, 0x8b,
                                     0x80, 0x88, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x88};
constexpr uintptr_t STATE_SCRIPTS = 0xb0, ORDER_BEGIN = 0x108;
constexpr uintptr_t STATE_MODULES = 0xc0, MODULES_GAME = 0x88;
constexpr uintptr_t ENTRANTS_BEGIN = 0x2e0, ENTRANT_SIZE = 0x88, ENTRANT_KEY = 0x50, ENTRANT_VEHICLE = 0x82;
constexpr uint64_t MAX_ENTRANTS = 256;

using Lookup = uint64_t (*)(void *script, uint32_t slot);

uintptr_t lookup_at = 0, order_global = 0, entrants_global = 0;
uint32_t game_module = 0;
Lookup original = nullptr;

struct Said {
    std::mutex lock;
    cd::Scenes scenes;
};

Said &said()
{
    static Said s;
    return s;
}

// The return address into the game's own call of the lookup, or 0.
uintptr_t caller()
{
    void *frames[8];
    const USHORT n = RtlCaptureStackBackTrace(1, 8, frames, nullptr);
    for (USHORT i = 0; i < n; ++i) {
        const auto at = reinterpret_cast<uintptr_t>(frames[i]);
        uint8_t call[5];
        int32_t rel;
        if (!mem::read(at - 5, call) || call[0] != 0xe8)
            continue;
        std::memcpy(&rel, call + 1, sizeof rel);
        if (at + intptr_t(rel) == lookup_at)
            return at;
    }
    return 0;
}

uintptr_t pointer(uintptr_t at)
{
    uintptr_t v = 0;
    return at && mem::read(at, v) ? v : 0;
}

uintptr_t entrant_of(const uintptr_t (&list)[2], uint8_t vehicle)
{
    if (!list[0] || list[1] <= list[0] || vehicle == cd::NO_CAR)
        return 0;
    const uint64_t n = (list[1] - list[0]) / ENTRANT_SIZE;
    for (uint64_t i = 0; i < n && i < MAX_ENTRANTS; ++i) {
        const uintptr_t e = list[0] + i * ENTRANT_SIZE;
        uint8_t v = 0;
        if (mem::read(e + ENTRANT_VEHICLE, v) && v == vehicle)
            return e;
    }
    return 0;
}

uint64_t stand_in(void *script, uint32_t slot, uintptr_t from)
{
    const uintptr_t scripts = pointer(pointer(order_global) + STATE_SCRIPTS);
    uintptr_t order[2] = {}, list[2] = {};
    if (!scripts || !mem::read(scripts + ORDER_BEGIN, order) || order[1] <= order[0])
        return 0;
    const uintptr_t game = pointer(pointer(pointer(entrants_global) + STATE_MODULES) + MODULES_GAME);
    const uintptr_t manager = pointer(game + game_module);
    if (!game || !manager || !mem::read(manager + ENTRANTS_BEGIN, list))
        return 0;
    const uint64_t count = (order[1] - order[0]) / sizeof(uintptr_t);
    auto vehicle_at = [&](uint64_t s) {
        uint8_t v = cd::NO_CAR;
        const uintptr_t element = pointer(order[0] + s * sizeof(uintptr_t));
        return element && mem::read(element, v) ? v : cd::NO_CAR;
    };
    const cd::Pick p = cd::pick(slot, count, [&](uint64_t s) {
        cd::Car car;
        car.vehicle = vehicle_at(s);
        car.present = entrant_of(list, car.vehicle) != 0;
        if (car.present)
            car.record = original(script, uint32_t(s));
        return car;
    });

    bool first;
    {
        std::lock_guard<std::mutex> hold(said().lock);
        first = said().scenes.first(reinterpret_cast<uint64_t>(script), GetTickCount64());
    }
    if (first) {
        cd::Asked a;
        a.slot = slot;
        a.caller_rva = from - reinterpret_cast<uintptr_t>(GetModuleHandleA(nullptr));
        a.vehicle = slot < count ? vehicle_at(slot) : cd::NO_CAR;
        const uintptr_t e = entrant_of(list, a.vehicle);
        a.entrant = e && mem::read(e + ENTRANT_KEY, a.domain) && mem::read(e + ENTRANT_KEY + 2, a.id);
        swofty::log("%s", cd::line(a, p).c_str());
    }
    return p.record;
}

uint64_t lookup(void *script, uint32_t slot)
{
    const uint64_t record = original(script, slot);
    if (record)
        return record;
    const uintptr_t from = caller();
    uint8_t after[cd::AFTER_BYTES];
    if (!from || !mem::read(from, after) || !cd::unchecked(after))
        return record;
    return stand_in(script, slot, from);
}

// The global a `mov rax, [rip + disp32]` at `at` loads, when `then` follows it.
uintptr_t loaded(uintptr_t at, const uint8_t *then, size_t n)
{
    uint8_t code[32];
    if (7 + n > sizeof code || !mem::read(at, code))
        return 0;
    if (code[0] != 0x48 || code[1] != 0x8b || code[2] != 0x05 || std::memcmp(code + 7, then, n))
        return 0;
    int32_t rel;
    std::memcpy(&rel, code + 3, sizeof rel);
    return at + 7 + intptr_t(rel);
}

class DriverGuard : public guards::SiteGuard {
public:
    using guards::SiteGuard::SiteGuard;

private:
    bool admit() override
    {
        order_global = loaded(lookup_at + ORDER_LOAD, ORDER_CODE, sizeof ORDER_CODE);
        entrants_global = loaded(lookup_at + ENTRANTS_LOAD, ENTRANTS_CODE, sizeof ENTRANTS_CODE);
        if (order_global && entrants_global && mem::read(lookup_at + ENTRANTS_LOAD + 7 + sizeof ENTRANTS_CODE, game_module) &&
            game_module < 0x1000)
            return true;
        swofty::log("[cutscene] driver guard off: %s is not the code it reads", LOOKUP);
        return false;
    }
};

DriverGuard guard{guards::CoreSetId::cutscene_driver,
                  {
                      .set = "swofty_core.dll (cutscene driver guard)",
                      .name = "[cutscene] driver guard",
                      .env = "SWOFTY_CUTSCENE_DRIVER_GUARD",
                      .keeps = {{LOOKUP, &lookup_at}},
                      .needs = {LOOKUP},
                      .mixins = {{LOOKUP, SWOFTY_MIXIN_WRAP, 100, (void *)&lookup, (void **)&original}},
                      .armed = "a finishing scene that asks for a car with no driver record should get another car's "
                               "driver instead of faulting",
                  }};

}
