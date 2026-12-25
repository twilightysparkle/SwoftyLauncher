#pragma once

#include <atomic>
#include <cstdint>

// How long the load-stall report may hold up the game (stall_report.cpp). It suspends one thread at a time to read its
// stack, and reading the image's unwind data can wait for a drive that hangs: reports took 18 to 27 s that way, each
// thread stopped for as long as its own read took. Reading ends kTotalMs after it began, and the threads left are not
// touched. No thread stays suspended longer than kHoldMs: a guard thread, which only sleeps and resumes, lets it run
// even while the reading thread is stuck, and the rest of its stack is not trusted.

namespace runtime::stall_limit {

constexpr uint64_t kTotalMs = 3000;
constexpr uint64_t kHoldMs = 500;
constexpr uint32_t kGuardMs = 50;

inline bool over(uint64_t began, uint64_t now) { return now - began >= kTotalMs; }

// The one suspended thread. Whichever of let_go (the reader) and expire (the guard) comes first resumes it, once.
template <class Handle, class Resume> class Hold {
public:
    explicit constexpr Hold(Resume resume) : resume_(resume) {}

    void take(Handle thread, uint64_t now)
    {
        thread_ = thread;
        since_.store(now, std::memory_order_relaxed);
        early_.store(false, std::memory_order_relaxed);
        state_.store(Held, std::memory_order_release);
    }

    // True when the thread stayed suspended until now. The handle is the caller's again on return.
    template <class Wait> bool let_go(Wait wait)
    {
        int held = Held;
        if (state_.compare_exchange_strong(held, Free, std::memory_order_acq_rel)) {
            resume_(thread_);
            return true;
        }
        while (state_.load(std::memory_order_acquire) != Free)
            wait();
        return false;
    }

    void expire(uint64_t now)
    {
        if (state_.load(std::memory_order_acquire) != Held || now - since_.load(std::memory_order_relaxed) < kHoldMs)
            return;
        int held = Held;
        if (!state_.compare_exchange_strong(held, Resuming, std::memory_order_acq_rel))
            return;
        early_.store(true, std::memory_order_release);
        resume_(thread_);
        state_.store(Free, std::memory_order_release);
    }

    const std::atomic<bool> &early() const { return early_; }

private:
    enum State : int { Free, Held, Resuming };

    Resume resume_;
    Handle thread_{};
    std::atomic<uint64_t> since_{0};
    std::atomic<bool> early_{false};
    std::atomic<int> state_{Free};
};

}
