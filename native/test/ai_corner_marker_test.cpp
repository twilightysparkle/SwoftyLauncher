#include "core/guards/ai/ai_corner_marker_logic.hpp"

#include <cstdio>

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

namespace acm = runtime::ai_corner_marker;

static uint64_t at(const void *p) { return reinterpret_cast<uint64_t>(p); }

int main()
{
    uint64_t marker[1] = {};
    uint64_t gate[0x100 / 8] = {};
    uint64_t line[0x20 / 8] = {};
    uint64_t result[0x50 / 8] = {};

    CHECK(acm::gap(at(result)) == acm::Gap::corner_start_line, "no corner start line behind the car is a gap");
    result[acm::RESULT_CORNER_START / 8] = at(line);
    CHECK(acm::gap(at(result)) == acm::Gap::corner_start_line, "a corner start line without a gate is a gap");
    line[acm::LINE_GATE / 8] = at(gate);
    CHECK(acm::gap(at(result)) == acm::Gap::start_marker, "a start gate without its marker is a gap");
    gate[acm::GATE_SIDE_MARKER / 8] = at(marker);
    CHECK(acm::gap(at(result)) == acm::Gap::none, "complete corner data runs the game's code");

    for (uint64_t &q : result)
        q = 0x1111111111111111ull;
    acm::no_side_marker(at(result));
    auto *bytes = reinterpret_cast<const uint8_t *>(result);
    uint32_t ahead, after;
    std::memcpy(&ahead, bytes + acm::RESULT_SIDE_MARKER_AHEAD, 4);
    std::memcpy(&after, bytes + acm::RESULT_SIDE_MARKER_AHEAD + 4, 4);
    float distance;
    std::memcpy(&distance, &ahead, 4);
    CHECK(result[acm::RESULT_SIDE_MARKER / 8] == 0, "no marker is stored");
    CHECK(ahead == 0x7e967699 && distance == 1e38f, "its distance ahead is the game's 1e38");
    CHECK(result[acm::RESULT_CORNER_START / 8] == 0x1111111111111111ull && after == 0x11111111,
          "nothing else in the result changes");
    return failures ? 1 : 0;
}
