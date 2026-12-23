#include "core/guards/ai/ai_merge_line_logic.hpp"

#include <cstdio>
#include <cstring>
#include <vector>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace aml = runtime::ai_merge_line;

struct Corner {
    float key, distance;
    uint32_t direction;
};

struct Found {
    int corner;
    aml::Limit limit;
    uint32_t steps;
};

// The game's walk on a closed line of `length`: the next corner is the first whose key is past this one's distance,
// with the first corner again one length on.
static Found search(const std::vector<Corner> &line, int from, uint32_t wanted, float length, bool guarded)
{
    aml::Walk walk;
    const uint32_t entries = uint32_t(line.size()) + 1;
    int at = from;
    for (uint32_t i = 0; i < 100000; ++i) {
        if (line[size_t(at)].direction == wanted)
            return {at, aml::Limit::none, walk.steps};
        const float distance = line[size_t(at)].distance;
        int next = -1;
        for (size_t k = 0; k < line.size() && next < 0; ++k)
            if (line[k].key > distance)
                next = int(k);
        if (next < 0 && line[0].key + length > distance)
            next = 0;
        if (next < 0)
            return {-1, aml::Limit::none, walk.steps};
        if (guarded) {
            const aml::Limit limit = aml::advance(walk, entries, distance, length);
            if (limit != aml::Limit::none)
                return {-1, limit, walk.steps};
        }
        at = next;
    }
    return {-2, aml::Limit::none, 100000};
}

static std::vector<Corner> corners(const std::vector<uint32_t> &directions)
{
    std::vector<Corner> line;
    for (size_t i = 0; i < directions.size(); ++i)
        line.push_back({100.0f + 500.0f * float(i), 100.0f + 500.0f * float(i), directions[i]});
    return line;
}

static bool unchanged(const std::vector<Corner> &line, float length)
{
    for (int from = 0; from < int(line.size()); ++from)
        for (uint32_t wanted : {0u, 2u}) {
            const Found game = search(line, from, wanted, length, false), ours = search(line, from, wanted, length, true);
            if (game.corner < 0 || ours.corner != game.corner || ours.limit != aml::Limit::none)
                return false;
        }
    return true;
}

int main()
{
    const float length = 6000.0f;

    const auto one_way = corners({2, 2, 2, 2, 2, 2});
    CHECK(search(one_way, 0, 0, length, false).corner == -2, "the game's walk never ends on a line that turns one way");
    const Found ended = search(one_way, 3, 0, length, true);
    CHECK(ended.corner == -1 && ended.limit != aml::Limit::none && ended.steps <= one_way.size() + 2,
          "with the guard it takes the no next corner exit within one pass");

    CHECK(unchanged(corners({0, 2, 2, 2, 2, 2, 2, 2}), length),
          "a line with both directions gives the same corner from anywhere");
    CHECK(unchanged(corners({2, 0, 0, 2, 0, 2, 0, 2, 0, 2, 0, 2}), length), "so does a line that alternates");

    auto stuck = corners({2, 2, 2, 0, 2, 2});
    stuck[2].distance = stuck[1].distance;
    CHECK(search(stuck, 0, 0, length, false).corner == -2, "a corner that does not move the walk on never ends it");
    const Found standing = search(stuck, 0, 0, length, true);
    CHECK(standing.corner == -1 && standing.limit == aml::Limit::list, "the pass over the list ends a standing walk");

    auto back = corners({2, 2, 2, 2, 2, 0});
    back[3].distance = 0;
    CHECK(search(back, 0, 0, length, false).corner == -2, "a corner with no distance sends the walk back to the start for ever");
    CHECK(search(back, 0, 0, length, true).corner == -1, "and the guard ends it, with both directions on the line");

    std::vector<Corner> many;
    for (int i = 0; i < 40; ++i)
        many.push_back({100.0f + 100.0f * float(i), 100.0f + 100.0f * float(i), 2});
    many[3].distance = 0;
    const Found looped = search(many, 0, 0, length, true);
    CHECK(looped.limit == aml::Limit::list || looped.limit == aml::Limit::length, "a loop in a long list ends");

    aml::Walk round;
    CHECK(aml::advance(round, 40, 100, 1000) == aml::Limit::none && aml::advance(round, 40, 900, 1000) == aml::Limit::none &&
              aml::advance(round, 40, 100, 1000) == aml::Limit::none && aml::advance(round, 40, 900, 1000) == aml::Limit::length,
          "more than one line length ends the walk before the list is used up");

    aml::Walk huge;
    aml::Limit limit = aml::Limit::none;
    while (limit == aml::Limit::none)
        limit = aml::advance(huge, UINT32_MAX - 1, 0, 0);
    CHECK(limit == aml::Limit::cap && huge.steps == aml::STEP_CAP + 1, "a count that cannot be right is capped");

    uint8_t node[2][0x40] = {};
    node[0][aml::NODE_DIRECTION] = 2;
    uint64_t nodes[4] = {0, reinterpret_cast<uint64_t>(node[0]), reinterpret_cast<uint64_t>(node[1]), 0};
    auto read = [](uint64_t at, void *out, size_t n) {
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    };
    CHECK(aml::directions(read, reinterpret_cast<uint64_t>(nodes), 3).text() == "2 x1, 0 x1, unread x1",
          "the line counts the list's +0x28 values");
    return failures ? 1 : 0;
}
