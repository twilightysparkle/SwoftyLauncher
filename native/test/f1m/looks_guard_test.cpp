// Host unit test of the career.looks self-healing guard (native/f1m/core/looks_guard.cpp): the marker's text, the
// strike and cool-down rules, and the file the guard keeps between two runs.
#include <filesystem>
#include <string>

#include "looks_guard.hpp"
#include "paths.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;
using namespace f1m::looks_guard;

namespace {

void text_round_trips()
{
    Record r{"applied", 2, 3, 1234};
    Record back = parse(format(r));
    expect(back.state == "applied" && back.strikes == 2 && back.cool == 3 && back.at_ms == 1234,
           "a record parses back: " + format(r));
    expect(parse("").state == "ok" && parse("not json").state == "ok" && parse("{\"state\":\"nonsense\"}").state == "ok",
           "an unreadable or unknown marker is a clean one");
    expect(parse("{\"state\":\"cooling\",\"strikes\":99,\"cool\":99999}").strikes == MAX_STRIKES &&
               parse("{\"state\":\"cooling\",\"strikes\":99,\"cool\":99999}").cool <= MAX_STRIKES * COOL_STARTS * 4,
           "the counts are clamped");
}

void rules()
{
    Verdict v = at_start(Record{}, false, 10);
    expect(!v.paused && v.next.state == "ok" && v.next.strikes == 0, "a clean marker starts allowed");
    Verdict quit = at_start(Record{"applied", 0, 0, 5}, false, 15);
    expect(!quit.paused && quit.next.strikes == 0 && quit.next.state == "ok",
           "a marker with no fault behind it (a quit) is no strike");
    Record applied{"applied", 0, 0, 5};
    v = at_start(applied, true, 20);
    expect(v.paused && v.next.strikes == 1 && v.next.state == "cooling" && v.next.cool == cool_for(1) - 1 &&
               has(v.reason, "strike 1"),
           "a marker still set is a strike and pauses this start: " + v.reason);
    v = at_start(v.next, false, 30);
    expect(!v.paused && v.next.state == "ok" && v.next.strikes == 1,
           "after the cool-down the path is tried again and the strike stays");
    Record second = at_start(Record{"applied", 1, 0, 0}, true, 40).next;
    expect(second.strikes == 2 && second.cool + 1 == cool_for(2) && cool_for(2) > cool_for(1),
           "a second strike pauses for longer");
    Record cap = at_start(Record{"applied", MAX_STRIKES, 0, 0}, true, 50).next;
    expect(cap.strikes == MAX_STRIKES, "strikes stop at the cap");
    Verdict first = at_start(applied, true, 60, true);
    expect(!first.paused && first.next.state == "ok" && first.next.strikes == 0 && first.next.unseen == 1,
           "one bad exit the core never saw is no strike");
    Record again = first.next;
    again.state = "applied";
    v = at_start(again, true, 70, true);
    expect(v.paused && v.next.strikes == 1 && v.next.unseen == 0, "a second one in a row is a strike");
    expect(at_start(again, false, 70).next.unseen == 0, "a clean quit in between starts over");
    expect(parse(format(first.next)).unseen == 1, "the unseen exit is remembered");
    int paused_starts = 0;
    Record walk = at_start(Record{"applied", 1, 0, 0}, true, 0).next;
    for (int i = 0; i < 20; i++) {
        Verdict s = at_start(walk, false, i);
        paused_starts += s.paused ? 1 : 0;
        walk = s.next;
    }
    expect(paused_starts == cool_for(2) - 1 && walk.state == "ok",
           "a strike's pause ends by itself: " + std::to_string(paused_starts));
}

void guard_between_runs()
{
    check::TempDir dir("looks-guard");
    std::filesystem::path native = dir.path / "native", saved = dir.path / "saved";
    std::filesystem::create_directories(native);
    int64_t clock = 1000;
    auto wall = [&] { return clock++; };
    {
        LooksGuard g(saved, wall);
        expect(g.start(native, "").empty() && !g.paused() && !g.pending(), "a first run is allowed");
        g.applied();
        expect(g.pending(), "an apply sets the marker");
    }
    {
        LooksGuard g(saved, wall);
        expect(g.start(native, "").empty() && g.strikes() == 0 && !g.pending(),
               "a run that ended with the marker set and no fault is no strike");
        g.applied();
        check::write(saved / "looks-fault.flag", "1");
    }
    {
        LooksGuard g(saved, wall);
        std::string why = g.start(native, "");
        expect(g.paused() && !why.empty() && g.strikes() == 1, "the run after an unconfirmed apply is paused: " + why);
        g.applied();
        expect(!g.pending(), "a paused guard never sets a marker");
    }
    {
        LooksGuard g(saved, wall);
        expect(g.start(native, "").empty() && g.strikes() == 1, "the next run tries again");
        int armed = 0, disarmed = 0;
        fault_flag().arm = [&](const std::filesystem::path &) { armed++; };
        fault_flag().disarm = [&] { disarmed++; };
        g.applied();
        g.trusted();
        expect(armed == 1 && disarmed == 1, "an apply arms the fault flag and a trusted one disarms it");
        fault_flag() = {};
        expect(!g.pending() && g.strikes() == 0, "a trusted apply clears the marker and the strikes");
    }
    {
        LooksGuard g(saved, wall);
        expect(g.start(native, "").empty() && g.strikes() == 0, "the run after a trusted one is clean");
    }
    {
        LooksGuard g(saved, wall);
        expect(has(g.start(native, "off"), "SWOFTY_F1M_LOOKS") && g.paused(), "SWOFTY_F1M_LOOKS=off pauses the path");
        LooksGuard h(saved, wall);
        expect(has(h.start(native, "0"), "SWOFTY_F1M_LOOKS"), "and so does 0");
        LooksGuard k(saved, wall);
        expect(k.start(native, "on").empty(), "any other value is ignored");
    }
    {
        check::write(native / "looks.off", "");
        LooksGuard g(saved, wall);
        expect(has(g.start(native, ""), "looks.off") && g.paused(), "looks.off pauses the path for good");
    }
    {
        LooksGuard g({}, wall);
        std::filesystem::remove(native / "looks.off");
        expect(g.start(native, "").empty() && !g.paused(), "without a folder the guard is inert");
        g.applied();
        g.trusted();
    }
}

} // namespace

int main()
{
    text_round_trips();
    rules();
    guard_between_runs();
    return check::done("f1m looks guard");
}
