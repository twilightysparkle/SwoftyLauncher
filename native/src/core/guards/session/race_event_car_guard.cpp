#include "core/guards/mid_hook.hpp"
#include "core/guards/session/race_event_car_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Race control event car guard (the event queue handler at F1_25.exe+0x356e090 on Steam build 26566308, F1_25.exe+0x356bb00
// on the KB build).
//
// Before it looks at an event's type, the handler finds the event's car by vehicle id: its cached pointer, else a walk of
// the session's car list that has no end test. A grid penalty an add-on filed just after a race start for a driver whose
// entry has no car yet carries vehicle id 0xff; with no such entry in the list the walk runs past it and faults at
// F1_25.exe+0x356e186. The cache slot for 0xff is past the end of the cache's object, so the game can also read other
// memory there as a car.
//
// The hook sits on the cache read, so it runs for every event. A grid penalty (types 0x39 to 0x3b) with vehicle 0xff goes
// to the handler's own "next event", as an event of no handled type does; the add-penalty call is left alone. Everything
// else runs unchanged: a log line says which other types come with 0xff, and when a real vehicle id is in neither the
// cache nor the list.
//
// It stays on in multiplayer rooms: every PC has the same session's cars, and the alternative on a PC that skips is a
// crash, not the same penalty.
//
// A second hook only reads: where the game queues a grid penalty it notes the driver id, so the skip line can name it.
// Each site is found by byte scan. SWOFTY_RACE_CONTROL_NO_CAR_GUARD=0 turns both off.

namespace {

namespace re = runtime::race_event_car;
namespace mem = swofty::mem;

const runtime::Sig S_WALK{"site_Sess_RaceControl_EventCarCacheRead",
                          "49 8B 86 30 1C 00 00 41 0F B6 4F 10 48 8B 94 C8 A0 00 00 00 48 85 D2 75 42 4C 8B 80 88 00 00 00 "
                          "EB 0A 90 41 38 C9 74 2B 49 83 C0 08 49 8B 10 48 85 D2 74 F4 4C 8B 52 18 41 B1 FF 4D 85 D2 74 E3 "
                          "4D 8B 52 58 4D 85 D2 74 DA 45 0F B6 8A E8 00 00 00 EB D0 48 89 94 C8 A0 00 00 00",
                          0x356bbb9,
                          runtime::Sig::addr,
                          0,
                          re::SITE,
                          0};

const runtime::Sig S_FILED{"site_Game_EngineMgmt_QueueGridPenalty",
                           "44 89 64 24 30 40 88 7C 24 34 C5 FA 11 44 24 38 40 88 6C 24 3C 44 89 54 24 40 48 8B 8E 78 02 00 00 "
                           "48 8B 01 48 8D 54 24 30 FF 90 98 01 00 00",
                           0x11d0b8b,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};

safetyhook::MidHook h_event, h_filed;
uintptr_t next_at = 0;
re::Filed filed;
swofty_core::guards::LogFirst<8> skipped("such events");
swofty_core::guards::FirstKeys<uint8_t, 32> no_car_types("such types"), unlisted_types("such types");

const auto read = [](uintptr_t from, auto &to) { return mem::read(from, to); };

void event_car(safetyhook::Context &c)
{
    const uint8_t vehicle = uint8_t(c.rcx);
    uint8_t type = 0;
    if (!mem::read(c.r15 + re::EVENT_TYPE, type))
        return;
    const re::Act act = re::decide(c.rax, vehicle, type, read);
    if (act == re::Act::leave)
        return;
    uint32_t places = 0;
    mem::read(c.r15 + re::EVENT_PLACES, places);
    if (act == re::Act::skip) {
        c.rip = next_at;
        if (const swofty_core::guards::Line line = skipped.note())
            swofty::log("[session] race control: skipped event type 0x%02x for vehicle 255, which is no car%s%s", unsigned(type),
                        re::detail(filed, type, places).c_str(), line.tail);
    } else if (act == re::Act::log_no_car) {
        if (const swofty_core::guards::Line line = no_car_types.note(type))
            swofty::log("[session] race control: event type 0x%02x came with vehicle 255 (no car), value +0x24 %u; left to "
                        "the game%s",
                        unsigned(type), places, line.tail);
    } else if (const swofty_core::guards::Line line = unlisted_types.note(type))
        swofty::log("[session] race control: event type 0x%02x came for vehicle %u, which is not in the session's car list, "
                    "value +0x24 %u; left to the game%s",
                    unsigned(type), unsigned(vehicle), places, line.tail);
}

void note_filed(safetyhook::Context &c) { filed.note(uint8_t(c.rdi), uint32_t(c.r12), uint32_t(c.r10)); }

uintptr_t event_site()
{
    uintptr_t at = runtime::find(S_WALK, "race control car guard", "session");
    if (!at) {
        swofty::log("[session] race control car guard off: this build does not resolve the event's car lookup");
        return 0;
    }
    std::array<uint8_t, re::NEXT_CODE.size()> code{};
    if (!mem::read(at - re::BACK, code) || !re::next_matches(code)) {
        swofty::log("[session] race control car guard off: the handler's next event is not where it was proven to be");
        return 0;
    }
    next_at = at - re::BACK;
    return at;
}

uintptr_t filed_site()
{
    uintptr_t at = runtime::find(S_FILED, "race control car guard", "session");
    if (!at)
        swofty::log("[session] race control car guard: a skipped grid penalty is logged without its driver id on this build");
    return at;
}

const swofty_core::guards::MidHookSpec filed_spec{
    .name = "[session] race control car guard, driver note",
    .env = "SWOFTY_RACE_CONTROL_NO_CAR_GUARD",
    .site = filed_site,
    .destination = note_filed,
    .hook = h_filed,
    .armed = "a queued grid penalty's driver id is noted for the log",
};

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] race control car guard",
    .env = "SWOFTY_RACE_CONTROL_NO_CAR_GUARD",
    .site = event_site,
    .destination = event_car,
    .hook = h_event,
    .armed = "a grid penalty event with no car is skipped instead of walking off the car list",
    .also = &filed_spec,
};

}

SWOFTY_MID_HOOK_GUARD(race_event_car, "race control car guard", spec)
