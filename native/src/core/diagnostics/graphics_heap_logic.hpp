#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>

// What the graphics heap log (graphics_heap.cpp) keeps of each CreateHeap that failed. note() runs on the game's thread
// under the lock of its graphics memory pool, so it only writes atomics; the load-stall thread takes the failures with
// drain() and writes the lines.
namespace runtime::graphics_heap {

constexpr int32_t OUT_OF_MEMORY = int32_t(0x8007000e);
constexpr uint32_t SLOTS = 16;
constexpr uint32_t LINES = 32;
// A failure longer than this before a freeze report is told with its age, but not named as the state of the game.
constexpr uint64_t RECENT_MS = 5 * 60 * 1000;

struct Failure {
    uint64_t ms = 0, bytes = 0;
    int32_t hr = 0;
};

class Failures {
public:
    void note(int32_t hr, uint64_t bytes, uint64_t now)
    {
        const uint32_t n = next_.fetch_add(1, std::memory_order_relaxed);
        Slot &s = slots_[n % SLOTS];
        s.seq.store(0);
        s.ms.store(now);
        s.bytes.store(bytes);
        s.hr.store(hr);
        s.seq.store(n + 1);
    }

    uint32_t total() const { return next_.load(); }

    bool read(uint32_t n, Failure &out) const
    {
        const Slot &s = slots_[n % SLOTS];
        if (s.seq.load() != n + 1)
            return false;
        out = {s.ms.load(), s.bytes.load(), s.hr.load()};
        return s.seq.load() == n + 1;
    }

    // Hands every failure since the last call to f(failure, its number, whether it is the last one told). Failures that
    // came faster than they were taken are left out, and so is every one after LINES told; one still being written waits
    // for the next call. One caller at a time.
    template <class F> void drain(F f)
    {
        const uint32_t end = total();
        if (end - taken_ > SLOTS)
            taken_ = end - SLOTS;
        for (; taken_ != end; taken_++) {
            Failure one;
            if (!read(taken_, one))
                return;
            last_ = one;
            if (told_ < LINES)
                f(one, taken_ + 1, ++told_ == LINES);
        }
    }

    // The newest failure, whether drain() has handed it on or not; ms is 0 when there is none. One still being written
    // gives the newest drained one.
    Failure latest() const
    {
        Failure one;
        const uint32_t n = total();
        return n && read(n - 1, one) ? one : last_;
    }

private:
    struct Slot {
        std::atomic<uint32_t> seq{0};
        std::atomic<int32_t> hr{0};
        std::atomic<uint64_t> ms{0}, bytes{0};
    };

    Slot slots_[SLOTS];
    std::atomic<uint32_t> next_{0};
    uint32_t taken_ = 0, told_ = 0;
    Failure last_;
};

// The freeze report's line about the failures noted so far, or nothing when there is none. It logs nothing.
inline size_t report_line(const Failures &all, uint64_t now, char *out, size_t cap)
{
    if (!cap)
        return 0;
    out[0] = 0;
    const Failure f = all.latest();
    if (!f.ms)
        return 0;
    const uint64_t age = now > f.ms ? now - f.ms : 0;
    const bool out_of_memory = f.hr == OUT_OF_MEMORY && age <= RECENT_MS;
    int n = std::snprintf(out, cap,
                          "%sthe game could not create a graphics memory heap of %.1f MiB (error 0x%08x) %.1f s before this "
                          "report; %u failure(s) since the game started\n",
                          out_of_memory ? "out of graphics memory: " : "graphics memory: ", double(f.bytes) / (1 << 20),
                          uint32_t(f.hr), double(age) / 1000, all.total());
    return n < 0 ? 0 : size_t(n) < cap ? size_t(n) : cap - 1;
}

}
