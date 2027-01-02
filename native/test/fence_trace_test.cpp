#include "core/render/fence_trace_logic.hpp"

#include <cstdio>
#include <string>

namespace ft = render::fence_trace;

int fails;

void expect(bool ok, const char *what)
{
    std::printf("%s %s\n", ok ? "ok  :" : "FAIL:", what);
    fails += !ok;
}

bool has(const std::string &text, const char *part) { return text.find(part) != std::string::npos; }

std::string report(const ft::Table &t, uintptr_t waiting, uint64_t done)
{
    char out[4096];
    size_t n = t.report(out, sizeof out, waiting, 40000, [&](uintptr_t) { return done; });
    return std::string(out, n);
}

int main()
{
    expect(ft::wanted(nullptr, true, false), "frame generation on records");
    expect(!ft::wanted(nullptr, false, false), "frame generation off records nothing");
    expect(!ft::wanted(nullptr, true, true), "another hooker of the same entry points keeps it off");
    expect(!ft::wanted("0", true, false) && ft::wanted("1", false, true), "SWOFTY_FENCE_TRACE decides over both");

    ft::Table t;
    ft::Table::Fence a = t.fence(0xa0);
    expect(a.fresh && !t.fence(0xa0).fresh, "a fence is new once");
    int b = t.fence(0xb0).slot;
    t.event(a.slot, 0x11, 7, 100, 10000);
    t.signal(a.slot, 0xd1, 0, 5, 9000);
    t.signal(a.slot, 0xc1, 2, 6, 9500);
    t.queue_waits(b, 0xc1, 2, 9, 9800);

    std::string r = report(t, 0x11, 6);
    expect(has(r, "handle 0x11: fence 0xa0 value 7, completed 6 (not reached), set 30.0 s ago by thread 100"),
           "the main thread's wait is matched to its fence");
    expect(has(r, "last signalled by compute queue 0xc1 with 6, 30.5 s ago"), "with its last signaller");
    expect(has(r, "queue wait not met: compute queue 0xc1 waits for fence 0xb0 value 9, completed 6"), "an unmet queue wait");
    expect(has(r, "no Signal of that fence recorded"), "a fence nobody signalled");
    expect(has(r, "direct queue 0xd1 last Signal: fence 0xa0 value 5") &&
               has(r, "compute queue 0xc1 last Wait: fence 0xb0 value 9"),
           "each queue's last Signal and Wait");
    expect(has(report(t, 0x11, 9), "(reached)") && has(report(t, 0x11, 9), "no recorded queue wait is unmet"), "a reached value");
    expect(has(report(t, 0x22, 6), "no recorded SetEventOnCompletion names"), "an unknown handle");
    expect(has(report(t, 0, 6), "wait handle is not known"), "no handle");

    t.forget(0xa0);
    expect(!has(report(t, 0x11, 6), "0xa0"), "a destroyed fence is no longer read");

    for (int i = 0; i < ft::Table::kFences + 4; i++)
        t.fence(0x1000 + i);
    expect(t.fence(0x9999).slot == -1, "a full table takes no new fence");

    char small[32];
    size_t n = t.report(small, sizeof small, 0, 0, [](uintptr_t) { return uint64_t(0); });
    expect(n < sizeof small && !small[n], "a short buffer is not overrun");

    std::printf(fails ? "%d check(s) failed\n" : "all checks passed\n", fails);
    return fails ? 1 : 0;
}
