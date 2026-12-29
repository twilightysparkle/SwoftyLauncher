#pragma once

#include <cstdint>

// When a thread has held Windows' loader lock too long to be loading (loader_lock_watch.cpp). A frozen game whose
// stuck thread holds that lock stops every thread that starts, ends or looks up a module, the ones that would report
// it among them.
//
// The lock counts as held without a break while every look, kPollMs apart, finds the same owner and the same number of
// loaded modules: a module that comes or goes is a loader at work. A slow boot is kept out three ways. Until the main
// menu or a session the holder gets kStartHeldMs, after it kHeldMs. A holder that used more than one part in
// kBusyShare of a core since it took the lock is unpacking or checking a module and gets kBusyHeldMs. And a module
// count that moves starts the time over. A gap in this watch's own looks (the process or the PC was stopped), a
// debugger and a close the game was asked for start it over too.

namespace runtime::loader_lock {

constexpr uint64_t kPollMs = 250;
constexpr uint64_t kPollGapMs = 2000;
constexpr uint64_t kHeldMs = 5000;
constexpr uint64_t kBusyHeldMs = 30000;
constexpr uint64_t kStartHeldMs = 60000;
// The modules are counted only for a lock already held this long.
constexpr uint64_t kCountAfterMs = 1000;
constexpr uint64_t kBusyShare = 10;
constexpr int kMaxReports = 3;

struct Look {
    uint64_t now = 0;
    uint32_t owner = 0;   // the thread holding the lock, 0 when it is free
    uint32_t modules = 0; // loaded modules, 0 when not counted
    uint64_t cpu_ms = 0;  // the owner's CPU time, 0 is a time as well for a new thread
    bool cpu_read = false;
    bool started = false; // the main menu or a session has been reached
    bool quiet = false;   // a debugger, or a close the game was asked for
};

struct Due {
    bool report = false;
    bool released = false; // a lock that was reported has been let go
    int index = 0;
    uint32_t owner = 0;
    uint64_t held_ms = 0;
    uint64_t cpu_ms = 0; // CPU the owner used while it held the lock
};

class Watch {
public:
    uint64_t held_ms(uint64_t now) const { return owner_ && now > since_ ? now - since_ : 0; }

    Due poll(const Look &l)
    {
        Due d;
        const bool gap = polled_ && (l.now < polled_at_ || l.now - polled_at_ > kPollGapMs);
        polled_ = true;
        polled_at_ = l.now;
        if (reported_ && l.owner != reported_) {
            d.released = true;
            d.owner = reported_;
            d.held_ms = l.now > reported_since_ ? l.now - reported_since_ : 0;
            reported_ = 0;
        }
        const bool moved = l.modules && modules_ && l.modules != modules_;
        if (l.owner != owner_ || gap || moved || l.quiet) {
            owner_ = l.quiet ? 0 : l.owner;
            since_ = l.now;
            cpu_at_ = l.cpu_ms;
            cpu_at_read_ = l.cpu_read;
            modules_ = l.modules;
            return d;
        }
        if (l.modules)
            modules_ = l.modules;
        if (!owner_ || owner_ == reported_ || total_ >= kMaxReports)
            return d;
        const uint64_t held = l.now - since_;
        const uint64_t used = cpu_at_read_ && l.cpu_read && l.cpu_ms > cpu_at_ ? l.cpu_ms - cpu_at_ : 0;
        uint64_t limit = l.started ? kHeldMs : kStartHeldMs;
        if (used > held / kBusyShare && limit < kBusyHeldMs)
            limit = kBusyHeldMs;
        if (held < limit)
            return d;
        reported_ = owner_;
        reported_since_ = since_;
        d.report = true;
        d.index = ++total_;
        d.owner = owner_;
        d.held_ms = held;
        d.cpu_ms = used;
        return d;
    }

private:
    bool polled_ = false;
    bool cpu_at_read_ = false;
    uint32_t reported_ = 0; // the thread of the last report while it still holds the lock
    int total_ = 0;
    uint32_t owner_ = 0;
    uint32_t modules_ = 0;
    uint64_t polled_at_ = 0;
    uint64_t since_ = 0;
    uint64_t reported_since_ = 0;
    uint64_t cpu_at_ = 0;
};

}
