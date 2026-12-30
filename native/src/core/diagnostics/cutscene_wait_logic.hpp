#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <utility>

// Pure logic of the cutscene asset wait log (cutscene_wait.cpp); unit-tested on its own.

namespace runtime::cutscene_wait {

constexpr uint64_t kWaitMs = 60000;
constexpr uint64_t kGapMs = 5000;
constexpr int kReports = 4;
constexpr int kSlots = 16;
constexpr uint64_t kNameMs = 10000;
constexpr size_t kNamed = 3;
constexpr size_t kGroups = 64;
constexpr size_t kScenes = 32;
constexpr size_t kSceneName = 96;
constexpr uint64_t kScenesLock = 0x0;
constexpr uint64_t kScenesBegin = 0x78;
constexpr uint64_t kScenesEnd = 0x80;
constexpr uint64_t kSceneStride = 16;
constexpr uint64_t kSceneNameSlot = 0x28;

// poll() is true once per wait: the set of asset groups `batch` has answered "not loaded" on every poll for kWaitMs,
// with no gap of kGapMs between two polls. A "loaded" answer ends the wait. kReports waits are reported per run. The
// scene preparation wait uses a second tracker, keyed by the cutscene manager and mode, where "loaded" is "not busy".
constexpr size_t kNames = 400;

// A set still waited on: how long it has been asked for, and once named, what it holds (else names is empty).
struct Waited {
    uintptr_t batch = 0, manager = 0;
    uint64_t since = 0, last = 0;
    size_t groups = 0;
    const char *names = "";
};

class Tracker {
public:
    bool poll(uintptr_t batch, bool loaded, uint64_t now, uintptr_t manager = 0)
    {
        Slot *slot = nullptr, *oldest = &slots_[0];
        for (Slot &s : slots_) {
            if (s.batch == batch)
                slot = &s;
            if (s.last < oldest->last)
                oldest = &s;
        }
        if (loaded) {
            if (slot)
                *slot = Slot{};
            return false;
        }
        if (!slot || now - slot->last >= kGapMs) {
            if (!slot)
                slot = oldest;
            *slot = Slot{batch, now, now, false};
            slot->manager = manager;
            return false;
        }
        slot->last = now;
        slot->manager = manager;
        if (slot->said || now - slot->since < kWaitMs || reports_ >= kReports)
            return false;
        slot->said = true;
        reports_++;
        return true;
    }

    // True once per wait, kNameMs in, for kReports waits a run: the caller then reads the set's names for name().
    bool wants_name(uintptr_t batch, uint64_t now)
    {
        for (Slot &s : slots_)
            if (s.batch == batch) {
                if (s.asked || now - s.since < kNameMs || named_ >= kReports)
                    return false;
                s.asked = true;
                named_++;
                return true;
            }
        return false;
    }

    // Keeps printable ASCII only, as much as fits.
    void name(uintptr_t batch, size_t groups, std::string_view names)
    {
        for (Slot &s : slots_)
            if (s.batch == batch) {
                s.groups = groups;
                size_t n = 0;
                for (; n < names.size() && n + 1 < kNames; n++)
                    s.names[n] = names[n] >= 0x20 && names[n] <= 0x7e ? names[n] : '?';
                s.names[n] = 0;
            }
    }

    // Each set waited on for kNameMs or longer. Allocates nothing.
    template <class Each> void waiting(uint64_t now, Each &&each) const
    {
        for (const Slot &s : slots_)
            if (s.batch && now - s.since >= kNameMs)
                each(Waited{s.batch, s.manager, s.since, s.last, s.groups, s.names});
    }

private:
    struct Slot {
        uintptr_t batch = 0;
        uint64_t since = 0, last = 0;
        bool said = false;
        uintptr_t manager = 0;
        size_t groups = 0;
        bool asked = false;
        char names[kNames] = {};
    };
    Slot slots_[kSlots];
    int reports_ = 0, named_ = 0;
};

// The cutscene manager's own record of a set: it loads and tracks the set as one.
struct State {
    bool tracked = false;
    uint8_t loading = 0, loaded = 0, unloading = 0, unloaded = 0;
    uint32_t references = 0;
    int request = -1; // the load request's state (2 is finished), -1 when the set holds no request
};

// Writes the set's state into `out` without allocating.
inline void state_into(const State &s, char *out, size_t cap)
{
    if (!s.tracked) {
        std::snprintf(out, cap, "not tracked (never asked for, or already dropped)");
        return;
    }
    const char *step = s.unloading  ? "unloading"
                       : s.unloaded ? "unloaded"
                       : s.loaded   ? "loaded"
                       : s.loading  ? "loading"
                                    : "not started";
    if (s.request < 0)
        std::snprintf(out, cap, "%s, %u reference(s), no load request held", step, unsigned(s.references));
    else
        std::snprintf(out, cap, "%s, %u reference(s), load request state %d (%s)", step, unsigned(s.references), s.request,
                      s.request == 2 ? "finished" : "not finished");
}

inline std::string state_text(const State &s)
{
    char out[128];
    state_into(s, out, sizeof out);
    return out;
}

// The archive an asset group path names (asset_groups/<p>.assetgroup is 2025_asset_groups/<p>.erp), or "".
inline std::string archive_of(std::string_view group)
{
    constexpr std::string_view root = "asset_groups/", tail = ".assetgroup";
    size_t at = group.find(root);
    if (at == std::string_view::npos || group.size() < at + root.size() + tail.size() ||
        group.substr(group.size() - tail.size()) != tail)
        return {};
    std::string_view rest = group.substr(at + root.size(), group.size() - tail.size() - at - root.size());
    return "2025_asset_groups/" + std::string(rest) + ".erp";
}

inline std::string head_line(const State &s, size_t groups)
{
    return "[cutscene-wait] a cutscene has waited " + std::to_string(kWaitMs / 1000) +
           " s for its assets. The set: " + state_text(s) + ". The game tracks its " + std::to_string(groups) +
           " asset group(s) as one and does not say which of them is unfinished:";
}

// One line of the load-stall report, written without allocating; returns what snprintf does.
inline int waited_line(char *out, size_t cap, const Waited &w, const State &s, uint64_t now)
{
    char state[128];
    state_into(s, state, sizeof state);
    return std::snprintf(out, cap,
                         "    asset group set 0x%llx waited on for %llu s (last asked %llu s ago): %s (%zu group(s)); %s\n",
                         (unsigned long long)w.batch, (unsigned long long)((now - w.since) / 1000),
                         (unsigned long long)((now - w.last) / 1000), w.names[0] ? w.names : "names not read", w.groups, state);
}

inline std::string group_line(size_t index, std::string_view path, std::string_view addon)
{
    std::string out = "[cutscene-wait]   " + std::to_string(index + 1) + ": " +
                      (path.empty() ? std::string("(unreadable)") : std::string(path));
    if (!addon.empty())
        out += " (archive redirected to add-on " + std::string(addon) + ")";
    return out;
}

// One scene of the manager's queue [+0x78,+0x80): the object, its vtable and what vslot +0x28, the name getter the
// game's own "PREPARING SCENE" line uses, points at.
struct Scene {
    bool read = false;
    uint64_t object = 0, vtable = 0, getter = 0;
};

struct Scenes {
    bool read = false;
    size_t total = 0, got = 0;
    Scene scene[kScenes];
};

template <class Read> void read_scenes(Read &&read, uint64_t manager, Scenes &out)
{
    out = Scenes{};
    uint64_t begin = 0, end = 0;
    if (!read(manager + kScenesBegin, &begin, sizeof begin) || !read(manager + kScenesEnd, &end, sizeof end) || end < begin ||
        (end - begin) % kSceneStride || (end - begin) / kSceneStride > 4096)
        return;
    out.read = true;
    out.total = size_t((end - begin) / kSceneStride);
    for (size_t i = 0; i < out.total && i < kScenes; i++) {
        Scene &s = out.scene[i];
        if (!read(begin + i * kSceneStride, &s.object, sizeof s.object))
            break;
        out.got = i + 1;
        s.read = s.object && read(s.object, &s.vtable, sizeof s.vtable) && s.vtable &&
                 read(s.vtable + kSceneNameSlot, &s.getter, sizeof s.getter);
    }
}

template <class Read> std::string scene_name(Read &&read, uint64_t at)
{
    std::string out;
    char c = 0;
    while (at && out.size() < kSceneName && read(at + out.size(), &c, 1) && c)
        out += c;
    for (char &k : out)
        if (static_cast<unsigned char>(k) < 0x20 || static_cast<unsigned char>(k) > 0x7e)
            k = '?';
    return out;
}

inline std::string preparing_head(uint32_t mode, const Scenes &s)
{
    std::string out = "[cutscene-wait] the cutscene manager has been preparing scenes for " + std::to_string(kWaitMs / 1000) +
                      " s (mode " + std::to_string(mode) + "). ";
    if (!s.read)
        return out + "Its scene list is not readable";
    return out + std::to_string(s.total) + " scene(s) queued:";
}

inline std::string scene_line(size_t index, const Scene &s, std::string_view name, uint64_t image)
{
    std::string out = "[cutscene-wait]   scene " + std::to_string(index + 1) + ": ";
    if (!s.read)
        return out + "not readable";
    if (!name.empty())
        return out + std::string(name);
    char v[48];
    if (image && s.vtable >= image && s.vtable - image < 0x20000000)
        std::snprintf(v, sizeof v, "vtable F1_25.exe+0x%llx", (unsigned long long)(s.vtable - image));
    else
        std::snprintf(v, sizeof v, "vtable 0x%llx", (unsigned long long)s.vtable);
    return out + "name not readable, " + v;
}

}
