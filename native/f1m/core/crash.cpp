#include "crash.hpp"

#include <cstring>

namespace f1m::crash {

namespace {

struct Seen {
    uint32_t code;
    uint32_t thread;
    uint64_t rip;
    uint64_t target;
};

struct Swallowed {
    const char *step;
    uint64_t at;
    uint64_t callee;
};

Seen g_seen[MAX_RECORDS];
Swallowed g_swallowed[MAX_SWALLOWED];
std::atomic<size_t> g_swallows{0};
thread_local const char *t_step = nullptr;
std::atomic<size_t> g_records{0};
std::atomic<uint32_t> g_guard[GUARD_SLOTS];

struct Written {
    std::atomic<uint64_t> at{0};
    std::atomic<uint64_t> size{0};
    std::atomic<const char *> part{nullptr};
};

constexpr size_t WRITTEN_PROBES = 16;

Written g_written[WRITTEN_SLOTS];
std::atomic<uint64_t> g_written_ranges{0};
std::atomic<uint64_t> g_written_replaced{0};
thread_local const char *t_part = "the core";

class Text {
public:
    Text(char *out, size_t cap) : out_(out), cap_(cap) {}
    void str(const char *s)
    {
        while (*s && n_ + 1 < cap_)
            out_[n_++] = *s++;
    }
    void ch(char c)
    {
        if (n_ + 1 < cap_)
            out_[n_++] = c;
    }
    void hex(uint64_t v, int min_digits = 1)
    {
        char tmp[16];
        int n = 0;
        do {
            tmp[n++] = "0123456789abcdef"[v & 15];
            v >>= 4;
        } while (v && n < 16);
        while (n < min_digits && n < 16)
            tmp[n++] = '0';
        str("0x");
        while (n)
            ch(tmp[--n]);
    }
    void dec(uint64_t v)
    {
        char tmp[20];
        int n = 0;
        do {
            tmp[n++] = static_cast<char>('0' + v % 10);
            v /= 10;
        } while (v && n < 20);
        while (n)
            ch(tmp[--n]);
    }
    void sdec(int64_t v)
    {
        if (v < 0) {
            ch('-');
            dec(static_cast<uint64_t>(-(v + 1)) + 1);
        } else {
            dec(static_cast<uint64_t>(v));
        }
    }
    size_t finish()
    {
        out_[n_] = 0;
        return n_;
    }

private:
    char *out_;
    size_t cap_;
    size_t n_ = 0;
};

void place(Text &t, const Place &p)
{
    if (!p.base) {
        t.str("unmapped ");
        t.hex(p.address);
        return;
    }
    t.str(p.module[0] ? p.module : "?");
    t.ch('+');
    t.hex(p.address - p.base);
}

void overlaps(Text &t, const Fault &f)
{
    uint64_t shown[WRITTEN_LINES] = {};
    size_t count = 0;
    for (size_t r = 0; r <= 16 && count < WRITTEN_LINES; r++) {
        bool target = r == 16;
        if (target ? f.access < 0 || f.target < 0x10000 : !f.peek_len[r])
            continue;
        uint64_t object = target ? f.target : f.regs[r];
        for (size_t i = 0; i < WRITTEN_SLOTS && count < WRITTEN_LINES; i++) {
            uint64_t at = g_written[i].at.load(std::memory_order_acquire);
            uint64_t size = g_written[i].size.load(std::memory_order_relaxed);
            if (!at || at >= object + WRITTEN_AFTER || at + size + WRITTEN_BEFORE <= object)
                continue;
            bool seen = false;
            for (size_t j = 0; j < count; j++)
                seen = seen || shown[j] == at;
            if (seen)
                continue;
            if (!count)
                t.str("swofty writes near the objects of this fault:\n");
            shown[count++] = at;
            t.str("  [");
            t.str(target ? "address" : REGISTER_NAMES[r]);
            t.str("] ");
            t.hex(object);
            t.str(": ");
            t.dec(size);
            t.str(" bytes at ");
            t.hex(at);
            t.str(at >= object ? " (+" : " (-");
            t.hex(at >= object ? at - object : object - at);
            t.str(") by ");
            const char *part = g_written[i].part.load(std::memory_order_relaxed);
            t.str(part ? part : "?");
            t.ch('\n');
        }
    }
    if (!count)
        t.str("swofty writes near the objects of this fault: none\n");
    t.str("swofty write ranges recorded: ");
    t.dec(g_written_ranges.load(std::memory_order_relaxed));
    t.str(", replaced for room: ");
    t.dec(g_written_replaced.load(std::memory_order_relaxed));
    t.str(" (writes the game's own functions made for swofty are not among them)\n");
}

const char *code_name(uint32_t code)
{
    switch (code) {
    case 0xC0000005:
        return "EXCEPTION_ACCESS_VIOLATION";
    case 0xC0000006:
        return "EXCEPTION_IN_PAGE_ERROR";
    case 0xC000001D:
        return "EXCEPTION_ILLEGAL_INSTRUCTION";
    case 0xC0000096:
        return "EXCEPTION_PRIV_INSTRUCTION";
    case 0xC0000094:
        return "EXCEPTION_INT_DIVIDE_BY_ZERO";
    case 0xC000008C:
        return "EXCEPTION_ARRAY_BOUNDS_EXCEEDED";
    case 0xC00000FD:
        return "EXCEPTION_STACK_OVERFLOW";
    default:
        return "exception";
    }
}

} // namespace

Context &context()
{
    static Context c;
    return c;
}

void set_text(char *to, size_t cap, const char *from)
{
    size_t n = 0;
    while (from && from[n] && n + 1 < cap) {
        to[n] = from[n];
        n++;
    }
    to[n] = 0;
}

bool admit(const Fault &fault, bool in_guard, size_t *seq)
{
    if (in_guard) {
        context().guarded_faults.fetch_add(1, std::memory_order_relaxed);
        return false;
    }
    size_t at = g_records.load(std::memory_order_relaxed);
    for (size_t i = 0; i < at && i < MAX_RECORDS; i++)
        if (g_seen[i].code == fault.code && g_seen[i].thread == fault.thread && g_seen[i].rip == fault.rip.address &&
            g_seen[i].target == fault.target)
            return false;
    size_t mine = g_records.fetch_add(1, std::memory_order_relaxed);
    if (mine >= MAX_RECORDS)
        return false;
    g_seen[mine] = {fault.code, fault.thread, fault.rip.address, fault.target};
    *seq = mine + 1;
    return true;
}

void reset()
{
    g_records.store(0);
    for (auto &g : g_guard)
        g.store(0);
    std::memset(g_seen, 0, sizeof g_seen);
    g_swallows.store(0);
    std::memset(g_swallowed, 0, sizeof g_swallowed);
    context().guarded_faults.store(0);
    for (auto &w : g_written) {
        w.at.store(0);
        w.size.store(0);
        w.part.store(nullptr);
    }
    g_written_ranges.store(0);
    g_written_replaced.store(0);
}

void wrote(uint64_t at, size_t n, const char *part)
{
    if (!at || !n)
        return;
    size_t first = static_cast<size_t>(((at >> 2) * 0x9e3779b97f4a7c15ull) >> 40) % WRITTEN_SLOTS;
    Written *slot = nullptr;
    for (size_t i = 0; i < WRITTEN_PROBES && !slot; i++) {
        Written &w = g_written[(first + i) % WRITTEN_SLOTS];
        uint64_t held = 0;
        if (w.at.compare_exchange_strong(held, at, std::memory_order_acq_rel)) {
            g_written_ranges.fetch_add(1, std::memory_order_relaxed);
            slot = &w;
        } else if (held == at) {
            slot = &w;
        }
    }
    if (!slot) {
        slot = &g_written[first];
        slot->at.store(at, std::memory_order_release);
        slot->size.store(0, std::memory_order_relaxed);
        g_written_ranges.fetch_add(1, std::memory_order_relaxed);
        g_written_replaced.fetch_add(1, std::memory_order_relaxed);
    }
    if (n > slot->size.load(std::memory_order_relaxed))
        slot->size.store(n, std::memory_order_relaxed);
    slot->part.store(part, std::memory_order_relaxed);
}

Writing::Writing(const char *part) : before_(t_part) { t_part = part; }

Writing::~Writing() { t_part = before_; }

const char *writing_part() { return t_part; }

Step::Step(const char *name) : before_(t_step) { t_step = name; }

Step::~Step() { t_step = before_; }

size_t claim_swallowed(uint64_t at, uint64_t callee)
{
    const char *step = t_step ? t_step : t_part;
    size_t seen = g_swallows.load(std::memory_order_relaxed);
    for (size_t i = 0; i < seen && i < MAX_SWALLOWED; i++)
        if (g_swallowed[i].step == step && g_swallowed[i].at == at && g_swallowed[i].callee == callee)
            return 0;
    size_t mine = g_swallows.fetch_add(1, std::memory_order_relaxed);
    if (mine >= MAX_SWALLOWED)
        return 0;
    g_swallowed[mine] = {step, at, callee};
    return mine + 1;
}

size_t format_swallowed(uint32_t code, const Place &at, const Place &callee, size_t seq, char *out, size_t cap)
{
    Text t(out, cap);
    t.str("guarded call: swallowed ");
    t.str(code_name(code));
    t.str(" (");
    t.hex(code);
    t.str(") at ");
    place(t, at);
    t.str(" in ");
    t.str(t_step ? t_step : t_part);
    t.str(", calling ");
    place(t, callee);
    if (seq == MAX_SWALLOWED)
        t.str(" (no more of these are logged)");
    return t.finish();
}

size_t format_damaged(uint64_t rva, uint64_t value, char *out, size_t cap)
{
    Text t(out, cap);
    t.str("track.guard: damaged pointer ");
    t.hex(value);
    t.str(" at +");
    t.hex(rva);
    t.str(", not a missing entry; left to the game\n\n");
    return t.finish();
}

size_t format(const Fault &f, const Context &c, size_t seq, uint64_t now_ms, char *out, size_t cap)
{
    Text t(out, cap);
    t.str("swofty std native crash context, record ");
    t.dec(seq);
    t.str("\nnote: written when the fault happened; the game's own crash report still runs. If the game kept running "
          "this was a fault something handled.\n");
    t.str("exception: ");
    t.str(code_name(f.code));
    t.ch(' ');
    t.hex(f.code, 8);
    if (f.access >= 0) {
        t.str(f.access == 0 ? " reading " : f.access == 1 ? " writing " : " executing ");
        t.hex(f.target);
    }
    t.ch('\n');
    t.str("at: ");
    place(t, f.rip);
    t.str("\nthread: ");
    t.dec(f.thread);
    t.str("\nbuild: ");
    t.str(c.build);
    t.str("\nexe sha256: ");
    t.str(c.exe_sha);
    t.str("\narmed: ");
    t.str(c.caps[0] ? c.caps : "(nothing)");
    t.str(" arm_hash ");
    t.str(c.arm_hash[0] ? c.arm_hash : "none");
    t.str("\ntrack slots: ");
    t.str(c.slots[0] ? c.slots : "none");
    t.str("\nsession: ");
    t.dec(now_ms >= c.start_ms ? (now_ms - c.start_ms) / 1000 : 0);
    t.str(" s since the core started, ticks ");
    t.dec(c.ticks.load(std::memory_order_relaxed));
    t.str(", bridge requests ");
    t.dec(c.bridge_requests.load(std::memory_order_relaxed));
    t.str(", game day ");
    int32_t day = c.day.load(std::memory_order_relaxed);
    if (day < 0)
        t.str("unknown");
    else
        t.sdec(day);
    t.str(", guarded faults so far ");
    t.dec(c.guarded_faults.load(std::memory_order_relaxed));
    t.str("\nregisters:");
    for (size_t i = 0; i < 16; i++) {
        t.ch(i % 4 == 0 ? '\n' : ' ');
        t.str(REGISTER_NAMES[i]);
        t.ch('=');
        t.hex(f.regs[i]);
    }
    bool any = false;
    for (size_t i = 0; i < 16; i++) {
        if (!f.peek_len[i])
            continue;
        t.str(any ? "\n" : "\nmemory the registers point at:\n");
        any = true;
        t.str("  [");
        t.str(REGISTER_NAMES[i]);
        t.str("]");
        for (size_t j = 0; j < f.peek_len[i] && j < PEEK_BYTES; j++) {
            if (j % 8 == 0)
                t.ch(' ');
            t.ch("0123456789abcdef"[f.peek[i][j] >> 4]);
            t.ch("0123456789abcdef"[f.peek[i][j] & 15]);
        }
    }
    if (any)
        t.ch('\n');
    overlaps(t, f);
    t.str("\nstack return addresses (module+offset, a scan of the stack, innermost first):\n");
    for (size_t i = 0; i < f.frame_count && i < MAX_FRAMES; i++) {
        t.str("  ");
        place(t, f.frames[i]);
        t.ch('\n');
    }
    if (f.stack_size) {
        t.str("stack in use: ");
        t.dec(f.stack_used / 1024);
        t.str(" KB of ");
        t.dec(f.stack_size / 1024);
        t.str(" KB; the first different return addresses from the thread's start inwards:\n");
        for (size_t i = 0; i < f.outer_count && i < MAX_FRAMES; i++) {
            t.str("  ");
            place(t, f.outer[i]);
            t.ch('\n');
        }
    }
    t.str("end\n\n");
    return t.finish();
}

size_t format_guard_page(const Fault &f, uint32_t thread, bool game_thread, char *out, size_t cap)
{
    Text t(out, cap);
    t.str("guard page: thread ");
    t.dec(thread);
    t.str(game_thread ? " touched a page the game thread's stack grows into, at "
                      : " touched one outside the game thread's stack, at ");
    place(t, f.rip);
    t.str("; called from");
    for (size_t i = 0; i < f.frame_count && i < MAX_FRAMES; i++) {
        t.ch(' ');
        place(t, f.frames[i]);
    }
    t.str("\n\n");
    return t.finish();
}

bool after_call(uint64_t a, bool (*read)(uint64_t, uint8_t *, void *), void *user)
{
    uint8_t b = 0;
    if (read(a - 5, &b, user) && b == 0xE8)
        return true;
    for (int len = 2; len <= 8; len++) {
        uint8_t op = 0, modrm = 0;
        if (!read(a - static_cast<uint64_t>(len), &op, user) || op != 0xFF ||
            !read(a - static_cast<uint64_t>(len) + 1, &modrm, user) || (modrm & 0x38) != 0x10)
            continue;
        int mod = modrm >> 6, rm = modrm & 7;
        int size = 2;
        if (mod != 3 && rm == 4)
            size++;
        if (mod == 0 && rm == 5)
            size += 4;
        else if (mod == 1)
            size += 1;
        else if (mod == 2)
            size += 4;
        if (size == len)
            return true;
    }
    return false;
}

void guard_enter(uint32_t thread)
{
    for (auto &g : g_guard) {
        uint32_t empty = 0;
        if (g.compare_exchange_strong(empty, thread, std::memory_order_relaxed))
            return;
    }
}

void guard_exit(uint32_t thread)
{
    for (auto &g : g_guard) {
        uint32_t mine = thread;
        if (g.compare_exchange_strong(mine, 0, std::memory_order_relaxed))
            return;
    }
}

bool guarded(uint32_t thread)
{
    for (auto &g : g_guard)
        if (g.load(std::memory_order_relaxed) == thread)
            return true;
    return false;
}

} // namespace f1m::crash
