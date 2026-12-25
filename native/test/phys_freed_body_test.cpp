// Host-native unit test for the core's physics freed body guard (native/src/core/guards/engine/phys_freed_body_logic.hpp).
// Built and run by native/test/run_tests.sh phys_freed_body.

#include "core/guards/engine/phys_freed_body_logic.hpp"

#include <cstdio>
#include <cstring>
#include <memory>
#include <vector>

namespace fb = runtime::phys_freed_body;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct World {
    static constexpr size_t BLOCK = 0x4c0, BODY = 0x10;
    alignas(16) uint8_t world[0x1200] = {};
    std::vector<std::unique_ptr<uint8_t[]>> blocks;
    std::vector<uintptr_t> b;

    uintptr_t at() const { return reinterpret_cast<uintptr_t>(world); }

    World(size_t n, uint32_t list)
    {
        fb::store<uint32_t>(at() + fb::WORLD_LIST, list);
        fb::store<uint32_t>(at() + fb::WORLD_NEXT_LIST, 1 - list);
        for (size_t i = 0; i < n; i++) {
            blocks.push_back(std::make_unique<uint8_t[]>(BLOCK));
            uintptr_t body = reinterpret_cast<uintptr_t>(blocks.back().get()) + BODY;
            fb::store<uintptr_t>(body - 0x10, 0x9001);
            fb::store<uintptr_t>(body + fb::BODY_WORLD, at());
            fb::store<uintptr_t>(body + fb::BODY_CENTRE, body + 0x180);
            fb::store<uint32_t>(body + fb::BODY_LIST, list);
            b.push_back(body);
        }
        for (size_t i = 0; i < n; i++) {
            fb::store<uintptr_t>(b[i] + fb::BODY_NEXT, i + 1 < n ? b[i + 1] : 0);
            fb::store<uintptr_t>(b[i] + fb::BODY_PREV, i ? b[i - 1] : 0);
        }
        ends(list, n ? b.front() : 0, n ? b.back() : 0);
    }

    void ends(uint32_t list, uintptr_t first, uintptr_t last)
    {
        fb::store<uintptr_t>(at() + fb::WORLD_FIRST + 8 * list, first);
        fb::store<uintptr_t>(at() + fb::WORLD_LAST + 8 * list, last);
    }

    uintptr_t first(uint32_t list) const { return fb::ptr(at() + fb::WORLD_FIRST + 8 * list); }
    uintptr_t last(uint32_t list) const { return fb::ptr(at() + fb::WORLD_LAST + 8 * list); }

    void free_body(size_t i)
    {
        std::memset(reinterpret_cast<void *>(b[i]), 0, BLOCK - BODY);
        fb::store<uintptr_t>(b[i] - 0x10, 0x7770);
    }

    std::vector<uint8_t> bytes() const
    {
        std::vector<uint8_t> out(world, world + sizeof world);
        for (const auto &x : blocks)
            out.insert(out.end(), x.get(), x.get() + BLOCK);
        return out;
    }

    bool is(uint32_t list, const std::vector<uintptr_t> &want) const
    {
        uintptr_t prev = 0, n = first(list);
        for (uintptr_t w : want) {
            if (n != w || fb::ptr(n + fb::BODY_PREV) != prev)
                return false;
            prev = n;
            n = fb::ptr(n + fb::BODY_NEXT);
        }
        return !n && last(list) == prev;
    }
};

static void untouched(World &w, const char *what)
{
    fb::Found f;
    std::vector<uint8_t> before = w.bytes();
    expect(!fb::take_out(w.at(), f) && w.bytes() == before && !f.body, what);
}

int main()
{
    for (uint32_t list = 0; list < 2; list++) {
        World empty(0, list), one(1, list), five(5, list);
        untouched(empty, "an empty list is left as it is");
        untouched(one, "a list of one live body is left as it is");
        untouched(five, "a list of live bodies is left as it is");

        // Reports 10616 and 10748: the freed body is first, the last entry is null.
        World alone(1, list);
        alone.free_body(0);
        alone.ends(list, alone.b[0], 0);
        fb::Found f;
        expect(fb::take_out(alone.at(), f) && alone.is(list, {}), "a freed body alone in the list leaves an empty list");
        expect(f.body == alone.b[0] && f.first == alone.b[0] && !f.last && f.pool_word == 0x7770 && f.list == list &&
                   f.next_list == 1 - list && !f.before && !f.after,
               "what was found is told");
        untouched(alone, "the next step finds nothing to do");

        World alone_last(1, list);
        alone_last.free_body(0);
        f = {};
        expect(fb::take_out(alone_last.at(), f) && alone_last.is(list, {}),
               "a freed body that is both ends leaves an empty list");

        // Report 10841: the freed body is first and the last entry is a live one.
        World head(4, list);
        head.free_body(0);
        f = {};
        expect(fb::take_out(head.at(), f) && head.is(list, {head.b[1], head.b[2], head.b[3]}) && f.after == 3,
               "a freed first body leaves the live ones behind it");

        World middle(5, list);
        middle.free_body(2);
        f = {};
        expect(fb::take_out(middle.at(), f) && middle.is(list, {middle.b[0], middle.b[1], middle.b[3], middle.b[4]}) &&
                   f.before == 2 && f.after == 2,
               "a freed body in the middle leaves the ones on both sides");

        World tail(3, list);
        tail.free_body(2);
        f = {};
        expect(fb::take_out(tail.at(), f) && tail.is(list, {tail.b[0], tail.b[1]}),
               "a freed last body leaves the ones before it");

        World two(6, list);
        two.free_body(1);
        two.free_body(4);
        f = {};
        expect(fb::take_out(two.at(), f) && two.is(list, {two.b[0], two.b[5]}), "two freed bodies leave no freed body behind");

        World adrift(4, list), other(1, list);
        adrift.free_body(1);
        fb::store<uintptr_t>(adrift.b[2] + fb::BODY_WORLD, other.at());
        f = {};
        expect(fb::take_out(adrift.at(), f) && adrift.is(list, {adrift.b[0], adrift.b[3]}),
               "behind a freed body only bodies of this world are kept");

        World wrong_link(4, list);
        wrong_link.free_body(1);
        fb::store<uintptr_t>(wrong_link.b[2] + fb::BODY_NEXT, wrong_link.b[0]);
        f = {};
        expect(fb::take_out(wrong_link.at(), f) && wrong_link.is(list, {wrong_link.b[0], wrong_link.b[3]}),
               "a body that does not point at the one behind it is not kept");

        World kept_last(3, list);
        kept_last.free_body(1);
        kept_last.ends(list, kept_last.b[0], kept_last.b[0]);
        f = {};
        expect(fb::take_out(kept_last.at(), f) && kept_last.is(list, {kept_last.b[0]}),
               "a last entry before the freed body ends there");
    }

    World foreign(3, 0), elsewhere(0, 0);
    fb::store<uintptr_t>(foreign.b[1] + fb::BODY_WORLD, elsewhere.at());
    fb::Found f;
    std::vector<uint8_t> before = foreign.bytes();
    expect(!fb::take_out(foreign.at(), f) && f.foreign == foreign.b[1] && foreign.bytes() == before,
           "a live body of another world is told and left as it is");

    World other_list(3, 0);
    other_list.free_body(0);
    fb::store<uint32_t>(other_list.at() + fb::WORLD_LIST, 1);
    untouched(other_list, "the list this step does not read is left as it is");

    World bad_number(2, 0);
    bad_number.free_body(0);
    fb::store<uint32_t>(bad_number.at() + fb::WORLD_LIST, 7);
    untouched(bad_number, "a list number out of range is left as it is");

    World ring(3, 0);
    fb::store<uintptr_t>(ring.b[2] + fb::BODY_NEXT, ring.b[0]);
    untouched(ring, "a list that never ends is left as it is");

    std::printf("%d failed\n", failed);
    return failed ? 1 : 0;
}
