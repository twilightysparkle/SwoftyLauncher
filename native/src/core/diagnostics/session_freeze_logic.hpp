#pragma once

#include "core/diagnostics/session_freeze.hpp"

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// When a running session has frozen (session_freeze.hpp, load_stall.cpp). The load-stall watch reports a load that
// stopped and the game's own hang signals, and the first of those comes 15 s after a freeze. Windows ends a frozen
// game sooner: three freezes in a room race (12-21, exit 0xcfffffff) were ended 11 to 12 s after the simulation
// threads stopped, so none of them left a report.
//
// Watch looks at two beats. Frame: the one flow tick a frame that takes the frame claim. Step: a physics update that
// started and has not come back, which a session that is only paused never has. Either one silent for kSilentMs while
// StateSession is in Updating, with no session load or unload out of None and no loading screen, is a freeze, reported
// once per silence and kMaxReports times a process. In 12,600 minutes of real sessions 8 frames took 6 s or more and
// went on, two of them (8.7 and 9.9 s) on the pause screen, so a paused game gets kPausedMs. Both limits stay under the
// 10.7 s of the fastest of those three ends, one poll later included.
//
// What stops the frames without a freeze is left out: a close the game was asked for, a debugger, a window that lost
// the focus before the frames stopped or up to kAwaySlackMs after (alt-tab; one that loses it later is a player leaving
// a frozen game), and a gap in this watch's own polls (the whole process or the PC was stopped), after which the
// silence is counted from the first poll that ran again.

namespace runtime::session_freeze {

constexpr uint64_t kSilentMs = 6000;
constexpr uint64_t kPausedMs = 8000;
constexpr uint64_t kAwaySlackMs = 2500;
constexpr uint64_t kPollGapMs = 4000;
constexpr int kMaxReports = 3;
constexpr int kSamples = 12;
constexpr int kMaxHeldBack = 20;

enum Status : uint32_t { None = 0, Entering = 1, Updating = 2, Exiting = 3 };
enum What : uint32_t { Nothing = 0, Frame = 1, Step = 2 };

struct Look {
    uint64_t now = 0;
    uint64_t frame_at = 0;
    uint64_t frames = 0;
    uint64_t steps = 0;
    uint32_t steps_inside = 0;
    uint64_t step_at = 0;
    bool loading = false;
    bool paused = false;
    bool away = false;
    bool closing = false;
    bool debugger = false;
};

struct Due {
    uint32_t what = Nothing;
    int index = 0;
    uint64_t silent_ms = 0;
    uint64_t session_ms = 0;
    // A silence long enough to report that is left out because the window was not in front; once a silence.
    bool held_back = false;
};

class Watch {
public:
    uint64_t silent_ms = kSilentMs;
    uint64_t paused_ms = kPausedMs;

    // True when the physics updates counted as running have to be forgotten: a session load starts them over.
    bool flow(uint32_t to, const char *name, uint64_t now)
    {
        if (!name)
            return false;
        if (!std::strcmp(name, "StateSession")) {
            running_ = to == Updating;
            since_ = now;
        } else if (!std::strcmp(name, "StateLoadSession")) {
            loading_ = to != None;
            return to == Entering;
        } else if (!std::strcmp(name, "StateUnloadSession")) {
            unloading_ = to != None;
        }
        return false;
    }

    bool running() const { return running_ && !loading_ && !unloading_; }

    uint64_t since() const { return since_; }

    Due poll(const Look &l)
    {
        Due d;
        if (!polled_ || l.now < polled_at_ || l.now - polled_at_ > kPollGapMs)
            floor_ = l.now;
        polled_ = true;
        polled_at_ = l.now;
        if (l.debugger)
            floor_ = l.now;
        if (l.away && !away_)
            away_since_ = l.now;
        if (!l.away && away_)
            floor_ = l.now;
        away_ = l.away;
        sample(l);
        if (!running() || l.loading || l.closing || l.debugger || total_ >= kMaxReports || l.frame_at < since_)
            return d;
        uint64_t limit = l.paused && paused_ms > silent_ms ? paused_ms : silent_ms;
        uint64_t frame = silence(l.now, l.frame_at), step = l.steps_inside ? silence(l.now, l.step_at) : 0;
        uint32_t what = frame >= limit ? Frame : step >= limit && l.step_at >= since_ ? Step : Nothing;
        if (away_ && away_since_ <= l.frame_at + kAwaySlackMs) {
            if (what && held_back_ < kMaxHeldBack && (!held_back_ || held_frame_ != l.frame_at)) {
                held_back_++;
                held_frame_ = l.frame_at;
                d.held_back = true;
                d.silent_ms = l.now - (what == Frame ? l.frame_at : l.step_at);
            }
            return d;
        }
        if (!what || (reported_ && frame_reported_ == l.frame_at) || (reported_ && what == Step && step_reported_ == l.step_at))
            return d;
        reported_ = true;
        frame_reported_ = l.frame_at;
        step_reported_ = l.step_at;
        d.what = what;
        d.index = ++total_;
        d.silent_ms = l.now - (what == Frame ? l.frame_at : l.step_at);
        d.session_ms = l.now - since_;
        return d;
    }

    size_t describe(const Look &l, char *out, size_t cap) const
    {
        size_t at = 0;
        if (out && cap)
            out[0] = 0;
        auto put = [&](const char *f, auto... a) {
            if (!out || at + 1 >= cap)
                return;
            int n = std::snprintf(out + at, cap - at, f, a...);
            at = n < 0 ? at : at + size_t(n) >= cap ? cap - 1 : at + size_t(n);
        };
        auto ago = [&](uint64_t t) { return double(l.now >= t ? l.now - t : 0) / 1000.0; };
        put("last frame tick: %.1f s ago, %llu since the core loaded\n", ago(l.frame_at), (unsigned long long)l.frames);
        if (l.steps)
            put("last physics update: %s %.1f s ago, %llu finished, %u running now\n",
                l.steps_inside ? "started or finished" : "finished", ago(l.step_at), (unsigned long long)l.steps, l.steps_inside);
        else
            put("%s", "last physics update: none seen (the physics non-finite log is off or has no hook on this build)\n");
        put("game paused: %s, window in front: %s\n", l.paused ? "yes" : "no", l.away ? "no" : "yes");
        put("%s", "frames and physics updates per poll, oldest first:");
        int n = seen_ < kSamples ? seen_ : kSamples;
        for (int i = seen_ - n; i < seen_; i++) {
            const Sample &s = samples_[i % kSamples];
            put(" %llu/%llu", (unsigned long long)s.frames, (unsigned long long)s.steps);
        }
        put("%s", "\n");
        return at;
    }

private:
    struct Sample {
        uint64_t frames = 0, steps = 0;
    };

    bool running_ = false, loading_ = false, unloading_ = false;
    uint64_t since_ = 0;
    bool polled_ = false;
    uint64_t polled_at_ = 0;
    uint64_t floor_ = 0;
    bool away_ = false;
    uint64_t away_since_ = 0;
    bool reported_ = false;
    uint64_t frame_reported_ = 0, step_reported_ = 0;
    int total_ = 0;
    int held_back_ = 0;
    uint64_t held_frame_ = 0;
    Sample samples_[kSamples];
    int seen_ = 0;
    uint64_t frames_before_ = 0, steps_before_ = 0;

    uint64_t silence(uint64_t now, uint64_t beat) const
    {
        uint64_t from = beat > floor_ ? beat : floor_;
        return now > from ? now - from : 0;
    }

    void sample(const Look &l)
    {
        Sample &s = samples_[seen_ % kSamples];
        s.frames = l.frames - frames_before_;
        s.steps = l.steps - steps_before_;
        frames_before_ = l.frames;
        steps_before_ = l.steps;
        if (++seen_ >= kSamples * 1000)
            seen_ -= kSamples * 999;
    }
};

// front_pid is the process of the foreground window, 0 when no window has the focus.
inline Look look(const Beats &b, uint64_t now, uint32_t front_pid, uint32_t own_pid)
{
    Look l;
    l.now = now;
    l.frame_at = b.frame_at.load(std::memory_order_relaxed);
    l.frames = b.frames.load(std::memory_order_relaxed);
    l.steps_inside = b.inside.load(std::memory_order_acquire);
    l.step_at = b.step_at.load(std::memory_order_relaxed);
    l.steps = b.steps.load(std::memory_order_relaxed);
    l.away = front_pid != own_pid;
    return l;
}

inline void flow(Watch &w, Beats &b, uint32_t to, const char *name, uint64_t now)
{
    if (w.flow(to, name, now))
        b.inside.store(0, std::memory_order_relaxed);
}

inline size_t headline(const Due &d, char *out, size_t cap)
{
    if (!out || !cap)
        return 0;
    int n = std::snprintf(out, cap, "the session froze: %s for %.1f s, %.1f s after the session started running",
                          d.what == Step ? "a physics update has not come back" : "the game has drawn no frame",
                          double(d.silent_ms) / 1000, double(d.session_ms) / 1000);
    return n < 0 ? 0 : size_t(n) >= cap ? cap - 1 : size_t(n);
}

}
