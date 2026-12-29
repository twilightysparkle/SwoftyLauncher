#pragma once

#include "core/diagnostics/menu_scene_logic.hpp"

#include <cstddef>
#include <cstdint>

// The front end scene manager's part of the load-stall report's Team HQ section (team_hq_logic.hpp). Read only.
//
// The manager's +0x20 is its transition state. Its per-frame update (KB 0x1428c9060) leaves ePendingSwitch only while
// every part is idle. A part is a component with its current state at +0xb0, its wanted state at +0xb4 and, for cars,
// drivers and objects, a u16 id at +0xb8. It is idle where each of the two states is 0 or 2, the test of the game's own
// "any part busy" function (KB 0x1428db500). The parts, in the order the update checks them: the main scene at +0x80,
// the objects in the vector at +0x6ff8, the car at +0x1d0, the cars in the vector at +0x6fd8, the driver at +0x6b60 and
// the drivers in the vector at +0x6fb8. A vector is its begin pointer and, 8 bytes on, its end pointer.
//
// Those offsets, the state numbers, +0x78, +0x71a0 and the fade state [[+0x58]+0x790]+0x50 are read by the same
// instructions on Steam 1.0.141 (KB), EA App 1.0.141, Steam 1.0.145 and EA App 1.0.145. The update writes nothing every
// frame, so whether it still runs cannot be read.

namespace runtime::team_hq {

namespace ms = runtime::menu_scene;

constexpr uint64_t kPartState = 0xb0;
constexpr uint64_t kPartWanted = 0xb4;
constexpr uint64_t kPartId = 0xb8;

constexpr uint64_t kMainPart = 0x80;
constexpr uint64_t kCarPart = 0x1d0;
constexpr uint64_t kDriverPart = 0x6b60;
constexpr uint64_t kObjects = 0x6ff8;
constexpr uint64_t kCars = 0x6fd8;
constexpr uint64_t kDrivers = 0x6fb8;
constexpr uint64_t kObjectStride = 0x130;
constexpr uint64_t kCarStride = 0x6990;
constexpr uint64_t kDriverStride = 0x450;

constexpr uint64_t kFadeRequired = 0x78;
constexpr uint64_t kPendingCutscene = 0x71a0;
constexpr uint64_t kFadeOwner = 0x58;
constexpr uint64_t kFade = 0x790;
constexpr uint64_t kFadeState = 0x50;

constexpr uint32_t kIdle = 0, kRequested = 1, kFadeIn = 2, kPendingSwitch = 3, kFadeOut = 4;
constexpr uint32_t kFadingOut = 1, kFadingIn = 3;

constexpr size_t kMaxParts = 128;
constexpr size_t kShownBusy = 4;

// Where this build's parts layout is proven, and the game image the parts' vtables are named against.
struct Image {
    bool proven = false;
    uint64_t base = 0, size = 0;
};

struct Part {
    bool read = false;
    uint32_t state = 0, wanted = 0;
    int id = -1;
    bool vtable_read = false;
    uint64_t vtable = 0;
};

enum class Range { unread, broken, ok };

struct PartList {
    Range range = Range::unread;
    size_t total = 0, unread = 0, busy = 0, shown = 0;
    size_t index[kShownBusy] = {};
    Part part[kShownBusy];
};

enum class Fade { unread, none, read };

struct Parts {
    bool known = false, manager = false;
    int fade_required = -1, cutscene = -1;
    Fade fade = Fade::unread;
    uint32_t fade_state = 0;
    Part main, car, driver;
    PartList objects, cars, drivers;
};

inline bool busy(const Part &p) { return p.read && ((p.state & ~2u) || (p.wanted & ~2u)); }

template <class Read> void read_part(Read &read, uint64_t at, bool has_id, Part &p)
{
    p.read = ms::fetch(read, at + kPartState, p.state) && ms::fetch(read, at + kPartWanted, p.wanted);
    uint16_t id = 0;
    if (has_id && ms::fetch(read, at + kPartId, id))
        p.id = id;
    p.vtable_read = ms::fetch(read, at, p.vtable);
}

template <class Read> void read_parts_list(Read &read, uint64_t field, uint64_t stride, PartList &l)
{
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, field, begin) || !ms::fetch(read, field + 8, end))
        return;
    if (end < begin || (!begin && end) || (end - begin) % stride || (end - begin) / stride > kMaxParts) {
        l.range = Range::broken;
        return;
    }
    l.range = Range::ok;
    l.total = size_t((end - begin) / stride);
    for (size_t i = 0; i < l.total; i++) {
        Part p;
        read_part(read, begin + i * stride, true, p);
        if (!p.read) {
            l.unread++;
            continue;
        }
        if (!busy(p))
            continue;
        l.busy++;
        if (l.shown < kShownBusy) {
            l.index[l.shown] = i;
            l.part[l.shown++] = p;
        }
    }
}

template <class Read> void read_parts(Read &read, uint64_t manager, const Image &image, Parts &p)
{
    p.known = image.proven;
    p.manager = manager != 0;
    if (!p.known || !p.manager)
        return;
    p.fade_required = ms::byte_at(read, manager + kFadeRequired);
    p.cutscene = ms::byte_at(read, manager + kPendingCutscene);
    uint64_t owner = 0, fade = 0;
    if (ms::fetch(read, manager + kFadeOwner, owner) && owner && ms::fetch(read, owner + kFade, fade)) {
        if (!fade)
            p.fade = Fade::none;
        else if (ms::fetch(read, fade + kFadeState, p.fade_state))
            p.fade = Fade::read;
    }
    read_part(read, manager + kMainPart, false, p.main);
    read_parts_list(read, manager + kObjects, kObjectStride, p.objects);
    read_part(read, manager + kCarPart, true, p.car);
    read_parts_list(read, manager + kCars, kCarStride, p.cars);
    read_part(read, manager + kDriverPart, true, p.driver);
    read_parts_list(read, manager + kDrivers, kDriverStride, p.drivers);
}

inline const char *transition_name(uint32_t state)
{
    constexpr const char *names[] = {"eIdle", "eRequested", "eFadeIn", "ePendingSwitch", "eFadeOut"};
    return state < 5 ? names[state] : "not a known state";
}

inline const char *part_state_name(uint32_t state)
{
    constexpr const char *names[] = {"unloaded", "spawning", "spawned", "despawning"};
    return state < 4 ? names[state] : "unknown";
}

inline void part_detail(stall_order::Out &o, const Part &p, const Image &image)
{
    if (p.id >= 0)
        o.put("id %d, ", p.id);
    o.put("state %u %s, wanted %u %s, ", p.state, part_state_name(p.state), p.wanted, part_state_name(p.wanted));
    if (!p.vtable_read)
        o.put("class not readable");
    else if (p.vtable >= image.base && p.vtable - image.base < image.size)
        o.put("class F1_25.exe+0x%llx", (unsigned long long)(p.vtable - image.base));
    else
        o.put("class not in the game image");
}

inline void single_text(stall_order::Out &o, const char *what, const Part &p, const Image &image)
{
    if (!p.read) {
        o.put("    %s: not readable\n", what);
        return;
    }
    o.put("    %s: ", what);
    part_detail(o, p, image);
    o.put("%s\n", busy(p) ? " BUSY" : "");
}

inline void parts_list_text(stall_order::Out &o, const char *what, const PartList &l, const Image &image)
{
    if (l.range != Range::ok) {
        o.put("    %s: %s\n", what, l.range == Range::broken ? "bounds are broken or over the limit" : "not readable");
        return;
    }
    o.put("    %s: %zu, %zu busy", what, l.total, l.busy);
    if (l.unread)
        o.put(", %zu not readable", l.unread);
    o.put("\n");
    for (size_t i = 0; i < l.shown; i++) {
        o.put("      #%zu: ", l.index[i]);
        part_detail(o, l.part[i], image);
        o.put(" BUSY\n");
    }
    if (l.shown < l.busy)
        o.put("      (%zu more busy)\n", l.busy - l.shown);
}

inline void waiting_pending(stall_order::Out &o, const Parts &p, const Image &image)
{
    struct Entry {
        const char *what;
        const Part *part;
        const PartList *list;
    };
    const Entry entries[] = {{"main scene part", &p.main, nullptr}, {"objects", nullptr, &p.objects},
                             {"car part", &p.car, nullptr},         {"cars", nullptr, &p.cars},
                             {"driver part", &p.driver, nullptr},   {"drivers", nullptr, &p.drivers}};
    const char *missing = nullptr;
    for (const Entry &e : entries) {
        if (e.part && busy(*e.part)) {
            o.put("the %s (", e.what);
            part_detail(o, *e.part, image);
            o.put(")");
            return;
        }
        if (e.list && e.list->shown) {
            o.put("part #%zu of the %s (", e.list->index[0], e.what);
            part_detail(o, e.list->part[0], image);
            o.put(")");
            return;
        }
        bool unread = e.part ? !e.part->read : e.list->range != Range::ok || e.list->unread;
        if (unread && !missing)
            missing = e.what;
    }
    if (missing)
        o.put("not known: no part read here is busy, and the %s could not be read", missing);
    else if (p.cutscene == 1)
        o.put("the manager's update: it has a pending cutscene and no busy part");
    else
        o.put("the manager's update: no part is busy, so one update would leave ePendingSwitch");
}

inline void parts_text(stall_order::Out &o, const Parts &p, bool change_read, uint32_t change, const Image &image)
{
    o.put("  front end scene manager (a part is idle where its state and its wanted state are each 0 or 2)\n");
    if (change_read)
        o.put("    transition state +0x20: %u %s\n", change, transition_name(change));
    else
        o.put("    transition state +0x20: not readable\n");
    if (!p.known)
        o.put("    its parts: not known for this build\n");
    else if (!p.manager)
        o.put("    its parts: not readable\n");
    else {
        if (p.fade_required < 0)
            o.put("    fade required +0x78: not readable\n");
        else
            o.put("    fade required +0x78: %d\n", p.fade_required);
        if (p.cutscene < 0)
            o.put("    pending cutscene +0x71a0: not readable\n");
        else
            o.put("    pending cutscene +0x71a0: %d\n", p.cutscene);
        if (p.fade == Fade::read)
            o.put("    fade state: %u\n", p.fade_state);
        else
            o.put("    fade state: %s\n", p.fade == Fade::none ? "no fade object" : "not readable");
        single_text(o, "main scene +0x130/+0x134", p.main, image);
        parts_list_text(o, "objects [+0x6ff8]", p.objects, image);
        single_text(o, "car +0x280/+0x284", p.car, image);
        parts_list_text(o, "cars [+0x6fd8]", p.cars, image);
        single_text(o, "driver +0x6c10/+0x6c14", p.driver, image);
        parts_list_text(o, "drivers [+0x6fb8]", p.drivers, image);
        o.put("    whether the manager's update still runs: not readable, it writes nothing each frame\n");
    }
    o.put("  waiting on: ");
    if (!change_read)
        o.put("not known, the scene manager is not readable");
    else if (change == kIdle)
        o.put("nothing in the scene manager, its transition state is eIdle");
    else if (change == kRequested)
        o.put("the manager's update, one update moves eRequested on");
    else if (change > kFadeOut)
        o.put("not known, %u is not a transition state", change);
    else if (!p.known)
        o.put("not known, the manager's parts are not known for this build");
    else if (!p.manager)
        o.put("not known, the scene manager's parts are not readable");
    else if (change == kPendingSwitch)
        waiting_pending(o, p, image);
    else if (p.fade == Fade::unread)
        o.put("not known, the fade state is not readable");
    else if (p.fade == Fade::read && p.fade_state == (change == kFadeOut ? kFadingOut : kFadingIn))
        o.put("the fade %s to finish (fade state %u)", change == kFadeOut ? "out" : "in", p.fade_state);
    else
        o.put("the manager's update: no fade %s is running, so one update would end %s", change == kFadeOut ? "out" : "in",
              transition_name(change));
    o.put(".\n");
}

}
