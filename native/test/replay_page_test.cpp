// Host-native unit test for the core's replay page write guard (native/src/core/guards/session/replay_page_logic.hpp).
// Built and run by native/test/run_tests.sh replay_page.

#include "core/guards/session/replay_page_logic.hpp"

#include <cstdio>
#include <deque>
#include <random>
#include <vector>

namespace rp = runtime::replay_page;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

// A storage as Ne_PagedFileStorage's constructor lays it out; an event is 1 when its job has run and 0 when not.
struct Storage {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0xb88);
    uint64_t ran[rp::PAGES];

    Storage()
    {
        for (uint32_t i = 0; i < rp::PAGES; i++) {
            ran[i] = 1;
            put(rp::job(at(), i) + rp::JOB_PREVIOUS, rp::job(at(), (i + rp::PAGES - 1) % rp::PAGES));
            put(rp::job(at(), i) + rp::JOB_RAN_EVENT, reinterpret_cast<uintptr_t>(&ran[i]));
        }
    }

    uintptr_t at() { return reinterpret_cast<uintptr_t>(bytes.data()); }
    static void put(uintptr_t to, uintptr_t v) { std::memcpy(reinterpret_cast<void *>(to), &v, sizeof v); }
};

// The game's recorder, its queue and its one worker. False from a call means both wait for each other.
struct Game {
    Storage s;
    std::deque<uint32_t> queue;
    bool guarded;

    explicit Game(bool guard) : guarded(guard) {}

    bool run_one()
    {
        if (queue.empty() || !s.ran[(queue.front() + rp::PAGES - 1) % rp::PAGES])
            return false;
        s.ran[queue.front()] = 1;
        queue.pop_front();
        return true;
    }

    bool wait_for(const uint64_t &event)
    {
        while (!event)
            if (!run_one())
                return false;
        return true;
    }

    bool write(uint32_t page)
    {
        if (!wait_for(s.ran[page]))
            return false;
        if (guarded && !wait_for(*reinterpret_cast<uint64_t *>(rp::dependent_event(s.at(), page))))
            return false;
        s.ran[page] = 0;
        queue.push_back(page);
        return true;
    }
};

int main()
{
    Game plain(false);
    expect(plain.write(1) && plain.write(0), "the recorder queues page 1 and then page 0, as in both dumps");
    expect(!plain.wait_for(plain.s.ran[0]), "without the guard page 0 is never written");

    Game guarded(true);
    expect(guarded.write(1) && guarded.write(0), "with it the same two writes are queued");
    expect(guarded.wait_for(guarded.s.ran[0]) && guarded.queue.empty(), "and both run");

    Game ordered(true);
    bool ok = true;
    for (uint32_t page = 0; page < 16; page++)
        ok &= ordered.write(page);
    expect(ok && ordered.queue.size() == 16, "pages written in order are queued with no wait");

    std::mt19937 random(1);
    int hung_plain = 0, hung_guarded = 0;
    for (int run = 0; run < 2000; run++) {
        Game a(false), b(true);
        bool a_ok = true, b_ok = true;
        for (int i = 0; i < 60; i++) {
            uint32_t page = random() % rp::PAGES;
            bool step = random() % 2;
            if (a_ok && step)
                a.run_one();
            if (b_ok && step)
                b.run_one();
            a_ok = a_ok && a.write(page);
            b_ok = b_ok && b.write(page);
        }
        hung_plain += !a_ok;
        hung_guarded += !b_ok || !b.wait_for(b.s.ran[b.queue.empty() ? 0 : b.queue.back()]);
    }
    expect(hung_plain > 0 && hung_guarded == 0, "pages written in any order hang the game's code and never the guarded one");

    Storage s;
    expect(rp::dependent_event(s.at(), 19) == reinterpret_cast<uintptr_t>(&s.ran[0]), "page 0's job waits for page 19's");
    expect(!rp::dependent_event(s.at(), rp::PAGES) && !rp::dependent_event(0, 0),
           "a page or storage that is not one is left alone");
    Storage::put(rp::job(s.at(), 4) + rp::JOB_PREVIOUS, 0);
    expect(!rp::dependent_event(s.at(), 3), "a storage whose jobs are not linked page to page is left alone");

    return failed ? 1 : 0;
}
