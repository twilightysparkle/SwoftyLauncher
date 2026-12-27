// Host-native unit test for a crash at an address without code (native/src/core/diagnostics/crash/lost_code_logic.hpp): the
// caller taken from the stack after a call through an empty pointer, no caller after a return to an overwritten address or
// on a broken stack, and every other crash left as it was. Built and run by native/test/run_tests.sh lost_code.

#include "core/diagnostics/crash/lost_code_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace lc = crash::lost_code;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

constexpr uint64_t LO = 0x100000, HI = 0x110000, SP = 0x108000, CODE = 0x140000000, CODE_END = CODE + 0x1000;
constexpr uint64_t CALLER = CODE + 0x100, INSIDE = CODE + 0x300, HEAP = 0x55500000;

struct Memory {
    std::map<uint64_t, uint64_t> words;
    uint64_t lo = LO, hi = HI;

    bool read(uint64_t from, void *to, size_t n) const
    {
        if (from >= CODE && from < CODE_END && n <= CODE_END - from) {
            memset(to, 0x90, n);
            if (from + n == CALLER)
                static_cast<uint8_t *>(to)[n - 5] = 0xE8;
            return true;
        }
        if (n != 8 || from < lo || from >= hi || hi - from < 8)
            return false;
        auto it = words.find(from);
        uint64_t v = it == words.end() ? 0 : it->second;
        memcpy(to, &v, 8);
        return true;
    }
    bool code(uint64_t a) const { return a >= CODE && a < CODE_END; }
};

static lc::Fault at(uint64_t rip, uint64_t rsp) { return {lc::ACCESS_VIOLATION, 2, lc::EXECUTING, rip, rip, rsp, LO, HI}; }

static std::string headline(const lc::Found &f)
{
    char b[lc::LINE];
    lc::headline(f, b, sizeof b);
    CHECK(strlen(b) < sizeof b - 1);
    return b;
}

static std::vector<std::string> details(const lc::Found &f)
{
    std::vector<std::string> out;
    lc::details(
        f, [](uint64_t a, char *b, size_t cap) { snprintf(b, cap, "game.exe+0x%llx", (unsigned long long)(a - CODE)); },
        [&](const char *line) { out.push_back(line); });
    return out;
}

static bool has(const std::string &s, const char *part) { return s.find(part) != std::string::npos; }

static int callers(const std::vector<std::string> &lines)
{
    int n = 0;
    for (auto &l : lines)
        n += l.starts_with("possible caller, not certain: ");
    return n;
}

static void called()
{
    Memory m;
    m.words = {{SP + 8, CALLER}, {SP + 0x20, INSIDE}, {SP - 0x10, CALLER}, {SP + 0x28, HEAP}};
    lc::Found f;
    CHECK(lc::look(at(0, SP + 8), m, f));
    CHECK(f.arrival == lc::Arrival::Call && f.caller_known && f.top().value == CALLER);
    CHECK(headline(f).starts_with("caller taken from the stack: there is no code at 0x0, "));
    CHECK(has(headline(f), "or its caller if the last step was a jump"));
    auto d = details(f);
    CHECK(d.size() == 12 && callers(d) == 2);
    CHECK(d[0] == "stack rsp-0x40  0000000000000000 0000000000000000 0000000000000000 0000000000000000");
    CHECK(d[2] == "stack rsp+0x0   0000000140000100 0000000000000000 0000000000000000 0000000140000300");
    CHECK(d[10] == "possible caller, not certain: rsp-0x18  game.exe+0x100, after a call");
    CHECK(d[11] == "possible caller, not certain: rsp+0x18  game.exe+0x300");

    CHECK(lc::look(at(HEAP, SP + 8), m, f) && f.caller_known);
    CHECK(has(headline(f), "no code at 0x55500000"));
}

static void returned()
{
    Memory m;
    m.words = {{SP, CALLER}, {SP + 0x30, CALLER}};
    lc::Found f;
    CHECK(lc::look(at(0, SP), m, f));
    CHECK(f.arrival == lc::Arrival::Return && !f.caller_known);
    CHECK(headline(f).starts_with("no caller: "));
    CHECK(has(headline(f), "as after a return to an overwritten address or a jump from inside a function"));
    CHECK(has(headline(f), "just below rsp holds that address"));
    auto d = details(f);
    CHECK(callers(d) == 2);
    CHECK(d[10] == "possible caller, not certain: rsp+0x0   game.exe+0x100, after a call");

    m.words[SP - 8] = HEAP;
    CHECK(lc::look(at(0, SP), m, f) && !f.caller_known);
    CHECK(has(headline(f), "just below rsp holds 0x55500000 by now"));

    m.lo = SP;
    CHECK(lc::look(at(0, SP), m, f) && has(headline(f), "just below rsp cannot be read"));
}

static void broken()
{
    Memory m;
    lc::Found f;
    for (uint64_t top : {uint64_t(0), HEAP, INSIDE, ~uint64_t(0)}) {
        m.words = {{SP + 8, top}};
        CHECK(lc::look(at(0, SP + 8), m, f) && f.arrival == lc::Arrival::Call && !f.caller_known);
        CHECK(has(headline(f), "is no return address of a loaded module"));
    }
    CHECK(details(f).back() == "no possible caller in this part of the stack");

    for (uint64_t rsp : {uint64_t(8), HEAP + 8, ~uint64_t(7)}) {
        CHECK(lc::look(at(0, rsp), m, f) && !f.caller_known);
        CHECK(has(headline(f), "the top of the stack cannot be read"));
        CHECK(has(details(f)[0], "(not readable)"));
    }

    m.words = {{SP + 8, CALLER}};
    lc::Fault other = at(0, SP + 8);
    other.stack_hi = SP;
    CHECK(lc::look(other, m, f) && f.top().after_call && !f.caller_known);

    m.words = {{HI - 8, CALLER}};
    CHECK(lc::look(at(0, HI - 8), m, f) && f.caller_known);
    CHECK(has(details(f)[2], "0000000140000100 (not readable)"));

    CHECK(lc::look(at(0, SP + 4), m, f) && f.arrival == lc::Arrival::Unclear && !f.caller_known);
    CHECK(has(headline(f), "rsp ends in 4, which neither"));
}

static void ordinary()
{
    Memory m;
    m.words = {{SP + 8, CALLER}};
    lc::Found f;
    auto changed = [&](auto change) {
        lc::Fault x = at(0, SP + 8);
        change(x);
        return lc::look(x, m, f);
    };
    CHECK(changed([](lc::Fault &) {}));
    CHECK(!changed([](lc::Fault &x) { x.access = 0; }));
    CHECK(!changed([](lc::Fault &x) { x.access = 1; }));
    CHECK(!changed([](lc::Fault &x) { x.parameters = 0; }));
    CHECK(!changed([](lc::Fault &x) { x.code = 0xC00000FD; }));
    CHECK(!changed([](lc::Fault &x) { x.target = 0x1000; }));
    CHECK(!changed([](lc::Fault &x) { x.rip = x.target = INSIDE; }));
    CHECK(!changed([](lc::Fault &x) {
        x.rip = INSIDE;
        x.target = 0x10;
        x.access = 1;
    }));
}

static void crowded()
{
    Memory m;
    for (uint64_t a = SP - 0x100; a < SP + 0x200; a += 8)
        m.words[a] = CALLER;
    lc::Found f;
    CHECK(lc::look(at(0, SP), m, f));
    CHECK(callers(details(f)) == lc::CALLERS);
}

int main()
{
    called();
    returned();
    broken();
    ordinary();
    crowded();
    if (g_fail) {
        std::printf("lost_code: %d check(s) failed\n", g_fail);
        return 1;
    }
    std::printf("lost_code: all checks passed\n");
    return 0;
}
