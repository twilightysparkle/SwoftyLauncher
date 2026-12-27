#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/engine/ffb_reset_logic.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// Force feedback reset guard (re/bindings/core/site_Ne_InputDeviceDirectInput_ResetResult.json and
// site_Ne_InputDeviceDirectInput_ResetEnd.json).
//
// When an effect update fails, the game asks for a rebuild of the wheel's effects, and
// Ne_InputDeviceDirectInput_ResetForceFeedback does it at the next tick that is at least 501 ms after the last one: it
// releases the effects, sends the device a reset, turns its actuators on, acquires it and creates the effects again. It
// only logs what the reset answered. In three crash reports, each from a PC with a MOZA wheel, creating the first
// effect ended the game inside Windows' force feedback driver (pid.dll+0x35c6), which was handed effect number 0
// although it counts from 1. One of three codes for a device that is not there was left on the stack each time. That
// it is the reset's answer is inferred from the place it lies in; why the wheel stopped answering is not known.
//
// The game makes a wheel's first effects here too, and a driver may answer this way every time and still make effects.
// So the guard acts only on a wheel that took a reset earlier in the run; until then the game goes on as it would
// alone, with a log line. In all three reports the same effect set had been through this function before, 12 s, 174 s
// and 332 s earlier, but what the reset answered then is not known.
//
// For these three answers the guard goes on at the function's own end, past the store that takes the request back. The
// effects are released and their pointers null by then, which the game's update, start, stop and release all test, so
// it runs on without force feedback and tries again. A dead wheel can hold the input thread for seconds at each try, so
// the tries get further apart (PAUSES_MS): while one waits, the function is not entered. Every other answer runs the
// game's code unchanged.
//
// Not covered: a wheel that never took a reset in this run, or none since it was connected again (the game gives it a
// new device object), and one that stops answering between the reset and the first effect. A driver that takes one
// reset, then answers one of the three codes every time and still makes effects would lose force feedback. The lines
// name what Acquire answered as well, to find out whether it tells a dead wheel from such a driver.
//
// SWOFTY_FFB_RESET_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace fr = runtime::ffb_reset;

constexpr const char *MIXIN = "swofty_core.dll (force feedback reset guard)";
constexpr const char *RESET = "Ne_InputDeviceDirectInput_ResetForceFeedback";
constexpr const char *RESULT = "site_Ne_InputDeviceDirectInput_ResetResult";
constexpr const char *END = "site_Ne_InputDeviceDirectInput_ResetEnd";
constexpr size_t EFFECTS_WHEEL = 0x1e0;

using Reset = void(void *);
Reset *orig_reset = nullptr;
uintptr_t reset_end = 0;
fr::Wheels wheels;
guards::LogFirst<fr::LOG_FIRST> skipped{"failed resets"};
guards::LogFirst<fr::LOG_FIRST> answered{"answers"};
guards::LogFirst<fr::LOG_FIRST> passed{"resets"};

const void *wheel_of(const void *effects)
{
    return *reinterpret_cast<const void *const *>(static_cast<const char *>(effects) + EFFECTS_WHEEL);
}

void reset(void *effects)
{
    if (!wheels.waiting(effects, wheel_of(effects), GetTickCount64()))
        orig_reset(effects);
}

void reset_result(SwoftyContext *c)
{
    auto *effects = reinterpret_cast<const void *>(c->rsi);
    auto *wheel = reinterpret_cast<const void *>(c->rbx);
    auto result = static_cast<uint32_t>(c->rdi);
    auto acquire = static_cast<uint32_t>(c->rax);
    if (!fr::wheel_gone(result)) {
        uint32_t failed = wheels.answered(effects, wheel, result);
        if (!failed)
            return;
        if (auto line = answered.note())
            swofty::log("[ffb] the wheel answered the force feedback reset with 0x%08x after %u failed tries (acquire 0x%08x), "
                        "so the game makes its effects again%s",
                        result, failed, acquire, line.tail);
        return;
    }
    uint32_t failed = wheels.failed(effects, wheel, GetTickCount64());
    if (!failed) {
        if (auto line = passed.note())
            swofty::log("[ffb] the force feedback reset failed (0x%08x, acquire 0x%08x) on a wheel that took none before, so "
                        "the game goes on as it would alone%s",
                        result, acquire, line.tail);
        return;
    }
    c->rip = reset_end;
    if (failed != 1)
        return;
    if (auto line = skipped.note())
        swofty::log("[ffb] the wheel did not answer the force feedback reset (0x%08x, acquire 0x%08x), so the game makes no "
                    "effects for it and tries again later%s",
                    result, acquire, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::ffb_reset,
                        {
                            .set = MIXIN,
                            .name = "[ffb] reset guard",
                            .env = "SWOFTY_FFB_RESET_GUARD",
                            .keeps = {{END, &reset_end}},
                            .needs = {RESET, RESULT, END},
                            .mixins = {{RESET, SWOFTY_MIXIN_WRAP, 100, (void *)&reset, (void **)&orig_reset},
                                       {RESULT, SWOFTY_MIXIN_SITE, 100, (void *)&reset_result, nullptr}},
                            .armed = "a wheel that stops answering the force feedback reset gets no effects until it "
                                     "answers again, instead of ending the game",
                        }};

}
