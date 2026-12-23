#include "core/guards/engine/slow_load_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/stage.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdint>

// Slow load guard (re/bindings/game/site_Game_Startup_JobsBegin.json and site_Game_Startup_JobsEnd.json,
// re/bindings/core/site_Ne_JobSignal_SecondWait.json, site_Ne_JobSignal_LateFinish.json and
// site_Ne_FatalAbort_Entry.json).
//
// Game_Startup_InitSequence (Steam 26566308 0x1443c2b30) runs the startup steps on one thread, and several of them
// wait for a job in Ne_JobSignal_WaitWithTimeout (0x143ac26d0), which gives the job 15 s: createUpdateModulesJob,
// createRenderModulesJob, createSingleThreadedUpdateModulesJob, StartupModuleJob and PostConnectModuleJob among them.
// Past the limit the function logs "The signal timed out", waits again without a limit, throws that wait's result
// away and returns 0x3c, and the startup sequence ends the process for it (F1_25.exe+0x391a834 <- +0x43c2e23 or
// +0x43c2ea2 <- +0x43e30c1). On a slow or busy PC the job does finish, so the game closes for a load that succeeded.
//
// While the startup sequence runs, a second wait of its thread is given a limit (TOTAL_MS in all), and one that
// reports the job done returns 0 through the same exit as a wait in time. One that runs out calls the game's own
// abort: returning 0x3c is not enough, because not every caller of the wait tests it, and the game never goes on past
// an unfinished job. Without the limit the game sits without a window for as long as the job hangs. Both wait hooks
// are on the timeout path only. Waits of other threads and waits outside the startup sequence are untouched.
//
// The sequence begins before the window stage, so the guard only covers a start on which swofty_core loads at the early
// stage; loaded later, or with the window already there, it stays off and says so.
//
// SWOFTY_SLOW_LOAD_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace sl = runtime::slow_load;

constexpr const char *MIXIN = "swofty_core.dll (slow load guard)";
constexpr const char *BEGIN = "site_Game_Startup_JobsBegin";
constexpr const char *END = "site_Game_Startup_JobsEnd";
constexpr const char *SECOND = "site_Ne_JobSignal_SecondWait";
constexpr const char *LATE = "site_Ne_JobSignal_LateFinish";
constexpr const char *ABORT = "site_Ne_FatalAbort_Entry";
// From the wait function's stack pointer to its return address: 0xa48 of frame and 8 saved registers.
constexpr uintptr_t RETURN_SLOT = 0xa88;
// SecondWait covers mov rcx,r12 and mov edx,-1 ahead of the call; LateFinish covers mov ebx,0x3c.
constexpr uintptr_t SECOND_SPAN = 8;
constexpr uintptr_t LATE_SPAN = 5;

sl::StartupWaits waits;
uintptr_t second_at, late_at, abort_at;

void startup_begins(SwoftyContext *) { waits.begin(GetCurrentThreadId()); }

void startup_ends(SwoftyContext *) { waits.end(GetCurrentThreadId()); }

void second_wait(SwoftyContext *c)
{
    auto limit = waits.second_wait(GetCurrentThreadId(), GetTickCount64());
    if (!limit)
        return;
    c->rcx = c->r12;
    c->rdx = *limit;
    c->rip = second_at + SECOND_SPAN;
}

void late_finish(SwoftyContext *c)
{
    auto took = waits.second_wait_over(GetCurrentThreadId(), GetTickCount64());
    if (!took)
        return;
    uintptr_t from = *reinterpret_cast<const uintptr_t *>(c->rsp + RETURN_SLOT);
    auto at = static_cast<unsigned long long>(from - reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr)));
    auto waited = static_cast<unsigned long long>(sl::LIMIT_MS + *took);
    if (static_cast<uint32_t>(c->rax) != sl::JOB_DONE) {
        swofty::log("[boot] slow load guard: the startup job waited on at F1_25.exe+0x%llx had not finished after %llu ms; "
                    "ending the game with its own abort",
                    at, waited);
        reinterpret_cast<void (*)()>(abort_at)();
        return;
    }
    c->rbx = sl::JOB_DONE;
    c->rip = late_at + LATE_SPAN;
    swofty::log("[boot] slow load guard: the startup job waited on at F1_25.exe+0x%llx finished after %llu ms, past the "
                "game's 15 s limit; the load goes on instead of closing",
                at, waited);
}

class SlowLoadGuard final : public guards::SiteGuard {
public:
    using guards::SiteGuard::SiteGuard;

private:
    bool admit() override
    {
        if (runtime::load_stage() == "early" && !runtime::window_reached())
            return true;
        swofty::log("[boot] slow load guard off: swofty_core loaded after the game's startup sequence had begun (no early "
                    "stage), so a slow startup job can still close this start");
        return false;
    }
};

SlowLoadGuard guard{
    guards::CoreSetId::slow_load,
    {
        .set = MIXIN,
        .name = "[boot] slow load guard",
        .env = "SWOFTY_SLOW_LOAD_GUARD",
        .keeps = {{SECOND, &second_at}, {LATE, &late_at}, {ABORT, &abort_at}},
        .needs = {BEGIN, END, SECOND, LATE, ABORT},
        .mixins = {{BEGIN, SWOFTY_MIXIN_SITE, 100, (void *)&startup_begins, nullptr},
                   {END, SWOFTY_MIXIN_SITE, 100, (void *)&startup_ends, nullptr},
                   {SECOND, SWOFTY_MIXIN_SITE, 100, (void *)&second_wait, nullptr},
                   {LATE, SWOFTY_MIXIN_SITE, 100, (void *)&late_finish, nullptr}},
        .armed = "a startup job that finishes after the game's 15 s limit, within 6 minutes in all, no longer closes the "
                 "game (createUpdateModulesJob, createRenderModulesJob, createSingleThreadedUpdateModulesJob, "
                 "StartupModuleJob, PostConnectModuleJob and every other job wait of the startup sequence)",
    }};

}
