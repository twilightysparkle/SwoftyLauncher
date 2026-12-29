// Host-native unit test for the core's physics island count guard (native/src/core/guards/engine/phys_island_logic.hpp).
// Built and run by native/test/run_tests.sh phys_island.

#include "core/guards/engine/phys_island_logic.hpp"

#include <chrono>
#include <cstdio>
#include <cstring>
#include <memory>
#include <vector>

namespace pi = runtime::phys_island;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr size_t NODE_BYTES = 0x480;
constexpr size_t ISLAND_BYTES = 0x48;

struct Fake {
    std::vector<std::unique_ptr<unsigned char[]>> blocks;
    uintptr_t island;

    Fake() { island = block(ISLAND_BYTES); }

    uintptr_t block(size_t bytes)
    {
        blocks.emplace_back(new unsigned char[bytes]());
        return reinterpret_cast<uintptr_t>(blocks.back().get());
    }

    std::vector<uintptr_t> fill(const pi::List &l, size_t n, uint32_t counted)
    {
        std::vector<uintptr_t> nodes;
        for (size_t i = 0; i < n; i++)
            nodes.push_back(block(NODE_BYTES));
        for (size_t i = 0; i + 1 < n; i++)
            pi::store(nodes[i] + l.next, nodes[i + 1]);
        pi::store(island + l.head, n ? nodes.front() : 0);
        pi::store(island + l.tail, n ? nodes.back() : 0);
        set_count(l, counted);
        return nodes;
    }

    void set_count(const pi::List &l, uint32_t n) { *reinterpret_cast<uint32_t *>(island + l.count) = n; }
    uint32_t count(const pi::List &l) const { return *reinterpret_cast<const uint32_t *>(island + l.count); }
    uintptr_t tail(const pi::List &l) const { return pi::load(island + l.tail); }

    std::vector<unsigned char> image() const
    {
        std::vector<unsigned char> out;
        for (size_t i = 0; i < blocks.size(); i++) {
            const unsigned char *b = blocks[i].get();
            out.insert(out.end(), b, b + (i ? NODE_BYTES : ISLAND_BYTES));
        }
        return out;
    }
};

static size_t length(const Fake &f, const pi::List &l)
{
    size_t n = 0;
    for (uintptr_t at = pi::load(f.island + l.head); at && n <= pi::CAP; at = pi::load(at + l.next))
        n++;
    return n;
}

static void each_list(const pi::List &l, const char *name)
{
    std::printf("%s\n", name);
    {
        Fake f;
        f.fill(l, 6, 6);
        const auto before = f.image();
        const pi::Result r = pi::trim(f.island, l);
        expect(!r.hit() && r.reached == 6 && f.image() == before, "a healthy list is left as it is");
    }
    {
        Fake f;
        auto n = f.fill(l, 16, 16);
        pi::store(n[14] + l.next, 0);
        const pi::Result r = pi::trim(f.island, l);
        expect(r.lowered && !r.looped && r.counted == 16 && r.reached == 15, "a null before the tail is found");
        expect(f.count(l) == 15 && f.tail(l) == n[14], "the count and the tail stop at the last node reached");
        const auto after = f.image();
        expect(!pi::trim(f.island, l).hit() && f.image() == after, "a trimmed list is healthy the next time");
    }
    {
        Fake f;
        f.fill(l, 0, 3);
        const pi::Result r = pi::trim(f.island, l);
        expect(r.lowered && r.reached == 0 && f.count(l) == 0 && f.tail(l) == 0, "a null head leaves no count and no tail");
    }
    {
        Fake f;
        auto n = f.fill(l, 6, 6);
        pi::store(n[5] + l.next, n[2]);
        const pi::Result r = pi::trim(f.island, l);
        expect(r.looped && !r.lowered && r.reached == 6, "a loop past the counted nodes is found");
        expect(length(f, l) == 6 && f.count(l) == 6 && f.tail(l) == n[5], "it is cut where it closes, the count kept");
    }
    {
        Fake f;
        auto n = f.fill(l, 2, 5);
        pi::store(n[1] + l.next, n[0]);
        const pi::Result r = pi::trim(f.island, l);
        expect(r.looped && r.lowered && r.reached == 2, "a loop shorter than the count is found");
        expect(length(f, l) == 2 && f.count(l) == 2 && f.tail(l) == n[1], "the list ends and the count is what it reaches");
    }
    {
        Fake f;
        auto n = f.fill(l, 1, 3);
        pi::store(n[0] + l.next, n[0]);
        pi::trim(f.island, l);
        expect(length(f, l) == 1 && f.count(l) == 1 && f.tail(l) == n[0], "a node linked to itself counts once");
    }
    {
        Fake f;
        f.fill(l, 4, 9);
        const pi::Result r = pi::trim(f.island, l);
        expect(r.lowered && f.count(l) == 4, "a count that is too high is lowered");
    }
    {
        Fake f;
        f.fill(l, 7, 3);
        const auto before = f.image();
        const pi::Result r = pi::trim(f.island, l);
        expect(!r.hit() && r.reached == 7 && f.image() == before, "a count that is too low is not raised");
    }
    {
        Fake f;
        auto n = f.fill(l, 1, 1);
        const auto before = f.image();
        expect(!pi::trim(f.island, l).hit() && f.image() == before && f.tail(l) == n[0], "a single entry is healthy");
    }
    {
        Fake f;
        f.fill(l, 0, 0);
        const auto before = f.image();
        expect(!pi::trim(f.island, l).hit() && f.image() == before, "an empty list is healthy");
    }
    {
        Fake f;
        f.fill(l, pi::CAP + 10, uint32_t(pi::CAP + 10));
        const auto before = f.image();
        const pi::Result r = pi::trim(f.island, l);
        expect(!r.hit() && f.image() == before, "a list longer than the cap with no loop is left as it is");
    }
}

static void both_and_tally()
{
    std::printf("island\n");
    Fake f;
    auto c = f.fill(pi::CONSTRAINTS, 16, 16);
    f.fill(pi::BODIES, 6, 6);
    pi::store(c[14] + pi::CONSTRAINT_NEXT, 0);
    const pi::Island i = pi::trim_island(f.island);
    expect(i.hit() && i.constraints.hit() && !i.bodies.hit() && f.count(pi::BODIES) == 6,
           "only the broken list of an island is changed");

    pi::Tally t;
    uint64_t constraints = 0, bodies = 0;
    expect(!t.total(constraints, bodies), "no totals with no hit");
    expect(t.hit(i, 1).log, "the first hit of a session is logged");
    const pi::Tally::Verdict v = t.hit(i, 1);
    expect(!v.log && v.constraints == 2 && v.bodies == 0, "the next is only counted");
    expect(t.hit(i, 2).log, "another session logs again");
    expect(t.total(constraints, bodies) && constraints == 3 && bodies == 0, "the totals are every hit");
    expect(!t.total(constraints, bodies), "they are told once");
}

static void cost(size_t bodies, size_t constraints)
{
    Fake f;
    f.fill(pi::BODIES, bodies, uint32_t(bodies));
    f.fill(pi::CONSTRAINTS, constraints, uint32_t(constraints));
    constexpr int STEPS = 20000;
    size_t hits = 0;
    const auto from = std::chrono::steady_clock::now();
    for (int i = 0; i < STEPS; i++) {
        hits += pi::trim_island(f.island).hit();
        asm volatile("" ::: "memory");
    }
    const double ns = std::chrono::duration<double, std::nano>(std::chrono::steady_clock::now() - from).count() / STEPS;
    std::printf("cost: %.0f ns per solver call for %zu bodies and %zu constraints\n", ns, bodies, constraints);
    expect(!hits && ns < 200000, "the walk of a healthy island is far below a step");
}

int main()
{
    each_list(pi::CONSTRAINTS, "constraint list");
    each_list(pi::BODIES, "body list");
    both_and_tally();
    cost(22, 64);
    cost(256, 1536);
    if (failed)
        std::printf("%d check(s) failed\n", failed);
    return failed ? 1 : 0;
}
