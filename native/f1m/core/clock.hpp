#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>

namespace f1m {

inline int64_t steady_ms()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

inline std::atomic<int64_t (*)()> clock_source{steady_ms};

// Milliseconds since some moment, which Live and the retry of missing rows count their waits in.
inline int64_t now_ms() { return clock_source.load(std::memory_order_relaxed)(); }

// For the tests: takes the time from `source`.
inline void set_clock(int64_t (*source)()) { clock_source = source; }

} // namespace f1m
