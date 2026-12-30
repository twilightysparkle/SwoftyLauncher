// Host-native unit test for the load-stall report's thread samples and ring reader
// (native/src/core/diagnostics/crash/stall_spin_logic.hpp): bad pointers, an entry that points back at its ring, an empty
// and an oversized list, the loop told by its bytes and the threads picked. Built and run by
// native/test/run_tests.sh stall_spin.

#include "core/diagnostics/crash/stall_spin_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace sp = runtime::stall_spin;
namespace so = runtime::stall_order;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Memory {
    std::map<uint64_t, std::vector<uint8_t>> blocks;

    std::vector<uint8_t> &block(uint64_t at, size_t n) { return blocks[at] = std::vector<uint8_t>(n, 0); }

    template <class T> void put(uint64_t block_at, size_t off, T v) { std::memcpy(blocks[block_at].data() + off, &v, sizeof v); }

    bool operator()(uint64_t at, void *out, size_t n) const
    {
        auto it = blocks.upper_bound(at);
        if (it == blocks.begin())
            return false;
        --it;
        if (at - it->first + n > it->second.size())
            return false;
        std::memcpy(out, it->second.data() + (at - it->first), n);
        return true;
    }
};

static constexpr uint64_t kRing = 0x10000, kList = 0x20000, kEntry = 0x30000;

static Memory ring_of(const std::vector<uint64_t> &entries)
{
    Memory m;
    m.block(kRing, 0x40);
    m.block(kList, entries.size() * 8 + 8);
    for (size_t i = 0; i < entries.size(); i++)
        m.put(kList, i * 8, entries[i]);
    m.put(kRing, 0x1c, uint32_t(1));
    m.put(kRing, 0x28, kList);
    m.put(kRing, 0x30, uint64_t(kList + entries.size() * 8));
    return m;
}

static std::string text(const sp::Ring &r)
{
    static char b[8192];
    sp::ring_text(r, b, sizeof b);
    return b;
}

static void bad_pointers()
{
    Memory m = ring_of({kEntry, 0xdead0000, 0});
    m.block(kEntry, 0x28);
    m.put(kEntry, 0, uint64_t(0x1400000));
    m.put(kEntry, 0x20, uint32_t(2));
    sp::Ring r;
    sp::read_ring(m, kRing, r);
    CHECK(r.list && r.total == 3 && r.shown == 3);
    CHECK(r.entry[0].read && r.entry[0].vtable == 0x1400000 && r.entry[0].count == 2);
    CHECK(!r.entry[1].read && !r.entry[2].read);
    CHECK(text(r).find("count +0x20 2") != std::string::npos);
    CHECK(text(r).find("0xdead0000, not readable") != std::string::npos);

    sp::read_ring(m, 0, r);
    CHECK(!r.list && !r.last_read && r.shown == 0);
    sp::read_ring(m, 0xdead0000, r);
    CHECK(!r.list && !r.last_read);
    sp::read_ring(m, ~uint64_t(0) - 4, r);
    CHECK(!r.list);
    CHECK(text(r).find("not readable or not a list") != std::string::npos);

    m.put(kRing, 0x28, uint64_t(0xdead0000));
    m.put(kRing, 0x30, uint64_t(0xdead0010));
    sp::read_ring(m, kRing, r);
    CHECK(r.list && r.total == 2 && r.shown == 0);
}

static void cycle()
{
    Memory m = ring_of({kRing, kRing});
    m.put(kRing, 0, uint64_t(kRing));
    sp::Ring r;
    sp::read_ring(m, kRing, r);
    CHECK(r.list && r.total == 2 && r.shown == 2);
    CHECK(r.entry[0].read && r.entry[0].at == kRing && r.entry[0].vtable == kRing && r.entry[1].at == kRing);
}

static void sizes()
{
    Memory empty = ring_of({});
    sp::Ring r;
    sp::read_ring(empty, kRing, r);
    CHECK(r.list && r.total == 0 && r.shown == 0);

    Memory big = ring_of(std::vector<uint64_t>(100, 0xdead0000));
    sp::read_ring(big, kRing, r);
    CHECK(r.total == 100 && r.shown == sp::kShownEntries);
    CHECK(text(r).find("68 more not shown") != std::string::npos);

    big.put(kRing, 0x30, uint64_t(kList + (sp::kMaxEntries + 1) * 8));
    sp::read_ring(big, kRing, r);
    CHECK(!r.list);
    big.put(kRing, 0x30, uint64_t(kList - 8));
    sp::read_ring(big, kRing, r);
    CHECK(!r.list);
    big.put(kRing, 0x30, uint64_t(kList + 3));
    sp::read_ring(big, kRing, r);
    CHECK(!r.list);
}

static void loop()
{
    constexpr uint64_t kCode = 0x140000000, kStart = 100;
    Memory m;
    std::vector<uint8_t> &code = m.block(kCode, 256);
    for (size_t i = 0; i < std::size(sp::kLoop); i++)
        code[kStart + i] = sp::kLoop[i] < 0 ? 0x5a : uint8_t(sp::kLoop[i]);
    CHECK(sp::in_loop(m, kCode + kStart));
    CHECK(sp::in_loop(m, kCode + kStart + 0x1d));
    CHECK(sp::in_loop(m, kCode + kStart + sp::kLoopSize - 1));
    CHECK(!sp::in_loop(m, kCode + kStart - 1));
    CHECK(!sp::in_loop(m, kCode + kStart + sp::kLoopSize));
    CHECK(!sp::in_loop(m, 0));
    CHECK(!sp::in_loop(m, 0xdead0000));
    code[kStart + 2] ^= 1;
    CHECK(!sp::in_loop(m, kCode + kStart));
}

static void picks()
{
    so::Thread t[12];
    bool in[12] = {};
    for (auto &x : t)
        x.read = true;
    t[0].waiting = true;
    t[2].game = true;
    t[3].read = false;
    in[4] = true;
    int out[sp::kThreads];
    CHECK(sp::pick(t, in, 5, out) == 3);
    CHECK(out[0] == 4 && out[1] == 2 && out[2] == 1);
    CHECK(sp::pick(t, in, 12, out) == sp::kThreads);
    CHECK(sp::pick(t, in, 0, out) == 0);
}

int main()
{
    {
        // A thread that ends after the first round is told as not read, and the other goes on being sampled.
        int round = 0, shown[2] = {}, gone[2] = {}, pauses = 0;
        runtime::stall_spin::sample_rounds(
            2,
            [&](int j, uint64_t &rip, uint64_t &rdi) {
                rip = rdi = 1;
                return j == 0 || round == 0;
            },
            [&](int j, int, uint64_t, uint64_t) { shown[j]++; }, [&](int j, int) { gone[j]++; },
            [&] {
                round++;
                pauses++;
            },
            [] { return false; });
        if (shown[0] != 3 || shown[1] != 1 || gone[0] != 0 || gone[1] != 2 || pauses != 2) {
            std::printf("FAIL sample_rounds with a thread that ends\n");
            return 1;
        }
    }
    bad_pointers();
    cycle();
    sizes();
    loop();
    picks();
    if (g_fail) {
        std::printf("%d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("OK\n");
    return 0;
}
