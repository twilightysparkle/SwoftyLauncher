#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string_view>

// Whether the game's window answers Windows while the game starts (load_stall.cpp asks four times a second on the
// watchdog's thread, until the main menu or a session). Windows calls a window "not responding" when its thread has taken no
// message for 5 s, and a player who closes one ends the process without a word in the log: a room host's game ended with
// 0xcfffffff 6.5 s after its window class was registered, and nothing said whether its window had stopped answering. The
// line says since when, and whether the window's thread was in the game's Present, in our paint before it or elsewhere.
// A good start can stop answering for a while too, so a line alone is no fault. Every change before the first Present
// is logged, with how long the silence lasted and whether the window was in front.
//
// While the window is silent the launcher tells the player that the game is still loading (swofty\not_responding.json),
// for a minute at most: a longer silence is a freeze, which frozen_notice.cpp tells.

namespace runtime::start_watch {

constexpr uint64_t kFirstRepeatMs = 5000;
constexpr int kMaxLines = 6;
constexpr int kMaxEarlyLines = 60;
constexpr uint64_t kTellMs = 60000;

enum class Place { elsewhere, paint, present };

struct Look {
    uint64_t now = 0;
    bool window = false, hung = false, front = false;
    Place place = Place::elsewhere;
    uint64_t place_ms = 0;
    bool presented = true;
};

inline bool start_over(std::string_view screen) { return screen == "fe_home" || screen == "f1_world_activity_container"; }

class Watch {
public:
    void end() { over_ = true; }
    bool over() const { return over_; }

    // Whether the player is told that the game is still loading: from the look that finds the window silent until it
    // answers, for kTellMs at most.
    bool tell(uint64_t now) const { return !over_ && hung_ && now - silent_from_ < kTellMs; }

    // The line for this look; 0 when there is nothing new. A window that stays silent is logged again after 5, 10, 20 s
    // and so on. The last line a process gets is kept for a window that is silent.
    size_t line(const Look &l, char *out, size_t cap)
    {
        if (over() || !l.window || !out || !cap)
            return 0;
        if (!l.hung) {
            const bool was = hung_;
            const uint64_t silent = l.now - answered_;
            hung_ = false;
            answered_ = l.now;
            if (!was || full(l, 1))
                return 0;
            return wrote(l,
                         std::snprintf(out, cap, "[start] the game window answers again after %.1f s, %s%s",
                                       double(silent) / 1000, where_is(l), before(l)),
                         cap);
        }
        if (!hung_) {
            hung_ = true;
            silent_from_ = l.now;
            if (!answered_)
                answered_ = l.now;
            wait_ = kFirstRepeatMs;
        } else if (l.now < next_) {
            return 0;
        } else {
            wait_ *= 2;
        }
        next_ = l.now + wait_;
        if (full(l, 0))
            return 0;
        char where[96];
        if (l.place == Place::elsewhere)
            std::snprintf(where, sizeof where, "not in Present or the overlay's paint");
        else
            std::snprintf(where, sizeof where, "in %s for %.1f s",
                          l.place == Place::present ? "the game's Present" : "the overlay's paint", double(l.place_ms) / 1000);
        return wrote(l,
                     std::snprintf(out, cap,
                                   "[start] the game window does not respond (Windows' own check; last seen answering %.1f s "
                                   "ago), %s; its thread is %s%s",
                                   double(l.now - answered_) / 1000, where_is(l), where, before(l)),
                     cap);
    }

private:
    static const char *where_is(const Look &l) { return l.front ? "in front" : "behind another window"; }
    static const char *before(const Look &l) { return l.presented ? "" : ", before the first Present"; }

    // `keep` lines are kept back for a window that is silent, so the last line a process gets is one of those.
    bool full(const Look &l, int keep) const
    {
        return l.presented ? lines_ >= kMaxLines - keep : early_ >= kMaxEarlyLines - keep;
    }

    size_t wrote(const Look &l, int n, size_t cap)
    {
        (l.presented ? lines_ : early_)++;
        return n < 0 ? 0 : std::min(size_t(n), cap - 1);
    }

    uint64_t answered_ = 0, silent_from_ = 0, next_ = 0, wait_ = 0;
    int lines_ = 0, early_ = 0;
    bool hung_ = false, over_ = false;
};

}
