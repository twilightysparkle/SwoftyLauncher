#pragma once
#include <cstddef>
#include <cstdint>
#include <string>

namespace runtime::ai_merge_line {

// A line's corner list holds a handful of entries, so a walk this long means the entry count itself is wrong.
inline constexpr uint32_t STEP_CAP = 1024;
inline constexpr float LENGTH_SLACK = 1.0f;
inline constexpr uint32_t NODE_DIRECTION = 0x28;

enum class Limit { none, list, length, cap };

struct Walk {
    uint32_t steps = 0;
    float last = 0, travelled = 0;
};

// One step of the game's walk: it leaves the corner at `distance` for the next one in the list. A walk that ends by
// itself visits each entry once and stays inside one line length, so neither limit is reached by it. A backward step
// is the list coming round, past the end of the line or to a corner already left.
inline Limit advance(Walk &w, uint32_t entries, float distance, float length)
{
    if (w.steps) {
        float ahead = distance - w.last;
        if (ahead < -LENGTH_SLACK)
            ahead += length;
        if (ahead > 0)
            w.travelled += ahead;
    }
    w.last = distance;
    ++w.steps;
    if (w.steps > STEP_CAP)
        return Limit::cap;
    if (w.steps > entries + 1)
        return Limit::list;
    if (length > 0 && w.travelled > length + LENGTH_SLACK)
        return Limit::length;
    return Limit::none;
}

inline const char *describe(Limit l)
{
    switch (l) {
    case Limit::list:
        return "one full pass over the corner list";
    case Limit::length:
        return "one line length";
    case Limit::cap:
        return "the 1024 step cap";
    default:
        return "no limit";
    }
}

struct Values {
    static constexpr uint32_t KINDS = 6;
    uint32_t value[KINDS] = {}, count[KINDS] = {};
    uint32_t kinds = 0, other = 0, unread = 0;

    void add(uint32_t v)
    {
        for (uint32_t i = 0; i < kinds; ++i)
            if (value[i] == v) {
                ++count[i];
                return;
            }
        if (kinds == KINDS) {
            ++other;
            return;
        }
        value[kinds] = v;
        count[kinds++] = 1;
    }

    std::string text() const
    {
        std::string s;
        auto part = [&](const std::string &p) { s += (s.empty() ? "" : ", ") + p; };
        for (uint32_t i = 0; i < kinds; ++i)
            part(std::to_string(value[i]) + " x" + std::to_string(count[i]));
        if (other)
            part("other x" + std::to_string(other));
        if (unread)
            part("unread x" + std::to_string(unread));
        return s.empty() ? "none" : s;
    }
};

// The corner list's node pointers, at nodes[1..entries].
template <class Read> Values directions(Read read, uint64_t nodes, uint32_t entries)
{
    Values out;
    for (uint32_t i = 1; i <= entries && i <= STEP_CAP; ++i) {
        uint64_t node = 0;
        uint32_t direction = 0;
        if (read(nodes + uint64_t(i) * sizeof node, &node, sizeof node) && node &&
            read(node + NODE_DIRECTION, &direction, sizeof direction))
            out.add(direction);
        else
            ++out.unread;
    }
    return out;
}

}
