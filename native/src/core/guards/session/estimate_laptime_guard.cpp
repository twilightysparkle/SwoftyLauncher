#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/estimate_laptime_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <vector>

// Estimate lap time guard (re/db/functions.tsv Sess_VirtualSession_EstimateLapTime).
//
// The virtual session (the game's simulation of the cars that are not driven, used by the red flag unlap
// simulation, the qualifying pace debug and the race finish) estimates a lap time for a vehicle in
// Sess_VirtualSession_EstimateLapTime. After it has filled the compound query for the car's tyre set it takes the
// vehicle's tyre object out of the vector at [[session + 0xa0] + 0x28], indexed by vehicle, and passes it to
// 0x142e80ce0, the compound query, which reads the table at object + 0x10 with no check. A vehicle without a tyre
// object, such as a car that has just been retired from the player's race, hands it a null object and the query
// faults reading 0x10 at F1_25.exe+0x2e80ce0 (rcx=0, rax=compound index, rbx=vehicle).
//
// site_Sess_VirtualSession_EstimateTyreQuery is the lea rdx before that call; both the compound table path and the
// fall through land on it with rcx holding the tyre object. When rcx is 0 the guard continues at
// site_Sess_VirtualSession_EstimateTail, the function's own return for a session that does not estimate: the lap
// time passed in is returned unchanged. A vehicle with a tyre object runs the game's code unchanged.
//
// The virtual session keeps 200 laps of history per vehicle, and two places use a lap number with no check:
//
// Sess_RedFlag_SimulateUnlapLaps gives the lapped cars their laps back while a red flag is suspended. It simulates
// (the lap the race was suspended on - the car's lap + 2) laps, in a loop that ends when its counter equals that number.
// A car three or more laps past the suspension lap makes it negative: the loop runs past the lap history until it leaves
// the heap, ACCESS_VIOLATION at F1_25.exe+0x2f6e14d (+0xa8 past rbx). It takes a car that kept racing under the red flag,
// such as a guest's in a room whose game never suspended, and the host unlapping it once the guest leaves. At
// site_Sess_RedFlag_UnlapLapCount rbp holds the number: a negative one becomes 0, the game's own count for a car with
// nothing to simulate, and one above the history becomes the history's length. The hook writes rbp, so the site has to lie
// in Sess_RedFlag_SimulateUnlapLaps, or this part stays off.
//
// site_Sess_VirtualSession_SimulateLapEntry is the first instruction of the function that simulates one lap, with the
// lap's index in r8d. All its callers, the red flag loop, the race finish and the qualifying steps, go through it. An
// index past the history becomes -1, which the game itself passes for a lap with no recorded times.
//
// SWOFTY_ESTIMATE_LAPTIME_GUARD=0 turns all of it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (estimate lap time guard)";
constexpr const char *QUERY = "site_Sess_VirtualSession_EstimateTyreQuery";
constexpr const char *TAIL = "site_Sess_VirtualSession_EstimateTail";
constexpr const char *LAPS_MIXIN = "swofty_core.dll (virtual session lap guard)";
constexpr const char *UNLAP_COUNT = "site_Sess_RedFlag_UnlapLapCount";
constexpr const char *UNLAP_LAPS = "Sess_RedFlag_SimulateUnlapLaps";
constexpr const char *LAP_ENTRY = "site_Sess_VirtualSession_SimulateLapEntry";

namespace el = runtime::estimate_laptime;
namespace guards = swofty_core::guards;

uintptr_t estimate_tail = 0;
guards::LogFirst<el::LOG_FIRST> skipped{"skips"};
guards::LogFirst<el::LOG_FIRST> counts{"counts"};
guards::LogFirst<el::LOG_FIRST> laps{"laps"};

void tyre_query(SwoftyContext *c)
{
    if (!el::tyre_ctx_missing(c->rcx))
        return;
    c->rip = estimate_tail;
    auto line = skipped.note();
    if (!line)
        return;
    swofty::log(
        "[session] a virtual session lap estimate has no tyre object for vehicle %u, so it returns the lap time unchanged%s",
        (unsigned)(c->rbx & 0xff), line.tail);
}

void unlap_count(SwoftyContext *c)
{
    int32_t count = (int32_t)c->rbp;
    int32_t kept = el::unlap_count(count);
    if (kept == count)
        return;
    c->rbp = (uint64_t)kept;
    auto line = counts.note();
    if (!line)
        return;
    swofty::log("[session] a red flag asks for %d laps to unlap a car, so %d are simulated%s", (int)count, (int)kept, line.tail);
}

void lap_entry(SwoftyContext *c)
{
    int32_t lap = (int32_t)c->r8;
    int32_t kept = el::history_lap(lap);
    if (kept == lap)
        return;
    c->r8 = (uint32_t)kept;
    auto line = laps.note();
    if (!line)
        return;
    swofty::log("[session] a virtual session simulates lap index %d, past its lap history, so it uses no recorded lap%s",
                (int)lap, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::estimate_laptime,
                        {
                            .set = MIXIN,
                            .name = "[session] estimate lap time guard",
                            .env = "SWOFTY_ESTIMATE_LAPTIME_GUARD",
                            .keeps = {{TAIL, &estimate_tail}},
                            .needs = {QUERY, TAIL},
                            .mixins = {{QUERY, SWOFTY_MIXIN_SITE, 100, (void *)&tyre_query, nullptr}},
                            .armed = "a lap estimate without a tyre object returns the lap time unchanged",
                            .parts = {{
                                .set = LAPS_MIXIN,
                                .name = "[session] virtual session lap guard",
                                .needs = {UNLAP_COUNT, UNLAP_LAPS, LAP_ENTRY},
                                .within = {{UNLAP_COUNT, UNLAP_LAPS}},
                                .mixins = {{UNLAP_COUNT, SWOFTY_MIXIN_SITE, 100, (void *)&unlap_count, nullptr},
                                           {LAP_ENTRY, SWOFTY_MIXIN_SITE, 100, (void *)&lap_entry, nullptr}},
                                .armed = "a lap number outside the lap history is not simulated from it",
                            }},
                        }};

}
