#pragma once

#include <cstdint>

// Which non-fatal Ne heap errors the crash log writes out (fatal_paths.cpp on_heap_error). A full
// GLOBAL_SMALL_ALLOCS pool raises error 0xe on every small allocation that misses it: room logs show 2,100 to
// 3,700 a second for the last seconds before the game exits with 0xcfffffff. Writing each one (heap stats, the
// blackbox, a log line) cost the game that work per allocation, and the 2 MB of identical lines filled the tail
// Send Logs keeps, so the cut dropped the first exhaustion's allocation stack. The first kFullLines errors are
// written in full; after that one summary line at most every kSummaryMs counts the ones left out, and the rest
// cost one counter.

namespace crash::heap_storm {

constexpr uint64_t kFullLines = 16;
constexpr uint64_t kSummaryMs = 2000;

enum class Line { full, summary, none };

inline Line line_for(uint64_t nth, uint64_t now_ms, uint64_t last_line_ms)
{
    if (nth <= kFullLines)
        return Line::full;
    return now_ms >= last_line_ms && now_ms - last_line_ms >= kSummaryMs ? Line::summary : Line::none;
}

}
