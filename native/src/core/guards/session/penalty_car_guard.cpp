#include "core/guards/mid_hook.hpp"
#include "core/guards/session/penalty_car_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Penalty car guard (the multiple warnings penalty's handler of penalty_issued_message, F1_25.exe+0x35b8150 on Steam
// build 26566308, 0x35b5bc0 on 1.0.141).
//
// The handler looks the message's car up in its manager's vehicle list at +0x88 and, unlike other walks of that list,
// does not stop at its end at +0x90. A penalty sent while a session is still making its cars, as an addon does that
// kept one over from the session before, walks into whatever follows the list: ACCESS_VIOLATION at
// F1_25.exe+0x35b81cd on a loading screen, with two cars made and the penalty for car 17.
//
// The hook is on the first instruction of the walk, reached only for a car the handler has not looked up before. A
// car that is not in the list goes to the handler's own return, so the handler does nothing with that penalty.
//
// SWOFTY_PENALTY_CAR_GUARD=0 turns it off.

namespace {

namespace pc = runtime::penalty_car;

const runtime::Sig S_WALK{"site_Game_MultipleWarnings_CarWalk",
                          "48 8B 41 40 0F B6 4A 10 48 8B 94 C8 A0 00 00 00 48 85 D2 74 0B F6 42 32 20 75 59 E9 ?? ?? ?? ?? "
                          "4C 8B 80 88 00 00 00 EB 12",
                          0x35b5c0e,
                          runtime::Sig::addr,
                          0,
                          0x20,
                          0};

safetyhook::MidHook h_walk;
uintptr_t walk_exit = 0;

void walk(safetyhook::Context &c)
{
    const uint8_t car = uint8_t(c.rcx);
    if (pc::listed(c.rax, car, [](uintptr_t from, auto &to) { return swofty::mem::read(from, to); }))
        return;
    c.rip = walk_exit;
    swofty::log("[session] penalty car: a penalty for car %u, which this session has not made, is left out of the "
                "multiple warnings penalty",
                unsigned(car));
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_WALK, "penalty car guard", "session");
    if (!at) {
        swofty::log("[session] penalty car guard off: this build does not resolve the car walk");
        return 0;
    }
    walk_exit = pc::exit_of(at, [](uintptr_t from, auto &to) { return swofty::mem::read(from, to); });
    if (!walk_exit) {
        swofty::log("[session] penalty car guard off: the handler's return is not the code expected on this build");
        return 0;
    }
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] penalty car guard",
    .env = "SWOFTY_PENALTY_CAR_GUARD",
    .site = site,
    .destination = walk,
    .hook = h_walk,
    .armed = "a penalty for a car the session has not made is left out instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(penalty_car, "penalty car guard", spec)
