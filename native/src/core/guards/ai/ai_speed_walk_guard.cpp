#include "core/guards/ai/ai_speed_walk_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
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
//
// AI line end guard, in the same walk. The walk reads each segment through the next node for the car's line. The first
// node is loaded at 0x617505 and read at 0x6175b1 with no null check, and a later node with no successor for either line
// reaches the same read (report 11369: line 1 had no next node as the car crossed the pit lane). At the join of the two
// paths, 0x6175ae, a null node goes to the walk's exit at 0x6177b6, which adds the distance walked so far, nothing on
// the first node. rbx and rdi hold there what the exit expects on both paths, and every other value it reads is set
// before the walk. SWOFTY_AI_LINE_END_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace sw = runtime::ai_speed_walk;

constexpr char WALK[] =
    "C4 41 00 57 FF C4 41 78 28 D1 48 89 BC 24 ?? ?? ?? ?? EB 16 44 89 E6 48 63 D6 48 8B 6C D0 70 C4 41 78 2E DA 0F 86 ?? ?? "
    "?? ?? 41 89 F4 48 8B 75 40";

const runtime::Sig S_START{"site_Ai_Update_VehicleDriver_SpeedWalkStart", WALK, 0x617589, runtime::Sig::addr, 0, 5, 0};
const runtime::Sig S_TEST{"site_Ai_Update_VehicleDriver_SpeedWalkTest", WALK, 0x6175a3, runtime::Sig::addr, 0, 31, 0};

constexpr char WALK_EXIT[] =
    "C5 82 59 84 24 00 01 00 00 C5 FA 58 FF 48 8B 94 24 98 00 00 00 4C 8B 64 24 68 C4 41 38 57 C0 C5 7A 10 A4 24 90 00 00 00 "
    "C5 FA 10 94 24 94 00 00 00";

const runtime::Sig S_JOIN{"site_Ai_Update_VehicleDriver_SpeedWalkJoin", WALK, 0x6175ae, runtime::Sig::addr, 0, 42, 0};
const runtime::Sig S_EXIT{"site_Ai_Update_VehicleDriver_SpeedWalkExit", WALK_EXIT, 0x6177b6};

constexpr uintptr_t JOIN_TO_EXIT = 0x208;
constexpr uintptr_t CAR_RECORD = 0x508;

safetyhook::MidHook h_start, h_test, h_end;
uintptr_t walk_exit = 0;
std::atomic<uint64_t> ended_in{~uint64_t(0)};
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

void line_end(safetyhook::Context &c)
{
    if (c.rbp)
        return;
    c.rip = walk_exit;
    const uint64_t now = runtime::session_serial();
    if (ended_in.exchange(now) != now)
        swofty::log("[ai] line end guard: car %llu has no next node on racing line %u; its speed walk ends there (logged once "
                    "per session)",
                    (unsigned long long)(c.r14 / CAR_RECORD), uint32_t(c.rsi));
}

bool arm(safetyhook::MidHook &slot, uintptr_t at, const char *what, safetyhook::MidHookFn fn)
{
    runtime::loader::Installed r = runtime::loader::install(slot, at, what, fn);
    if (!r)
        swofty::log("[ai] speed walk guard: %s: the hook failed: %s", what, r.error.c_str());
    return bool(r);
}

struct WalkSites {
    uintptr_t start = 0, test = 0;
};

WalkSites find_walk()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_AI_SPEED_WALK_GUARD", v)) {
        swofty::log("[ai] speed walk guard off (SWOFTY_AI_SPEED_WALK_GUARD=%s)", v);
        return {};
    }
    WalkSites at{runtime::find(S_START, "ai speed walk guard", "ai"), runtime::find(S_TEST, "ai speed walk guard", "ai")};
    if (!at.start || !at.test) {
        swofty::log("[ai] speed walk guard off: the walk is not found on this build");
        return {};
    }
    return at;
}

uintptr_t find_line_end()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_AI_LINE_END_GUARD", v)) {
        swofty::log("[ai] line end guard off (SWOFTY_AI_LINE_END_GUARD=%s)", v);
        return 0;
    }
    const uintptr_t join = runtime::find(S_JOIN, "ai line end guard", "ai");
    const uintptr_t exit = runtime::find(S_EXIT, "ai line end guard", "ai");
    if (!join || exit != join + JOIN_TO_EXIT) {
        swofty::log("[ai] line end guard off: the walk and its exit are not found on this build");
        return 0;
    }
    walk_exit = exit;
    return join;
}

void arm_walk(const WalkSites &at)
{
    if (!at.start)
        return;
    if (arm(h_start, at.start, S_START.what, walk_start) && arm(h_test, at.test, S_TEST.what, walk_test)) {
        swofty::log("[ai] speed walk guard armed: an AI speed walk that stops gaining speed ends instead of hanging the frame");
        return;
    }
    h_start = {};
    h_test = {};
    swofty::log("[ai] speed walk guard off: a hook failed, the ones placed are removed");
}

void arm_line_end(uintptr_t join)
{
    if (!join)
        return;
    runtime::loader::Installed r = runtime::loader::install(h_end, join, S_JOIN.what, line_end);
    if (!r) {
        swofty::log("[ai] line end guard off: the hook failed: %s", r.error.c_str());
        return;
    }
    swofty::log("[ai] line end guard armed: an AI speed walk that reaches a node with no next one for its line ends there");
}

void setup()
{
    const WalkSites walk = find_walk();
    const uintptr_t join = find_line_end();
    arm_walk(walk);
    arm_line_end(join);
}

}

SWOFTY_HOOK_GUARD(ai_speed_walk, "ai speed walk guard", setup)
