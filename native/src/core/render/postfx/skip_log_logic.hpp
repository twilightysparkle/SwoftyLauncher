#pragma once
#include "core/render/postfx/frame_logic.hpp"

#include <cstdint>
#include <cstdio>

// What the game's lists of a frame did with the watched resources, kept for the frame and the one before it so a
// frame that loses its passes can be explained. The record is fixed in size: nothing allocates while frames run.
namespace render::postfx {

inline constexpr unsigned SKIP_LISTS = 16, SKIP_DEPTH_LISTS = 8, SKIP_REASONS = 3, SKIP_SESSION_BLOCKS = 6;

enum ShapeBit : uint16_t {
    SHAPE_PICTURE = 1,
    SHAPE_UI = 2,
    SHAPE_PASSES = 4,
    SHAPE_BACK = 8,
    SHAPE_HUDLESS = 16,
    SHAPE_DEPTH = 32,
    SHAPE_DREW = 64,
    SHAPE_LEFT = 128,
    SHAPE_CLOSED = 256,
    SHAPE_BOUND = 512,
    SHAPE_COMPUTE = 1024,
    SHAPE_BETWEEN_BEFORE = 2048,
    SHAPE_BETWEEN_AFTER = 4096
};

// One list: its place among the frame's submitted lists, and each resource's state as the list left it.
struct ListShape {
    uint32_t back_state = 0, hudless_state = 0, depth_state = 0;
    uint16_t at = 0, back = 0, bits = 0;
};

struct FrameShape {
    unsigned submitted = 0, kept = 0, left_out = 0;
    ListShape lists[SKIP_LISTS];

    // Lists that only move the depth buffer are many, so they leave room for the others.
    void keep(const ListShape &list)
    {
        const bool depth_only = !(list.bits & (SHAPE_PICTURE | SHAPE_PASSES | SHAPE_BACK | SHAPE_HUDLESS));
        if (kept < (depth_only ? SKIP_DEPTH_LISTS : SKIP_LISTS))
            lists[kept++] = list;
        else
            left_out++;
    }
};

struct FrameShapes {
    FrameShape frames[2];
    unsigned current = 0;

    FrameShape &now() { return frames[current]; }
    const FrameShape &now() const { return frames[current]; }
    const FrameShape &before() const { return frames[current ^ 1]; }
    void close()
    {
        current ^= 1;
        now().submitted = now().kept = now().left_out = 0;
    }
};

// One block a count window for each reason the lists can explain, and SKIP_SESSION_BLOCKS of each in a session.
struct SkipBlocks {
    unsigned window = 0, told[SKIP_REASONS] = {};

    bool take(Idle why)
    {
        const unsigned i = why == IDLE_UI_TOGETHER ? 0 : why == IDLE_NO_PICTURE ? 1 : why == IDLE_UNPLACED ? 2 : SKIP_REASONS;
        if (i == SKIP_REASONS || (window & (1u << i)) || told[i] >= SKIP_SESSION_BLOCKS)
            return false;
        window |= 1u << i;
        told[i]++;
        return true;
    }

    void next_window() { window = 0; }
};

inline void shape_line(char *out, size_t size, const ListShape &l)
{
    char back[32] = "-", hudless[16] = "-", depth[16] = "-";
    if (l.bits & SHAPE_BACK)
        snprintf(back, sizeof back, "%04x 0x%x", unsigned(l.back), unsigned(l.back_state));
    if (l.bits & SHAPE_HUDLESS)
        snprintf(hudless, sizeof hudless, "0x%x", unsigned(l.hudless_state));
    if (l.bits & SHAPE_DEPTH)
        snprintf(depth, sizeof depth, "0x%x", unsigned(l.depth_state));
    auto word = [&](ShapeBit bit, const char *text) { return l.bits & bit ? text : ""; };
    snprintf(out, size, "[postfx]   list %u: back %s, hud-less %s, depth %s%s%s%s%s%s%s%s%s%s%s", unsigned(l.at), back, hudless,
             depth, word(SHAPE_PICTURE, ", picture"), word(SHAPE_UI, ", ui"), word(SHAPE_PASSES, ", has the passes"),
             word(SHAPE_DREW, ", starts the back buffer"), word(SHAPE_LEFT, ", takes the back buffer to a read"),
             word(SHAPE_CLOSED, ", closes the step"), word(SHAPE_BOUND, ", back buffer bound at the close"),
             word(SHAPE_COMPUTE, ", not a direct list"), word(SHAPE_BETWEEN_BEFORE, ", passes before it"),
             word(SHAPE_BETWEEN_AFTER, ", passes after it"));
}

// The block for one skipped frame: a header, then the lists of that frame and of the one before it, a line each.
template <class Log> void skip_block(unsigned frame, Idle why, const FrameShapes &shapes, Log &&log)
{
    char line[320];
    snprintf(line, sizeof line, "[postfx] skipped frame %u: %s", frame, idle_text(why));
    log(line);
    auto one = [&](const char *which, const FrameShape &f) {
        snprintf(line, sizeof line, "[postfx]  %s: %u list(s) submitted, %u shown, %u left out", which, f.submitted, f.kept,
                 f.left_out);
        log(line);
        for (unsigned i = 0; i < f.kept; i++) {
            shape_line(line, sizeof line, f.lists[i]);
            log(line);
        }
    };
    one("that frame", shapes.now());
    one("the frame before", shapes.before());
}

}
