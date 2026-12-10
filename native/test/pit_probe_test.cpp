// Host-native unit test for the core's pit probe (native/src/core/diagnostics/pit_probe_logic.hpp).
// Built and run by native/test/run_tests.sh pit_probe.

#include "core/diagnostics/pit_probe_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>

namespace pp = runtime::pit_probe;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    char error[128];
    {
        pp::Spec s;
        bool ok = pp::parse("leave:0x34d38e0:0xff0e730,pose:0x34c9120:0xfec7490", s, error, sizeof error);
        expect(ok && s.count == 2, "two pairs parse");
        expect(!std::strcmp(s.pairs[0].name, "leave") && s.pairs[0].thunk == 0x34d38e0 && s.pairs[0].body == 0xff0e730,
               "a pair keeps its name, thunk and body");
        expect(!std::strcmp(s.pairs[1].name, "pose") && s.pairs[1].body == 0xfec7490, "the second pair parses too");
    }
    {
        pp::Spec s;
        expect(!pp::parse("", s, error, sizeof error), "an empty spec is refused");
        expect(!pp::parse("leave:0x10", s, error, sizeof error), "a pair without a body is refused");
        expect(!pp::parse("leave:0x10:zz", s, error, sizeof error), "a body that is not a number is refused");
        expect(!pp::parse(":0x10:0x20", s, error, sizeof error), "a pair without a name is refused");
        expect(!pp::parse("leave:0x10:0x10", s, error, sizeof error), "a thunk equal to its body is refused");
        expect(!pp::parse("leave:0:0x10", s, error, sizeof error), "a zero thunk is refused");
        expect(!pp::parse("a:0x10:0x20,b:0x30:0x20", s, error, sizeof error), "a body named twice is refused");
        expect(!pp::parse("a:0x10:0x20,b:0x20:0x40", s, error, sizeof error), "a body named as another thunk is refused");
        expect(!pp::parse("a_name_that_is_far_too_long_for_the_table:0x10:0x20", s, error, sizeof error),
               "a name past the size is refused");
    }
    {
        char text[600] = {};
        for (int i = 0; i < 17; i++) {
            char one[32];
            std::snprintf(one, sizeof one, "%sp%d:0x%x:0x%x", i ? "," : "", i, 0x100 + i * 0x10, 0x10000 + i * 0x10);
            std::strcat(text, one);
        }
        pp::Spec s;
        expect(!pp::parse(text, s, error, sizeof error), "seventeen pairs are refused");
    }
    {
        size_t out[pp::PAIRS_ARMED];
        expect(pp::armed(0, 0, out) == 0, "no pairs arm nothing");
        expect(pp::armed(7, 2, out) == 2 && out[0] == 0 && out[1] == 1, "two pairs are always armed together");
        expect(pp::armed(3, 1, out) == 1 && out[0] == 0, "one pair is always armed");
        bool seen[5] = {};
        for (uint64_t period = 0; period < 5; period++) {
            size_t n = pp::armed(period, 5, out);
            for (size_t i = 0; i < n; i++)
                seen[out[i]] = true;
        }
        bool all = true;
        for (bool b : seen)
            all = all && b;
        expect(all, "five pairs all come round within five periods");
        expect(pp::armed(1, 5, out) == 2 && out[0] == 2 && out[1] == 3, "the second period moves on by two");
        expect(pp::armed(2, 5, out) == 2 && out[0] == 4 && out[1] == 0, "the rotation wraps");
    }
    {
        pp::Spec s;
        pp::parse("a:0x10:0x1000,b:0x20:0x2000", s, error, sizeof error);
        pp::Hit h = pp::match(s, 0x140000000, 0x140000020);
        expect(h.hit && h.pair == 1 && !h.body, "a thunk address matches its pair");
        h = pp::match(s, 0x140000000, 0x140001000);
        expect(h.hit && h.pair == 0 && h.body, "a body address matches its pair");
        expect(!pp::match(s, 0x140000000, 0x140000011).hit, "another address does not match");
    }
    {
        uint32_t flags = 0;
        expect(pp::body_kind(flags, 3) == pp::KIND_DIRECT, "a body entry without the thunk is direct");
        pp::thunk_entered(flags, 3);
        expect(pp::body_kind(flags, 2) == pp::KIND_DIRECT, "another pair's thunk does not count");
        expect(pp::body_kind(flags, 3) == pp::KIND_THROUGH, "a body entry after its thunk is through it");
        expect(pp::body_kind(flags, 3) == pp::KIND_DIRECT, "the flag is spent by the entry");
    }
    {
        auto t = std::make_unique<pp::Table>();
        expect(t->note({1, pp::KIND_THUNK, 42, 0x1434c0000}), "a new event is kept");
        expect(!t->note({1, pp::KIND_THUNK, 42, 0x1434c0000}), "the same event again is not");
        expect(t->note({1, pp::KIND_THUNK, 43, 0x1434c0000}), "another thread is a new event");
        expect(t->note({1, pp::KIND_DIRECT, 42, 0x1434c0000}), "another kind is a new event");
        size_t seen = 0;
        t->each_new([&](const pp::Event &) { seen++; });
        expect(seen == 3 && t->size() == 3, "each new event is handed out once");
        seen = 0;
        t->each_new([&](const pp::Event &) { seen++; });
        expect(seen == 0, "a logged event is not handed out again");
        for (uint64_t i = 0; i < pp::SLOTS + 5; i++)
            t->note({0, pp::KIND_THUNK, 1, 0x1000 + i});
        expect(t->size() == pp::SLOTS && t->dropped() >= 5, "a full table drops and counts the rest");
    }
    expect(pp::dr7_for(4) == 0x55 && pp::dr7_for(2) == 0x5 && pp::dr7_for(0) == 0, "dr7 enables the used registers");
    expect(!std::strcmp(pp::kind_text(pp::KIND_DIRECT), "body NOT through its thunk"), "a direct entry says so");
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
