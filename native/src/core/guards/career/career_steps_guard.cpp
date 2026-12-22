#include "core/career/wizard_state.hpp"
#include "core/guards/career/career_steps_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>

// Career setup steps guard (re/bindings/career/site_Career_SetupStepRow.json).
//
// The career setup screen lists the steps chosen so far. Career_MyTeamEntryPoints_RefreshRows (F1_25.exe+0x1a2d420 on
// Steam build 26566308) walks the wizard's option bytes ([[vm+0x2d8]+0x100..+0x108)) and gives every option that has a
// label the next 0xa0-byte row of [vm+0x2b8..+0x2c0), without comparing the row index (r12) with the number of rows.
// An add-on's Back handler that lets the list grow gives it more steps than the screen has rows (8 for 7 in the crash
// this was written for): the game reads the next heap block as a row and calls through it, ACCESS_VIOLATION under
// F1_25.exe+0x1a2d4ee.
//
// At the first instruction that uses the row, a row index at or past the screen's own row count goes where the game
// sends an option with no label: the step's strings are released and the next step is taken. The row index stays at the
// count, so the code after the loop, which does compare it, has no rows left to fill. That address is read from the
// game's own je in front of the site and checked by its bytes.
//
// The warning names the career, the steps and the rows, once per setup. SWOFTY_CAREER_STEPS_GUARD=0 turns it off.

namespace {

namespace cs = runtime::career_steps;
namespace mem = swofty::mem;

constexpr const char *SITE = "site_Career_SetupStepRow";
constexpr uintptr_t VM_ROWS = 0x2b8;
constexpr uintptr_t VM_STEP_WIZARD = 0x2d8;

uintptr_t next_step_at = 0;
std::mutex lock;
cs::Setups setups;
safetyhook::MidHook h_row;

void warn(uintptr_t wizard, const uintptr_t (&steps)[2], uint64_t rows)
{
    const uint64_t count = steps[1] > steps[0] ? steps[1] - steps[0] : 0;
    uint8_t shown[cs::STEPS_SHOWN] = {};
    const size_t n = size_t(std::min<uint64_t>(count, sizeof shown));
    const bool read = n && mem::readable(steps[0], n);
    if (read)
        std::memcpy(shown, reinterpret_cast<const void *>(steps[0]), n);
    std::string group = career::wizard::wizard_group(reinterpret_cast<const void *>(wizard));
    swofty::log("[career] setup steps: the list of chosen steps of career setup \"%s\" has %llu steps (%s) and the screen "
                "has %llu rows; the steps past the last row are not shown",
                group.empty() ? "unknown" : group.c_str(), (unsigned long long)count,
                read ? cs::hex(shown, size_t(count)).c_str() : "unread", (unsigned long long)rows);
}

void step_row(safetyhook::Context &c)
{
    uintptr_t rows[2] = {}, steps[2] = {}, wizard = 0;
    if (!mem::read(c.rsi + VM_ROWS, rows))
        return;
    if (mem::read(c.rsi + VM_STEP_WIZARD, wizard) && wizard)
        mem::read(wizard + career::wizard::OPTIONS, steps);
    const bool past = cs::past(c.r12, rows[0], rows[1]);
    bool say = false;
    {
        std::lock_guard<std::mutex> held(lock);
        setups.filling(wizard, c.r12, steps[1] > steps[0] ? steps[1] - steps[0] : 0);
        say = past && setups.warn();
    }
    if (!past)
        return;
    c.rip = next_step_at;
    if (say)
        warn(wizard, steps, cs::rows(rows[0], rows[1]));
}

uintptr_t site()
{
    uintptr_t at = swofty::api->resolve(SITE);
    if (!at) {
        swofty::log("[career] setup steps guard off: needs %s, which this build does not resolve", SITE);
        return 0;
    }
    uint8_t branch[cs::BRANCH_BYTES] = {}, next[sizeof cs::NEXT_STEP] = {};
    uintptr_t target = mem::read(at - sizeof branch, branch) ? cs::branch_target(branch, at) : 0;
    if (!target || !mem::read(target, next) || std::memcmp(next, cs::NEXT_STEP, sizeof next) != 0) {
        swofty::log("[career] setup steps guard off: the code for a step with no label is not where %s was proven to have it",
                    SITE);
        return 0;
    }
    next_step_at = target;
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[career] setup steps guard",
    .env = "SWOFTY_CAREER_STEPS_GUARD",
    .site = site,
    .destination = step_row,
    .hook = h_row,
    .armed = "a career setup with more steps than its screen has rows leaves the rest out instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(career_steps, "career setup steps guard", spec)
