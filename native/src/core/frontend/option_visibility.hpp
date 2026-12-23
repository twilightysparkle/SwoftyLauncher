#pragma once

#include <algorithm>
#include <cstddef>
#include <vector>

namespace frontend::option_visibility {

constexpr size_t none = size_t(-1);

struct Test {
    size_t source, state;
    bool negate;
};

struct Row {
    size_t option; // Manifest index, or none for an informational row.
    bool heading;
};

template <class Options> bool matches(const Options &options, size_t i)
{
    if (i == none)
        return true;
    if (i >= options.size() || options[i].tests.size() > 4)
        return false;
    for (auto &t : options[i].tests) {
        if (t.source >= options.size() || t.state >= options[t.source].commands.size() ||
            (size_t(options[t.source].current) == t.state) == t.negate)
            return false;
    }
    return true;
}

// Row identities never change. The viewport includes headers, but focus, hit
// testing and edits only address actual rows. Keep this independent of F1.
struct Viewport {
    size_t cursor = none, top = 0;
    std::vector<bool> rows, headings;
    std::vector<size_t> visible;

    bool shown(size_t i) const { return i < rows.size() && rows[i]; }

    bool move(size_t row, int dir)
    {
        if (!shown(row))
            return false;
        auto it = std::lower_bound(visible.begin(), visible.end(), row);
        if (dir < 0 && it != visible.begin())
            --it;
        if (dir > 0 && it + 1 != visible.end())
            ++it;
        cursor = *it;
        return true;
    }

    template <class Options> void update(const std::vector<Row> &layout, size_t capacity, const Options &options)
    {
        rows.assign(layout.size(), false);
        headings.assign(layout.size(), false);
        visible.clear();
        std::vector<size_t> positions, titles;
        size_t pending = none, count = 0;
        for (size_t i = 0; i < layout.size(); ++i) {
            if (layout[i].heading)
                pending = i;
            if (!matches(options, layout[i].option))
                continue;
            visible.push_back(i);
            titles.push_back(pending);
            if (pending != none)
                ++count;
            pending = none;
            positions.push_back(count++);
        }
        if (visible.empty() || capacity < 2) {
            cursor = none;
            top = 0;
            return;
        }
        // Prefer the next surviving row, then the previous one at the end.
        auto it = cursor == none ? visible.begin() : std::lower_bound(visible.begin(), visible.end(), cursor);
        if (it == visible.end())
            --it;
        cursor = *it;
        size_t index = size_t(it - visible.begin());
        size_t last = positions[index];
        size_t first = last - (titles[index] != none);
        if (top > first)
            top = first;
        if (top + capacity <= last)
            top = last + 1 - capacity;
        if (top + capacity > count)
            top = count > capacity ? count - capacity : 0;
        for (size_t j = 0; j < visible.size(); ++j) {
            size_t pos = positions[j];
            if (pos < top || pos >= top + capacity)
                continue;
            rows[visible[j]] = true;
            if (titles[j] != none && pos > top)
                headings[titles[j]] = true;
        }
    }
};

}
