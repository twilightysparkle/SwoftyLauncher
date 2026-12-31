#pragma once
#include <chrono>
#include <cstdio>
#include <mutex>

// Durations of the phases of a boot or a load, one loader.log line each, all in the one format
//   [perf] step <milliseconds> ms: <name>
// with the milliseconds to one decimal and the name free text that never holds a newline, so field logs
// match ^\[perf\] step ([0-9]+\.[0-9]) ms: (.+)$ whatever the name. The line format is stable: tools read it.

namespace perf {

inline constexpr const char *STEP_LINE = "[perf] step %.1f ms: %s";

// An addon's SwoftyAddonInit that held up the boot for longer than SLOW_ADDON_INIT_MS, one more line beside its step
// line, so the launcher's known problems can name the addon:
//   [perf] slow addon init <milliseconds> ms: <addon id, or the dll when settings.json names no addon for it>
// matching ^\[perf\] slow addon init ([0-9]+) ms: (.+)$. Stable like STEP_LINE.
inline constexpr double SLOW_ADDON_INIT_MS = 1000.0;
inline constexpr const char *SLOW_ADDON_INIT_LINE = "[perf] slow addon init %.0f ms: %s";

// What a line about the game's start says came before it: the last timed step that finished, and the database edits,
// after which the game makes its first graphics device.
struct Ran {
    std::mutex lock;
    char name[96] = {};
    std::chrono::steady_clock::time_point at, edits;
};

inline Ran &ran_store()
{
    static Ran r;
    return r;
}

inline void ran(const char *name)
{
    Ran &r = ran_store();
    std::lock_guard<std::mutex> g(r.lock);
    std::snprintf(r.name, sizeof r.name, "%s", name);
    r.at = std::chrono::steady_clock::now();
}

// "<name>, <seconds> s before", or nothing when no step has finished. Never waits: its caller watches a game that may be
// frozen.
inline bool last_ran(char *out, size_t cap)
{
    Ran &r = ran_store();
    std::unique_lock<std::mutex> g(r.lock, std::try_to_lock);
    if (!g || !r.name[0])
        return false;
    std::snprintf(out, cap, "%s, %.1f s before", r.name,
                  std::chrono::duration<double>(std::chrono::steady_clock::now() - r.at).count());
    return true;
}

inline void database_edits_done()
{
    ran("gamedb load edits");
    Ran &r = ran_store();
    std::lock_guard<std::mutex> g(r.lock);
    r.edits = r.at;
}

// Seconds since the database edits, or a negative number before them.
inline double since_database_edits()
{
    Ran &r = ran_store();
    std::lock_guard<std::mutex> g(r.lock);
    if (r.edits == std::chrono::steady_clock::time_point{})
        return -1;
    return std::chrono::duration<double>(std::chrono::steady_clock::now() - r.edits).count();
}

class Stopwatch {
public:
    Stopwatch() : start_(std::chrono::steady_clock::now()), lap_(start_) {}

    double total_ms() const { return ms(start_, std::chrono::steady_clock::now()); }

    double lap_ms()
    {
        auto now = std::chrono::steady_clock::now();
        double out = ms(lap_, now);
        lap_ = now;
        return out;
    }

private:
    using Clock = std::chrono::steady_clock;
    static double ms(Clock::time_point a, Clock::time_point b)
    {
        return std::chrono::duration<double, std::milli>(b - a).count();
    }
    Clock::time_point start_, lap_;
};

}
