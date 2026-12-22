#pragma once

#include <cstdint>

namespace runtime::ai_speed_walk {

// Segments in a row with no speed gained, and segments in all, after which a walk ends.
constexpr uint32_t STALLED_SEGMENTS = 64;
constexpr uint32_t MAX_SEGMENTS = 1024;

struct Walk {
    float best = 0;
    uint32_t segments = 0;
    uint32_t stalled = 0;
};

// Counts one finished segment that ended at `speed`. True when the walk cannot reach `target` and has to end. False when
// the game's own test (target > speed) ends it, which it also does when either is not a number.
inline bool give_up(Walk &w, float speed, float target)
{
    if (!(target > speed))
        return false;
    w.segments++;
    if (w.segments == 1 || speed > w.best) {
        w.best = speed;
        w.stalled = 0;
    } else {
        w.stalled++;
    }
    return w.stalled >= STALLED_SEGMENTS || w.segments >= MAX_SEGMENTS;
}

}
