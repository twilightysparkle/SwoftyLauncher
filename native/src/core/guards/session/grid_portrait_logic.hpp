#pragma once

#include "core/diagnostics/session_load_logic.hpp"

// When the grid portrait timeout (grid_portrait_guard.cpp) acts. A session load queues one driver portrait per entrant
// into the loader's +0x168 list and Sess_Loader_Update sets +0x118 only once every one reports 2. A portrait whose task
// never leaves an early state holds the loading screen for good. When those portraits have been the only thing the load
// waits for, with the same ids outstanding, for kWaitMs, their ids are released through the game's own release (the
// call the loader makes for every id when the load ends) and taken out of the list; the game then finishes the load.
//
// Release on an unfinished portrait (row release 0x142e2edd0): it sets the task's cancel byte, clears the row's
// completion callback and sets the row state to 3; the task is not freed there.
//
// To force the case in game: SWOFTY_GRID_PORTRAIT_TEST=hold keeps the last portrait of a load reporting 1 until the
// guard releases it (the finished-task path); =early releases one portrait while its task is still running, without
// waiting (the cancel path). Each does it once per load. Enter a career practice session with either, expect one
// "[load] grid portrait" line, the session to start, and a second session load after it to work.

namespace runtime::grid_portraits {

namespace sl = runtime::session_loader;

constexpr uint64_t kWaitMs = 30000;
constexpr uint64_t kPollMs = 500;
constexpr uint64_t kGapMs = 5000;
constexpr uint64_t kEntrantsBegin = 0x128;
constexpr uint64_t kEntrantsEnd = 0x130;
constexpr uint64_t kEntrantStride = 0x88;
constexpr uint64_t kEntrantDriver = 0x50;
constexpr uint64_t kRowTask = 0x40;
constexpr uint64_t kTaskStateByte = 0xa0;
constexpr uint8_t kTaskComplete = 9;

inline const char *task_state_name(uint8_t s)
{
    static const char *const N[11] = {"Init",      "InitDelay",          "WaitingOnFrontendScene",
                                      "SettingUp", "PreloadingTextures", "AwaitingMultiSubMaterials",
                                      "Streaming", "BeginRendering",     "Rendering",
                                      "Complete",  "Cancelled"};
    return s < 11 ? N[s] : "unknown";
}

// Every other thing Sess_Loader_Update waits for holds, every id's state was read, and at least one is not ready.
inline bool only_portraits(const sl::LoadWait &w)
{
    return w.read && w.state == 1 && w.cutscene == 2 && w.g24 == 2 && w.subtasks == 2 && w.spawn_made &&
           (w.assets == 2 || w.g108 == 3) && w.g0c == 2 && w.g14 == 2 && w.g18 == 2 && w.g10c && !w.g110 && !w.g114 &&
           !w.thumbs_done && w.grid.read && w.grid.waiting && !w.grid.unknown && w.grid.got == w.grid.total &&
           w.grid.shown == w.grid.total;
}

struct Watch {
    uint64_t loader = 0, load = 0, since = 0, last = 0;
    bool fired = false;
    size_t n = 0;
    uint32_t id[sl::kShownIds] = {};
};

inline void follow(Watch &s, uint64_t loader, uint64_t load)
{
    if (s.loader != loader || s.load != load)
        s = Watch{loader, load};
}

// True once per load, when the same ids have been the only wait for kWaitMs; waited is how long.
inline bool due(Watch &s, const sl::LoadWait &w, uint64_t now, uint64_t &waited)
{
    waited = 0;
    if (s.fired)
        return false;
    if (!only_portraits(w)) {
        s.since = 0;
        return false;
    }
    size_t n = 0;
    bool same = true;
    for (size_t i = 0; i < w.grid.shown; i++) {
        if (w.grid.id[i].ready())
            continue;
        same = same && n < s.n && s.id[n] == w.grid.id[i].id;
        s.id[n++] = w.grid.id[i].id;
    }
    same = same && n == s.n;
    s.n = n;
    if (!s.since || !same || now - s.last > kGapMs)
        s.since = now;
    s.last = now;
    waited = now - s.since;
    if (waited < kWaitMs)
        return false;
    s.fired = true;
    return true;
}

// The list without the ids at the positions drop marks, in order; returns how many stay.
inline size_t compact(const sl::IdList &l, const bool (&drop)[sl::kShownIds], uint32_t (&keep)[sl::kShownIds])
{
    size_t n = 0;
    for (size_t i = 0; i < l.shown; i++)
        if (!drop[i])
            keep[n++] = l.id[i].id;
    return n;
}

}
