#include "core/guards/engine/phys_freed_body_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// Physics freed body guard (the start of a physics step's move jobs, F1_25.exe+0x4107ab0 on Steam build 26566308).
//
// A step hands the world's list of moving bodies (first at world +0x98, last at +0xa8, one of each per list, list number
// at +0xf8) to its workers, and each body in it is moved through the pointer to its centre of mass (body +0x378). Three
// reports (10616, 10748, 10841) end there: the first body of the list had been freed, so its memory was wiped and the
// pointer null, while a session was loading or unloading. What left the body in the list is not known.
//
// The hook runs right before the step copies the list's first body to the work queue. The only way there is through the
// world step (F1_25.exe+0x445d470), which holds the world's lock from before the first step of a frame to after the last.
// A body whose pointer is null is one the workers would fault on in this step; it is taken out, and the live bodies on
// either side of it are linked to each other. Any other list is left as it is.
//
// SWOFTY_PHYS_FREED_BODY_GUARD=0 turns it off.

namespace {

namespace fb = runtime::phys_freed_body;

const runtime::Sig S_QUEUE{
    "phys_step_queue_moving_bodies",
    "C5 FA 10 B6 F4 0C 00 00 48 63 86 F8 00 00 00 48 8B 84 C6 98 00 00 00 48 89 86 F0 00 00 00 83 7E 18 02 0F 82",
    0x4107c5a,
    runtime::Sig::addr,
    0,
    0,
    0};

constexpr uint64_t NO_SESSION = ~uint64_t(0);

safetyhook::MidHook h_queue;
std::atomic<uint64_t> taken{0}, taken_in{NO_SESSION}, foreign_in{NO_SESSION};

bool first_this_session(std::atomic<uint64_t> &noted)
{
    const uint64_t now = runtime::session_serial();
    return noted.exchange(now) != now;
}

void queue(safetyhook::Context &c)
{
    fb::Found f;
    if (fb::take_out(c.rsi, f)) {
        const uint64_t total = ++taken;
        if (first_this_session(taken_in))
            swofty::log("[physics] freed body guard: body 0x%llx was freed but still in the moving list of world 0x%llx; taken "
                        "out before the step moves it (list %u, next %u, first 0x%llx, last 0x%llx, %zu bodies before it and "
                        "%zu after it kept, pool word 0x%llx, session kind %d; %llu since load, logged once per session)",
                        (unsigned long long)f.body, (unsigned long long)c.rsi, f.list, f.next_list, (unsigned long long)f.first,
                        (unsigned long long)f.last, f.before, f.after, (unsigned long long)f.pool_word, runtime::session_kind(),
                        (unsigned long long)total);
    }
    if (f.foreign && first_this_session(foreign_in))
        swofty::log("[physics] freed body guard: body 0x%llx in the moving list of world 0x%llx names another world; left as it "
                    "is (logged once per session)",
                    (unsigned long long)f.foreign, (unsigned long long)c.rsi);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_QUEUE, "freed body guard", "physics");
    if (!at)
        swofty::log("[physics] freed body guard off: needs %s, which this build does not resolve", S_QUEUE.what);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[physics] freed body guard",
    .env = "SWOFTY_PHYS_FREED_BODY_GUARD",
    .site = site,
    .destination = queue,
    .hook = h_queue,
    .armed = "a freed body still in the list of moving bodies is taken out before the step moves it",
};

}

SWOFTY_MID_HOOK_GUARD(phys_freed_body, "physics freed body guard", spec)
