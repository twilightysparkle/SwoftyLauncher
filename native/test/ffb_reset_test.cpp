// Host-native unit test for the core's force feedback reset guard (native/src/core/guards/engine/ffb_reset_logic.hpp).
// Built and run by native/test/run_tests.sh ffb_reset.

#include "core/guards/engine/ffb_reset_logic.hpp"

#include <cstdint>
#include <cstdio>

namespace fr = runtime::ffb_reset;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

// The game's side of one tick: the reset is asked for and at least 501 ms passed since the last one the game entered.
struct Game {
    fr::Wheels wheels;
    int effects = 0, wheel = 0;
    uint64_t last_try = 0;
    int tries = 0, created = 0, crashed = 0;

    // alive: the driver makes effects, whatever it answered the reset with.
    void tick(uint64_t now, uint32_t answer, uint64_t blocked = 0, bool alive = false)
    {
        if (wheels.waiting(&effects, &wheel, now) || now - last_try < 501)
            return;
        last_try = now;
        tries++;
        if (!fr::wheel_gone(answer))
            wheels.answered(&effects, &wheel, answer);
        else if (wheels.failed(&effects, &wheel, now + blocked))
            return;
        else if (!alive) {
            crashed++;
            return;
        }
        created++;
    }

    // The wheel took its first reset. The counts start after it.
    void start()
    {
        last_try = 0;
        wheels.answered(&effects, &wheel, 0);
    }
};

static void codes()
{
    expect(fr::wheel_gone(0x80070016u), "the device does not know the command: skipped");
    expect(fr::wheel_gone(0x800703E3u), "the transfer was aborted: skipped");
    expect(fr::wheel_gone(0x800701B1u), "no such device: skipped");
    expect(!fr::wheel_gone(0), "success goes on");
    expect(!fr::wheel_gone(1), "a success code other than 0 goes on");
    expect(!fr::wheel_gone(0x80004001u), "not implemented goes on");
    expect(!fr::wheel_gone(0x8007001Eu), "input lost goes on");
    expect(!fr::wheel_gone(0x8007000Cu), "not acquired goes on");
    expect(!fr::wheel_gone(0x80070005u), "access denied goes on");
    expect(!fr::wheel_gone(0x80040205u), "not exclusively acquired goes on");
    expect(!fr::wheel_gone(0x16u) && !fr::wheel_gone(0x3E3u) && !fr::wheel_gone(0x1B1u), "the bare Windows codes go on");
}

static void pauses()
{
    expect(fr::pause_after(1) == 501 && fr::pause_after(2) == 2000 && fr::pause_after(3) == 5000, "the pause grows");
    expect(fr::pause_after(4) == 10000 && fr::pause_after(5) == 10000 && fr::pause_after(~0u) == 10000, "and stays at 10 s");

    Game g;
    g.start();
    uint64_t at[6] = {};
    for (uint64_t now = 1000; g.tries < 6 && now < 60000; now++) {
        int before = g.tries;
        g.tick(now, 0x800701B1u);
        if (g.tries != before)
            at[before] = now;
    }
    expect(at[0] == 1000 && at[1] == 1501 && at[2] == 3501 && at[3] == 8501 && at[4] == 18501 && at[5] == 28501,
           "a dead wheel is tried after 501 ms, 2 s, 5 s and then every 10 s");
    expect(g.created == 0 && g.crashed == 0, "and never gets effects");

    Game slow;
    slow.start();
    slow.tick(1000, 0x80070016u, 10700);
    slow.tick(12200, 0x80070016u);
    expect(slow.tries == 1, "the pause runs from the end of a try that blocked");
    slow.tick(12201, 0x80070016u);
    expect(slow.tries == 2, "and ends 501 ms after it");
}

static void recovery()
{
    Game g;
    g.start();
    g.tick(1000, 0x800703E3u);
    g.tick(1501, 0x800703E3u);
    g.tick(3501, 0);
    expect(g.created == 1, "a wheel that answers again gets its effects");
    g.tick(4002, 0);
    expect(g.created == 2, "and no pause is left behind");
    g.tick(4503, 0x800703E3u);
    g.tick(5004, 0x800703E3u);
    expect(g.tries == 6, "a later failure starts from the first pause");

    Game harmless;
    harmless.start();
    harmless.tick(1000, 0x80070005u);
    harmless.tick(1501, 0x80070005u);
    expect(harmless.created == 2, "another failure makes the effects as the game does, at the game's own pace");

    fr::Wheels w;
    int effects = 0, wheel = 0;
    w.answered(&effects, &wheel, 0);
    expect(w.answered(&effects, &wheel, 0) == 0, "a reset that never failed has nothing to report");
    expect(w.failed(&effects, &wheel, 1000) == 1 && w.failed(&effects, &wheel, 2000) == 2, "failures in a row are counted");
    expect(w.answered(&effects, &wheel, 0) == 2 && w.answered(&effects, &wheel, 0) == 0, "and reported once");
}

static void never_took_one()
{
    for (uint32_t code : fr::WHEEL_GONE) {
        Game odd;
        for (uint64_t now = 1000; now < 60000; now += 501)
            odd.tick(now, code, 0, true);
        expect(odd.tries == 118 && odd.created == 118, "a wheel that always answers this way but works keeps its effects");
    }

    Game refused;
    refused.tick(1000, 0x80070005u);
    refused.tick(1501, 0x80070016u, 0, true);
    expect(refused.created == 2, "a reset that failed in another way does not count as taken");

    Game dead;
    dead.tick(1000, 0x80070016u);
    expect(dead.crashed == 1, "a wheel that is dead from the start is not covered");

    Game later;
    later.tick(1000, 0x80070016u, 0, true);
    later.tick(1501, 0);
    later.tick(2002, 0x80070016u);
    expect(later.created == 2 && later.crashed == 0, "from its first good reset on a wheel is covered");
}

static void several()
{
    fr::Wheels w;
    int a = 0, b = 0, wheel = 0, other = 0;
    w.answered(&a, &wheel, 0);
    w.answered(&b, &wheel, 0);
    w.failed(&a, &wheel, 1000);
    expect(w.waiting(&a, &wheel, 1500) && !w.waiting(&a, &wheel, 1501), "an effect set waits for its own pause");
    expect(!w.waiting(&b, &wheel, 1001), "another effect set does not wait");
    expect(!w.waiting(&a, &other, 1001), "another wheel in the same effect set does not wait");
    expect(w.failed(&a, &other, 1100) == 0, "and is not covered by the first wheel's good reset");
    expect(!w.waiting(&a, &wheel, 1101) && w.failed(&a, &wheel, 1101) == 0, "the first wheel is forgotten then");
    w.answered(&a, &other, 0);
    expect(w.failed(&a, &other, 1200) == 1, "after its own good reset it counts from the beginning");

    fr::Wheels full;
    int sets[6] = {};
    for (int &set : sets)
        full.answered(&set, &wheel, 0);
    expect(full.failed(&sets[0], &wheel, 1000) == 0 && full.failed(&sets[5], &wheel, 1000) == 1,
           "with more effect sets than places the oldest makes room and is left to the game");
    expect(fr::Wheels{}.failed(nullptr, nullptr, 1000) == 0, "an empty place matches nothing");
}

int main()
{
    codes();
    pauses();
    recovery();
    never_took_one();
    several();
    std::printf(failed ? "%d failed\n" : "all ok\n", failed);
    return failed ? 1 : 0;
}
