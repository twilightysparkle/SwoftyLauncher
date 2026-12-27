#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>

#include "core/diagnostics/crash/report_text_logic.hpp"

// An execute fault at an address without code (0 above all): rip names nothing, so the stack list has nowhere to start.
// The stack pointer tells how the thread got there. A call leaves rsp at 8 mod 16 with the return address on top, and
// the list starts at that one; a jump as a function's last step looks the same, with its caller's address on top. A
// return leaves rsp at 0 mod 16, with the slot it took the address from just below rsp, and so does a jump from inside a
// function, a dead hook's for one: what is on top is no return address then. test/lost_code_test.cpp pins the rules.
// Nothing here allocates; Memory reads guarded (read) and says whether an address is executable memory of a loaded
// module (code).
namespace crash::lost_code {

constexpr uint32_t ACCESS_VIOLATION = 0xC0000005;
constexpr uint64_t EXECUTING = 8;
constexpr int BELOW = 8, ABOVE = 32, WORDS = BELOW + ABOVE, ROW = 4, CALLERS = 12;
constexpr size_t LINE = 400;

struct Fault {
    uint32_t code = 0, parameters = 0;
    uint64_t access = 0, target = 0, rip = 0, rsp = 0, stack_lo = 0, stack_hi = 0;
};

enum class Arrival { Call, Return, Unclear };

struct Word {
    uint64_t value = 0;
    bool read = false, code = false, after_call = false;
};

struct Found {
    uint64_t rip = 0, rsp = 0;
    Arrival arrival = Arrival::Unclear;
    bool caller_known = false;
    Word words[WORDS];
    const Word &top() const { return words[BELOW]; }
    const Word &below() const { return words[BELOW - 1]; }
};

template <class Memory> bool look(const Fault &f, const Memory &memory, Found &found)
{
    if (f.code != ACCESS_VIOLATION || f.parameters < 2 || f.access != EXECUTING || f.target != f.rip || memory.code(f.rip))
        return false;
    found = {};
    found.rip = f.rip;
    found.rsp = f.rsp;
    found.arrival = f.rsp % 16 == 8 ? Arrival::Call : f.rsp % 16 == 0 ? Arrival::Return : Arrival::Unclear;
    for (int i = 0; i < WORDS; i++) {
        Word &w = found.words[i];
        uint8_t before[8];
        w.read = memory.read(f.rsp + uint64_t(int64_t(i - BELOW) * 8), &w.value, sizeof w.value);
        if (!w.read)
            w.value = 0;
        w.code = w.read && memory.code(w.value);
        w.after_call = w.code && memory.read(w.value - sizeof before, before, sizeof before) && report_text::call_before(before);
    }
    bool on_stack = f.rsp >= f.stack_lo && f.rsp < f.stack_hi && f.stack_hi - f.rsp >= 8;
    found.caller_known = found.arrival == Arrival::Call && on_stack && found.top().after_call;
    return true;
}

// The first line: how the thread got there and whether the list starts at a caller taken from the stack.
inline void headline(const Found &f, char *out, size_t cap)
{
    constexpr const char *CALLED = "rsp ends in 8 as after a call";
    constexpr const char *RETURNED = "rsp ends in 0 as after a return to an overwritten address or a jump from inside a function";
    auto rip = (unsigned long long)f.rip, top = (unsigned long long)f.top().value, below = (unsigned long long)f.below().value;
    if (f.caller_known)
        snprintf(
            out, cap,
            "caller taken from the stack: there is no code at 0x%llx, and %s, so the list starts at the return address on top "
            "of the stack: the function that called, or its caller if the last step was a jump",
            rip, CALLED);
    else if (f.arrival == Arrival::Call && !f.top().read)
        snprintf(out, cap, "no caller: there is no code at 0x%llx, and %s, but the top of the stack cannot be read", rip, CALLED);
    else if (f.arrival == Arrival::Call)
        snprintf(out, cap,
                 "no caller: there is no code at 0x%llx, and %s, but the top of the stack (0x%llx) is no return address of a "
                 "loaded module on this thread's stack",
                 rip, CALLED, top);
    else if (f.arrival == Arrival::Unclear)
        snprintf(out, cap,
                 "no caller: there is no code at 0x%llx, and rsp ends in %x, which neither a call nor a return leaves behind",
                 rip, unsigned(f.rsp % 16));
    else if (!f.below().read)
        snprintf(out, cap, "no caller: there is no code at 0x%llx, and %s; the word just below rsp cannot be read", rip,
                 RETURNED);
    else if (f.below().value == f.rip)
        snprintf(out, cap, "no caller: there is no code at 0x%llx, and %s; the word just below rsp holds that address", rip,
                 RETURNED);
    else
        snprintf(out, cap, "no caller: there is no code at 0x%llx, and %s; the word just below rsp holds 0x%llx by now", rip,
                 RETURNED, below);
}

// Where words[i] lies, as rsp-0x40 or rsp+0x8.
inline void place(int i, char (&out)[16])
{
    int at = (i - BELOW) * 8;
    snprintf(out, sizeof out, "rsp%c0x%x", at < 0 ? '-' : '+', unsigned(at < 0 ? -at : at));
}

// The raw stack around rsp and the values in it that point into the code of a loaded module. name(address, out, cap)
// writes module+offset, put(line) takes one line.
template <class Name, class Put> void details(const Found &f, Name name, Put put)
{
    char line[LINE], at[16];
    for (int i = 0; i < WORDS; i += ROW) {
        place(i, at);
        int n = snprintf(line, sizeof line, "stack %-9s", at);
        for (int k = i; k < i + ROW; k++)
            n += f.words[k].read ? snprintf(line + n, sizeof line - n, " %016llx", (unsigned long long)f.words[k].value)
                                 : snprintf(line + n, sizeof line - n, " (not readable) ");
        put(line);
    }
    int shown = 0;
    for (int i = 0; i < WORDS && shown < CALLERS; i++) {
        const Word &w = f.words[i];
        if (!w.code || (f.caller_known && i == BELOW))
            continue;
        char module[LINE / 2];
        name(w.value, module, sizeof module);
        place(i, at);
        snprintf(line, sizeof line, "possible caller, not certain: %-9s %s%s", at, module, w.after_call ? ", after a call" : "");
        put(line);
        shown++;
    }
    if (!shown)
        put(f.caller_known ? "no other possible caller in this part of the stack"
                           : "no possible caller in this part of the stack");
}

}
