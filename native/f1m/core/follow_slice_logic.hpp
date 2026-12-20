#pragma once
#include <algorithm>
#include <cstdint>

namespace f1m::follow_slice {

inline constexpr int64_t BUDGET_US = 1500, SLICE_MS = 25, SWEEP_GAP_MS = 50, FULL_SLOW_US = 2000, FULL_SLOW_MS = 250;
inline constexpr int32_t INITIAL_CHUNK = 2048, MIN_CHUNK = 2048;

struct Range {
    int32_t begin = 0, end = 0;
    bool first = true, last = true;
    bool whole() const { return first && last; }
    int32_t size() const { return end - begin; }
};

class Scheduler {
public:
    Range next(int32_t n, bool full)
    {
        if (n < 0)
            n = 0;
        if (full || chunk_ >= n) {
            cursor_ = 0;
            cycle_us_ = 0;
            cycle_slices_ = 0;
            return {0, n, true, true};
        }
        if (cursor_ >= n)
            cursor_ = 0;
        Range r;
        r.begin = cursor_;
        r.end = std::min<int64_t>(n, int64_t(cursor_) + chunk_);
        r.first = r.begin == 0;
        r.last = r.end == n;
        if (r.first) {
            cycle_us_ = 0;
            cycle_slices_ = 0;
        }
        return r;
    }

    void done(const Range &r, int64_t scan_us, int64_t pass_us)
    {
        cycle_us_ += pass_us;
        cycle_slices_++;
        if (r.size() > 0 && scan_us > 0) {
            int64_t ns = scan_us * 1000 / r.size();
            if (ns < 1)
                ns = 1;
            cost_ns_ = cost_ns_ ? (cost_ns_ * 3 + ns) / 4 : ns;
            int64_t c = budget_us_ * 1000 / cost_ns_;
            chunk_ = int32_t(std::clamp<int64_t>(c, min_chunk_, INT32_MAX));
        }
        if (r.last) {
            cursor_ = 0;
            sweep_us_ = cycle_us_;
            sweep_slices_ = cycle_slices_;
        } else {
            cursor_ = r.end;
        }
    }

    int64_t interval_ms(const Range &r, int64_t pass_us) const
    {
        if (r.whole())
            return pass_us > FULL_SLOW_US ? FULL_SLOW_MS : SWEEP_GAP_MS;
        return r.last ? SWEEP_GAP_MS : SLICE_MS;
    }

    void reset()
    {
        cursor_ = 0;
        cycle_us_ = 0;
        cycle_slices_ = 0;
    }

    void tune(int64_t budget_us, int32_t min_chunk)
    {
        budget_us_ = budget_us;
        min_chunk_ = min_chunk;
        chunk_ = min_chunk;
    }

    int32_t chunk() const { return chunk_; }
    int32_t cursor() const { return cursor_; }
    int64_t sweep_us() const { return sweep_us_; }
    int64_t sweep_slices() const { return sweep_slices_; }

private:
    int32_t chunk_ = INITIAL_CHUNK, min_chunk_ = MIN_CHUNK, cursor_ = 0;
    int64_t budget_us_ = BUDGET_US;
    int64_t cost_ns_ = 0, cycle_us_ = 0, cycle_slices_ = 0, sweep_us_ = 0, sweep_slices_ = 0;
};

}
