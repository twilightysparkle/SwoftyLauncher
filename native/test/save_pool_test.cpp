// Host-native unit test for the size of the save temp pool (native/src/core/guards/engine/save_pool_logic.hpp).
// test/save_pool_harness.cpp runs the guard on the game's own code.

#include "core/guards/engine/save_pool_logic.hpp"

#include <cstdio>
#include <string>
#include <vector>

namespace sp = runtime::save_pool;

namespace {

int failures = 0;

void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    failures += !ok;
}

constexpr uint64_t FULL = 512 * sp::kMiB - sp::kHeader;

struct Pc {
    bool readable = true;
    // What Windows says is left, and what it commits: the page file can grow, so the second can be more.
    uint64_t left = 0, most = 0;
    uint64_t now = 0, each_ms = 1;
    std::vector<uint64_t> asked;
} pc;

const sp::System WINDOWS = {
    [](uint64_t &bytes) {
        bytes = pc.left;
        return pc.readable;
    },
    [](uint64_t bytes) {
        pc.asked.push_back(bytes);
        pc.now += pc.each_ms;
        return bytes <= pc.most;
    },
    [] { return pc.now; },
};

sp::Fit with(uint64_t left_mib, uint64_t most_mib, uint64_t each_ms = 1)
{
    pc = {true, left_mib * sp::kMiB, most_mib * sp::kMiB, 1000, each_ms, {}};
    return sp::fit(FULL, WINDOWS);
}

void enough_memory_changes_nothing()
{
    sp::Fit f = with(640, 0);
    expect(f.give == FULL && !f.reduced && pc.asked.empty(), "640 MiB left: the whole block, nothing tried");
    f = with(337, 4096);
    expect(f.give == FULL && !f.reduced && pc.asked.size() == 1, "a page file that can grow: the whole block after one try");
    f = with(512, 512);
    expect(f.give == FULL && !f.reduced && pc.asked == std::vector<uint64_t>{FULL},
           "the block alone just fits: the whole block, as without the guard");
    f = with(511, 511);
    expect(f.give == 384 * sp::kMiB - sp::kHeader && f.reduced && f.fits, "the block does not fit: 384 MiB");
    pc = {false, 0, 0, 0, 1, {}};
    f = sp::fit(FULL, WINDOWS);
    expect(f.give == FULL && !f.reduced && pc.asked.empty(), "what is left cannot be read: the whole block");
    pc = {};
    f = sp::fit(75 * sp::kMiB - sp::kHeader, WINDOWS);
    expect(f.give == 75 * sp::kMiB - sp::kHeader && !f.reduced, "the game's own heap size is never reduced");
}

void a_smaller_size_is_one_that_fits()
{
    // What was left in the crashes that logged it (reports 11497, 10045 and 10946).
    const struct {
        uint64_t left, give;
    } crashes[] = {{478, 384}, {443, 256}, {337, 256}, {265, 192}};
    for (auto &c : crashes) {
        sp::Fit f = with(c.left, c.left);
        expect(f.give == c.give * sp::kMiB - sp::kHeader && f.reduced && f.fits,
               std::to_string(c.left) + " MiB left: " + std::to_string(c.give) + " MiB");
        expect(f.give + sp::kRoom <= c.left * sp::kMiB, "with room for the write buffer");
    }
}

void next_to_nothing_left_is_the_games_own_size()
{
    sp::Fit f = with(60, 60);
    expect(f.give == sp::kLeast - sp::kHeader && f.give >= 75 * sp::kMiB && f.reduced && !f.fits,
           "60 MiB left: the size of the game's own files, marked as not fitting");
    expect(f.tries == 6 && pc.asked.size() == 6, "after six tries at most");
}

void tries_end_after_a_set_time()
{
    sp::Fit f = with(300, 300, 200);
    expect(f.tries == 2 && f.ms == 400 && f.give == sp::kLeast - sp::kHeader,
           "slow refusals: the least size after the time is up");
}

void only_the_games_builders_count()
{
    sp::Callers c{0x140000000, 0x17000000, 0x1439648d0};
    expect(c.builds_a_pool(0x1429ce430) && c.builds_a_pool(0x14364aadf), "the career slot and the save step");
    expect(!c.builds_a_pool(0x14395f757) && !c.builds_a_pool(0x14396426f), "not the game's memory error report and size check");
    expect(!c.builds_a_pool(0x7ff812340000) && !c.builds_a_pool(0x10000), "not another module");
}

void names()
{
    expect(sp::is_save_heap("SAVE_TEMP_ALLOC"), "the save heap by its name");
    expect(!sp::is_save_heap("SAVE_TEMP_ALLOC_HUGE") && !sp::is_save_heap("SAVE_TEMP") && !sp::is_save_heap(nullptr),
           "and no other");
    std::string line = sp::fit_line(FULL, with(337, 337));
    expect(line ==
               "[saves] temp pool: Windows is short of memory (337.0 MiB left), so this save or load gets 256.0 MiB instead of "
               "512.0 MiB (3 sizes tried in 3 ms)",
           line);
    expect(sp::fit_line(FULL, with(60, 60)).find("even that may not fit") != std::string::npos,
           "the line says when nothing fitted");
}

}

int main()
{
    enough_memory_changes_nothing();
    a_smaller_size_is_one_that_fits();
    next_to_nothing_left_is_the_games_own_size();
    tries_end_after_a_set_time();
    only_the_games_builders_count();
    names();
    std::printf("%s\n", failures ? "FAILED" : "all passed");
    return failures != 0;
}
