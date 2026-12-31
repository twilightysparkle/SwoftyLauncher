#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

#include "core/frontend/view_flow_logic.hpp"

// A race that never gets going (race_watch.cpp). The loading picture can stay on top of a session that has loaded: the
// HUD is built and physics runs, but the player sees nothing to drive and no load is stalled, so no report is written.
//
// Watch takes every flow transition, screen open and completed lap and, once a second, a look at the session. It says
// once per session load that a race whose HUD is built has had no lap completed for kStillMs. Where the live state is on
// it also reads the cars: a car that moves, or a lap, pit or flag change, means the race got going. After that it says
// nothing more. The time starts over while a replay, photo mode, spectating, a formation lap or a red flag is on, and in
// a room. A player who only waits on the grid, in the garage or in the pause menu looks the same, so what is logged
// names no fault.
//
// OpenViews keeps the loading screen view models that were switched on and not off again.
namespace runtime::race_watch {

constexpr uint64_t kStillMs = 300000;
constexpr float kMovingSpeed = 5.0f;
constexpr size_t kCars = 64, kScreens = 8, kName = 64;

struct Car {
    bool present = false, has_speed = false;
    float speed = 0;
    int32_t lap = -1; // -1: not read
    bool has_pit = false;
    uint8_t pit_state = 0, pit_status = 0, pit_stops = 0;
};

struct Look {
    uint64_t now = 0;
    bool race = false;
    bool laps_read = false;          // completed laps reach Watch::lap() on this build
    bool room = false, away = false; // away: a replay, photo mode or spectating
    uint8_t red_flag = 0, safety_car = 0, yellow_sectors = 0, chequered = 0;
    Car cars[kCars];
};

class Watch {
public:
    void flow(uint32_t hash, uint32_t to, const char *name)
    {
        using frontend::view_flow::djb2;
        if (name && !std::strcmp(name, "StateLoadSession") && to == 1) {
            *this = Watch{};
            return;
        }
        if (name && !std::strcmp(name, "StateSession"))
            in_session_ = to == 2;
        if (hash == djb2("FormationLap"))
            formation_[0] = to != 0;
        else if (hash == djb2("CinFormationLap"))
            formation_[1] = to != 0;
    }

    void screen(const char *name, uint64_t now)
    {
        if (!name)
            return;
        std::snprintf(screens_[at_ % kScreens].name, kName, "%s", name);
        screens_[at_++ % kScreens].at = now;
        if (!std::strcmp(name, "hud"))
            hud_ = true;
    }

    // A car completed a lap.
    void lap()
    {
        if (hud_ && in_session_)
            done_ = true;
    }

    // Whether to log now: once per session load.
    bool poll(const Look &l)
    {
        if (done_)
            return false;
        if (!hud_ || !in_session_ || !l.race || l.room || l.away || l.red_flag || formation_[0] || formation_[1]) {
            since_ = 0;
            return false;
        }
        if (l.safety_car || l.yellow_sectors || l.chequered) {
            done_ = true;
            return false;
        }
        cars_read_ = false;
        for (size_t i = 0; i < kCars; i++) {
            const Car &c = l.cars[i], &was = base_[i];
            if (c.present && c.has_speed) {
                cars_read_ = true;
                if (c.speed > kMovingSpeed || c.speed < -kMovingSpeed)
                    done_ = true;
            }
            if (c.present && was.present) {
                if (c.lap >= 0 && was.lap >= 0 && c.lap != was.lap)
                    done_ = true;
                if (c.has_pit && was.has_pit &&
                    (c.pit_state != was.pit_state || c.pit_status != was.pit_status || c.pit_stops != was.pit_stops))
                    done_ = true;
            }
            base_[i] = c;
        }
        if (done_)
            return false;
        if (!cars_read_ && !l.laps_read) { // nothing would show a race that is running
            since_ = 0;
            return false;
        }
        if (!since_)
            since_ = l.now;
        if (l.now - since_ < kStillMs)
            return false;
        done_ = true;
        return true;
    }

    // Whether the last look had the cars' speeds.
    bool cars_read() const { return cars_read_; }

    uint64_t still_ms(uint64_t now) const { return since_ && now > since_ ? now - since_ : 0; }

    // The screens opened since the load, newest first. The game gives no close for them.
    size_t screens_line(char *out, size_t cap, uint64_t now) const
    {
        size_t n = 0;
        auto put = [&](int k) {
            if (k > 0)
                n = size_t(k) < cap - n ? n + size_t(k) : cap - 1;
        };
        put(std::snprintf(out, cap, "screens opened, newest first:"));
        for (size_t i = 0; i < kScreens && i < at_; i++) {
            const Screen &s = screens_[(at_ - 1 - i) % kScreens];
            put(std::snprintf(out + n, cap - n, "%s \"%s\" %llu s ago", i ? "," : "", s.name,
                              (unsigned long long)((now - s.at) / 1000)));
        }
        return n;
    }

private:
    struct Screen {
        char name[kName] = {};
        uint64_t at = 0;
    };

    bool hud_ = false, done_ = false, in_session_ = false, cars_read_ = false, formation_[2] = {};
    uint64_t since_ = 0;
    Car base_[kCars] = {};
    Screen screens_[kScreens] = {};
    size_t at_ = 0;
};

// The line when a view model is switched off. closed: the game was closing, which switches it off too.
inline void off_text(char *out, size_t cap, const char *what, uint64_t ms, bool closed)
{
    if (closed)
        std::snprintf(out, cap, "[screen] %s still on after %.1f s when the game was closed", what, double(ms) / 1000);
    else
        std::snprintf(out, cap, "[screen] %s off after %.1f s", what, double(ms) / 1000);
}

// The instances of one view model that are on. Atomics only: the load-stall thread reads it while a game thread may be
// stopped for good.
class OpenViews {
public:
    // False when this one was already on, which refreshes its time, or there is no room for it.
    bool on(uintptr_t view, uint64_t now)
    {
        for (Slot &s : slots_)
            if (s.view.load() == view) {
                s.since.store(now);
                return false;
            }
        for (Slot &s : slots_) {
            uintptr_t free = 0;
            if (s.view.compare_exchange_strong(free, view)) {
                s.since.store(now);
                return true;
            }
        }
        return false;
    }

    // How long it was on; false when it was not.
    bool off(uintptr_t view, uint64_t now, uint64_t &ms)
    {
        for (Slot &s : slots_)
            if (s.view.load() == view) {
                const uint64_t since = s.since.load();
                ms = now > since ? now - since : 0;
                s.view.store(0);
                closed_.store(now);
                return true;
            }
        return false;
    }

    size_t line(const char *what, char *out, size_t cap, uint64_t now) const
    {
        uint64_t oldest = 0;
        for (const Slot &s : slots_)
            if (s.view.load()) {
                const uint64_t since = s.since.load();
                if (!oldest || since < oldest)
                    oldest = since;
            }
        const uint64_t closed = closed_.load();
        int n = 0;
        if (oldest)
            n = std::snprintf(out, cap, "%s switched on %llu s ago, no off seen\n", what,
                              (unsigned long long)(now > oldest ? (now - oldest) / 1000 : 0));
        else if (closed)
            n = std::snprintf(out, cap, "%s closed %llu s ago\n", what,
                              (unsigned long long)(now > closed ? (now - closed) / 1000 : 0));
        else if (cap)
            out[0] = 0;
        return n < 0 ? 0 : size_t(n) < cap ? size_t(n) : cap ? cap - 1 : 0;
    }

private:
    struct Slot {
        std::atomic<uintptr_t> view{0};
        std::atomic<uint64_t> since{0};
    };

    Slot slots_[4];
    std::atomic<uint64_t> closed_{0};
};

}
