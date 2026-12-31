// Host unit test of the `mixin` table (native/f1m/core/mixin.cpp) over a fake game (ue_world.hpp): what a target may be,
// and the chain of handlers behind one hook, run through its real jumps.
#include <string>
#include <vector>

#include "clock.hpp"
#include "mixin.hpp"

#include "ue_world.hpp"

namespace sf = swofty::f1m;
using check::expect;
using check::has;
using sf::Code;

namespace {

constexpr const char *ONE = "000-a.one-0.dll", *TWO = "001-b.two-0.dll", *GET_DAY = "game.db.get_day";
constexpr const char *PATTERN = "48 89 5C 24 ?? 57 48 83 EC 20";

// More than fits in registers, so a link that moves the stack would show.
using Fn = int (*)(int, double, int, int, int, int, int, int);
std::string order;

int game(int a, double b, int c, int d, int e, int f, int g, int h)
{
    order += "g";
    return a + static_cast<int>(b) + c + d + e + f + g + h;
}

template <char Name> struct Link {
    static inline Fn orig;
    static inline bool stops = false;
    static int run(int a, double b, int c, int d, int e, int f, int g, int h)
    {
        order += Name;
        return stops ? -1 : orig(a, b, c, d, e, f, g, h) + 100;
    }
};

int call(World &w, uintptr_t at)
{
    order.clear();
    const auto it = w.detours.find(at);
    const Fn fn = it == w.detours.end() ? &game : reinterpret_cast<Fn>(it->second);
    return fn(1, 2.0, 3, 4, 5, 6, 7, 8);
}

} // namespace

static void targets(World &w, uintptr_t body)
{
    expect(sf::mixin::resolve(GET_DAY).value_or(0) == body, "a row resolves to its function");
    expect(!sf::mixin::resolve("no.such.row") && !sf::mixin::resolve(""), "a name that is no row is refused");
    expect(!sf::mixin::resolve(sf::mixin::sig("zz")) && !sf::mixin::resolve(sf::mixin::sig("48 89")),
           "a pattern that does not parse, or is too short");
    expect(has(sf::mixin::resolve(sf::mixin::sig("DE AD BE EF 01 02 03")).status.reason, "matches nothing"),
           "one that matches nothing");
    expect(has(sf::mixin::resolve(sf::mixin::sig("40 53 48 83 EC 20 90")).status.reason, "matches 2 places"),
           "one that matches twice");
    expect(sf::mixin::resolve(sf::mixin::sig(PATTERN)).value_or(0) == body, "and one that matches once");
    using L = Link<'x'>;
    for (const char *own : {"ue.game_engine_tick", "race.sim_step", "career.flow.advance_days"})
        expect(has(sf::mixin::wrap(own, &L::run, L::orig).status.reason, "the core itself hooks"),
               std::string(own) + " is the core's own");
    expect(has(sf::mixin::wrap("ue.process_event", &L::run, L::orig).status.reason, "ue.hook"),
           "ProcessEvent goes through ue.hook");
    expect(has(sf::mixin::wrap("ue.guobjectarray", &L::run, L::orig).status.reason, "not the start of a function"),
           "data is not wrapped");
    w.attach_fails = "no room";
    expect(sf::mixin::wrap(GET_DAY, &L::run, L::orig).status.code == Code::unavailable && !L::orig,
           "a hook that can't go in leaves no original");
    w.attach_fails.clear();
}

static void chain(World &w, uintptr_t body)
{
    using A = Link<'a'>;
    using B = Link<'b'>;
    using C = Link<'c'>;
    expect(call(w, body) == 36 && order == "g", "the game's own");
    Started::as(TWO);
    auto b = sf::mixin::wrap(GET_DAY, &B::run, B::orig);
    expect(b && call(w, body) == 136 && order == "bg", "one handler, with every argument");
    // The code of the function is not what it was any more.
    std::memset(reinterpret_cast<void *>(body), 0xe9, 5);
    Started::as(ONE);
    auto a = sf::mixin::wrap(sf::mixin::sig("48 89 5C 24 08 57 48 83 EC 20"), &A::run, A::orig);
    expect(a && call(w, body) == 236 && order == "abg", "a second addon's, found by its pattern, runs by load order");
    auto c = sf::mixin::wrap(GET_DAY, &C::run, C::orig, 5);
    expect(c && call(w, body) == 336 && order == "cabg", "a higher priority runs first");
    expect(w.detours.size() == 1, "one hook however many handlers");
    expect(!sf::mixin::wrap(GET_DAY, &A::run, A::orig), "a handler goes on a target once");
    A::stops = true;
    expect(call(w, body) == 99 && order == "ca", "a handler that does not go on ends the chain");
    A::stops = false;
    expect(!sf::mixin::drop(b->id()), "an addon can't take out another's hook");

    const Fn kept = A::orig;
    a->reset();
    expect(call(w, body) == 236 && order == "cbg", "one that is taken out is skipped");
    order.clear();
    expect(kept(1, 2.0, 3, 4, 5, 6, 7, 8) == 136 && order == "bg", "and its original still goes on from its place");
    c->reset();
    order.clear();
    expect(C::orig(1, 2.0, 3, 4, 5, 6, 7, 8) == 136 && order == "bg", "past others that are out too");
    a = sf::mixin::wrap(GET_DAY, &A::run, A::orig, -1);
    expect(a && A::orig == kept && call(w, body) == 236 && order == "bag", "back in, it has the original it had");

    expect(f1m::mixin_drop(f1m::plugins().named(TWO)), "an unload tells that the plugin had a handler in");
    expect(call(w, body) == 136 && order == "ag", "and takes it out");
    expect(f1m::mixin_drop(f1m::plugins().named(ONE)) && call(w, body) == 36 && order == "g",
           "with every handler out the game's own runs");
}

int main()
{
    f1m::set_clock(check::test_time);
    {
        World w;
        const uintptr_t code = w.alloc(4096), body = code + 256;
        const uint8_t once[] = {0x48, 0x89, 0x5c, 0x24, 0x08, 0x57, 0x48, 0x83, 0xec, 0x20},
                      twice[] = {0x40, 0x53, 0x48, 0x83, 0xec, 0x20, 0x90};
        std::memcpy(reinterpret_cast<void *>(body), once, sizeof once);
        std::memcpy(reinterpret_cast<void *>(code + 1024), twice, sizeof twice);
        std::memcpy(reinterpret_cast<void *>(code + 2048), twice, sizeof twice);
        w.sections = {{code, 4096}};
        w.own[body] = reinterpret_cast<void *>(&game);
        Started s(w);
        s.rows[GET_DAY].address = s.rows[GET_DAY].site = body;
        s.start();
        uintptr_t at = 1;
        expect(f1m::mixin_table()->resolve(GET_DAY, &at).code == SWOFTY_F1M_REFUSED && !at, "a call from no plugin is refused");
        Started::as(ONE);
        sf::detail::load(f1m::host_for(ONE), [] {});
        targets(w, body);
        chain(w, body);
        expect(!f1m::mixin_drop(nullptr), "a plugin that never wrapped anything may go");
    }
    return check::done("f1m mixin");
}
