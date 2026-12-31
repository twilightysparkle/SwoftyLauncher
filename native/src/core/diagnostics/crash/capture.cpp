#include "core/diagnostics/crash/capture.hpp"

#include <cstdio>
#include <cstring>

#include "core/diagnostics/crash/crash_log.hpp"
#include "core/diagnostics/crash/constants.hpp"
#include "core/diagnostics/crash/exit_logic.hpp"
#include "core/diagnostics/crash/process.hpp"
#include "core/diagnostics/crash/report_writer.hpp"
#include "core/diagnostics/crash/symbolizer.hpp"
#include "core/diagnostics/driver_freeze_logic.hpp"
#include "core/diagnostics/perf.hpp"
#include "core/hooks/guard.hpp"
#include "core/runtime/write_behind.hpp"
#include "loader/stack_room.h"

namespace runtime {
void hud_fatal();
void session_host_exit();
void net_trace_flush();
void phys_island_exit();
}

namespace render::d3d12 {
void wait_arm_before_exit();
}

namespace crash {

FaultCapture capture;

constexpr const char *FIRST_CHANCE = "first-chance (the game may still handle it)", *UNHANDLED = "unhandled";

void backtrace(CONTEXT ctx, bool skip_self)
{
    auto tib = reinterpret_cast<NT_TIB *>(NtCurrentTeb());
    auto lo = reinterpret_cast<uintptr_t>(tib->StackLimit), hi = reinterpret_cast<uintptr_t>(tib->StackBase);
    for (int i = 0, shown = 0; i < MAX_FRAMES && ctx.Rip; i++) {
        HMODULE m = nullptr;
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           reinterpret_cast<LPCWSTR>(ctx.Rip), &m);
        if (!skip_self || m != process.self)
            cl("[crash]   #%-2d %s", shown++, where(ctx.Rip).c_str());
        if (ctx.Rsp < lo || ctx.Rsp >= hi)
            break;
        DWORD64 ib = 0;
        auto f = RtlLookupFunctionEntry(ctx.Rip, &ib, nullptr);
        if (f) {
            void *hd;
            DWORD64 ef;
            RtlVirtualUnwind(UNW_FLAG_NHANDLER, ib, ctx.Rip, f, &ctx, &hd, &ef, nullptr);
        } else {
            if (!readable(ctx.Rsp, 8))
                break;
            ctx.Rip = *reinterpret_cast<DWORD64 *>(ctx.Rsp);
            ctx.Rsp += 8;
        }
    }
}

namespace {

struct ProcessMemory {
    bool read(uint64_t from, void *to, size_t n) const
    {
        SIZE_T got = 0;
        return readable(from, n) && ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(from), to, n, &got) &&
               got == n;
    }
    bool code(uint64_t a) const
    {
        constexpr DWORD EXECUTABLE = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
        MEMORY_BASIC_INFORMATION m;
        return VirtualQuery(reinterpret_cast<const void *>(a), &m, sizeof m) && m.State == MEM_COMMIT && m.Type == MEM_IMAGE &&
               (m.Protect & EXECUTABLE) && !(m.Protect & (PAGE_GUARD | PAGE_NOACCESS));
    }
};

CONTEXT start_at(const lost_code::Found &found, CONTEXT ctx)
{
    ctx.Rip = found.caller_known ? found.top().value : 0;
    ctx.Rsp += found.caller_known ? 8 : 0;
    return ctx;
}

}

bool lost_code_at(const EXCEPTION_RECORD *rec, const CONTEXT &ctx, uintptr_t lo, uintptr_t hi, lost_code::Found &found)
{
    if (!rec)
        return false;
    lost_code::Fault f{rec->ExceptionCode, rec->NumberParameters, 0, 0, ctx.Rip, ctx.Rsp, lo, hi};
    if (f.parameters >= 2) {
        f.access = rec->ExceptionInformation[0];
        f.target = rec->ExceptionInformation[1];
    }
    return lost_code::look(f, ProcessMemory{}, found);
}

void lost_module(uint64_t a, char *out, size_t cap)
{
    constexpr int MAPPED_FILE_NAME = 2;
    struct {
        USHORT length, capacity;
        const wchar_t *text;
        wchar_t room[512];
    } name;
    MEMORY_BASIC_INFORMATION m;
    if (!VirtualQuery(reinterpret_cast<const void *>(a), &m, sizeof m)) {
        snprintf(out, cap, "0x%llx", (unsigned long long)a);
        return;
    }
    auto base = reinterpret_cast<uintptr_t>(m.AllocationBase);
    char file[64];
    snprintf(file, sizeof file, "the module at 0x%llx", (unsigned long long)base);
    if (process.query_memory &&
        process.query_memory(GetCurrentProcess(), m.AllocationBase, MAPPED_FILE_NAME, &name, sizeof name, nullptr) >= 0) {
        int end = name.length / 2, from = end, n = 0;
        while (from > 0 && name.text[from - 1] != L'\\')
            from--;
        for (; from < end && n < int(sizeof file) - 1; from++)
            file[n++] = name.text[from] >= 0x20 && name.text[from] < 0x7f ? char(name.text[from]) : '?';
        file[n] = 0;
    }
    snprintf(out, cap, "%s+0x%llx", file, (unsigned long long)(a - base));
}

CONTEXT walk_from(const EXCEPTION_RECORD *rec, const CONTEXT &ctx, uintptr_t lo, uintptr_t hi)
{
    lost_code::Found found;
    return lost_code_at(rec, ctx, lo, hi, found) ? start_at(found, ctx) : ctx;
}

bool first_time(uintptr_t ip)
{
    LONG n = capture.seen_count < MAX_SEEN ? capture.seen_count : MAX_SEEN;
    for (LONG i = 0; i < n; i++)
        if (capture.seen[i] == ip)
            return false;
    LONG i = InterlockedIncrement(&capture.seen_count) - 1;
    if (i < MAX_SEEN)
        capture.seen[i] = ip;
    else if (i == MAX_SEEN)
        cl("[crash] %ld distinct fault addresses seen; no further first-chance exceptions are logged", MAX_SEEN);
    return i < MAX_SEEN;
}

// An exception's first log lines: its number, what and where on which thread, and an access violation's access.
void report_head(const char *when, const EXCEPTION_RECORD *r, uintptr_t ip, DWORD tid)
{
    LONG n = InterlockedIncrement(&capture.reports);
    cl("[crash] #%ld %s %s (0x%08lx) on thread %lu, %lu s after load, at %s", n, when, code_name(r->ExceptionCode),
       r->ExceptionCode, tid, (GetTickCount() - process.start_tick) / 1000, where(ip).c_str());
    if ((r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION || r->ExceptionCode == EXCEPTION_IN_PAGE_ERROR) &&
        r->NumberParameters >= 2) {
        auto op = r->ExceptionInformation[0];
        cl("[crash]   %s 0x%llx",
           op == 0   ? "reading"
           : op == 1 ? "writing"
           : op == 8 ? "executing (DEP)"
                     : "accessing",
           (unsigned long long)r->ExceptionInformation[1]);
    }
}

bool report(const char *when, EXCEPTION_POINTERS *e)
{
    auto r = e->ExceptionRecord;
    auto c = e->ContextRecord;
    report_head(when, r, c->Rip, GetCurrentThreadId());
    if (r->ExceptionCode == EXCEPTION_STACK_OVERFLOW)
        return false;
    cl("[crash]   rax=%016llx rbx=%016llx rcx=%016llx rdx=%016llx", c->Rax, c->Rbx, c->Rcx, c->Rdx);
    cl("[crash]   rsi=%016llx rdi=%016llx rbp=%016llx rsp=%016llx", c->Rsi, c->Rdi, c->Rbp, c->Rsp);
    cl("[crash]   r8 =%016llx r9 =%016llx r10=%016llx r11=%016llx", c->R8, c->R9, c->R10, c->R11);
    cl("[crash]   r12=%016llx r13=%016llx r14=%016llx r15=%016llx", c->R12, c->R13, c->R14, c->R15);
    if (readable(c->Rip, 16)) {
        auto b = reinterpret_cast<const uint8_t *>(c->Rip);
        cl("[crash]   code: %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X %02X", b[0], b[1], b[2],
           b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]);
    }
    cl("[crash]   stack:");
    uintptr_t lo, hi;
    stack_bounds(lo, hi);
    lost_code::Found found;
    if (!lost_code_at(r, *c, lo, hi, found)) {
        backtrace(*c, false);
        return false;
    }
    char line[lost_code::LINE];
    lost_code::headline(found, line, sizeof line);
    cl("[crash]   %s", line);
    lost_code::details(found, lost_module, [](const char *text) { cl("[crash]   %s", text); });
    backtrace(start_at(found, *c), false);
    return true;
}

bool enter() { return InterlockedCompareExchange(&capture.busy, (LONG)GetCurrentThreadId(), 0) == 0; }

void leave() { InterlockedExchange(&capture.busy, 0); }

void stack_bounds(uintptr_t &lo, uintptr_t &hi)
{
    auto tib = reinterpret_cast<NT_TIB *>(NtCurrentTeb());
    lo = reinterpret_cast<uintptr_t>(tib->StackLimit);
    hi = reinterpret_cast<uintptr_t>(tib->StackBase);
}

bool loader_lock_held_by(DWORD tid)
{
    auto teb = reinterpret_cast<uintptr_t>(NtCurrentTeb());
    uintptr_t peb = *reinterpret_cast<uintptr_t *>(teb + 0x60);
    if (!readable(peb + 0x110, 8))
        return false;
    uintptr_t cs = *reinterpret_cast<uintptr_t *>(peb + 0x110);
    return cs && readable(cs + 0x10, 8) && *reinterpret_cast<uintptr_t *>(cs + 0x10) == uintptr_t(tid);
}

bool holds_loader_lock() { return loader_lock_held_by(GetCurrentThreadId()); }

bool deliberate_abort(const EXCEPTION_RECORD *r, const CONTEXT *c)
{
    return r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION && r->NumberParameters >= 2 && r->ExceptionInformation[0] == 1 &&
           r->ExceptionInformation[1] == 1 && readable(c->Rip, sizeof FATAL_ABORT) &&
           !memcmp(reinterpret_cast<const void *>(c->Rip), FATAL_ABORT, sizeof FATAL_ABORT);
}

void keep_fatal(EXCEPTION_POINTERS *e)
{
    InterlockedIncrement(&capture.fatal_count);
    if (InterlockedCompareExchange(&capture.snapshot_lock, 1, 0))
        return;
    capture.last_fatal.rec = *e->ExceptionRecord;
    capture.last_fatal.rec.ExceptionRecord = nullptr;
    memcpy(&capture.last_fatal.ctx, e->ContextRecord, sizeof(CONTEXT));
    capture.last_fatal.tid = GetCurrentThreadId();
    const ULONGLONG close_seen = capture.close_ms;
    capture.last_fatal.ms = GetTickCount64();
    capture.last_fatal.in_close = exit_logic::during_close(close_seen, capture.last_fatal.ms);
    stack_bounds(capture.last_fatal.lo, capture.last_fatal.hi);
    InterlockedExchange(&capture.snapshot_lock, 0);
}

// The report's blame and reason: a hook-point guard's blame of the reporting thread from just before leads.
void set_reason(Request &req, const char *reason)
{
    req.blame[0] = 0;
    if (capture.blame_text[0] && capture.blame_tid == req.tid && req.ms - capture.blame_ms < BLAME_MS)
        snprintf(req.blame, sizeof req.blame, "%s", capture.blame_text);
    if (req.blame[0])
        snprintf(req.reason, sizeof req.reason, "%s; %s", req.blame, reason);
    else
        snprintf(req.reason, sizeof req.reason, "%s", reason);
}

std::string certain_reason(bool abort, DWORD code, const std::string &at)
{
    return abort ? "the game aborted itself (Ne_FatalAbort writes 0xDEADDEAD to address 1) at " + at
                 : fmt("%s (0x%08lx) at ", code_name(code), code) + at;
}

std::string unhandled_reason(const EXCEPTION_RECORD *r, uintptr_t ip)
{
    DWORD code = r->ExceptionCode;
    std::string why = fmt("unhandled %s (0x%08lx)", code_name(code), code);
    if ((code == EXCEPTION_ACCESS_VIOLATION || code == EXCEPTION_IN_PAGE_ERROR) && r->NumberParameters >= 2)
        why += fmt(" %s 0x%llx",
                   r->ExceptionInformation[0] == 1   ? "writing"
                   : r->ExceptionInformation[0] == 8 ? "executing"
                                                     : "reading",
                   (unsigned long long)r->ExceptionInformation[1]);
    return why + " at " + where(ip);
}

// The writer sets text_event no later than done_event. Single-handle waits take the least stack.
void wait_for_writer()
{
    SetEvent(report_writer.go_event);
    WaitForSingleObject(report_writer.text_event, TEXT_WAIT_MS);
    WaitForSingleObject(report_writer.done_event, report_writer.dump_mode == DUMP_FULL ? FULL_DUMP_WAIT_MS : DUMP_WAIT_MS);
}

bool request_report(Kind kind, const char *reason, const EXCEPTION_RECORD *rec, const CONTEXT *ctx)
{
    if (InterlockedCompareExchange(&report_writer.claimed, 1, 0))
        return false;
    Request &req = report_writer.req;
    req.kind = kind;
    req.tid = GetCurrentThreadId();
    req.ms = GetTickCount64();
    stack_bounds(req.lo, req.hi);
    set_reason(req, reason);
    req.handed = nullptr;
    req.stack_left = 0;
    req.has_exception = rec != nullptr;
    if (rec) {
        req.rec = *rec;
        req.rec.ExceptionRecord = nullptr;
    }
    memcpy(&req.ctx, ctx, sizeof(CONTEXT));
    req.nprobes = perf::open_probes(req.probes, 32);
    req.loader_lock = holds_loader_lock();
    req.has_prior = false;
    if (kind == K_EXIT && !InterlockedCompareExchange(&capture.snapshot_lock, 1, 0)) {
        if (capture.last_fatal.ms && req.ms - capture.last_fatal.ms < PRIOR_MS) {
            req.prior = capture.last_fatal;
            req.has_prior = true;
        }
        InterlockedExchange(&capture.snapshot_lock, 0);
    }
    if (report_writer.writer_tid && GetCurrentThreadId() != report_writer.writer_tid)
        wait_for_writer();
    else if (kind != K_EXCEPTION || req.rec.ExceptionCode != EXCEPTION_STACK_OVERFLOW)
        write_report();
    return true;
}

void report_early(const EXCEPTION_RECORD *rec, const CONTEXT *ctx)
{
    EarlyReport &early = report_writer.early;
    if (early.off || !early.go_event || !report_writer.writer_tid || GetCurrentThreadId() == report_writer.writer_tid ||
        report_writer.claimed || InterlockedCompareExchange(&early.taken, 1, 0))
        return;
    Request &req = early.req;
    req.kind = K_EXCEPTION;
    req.tid = GetCurrentThreadId();
    req.ms = GetTickCount64();
    stack_bounds(req.lo, req.hi);
    snprintf(req.reason, sizeof req.reason,
             "a jump to 0x%llx, where there is no code; the fault is passed on and the game may go on",
             (unsigned long long)ctx->Rip);
    req.has_exception = true;
    req.rec = *rec;
    req.rec.ExceptionRecord = nullptr;
    memcpy(&req.ctx, ctx, sizeof(CONTEXT));
    req.loader_lock = holds_loader_lock();
    SetEvent(early.go_event);
    // The writer may need the loader lock: a thread that holds it goes on at once.
    if (!req.loader_lock)
        WaitForSingleObject(early.done_event, EARLY_WAIT_MS);
}

// A stack overflow, or less than SWOFTY_LOW_STACK of this thread's stack left with a writer to hand the exception to.
bool low_stack(DWORD code, size_t &left)
{
    left = swofty_stack_left();
    return code == EXCEPTION_STACK_OVERFLOW || (left < SWOFTY_LOW_STACK && report_writer.writer_tid);
}

/* A fatal exception on a thread with little stack left: it copies the record and the context for the writer and
   waits while the writer logs them (settle_handed) and writes the report, and formats nothing itself. False with no
   writer, on the writer, or when the process's report is claimed already. */
[[gnu::noinline]] bool hand_off(Kind kind, const char *when, const EXCEPTION_RECORD *rec, const CONTEXT *ctx, size_t left)
{
    DWORD me = GetCurrentThreadId();
    if (!report_writer.writer_tid || me == report_writer.writer_tid || InterlockedCompareExchange(&report_writer.claimed, 1, 0))
        return false;
    Request &req = report_writer.req;
    req.kind = kind;
    req.tid = me;
    req.ms = GetTickCount64();
    stack_bounds(req.lo, req.hi);
    req.reason[0] = 0;
    req.blame[0] = 0;
    req.has_exception = true;
    memcpy(&req.rec, rec, sizeof(EXCEPTION_RECORD));
    req.rec.ExceptionRecord = nullptr;
    memcpy(&req.ctx, ctx, sizeof(CONTEXT));
    req.nprobes = perf::open_probes(req.probes, 32);
    req.loader_lock = false;
    req.has_prior = false;
    req.handed = when;
    req.stack_left = left;
    wait_for_writer();
    return true;
}

void settle_handed(Request &r)
{
    DWORD code = r.rec.ExceptionCode;
    uintptr_t ip = r.ctx.Rip;
    bool top = !strcmp(r.handed, UNHANDLED);
    std::string at = where(ip);
    std::string room = r.stack_left == SIZE_MAX ? std::string("off its own stack")
                                                : fmt("with %llu KB of its stack left", (unsigned long long)(r.stack_left >> 10));
    cl("[crash] thread %lu hit %s (0x%08lx) %s; it logs nothing itself, the crash report writer logs it", r.tid, code_name(code),
       code, room.c_str());
    if (top)
        cl("[crash] unhandled %s (0x%08lx) at %s reached the top-level filter; %s", code_name(code), code, at.c_str(),
           capture.previous ? "passing it to the game's filter" : "the process ends here");
    first_time(ip);
    report_head(r.handed, &r.rec, ip, r.tid);
    recorder.events.put(GetTickCount64(), r.tid, "exception", fmt("first-chance %s at ", code_name(code)).c_str(), at.c_str());
    std::string why = top ? unhandled_reason(&r.rec, ip) : certain_reason(r.kind == K_FATAL, code, at);
    set_reason(r, why.c_str());
    r.loader_lock = loader_lock_held_by(r.tid);
}

void already(const char *what)
{
    if (report_writer.claimed && report_writer.report_name[0])
        cl("[crash] %s; %s already has this process's crash report", what, report_writer.report_where);
}

LONG CALLBACK veh(EXCEPTION_POINTERS *e)
{
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (capture.stall_tid && capture.stall_tid == GetCurrentThreadId())
        return EXCEPTION_CONTINUE_SEARCH;
    if (writer_fault(e, false))
        return EXCEPTION_CONTINUE_EXECUTION;
    if (!fatal(code))
        return EXCEPTION_CONTINUE_SEARCH;
    if (swofty_core::hooks::guard::expected_fault(*e->ExceptionRecord))
        return EXCEPTION_CONTINUE_SEARCH;
    keep_fatal(e);
    bool abort = deliberate_abort(e->ExceptionRecord, e->ContextRecord);
    bool certain = abort || code == 0xC0000374 || code == 0xC0000409 || code == EXCEPTION_STACK_OVERFLOW;
    size_t left;
    if (low_stack(code, left)) {
        if (certain)
            hand_off(abort ? K_FATAL : K_EXCEPTION, FIRST_CHANCE, e->ExceptionRecord, e->ContextRecord, left);
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if (!enter())
        return EXCEPTION_CONTINUE_SEARCH;
    uintptr_t ip = e->ContextRecord->Rip;
    std::string at;
    bool lost = false;
    if (first_time(ip)) {
        at = where(ip);
        if (capture.reports < MAX_REPORTS)
            lost = report(FIRST_CHANCE, e);
        else
            cl("[crash] first-chance %s (0x%08lx) at %s; report cap reached, no details", code_name(code), code, at.c_str());
        blackbox::note("exception", fmt("first-chance %s at ", code_name(code)).c_str(), at.c_str());
    }
    runtime::driver_freeze::signs.fault(ip, at.empty() ? nullptr : at.c_str(), GetTickCount64());
    leave();
    if (lost)
        report_early(e->ExceptionRecord, e->ContextRecord);
    if (certain) {
        runtime::hud_fatal();
        if (at.empty())
            at = where(ip);
        std::string why = certain_reason(abort, code, at);
        if (!request_report(abort ? K_FATAL : K_EXCEPTION, why.c_str(), e->ExceptionRecord, e->ContextRecord))
            already(abort ? "Ne_FatalAbort" : code_name(code));
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

LONG WINAPI unhandled(EXCEPTION_POINTERS *e)
{
    DWORD code = e->ExceptionRecord->ExceptionCode;
    size_t left;
    if (low_stack(code, left)) {
        hand_off(K_EXCEPTION, UNHANDLED, e->ExceptionRecord, e->ContextRecord, left);
        return capture.previous ? capture.previous(e) : EXCEPTION_CONTINUE_SEARCH;
    }
    if (enter()) {
        cl("[crash] unhandled %s (0x%08lx) at %s reached the top-level filter; %s", code_name(code), code,
           where(e->ContextRecord->Rip).c_str(), capture.previous ? "passing it to the game's filter" : "the process ends here");
        if (!fatal(code) || first_time(e->ContextRecord->Rip))
            report(UNHANDLED, e);
        leave();
    }
    std::string why = unhandled_reason(e->ExceptionRecord, e->ContextRecord->Rip);
    if (!request_report(K_EXCEPTION, why.c_str(), e->ExceptionRecord, e->ContextRecord))
        already("unhandled exception");
    return capture.previous ? capture.previous(e) : EXCEPTION_CONTINUE_SEARCH;
}

void window_stage(int) { InterlockedExchange(&process.window_reached, 1); }

// Whether the launcher asked this game's session to stop: the data folder's sessions\latest.txt names the session
// folder, and its stop_requested was written after this process started.
bool launcher_stop()
{
    std::wstring data = data_folder();
    if (data.empty())
        return false;
    HANDLE f = CreateFileW((data + L"\\sessions\\latest.txt").c_str(), GENERIC_READ,
                           FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL,
                           nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return false;
    char text[MAX_PATH * 4];
    DWORD n = 0;
    BOOL read = ReadFile(f, text, sizeof text, &n, nullptr);
    CloseHandle(f);
    std::string file = read ? exit_logic::stop_file(std::string(text, n)) : std::string();
    wchar_t path[MAX_PATH * 2];
    if (file.empty() || !MultiByteToWideChar(CP_UTF8, 0, file.c_str(), -1, path, MAX_PATH * 2))
        return false;
    WIN32_FILE_ATTRIBUTE_DATA fa{};
    FILETIME created{}, exited{}, kernel{}, user{};
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &fa) ||
        !GetProcessTimes(GetCurrentProcess(), &created, &exited, &kernel, &user))
        return false;
    auto count = [](FILETIME t) { return uint64_t(t.dwHighDateTime) << 32 | t.dwLowDateTime; };
    return exit_logic::stop_is_ours(count(fa.ftLastWriteTime), count(created));
}

void on_exit(const char *fn, UINT code)
{
    perf::flush(fn);
    perf::stop(EXIT_WRITER_WAIT_MS);
    runtime::session_host_exit();
    runtime::write_behind::close_at_exit();
    runtime::net_trace_flush();
    runtime::phys_island_exit();
    if (InterlockedExchange(&capture.exited, 1) || !enter())
        return;
    bool early = !process.window_reached, stack = code || early;
    cl("[crash] %s(%u) on thread %lu, %lu s after load%s%s", fn, code, GetCurrentThreadId(),
       (GetTickCount() - process.start_tick) / 1000, early ? ", before the game's window" : "", stack ? "; caller stack:" : "");
    blackbox::note("exit", fmt("%s(%u)", fn, code).c_str());
    alignas(16) CONTEXT ctx;
    RtlCaptureContext(&ctx);
    if (stack)
        backtrace(ctx, true);
    leave();
    ULONGLONG now = GetTickCount64(), since = capture.last_fatal.ms ? now - capture.last_fatal.ms : ~0ull;
    exit_logic::Exit x{code,
                       since < EXIT_AFTER_FATAL_MS,
                       now,
                       capture.close_ms,
                       code && launcher_stop(),
                       capture.last_fatal.ms,
                       capture.last_fatal.in_close};
    switch (exit_logic::verdict(x)) {
    case exit_logic::Verdict::Clean:
        return;
    case exit_logic::Verdict::Close:
        cl("[crash] %s(%u) ends a close the game was asked for (%s)%s; no crash report", fn, code,
           x.stop_requested ? "the launcher asked the session to stop"
                            : fmt("%s %.1f s earlier", capture.close_msg, double(now - x.close_ms) / 1000).c_str(),
           x.after_fatal
               ? fmt(", after a fatal-class exception %.1f s into the close", double(int64_t(x.fatal_ms - x.close_ms)) / 1000)
                     .c_str()
               : "");
        return;
    case exit_logic::Verdict::Crash:
        break;
    }
    std::string why = fmt("%s(%u = 0x%x) on thread %lu", fn, code, code, GetCurrentThreadId());
    if (!code)
        why += fmt(", %.1f s after a fatal-class exception", double(since) / 1000);
    if (!request_report(K_EXIT, why.c_str(), nullptr, &ctx))
        already(fn);
}

void WINAPI hooked_exit(UINT code)
{
    on_exit("ExitProcess", code);
    render::d3d12::wait_arm_before_exit();
    capture.exit_hook.unsafe_call<void>(code);
}

BOOL WINAPI hooked_terminate(HANDLE process, UINT code)
{
    if (GetProcessId(process) == GetCurrentProcessId())
        on_exit("TerminateProcess", code);
    return capture.terminate_hook.unsafe_call<BOOL>(process, code);
}

LONG NTAPI hooked_nt_terminate(HANDLE process, LONG status)
{
    if (!capture.exited && (!process || GetProcessId(process) == GetCurrentProcessId()))
        on_exit(process ? "NtTerminateProcess" : "NtTerminateProcess(other threads)", UINT(status));
    return capture.nt_terminate_hook.unsafe_call<LONG>(process, status);
}

}

// The loader's own crash handler asks it too (loader_veh in src/loader/version.c).
extern "C" __declspec(dllexport) int SwoftyCoreExpectedFault(unsigned long code)
{
    return swofty_core::hooks::guard::expected_fault(code);
}
