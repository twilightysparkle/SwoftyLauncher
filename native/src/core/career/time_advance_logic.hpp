#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>

// When a time advance in the career hub has stopped (time_advance.cpp). Healthy advances move a day, and a co-op one
// gets both players ready 10-11 s after it begins. A stopped one raises no hang signal and leaves the flow in
// StateTeamHQTimeAdvance, so nothing else in the log says it happened.
//
// The only progress counted is the career day: screens and flow transitions come from a player waiting, too. Time the day
// does not read, and time without a frame's look, is left out. In one advance the line at kFirstMs is written once, so
// popups read slowly leave the later lines for a real stop, and the line at kSecondMs once a stop. A day that does not
// read for kFirstMs gets one line an advance saying only that. At most kMaxLines of the stop lines a process.

namespace runtime::time_advance {

constexpr uint64_t kFirstMs = 30000;
constexpr uint64_t kSecondMs = 120000;
constexpr uint64_t kPollMs = 1000;
// A longer time between two looks is the PC asleep or a long stretch without frames.
constexpr uint64_t kGapMs = 5000;
constexpr int kMaxLines = 8;

struct Due {
    bool report = false;
    uint64_t still_ms = 0; // since the advance began or its day last moved
    uint64_t in_ms = 0;    // since the advance began
    bool day_read = false;
    unsigned day = 0;
    unsigned days_passed = 0;
};

class Watch {
public:
    void flow(bool advancing, uint64_t now)
    {
        if (advancing && !inside_) {
            entered_ = moved_ = polled_ = now;
            said_first_ = said_second_ = said_unread_ = false;
            day_read_ = false;
            unread_ms_ = 0;
            days_ = 0;
        }
        inside_ = advancing;
    }

    bool due(uint64_t now) const { return inside_ && lines_ < kMaxLines && now - polled_ >= kPollMs; }

    Due poll(uint64_t now, bool day_read, unsigned day)
    {
        Due d;
        if (!inside_ || lines_ >= kMaxLines || now < polled_)
            return d;
        const uint64_t since = now - polled_;
        polled_ = now;
        if (since > kGapMs) {
            entered_ += since;
            moved_ += since;
        }
        if (!day_read) {
            if (since <= kGapMs) {
                moved_ += since;
                unread_ms_ += since;
            }
            if (said_unread_ || unread_ms_ < kFirstMs)
                return d;
            said_unread_ = true;
            d.report = true;
            d.in_ms = now - entered_;
            return d;
        }
        unread_ms_ = 0;
        if (day_read_ && day != day_) {
            days_ += day > day_ ? day - day_ : 0;
            moved_ = now;
            said_second_ = false;
        }
        day_ = day;
        day_read_ = true;
        const uint64_t still = now - moved_;
        const bool first = still >= kFirstMs && !said_first_;
        const bool second = still >= kSecondMs && !said_second_;
        if (!first && !second)
            return d;
        said_first_ = true;
        said_second_ = still >= kSecondMs;
        lines_++;
        d.report = true;
        d.still_ms = still;
        d.in_ms = now - entered_;
        d.day_read = true;
        d.day = day_;
        d.days_passed = days_;
        return d;
    }

private:
    bool inside_ = false;
    uint64_t entered_ = 0, moved_ = 0, polled_ = 0, unread_ms_ = 0;
    bool said_first_ = false, said_second_ = false, said_unread_ = false;
    int lines_ = 0;
    bool day_read_ = false;
    unsigned day_ = 0, days_ = 0;
};

inline size_t line(const Due &d, const char *screen, const char *flow, const char *coop, char *out, size_t cap)
{
    if (!out || !cap)
        return 0;
    char what[192];
    if (d.day_read)
        std::snprintf(what, sizeof what,
                      "no day has passed for %llu s, %llu s after it began: career day %u (%u day(s) passed in this advance)",
                      static_cast<unsigned long long>(d.still_ms / 1000), static_cast<unsigned long long>(d.in_ms / 1000), d.day,
                      d.days_passed);
    else
        std::snprintf(what, sizeof what, "the career day is not readable, %llu s after it began",
                      static_cast<unsigned long long>(d.in_ms / 1000));
    int n = std::snprintf(out, cap, "[career] time advance: %s, newest screen \"%s\", last flow \"%s\", co-op %s", what,
                          screen && screen[0] ? screen : "none seen", flow && flow[0] ? flow : "none seen", coop);
    return n < 0 ? 0 : size_t(n) >= cap ? cap - 1 : size_t(n);
}

}
