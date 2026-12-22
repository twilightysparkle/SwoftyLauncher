#include "core/guards/ai/ai_speed_walk_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// AI speed walk guard (Ai_Update_VehicleDriver, F1_25.exe+0x614db0 on Steam 26566308, +0x6157c0 on EA App 1.0.145).
//
// To see how much speed a car gives away at a marker, the driver update walks the lane's segments forward from it. It
// starts at a low speed and adds what the car's acceleration table (0x621660) gains over each segment, until it reaches
// the car's speed (capped by ai.general_ai_settings.max_test_speed). The lane is a ring and speed is the only test
// (0x6175a3), so a car whose table gains nothing keeps one job there for ever. The other workers wait for it, the frame
// stops, and Windows or the game's watchdog ends the game. A dump of that state (report 1584670029851525342) has the
// walk at 2.0 m/s with 89.4 to reach and the table's second key at 0.0, where another car in the function has 0.99.
//
// The hook where the walk starts clears this thread's count. The hook on the test ends a walk that gained nothing over 64
// segments in a row, or that is 1024 segments long, by setting the walked speed to the one it had to reach, as the
// game's last segment does. The game then clamps the result to the marker's distance. Nothing in the walk waits, so the
// count cannot move to another thread. The first ten are logged.
//
// SWOFTY_AI_SPEED_WALK_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace sw = runtime::ai_speed_walk;

constexpr char WALK[] =
    "C4 41 00 57 FF C4 41 78 28 D1 48 89 BC 24 ?? ?? ?? ?? EB 16 44 89 E6 48 63 D6 48 8B 6C D0 70 C4 41 78 2E DA 0F 86 ?? ?? "
    "?? ?? 41 89 F4 48 8B 75 40";

const runtime::Sig S_START{"site_Ai_Update_VehicleDriver_SpeedWalkStart", WALK, 0x617589, runtime::Sig::addr, 0, 5, 0};
const runtime::Sig S_TEST{"site_Ai_Update_VehicleDriver_SpeedWalkTest", WALK, 0x6175a3, runtime::Sig::addr, 0, 31, 0};

safetyhook::MidHook h_start, h_test;
guards::LogFirst<10> notes{"walks"};
thread_local sw::Walk current;

void walk_start(safetyhook::Context &) { current = {}; }

void walk_test(safetyhook::Context &c)
{
    float speed = c.xmm10.f32[0], target = c.xmm11.f32[0];
    if (!sw::give_up(current, speed, target))
        return;
    c.xmm10.f32[0] = target;
    auto line = notes.note();
    if (!line)
        return;
    swofty::log("[ai] speed walk: a car's acceleration table reaches %.2f m/s of the %.2f m/s it drives after %u segments "
                "(%u with no gain); the walk ends there%s",
                double(speed), double(target), current.segments, current.stalled, line.tail);
}

bool arm(safetyhook::MidHook &slot, uintptr_t at, const char *what, safetyhook::MidHookFn fn)
{
    runtime::loader::Installed r = runtime::loader::install(slot, at, what, fn);
    if (!r)
        swofty::log("[ai] speed walk guard: %s: the hook failed: %s", what, r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_AI_SPEED_WALK_GUARD", v)) {
        swofty::log("[ai] speed walk guard off (SWOFTY_AI_SPEED_WALK_GUARD=%s)", v);
        return;
    }
    uintptr_t start = runtime::find(S_START, "ai speed walk guard", "ai");
    uintptr_t test = runtime::find(S_TEST, "ai speed walk guard", "ai");
    if (!start || !test) {
        swofty::log("[ai] speed walk guard off: the walk is not found on this build");
        return;
    }
    if (arm(h_start, start, S_START.what, walk_start) && arm(h_test, test, S_TEST.what, walk_test)) {
        swofty::log("[ai] speed walk guard armed: an AI speed walk that stops gaining speed ends instead of hanging the frame");
        return;
    }
    h_start = {};
    h_test = {};
    swofty::log("[ai] speed walk guard off: a hook failed, the ones placed are removed");
}

}

SWOFTY_HOOK_GUARD(ai_speed_walk, "ai speed walk guard", setup)
