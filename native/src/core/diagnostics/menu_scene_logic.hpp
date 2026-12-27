#pragma once

#include "core/diagnostics/crash/stall_order_logic.hpp"

#include <cstddef>
#include <cstdint>

// The main menu's scene, for the load-stall report's front end boot route section (boot_route.cpp).
// splash_transition closes on the command 'perform_transition', which Game_SplashTransitionViewModel's update (Steam
// 1.0.145 0x141e9e8f0) sends only while the front end scene manager is idle: its scene change +0x20 is 0, and +0x130
// (main scene) and +0x134 (its parts) are 0 or 2. StateFTUE keeps the same manager at +0xc88.
//
// The manager's scene system (+0x40) steps through +0x1048 towards +0x1049: 1 waits for its world, 2 for the cameras and
// scripts, 3 for the scripts and the cutscene manager, 4 is ready. Its camera manager's state is +0x3f8 towards +0x3f9.
// Its worlds are a map from the entries at +0xf0 to the info bytes at +0xf8 (one byte per 0x18-byte entry, not 0 when
// used, the world at entry +0x10), +0x100 of them. A world steps through +0x188 towards +0x189: 0 loads its asset groups
// (+0xa1 towards +0xa2, 2 is loaded), 1 and 2 spawn (+0x1c4 is set when done), 3 loads its lighting, 4 is ready. Its name
// is the first string pointer behind +0x190.
//
// Five functions that use these fields (the view model's update, StateFTUE's exit and the updates of the scene system,
// the world and the camera manager) and StateFTUE's service binding are the same, apart from call targets and
// rip-relative displacements, on Steam 1.0.141 (KB), EA App 1.0.141, Steam 1.0.145 and EA App 1.0.145.

namespace runtime::menu_scene {

constexpr uint32_t kStateFtue = 0x04fc8ffa;

constexpr uint64_t kNodeHash = 0xb0;
constexpr uint64_t kManager = 0xc88;

constexpr uint64_t kChange = 0x20;
constexpr uint64_t kSystem = 0x40;
constexpr uint64_t kMain = 0x130;
constexpr uint64_t kParts = 0x134;

constexpr uint64_t kEntries = 0xf0;
constexpr uint64_t kInfo = 0xf8;
constexpr uint64_t kWorlds = 0x100;
constexpr uint64_t kCameras = 0x3f8;
constexpr uint64_t kCamerasWanted = 0x3f9;
constexpr uint64_t kScene = 0x1048;
constexpr uint64_t kSceneWanted = 0x1049;

constexpr uint64_t kEntry = 0x18;
constexpr uint64_t kEntryWorld = 0x10;

constexpr uint64_t kGroups = 0xa1;
constexpr uint64_t kGroupsWanted = 0xa2;
constexpr uint64_t kWorld = 0x188;
constexpr uint64_t kWorldWanted = 0x189;
constexpr uint64_t kWorldName = 0x190;
constexpr uint64_t kSpawned = 0x1c4;

constexpr size_t kMaxSlots = 256;
constexpr size_t kMaxWorlds = 8;
constexpr size_t kNameMax = 64;

struct World {
    char name[kNameMax + 1] = {};
    int state = -1, wanted = -1, groups = -1, groups_wanted = -1, spawned = -1;
};

struct Scene {
    bool read = false, system_read = false, worlds_read = false;
    uint32_t change = 0, main = 0, parts = 0;
    int state = -1, wanted = -1, cameras = -1, cameras_wanted = -1;
    uint64_t total = 0;
    size_t got = 0;
    World world[kMaxWorlds];
};

template <class T, class Read> bool fetch(Read &read, uint64_t at, T &v)
{
    return at && at + sizeof(T) > at && read(at, &v, sizeof(T));
}

template <class Read> int byte_at(Read &read, uint64_t at)
{
    uint8_t v = 0;
    return fetch(read, at, v) ? int(v) : -1;
}

template <class Read> void read_name(Read &read, uint64_t world, char (&out)[kNameMax + 1])
{
    uint64_t desc = 0, text = 0;
    size_t n = 0;
    if (fetch(read, world + kWorldName, desc) && fetch(read, desc, text) && text)
        for (char c = 0; n < kNameMax && fetch(read, text + n, c) && c; n++)
            out[n] = c > 0x20 && c < 0x7f ? c : '?';
    out[n] = 0;
}

template <class Read> void read_worlds(Read &read, uint64_t system, Scene &s)
{
    uint64_t entries = 0, info = 0;
    s.worlds_read =
        fetch(read, system + kWorlds, s.total) && fetch(read, system + kEntries, entries) && fetch(read, system + kInfo, info);
    if (!s.worlds_read || !s.total)
        return;
    for (size_t slot = 0; slot < kMaxSlots && s.got < kMaxWorlds && s.got < s.total; slot++) {
        uint64_t entry = entries + slot * kEntry, world = 0;
        uint8_t used = 0;
        if (entry < entries || entry >= info || !fetch(read, info + slot, used))
            return;
        if (!used)
            continue;
        if (!fetch(read, entry + kEntryWorld, world) || !world)
            return;
        World &w = s.world[s.got++];
        read_name(read, world, w.name);
        w.state = byte_at(read, world + kWorld);
        w.wanted = byte_at(read, world + kWorldWanted);
        w.groups = byte_at(read, world + kGroups);
        w.groups_wanted = byte_at(read, world + kGroupsWanted);
        w.spawned = byte_at(read, world + kSpawned);
    }
}

// Reads the scene behind a StateFTUE node; a node whose hash is another state's, or a field that is not readable, leaves
// what follows it unread.
template <class Read> void capture(Read &&read, uint64_t node, Scene &s)
{
    s = Scene{};
    uint32_t hash = 0;
    uint64_t manager = 0, system = 0;
    if (!fetch(read, node + kNodeHash, hash) || hash != kStateFtue || !fetch(read, node + kManager, manager) || !manager)
        return;
    s.read = fetch(read, manager + kChange, s.change) && fetch(read, manager + kMain, s.main) &&
             fetch(read, manager + kParts, s.parts);
    if (!s.read || !fetch(read, manager + kSystem, system) || !system)
        return;
    s.state = byte_at(read, system + kScene);
    s.wanted = byte_at(read, system + kSceneWanted);
    s.cameras = byte_at(read, system + kCameras);
    s.cameras_wanted = byte_at(read, system + kCamerasWanted);
    s.system_read = s.state >= 0 && s.wanted >= 0 && s.cameras >= 0 && s.cameras_wanted >= 0;
    if (s.system_read)
        read_worlds(read, system, s);
}

inline bool idle(const Scene &s) { return !s.change && !(s.main & ~2u) && !(s.parts & ~2u); }

inline void text(stall_order::Out &o, const Scene &s)
{
    if (!s.read) {
        o.put("  menu scene: not readable\n");
        return;
    }
    o.put("  menu scene: change %u, main %u, parts %u (%s)", s.change, s.main, s.parts,
          idle(s) ? "idle: the start page may close" : "busy: the start page waits for it");
    if (!s.system_read) {
        o.put("; scene not readable\n");
        return;
    }
    o.put("; scene %d wanted %d; cameras %d wanted %d; ", s.state, s.wanted, s.cameras, s.cameras_wanted);
    if (!s.worlds_read) {
        o.put("worlds not readable\n");
        return;
    }
    o.put("worlds %llu\n", (unsigned long long)s.total);
    for (size_t i = 0; i < s.got; i++) {
        const World &w = s.world[i];
        o.put("    world %s: %d wanted %d, groups %d/%d, spawned %d\n", w.name[0] ? w.name : "(no name)", w.state, w.wanted,
              w.groups, w.groups_wanted, w.spawned);
    }
    if (s.got < s.total)
        o.put("    (%llu more not read)\n", (unsigned long long)(s.total - s.got));
}

}
