// Host-native unit test for the graphics heap log (native/src/core/diagnostics/graphics_heap_logic.hpp): what is kept of
// a failed CreateHeap, which failures are logged, and the freeze report's line.
// Built and run by native/test/run_tests.sh graphics_heap.

#include "core/diagnostics/graphics_heap_logic.hpp"

#include <cstdio>
#include <cstring>
#include <vector>

namespace gh = runtime::graphics_heap;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Told {
    uint32_t number;
    bool last;
    gh::Failure f;
};

static std::vector<Told> drain(gh::Failures &all)
{
    std::vector<Told> out;
    all.drain([&](const gh::Failure &f, uint32_t number, bool last) { out.push_back({number, last, f}); });
    return out;
}

int main()
{
    constexpr uint64_t MIB = 1 << 20;
    char line[256];
    {
        gh::Failures all;
        CHECK(drain(all).empty());
        CHECK(gh::report_line(all, 5000, line, sizeof line) == 0 && !line[0]);
        all.note(gh::OUT_OF_MEMORY, 128 * MIB, 1000);
        CHECK(gh::report_line(all, 5000, line, sizeof line) && std::strstr(line, "4.0 s before"));
        auto told = drain(all);
        CHECK(told.size() == 1 && told[0].number == 1 && !told[0].last);
        CHECK(told[0].f.hr == gh::OUT_OF_MEMORY && told[0].f.bytes == 128 * MIB && told[0].f.ms == 1000);
        CHECK(drain(all).empty());
        size_t n = gh::report_line(all, 13500, line, sizeof line);
        CHECK(n == std::strlen(line));
        CHECK(!std::strcmp(line, "out of graphics memory: the game could not create a graphics memory heap of 128.0 MiB (error "
                                 "0x8007000e) 12.5 s before this report; 1 failure(s) since the game started\n"));
        CHECK(gh::report_line(all, 1000 + gh::RECENT_MS, line, sizeof line) && !std::strncmp(line, "out of ", 7));
        CHECK(gh::report_line(all, 1001 + gh::RECENT_MS, line, sizeof line) && !std::strncmp(line, "graphics memory: ", 17));
        CHECK(gh::report_line(all, 13500, line, 10) == 9 && std::strlen(line) == 9);
        all.note(int32_t(0x887a0005), 4 * MIB, 14000);
        CHECK(drain(all).size() == 1);
        CHECK(gh::report_line(all, 15000, line, sizeof line) && !std::strncmp(line, "graphics memory: ", 17));
        CHECK(std::strstr(line, "4.0 MiB (error 0x887a0005) 1.0 s") && std::strstr(line, "2 failure(s)"));
    }
    {
        gh::Failures all;
        for (uint32_t i = 0; i < gh::SLOTS + 4; i++)
            all.note(gh::OUT_OF_MEMORY, i, 100 + i);
        auto told = drain(all);
        CHECK(told.size() == gh::SLOTS && told.front().number == 5 && told.back().number == gh::SLOTS + 4);
        CHECK(told.front().f.bytes == 4 && told.back().f.bytes == gh::SLOTS + 3);
    }
    {
        gh::Failures all;
        uint32_t lines = 0, last = 0;
        for (uint32_t i = 0; i < gh::LINES + 10; i++) {
            all.note(gh::OUT_OF_MEMORY, 7, 100 + i);
            for (const Told &t : drain(all)) {
                lines++;
                if (t.last)
                    last = t.number;
            }
        }
        CHECK(lines == gh::LINES && last == gh::LINES);
        CHECK(all.latest().ms == 100 + gh::LINES + 9 && all.total() == gh::LINES + 10);
    }
    if (g_fail) {
        std::printf("graphics heap test: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("graphics heap test OK\n");
    return 0;
}
