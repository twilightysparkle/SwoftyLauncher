#pragma once

#include "core/diagnostics/perf/pacing_logic.hpp"

#include <algorithm>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

// Which programs hold the PC's memory: when the profiler logs the memory use lines, the groups they show, and the log-only
// note of when a low memory warning would have appeared. Pure logic; perf_logic_test.cpp pins it. A program is named only
// when it is in KNOWN or TOOLS. Every other program is counted without its name.

namespace perf::memory {

constexpr uint64_t GIB = 1ull << 30, MIB = 1ull << 20;
constexpr uint64_t TIGHT = 6 * GIB, SHORT = 2 * GIB, GROWN = 3 * GIB, WORTH_NAMING = 100 * MIB;
constexpr int MAX_LINES = 5, MAX_WARNINGS = 2;
constexpr size_t MAX_GROUPS = 10;
constexpr double WARN_AFTER = 10;

constexpr std::string_view LAUNCHER = "launcher", WEB_VIEWS = "launcher web views", HELPERS = "launcher helpers";

struct Known {
    std::string_view exe, group;
};

constexpr Known KNOWN[] = {{"swofty-launcher.exe", LAUNCHER},
                           {"f1_25.exe", "second copy of the game"},
                           {"werfault.exe", "Windows error reporting"},
                           {"werfaultsecure.exe", "Windows error reporting"},
                           {"wermgr.exe", "Windows error reporting"},
                           {"onedrive.exe", "OneDrive"},
                           {"onedrive.sync.service.exe", "OneDrive"},
                           {"filecoauth.exe", "OneDrive"},
                           {"chrome.exe", "Chrome"},
                           {"msedge.exe", "Edge"},
                           {"firefox.exe", "Firefox"},
                           {"opera.exe", "Opera"},
                           {"brave.exe", "Brave"},
                           {"vivaldi.exe", "Vivaldi"},
                           {"msedgewebview2.exe", "other web views"},
                           {"discord.exe", "Discord"},
                           {"steam.exe", "Steam"},
                           {"steamwebhelper.exe", "Steam"},
                           {"gameoverlayui64.exe", "Steam"},
                           {"eadesktop.exe", "EA app"},
                           {"eacefsubprocess.exe", "EA app"},
                           {"eabackgroundservice.exe", "EA app"},
                           {"ealocalhostsvc.exe", "EA app"},
                           {"amdchat.exe", "AMD software"},
                           {"radeonsoftware.exe", "AMD software"},
                           {"amdrsserv.exe", "AMD software"},
                           {"amdow.exe", "AMD software"},
                           {"nvidia app.exe", "NVIDIA app"},
                           {"nvidia overlay.exe", "NVIDIA app"},
                           {"nvidia share.exe", "NVIDIA app"}};

struct Process {
    uint32_t pid = 0, parent = 0;
    uint64_t created = 0, private_bytes = 0;
    std::string name;
    bool readable = false;
};

struct Totals {
    uint64_t commit = 0, limit = 0, game = 0, paged_pool = 0, nonpaged_pool = 0, hours_up = 0;
    bool pools_known = false;
};

struct Group {
    std::string name;
    uint64_t bytes = 0;
    unsigned count = 0;
};

struct Holders {
    std::vector<Group> named;
    uint64_t unnamed = 0, largest = 0, readable = 0;
    unsigned unnamed_count = 0, largest_count = 0, unreadable = 0;
};

inline std::string group_of(std::string_view lowered)
{
    for (const Known &k : KNOWN)
        if (k.exe == lowered)
            return std::string(k.group);
    if (pace::known_tool(lowered))
        return std::string(lowered.substr(0, lowered.rfind(".exe")));
    return {};
}

// Whether the launcher started `p`, directly or through programs of its own. A named program, such as a Steam client the
// launcher opened, ends the chain, and so does a parent younger than its child, whose number Windows has given out again.
inline bool from_launcher(const Process &p, const std::unordered_map<uint32_t, const Process *> &by_pid)
{
    const Process *at = &p;
    for (int depth = 0; depth < 16; depth++) {
        auto it = by_pid.find(at->parent);
        if (it == by_pid.end() || it->second == at)
            return false;
        const Process *up = it->second;
        if (up->created && at->created && up->created > at->created)
            return false;
        std::string name = pace::lower(up->name), group = group_of(name);
        if (group == LAUNCHER)
            return true;
        if (!group.empty() && name != "msedgewebview2.exe")
            return false;
        at = up;
    }
    return false;
}

// Whether `p` is the launcher or its command line, or was started by one of them.
inline bool is_launchers(const Process &p, const std::unordered_map<uint32_t, const Process *> &by_pid)
{
    const Process *at = &p;
    for (int depth = 0; depth < 16; depth++) {
        std::string name = pace::lower(at->name), group = group_of(name);
        if (group == LAUNCHER || name == "swofty.exe")
            return true;
        if (!group.empty() && name != "msedgewebview2.exe")
            return false;
        auto it = by_pid.find(at->parent);
        if (it == by_pid.end() || it->second == at || (it->second->created && at->created && it->second->created > at->created))
            return false;
        at = it->second;
    }
    return false;
}

// What one of the launcher's processes is, from its exe's name and full path: an add-on's helper program by the add-on's id,
// which is the folder under `addons` it runs from.
inline std::string launched_as(std::string_view exe, std::string_view path)
{
    std::string name = pace::lower(std::string(exe)), at = pace::lower(std::string(path));
    size_t from = at.rfind("\\addons\\");
    if (from != std::string::npos) {
        from += 8;
        size_t to = at.find('\\', from);
        if (to != std::string::npos && to > from)
            return "helper " + std::string(path.substr(from, to - from));
    }
    if (name == "swofty-launcher.exe")
        return "launcher";
    if (name == "swofty.exe")
        return "cli";
    if (name == "msedgewebview2.exe")
        return "web views";
    if (name == "conhost.exe")
        return "console hosts";
    return "other";
}

inline void add(std::vector<Group> &to, const std::string &name, uint64_t bytes)
{
    auto it = std::find_if(to.begin(), to.end(), [&](const Group &g) { return g.name == name; });
    if (it == to.end())
        it = to.insert(to.end(), Group{name, 0, 0});
    it->bytes += bytes;
    it->count++;
}

inline Holders holders(const std::vector<Process> &all)
{
    Holders h;
    std::unordered_map<uint32_t, const Process *> by_pid;
    for (const Process &p : all)
        by_pid.emplace(p.pid, &p);
    std::vector<Group> unnamed;
    for (const Process &p : all) {
        if (!p.readable) {
            h.unreadable++;
            continue;
        }
        h.readable += p.private_bytes;
        std::string name = pace::lower(p.name), group = group_of(name);
        if (name == "msedgewebview2.exe" && from_launcher(p, by_pid))
            group = WEB_VIEWS;
        else if (group.empty() && from_launcher(p, by_pid))
            group = HELPERS;
        add(group.empty() ? unnamed : h.named, group.empty() ? name : group, p.private_bytes);
    }
    for (const Group &g : unnamed) {
        h.unnamed += g.bytes, h.unnamed_count += g.count;
        if (g.bytes > h.largest)
            h.largest = g.bytes, h.largest_count = g.count;
    }
    std::stable_sort(h.named.begin(), h.named.end(), [](const Group &a, const Group &b) { return a.bytes > b.bytes; });
    return h;
}

inline std::string mib(uint64_t bytes) { return std::to_string(bytes / MIB); }

inline std::string in_processes(unsigned n) { return n > 1 ? " in " + std::to_string(n) : std::string(); }

// The log cuts a line at 2048 bytes, so the entries that do not fit are counted instead.
constexpr size_t LINE_ROOM = 1800;

// Empty when the game sees none of them, as under Wine.
inline std::string launched_line(double secs, std::vector<Group> groups)
{
    if (groups.empty())
        return {};
    std::stable_sort(groups.begin(), groups.end(), [](const Group &a, const Group &b) { return a.bytes > b.bytes; });
    uint64_t total = 0;
    for (const Group &g : groups)
        total += g.bytes;
    std::string out =
        "[perf] last " + pace::num("%.0f", secs) + " s: launcher processes, MiB private commit: " + mib(total) + " in all;";
    for (size_t i = 0; i < groups.size(); i++) {
        std::string entry = (i ? ", " : " ") + groups[i].name + " " + mib(groups[i].bytes) + in_processes(groups[i].count);
        if (out.size() + entry.size() > LINE_ROOM) {
            uint64_t rest = 0;
            for (size_t j = i; j < groups.size(); j++)
                rest += groups[j].bytes;
            return out + ", and " + std::to_string(groups.size() - i) + " more not named (" + mib(rest) + ")";
        }
        out += entry;
    }
    return out;
}

inline std::string holders_line(const char *why, const Totals &t, int64_t since, const Holders &h, double ms)
{
    uint64_t outside = t.commit - std::min(t.commit, t.game);
    std::string out = "[perf] memory use, MiB (" + std::string(why) + "): commit " + mib(t.commit) + "/" + mib(t.limit) +
                      ", game " + mib(t.game) + ", outside the game " + mib(outside);
    if (since)
        out +=
            " (" + std::string(since > 0 ? "+" : "-") + mib(uint64_t(since > 0 ? since : -since)) + " since the last such line)";
    out += ";";
    uint64_t small = 0;
    size_t shown = 0;
    for (const Group &g : h.named) {
        bool ours = g.name == LAUNCHER || g.name == WEB_VIEWS || g.name == HELPERS;
        if (!ours && (g.bytes < WORTH_NAMING || shown >= MAX_GROUPS)) {
            small += g.bytes;
            continue;
        }
        shown++;
        out += " " + g.name + " " + mib(g.bytes) + in_processes(g.count) + ",";
    }
    if (small)
        out += " smaller known programs " + mib(small) + ",";
    out += " other programs " + mib(h.unnamed) + in_processes(h.unnamed_count);
    if (h.largest)
        out += " (the largest " + mib(h.largest) + in_processes(h.largest_count) + ")";
    uint64_t known = h.readable;
    if (t.pools_known) {
        out += "; Windows kernel " + mib(t.paged_pool) + " paged, " + mib(t.nonpaged_pool) + " nonpaged";
        known += t.paged_pool + t.nonpaged_pool;
    }
    out += "; Windows up " + std::to_string(t.hours_up) + " h";
    out += "; not explained " + mib(outside - std::min(outside, known));
    out += "; " + std::to_string(h.unreadable) + " process(es) not readable; read in " + pace::num("%.1f", ms) + " ms";
    return out;
}

// When a memory use line is due: in the first minute, once below TIGHT and once below SHORT of free commit, and when the
// memory outside the game has grown by GROWN since the last line. Growth leaves room for the two that only come once.
struct Watch {
    int lines = 0;
    bool tight = false, low = false;
    uint64_t outside = 0;
    int64_t since = 0;

    const char *due(uint64_t commit, uint64_t limit, uint64_t game)
    {
        if (!limit || lines >= MAX_LINES)
            return nullptr;
        uint64_t free = limit - std::min(limit, commit), now = commit - std::min(commit, game);
        const char *why = nullptr;
        int kept = (tight ? 0 : 1) + (low ? 0 : 1);
        if (!lines)
            why = "first minute";
        else if (free < SHORT && !low)
            why = "less than 2 GB free";
        else if (free < TIGHT && !tight)
            why = "less than 6 GB free";
        else if (now >= outside + GROWN && lines + kept < MAX_LINES)
            why = "3 GB more outside the game";
        if (!why)
            return nullptr;
        tight = tight || free < TIGHT;
        low = low || free < SHORT;
        since = lines ? int64_t(now) - int64_t(outside) : 0;
        outside = now;
        lines++;
        return why;
    }
};

// When a low memory warning would have appeared: free commit below SHORT for WARN_AFTER seconds, at most MAX_WARNINGS times
// a session, and again only after more than TIGHT was free in between. Nothing is shown to the player.
struct Warning {
    int count = 0;
    bool armed = true;
    double low_since = -1;

    bool reading(double now, uint64_t free)
    {
        if (free > TIGHT)
            armed = true;
        if (free >= SHORT) {
            low_since = -1;
            return false;
        }
        if (low_since < 0)
            low_since = now;
        if (!armed || count >= MAX_WARNINGS || now - low_since < WARN_AFTER)
            return false;
        armed = false;
        count++;
        return true;
    }
};

inline std::string warning_line(int count, uint64_t free)
{
    return "[perf] low memory: a warning would have shown now (" + std::to_string(count) + " of " + std::to_string(MAX_WARNINGS) +
           "): " + mib(free) + " MiB of commit free, below " + mib(SHORT) + " MiB for " + pace::num("%.0f", WARN_AFTER) +
           " s; nothing was shown to the player";
}

}
