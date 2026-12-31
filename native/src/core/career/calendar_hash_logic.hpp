#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// A saved activity carries its stat id and a second number the game looks it up by, taken to be the FNV-1a-32 of its
// row's label. This counts how often the number READ from the save is that hash for the race weekends, so the logs show
// whether it is before anything relies on it.

namespace career::calendar_hash {

constexpr size_t MAX_SAVED = 4096;
constexpr size_t MAX_SHOWN = 3;

inline uint32_t name_hash(std::string_view name)
{
    uint32_t h = 0x811c9dc5u;
    for (char c : name)
        h = (h ^ uint8_t(c)) * 0x1000193u;
    return h;
}

// The stat id and number of each activity as the save holds them.
using Saved = std::set<std::pair<uint16_t, uint32_t>>;
// The labels of the live race weekend rows, by stat id.
using Rows = std::map<uint16_t, std::vector<std::string>>;

struct Result {
    size_t weekends = 0, equal = 0, differ = 0, no_row = 0, not_saved = 0;
    std::string differing;
};

// `on_calendars` holds the numbers of the race weekends on the loaded calendars: a saved activity with one of them is a
// race weekend. `not_saved` counts those no saved activity has.
inline Result compare(const Saved &saved, const std::set<uint32_t> &on_calendars, const Rows &rows)
{
    Result out;
    std::set<uint32_t> found;
    size_t shown = 0;
    for (const auto &[stat, number] : saved) {
        if (!on_calendars.count(number))
            continue;
        found.insert(number);
        ++out.weekends;
        auto row = rows.find(stat);
        if (row == rows.end() || row->second.empty()) {
            ++out.no_row;
            continue;
        }
        bool equal = false;
        for (const std::string &label : row->second)
            equal = equal || name_hash(label) == number;
        if (equal) {
            ++out.equal;
            continue;
        }
        ++out.differ;
        if (shown == MAX_SHOWN)
            continue;
        ++shown;
        const std::string &label = row->second.front();
        char text[192];
        snprintf(text, sizeof text, " [stat id %u: saved %08x, label %08x (%.96s)]", unsigned(stat), number, name_hash(label),
                 label.c_str());
        out.differing += text;
    }
    out.not_saved = on_calendars.size() - found.size();
    return out;
}

}
