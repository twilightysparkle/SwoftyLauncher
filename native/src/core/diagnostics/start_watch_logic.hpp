#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string_view>

// Whether the game's window answers Windows while the game starts (load_stall.cpp asks four times a second on the
// watchdog's thread, until a session or 30 s of the main menu, and on for a minute while the window is silent then). Windows calls a window "not responding" when its thread has taken no
// message for 5 s, and a player who closes one ends the process without a word in the log: a room host's game ended with
// 0xcfffffff 6.5 s after its window class was registered, and nothing said whether its window had stopped answering. The
// line says since when, and whether the window's thread was in the game's Present, in our paint before it or elsewhere.
// A good start can stop answering for a while too, so a line alone is no fault. Every change before the first Present
// is logged, with how long the silence lasted and whether the window was in front. Windows says so only after the window
// has taken no message for kHungMs, so a silence is counted from that long before the first look that found it.
//
// While the window is silent the launcher tells the player that the game is still loading (swofty\not_responding.json),
// for a minute at most: a longer silence is a freeze, which frozen_notice.cpp tells.

namespace runtime::start_watch {

constexpr uint64_t kHungMs = 5000;
constexpr uint64_t kFirstRepeatMs = 5000;
constexpr int kMaxLines = 6;
constexpr int kMaxEarlyLines = 60;
constexpr uint64_t kTellMs = 60000;
constexpr uint64_t kAfterMenuMs = 30000;
constexpr uint64_t kRunOnMs = 60000;

enum class Place { elsewhere, paint, present };

struct Look {
    uint64_t now = 0;
    bool window = false, hung = false, front = false;
    Place place = Place::elsewhere;
    uint64_t place_ms = 0;
    bool presented = true;
    // The last timed step of the start that finished, on whichever thread, or nothing.
    const char *after = nullptr;
};

inline bool start_over(std::string_view screen) { return screen == "fe_home" || screen == "f1_world_activity_container"; }

// Whether the watch is due to end: a session is running, or the main menu has been up for kAfterMenuMs (menu_at is when
// it appeared, 0 before).
inline bool watch_due(bool session, uint64_t menu_at, uint64_t now)
{
    return session || (menu_at && now - menu_at >= kAfterMenuMs);
}

class Watch {
public:
    bool over() const { return over_; }

    // Ends a watch that is due. A silence still open keeps it going until the window answers, for kRunOnMs at most. A
    // line is written when the last one written said the window does not respond.
    size_t finish(bool due, uint64_t now, char *out, size_t cap)
    {
        if (over() || !due || !out || !cap)
            return 0;
        if (!due_from_)
            due_from_ = now;
        if (hung_ && now - due_from_ < kRunOnMs)
            return 0;
        over_ = true;
        if (!said_silent_)
            return 0;
        const int n =
            hung_ ? std::snprintf(out, cap, "[start] the game window watch stops with the window still silent after %.1f s",
                                  double(now - since_) / 1000)
                  : std::snprintf(out, cap, "[start] the game window answers again, said as the watch stops");
        return n < 0 ? 0 : std::min(size_t(n), cap - 1);
    }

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
            const uint64_t silent = l.now - since_;
            hung_ = false;
            if (!was || full(l, 1))
                return 0;
            said_silent_ = false;
            return wrote(l,
                         std::snprintf(out, cap, "[start] the game window answers again after %.1f s, %s%s%s%s",
                                       double(silent) / 1000, where_is(l), before(l), step(l), l.after ? l.after : ""),
                         cap);
        }
        if (!hung_) {
            hung_ = true;
            silent_from_ = l.now;
            since_ = l.now > kHungMs ? l.now - kHungMs : 0;
            wait_ = kFirstRepeatMs;
        } else if (l.now < next_) {
            return 0;
        } else {
            wait_ *= 2;
        }
        next_ = l.now + wait_;
        if (full(l, 0))
            return 0;
        said_silent_ = true;
        char where[96];
        if (l.place == Place::elsewhere)
            std::snprintf(where, sizeof where, "not in Present or the overlay's paint");
        else
            std::snprintf(where, sizeof where, "in %s for %.1f s",
                          l.place == Place::present ? "the game's Present" : "the overlay's paint", double(l.place_ms) / 1000);
        return wrote(l,
                     std::snprintf(out, cap,
                                   "[start] the game window does not respond (Windows' own check; silent for about %.1f s), "
                                   "%s; its thread is %s%s%s%s",
                                   double(l.now - since_) / 1000, where_is(l), where, before(l), step(l), l.after ? l.after : ""),
                     cap);
    }

private:
    static const char *where_is(const Look &l) { return l.front ? "in front" : "behind another window"; }
    static const char *before(const Look &l) { return l.presented ? "" : ", before the first Present"; }
    static const char *step(const Look &l) { return l.after ? "; the last step done, on any thread: " : ""; }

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

    uint64_t since_ = 0, silent_from_ = 0, next_ = 0, wait_ = 0, due_from_ = 0;
    int lines_ = 0, early_ = 0;
    bool hung_ = false, over_ = false, said_silent_ = false;
};

}
