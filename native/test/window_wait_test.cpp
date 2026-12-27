#include "core/render/d3d12/window_wait_logic.hpp"

#include <cstdio>
#include <vector>

namespace ww = render::window_wait;

static int failures;

static void check(bool ok, const char *what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

constexpr uint32_t WINDOW = 1, PACER = 2;

// Present on PACER needs `messages` handled by the window thread; the GPU signals once that Present is over.
struct Game {
    ww::Presents presents;
    uint64_t now = 5000;
    int messages = 0, handled = 0, slot = -1, polls = 0;
    bool signalled = false, broken = false, forever = false;

    void present(int needs)
    {
        messages = needs;
        slot = presents.enter(PACER, now);
    }
    uint32_t wait(uint32_t ms)
    {
        polls++;
        if (ms == ww::FOREVER) {
            forever = true;
            return ww::SIGNALLED;
        }
        if (signalled)
            return ww::SIGNALLED;
        now += ms;
        if (polls > 100)
            return ww::FAILED;
        return ww::TIMED_OUT;
    }
    uint32_t wait_or_message(uint32_t ms)
    {
        if (broken)
            return ww::FAILED;
        if (signalled)
            return ww::SIGNALLED;
        if (messages)
            return ww::MESSAGE;
        now += ms;
        return ww::TIMED_OUT;
    }
    void handle_sent()
    {
        handled++;
        if (--messages == 0) {
            presents.leave(slot);
            signalled = true;
        }
    }
    bool present_stuck() const { return presents.stuck(WINDOW, now); }
};

// The places an exe keeps the function's address in: slots its import table names, and ones only their value gives away.
struct Table {
    struct Slot {
        int id = -1;
    };
    int named = 0, by_address = 0;
    bool writable = true;
    int address_searches = 0;
    std::vector<int> taken;

    template <class F> void imports(F &&visit)
    {
        for (int i = 0; i < named; i++)
            visit(Slot{i});
    }
    template <class F> void values(F &&visit)
    {
        address_searches++;
        for (int i = 0; i < by_address; i++)
            visit(Slot{100 + i});
    }
    bool take(const Slot &s)
    {
        if (writable)
            taken.push_back(s.id);
        return writable;
    }
};

static void slots()
{
    using ww::State;
    {
        Table t{.named = 1, .by_address = 3};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::ARMED && !a.by_value && a.slots == 1 && t.taken == std::vector<int>{0} && !t.address_searches,
              "a slot the import table names is taken and nothing is looked for by address");
    }
    {
        Table t{.named = 2};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::ARMED && a.slots == 2 && t.taken.size() == 2, "every slot the import table names is taken");
    }
    {
        Table t{.named = 1, .by_address = 1, .writable = false};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::REFUSED && !a.by_value && !t.address_searches,
              "a named slot that cannot be written is not made up for by address");
    }
    {
        Table t{.by_address = 1};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::ARMED && a.by_value && a.slots == 1 && t.taken == std::vector<int>{100},
              "with no named slot the single one found by address is taken");
    }
    {
        Table t{.by_address = 2};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::SEVERAL && a.slots == 2 && t.taken.empty(), "of two found by address none is taken");
    }
    {
        Table t{};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::NONE && a.slots == 0 && t.taken.empty(), "with none found nothing is taken");
    }
    {
        Table t{.by_address = 1, .writable = false};
        ww::Armed a = ww::take_slots(t);
        check(a.state == State::REFUSED && a.by_value && a.slots == 1, "one found by address that cannot be written is told");
    }
}

int main()
{
    slots();
    {
        Game g;
        g.present(3);
        check(ww::wait(g) == ww::SIGNALLED && g.handled == 3, "a stuck Present gets its messages handled and the wait ends");
        check(g.now >= 5000 + ww::STUCK_MS, "no message is handled before the Present is stuck");
    }
    {
        Game g;
        g.signalled = true;
        g.present(1);
        check(ww::wait(g) == ww::SIGNALLED && g.handled == 0 && g.polls == 1, "a wait the GPU ends handles no message");
    }
    {
        Game g;
        g.messages = 1;
        check(ww::wait(g) == ww::FAILED && g.handled == 0, "with no Present running the wait stays the game's");
    }
    {
        Game g;
        g.broken = true;
        g.present(1);
        check(ww::wait(g) == ww::SIGNALLED && g.forever, "a failed message wait falls back to the game's wait");
    }
    {
        ww::Presents p;
        int own = p.enter(WINDOW, 1);
        check(!p.stuck(WINDOW, 100000), "the window thread's own Present does not count");
        int a = p.enter(PACER, 1000);
        check(!p.stuck(WINDOW, 1999) && p.stuck(WINDOW, 2000), "a Present is stuck after a second");
        int b = p.enter(3, 1500);
        p.leave(a);
        check(!p.stuck(WINDOW, 2000) && p.stuck(WINDOW, 2500), "each Present is followed on its own");
        p.leave(b);
        p.leave(own);
        check(!p.stuck(9, 100000), "nothing is left after every Present returned");
        uint64_t ms = 0;
        int in = p.enter(WINDOW, 3000);
        check(p.inside(WINDOW, 3700, ms) && ms == 700 && !p.inside(PACER, 3700, ms), "a thread's own time inside is known");
        p.leave(in);
        check(!p.inside(WINDOW, 4000, ms), "and ends with its Present");
        for (int i = 0; i < 4; i++)
            p.enter(10 + i, 1);
        int none = p.enter(20, 1);
        p.leave(none);
        check(none == -1, "a fifth thread is not followed");
    }
    {
        constexpr uint32_t SIZE = 0x05, ACTIVATE = 0x06, GETMINMAXINFO = 0x24, STYLECHANGING = 0x7c, STYLECHANGED = 0x7d,
                           SHOW = 0x18, CLOSE = 0x10;
        ww::Held h;
        std::vector<uint32_t> seen;
        int posts = 0;
        auto post = [&] { return ++posts > 0; };
        auto gone_on = [](const ww::Message &) { return true; };
        check(!h.keep({ACTIVATE, 1, 0}), "outside a wait every message goes straight on");
        h.during([&] {
            check(!h.keep({STYLECHANGING, 0, 0}) && !h.keep({STYLECHANGED, 0, 0}) && !h.keep({GETMINMAXINFO, 0, 0}),
                  "what the stuck Present sends is handled in the wait");
            check(h.keep({ACTIVATE, 0, 7}) && h.keep({SHOW, 1, 0}) && h.size() == 2, "a mode change is held back in the wait");
            h.ask(post);
            check(posts == 0, "no replay is asked for during the wait");
        });
        h.ask(post);
        h.ask(post);
        check(posts == 1, "one replay is asked for after the wait");
        check(h.keep({ACTIVATE, 1, 0}) && !h.keep({STYLECHANGED, 0, 0}), "a later one queues behind the held ones");
        bool nested = true, data = false;
        h.replay([&](const ww::Message &m) {
            seen.push_back(m.id * 16 + uint32_t(m.wide));
            data = data || m.data == 7;
            nested = nested && !h.keep({SIZE, 0, 0});
            return true;
        });
        check(seen == std::vector<uint32_t>{ACTIVATE * 16, SHOW * 16 + 1, ACTIVATE * 16 + 1} && data,
              "the held messages are handled in order, as they were sent");
        check(nested, "a size the mode change sends during the replay goes straight on");
        h.ask(post);
        check(h.size() == 0 && !h.keep({ACTIVATE, 1, 0}) && posts == 1, "nothing is held or asked for afterwards");

        h.during([&] { h.keep({ACTIVATE, 0, 0}); });
        int handled = 0;
        h.replay([&](const ww::Message &) {
            if (handled++ == 0)
                h.during([&] { h.keep({SIZE, 0, 0}); });
            return true;
        });
        check(handled == 2 && h.size() == 0, "one held by a wait inside the replay is handled in the same replay");

        h.during([&] {
            h.during([] {});
            check(h.keep({ACTIVATE, 0, 0}) && h.size() == 1, "after a wait inside a handler the outer wait still holds back");
        });
        h.replay(gone_on);
        check(h.size() == 0 && !h.keep({ACTIVATE, 1, 0}), "and nothing is held once both waits are over");

        posts = 0;
        h.during([&] { h.keep({SIZE, 0, 0}); });
        h.ask([] { return false; });
        h.ask(post);
        check(posts == 1, "a replay message that could not be posted is posted again");
        h.during([&] { h.replay(gone_on); });
        check(h.size() == 1, "a replay message a handler's loop takes during a wait handles nothing");
        h.ask(post);
        check(posts == 2, "and another one is posted after that wait");
        h.replay(gone_on);
        check(h.size() == 0 && !h.keep({CLOSE, 0, 0}), "later messages go straight on again");

        h.during([&] {
            h.keep({CLOSE, 0, 0});
            h.keep({ACTIVATE, 1, 0});
        });
        handled = 0;
        h.replay([&](const ww::Message &) {
            handled++;
            return false;
        });
        check(handled == 1 && h.size() == 0, "the replay stops when a close destroys the window");
    }
    return failures != 0;
}
