#pragma once

#include "core/diagnostics/session_loader_logic.hpp"

#include <algorithm>

// What a session load waits for, for the load-stall report (session_loader.cpp). StateLoadSession's update (slot 9 of
// vt_Sess_LoadSession) holds the state until its minimum time has passed and its ready flag (+0xdf4) is set, and reads
// the session loader at [[state+0xc88]+0x1d0]. The loader's tick in state 1 is Sess_Loader_Update, which sets +0x8 to 2
// only when every one of these holds: +0xc, +0x14, +0x18, +0x1c, +0x20 and +0x24 are 2, +0x10 is 2 (or +0x108 is 3),
// the bytes +0x10c and +0x118 are set, +0x110 and +0x114 are 0, and every sub-task in [+0x1d8,+0x1e0) (stride 16,
// object at +8) answers vcall +0x28. On the way it needs:
//   +0x1c 1 -> 2   every module in [+0x200,+0x208) answers vcall +0x28
//   +0x20 -> 2     cutscene prep done (Game_CutsceneManager_IsPreparingScenes, then WaitTextureStreaming; step +0x21c)
//   +0x119 = 1     the vehicle spawning sub-task (+0x1f0) is created, once every u32 id in [+0x1a8,+0x1b0) reports 2
//   +0x118 = 1     once +0x119 is set and every u32 id in [+0x168,+0x170) reports 2
// The ids are asked of the id system at +0xc0 (lookup()). Nothing here calls into the game.
//
// The fields were read off Sess_Loader_Update on the KB build, Steam 1.0.145, EA App and EA App 1.0.145, where the
// function is equal over all 541 instructions, and the state's +0xc88, +0x1d0 and +0xdf4 off the same four exes.

namespace runtime::session_loader {

constexpr uint64_t kLoad0c = 0xc;
constexpr uint64_t kLoad14 = 0x14;
constexpr uint64_t kLoad18 = 0x18;
constexpr uint64_t kLoadCutscene = 0x20;
constexpr uint64_t kLoad24 = 0x24;
constexpr uint64_t kLoad108 = 0x108;
constexpr uint64_t kLoad10c = 0x10c;
constexpr uint64_t kLoad110 = 0x110;
constexpr uint64_t kLoad114 = 0x114;
constexpr uint64_t kLoadThumbsDone = 0x118;
constexpr uint64_t kLoadSpawnMade = 0x119;
constexpr uint64_t kLoadCutsceneOn = 0x11b;
constexpr uint64_t kLoadGridBegin = 0x168;
constexpr uint64_t kLoadGridEnd = 0x170;
constexpr uint64_t kLoadSpawnBegin = 0x1a8;
constexpr uint64_t kLoadSpawnEnd = 0x1b0;
constexpr uint64_t kLoadCutsceneStep = 0x21c;
constexpr uint64_t kModuleLoadReady = 0x28;

constexpr uint64_t kStateLoaderHolder = 0xc88;
constexpr uint64_t kStateLoader = 0x1d0;
constexpr uint64_t kStateReady = 0xdf4;

constexpr size_t kShownIds = 64;
constexpr size_t kShownTasks = 16;

struct IdList {
    bool read = false;
    uint64_t begin = 0, end = 0;
    size_t total = 0, got = 0, shown = 0, ready = 0, unknown = 0;
    uint32_t first_waiting = 0;
    bool waiting = false;
    IdState id[kShownIds];
};

struct LoadTask {
    bool read = false;
    uint64_t object = 0, vtable = 0, load_ready = 0;
};

struct LoadTasks {
    bool read = false;
    size_t total = 0, got = 0;
    LoadTask task[kShownTasks];
};

struct LoadWait {
    bool read = false;
    uint64_t at = 0;
    uint32_t state = 0, g0c = 0, assets = 0, g14 = 0, g18 = 0, subtasks = 0, cutscene = 0, g24 = 0, g108 = 0, g110 = 0, g114 = 0,
             cutscene_step = 0;
    uint8_t g10c = 0, thumbs_done = 0, spawn_made = 0, cutscene_on = 0;
    uint64_t id_system = 0;
    IdList grid, spawn;
    LoadTasks modules, tasks;
};

struct LoadState {
    bool seen = false, read = false;
    uint64_t object = 0, loader = 0;
    uint8_t ready = 0;
};

template <class Read> void read_id_list(Read &read, uint64_t loader, uint64_t from, uint64_t to, uint64_t sys, IdList &l)
{
    l = IdList{};
    if (!fetch(read, loader + from, l.begin) || !fetch(read, loader + to, l.end) || l.end < l.begin || (l.end - l.begin) % 4 ||
        (l.end - l.begin) / 4 > kMaxIds)
        return;
    l.read = true;
    l.total = size_t((l.end - l.begin) / 4);
    for (size_t i = 0; i < l.total; i++) {
        uint32_t id = 0;
        if (!fetch(read, l.begin + i * 4, id))
            break;
        l.got = i + 1;
        IdState e = sys ? lookup(read, sys, id) : IdState{id, NotLooked};
        if (!sys || e.where == Unread || e.where == RowUnread)
            l.unknown++;
        else if (e.ready())
            l.ready++;
        else if (!l.waiting) {
            l.waiting = true;
            l.first_waiting = id;
        }
        if (i < kShownIds) {
            l.id[i] = e;
            l.shown = i + 1;
        }
    }
}

template <class Read>
void read_load_tasks(Read &read, uint64_t loader, uint64_t from, uint64_t to, uint64_t stride, uint64_t object_at, LoadTasks &l)
{
    l = LoadTasks{};
    uint64_t begin = 0, end = 0;
    if (!fetch(read, loader + from, begin) || !fetch(read, loader + to, end) || end < begin || (end - begin) % stride ||
        (end - begin) / stride > 4096)
        return;
    l.read = true;
    l.total = size_t((end - begin) / stride);
    size_t n = std::min(l.total, kShownTasks);
    for (size_t i = 0; i < n; i++) {
        LoadTask &t = l.task[i];
        t = LoadTask{};
        if (!fetch(read, begin + i * stride + object_at, t.object))
            break;
        l.got = i + 1;
        t.read = fetch(read, t.object + kModuleVtable, t.vtable);
        if (t.read && !fetch(read, t.vtable + kModuleLoadReady, t.load_ready))
            t.load_ready = 0;
    }
}

template <class Read> void read_load_wait(Read &&read, uint64_t at, LoadWait &w)
{
    w = LoadWait{};
    w.at = at;
    if (!at)
        return;
    w.read = fetch(read, at + kState, w.state) && fetch(read, at + kLoad0c, w.g0c) && fetch(read, at + kAssets, w.assets) &&
             fetch(read, at + kLoad14, w.g14) && fetch(read, at + kLoad18, w.g18) && fetch(read, at + kSubtasks, w.subtasks) &&
             fetch(read, at + kLoadCutscene, w.cutscene) && fetch(read, at + kLoad24, w.g24) &&
             fetch(read, at + kLoad108, w.g108) && fetch(read, at + kLoad10c, w.g10c) && fetch(read, at + kLoad110, w.g110) &&
             fetch(read, at + kLoad114, w.g114) && fetch(read, at + kLoadThumbsDone, w.thumbs_done) &&
             fetch(read, at + kLoadSpawnMade, w.spawn_made) && fetch(read, at + kLoadCutsceneOn, w.cutscene_on) &&
             fetch(read, at + kLoadCutsceneStep, w.cutscene_step) && fetch(read, at + kIdSystem, w.id_system);
    if (!w.read || w.state != 1)
        return;
    read_id_list(read, at, kLoadGridBegin, kLoadGridEnd, w.id_system, w.grid);
    read_id_list(read, at, kLoadSpawnBegin, kLoadSpawnEnd, w.id_system, w.spawn);
    read_load_tasks(read, at, kListABegin, kListAEnd, kListAStride, 0, w.modules);
    read_load_tasks(read, at, kListCBegin, kListCEnd, kListCStride, 8, w.tasks);
}

template <class Read> LoadState read_load_state(Read &&read, uint64_t object)
{
    LoadState s;
    s.object = object;
    s.seen = object != 0;
    if (!s.seen)
        return s;
    s.read = fetch(read, object + kStateReady, s.ready);
    uint64_t holder = 0;
    if (!fetch(read, object + kStateLoaderHolder, holder) || !fetch(read, holder + kStateLoader, s.loader))
        s.loader = 0;
    return s;
}

inline void ids_reason(stall_order::Out &o, const char *what, const IdList &l)
{
    size_t waiting = l.got - l.ready - l.unknown;
    o.put("%zu of %zu %s not ready (first 0x%08x); ", waiting, l.total, what, l.first_waiting);
}

constexpr uint64_t kTickStaleMs = 5000;

// A wait whose own list does not explain it: nothing left in it, or nothing that can be read.
inline void ids_unknown(stall_order::Out &o, const char *what, const char *list, const IdList &l)
{
    o.put("%s; why is unknown (the %s list ", what, list);
    if (!l.read)
        o.put("is not readable); ");
    else if (!l.total)
        o.put("is empty); ");
    else if (l.ready < l.total)
        o.put("has %zu of %zu id(s) not readable); ", l.total - l.ready, l.total);
    else
        o.put("has every id reporting 2); ");
}

// Every condition of Sess_Loader_Update's that does not hold, each ending in "; ".
inline void load_reasons(stall_order::Out &o, const LoadWait &w)
{
    if (w.cutscene != 2) {
        if (w.cutscene_on && w.cutscene == 1)
            o.put("cutscene preparation, step +0x21c %u (%s); ", w.cutscene_step,
                  w.cutscene_step >= 2 ? "waiting on texture streaming" : "the cutscene manager is preparing scenes");
        else
            o.put("+0x20 is %u (wants 2, cutscene preparation); ", w.cutscene);
    }
    if (w.g24 != 2)
        o.put("+0x24 is %u (wants 2); ", w.g24);
    if (w.subtasks == 1) {
        if (w.modules.read && w.modules.total)
            o.put("+0x1c is 1 (the %zu +0x200 module(s) were not asked whether they are load-ready); ", w.modules.total);
        else
            o.put("+0x1c is 1; why is unknown (the +0x200 list is %s); ", w.modules.read ? "empty" : "not readable");
    } else if (w.subtasks != 2) {
        o.put("+0x1c is %u (wants 2); ", w.subtasks);
    }
    if (!w.spawn_made) {
        if (w.spawn.read && w.spawn.waiting)
            ids_reason(o, "vehicle thumbnails (+0x1a8)", w.spawn);
        else
            ids_unknown(o, "the vehicle spawning sub-task, not created yet (+0x119 is 0)", "+0x1a8", w.spawn);
    }
    if (!w.thumbs_done) {
        if (w.grid.read && w.grid.waiting)
            ids_reason(o, "grid thumbnails (+0x168)", w.grid);
        else
            ids_unknown(o, "+0x118 is 0 (grid thumbnails not marked done)", "+0x168", w.grid);
    }
    if (w.assets != 2 && w.g108 != 3)
        o.put("the asset load (+0x10 is %u, wants 2); ", w.assets);
    if (w.g0c != 2)
        o.put("+0xc is %u (wants 2); ", w.g0c);
    if (w.g14 != 2)
        o.put("+0x14 is %u (wants 2); ", w.g14);
    if (w.g18 != 2)
        o.put("+0x18 is %u (wants 2); ", w.g18);
    if (!w.g10c)
        o.put("+0x10c is 0; ");
    if (w.g110)
        o.put("+0x110 is %u (wants 0); ", w.g110);
    if (w.g114)
        o.put("+0x114 is %u (wants 0); ", w.g114);
}

inline void tick_text(stall_order::Out &o, const Seen &tick, uint64_t loader, uint64_t now)
{
    if (!tick.hooked)
        o.put(" [Sess_Loader_Update is not probed]");
    else if (!tick.calls)
        o.put(" [Sess_Loader_Update has not run]");
    else
        o.put(" [Sess_Loader_Update last ran %.1f s ago%s]", now > tick.ms ? double(now - tick.ms) / 1000.0 : 0.0,
              tick.at == loader ? "" : ", on another loader");
}

inline size_t load_summary(const LoadState &s, const LoadWait &w, const Seen &tick, uint64_t now, bool proven, char *out,
                           size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("session load: ");
    if (!proven)
        o.put("what it waits for is unknown (the loader's fields are not proven on this build)");
    else if (s.seen && s.read && s.ready)
        o.put("StateLoadSession's ready flag (+0xdf4) is set, so it is not the loader it waits for; what it is, is unknown");
    else if (!w.at)
        o.put("what it waits for is unknown (no session loader seen)");
    else if (!w.read)
        o.put("what it waits for is unknown (the session loader is not readable)");
    else if (w.state == 2 && s.seen && s.read)
        o.put("the loader is done (+0x8 is 2) but StateLoadSession's ready flag (+0xdf4) is not set; what should set it is "
              "unknown");
    else if (w.state != 1)
        o.put("what it waits for is unknown (the loader's state +0x8 is %u, not 1)", w.state);
    else {
        char why[512];
        stall_order::Out r(why, sizeof why);
        load_reasons(r, w);
        size_t n = r.size();
        if (n >= 2 && why[n - 2] == ';')
            why[n - 2] = 0;
        bool stopped = tick.hooked && (!tick.calls || tick.at != w.at || (now > tick.ms && now - tick.ms >= kTickStaleMs));
        if (n && stopped)
            o.put("what it waits for is unknown (the loader is not ticking); its fields show: %s", why);
        else if (n)
            o.put("waiting for %s", why);
        else if (w.tasks.read && w.tasks.total)
            o.put("what it waits for is unknown (%severy loader field is met; the %zu +0x1d8 sub-task(s) were not asked "
                  "whether they are load-ready)",
                  stopped ? "the loader is not ticking; " : "", w.tasks.total);
        else
            o.put("what it waits for is unknown (%severy loader field is met and the +0x1d8 sub-task list is %s)",
                  stopped ? "the loader is not ticking; " : "", w.tasks.read ? "empty" : "not readable");
    }
    if (proven)
        tick_text(o, tick, w.at, now);
    o.put("\n");
    return o.size();
}

inline void id_list_text(stall_order::Out &o, const char *label, const IdList &l)
{
    if (!l.read) {
        o.put("  %s: not readable\n", label);
        return;
    }
    o.put("  %s 0x%llx..0x%llx: %zu id(s), %zu report 2, %zu not readable\n", label, (unsigned long long)l.begin,
          (unsigned long long)l.end, l.total, l.ready, l.unknown);
    for (size_t i = 0; i < l.shown; i++) {
        char v[16];
        id_value(l.id[i], v, sizeof v);
        bool last = i % kPerLine == kPerLine - 1 || i + 1 == l.shown;
        o.put("%s#%-3zu %08x=%-*s%s", i % kPerLine ? " " : "    ", i, l.id[i].id, last ? 0 : 6, v, last ? "\n" : "");
    }
    if (l.shown < l.total)
        o.put("    %zu more not shown\n", l.total - l.shown);
}

inline void load_tasks_text(stall_order::Out &o, const char *label, const LoadTasks &l, Namer name)
{
    if (!l.read) {
        o.put("  %s: not readable\n", label);
        return;
    }
    o.put("  %s: %zu\n", label, l.total);
    for (size_t i = 0; i < l.got; i++) {
        const LoadTask &t = l.task[i];
        if (!t.read) {
            o.put("    #%zu object 0x%llx: not readable\n", i, (unsigned long long)t.object);
            continue;
        }
        char v[256], f[256];
        name_into(v, sizeof v, name, t.vtable);
        name_into(f, sizeof f, name, t.load_ready);
        o.put("    #%zu object 0x%llx, vtable 0x%llx%s%s%s, load-ready (+0x28) 0x%llx%s%s%s\n", i, (unsigned long long)t.object,
              (unsigned long long)t.vtable, v[0] ? " (" : "", v, v[0] ? ")" : "", (unsigned long long)t.load_ready,
              f[0] ? " (" : "", f, f[0] ? ")" : "");
    }
    if (l.got < l.total)
        o.put("    %zu more not shown\n", l.total - l.got);
}

inline size_t load_text(const LoadState &s, const LoadWait &w, bool proven, char *out, size_t cap, Namer name)
{
    stall_order::Out o(out, cap);
    o.put("\n== Session load (what StateLoadSession and Sess_Loader_Update wait for; read while the game runs)\n");
    if (!proven) {
        o.put("  fields not decoded on this build; the loader's raw bytes are above\n");
        return o.size();
    }
    if (!s.seen)
        o.put("  StateLoadSession: its update has not run in this load\n");
    else if (!s.read)
        o.put("  StateLoadSession 0x%llx: not readable\n", (unsigned long long)s.object);
    else
        o.put("  StateLoadSession 0x%llx: ready flag +0xdf4 %u, its loader [[+0xc88]+0x1d0] 0x%llx\n",
              (unsigned long long)s.object, s.ready, (unsigned long long)s.loader);
    if (!w.at) {
        o.put("  no session loader seen yet\n");
        return o.size();
    }
    if (!w.read) {
        o.put("  loader 0x%llx: not readable\n", (unsigned long long)w.at);
        return o.size();
    }
    o.put("  loader 0x%llx: +0x8 %u, +0xc %u, +0x10 %u, +0x14 %u, +0x18 %u, +0x1c %u, +0x20 %u, +0x24 %u\n",
          (unsigned long long)w.at, w.state, w.g0c, w.assets, w.g14, w.g18, w.subtasks, w.cutscene, w.g24);
    o.put("  +0x108 %u, +0x10c %u, +0x110 %u, +0x114 %u, +0x118 %u, +0x119 %u, +0x11b %u, +0x21c %u\n", w.g108, w.g10c, w.g110,
          w.g114, w.thumbs_done, w.spawn_made, w.cutscene_on, w.cutscene_step);
    if (w.state != 1) {
        o.put("  not in state 1, its lists are not read\n");
        return o.size();
    }
    id_list_text(o, "grid thumbnail ids +0x168", w.grid);
    id_list_text(o, "vehicle thumbnail ids +0x1a8", w.spawn);
    load_tasks_text(o, "modules +0x200", w.modules, name);
    load_tasks_text(o, "sub-tasks +0x1d8", w.tasks, name);
    return o.size();
}

}
