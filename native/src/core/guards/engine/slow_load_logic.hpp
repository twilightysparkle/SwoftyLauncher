#pragma once

#include <atomic>
#include <cstdint>
#include <optional>

namespace runtime::slow_load {

inline constexpr uint32_t JOB_DONE = 0;
inline constexpr uint64_t LIMIT_MS = 15000;
// The longest a startup waits in all: the slowest start in the player logs that did finish its job took 4 min 50 s.
inline constexpr uint64_t TOTAL_MS = 6 * 60 * 1000;
inline constexpr uint64_t BUDGET_MS = TOTAL_MS - LIMIT_MS;

// Only timed out waits reach second_wait() and finished(), from any thread; the thread between begin() and end() is
// answered, and its second waits share one budget so that several jobs cannot each take the whole of it.
class StartupWaits {
public:
    void begin(uint32_t thread)
    {
        since_.store(0);
        spent_.store(0);
        thread_.store(thread);
    }

    void end(uint32_t thread)
    {
        if (thread_.load() == thread)
            thread_.store(0);
    }

    // How long this thread's second wait may take, when it is a startup wait.
    std::optional<uint32_t> second_wait(uint32_t thread, uint64_t now)
    {
        if (thread_.load() != thread)
            return std::nullopt;
        since_.store(now);
        uint64_t spent = spent_.load();
        return static_cast<uint32_t>(spent < BUDGET_MS ? BUDGET_MS - spent : 0);
    }

    // How long the second wait that just returned took, when it was bounded by second_wait().
    std::optional<uint64_t> second_wait_over(uint32_t thread, uint64_t now)
    {
        if (thread_.load() != thread)
            return std::nullopt;
        uint64_t since = since_.exchange(0);
        if (!since)
            return std::nullopt;
        spent_.fetch_add(now - since);
        return now - since;
    }

private:
    std::atomic<uint32_t> thread_{0};
    std::atomic<uint64_t> since_{0};
    std::atomic<uint64_t> spent_{0};
};

}
