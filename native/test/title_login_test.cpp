// Host-native unit test for signing in at the title (native/src/core/testing/title_login_logic.hpp).
// Built and run by native/test/run_tests.sh title_login.

#include "core/testing/title_login_logic.hpp"

#include <cstdio>

using runtime::title::Login;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    {
        Login l;
        uint64_t first = 0;
        bool pad = false;
        for (uint64_t t = 1000; t < 1000 + Login::PAD_AFTER && !first; t += 16) {
            pad |= l.pad_due(t);
            if (l.listening(t))
                first = t;
        }
        expect(first >= 1000 + Login::SETTLE && first < 1400, "it signs in as soon as the listener takes keys");
        expect(!pad && !l.pad_due(first + 3000), "without a press of the pad");
    }
    {
        Login l;
        int tries = 0;
        uint64_t last = 0, pad = 0;
        for (uint64_t t = 0; t < 60000; t += 16) {
            if (l.listening(t)) {
                expect(!tries || t - last >= Login::GAP, "a sign-in that did nothing is tried again after a while");
                tries++;
                last = t;
            }
            if (!pad && l.pad_due(t))
                pad = t;
        }
        expect(tries == Login::TRIES && l.tries() == Login::TRIES, "three times at most");
        expect(pad >= last + Login::PAD_AFTER && pad < last + Login::PAD_AFTER + 32, "then the pad takes over for good");
    }
    {
        Login l;
        expect(!l.pad_due(7000) && !l.pad_due(7000 + Login::PAD_AFTER - 1) && l.pad_due(7000 + Login::PAD_AFTER),
               "a listener that never comes up leaves it to the pad");
        expect(!l.updates(), "and the log can say so");
        for (uint64_t t = 20000; t < 20400; t += 16)
            l.listening(t);
        expect(l.tries() == 1 && !l.pad_due(20400), "one that comes up late still signs in, and the pad stops");
    }
    {
        Login l;
        for (uint64_t t = 0; t < 200; t += 16)
            l.listening(t);
        expect(!l.listening(9000) && !l.listening(9200) && l.listening(9300),
               "after the video the listener has to take keys for a moment again");
    }
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
