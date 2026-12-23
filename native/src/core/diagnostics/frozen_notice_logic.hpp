#pragma once

#include "core/diagnostics/session_freeze_logic.hpp"

#include <cstdint>

// When the player is told that the game has frozen (frozen_notice.cpp). The freeze report (session_freeze_logic.hpp)
// comes after 6 s, as a log can be wrong about a freeze; a message to the player can't, so this waits longer.
//
// Of 147 deadlock warnings the game logged in players' sent logs (about 15 s without a frame), 60 froze only for a
// while. In a running race 2 of 33 drew again later than 15 s after the warning, and 19 never did: kRaceMs. Loads and
// menus on PCs short of memory take longer: 6 of 114 drew again later than 45 s after it, and 30 never did: kLoadMs.
//
// Once told, it stands until the game draws a frame or is asked to close. The time this watch's own thread was busy
// with a stall report is not a stopped process (busy).

namespace runtime::frozen_notice {

constexpr uint64_t kRaceMs = 30000;
constexpr uint64_t kLoadMs = 60000;

class Judge {
public:
    // The time since the last frame once the player should be told, else 0. `race` is a running session outside a
    // loading screen.
    uint64_t poll(const session_freeze::Look &l, bool race)
    {
        bool gap = polled_at_ && (l.now < polled_at_ || l.now - polled_at_ > session_freeze::kPollGapMs);
        if (!polled_at_ || gap || l.debugger)
            floor_ = l.now;
        polled_at_ = l.now;
        if (l.away && !away_)
            away_since_ = l.now;
        if (!l.away && away_ && away_since_ <= l.frame_at + session_freeze::kAwaySlackMs)
            floor_ = l.now;
        away_ = l.away;
        if (!l.frame_at || l.closing || l.debugger || (told_ && l.frame_at != told_)) {
            told_ = 0;
            return 0;
        }
        if (told_)
            return since(l.now, l.frame_at);
        if (away_ && away_since_ <= l.frame_at + session_freeze::kAwaySlackMs)
            return 0;
        if (since(l.now, l.frame_at > floor_ ? l.frame_at : floor_) < (race ? kRaceMs : kLoadMs))
            return 0;
        told_ = l.frame_at;
        return since(l.now, l.frame_at);
    }

    void busy(uint64_t now)
    {
        if (polled_at_)
            polled_at_ = now;
    }

private:
    uint64_t polled_at_ = 0, floor_ = 0, away_since_ = 0, told_ = 0;
    bool away_ = false;

    static uint64_t since(uint64_t now, uint64_t at) { return now > at ? now - at : 0; }
};

}
