#pragma once

#include "core/diagnostics/menu_scene_logic.hpp"
#include "core/diagnostics/team_hq_parts_logic.hpp"

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// The load-stall report's Team HQ scene section (team_hq.cpp): what StateCareerHQWorld's polled enter step (KB
// 0x1436b1100) waits on while the state sits in Entering.
//
// Until +0xcb8 is set the step waits for the front end's main scene to be gone (bytes +0x1048 and +0x1049 of the scene
// system, [[state+0xc80]+0x40], both 0) and then adds the TeamHQSceneSystemSubTask. From then on it returns done when the
// sub-task phase +0xc18 is 3 and the scene manager's change [state+0xc80]+0x20 is 0. The phase goes from 2 to 3 (KB
// 0x144423ce0) once no sub-task is pending in the vector behind +0xd8, a sub-task being held there by the (task, blocker)
// pairs behind +0xe0, and every activated one behind +0xc8 answers ready. The HQ sub-task's answer (KB 0x143711fc0) is
// the only one worked out here. Its screen component part is the function in slot +0x28 of the vtable at manager+0x6b60
// (KB 0x14d4105b0; Steam 1.0.145 0x14d0e33d0 through vtable 0x1457b8860), which tests (+0xb0 & ~2) == 0 and
// (+0xb4 & ~2) == 0 and also asks the component for a lookup: that is a game call and is not made. On the EA App builds
// that function is not confirmed. In phase 3 the sub-task's answer is no longer polled, so none of it counts as unmet.
// The scene manager's own parts, which hold its change above 0, are team_hq_parts_logic.hpp.
//
// The patterns are the instructions that use these offsets. Each matched once on Steam 1.0.141 (KB), EA App 1.0.141,
// Steam 1.0.145 and EA App 1.0.145; "a component's state test" is an .xtls function that makes the same two tests.

namespace runtime::team_hq {

namespace ms = runtime::menu_scene;

struct Pattern {
    const char *what, *bytes;
};

inline constexpr Pattern kPatterns[] = {
    {"the enter step's +0xcb8 store", "C6 86 B8 0C 00 00 01 48 8B 8E A0 0C 00 00"},
    {"the enter step's wait for the old scene",
     "48 8B 8E 88 0C 00 00 E8 ?? ?? ?? ?? 48 8B 8E 80 0C 00 00 48 8B 41 40 0F B6 90 48 10 00 00 0A 90 49 10 00 00"},
    {"the enter step's done test", "83 BE 18 0C 00 00 03 0F 85 ?? ?? ?? ?? 48 8B 86 80 0C 00 00 83 78 20 00 0F 85"},
    {"the HQ sub-task's ready answer",
     "80 B9 70 01 00 00 00 B0 01 74 ?? 80 BE 71 01 00 00 00 75 ?? 48 8B 4E 78 48 8B 81 60 6B 00 00 48 81 C1 60 6B 00 00 "
     "FF 50 28 48 8B 56 70 80 BA 48 10 00 00 04 75 ?? 31 C9 80 BA 49 10 00 00 04 75 ?? 80 BA 4B 10 00 00 00 75 ?? 80 BA F8 "
     "03 00 00 03 0F 94 C1"},
    {"a component's state test", "E8 ?? ?? ?? ?? 84 C0 74 ?? F7 86 B0 00 00 00 FD FF FF FF 75 ?? F7 86 B4 00 00 00 FD FF FF "
                                 "FF 0F 94 C0"},
    {"the pending sub-task loop", "48 8B 87 D8 00 00 00 48 8B 58 08 48 3B 58 10 0F 84"},
    {"the sub-task blocker loop", "4C 8B AF E0 00 00 00 4D 8B 65 10 4D 3B 65 08"},
    {"the active sub-task loop", "48 8B 87 C8 00 00 00 4C 8B 70 08 4C 8B 78 10 40 B5 01"},
};

constexpr uint32_t kState = 0xf911ef19;
constexpr uint32_t kEntering = 1;

constexpr uint64_t kNodeHash = 0xb0;
constexpr uint64_t kStatus = 0xb8;
constexpr uint64_t kActive = 0xc8;
constexpr uint64_t kPending = 0xd8;
constexpr uint64_t kBlockers = 0xe0;
constexpr uint64_t kPhase = 0xc18;
constexpr uint64_t kManager = 0xc80;
constexpr uint64_t kAdded = 0xcb8;

constexpr uint64_t kBegin = 0x8;
constexpr uint64_t kEnd = 0x10;
constexpr uint64_t kPair = 0x10;

constexpr uint64_t kTaskName = 0x18;
constexpr uint64_t kTaskSystem = 0x70;
constexpr uint64_t kTaskManager = 0x78;
constexpr uint64_t kTaskSetup = 0x170;
constexpr uint64_t kTaskSetupDone = 0x171;

constexpr uint64_t kScreen = 0x6b60;
constexpr uint64_t kScreenFirst = 0xb0;
constexpr uint64_t kScreenSecond = 0xb4;
constexpr uint64_t kSystemHold = 0x104b;

constexpr const char *kHqTask = "TeamHQSceneSystemSubTask";

constexpr size_t kMaxTasks = 8;
constexpr size_t kMaxPairs = 16;
constexpr size_t kMaxListed = 64;
constexpr size_t kNameMax = 47;

struct Task {
    uint64_t at = 0;
    char name[kNameMax + 1] = {};
};

struct List {
    bool read = false;
    size_t total = 0, got = 0;
    Task task[kMaxTasks];
};

struct Pair {
    uint64_t task = 0;
    Task blocker;
};

struct Hq {
    bool read = false, screen_read = false, system_read = false;
    int setup = -1, setup_done = -1;
    uint32_t first = 0, second = 0;
    uint64_t system = 0;
    int state = -1, wanted = -1, hold = -1, cameras = -1;
};

struct Snapshot {
    bool read = false;
    int added = -1;
    uint32_t phase = 0;
    bool change_read = false;
    uint32_t change = 0;
    uint64_t system = 0;
    ms::Scene scene;
    List pending, active;
    size_t pairs_total = 0, pairs_got = 0;
    Pair pair[kMaxPairs];
    Hq hq;
    Image image;
    Parts parts;
};

template <class Read> void read_task_name(Read &read, uint64_t task, char (&out)[kNameMax + 1])
{
    uint64_t text = 0;
    size_t n = 0;
    if (ms::fetch(read, task + kTaskName, text) && text)
        for (char c = 0; n < kNameMax && ms::fetch(read, text + n, c) && c; n++)
            out[n] = c > 0x20 && c < 0x7f ? c : '?';
    out[n] = 0;
}

template <class Read> bool read_range(Read &read, uint64_t node, uint64_t field, uint64_t stride, uint64_t &begin, size_t &total)
{
    uint64_t vector = 0, end = 0;
    if (!ms::fetch(read, node + field, vector) || !vector || !ms::fetch(read, vector + kBegin, begin) ||
        !ms::fetch(read, vector + kEnd, end) || end < begin || (end - begin) % stride || (end - begin) / stride > kMaxListed)
        return false;
    total = size_t((end - begin) / stride);
    return true;
}

template <class Read> void read_list(Read &read, uint64_t node, uint64_t field, List &l)
{
    uint64_t begin = 0;
    l.read = read_range(read, node, field, sizeof(uint64_t), begin, l.total);
    if (!l.read)
        return;
    for (size_t i = 0; i < l.total && l.got < kMaxTasks; i++) {
        uint64_t at = 0;
        if (!ms::fetch(read, begin + i * sizeof at, at) || !at)
            continue;
        Task &t = l.task[l.got++];
        t.at = at;
        read_task_name(read, at, t.name);
    }
}

inline const Task *find(const List &l, const char *name)
{
    for (size_t i = 0; i < l.got; i++)
        if (!std::strcmp(l.task[i].name, name))
            return &l.task[i];
    return nullptr;
}

template <class Read> void read_hq(Read &read, uint64_t task, Hq &h)
{
    uint64_t manager = 0;
    h.setup = ms::byte_at(read, task + kTaskSetup);
    h.setup_done = ms::byte_at(read, task + kTaskSetupDone);
    h.read = h.setup >= 0 && h.setup_done >= 0;
    if (ms::fetch(read, task + kTaskManager, manager) && manager)
        h.screen_read = ms::fetch(read, manager + kScreen + kScreenFirst, h.first) &&
                        ms::fetch(read, manager + kScreen + kScreenSecond, h.second);
    if (!ms::fetch(read, task + kTaskSystem, h.system) || !h.system)
        return;
    h.state = ms::byte_at(read, h.system + ms::kScene);
    h.wanted = ms::byte_at(read, h.system + ms::kSceneWanted);
    h.hold = ms::byte_at(read, h.system + kSystemHold);
    h.cameras = ms::byte_at(read, h.system + ms::kCameras);
    h.system_read = h.state >= 0 && h.wanted >= 0 && h.hold >= 0 && h.cameras >= 0;
}

// Reads nothing but the node's hash and status unless the node is StateCareerHQWorld in Entering. The worlds are read
// only where the caller's build has their layout proven.
template <class Read> void capture(Read &&read, uint64_t node, bool worlds, Snapshot &s, const Image &image = {})
{
    s = Snapshot{};
    s.image = image;
    uint32_t hash = 0, status = 0;
    uint64_t manager = 0;
    if (!ms::fetch(read, node + kNodeHash, hash) || hash != kState || !ms::fetch(read, node + kStatus, status) ||
        status != kEntering)
        return;
    s.added = ms::byte_at(read, node + kAdded);
    s.read = s.added >= 0 && ms::fetch(read, node + kPhase, s.phase);
    if (!s.read)
        return;
    if (ms::fetch(read, node + kManager, manager) && manager) {
        s.change_read = ms::fetch(read, manager + ms::kChange, s.change);
        if (ms::fetch(read, manager + ms::kSystem, s.system) && s.system) {
            s.scene.state = ms::byte_at(read, s.system + ms::kScene);
            s.scene.wanted = ms::byte_at(read, s.system + ms::kSceneWanted);
            s.scene.system_read = s.scene.state >= 0 && s.scene.wanted >= 0;
            if (s.scene.system_read && worlds)
                ms::read_worlds(read, s.system, s.scene);
        }
    }
    read_parts(read, manager, image, s.parts);
    read_list(read, node, kPending, s.pending);
    read_list(read, node, kActive, s.active);
    uint64_t begin = 0;
    if (read_range(read, node, kBlockers, kPair, begin, s.pairs_total))
        for (size_t i = 0; i < s.pairs_total && s.pairs_got < kMaxPairs; i++) {
            uint64_t task = 0, blocker = 0;
            if (!ms::fetch(read, begin + i * kPair, task) || !ms::fetch(read, begin + i * kPair + 8, blocker) || !blocker)
                continue;
            Pair &p = s.pair[s.pairs_got++];
            p.task = task;
            p.blocker.at = blocker;
            read_task_name(read, blocker, p.blocker.name);
        }
    const Task *hq = find(s.active, kHqTask);
    if (!hq)
        hq = find(s.pending, kHqTask);
    if (hq)
        read_hq(read, hq->at, s.hq);
}

inline const char *named(const Task &t) { return t.name[0] ? t.name : "(no name)"; }

inline const char *mark(bool ok) { return ok ? "ok" : "UNMET"; }

inline bool screen_states_ok(const Hq &h) { return !(h.first & ~2u) && !(h.second & ~2u); }

inline void list_text(stall_order::Out &o, const Snapshot &s, const List &l, const char *which)
{
    if (!l.read) {
        o.put("  %s sub-tasks: not readable\n", which);
        return;
    }
    o.put("  %s sub-tasks: %zu\n", which, l.total);
    for (size_t i = 0; i < l.got; i++) {
        const Task &t = l.task[i];
        o.put("    %s", named(t));
        const char *sep = ", waits for ";
        for (size_t k = 0; k < s.pairs_got; k++)
            if (s.pair[k].task == t.at) {
                o.put("%s%s", sep, named(s.pair[k].blocker));
                sep = ", ";
            }
        o.put("\n");
    }
    if (l.got < l.total)
        o.put("    (%zu more not read)\n", l.total - l.got);
}

inline void hq_text(stall_order::Out &o, const Snapshot &s, stall_order::Out &unmet)
{
    const Hq &h = s.hq;
    const Task *active = find(s.active, kHqTask);
    if (!active && !find(s.pending, kHqTask)) {
        o.put("  %s: in neither list\n", kHqTask);
        return;
    }
    if (!active)
        unmet.put(" %s is still pending;", kHqTask);
    o.put("  %s ready (%s), needs all of:\n", kHqTask, active ? "activated" : "pending");
    if (!h.read)
        o.put("    its flags +0x170 and +0x171: not readable\n");
    else if (!h.setup || h.setup_done)
        o.put("    screen component: not asked (+0x170 %d, +0x171 %d) ok\n", h.setup, h.setup_done);
    else if (!h.screen_read)
        o.put("    screen component: not readable\n");
    else {
        o.put("    screen component: states +0xb0 %u, +0xb4 %u (each 0 or 2) %s; its own lookup is a game call, not read\n",
              h.first, h.second, mark(screen_states_ok(h)));
        if (!screen_states_ok(h))
            unmet.put(" the screen component is in states %u and %u;", h.first, h.second);
    }
    if (!h.system_read) {
        o.put("    its scene system: not readable\n");
        return;
    }
    o.put("    scene +0x1048 %d (4) %s\n", h.state, mark(h.state == 4));
    o.put("    scene wanted +0x1049 %d (4) %s\n", h.wanted, mark(h.wanted == 4));
    o.put("    scene hold +0x104b %d (0) %s\n", h.hold, mark(h.hold == 0));
    o.put("    cameras +0x3f8 %d (3) %s\n", h.cameras, mark(h.cameras == 3));
    if (h.system != s.system)
        o.put("    (its scene system is not the state's)\n");
    if (h.state != 4 || h.wanted != 4)
        unmet.put(" the scene is at step %d wanted %d, not 4;", h.state, h.wanted);
    if (h.hold)
        unmet.put(" the scene's hold +0x104b is %d;", h.hold);
    if (h.cameras != 3)
        unmet.put(" the cameras are at %d, not 3;", h.cameras);
}

inline void worlds_text(stall_order::Out &o, const ms::Scene &s)
{
    if (!s.worlds_read) {
        o.put("  scene worlds: not read\n");
        return;
    }
    o.put("  scene worlds: %llu\n", (unsigned long long)s.total);
    for (size_t i = 0; i < s.got; i++) {
        const ms::World &w = s.world[i];
        o.put("    %s: step %d wanted %d, groups %d/%d, spawned %d, %s\n", w.name[0] ? w.name : "(no name)", w.state, w.wanted,
              w.groups, w.groups_wanted, w.spawned, w.state == 4 && w.wanted == 4 ? "ready" : "not ready");
    }
    if (s.got < s.total)
        o.put("    (%llu more not read)\n", (unsigned long long)(s.total - s.got));
}

// why is null where the patterns resolved; otherwise it says what did not.
inline size_t text(const Snapshot &s, uint64_t entering_ms, const char *why, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("\n== Team HQ scene (what StateCareerHQWorld's enter step waits on; read while the game runs)\n");
    o.put("  Entering for %llu s\n", (unsigned long long)(entering_ms / 1000));
    if (why) {
        o.put("  not read: %s\n", why);
        return o.size();
    }
    if (!s.read) {
        o.put("  the state is not readable\n");
        return o.size();
    }
    char list[768];
    stall_order::Out unmet(list, sizeof list);
    o.put("  old scene gone and HQ sub-task added +0xcb8: %d (1) %s\n", s.added, mark(s.added == 1));
    if (!s.added) {
        if (!s.scene.system_read)
            o.put("    old scene: not readable\n");
        else {
            bool gone = !s.scene.state && !s.scene.wanted;
            o.put("    old scene +0x1048 %d, +0x1049 %d (both 0) %s\n", s.scene.state, s.scene.wanted, mark(gone));
            if (!gone)
                unmet.put(" the old front end scene is not gone (step %d wanted %d);", s.scene.state, s.scene.wanted);
        }
    }
    o.put("  sub-task phase +0xc18: %u (3) %s\n", s.phase, mark(s.phase == 3));
    if (!s.change_read)
        o.put("  scene manager change +0x20: not readable\n");
    else
        o.put("  scene manager change +0x20: %u (0) %s\n", s.change, mark(!s.change));
    list_text(o, s, s.pending, "pending");
    list_text(o, s, s.active, "active");
    if (s.added) {
        stall_order::Out unpolled(nullptr, 0);
        hq_text(o, s, s.phase == 3 ? unpolled : unmet);
        if (s.change_read && s.change)
            unmet.put(" the scene manager's change is %u;", s.change);
        if (!unmet.size() && s.phase != 3)
            unmet.put(" the sub-task phase is %u, and nothing read here says why (another sub-task's answer or a game "
                      "call);",
                      s.phase);
    }
    worlds_text(o, s.scene);
    o.put("  unmet:%s\n", unmet.size() ? list : " none of the conditions read here");
    parts_text(o, s.parts, s.change_read, s.change, s.image);
    return o.size();
}

// The one line for a career state that stays in Entering longer than kLong, and the one when it then leaves.
constexpr uint64_t kLong = 30000;
constexpr size_t kMaxWaits = 4;

struct Waits {
    struct Wait {
        uint32_t hash = 0;
        bool used = false, told = false;
        uint64_t since = 0;
        char name[kNameMax + 1] = {};
    };
    Wait wait[kMaxWaits];

    bool flow(uint32_t hash, uint32_t to, const char *name, const char *to_name, uint64_t now, bool closed, char *line,
              size_t cap)
    {
        Wait *w = nullptr, *empty = nullptr;
        for (Wait &x : wait) {
            if (x.used && x.hash == hash)
                w = &x;
            else if (!x.used && !empty)
                empty = &x;
        }
        if (to == kEntering) {
            if (!w && empty && name && std::strstr(name, "Career")) {
                *empty = Wait{};
                empty->used = true;
                empty->hash = hash;
                empty->since = now;
                std::snprintf(empty->name, sizeof empty->name, "%s", name);
            }
            return false;
        }
        if (!w)
            return false;
        w->used = false;
        if (!w->told)
            return false;
        const double waited = double(now - w->since) / 1000;
        if (closed)
            std::snprintf(line, cap, "[stall] %s still waiting after %.1f s when the game was closed (Entering, then %s)",
                          w->name, waited, to_name);
        else if (!std::strcmp(to_name, "Updating"))
            std::snprintf(line, cap, "[stall] %s got through after %.1f s (Entering, then Updating)", w->name, waited);
        else
            std::snprintf(line, cap, "[stall] %s left Entering for %s after %.1f s", w->name, to_name, waited);
        return true;
    }

    bool due(uint64_t now, char *line, size_t cap)
    {
        for (Wait &w : wait)
            if (w.used && !w.told && now - w.since > kLong) {
                w.told = true;
                std::snprintf(line, cap, "[stall] %s has been Entering for %llu s", w.name,
                              (unsigned long long)((now - w.since) / 1000));
                return true;
            }
        return false;
    }
};

}
