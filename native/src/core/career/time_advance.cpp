#include "core/career/time_advance_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdio>
#include <cstring>
#include <mutex>

// The stopped time advance log (time_advance_logic.hpp), solo and co-op. It only reads: the flow and screen feeds the
// core already has, the career clock and the room. The game's ready state for either player and the day the advance
// is heading for have no known address, so the line leaves them out.

namespace {

namespace ta = runtime::time_advance;

std::mutex lock;
ta::Watch watch;
char screen_name[96];
char flow_name[96];

bool off()
{
    static const bool is = [] {
        char v[4] = {};
        bool set = GetEnvironmentVariableA("SWOFTY_TIME_ADVANCE_LOG", v, sizeof v) == 1 && v[0] == '0';
        if (set)
            swofty::log("[career] time advance log off (SWOFTY_TIME_ADVANCE_LOG=0)");
        return set;
    }();
    return is;
}

}

namespace runtime {

void time_advance_flow(uint32_t to, const char *name)
{
    if (!name || off())
        return;
    std::lock_guard<std::mutex> g(lock);
    std::snprintf(flow_name, sizeof flow_name, "%s", name);
    if (!std::strcmp(name, "StateTeamHQTimeAdvance"))
        watch.flow(to != 0, GetTickCount64());
}

void time_advance_screen(const char *name)
{
    if (!name)
        return;
    std::lock_guard<std::mutex> g(lock);
    std::snprintf(screen_name, sizeof screen_name, "%s", name);
}

void time_advance_tick()
{
    const uint64_t now = GetTickCount64();
    {
        std::lock_guard<std::mutex> g(lock);
        if (!watch.due(now))
            return;
    }
    unsigned day = 0;
    const bool read = hub_calendar_day(day);
    ta::Due d;
    char screen[sizeof screen_name], flow[sizeof flow_name];
    {
        std::lock_guard<std::mutex> g(lock);
        d = watch.poll(now, read, day);
        std::memcpy(screen, screen_name, sizeof screen);
        std::memcpy(flow, flow_name, sizeof flow);
    }
    if (!d.report)
        return;
    const char *coop = !online_career_in_room() ? "no" : online_career_guest() ? "yes (guest)" : "yes (host)";
    char text[512];
    ta::line(d, screen, flow, coop, text, sizeof text);
    swofty::log("%s", text);
}

}
