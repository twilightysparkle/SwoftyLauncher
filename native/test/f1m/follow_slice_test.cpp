// Host unit test of the follow pass scheduler (native/f1m/core/follow_slice_logic.hpp): the object array is scanned a
// slice at a time within a time budget, every object is covered once per sweep, and a full pass covers it at once.
#include "follow_slice_logic.hpp"

#include <vector>

#include "check.hpp"

using check::expect;
using namespace f1m::follow_slice;

namespace {

constexpr int32_t BIG = 400000;

struct Sim {
    Scheduler s;
    int64_t ns_per_object;
    std::vector<int> hits;
    explicit Sim(int32_t n, int64_t ns) : ns_per_object(ns), hits(static_cast<size_t>(n), 0) {}

    int64_t run_slice(bool full = false)
    {
        Range r = s.next(static_cast<int32_t>(hits.size()), full);
        for (int32_t i = r.begin; i < r.end; i++)
            hits[static_cast<size_t>(i)]++;
        int64_t scan_us = int64_t(r.size()) * ns_per_object / 1000;
        s.done(r, scan_us, scan_us + 40);
        last = r;
        return scan_us + 40;
    }
    Range last;
};

void small_array_is_one_whole_pass()
{
    Sim m(500, 50);
    m.run_slice();
    expect(m.last.whole() && m.last.begin == 0 && m.last.end == 500,
           "an array smaller than a chunk is scanned whole in one pass");
    expect(m.s.interval_ms(m.last, 100) == SWEEP_GAP_MS, "a quick whole pass repeats every 50 ms as before");
    expect(m.s.interval_ms(m.last, FULL_SLOW_US + 1) == FULL_SLOW_MS, "a slow whole pass backs off as before");
}

void big_array_is_sliced_within_budget()
{
    Sim m(BIG, 50);
    int64_t worst = 0;
    int slices = 0;
    do {
        worst = std::max(worst, m.run_slice());
        slices++;
    } while (!m.last.last && slices < 1000);
    expect(slices > 5 && slices < 100, "a 400k object array at 50 ns an object takes a few slices");
    expect(worst <= BUDGET_US * 2, "after the first slice no slice costs more than twice the budget");
    bool covered = true;
    for (int h : m.hits)
        covered = covered && h == 1;
    expect(covered, "every object is visited exactly once per sweep");
    expect(m.s.sweep_slices() == slices, "the sweep reports its slice count");
}

void first_slice_marks_cycle_start()
{
    Sim m(BIG, 50);
    m.run_slice();
    expect(m.last.first && !m.last.last && m.last.begin == 0, "the first slice starts the cycle");
    m.run_slice();
    expect(!m.last.first && m.last.begin > 0, "later slices continue from the cursor");
    expect(m.s.interval_ms(m.last, 1500) == SLICE_MS, "between slices the next one is due in 25 ms");
}

void sweeps_repeat()
{
    Sim m(BIG, 50);
    int sweeps = 0;
    for (int i = 0; i < 400 && sweeps < 3; i++) {
        m.run_slice();
        if (m.last.last) {
            sweeps++;
            expect(m.s.interval_ms(m.last, 1500) == SWEEP_GAP_MS, "a finished sweep waits the sweep gap");
        }
    }
    bool three = true;
    for (int h : m.hits)
        three = three && h == 3;
    expect(sweeps == 3 && three, "three sweeps visit every object three times");
}

void full_pass_restarts_and_covers()
{
    Sim m(BIG, 50);
    m.run_slice();
    m.run_slice();
    Range before = m.last;
    m.run_slice(true);
    expect(m.last.whole() && m.last.begin == 0 && m.last.end == BIG, "a full pass (repair, due) covers the whole array at once");
    expect(before.begin > 0 && m.s.cursor() == 0, "and starts the next sweep from the first object");
}

void adapts_to_cost()
{
    Sim fast(BIG, 20), slow(BIG, 200);
    for (int i = 0; i < 6; i++) {
        fast.run_slice();
        slow.run_slice();
        if (fast.last.last)
            fast.s.reset();
        if (slow.last.last)
            slow.s.reset();
    }
    expect(fast.s.chunk() > slow.s.chunk(), "a cheaper object gets a bigger chunk");
    expect(slow.s.chunk() >= MIN_CHUNK, "the chunk never drops below the floor");
}

void array_shrinks_and_grows()
{
    Scheduler s;
    Range r = s.next(BIG, false);
    s.done(r, 1500, 1540);
    expect(s.cursor() == r.end, "the cursor follows the slice");
    Range after = s.next(r.end - 10, false);
    expect(after.begin == 0 && after.first, "a cursor past a shrunken array starts a new sweep");
    Range empty = s.next(0, false);
    expect(empty.begin == 0 && empty.end == 0 && empty.whole(), "an empty array is a whole empty pass");
    s.done(empty, 0, 5);
    Range grown = s.next(BIG * 2, false);
    expect(grown.end <= BIG * 2 && grown.end > 0, "a grown array is still bounded");
}

void last_slice_ends_at_n()
{
    Scheduler s;
    int32_t n = 20000;
    int covered = 0, guard = 0;
    Range r;
    do {
        r = s.next(n, false);
        covered += r.size();
        s.done(r, int64_t(r.size()) * 100 / 1000, 50);
    } while (!r.last && ++guard < 100);
    expect(covered == n && r.end == n, "the slices of one sweep add up to the array size");
}

void tuned_budget()
{
    Scheduler s;
    s.tune(1, 512);
    expect(s.chunk() == 512, "a tuned scheduler starts at its minimum chunk");
    Range r = s.next(3000, false);
    s.done(r, 200, 210);
    expect(s.chunk() == 512 && !r.last, "a tiny budget keeps the minimum chunk and slices a small array");
}

}

int main()
{
    small_array_is_one_whole_pass();
    big_array_is_sliced_within_budget();
    first_slice_marks_cycle_start();
    sweeps_repeat();
    full_pass_restarts_and_covers();
    adapts_to_cost();
    array_shrinks_and_grows();
    last_slice_ends_at_n();
    tuned_budget();
    return check::done("f1m follow slice");
}
