#pragma once

#include <atomic>
#include <cstdint>

// The beats behind the session freeze report (session_freeze_logic.hpp). The game's threads only store the time and
// add to a counter here; load_stall.cpp's thread reads them once a second and writes the report. Beats takes the time
// from its caller, so the host test drives the same code.

namespace runtime::session_freeze {

struct Beats {
    std::atomic<uint64_t> frame_at{0}, frames{0};
    std::atomic<uint64_t> step_at{0}, steps{0};
    std::atomic<uint32_t> inside{0};
    std::atomic<bool> hold{false};

    void frame(uint64_t now)
    {
        frame_at.store(now, std::memory_order_relaxed);
        frames.fetch_add(1, std::memory_order_relaxed);
    }

    void enter(uint64_t now)
    {
        step_at.store(now, std::memory_order_relaxed);
        inside.fetch_add(1, std::memory_order_release);
    }

    void leave(uint64_t now)
    {
        step_at.store(now, std::memory_order_relaxed);
        steps.fetch_add(1, std::memory_order_relaxed);
        uint32_t n = inside.load(std::memory_order_relaxed);
        while (n && !inside.compare_exchange_weak(n, n - 1, std::memory_order_release, std::memory_order_relaxed)) {
        }
    }
};

extern Beats beats;

// Once a frame, on the thread that took the frame claim (events.cpp).
void frame();

// Runs the game's physics update (phys_nonfinite_guard.cpp). An exception that passes through the update ends the step
// too.
void step(void (*update)(void *), void *stage);

}
