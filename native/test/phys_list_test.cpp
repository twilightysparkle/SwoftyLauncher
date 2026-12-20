// Host-native unit test for the core's physics body list guard (native/src/core/guards/engine/phys_list_logic.hpp).
// Built and run by native/test/run_tests.sh phys_list.

#include "core/guards/engine/phys_list_logic.hpp"

#include <cstdio>
#include <map>
#include <string>
#include <vector>

namespace pl = runtime::phys_list;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct List {
    std::map<uintptr_t, uintptr_t> next;
    uintptr_t step(uintptr_t n) const
    {
        auto it = next.find(n);
        return it == next.end() ? 0 : it->second;
    }
};

static List chain(size_t n, uintptr_t first = 0x1000)
{
    List l;
    for (size_t i = 0; i < n; i++)
        l.next[first + i * 0x10] = i + 1 < n ? first + (i + 1) * 0x10 : 0;
    return l;
}

int main()
{
    auto step = [](const List &l) { return [&l](uintptr_t n) { return l.step(n); }; };

    List ok = chain(5);
    pl::Walk w = pl::walk(0x1000, step(ok), pl::ISLAND_CAP);
    expect(w.ended && w.length == 5, "a list of five nodes ends after five steps");
    expect(pl::walk(0, step(ok), pl::ISLAND_CAP).ended, "an empty list ends at once");

    List self;
    self.next[0x2000] = 0x2000;
    w = pl::walk(0x2000, step(self), pl::ISLAND_CAP);
    expect(!w.ended && w.length == pl::ISLAND_CAP, "a body linked to itself stops at the cap");

    List big = chain(pl::ISLAND_CAP);
    expect(pl::walk(0x1000, step(big), pl::ISLAND_CAP).ended, "a list of exactly cap nodes still ends");
    List bigger = chain(pl::ISLAND_CAP + 1);
    expect(!pl::walk(0x1000, step(bigger), pl::ISLAND_CAP).ended, "one node over the cap does not end inside it");

    pl::Cycle none = pl::find_cycle(0x1000, step(ok), 1000);
    expect(!none.found, "no cycle in a list that ends");
    expect(!pl::find_cycle(0x1000, step(bigger), 100000).found, "a long list that ends has no cycle either");

    pl::Cycle one = pl::find_cycle(0x2000, step(self), 1000);
    expect(one.found && one.start == 0x2000 && one.closing == 0x2000 && one.tail == 0 && one.loop == 1,
           "the self-link is a cycle of one node that closes at itself");

    List tail = chain(6);
    tail.next[0x1050] = 0x1020;
    pl::Cycle t = pl::find_cycle(0x1000, step(tail), 1000);
    expect(t.found && t.start == 0x1020 && t.closing == 0x1050 && t.tail == 2 && t.loop == 4,
           "a tail of two nodes into a loop of four closes at the last node");

    List ring = chain(4);
    ring.next[0x1030] = 0x1000;
    pl::Cycle r = pl::find_cycle(0x1000, step(ring), 1000);
    expect(r.found && r.start == 0x1000 && r.closing == 0x1030 && r.tail == 0 && r.loop == 4,
           "a ring with no tail closes at the node before the head");

    expect(!pl::find_cycle(0x1000, step(tail), 3).found, "a search over its step limit gives up without a verdict");

    List fix = chain(6);
    fix.next[0x1050] = 0x1020;
    auto cut = [&fix](uintptr_t n) { fix.next[n] = 0; };
    pl::Cycle rep = pl::repair(0x1000, step(fix), cut, 64);
    expect(rep.found, "repair finds the cycle");
    w = pl::walk(0x1000, step(fix), 64);
    expect(w.ended && w.length == 6, "after the cut every node is still on the list and the list ends");

    List sane = chain(8);
    bool touched = false;
    auto cut_sane = [&touched](uintptr_t) { touched = true; };
    expect(!pl::repair(0x1000, step(sane), cut_sane, 64).found && !touched, "repair leaves a list that ends alone");

    List selfl = chain(3);
    selfl.next[0x1010] = 0x1010;
    auto cut_self = [&selfl](uintptr_t n) { selfl.next[n] = 0; };
    pl::repair(0x1000, step(selfl), cut_self, 64);
    w = pl::walk(0x1000, step(selfl), 64);
    expect(w.ended && w.length == 2, "a self-link mid list is cut and the list ends there");

    expect(pl::same_body(0x40, 0x40) && !pl::same_body(0x40, 0x48) && !pl::same_body(0, 0),
           "a contact is the same body on both ends only for equal non-null pointers");

    pl::Limiter lim;
    pl::Limiter::Verdict v = lim.hit(pl::Case::same_body, 1000);
    expect(v.log && v.total == 1 && v.suppressed == 0, "the first hit of a case logs");
    v = lim.hit(pl::Case::same_body, 1001);
    expect(!v.log && v.total == 2, "a second hit inside the gap does not");
    v = lim.hit(pl::Case::island_cycle, 1002);
    expect(v.log, "another case logs on its own");
    v = lim.hit(pl::Case::same_body, 1000 + pl::LOG_GAP_MS);
    expect(v.log && v.suppressed == 1 && v.total == 3, "after the gap it logs again with the count it held back");

    std::vector<std::string> mods = {"C:\\Games\\F1\\F1_25.exe", "C:\\Windows\\System32\\kernel32.dll",
                                     "C:\\Games\\F1\\swofty\\addons\\parts\\parts_detach.dll",
                                     "C:/Games/F1/Swofty/Addons/contact/contact_physics.dll"};
    expect(pl::addon_names(mods) == "parts_detach.dll, contact_physics.dll", "only the add-on modules are named");
    expect(pl::addon_names({"C:\\Windows\\a.dll"}) == "none", "no add-on modules reads none");

    pl::Context x;
    x.entry = 0x1000;
    x.a = 0x2000;
    x.stamp = 7;
    x.total = 3;
    std::string line = pl::describe(pl::Case::same_body, x, "parts_detach.dll");
    expect(line.find("one body on both ends") != std::string::npos && line.find("parts_detach.dll") != std::string::npos &&
               line.find("0x2000") != std::string::npos,
           "the same-body line names the case, the body and the add-ons");
    x.cycle = t;
    x.head = 0x1000;
    line = pl::describe(pl::Case::world_cycle, x, "none");
    expect(line.find("world body list") != std::string::npos && line.find("closed by 0x1050") != std::string::npos,
           "the cycle line names the list and the node that closes it");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
