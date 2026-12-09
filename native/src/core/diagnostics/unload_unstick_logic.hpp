#pragma once

#include "core/diagnostics/session_loader_logic.hpp"

#include <cstdint>
#include <cstdio>

// Decision for the unload unstick (session_loader.cpp). A session unload that sits in Sess_Module_OnSessionUnloaded
// state 5 waits for every module of the loader's +0x200 list. Sessions with a track layer world can hold two world
// tasks of one name (extraWorld_track_layer_25 twice in four Steam hangs): both resolve to one world by name, the first
// stop consumes it and its callback clears that task's busy byte +0x88, the second finds no world, never gets a callback
// and keeps +0x88 at 1. The callback is only that byte store (0x14442f3b0: mov byte [rcx+0x88], 0; ret), so clearing the
// byte of such a task is the whole of what the missing callback would have done. A task qualifies only when it is busy,
// its module has no active and no stopping world, and another task of the same name is no longer busy.

namespace runtime::unload_unstick {

namespace sl = runtime::session_loader;

constexpr uint64_t kWaitMs = 10000;

struct Verdict {
    bool act = false;
    size_t count = 0;
    bool clear[sl::kMaxWorldTasks] = {};
};

inline bool duplicate_world_task(const sl::WorldSet &set, size_t i)
{
    const sl::WorldTask &t = set.task[i];
    if (!t.world_task || !t.fields_read || !t.name_read || !t.module_read || t.busy != 1)
        return false;
    if (!t.active.read || t.active.total != 0 || !t.stopping.read || t.stopping.total != 0)
        return false;
    for (size_t j = 0; j < set.got; j++) {
        const sl::WorldTask &o = set.task[j];
        if (j != i && o.world_task && o.fields_read && o.name_read && o.busy == 0 && sl::name_equal(o.name, t.name))
            return true;
    }
    return false;
}

inline Verdict decide(const sl::WorldSet &set, uint64_t waited_ms)
{
    Verdict v;
    if (waited_ms < kWaitMs || !set.read || set.got != set.total)
        return v;
    for (size_t i = 0; i < set.got; i++) {
        const sl::WorldTask &t = set.task[i];
        if (!t.world_task || !t.fields_read || t.busy == 0)
            continue;
        if (!duplicate_world_task(set, i))
            return Verdict{};
        v.clear[i] = true;
        v.count++;
    }
    v.act = v.count != 0;
    return v;
}

inline void line(const sl::WorldTask &t, uint64_t waited_ms, char *out, size_t cap)
{
    std::snprintf(out, cap,
                  "[unload] the session unload has waited %llu s on the world task \"%s\" (busy byte 1) whose world is gone "
                  "(0 active and 0 stopping worlds) while another task of that name has finished: cleared that busy byte, "
                  "what the world stop callback would have done, so the unload can finish",
                  (unsigned long long)(waited_ms / 1000), t.name);
}

}
