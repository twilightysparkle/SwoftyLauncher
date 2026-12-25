#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>

// The game window's changes for the log (load_stall.cpp looks once a second on the watchdog's thread): in front or not,
// minimised, its place and size, and whether it has a frame. A report of a freeze is read next to them.

namespace runtime::window_watch {

constexpr int kMaxLines = 200;

struct Look {
    bool front = false, minimised = false, framed = false;
    int x = 0, y = 0, width = 0, height = 0;

    bool operator==(const Look &) const = default;
};

class Watch {
public:
    // The line for a look that differs from the one before; 0 when nothing changed or the process had its lines.
    size_t line(const Look &now, char *out, size_t cap)
    {
        // A minimised window has no place of its own.
        Look l = now;
        if (l.minimised && seen_) {
            l.x = last_.x, l.y = last_.y, l.width = last_.width, l.height = last_.height;
            l.framed = last_.framed;
        }
        if ((seen_ && l == last_) || lines_ >= kMaxLines || !out || !cap)
            return 0;
        const bool first = !seen_;
        seen_ = true;
        last_ = l;
        int n = std::snprintf(out, cap, "[window] the game window %s %s%s, %dx%d at %d,%d, %s%s", first ? "is" : "is now",
                              l.front ? "in front" : "behind another window", l.minimised ? ", minimised" : "", l.width, l.height,
                              l.x, l.y, l.framed ? "with a frame" : "without a frame",
                              ++lines_ == kMaxLines ? " (further changes are not logged)" : "");
        return n < 0 ? 0 : size_t(n) >= cap ? cap - 1 : size_t(n);
    }

private:
    Look last_;
    bool seen_ = false;
    int lines_ = 0;
};

}
