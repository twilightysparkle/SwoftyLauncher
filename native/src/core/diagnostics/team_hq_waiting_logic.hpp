#pragma once

#include "core/diagnostics/team_hq_cars_logic.hpp"

#include <cstddef>
#include <cstdint>

// What a front end car waits on when it is idle, wanted loaded and has no vehicle (report 11484), for the load-stall
// report's Team HQ section (team_hq.cpp). Read only: nothing is retried or written.
//
// The car manager's update asks for nothing while +0x6940 is 0. Else it asks whether the asset group named at
// [car+0xa0+0x5c58] is in the loaded lists of [[[car+0x68]+8]+0x1c0], and if not hands the car to [car+0x68], which
// keeps one pending entry per car and returns at once while the same description is pending. The game finds a group in
// its lists by the FNV-1a 64 of its name, lower case with forward slashes, which is computed here rather than asked of
// the game. The pending entries are slots of 0x18 bytes from [+0x48] up to the control bytes at [+0x50], 0 empty.

namespace runtime::team_hq {

// The layout's proof: each matched once on Steam 1.0.141 and Steam 1.0.145. Where one does not, nothing is read.
inline constexpr Pattern kWaitPatterns[] = {
    {"the car manager's idle car that wants to load",
     "41 80 BD 95 00 00 00 02 0F 85 ?? ?? ?? ?? 49 83 BD 40 69 00 00 00 0F 84 ?? ?? ?? ?? 4D 8D B5 A0 00 00 00 49 8B 45 68 "
     "48 8B 40 08 48 8B 88 C0 01 00 00"},
    {"the idle car's +0x6a2c flag", "41 80 BD 2C 6A 00 00 00 0F 84 ?? ?? ?? ?? 83 7C 24 64 06 0F 8C"},
    {"the idle car's +0x6a30", "49 8B 85 30 6A 00 00 48 85 C0 0F 85 ?? ?? ?? ?? E9"},
    {"the loaded test's group name and list",
     "48 8B 97 58 5C 00 00 48 85 D2 0F 84 ?? ?? ?? ?? 80 3A 00 0F 84 ?? ?? ?? ?? 48 8D 4C 24 28 E8 ?? ?? ?? ?? 48 8B 46 10 "
     "48 85 C0 74 ?? 80 78 20 02 75"},
    {"the loaded test's other list",
     "48 8B 4E 08 48 85 C9 0F 84 ?? ?? ?? ?? 48 8B 51 08 4C 8B 41 10 4C 39 C2 0F 84 ?? ?? ?? ?? 48 8B 4C 24 28 4C 8B 0A 49 "
     "39 09 74"},
    {"the pending load's map", "4D 89 C4 48 89 D3 48 89 CE 48 89 54 24 58 48 8D 79 30"},
    {"the pending load's entry", "4C 8D 2C 40 49 C1 E5 03 4C 03 6E 48 4C 3B 6E 50 0F 84 ?? ?? ?? ?? 49 8B 4D 10"},
};

constexpr uint64_t kCarWait = 0x68;
constexpr uint64_t kCarDescription = 0xa0;
constexpr uint64_t kCarAsk = 0x6940;
constexpr uint64_t kCarAsked = 0x6a2c;
constexpr uint64_t kCarRequest = 0x6a30;
constexpr uint64_t kGroupName = 0x5c58;
constexpr uint64_t kPendingSlots = 0x48;
constexpr uint64_t kPendingControl = 0x50;
constexpr uint64_t kPendingStride = 0x18;

constexpr size_t kName = 256;
constexpr uint64_t kMaxList = 4096;
constexpr uint64_t kMaxPending = 1024;
constexpr size_t kShownPending = 8;

enum class Name { unread, empty, whole, unended };

// Up to kName - 1 characters of the string at `at`, anything not printable ASCII as '?'. `id` is the game's name id,
// set for a whole name only.
template <class Read> Name read_name(Read &read, uint64_t at, char (&out)[kName], uint64_t &id)
{
    out[0] = 0;
    id = 0;
    uint64_t hash = 0xcbf29ce484222325ull;
    for (size_t i = 0; i < kName; i++) {
        char c = 0;
        if (!at || !ms::fetch(read, at + i, c))
            return Name::unread;
        if (!c) {
            out[i] = 0;
            if (!i)
                return Name::empty;
            id = hash;
            return Name::whole;
        }
        if (i + 1 == kName)
            break;
        out[i] = c >= 0x20 && c <= 0x7e ? c : '?';
        out[i + 1] = 0;
        const unsigned char folded = c >= 'A' && c <= 'Z' ? c + 0x20 : c == '\\' ? '/' : c;
        hash = (hash ^ folded) * 0x100000001b3ull;
    }
    return Name::unended;
}

enum class Listed { unread, no, yes };

// Whether the vector [list+8, list+0x10] of record pointers holds a record whose first word is `id`.
template <class Read> Listed in_list(Read &read, uint64_t list, uint64_t id)
{
    uint64_t begin = 0, end = 0;
    if (!list || !ms::fetch(read, list + 8, begin) || !ms::fetch(read, list + 0x10, end) || end < begin || (end - begin) % 8 ||
        (end - begin) / 8 > kMaxList)
        return Listed::unread;
    for (uint64_t at = begin; at < end; at += 8) {
        uint64_t record = 0, held = 0;
        if (!ms::fetch(read, at, record) || !ms::fetch(read, record, held))
            return Listed::unread;
        if (held == id)
            return Listed::yes;
    }
    return Listed::no;
}

struct Pending {
    uint64_t slot = 0, key = 0, other = 0, description = 0;
    Name named = Name::unread;
    char name[kName] = {};
};

struct Waiting {
    uint64_t object = 0;
    bool fields = false;
    uint64_t ask = 0, request = 0;
    uint8_t asked = 0;
    Name named = Name::unread;
    char name[kName] = {};
    uint64_t id = 0, wait = 0, assets = 0;
    Listed loaded = Listed::unread, other = Listed::unread;
    bool other_state_read = false;
    uint8_t other_state = 0;
    bool pending_read = false;
    size_t used = 0, got = 0;
    Pending pending[kShownPending];
};

inline bool waits_to_load(const Car &c)
{
    return c.lookup == Lookup::found && c.object_read && c.load == 0 && c.wanted == 2 && c.vehicle == kNoVehicle;
}

template <class Read> void read_pending(Read &read, uint64_t wait, uint64_t car, Waiting &w)
{
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, wait + kPendingSlots, begin) || !ms::fetch(read, wait + kPendingControl, end) || !begin || end < begin ||
        (end - begin) % kPendingStride || (end - begin) / kPendingStride > kMaxPending)
        return;
    w.pending_read = true;
    const uint64_t slots = (end - begin) / kPendingStride;
    // The car's own entry first, then the others, up to kShownPending.
    for (int own = 1; own >= 0; own--) {
        for (uint64_t i = 0; i < slots; i++) {
            uint8_t control = 0;
            uint64_t words[3] = {};
            if (!ms::fetch(read, end + i, control) || !control || !ms::fetch(read, begin + i * kPendingStride, words) ||
                (words[0] == car) != (own == 1))
                continue;
            w.used++;
            if (w.got >= kShownPending)
                continue;
            Pending &p = w.pending[w.got++];
            p.slot = i, p.key = words[0], p.other = words[1], p.description = words[2];
            uint64_t name = 0, id = 0;
            if (p.description && ms::fetch(read, p.description + kGroupName, name))
                p.named = read_name(read, name, p.name, id);
        }
    }
}

template <class Read> void read_waiting(Read &&read, uint64_t car, Waiting &w)
{
    w = Waiting{};
    w.object = car;
    w.fields = ms::fetch(read, car + kCarAsk, w.ask) && ms::fetch(read, car + kCarAsked, w.asked) &&
               ms::fetch(read, car + kCarRequest, w.request);
    uint64_t name = 0;
    if (ms::fetch(read, car + kCarDescription + kGroupName, name))
        w.named = read_name(read, name, w.name, w.id);
    if (!ms::fetch(read, car + kCarWait, w.wait) || !w.wait)
        return;
    uint64_t owner = 0, list = 0, other = 0;
    if (ms::fetch(read, w.wait + 8, owner) && owner && ms::fetch(read, owner + 0x1c0, w.assets) && w.assets &&
        w.named == Name::whole) {
        if (ms::fetch(read, w.assets + 8, list))
            w.loaded = in_list(read, list, w.id);
        if (ms::fetch(read, w.assets + 0x10, other) && other) {
            w.other = in_list(read, other, w.id);
            w.other_state_read = ms::fetch(read, other + 0x20, w.other_state);
        }
    }
    read_pending(read, w.wait, car, w);
}

inline const char *listed_text(Listed l) { return l == Listed::yes ? "yes" : l == Listed::no ? "no" : "not readable"; }

inline void name_text(stall_order::Out &o, Name named, const char *name)
{
    if (named == Name::unread && !name[0])
        o.put("not readable");
    else if (named == Name::empty)
        o.put("empty");
    else if (named == Name::whole)
        o.put("%s", name);
    else if (named == Name::unread)
        o.put("%s (not readable past here)", name);
    else
        o.put("%s (no end in %zu characters)", name, kName);
}

inline void waiting_text(stall_order::Out &o, const Car &c, const Waiting &w)
{
    if (c.single)
        o.put("    waiting car part +0x1d0 (car 0x%llx): ", (unsigned long long)w.object);
    else
        o.put("    waiting car #%zu (car 0x%llx): ", c.index, (unsigned long long)w.object);
    if (w.fields)
        o.put("+0x6940 0x%llx%s, +0x6a2c %u, +0x6a30 0x%llx\n", (unsigned long long)w.ask,
              w.ask ? "" : " (the car asks for nothing while this is 0)", unsigned(w.asked), (unsigned long long)w.request);
    else
        o.put("+0x6940, +0x6a2c, +0x6a30 not readable\n");
    o.put("      asset group [car+0xa0+0x5c58]: ");
    name_text(o, w.named, w.name);
    o.put("\n      in the loaded list [assets+8]: %s, in [assets+0x10]: %s", listed_text(w.loaded), listed_text(w.other));
    if (w.other_state_read)
        o.put(" (its state %u)", unsigned(w.other_state));
    o.put(", assets 0x%llx\n", (unsigned long long)w.assets);
    if (!w.pending_read) {
        o.put("      pending loads [car+0x68] 0x%llx: not readable\n", (unsigned long long)w.wait);
        return;
    }
    o.put("      pending loads [car+0x68] 0x%llx: %zu, %zu shown\n", (unsigned long long)w.wait, w.used, w.got);
    for (size_t i = 0; i < w.got; i++) {
        const Pending &p = w.pending[i];
        o.put("        slot %llu%s: key 0x%llx, +0x8 0x%llx, description 0x%llx, group ", (unsigned long long)p.slot,
              p.key == w.object ? " (this car)" : "", (unsigned long long)p.key, (unsigned long long)p.other,
              (unsigned long long)p.description);
        name_text(o, p.named, p.name);
        o.put("\n");
    }
}

// Every waiting car of `cars`; `w` is the caller's scratch. `available` is whether kWaitPatterns all matched.
template <class Read> size_t waiting_report(Read &&read, const Cars &cars, bool available, Waiting &w, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    for (size_t i = 0; i < cars.got; i++) {
        const Car &c = cars.car[i];
        if (!waits_to_load(c))
            continue;
        if (!available) {
            o.put("    what the idle cars wait on: not available on this build\n");
            break;
        }
        read_waiting(read, c.object, w);
        waiting_text(o, c, w);
    }
    return o.size();
}

struct MemoryNow {
    bool system = false;
    uint64_t commit_limit = 0, commit_free = 0, ram_total = 0, ram_free = 0;
    bool video = false;
    uint64_t video_used = 0, video_budget = 0, video_age_s = 0;
};

inline size_t memory_text(const MemoryNow &m, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("  memory at this stall: ");
    const uint64_t used = m.commit_limit - (m.commit_free < m.commit_limit ? m.commit_free : m.commit_limit);
    if (m.system)
        o.put("commit %llu of %llu MiB, free RAM %llu of %llu MiB", (unsigned long long)(used >> 20),
              (unsigned long long)(m.commit_limit >> 20), (unsigned long long)(m.ram_free >> 20),
              (unsigned long long)(m.ram_total >> 20));
    else
        o.put("commit and RAM not available");
    if (m.video)
        o.put(", video memory %llu MiB used of a %llu MiB budget (sampled %llu s before)",
              (unsigned long long)(m.video_used >> 20), (unsigned long long)(m.video_budget >> 20),
              (unsigned long long)m.video_age_s);
    else
        o.put(", video memory not sampled");
    o.put("%s\n", m.system && m.commit_limit && used > m.commit_limit / 100 * 95 ? ". Memory is nearly full" : "");
    return o.size();
}

}
