#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>

// Pure logic of the cutscene asset wait log (cutscene_wait.cpp); unit-tested on its own.

namespace runtime::cutscene_wait {

constexpr uint64_t kWaitMs = 60000;
constexpr uint64_t kGapMs = 5000;
constexpr int kReports = 4;
constexpr int kSlots = 16;
constexpr size_t kGroups = 64;

// poll() is true once per wait: the set of asset groups `batch` has answered "not loaded" on every poll for kWaitMs,
// with no gap of kGapMs between two polls. A "loaded" answer ends the wait. kReports waits are reported per run.
class Tracker {
public:
    bool poll(uintptr_t batch, bool loaded, uint64_t now)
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
            return false;
        }
        slot->last = now;
        if (slot->said || now - slot->since < kWaitMs || reports_ >= kReports)
            return false;
        slot->said = true;
        reports_++;
        return true;
    }

private:
    struct Slot {
        uintptr_t batch = 0;
        uint64_t since = 0, last = 0;
        bool said = false;
    };
    Slot slots_[kSlots];
    int reports_ = 0;
};

// The cutscene manager's own record of a set: it loads and tracks the set as one.
struct State {
    bool tracked = false;
    uint8_t loading = 0, loaded = 0, unloading = 0, unloaded = 0;
    uint32_t references = 0;
    int request = -1; // the load request's state (2 is finished), -1 when the set holds no request
};

inline std::string state_text(const State &s)
{
    if (!s.tracked)
        return "not tracked (never asked for, or already dropped)";
    std::string out = s.unloading  ? "unloading"
                      : s.unloaded ? "unloaded"
                      : s.loaded   ? "loaded"
                      : s.loading  ? "loading"
                                   : "not started";
    out += ", " + std::to_string(s.references) + " reference(s)";
    if (s.request < 0)
        out += ", no load request held";
    else
        out += ", load request state " + std::to_string(s.request) + (s.request == 2 ? " (finished)" : " (not finished)");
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

inline std::string group_line(size_t index, std::string_view path, std::string_view addon)
{
    std::string out = "[cutscene-wait]   " + std::to_string(index + 1) + ": " +
                      (path.empty() ? std::string("(unreadable)") : std::string(path));
    if (!addon.empty())
        out += " (archive redirected to add-on " + std::string(addon) + ")";
    return out;
}

}
