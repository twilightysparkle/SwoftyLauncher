// Host unit test for core/diagnostics/net_trace/buffer_logic.hpp: the socket trace's lines keep their order, a full
// buffer drops and counts, and the cap line is the last one. native/test/run_tests.sh net_trace_buffer builds and runs it.
#include "core/diagnostics/net_trace/buffer_logic.hpp"

#include <cstdio>

static int failed = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    std::string out;
    {
        net_trace::Buffer b;
        b.open(32, 1000);
        b.put("one\n");
        b.put("two\n");
        b.take(out);
        expect(out == "one\ntwo\n", "the lines come out in order");
        const char *kept = out.data();
        b.take(out);
        expect(out.empty(), "each line comes out once");
        b.put("three\n");
        b.take(out);
        expect(out == "three\n" && out.data() == kept, "the two buffers take turns, without a new allocation");
        const std::string line = "0123456789\n";
        for (int i = 0; i < 5; i++)
            expect(b.put(line), "a line for a full buffer does not end the trace");
        b.take(out);
        expect(out == line + line + "# 3 line(s) dropped: the drive took too long to write the trace\n",
               "a full buffer drops the newest lines and counts them");
        b.put("next\n");
        b.take(out);
        expect(out == "next\n", "the count is told once");
    }
    {
        net_trace::Buffer b;
        b.open(1000, 10);
        expect(b.put("12345678\n") && !b.put("9\n"), "the line over the cap ends the trace");
        expect(!b.put("x"), "nothing follows it");
        b.take(out);
        expect(out == "12345678\n# log cap of 10 bytes reached; trace stopped\n", "the cap line is the last one");
        b.take(out);
        expect(out.empty(), "and is written once");
    }
    if (failed) {
        std::printf("%d check(s) failed\n", failed);
        return 1;
    }
    std::printf("net trace buffer: all checks passed\n");
    return 0;
}
