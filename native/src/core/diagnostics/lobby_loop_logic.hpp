#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

// A room lobby whose scenario flips back and forth resends the season document and makes its front end drivers again
// each time, until ACTOR_MISC_POOL is full (a report of 2026-12-31). This decides when the flips and the pool's level
// are logged; lobby_loop.cpp reads them.

namespace runtime::lobby_loop {

constexpr uint64_t WINDOW_MS = 10000;
// Returns to the value before the last (A, B, A) in a window. Switching an option back and forth by hand at 0.2 s a
// press makes 50; the reported guest's loop made about 70, its host's over a thousand.
constexpr size_t FLIPS = 55;
constexpr int REPORTS = 3;
constexpr int CLIENT_ROLE = 2;

struct Flips {
    int current = -1, previous = -1;
    std::vector<uint64_t> recent;
    uint64_t changes = 0, loop_changes = 0, loop_since = 0, last_change = 0, last_report = 0;
    int reports = 0;
    bool looping = false, stop_said = false;

    bool change(uint8_t value, uint64_t now)
    {
        if (current < 0 || current == value) {
            current = value;
            return false;
        }
        const bool back = value == previous;
        previous = current;
        current = value;
        ++changes;
        if (!back)
            return true;
        last_change = now;
        size_t old = 0;
        while (old < recent.size() && now - recent[old] >= WINDOW_MS)
            ++old;
        recent.erase(recent.begin(), recent.begin() + long(old));
        if (recent.size() > FLIPS)
            recent.erase(recent.begin());
        recent.push_back(now);
        if (looping)
            ++loop_changes;
        return true;
    }

    // True when the change just noted is to be reported: more than FLIPS returns in the window, at most REPORTS
    // times a lobby and a window apart.
    bool due(uint64_t now)
    {
        if (recent.size() <= FLIPS || reports >= REPORTS || (reports && now - last_report < WINDOW_MS))
            return false;
        if (!looping) {
            looping = true;
            loop_since = recent.front();
            loop_changes = recent.size();
        }
        ++reports;
        last_report = now;
        return true;
    }

    // True once a lobby, when a reported loop has had no return for a window, or when `left` says the lobby is over.
    bool stopped(uint64_t now, bool left = false)
    {
        if (!looping || stop_said || (!left && now - last_change < WINDOW_MS))
            return false;
        stop_said = true;
        return true;
    }
};

inline const char *role_name(int role) { return role == CLIENT_ROLE ? "guest" : "host or offline"; }

// The window is kept to FLIPS + 1 returns: a report says "more than".
inline std::string flips_line(const Flips &f, int role, const std::string &to_current, const std::string &to_previous)
{
    char head[220];
    snprintf(head, sizeof head,
             "[lobby] scenario flips: %d <-> %d, more than %zu flips back in %llu s (%llu changes in this lobby), role %s",
             f.previous, f.current, FLIPS, (unsigned long long)(WINDOW_MS / 1000), (unsigned long long)f.changes,
             role_name(role));
    return std::string(head) + "; to " + std::to_string(f.current) + " from " + to_current + "; to " +
           std::to_string(f.previous) + " from " + to_previous;
}

inline std::string stopped_line(const Flips &f, bool left)
{
    char line[200];
    snprintf(line, sizeof line, "[lobby] scenario flips %s: %llu flips back in %llu s, last scenario %d",
             left ? "ended with the lobby" : "stopped", (unsigned long long)f.loop_changes,
             (unsigned long long)((f.last_change - f.loop_since) / 1000), f.current);
    return line;
}

// The next of the 50 and 75 per cent lines that is due, or 0.
struct Level {
    int said = 0;

    int due(uint64_t allocated, uint64_t size)
    {
        if (!size)
            return 0;
        const uint64_t percent = allocated * 100 / size;
        for (int step : {50, 75})
            if (said < step && percent >= uint64_t(step))
                return said = step;
        return 0;
    }
};

inline std::string level_line(int step, uint64_t allocated, uint64_t size, uint64_t drivers, bool drivers_read, uint64_t changes)
{
    char line[240];
    std::string made = drivers_read ? std::to_string(drivers) : std::string("an unknown number of");
    snprintf(line, sizeof line,
             "[lobby] ACTOR_MISC_POOL %d%%: %llu of %llu MiB allocated; %s front end driver spawn(s) and %llu scenario "
             "change(s) in this lobby",
             step, (unsigned long long)(allocated >> 20), (unsigned long long)(size >> 20), made.c_str(),
             (unsigned long long)changes);
    return line;
}

}
