#include "core/guards/career/team_activity_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// My Team activity guard (re/bindings/career/site_Career_MyTeamActivities_EndBlockStay.json, F1_25.exe+0x2321f58 on
// Steam build 26566308; KB 0x142320358).
//
// Picking a team activity at Team HQ plays "stay" on every block of the activity calendar (markAllTilesToStay). The date
// column's end block, [column+0x148], is only built when something ends the window, such as a race weekend, and is not
// checked: on a career whose calendar has no race weekend left it is null and the game faults in Vm_Holder_SetCStr.
//
// The guard goes on past the two calls on the missing block. It puts no race date back.
//
// SWOFTY_TEAM_ACTIVITY_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ta = runtime::team_activity;

constexpr const char *SITE = "site_Career_MyTeamActivities_EndBlockStay";

uintptr_t site = 0;
std::atomic<bool> told{false};

void end_block(SwoftyContext *c)
{
    if (ta::skip_missing(*c, site) && !told.exchange(true))
        swofty::log("[career] team activity: the activity calendar has no end block, so its animation is skipped instead "
                    "of faulting. The career's calendar may have no race weekends left, which this does not repair (see "
                    "the [career] race dates line)");
}

class TeamActivityGuard : public guards::SiteGuard {
public:
    using guards::SiteGuard::SiteGuard;

private:
    bool admit() override
    {
        uint8_t code[ta::CODE_BYTES];
        if (mem::read(site, code) && ta::code_is_read(code))
            return true;
        swofty::log("[career] team activity guard off: %s is not the code it reads", SITE);
        return false;
    }
};

TeamActivityGuard guard{guards::CoreSetId::team_activity,
                        {
                            .set = "swofty_core.dll (team activity guard)",
                            .name = "[career] team activity guard",
                            .env = "SWOFTY_TEAM_ACTIVITY_GUARD",
                            .keeps = {{SITE, &site}},
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&end_block, nullptr}},
                            .armed = "picking a team activity on a calendar without its end block skips the block instead "
                                     "of faulting",
                        }};

}
