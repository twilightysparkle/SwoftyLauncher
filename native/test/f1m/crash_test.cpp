// Host unit test of the crash context's portable half (native/f1m/core/crash.cpp): the record's text, what is admitted
// to the file, the guard table and the return-address check.
#include <cstring>
#include <map>
#include <string>
#include <utility>

#include "crash.hpp"
#include "exit_exception.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m::crash;

static Fault sample()
{
    Fault f;
    f.code = 0xC0000005;
    f.thread = 4632;
    f.access = 1;
    f.target = 0x1276f4273c;
    for (size_t i = 0; i < 16; i++)
        f.regs[i] = 0x1000 + i;
    f.rip.address = 0x1425640c7;
    f.rip.base = 0x140000000;
    set_text(f.rip.module, sizeof f.rip.module, "F1Manager24.exe");
    f.frames[0] = {0x1425661e0 + 0x1f1, 0x140000000, {}};
    set_text(f.frames[0].module, sizeof f.frames[0].module, "F1Manager24.exe");
    f.frames[1] = {0x7ffc5b69c17b, 0x7ffc5b680000, {}};
    set_text(f.frames[1].module, sizeof f.frames[1].module, "VCRUNTIME140.dll");
    f.frame_count = 2;
    f.peek_len[2] = 12;
    for (size_t i = 0; i < 12; i++)
        f.peek[2][i] = static_cast<uint8_t>(0x60 + i);
    return f;
}

static void text_has_the_fault()
{
    reset();
    auto &c = context();
    set_text(c.build, sizeof c.build, "Steam 1.11.0");
    set_text(c.exe_sha, sizeof c.exe_sha, "1198feb7b1f39653");
    set_text(c.arm_hash, sizeof c.arm_hash, "0123456789abcdef");
    set_text(c.caps, sizeof c.caps, "track.slots,track.ai_base");
    set_text(c.slots, sizeof c.slots, "Sepang=39");
    c.start_ms = 1000;
    c.ticks = 77;
    c.bridge_requests = 0;
    c.day = 44976;
    char out[TEXT_CAP];
    size_t n = format(sample(), c, 1, 13000, out, sizeof out);
    std::string t(out, n);
    expect(n == std::strlen(out), "the length is the text's");
    expect(has(t, "record 1"), "the record's number");
    expect(has(t, "EXCEPTION_ACCESS_VIOLATION 0xc0000005 writing 0x1276f4273c"), "the exception, access and address");
    expect(has(t, "at: F1Manager24.exe+0x25640c7"), "the faulting place as module+offset");
    expect(has(t, "thread: 4632"), "the thread");
    expect(has(t, "build: Steam 1.11.0"), "the build");
    expect(has(t, "armed: track.slots,track.ai_base arm_hash 0123456789abcdef"), "what was armed and its hash");
    expect(has(t, "track slots: Sepang=39"), "the track slots");
    expect(has(t, "12 s since the core started, ticks 77, bridge requests 0, game day 44976"), "the session counters");
    expect(has(t, "rax=0x1000 rcx=0x1001"), "the registers");
    expect(has(t, "memory the registers point at:\n  [rdx] 6061626364656667 68696a6b\n"), "what a register points at");
    expect(has(t, "  F1Manager24.exe+0x2566"), "a stack frame as module+offset");
    expect(has(t, "  VCRUNTIME140.dll+0x1c17b"), "a frame in another module");
}

static void text_has_what_filled_the_stack()
{
    reset();
    char out[TEXT_CAP];
    Fault f = sample();
    size_t n = format(f, context(), 1, 0, out, sizeof out);
    expect(!has(std::string(out, n), "stack in use"), "another fault has no such part");
    f.code = 0xC00000FD;
    f.stack_used = 11000 * 1024;
    f.stack_size = 11720 * 1024;
    f.outer[0] = {0x7ffc5b69c17b, 0x7ffc5b680000, {}};
    set_text(f.outer[0].module, sizeof f.outer[0].module, "ntdll.dll");
    f.outer_count = 1;
    n = format(f, context(), 1, 0, out, sizeof out);
    std::string t(out, n);
    expect(has(t, "EXCEPTION_STACK_OVERFLOW 0xc00000fd"), "the overflow by name");
    expect(has(t, "stack in use: 11000 KB of 11720 KB"), "how full the stack was");
    expect(has(t, "inwards:\n  ntdll.dll+0x1c17b\nend\n"), "how the thread got there, last in the record");
    n = format_guard_page(sample(), 77, true, out, sizeof out);
    expect(std::string(out, n) == "guard page: thread 77 touched a page the game thread's stack grows into, at "
                                  "F1Manager24.exe+0x25640c7; called from F1Manager24.exe+0x25663d1 VCRUNTIME140.dll+0x1c17b\n\n",
           "who used up a stack's page");
}

static void text_for_odd_faults()
{
    reset();
    auto &c = context();
    c.day = -1;
    c.caps[0] = 0;
    c.arm_hash[0] = 0;
    Fault f = sample();
    f.access = -1;
    f.rip.base = 0;
    f.frame_count = 0;
    char out[TEXT_CAP];
    std::string t(out, format(f, c, 2, c.start_ms, out, sizeof out));
    expect(has(t, "EXCEPTION_ACCESS_VIOLATION 0xc0000005\n"), "no access, no address");
    expect(has(t, "at: unmapped 0x1425640c7"), "an address outside every module");
    expect(has(t, "game day unknown"), "an unknown day");
    expect(has(t, "[rdx] "), "peek stays with the fault");
    expect(has(t, "armed: (nothing) arm_hash none"), "nothing armed");
    f.code = 0xC0000094;
    t.assign(out, format(f, c, 3, 0, out, sizeof out));
    expect(has(t, "EXCEPTION_INT_DIVIDE_BY_ZERO"), "another exception's name");
    f.code = 0xC00000FD;
    t.assign(out, format(f, c, 4, 0, out, sizeof out));
    expect(has(t, "EXCEPTION_STACK_OVERFLOW 0xc00000fd"), "a stack overflow is named");
}

static void text_is_cut_not_overrun()
{
    char out[64];
    std::memset(out, 'x', sizeof out);
    size_t n = format(sample(), context(), 1, 0, out, sizeof out);
    expect(n == sizeof out - 1 && out[n] == 0, "a small buffer is cut and terminated");
    char tiny[1];
    expect(format(sample(), context(), 1, 0, tiny, sizeof tiny) == 0 && tiny[0] == 0, "a one-byte buffer holds only the end");
}

static void writes()
{
    reset();
    Fault f = sample();
    f.regs[7] = 0x8d551460;
    f.peek_len[7] = 8;
    char out[TEXT_CAP];
    std::string t(out, format(f, context(), 1, 0, out, sizeof out));
    expect(has(t, "swofty writes near the objects of this fault: none\n"), "nothing written, nothing near");
    {
        Writing part("car looks");
        wrote(0x8d551638, 8, writing_part());
        wrote(0x8d551638, 8, writing_part());
    }
    wrote(0x8d551450, 4, writing_part());
    wrote(0x8d552000, 8, "far");
    t.assign(out, format(f, context(), 1, 0, out, sizeof out));
    expect(has(t, "[rdi] 0x8d551460: 8 bytes at 0x8d551638 (+0x1d8) by car looks\n"), "a write inside the object is named");
    expect(has(t, "[rdi] 0x8d551460: 4 bytes at 0x8d551450 (-0x10) by the core\n"), "and one just before it");
    expect(!has(t, " by far"), "a far write is not");
    expect(has(t, "swofty write ranges recorded: 3, replaced for room: 0"), "a range written twice is one");
    for (uint64_t i = 0; i < 3 * WRITTEN_SLOTS; i++)
        wrote(0x10000000 + i * 8, 8, "many");
    t.assign(out, format(f, context(), 1, 0, out, sizeof out));
    expect(!has(t, "replaced for room: 0 "), "a full table says what it dropped");
    char line[160];
    std::string d(line, format_damaged(0x268002a, 0x66, line, sizeof line));
    expect(d == "track.guard: damaged pointer 0x66 at +0x268002a, not a missing entry; left to the game\n\n",
           "the damaged pointer's line");
    reset();
}

static std::string masked(const char *in)
{
    const char *names[] = {"georg", "DESKTOP-1"};
    char out[f1m::exit_record::RAISED_TEXT];
    size_t n = f1m::exit_record::mask(in, out, sizeof out, names, 2);
    return std::string(out, n);
}

static void private_text_is_masked()
{
    const std::pair<const char *, const char *> cases[] = {
        {"C:\\Users\\Some Body\\AppData\\a.dmp", "C:\\Users\\<user>\\AppData\\a.dmp"},
        {"C:\\\\Users\\\\Some Body\\\\a.dmp", "C:\\\\Users\\\\<user>\\\\a.dmp"},
        {"C:/Documents and Settings/Some Body/a", "C:/Documents and Settings/<user>/a"},
        {"/home/somebody", "/home/<user>"},
        {"hello Georg on DESKTOP-1, mrgeorg too", "hello <user> on <user>, mr<user> too"},
        {"id 76561198012345678 and STEAM_0:1:1234567", "id <n> and STEAM_0:1:<n>"},
        {"got eyJhbGciOiJIUzI1NiIsInR5cCI6 back", "got <token> back"},
        {"got Ab1cd/Ef2gh/Ij3kl/Mn4op+Qr back", "got <token> back"},
        {"got 0123456789abcdef0123 back", "got <token> back"},
        {"GET /friends/api/v1/9f3ab2c4d5e6471890ab12cd34ef56a7/summary", "GET /friends/api/v1/<token>/summary"},
        {"id=550e8400-e29b-41d4-a716-446655440000/presence", "<token>/presence"},
        {"/v1/lobby/9f3ab2c4d5e6471890ab/members/list", "/v1/lobby/<token>/members/list"},
        {"/v1/lobby/550e8400-e29b-41d4-a716-446655440000", "/v1/lobby/<token>"},
        {"access_token=Ab3dEf9h", "access_token <cut>"},
        {"--auth-ticket/Ab3dEf9h", "--auth <cut>"},
        {"Ticket=abc def", "Ticket <cut>"},
        {"-epicusername=Joe Bloggs", "-epicuser <cut>"},
        {"persona Joe Bloggs connected", "persona <cut>"},
        {"user: joe", "user <cut>"},
        {"my_password-hunter2", "my_passw <cut>"},
        {"SessionId Ab3", "Session <cut>"},
        {"client_secret/xyz", "client_secret <cut>"},
        {"mail a.b@example.com now", "mail <mail> now"},
        {"assert.cpp (142) : Assertion \"x\"\n", "assert.cpp (142) : Assertion  x  "},
        {"c:\\build\\src/tier0/threadtools2/dbg64.cpp (7)", "c:\\build\\src/tier0/threadtools2/dbg64.cpp (7)"},
    };
    for (const auto &[in, want] : cases)
        expect(masked(in) == want, std::string("masking ") + in + " gave " + masked(in));
    char small[8];
    expect(f1m::exit_record::mask("abcdefghijkl", small, sizeof small, nullptr, 0) == 7 && small[7] == 0, "cut to fit");
}

static void no_module(uint64_t, Place *out) { out->base = 0; }

static void the_exiting_threads_own_come_first()
{
    using namespace f1m::exit_record;
    static Ring ring;
    Raised r;
    r.code = 0x80000003;
    r.at_ms = 10000;
    std::strcpy(r.type, "not a type name");
    ring.raised(7, r);
    r.code = 0xE06D7363;
    r.at_ms = 9000;
    std::strcpy(r.type, ".?AVboom@@");
    ring.raised(8, r);
    char out[512];
    auto told = [&](uint32_t thread, uint64_t now) {
        return std::string(out, describe(ring, thread, now, no_module, nullptr, 0, out, sizeof out));
    };
    std::string t = told(7, 10200);
    expect(has(t, "this thread raised 0x80000003") && has(t, "200 ms before") && !has(t, "another") && !has(t, "not a type"),
           "a thread's own recent one, without a type that is none: " + t);
    t = told(7, 10000 + RECENT_MS + 1);
    expect(has(t, "another thread 8 raised 0xe06d7363") && has(t, "(C++ .?AVboom@@)") && !has(t, "this thread"),
           "with only an old one of its own, another thread's is named as such: " + t);
    t = told(9, 10200);
    expect(has(t, "another thread 7 raised"), "the latest of the other threads");
    expect(told(9, 10000 + OTHER_MS + 1).empty(), "an old one of another thread is not told");
    for (uint32_t i = 100; i < 100 + 2 * THREADS; i++) {
        r.at_ms = 20000 + i;
        ring.raised(i, r);
    }
    expect(ring.find(100 + 2 * THREADS - 1) && !ring.find(7), "with every slot taken the longest unused one goes");
}

static void admission()
{
    reset();
    Fault f = sample();
    size_t seq = 0;
    expect(admit(f, true, &seq) == false && context().guarded_faults == 1,
           "a fault inside a guarded region is counted, not written");
    expect(admit(f, false, &seq) && seq == 1, "the first fault is record 1");
    expect(!admit(f, false, &seq), "the same fault again is not written twice");
    Fault g = f;
    g.rip.address += 4;
    expect(admit(g, false, &seq) && seq == 2, "another place is record 2");
    Fault h = f;
    h.target += 1;
    expect(admit(h, false, &seq) && seq == 3, "another address is record 3");
    Fault i = f;
    i.thread += 1;
    expect(admit(i, false, &seq) && seq == 4, "another thread is record 4");
    Fault j = f;
    j.rip.address += 8;
    expect(!admit(j, false, &seq), "no more than MAX_RECORDS");
    reset();
    expect(admit(f, false, &seq) && seq == 1, "reset starts the count over");
}

static void guards()
{
    reset();
    expect(!guarded(10), "no thread is guarded at first");
    guard_enter(10);
    guard_enter(10);
    guard_enter(11);
    expect(guarded(10) && guarded(11) && !guarded(12), "the threads inside a guard");
    guard_exit(10);
    expect(guarded(10), "a nested guard keeps the thread guarded until the outer one leaves");
    guard_exit(10);
    expect(!guarded(10) && guarded(11), "leaving clears only that thread");
    guard_exit(11);
    for (uint32_t t = 1; t <= GUARD_SLOTS + 4; t++)
        guard_enter(t);
    expect(guarded(1) && guarded(GUARD_SLOTS), "a full table keeps what it holds");
    expect(!guarded(GUARD_SLOTS + 4), "a thread past the table is simply not guarded");
    for (uint32_t t = 1; t <= GUARD_SLOTS + 4; t++)
        guard_exit(t);
    expect(!guarded(1), "everything leaves");
}

static void swallowed()
{
    reset();
    Place at{0x7ff000001d3a6, 0x7ff0000000000, "ntdll.dll"}, fn{0x140000123, 0x140000000, "F1Manager24.exe"};
    char text[256];
    auto say = [&](const Place &where) -> size_t {
        const size_t seq = claim_swallowed(where.address, fn.address);
        return seq ? format_swallowed(0xC0000005, where, fn, seq, text, sizeof text) : 0;
    };
    size_t n = say(at);
    expect(std::string(text, n) == "guarded call: swallowed EXCEPTION_ACCESS_VIOLATION (0xc0000005) at ntdll.dll+0x1d3a6 in "
                                   "the core, calling F1Manager24.exe+0x123",
           "a swallowed fault's line names the code, the place, the step and the function called");
    expect(say(at) == 0, "the same step and address give no second line");
    {
        Step step("stock asset load");
        n = say(at);
        expect(check::has(std::string(text, n), " in stock asset load, "), "another step has a line of its own");
    }
    size_t lines = 2;
    std::string last;
    for (uint64_t i = 1; i < 2 * MAX_SWALLOWED; i++) {
        Place other = at;
        other.address += i;
        if ((n = say(other))) {
            lines++;
            last.assign(text, n);
        }
    }
    expect(lines == MAX_SWALLOWED && check::has(last, "(no more of these are logged)"), "the cap holds and says so");
    reset();
    expect(say(at) != 0, "reset starts the count over");
    reset();
}

struct Memory {
    std::map<uint64_t, uint8_t> bytes;
    void put(uint64_t at, std::initializer_list<uint8_t> b)
    {
        for (uint8_t v : b)
            bytes[at++] = v;
    }
};

static bool read_memory(uint64_t at, uint8_t *out, void *user)
{
    auto &m = *static_cast<Memory *>(user);
    auto it = m.bytes.find(at);
    if (it == m.bytes.end())
        return false;
    *out = it->second;
    return true;
}

static void call_sites()
{
    Memory m;
    uint64_t at = 0x1000;
    m.put(at - 5, {0xE8, 1, 2, 3, 4});
    expect(after_call(at, read_memory, &m), "call rel32");
    Memory reg;
    reg.put(at - 2, {0xFF, 0xD0});
    expect(after_call(at, read_memory, &reg), "call rax");
    Memory prefixed;
    prefixed.put(at - 3, {0x41, 0xFF, 0xD1});
    expect(after_call(at, read_memory, &prefixed), "call r9 with a REX prefix");
    Memory disp8;
    disp8.put(at - 3, {0xFF, 0x50, 0x10});
    expect(after_call(at, read_memory, &disp8), "call [rax+0x10]");
    Memory sib;
    sib.put(at - 4, {0xFF, 0x54, 0x24, 0x20});
    expect(after_call(at, read_memory, &sib), "call [rsp+0x20]");
    Memory rip;
    rip.put(at - 6, {0xFF, 0x15, 1, 2, 3, 4});
    expect(after_call(at, read_memory, &rip), "call [rip+disp32]");
    Memory far;
    far.put(at - 6, {0xFF, 0x90, 1, 2, 3, 4});
    expect(after_call(at, read_memory, &far), "call [rax+disp32]");
    Memory jump;
    jump.put(at - 2, {0xFF, 0xE0});
    expect(!after_call(at, read_memory, &jump), "jmp rax is not a call");
    Memory wrong;
    wrong.put(at - 6, {0x90, 0x90, 0x90, 0x90, 0x90, 0x90});
    wrong.put(at - 3, {0xFF, 0x50, 0x10});
    expect(after_call(at, read_memory, &wrong), "a call whose bytes sit among others");
    Memory none;
    expect(!after_call(at, read_memory, &none), "unreadable bytes are not a call");
    Memory data;
    data.put(at - 5, {0x00, 0x11, 0x22, 0x33, 0x44});
    data.put(at - 8, {0x00, 0x00, 0x00});
    expect(!after_call(at, read_memory, &data), "plain data is not a call");
}

int main()
{
    text_has_the_fault();
    text_has_what_filled_the_stack();
    text_for_odd_faults();
    text_is_cut_not_overrun();
    writes();
    private_text_is_masked();
    the_exiting_threads_own_come_first();
    admission();
    guards();
    swallowed();
    call_sites();
    return check::done("f1m crash");
}
