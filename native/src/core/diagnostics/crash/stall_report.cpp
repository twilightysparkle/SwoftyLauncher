#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <swofty/mixin.hpp>
#include <tlhelp32.h>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <string>

#include "core/diagnostics/crash/blackbox.hpp"
#include "core/diagnostics/crash/capture.hpp"
#include "core/diagnostics/crash/crash_dir.hpp"
#include "core/diagnostics/crash/crash_log.hpp"
#include "core/diagnostics/crash/process.hpp"
#include "core/diagnostics/crash/report_text_logic.hpp"
#include "core/diagnostics/crash/report_writer.hpp"
#include "core/diagnostics/crash/stall_frames.hpp"
#include "core/diagnostics/crash/stall_limit_logic.hpp"
#include "core/diagnostics/crash/stall_locks_logic.hpp"
#include "core/diagnostics/crash/stall_order_logic.hpp"
#include "core/diagnostics/crash/stall_report.hpp"
#include "core/diagnostics/crash/stall_spin_logic.hpp"
#include "core/diagnostics/crash/stall_walk.hpp"
#include "core/diagnostics/crash/stall_present_logic.hpp"
#include "core/diagnostics/crash/stall_wheel_logic.hpp"
#include "core/diagnostics/crash/symbolizer.hpp"
#include "core/diagnostics/asset_loader.hpp"
#include "core/diagnostics/boot_route.hpp"
#include "core/render/d3d12/fence_trace.hpp"
#include "core/diagnostics/driver_freeze_logic.hpp"
#include "core/diagnostics/graphics_heap.hpp"
#include "core/diagnostics/loader_lock_watch.hpp"
#include "core/diagnostics/session_loader.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "loader/data_folder.h"
#include "core/runtime/loader/introspection.hpp"
#include "core/runtime/runtime.hpp"

namespace crash {

namespace {

/* Load-stall reports, asked for by load_stall.cpp when a load stops moving. Every thread but the asking one and the
   crash report writer is suspended in turn, only while its context is read and its stack is unwound into a table
   allocated beforehand; nothing in that window allocates, logs or takes a lock, since a suspended thread may hold
   the heap lock or the logger's. The module list, each module's function table and the thread names are read
   before the first suspension; the frames are named and the text written after the last thread runs again. The reading
   and each suspension have a time limit (stall_limit_logic.hpp). */

constexpr int STALL_THREADS = 384, STALL_FRAMES = 40, KEEP_STALLS = 4;
constexpr size_t STALL_TEXT = size_t(3) << 20;
constexpr size_t SAMPLE_ROOM = size_t(256) << 10; // kept free of the report for the samples appended to it

struct Sampled {
    DWORD tid, error;
    LONG priority;
    bool walked, faulted, self_thread, writer_thread, cut, early;
    int frames, same_as;
    uint64_t cpu_ms;
    uint64_t rip[STALL_FRAMES], rsp[STALL_FRAMES];
    uint64_t regs[runtime::stall_order::kRegs];
    runtime::stall_order::Kept kept;
    uint64_t stack[runtime::stall_locks::kStackQwords];
    int stack_qwords;
    char desc[80];
};

struct Text {
    char *b = nullptr;
    size_t cap = 0, n = 0;

    void put(const char *f, ...) __attribute__((format(printf, 2, 3)))
    {
        if (!b || n + 1 >= cap)
            return;
        va_list ap;
        va_start(ap, f);
        int k = vsnprintf(b + n, cap - n, f, ap);
        va_end(ap);
        if (k > 0)
            n = std::min(cap - 1, n + size_t(k));
    }
};

constinit Sampled *stall_threads{};
constinit Text stall_text{};
constinit volatile LONG stall_busy;

const char *wait_kind(const Sampled &s, char *w, size_t cap)
{
    for (int i = 0; i < s.frames && i < 4; i++) {
        uint32_t off = 0;
        const char *name = export_of(s.rip[i], off);
        if (name && runtime::stall_order::wait_export(name)) {
            snprintf(w, cap, "%s", name);
            return w;
        }
    }
    return nullptr;
}

void stall_regs(const CONTEXT &c, uint64_t *r)
{
    namespace so = runtime::stall_order;
    r[so::Rax] = c.Rax;
    r[so::Rbx] = c.Rbx;
    r[so::Rcx] = c.Rcx;
    r[so::Rdx] = c.Rdx;
    r[so::Rsi] = c.Rsi;
    r[so::Rdi] = c.Rdi;
    r[so::Rbp] = c.Rbp;
    r[so::Rsp] = c.Rsp;
    r[so::R8] = c.R8;
    r[so::R9] = c.R9;
    r[so::R10] = c.R10;
    r[so::R11] = c.R11;
    r[so::R12] = c.R12;
    r[so::R13] = c.R13;
    r[so::R14] = c.R14;
    r[so::R15] = c.R15;
    r[so::Rip] = c.Rip;
    r[so::EFlags] = c.EFlags;
}

DWORD resume_thread(HANDLE h) { return ResumeThread(h); }

// Its thread starts with the watchdog and stays: a thread starts and ends under the loader lock, which a frozen game may
// hold. Without it a report is read as if every suspension were short.
struct HoldGuard {
    runtime::stall_limit::Hold<HANDLE, DWORD (*)(HANDLE)> hold{resume_thread};
    HANDLE wake{};
    DWORD tid{};
    std::atomic<bool> reading{false};

    static DWORD WINAPI run(void *p)
    {
        auto &g = *static_cast<HoldGuard *>(p);
        for (;;) {
            WaitForSingleObject(g.wake, INFINITE);
            while (g.reading.load(std::memory_order_acquire)) {
                g.hold.expire(GetTickCount64());
                Sleep(runtime::stall_limit::kGuardMs);
            }
        }
    }

    void arm()
    {
        if (wake || !(wake = CreateEventW(nullptr, FALSE, FALSE, nullptr)))
            return;
        if (HANDLE h = CreateThread(nullptr, 64 << 10, run, this, STACK_SIZE_PARAM_IS_A_RESERVATION, &tid)) {
            SetThreadPriority(h, THREAD_PRIORITY_HIGHEST);
            CloseHandle(h);
        }
    }

    void watch(bool on)
    {
        reading.store(on, std::memory_order_release);
        if (on && wake)
            SetEvent(wake);
    }
};

constinit HoldGuard hold_guard;

// The thread's name as GetThreadDescription gives it, without the copy that takes from the process heap.
void thread_name(HANDLE thread, char *out, int cap)
{
    constexpr int NAME_INFORMATION = 38; // ThreadNameInformation
    struct Name {
        USHORT length, maximum;
        wchar_t *text;
        wchar_t chars[1];
    };
    static union {
        Name head;
        unsigned char room[offsetof(Name, chars) + 0x10000]; // the longest a UNICODE_STRING holds
    } name_buffer;
    Name &name = name_buffer.head;
    ULONG used = 0;
    if (process.query_thread(thread, NAME_INFORMATION, &name_buffer, sizeof name_buffer, &used) < 0 || !name.text || !name.length)
        return;
    // Every character is a byte or more, so the first cap - 1 of them fill the output.
    static char utf8[3 * sizeof(Sampled::desc)];
    const int chars = std::min(name.length / int(sizeof(wchar_t)), cap - 1);
    const int bytes = WideCharToMultiByte(CP_UTF8, 0, name.text, chars, utf8, int(sizeof utf8), nullptr, nullptr);
    if (bytes <= 0)
        return;
    const size_t keep = runtime::stall_order::utf8_cut(utf8, size_t(bytes), size_t(cap - 1));
    memcpy(out, utf8, keep);
    out[keep] = 0;
}

// The number of threads, or -1 without a thread list. cut counts the ones the time limit left unread.
int stall_sample(uint64_t began, int &cut)
{
    namespace sl = runtime::stall_limit;
    cut = 0;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if (snap == INVALID_HANDLE_VALUE)
        return -1;
    THREADENTRY32 te{};
    te.dwSize = sizeof te;
    DWORD pid = GetCurrentProcessId(), me = GetCurrentThreadId();
    int n = 0;
    for (BOOL ok = Thread32First(snap, &te); ok && n < STALL_THREADS; ok = Thread32Next(snap, &te)) {
        if (te.th32OwnerProcessID != pid || te.th32ThreadID == hold_guard.tid)
            continue;
        Sampled &s = stall_threads[n++];
        memset(&s, 0, sizeof s);
        s.tid = te.th32ThreadID;
        s.priority = te.tpBasePri;
        s.same_as = -1;
        s.self_thread = s.tid == me;
        s.writer_thread = report_writer.writer_tid && s.tid == report_writer.writer_tid;
    }
    CloseHandle(snap);
    for (int i = 0; i < n && !sl::over(began, GetTickCount64()); i++) {
        Sampled &s = stall_threads[i];
        HANDLE h = process.query_thread ? OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, s.tid) : nullptr;
        if (!h)
            continue;
        thread_name(h, s.desc, sizeof s.desc);
        CloseHandle(h);
    }
    auto &hold = hold_guard.hold;
    hold_guard.watch(true);
    capture.stall_tid = me;
    for (int i = 0; i < n; i++) {
        Sampled &s = stall_threads[i];
        if (s.self_thread || s.writer_thread)
            continue;
        if (sl::over(began, GetTickCount64())) {
            s.cut = true;
            cut++;
            continue;
        }
        HANDLE h = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE, s.tid);
        if (!h) {
            s.error = GetLastError();
            continue;
        }
        if (SuspendThread(h) == DWORD(-1)) {
            s.error = GetLastError();
            CloseHandle(h);
            continue;
        }
        hold.take(h, GetTickCount64());
        FILETIME created, exited, kernel, user;
        if (GetThreadTimes(h, &created, &exited, &kernel, &user))
            s.cpu_ms = (((uint64_t(kernel.dwHighDateTime) << 32) | kernel.dwLowDateTime) +
                        ((uint64_t(user.dwHighDateTime) << 32) | user.dwLowDateTime)) /
                       10000;
        alignas(16) CONTEXT ctx{};
        ctx.ContextFlags = CONTEXT_FULL;
        if (GetThreadContext(h, &ctx)) {
            stall_regs(ctx, s.regs);
            uintptr_t lo = 0, hi = 0;
            struct {
                LONG status;
                void *teb;
                uintptr_t pid, tid;
                uintptr_t affinity;
                LONG priority, base;
            } tbi{};
            if (process.query_thread && process.query_thread(h, 0, &tbi, sizeof tbi, nullptr) >= 0 && tbi.teb &&
                readable(reinterpret_cast<uintptr_t>(tbi.teb), sizeof(NT_TIB))) {
                auto tib = static_cast<NT_TIB *>(tbi.teb);
                lo = reinterpret_cast<uintptr_t>(tib->StackLimit);
                hi = reinterpret_cast<uintptr_t>(tib->StackBase);
            }
            if (ctx.Rsp >= lo && ctx.Rsp < hi && !(ctx.Rsp & 7)) {
                s.stack_qwords = int(std::min<uint64_t>((hi - ctx.Rsp) / 8, runtime::stall_locks::kStackQwords));
                SIZE_T got = 0, want = size_t(s.stack_qwords) * 8;
                if (!ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(ctx.Rsp), s.stack, want, &got) ||
                    got != want)
                    s.stack_qwords = 0;
            }
            stall_walk::Kept kept;
            kept.lo = process.exe_base;
            kept.hi = process.exe_base + process.exe_size;
            s.frames = stall_walk::walk(&ctx, lo, hi ? hi : ctx.Rsp + 1, STALL_FRAMES, stall_lookup, readable, s.rip, s.rsp,
                                        &s.faulted, hold.early(), process.exe_base ? &kept : nullptr);
            s.kept = kept.at;
            s.walked = true;
        } else {
            s.error = GetLastError();
        }
        s.early = !hold.let_go([] { Sleep(0); });
        CloseHandle(h);
    }
    capture.stall_tid = 0;
    hold_guard.watch(false);
    for (int i = 0; i < n; i++)
        for (int j = 0; j < i && stall_threads[i].same_as < 0; j++) {
            const Sampled &a = stall_threads[i], &b = stall_threads[j];
            if (a.walked && b.walked && b.same_as < 0 && a.frames > 1 && a.frames == b.frames &&
                !memcmp(a.rip, b.rip, sizeof(uint64_t) * a.frames))
                stall_threads[i].same_as = j;
        }
    return n;
}

void stall_wheel_text(int n)
{
    namespace sw = runtime::stall_wheel;
    static sw::Frame frames[STALL_FRAMES];
    char kind[64];
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        if (!s.walked || !wait_kind(s, kind, sizeof kind))
            continue;
        for (int f = 0; f < s.frames; f++) {
            sw::Frame &o = frames[f] = {};
            const uint64_t ip = s.rip[f];
            const Mod *m = modules.at(ip);
            uint32_t off = 0;
            o.library = m && !_stricmp(m->name, sw::kLibrary);
            o.game = m && m->base == process.exe_base;
            o.entry = o.library ? export_of(ip, off) : nullptr;
            o.close = o.game && readable(ip - sw::kCloseCall, sw::kCloseCall) &&
                      sw::close_call(reinterpret_cast<const uint8_t *>(ip - sw::kCloseCall));
        }
        if (sw::Call c = sw::call_of(frames, s.frames); c != sw::Call::none)
            stall_text.put("thread %lu %s\n", (unsigned long)s.tid, sw::text(c));
    }
}

runtime::stall_present::Part present_part(uint64_t ip)
{
    namespace sp = runtime::stall_present;
    const Mod *m = modules.at(ip);
    if (!m)
        return sp::Part::other;
    if (m->base == process.exe_base)
        return sp::Part::game;
    auto is = [&](const char *name) { return !_stricmp(m->name, name); };
    if (is(sp::kLayer))
        return sp::Part::layer;
    if (is(sp::kStreamline))
        return sp::Part::streamline;
    if (is(sp::kDxgi))
        return sp::Part::dxgi;
    if (is("ntdll.dll") || is("KERNELBASE.dll") || is("KERNEL32.DLL"))
        return sp::Part::system;
    uint32_t off = 0;
    return is(sp::kWindow) && sp::changes_window(export_of(ip, off)) ? sp::Part::window_call : sp::Part::other;
}

void stall_present_text(int n)
{
    namespace sp = runtime::stall_present;
    static sp::Part parts[STALL_FRAMES];
    const Sampled *presents = nullptr, *waits = nullptr;
    char kind[64];
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        if (!s.walked)
            continue;
        for (int f = 0; f < s.frames; f++)
            parts[f] = present_part(s.rip[f]);
        if (!presents && sp::presents(parts, s.frames))
            presents = &s;
        else if (!waits && wait_kind(s, kind, sizeof kind) && sp::waits(parts, s.frames))
            waits = &s;
    }
    if (presents && waits)
        stall_text.put("thread %lu presents for NVIDIA Smooth Motion (NvPresent64.dll, through sl.dlss_g.dll) and is stopped "
                       "changing the game's window, while the game's thread %lu waits in NvPresent64.dll: probably each "
                       "waits for the other\n",
                       (unsigned long)presents->tid, (unsigned long)waits->tid);
}

// Also what lets the frozen notice name NVIDIA's game filters (driver_freeze_logic.hpp).
void stall_camera_text(int n)
{
    namespace df = runtime::driver_freeze;
    static const char *names[STALL_FRAMES];
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        uint64_t ms = 0;
        const uint64_t now = GetTickCount64();
        if (!s.walked || !render::d3d12::thread_in_present(s.tid, now, ms))
            continue;
        for (int f = 0; f < s.frames; f++) {
            const Mod *m = modules.at(s.rip[f]);
            names[f] = m ? m->name : nullptr;
        }
        if (!df::camera_stuck(names, s.frames, ms))
            continue;
        df::signs.camera_at.store(now);
        stall_text.put("thread %lu has been in Present for %llu ms and is under NvCamera64.dll, NVIDIA's game filters and "
                       "photo mode (NVIDIA App > Settings > Features > Overlay)\n",
                       (unsigned long)s.tid, (unsigned long long)ms);
    }
}

void stall_threads_text(int n)
{
    Text &t = stall_text;
    char w[512], kind[64];
    int sampled = 0, failed = 0, alike = 0;
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        sampled += s.walked;
        failed += !s.walked && !s.self_thread && !s.writer_thread && !s.cut;
        alike += s.same_as >= 0;
    }
    t.put("\n== Threads (%d; %d unwound, %d not readable, %d with the same stack as an earlier one)\n", n, sampled, failed,
          alike);
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        const char *wait = s.walked ? wait_kind(s, kind, sizeof kind) : nullptr;
        t.put("thread %lu%s%s%s, priority %ld, cpu %llu ms%s%s%s%s\n", (unsigned long)s.tid, s.desc[0] ? " \"" : "", s.desc,
              s.desc[0] ? "\"" : "", s.priority, (unsigned long long)s.cpu_ms,
              !s.self_thread                                 ? ""
              : s.tid == runtime::loader_lock_watch_thread() ? " (the loader lock watch, not suspended)"
                                                             : " (the load-stall watchdog, not suspended)",
              s.writer_thread ? " (the crash report writer, not suspended)" : "", wait ? ", waiting in " : "", wait ? wait : "");
        if (s.self_thread || s.writer_thread)
            continue;
        if (!s.walked) {
            if (s.cut)
                t.put("  not read (the reading had stopped)\n");
            else
                t.put("  not read (error %lu)\n", (unsigned long)s.error);
            continue;
        }
        if (s.same_as >= 0) {
            t.put("  same stack as thread %lu\n", (unsigned long)stall_threads[s.same_as].tid);
            continue;
        }
        for (int f = 0; f < s.frames; f++) {
            stall_frame(w, sizeof w, s.rip[f]);
            t.put("  #%-2d %016llx rsp=%016llx  %s\n", f, (unsigned long long)s.rip[f], (unsigned long long)s.rsp[f], w);
        }
        if (s.frames <= 1)
            t.put("  (the unwind stopped at the first frame)\n");
        if (s.faulted)
            t.put("  (the unwind faulted reading this stack and stopped)\n");
        if (s.early)
            t.put("  (reading this stack took over %llu ms; the thread was let run and the last frames may be wrong)\n",
                  (unsigned long long)runtime::stall_limit::kHoldMs);
    }
}

void stall_running_text(int n)
{
    namespace so = runtime::stall_order;
    static so::Thread order[STALL_THREADS];
    static int pick[STALL_THREADS];
    static char block[2048];
    char w[512], kind[64];
    int game = 0;
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        so::Thread &o = order[i];
        o.read = s.walked && !s.self_thread && !s.writer_thread;
        o.waiting = o.read && wait_kind(s, kind, sizeof kind);
        o.game = o.read && s.kept.frame >= 0;
        game += o.read && !o.waiting && o.game;
    }
    int k = so::running_first(order, n, pick);
    Text &t = stall_text;
    so::heading(k, game, block, sizeof block);
    t.put("%s", block);
    for (int j = 0; j < k; j++) {
        const Sampled &s = stall_threads[pick[j]];
        t.put("thread %lu%s%s%s, priority %ld, cpu %llu ms, not in a wait%s\n", (unsigned long)s.tid, s.desc[0] ? " \"" : "",
              s.desc, s.desc[0] ? "\"" : "", s.priority, (unsigned long long)s.cpu_ms, s.kept.frame >= 0 ? ", in game code" : "");
        t.put("  registers as suspended:\n");
        so::regs_text(s.regs, block, sizeof block);
        t.put("%s", block);
        so::kept_text(s.kept, block, sizeof block);
        t.put("%s", block);
        if (s.kept.frame >= 0) {
            uint64_t q[so::kFrameQwords] = {};
            int got = 0;
            while (got < so::kFrameQwords && readable(uintptr_t(s.kept.rsp) + got * 8u, 8)) {
                q[got] = *reinterpret_cast<const uint64_t *>(uintptr_t(s.kept.rsp) + got * 8u);
                got++;
            }
            so::stack_text(s.kept.rsp, q, got, block, sizeof block);
            t.put("%s", block);
        }
        int top = std::min(s.frames, so::kTopFrames);
        t.put("  top %d of %d frame(s):\n", top, s.frames);
        for (int f = 0; f < top; f++) {
            stall_frame(w, sizeof w, s.rip[f]);
            t.put("  #%-2d %016llx rsp=%016llx  %s\n", f, (unsigned long long)s.rip[f], (unsigned long long)s.rsp[f], w);
        }
        if (s.faulted)
            t.put("  (the unwind faulted reading this stack and stopped)\n");
    }
}

void stall_core_text(int n)
{
    Text &t = stall_text;
    char w[512];
    t.put("\n== Threads in swofty code (core and addons; a core lock's waiter shows a swofty frame under a wait)\n");
    int shown = 0;
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        const Sampled &src = s.same_as >= 0 ? stall_threads[s.same_as] : s;
        if (!s.walked)
            continue;
        for (int f = 0; f < src.frames; f++) {
            const Mod *m = modules.at(src.rip[f]);
            bool core = m && process.self && m->base == reinterpret_cast<uintptr_t>(process.self);
            char owner[256] = {};
            if (!m)
                core_code_owner_into(src.rip[f], owner, sizeof owner);
            if (!core && !owner[0])
                continue;
            stall_frame(w, sizeof w, src.rip[f]);
            t.put("  thread %lu frame #%d: %s\n", (unsigned long)s.tid, f, w);
            shown++;
            break;
        }
    }
    if (!shown)
        t.put("  none\n");
    long recursion = 0;
    DWORD owner = runtime::loader_lock_owner(recursion);
    if (owner)
        t.put("  the loader lock is held by thread %lu (recursion %ld)\n", (unsigned long)owner, recursion);
    else
        t.put("  the loader lock is free\n");
    t.put("  core std::mutex owners are not tracked\n");
}

bool in_critical_section(const Sampled &s)
{
    for (int f = 0; f < s.frames && f < 8; f++) {
        uint32_t off = 0;
        const char *name = export_of(s.rip[f], off);
        if (name && !strcmp(name, "RtlEnterCriticalSection"))
            return true;
    }
    return false;
}

bool read_section(uint64_t at, runtime::stall_locks::Section &s)
{
    SIZE_T got = 0;
    return ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(at), &s, sizeof s, &got) && got == sizeof s;
}

void stall_locks_text(int n)
{
    namespace sl = runtime::stall_locks;
    namespace so = runtime::stall_order;
    static uint32_t tids[STALL_THREADS];
    static int owner[STALL_THREADS];
    Text &t = stall_text;
    char w[512];
    for (int i = 0; i < n; i++) {
        tids[i] = stall_threads[i].tid;
        owner[i] = -1;
    }
    t.put("\n== Critical sections waited for (slim locks and condition variables have no owner to read)\n");
    int waits = 0;
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        if (!s.walked || !in_critical_section(s))
            continue;
        waits++;
        uint64_t v[9 + sl::kStackQwords] = {s.regs[so::Rcx], s.regs[so::Rbx], s.regs[so::Rsi], s.regs[so::Rdi], s.regs[so::Rbp],
                                            s.regs[so::R12], s.regs[so::R13], s.regs[so::R14], s.regs[so::R15]};
        memcpy(v + 9, s.stack, size_t(s.stack_qwords) * 8);
        sl::Section cs{};
        int at = sl::find(v, 9 + s.stack_qwords, s.tid, tids, n, read_section, cs);
        if (at < 0) {
            t.put("  thread %lu waits for a critical section; its owner was not found\n", (unsigned long)s.tid);
            continue;
        }
        for (int j = 0; j < n; j++)
            if (tids[j] == cs.owner)
                owner[i] = j;
        where_into(w, sizeof w, v[at], true, true);
        t.put("  thread %lu waits for %016llx (%s), held by thread %lu (recursion %ld)\n", (unsigned long)s.tid,
              (unsigned long long)v[at], w, (unsigned long)cs.owner, (long)cs.recursion);
    }
    for (int i = 0; i < n; i++)
        if (int k = sl::ring(owner, n, i))
            t.put("  deadlock: thread %lu is in a ring of %d thread(s) that wait for each other\n", (unsigned long)tids[i], k);
    if (!waits)
        t.put("  none\n");
}

void stall_trail_text()
{
    static blackbox::Copy trail[24];
    unsigned n = 0;
    recorder.events.each([&](const blackbox::Copy &c) {
        if (!strcmp(c.kind, "flow") || !strcmp(c.kind, "screen") || !strcmp(c.kind, "session") || !strcmp(c.kind, "session-job"))
            trail[n++ % 24] = c;
    });
    Text &t = stall_text;
    ULONGLONG ms = GetTickCount64();
    t.put("\n== Last session steps and jobs (from the black box, oldest first)\n");
    for (unsigned i = n > 24 ? n - 24 : 0; i < n; i++) {
        const blackbox::Copy &c = trail[i % 24];
        t.put("  -%9.3f s [%5lu] %-11s %s\n", double(ms - c.ms) / 1000, (unsigned long)c.tid, c.kind, c.text);
    }
    if (!n)
        t.put("  none\n");
}

// Whether this build has the ring wait: 0 not scanned, 1 found, 2 not.
constinit std::atomic<int> ring_state{0};

bool copy_memory(uint64_t at, void *out, size_t n)
{
    SIZE_T got = 0;
    return at && ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(at), out, n, &got) && got == n;
}

bool samples_on()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_STALL_SAMPLES", v, sizeof v);
    return !(n && n < sizeof v && !strcmp(v, "0"));
}

// Nothing between the suspension and the resume allocates, logs or takes a lock.
bool sample_thread(DWORD tid, uint64_t &rip, uint64_t &rdi)
{
    HANDLE h = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE, tid);
    if (!h)
        return false;
    if (SuspendThread(h) == DWORD(-1)) {
        CloseHandle(h);
        return false;
    }
    hold_guard.hold.take(h, GetTickCount64());
    alignas(16) CONTEXT ctx{};
    ctx.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    const bool got = GetThreadContext(h, &ctx);
    hold_guard.hold.let_go([] { Sleep(0); });
    CloseHandle(h);
    rip = ctx.Rip;
    rdi = ctx.Rdi;
    return got;
}

void sample_text(DWORD tid, int round, uint64_t rip)
{
    Text &t = stall_text;
    char w[512];
    stall_frame(w, sizeof w, rip);
    t.put("thread %lu sample %d: %s", (unsigned long)tid, round + 1, w);
    if (const Mod *m = modules.at(rip)) {
        t.put(", rva 0x%llx", (unsigned long long)(rip - m->base));
        DWORD64 base = 0;
        if (PRUNTIME_FUNCTION f = stall_lookup(rip, &base))
            t.put(", function starts at rva 0x%lx", (unsigned long)primary(f, base)->BeginAddress);
    }
    t.put("\n");
}

// Appends the section to stall_text, after the report's text. False when there is no thread to sample.
bool stall_samples_text(int n)
{
    namespace sp = runtime::stall_spin;
    static runtime::stall_order::Thread order[STALL_THREADS];
    static bool looping[STALL_THREADS];
    static char rings[sp::kThreads][4096];
    static char ring[4096];
    static sp::Ring seen;
    char kind[64];
    for (int i = 0; i < n; i++) {
        const Sampled &s = stall_threads[i];
        order[i].read = s.walked && !s.self_thread && !s.writer_thread;
        order[i].waiting = order[i].read && wait_kind(s, kind, sizeof kind);
        order[i].game = order[i].read && s.kept.frame >= 0;
        looping[i] = order[i].read && s.frames > 0 && sp::in_loop(copy_memory, s.rip[0]);
    }
    int picked[sp::kThreads];
    const int k = sp::pick(order, looping, n, picked);
    if (!k)
        return false;
    Text &t = stall_text;
    t.put("\n== %d thread(s) not in a wait, sampled %d times %u ms apart\n", k, sp::kSamples, sp::kSampleMs);
    for (int j = 0; j < k; j++)
        rings[j][0] = 0;
    if (ring_state.load() == 2)
        t.put("ring wait: not available on this build\n");
    sp::sample_rounds(
        k,
        [&](int j, uint64_t &rip, uint64_t &rdi) {
            hold_guard.watch(true);
            capture.stall_tid = GetCurrentThreadId();
            const bool got = sample_thread(stall_threads[picked[j]].tid, rip, rdi);
            capture.stall_tid = 0;
            hold_guard.watch(false);
            return got;
        },
        [&](int j, int round, uint64_t rip, uint64_t rdi) {
            sample_text(stall_threads[picked[j]].tid, round, rip);
            if (!sp::in_loop(copy_memory, rip))
                return;
            sp::read_ring(copy_memory, rdi, seen);
            sp::ring_text(seen, ring, sizeof ring);
            if (strcmp(ring, rings[j])) {
                t.put("    in the ring wait\n%s", ring);
                strcpy(rings[j], ring);
            } else
                t.put("    in the ring wait, its ring unchanged\n");
        },
        [&](int j, int round) {
            t.put("thread %lu sample %d: not read\n", (unsigned long)stall_threads[picked[j]].tid, round + 1);
        },
        [] { Sleep(sp::kSampleMs); }, [] { return bool(report_writer.claimed); });
    return true;
}

bool create_stall(const wchar_t *dir, const char *stamp, wchar_t *path, HANDLE &f)
{
    for (int i = 0; i < 100; i++) {
        wchar_t name[64];
        swprintf(name, 64, i ? L"stall-%hs-%d.txt" : L"stall-%hs.txt", stamp, i + 1);
        swprintf(path, MAX_PATH, L"%ls%ls", dir, name);
        f = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (f != INVALID_HANDLE_VALUE)
            return true;
        if (GetLastError() != ERROR_FILE_EXISTS)
            return false;
    }
    return false;
}

}

}

namespace runtime {

void stall_report_arm() { crash::hold_guard.arm(); }

void stall_ring_setup()
{
    uintptr_t at = 0;
    const bool found = swofty::api->scan(".xtls", stall_spin::kLoopPattern, &at) >= 1 && at;
    if (!found)
        swofty::log("[stall] ring wait: not available on this build");
    crash::ring_state.store(found ? 1 : 2);
}

bool stall_report(int index, int max, const char *why, const char *state)
{
    using namespace crash;
    if (!why)
        why = "";
    if (report_writer.claimed || report_writer.writing || InterlockedCompareExchange(&stall_busy, 1, 0))
        return false;
    if (!stall_threads)
        stall_threads = static_cast<Sampled *>(
            VirtualAlloc(nullptr, sizeof(Sampled) * STALL_THREADS, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    if (!stall_text.b) {
        stall_text.b = static_cast<char *>(VirtualAlloc(nullptr, STALL_TEXT, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
        stall_text.cap = stall_text.b ? STALL_TEXT : 0;
    }
    if (!stall_threads || !stall_text.b) {
        cl("[stall] no memory for a load-stall report");
        InterlockedExchange(&stall_busy, 0);
        return false;
    }
    modules.snapshot();
    stall_tables();
    ULONGLONG t0 = GetTickCount64();
    int cut = 0;
    int n = stall_sample(t0, cut);
    ULONGLONG took = GetTickCount64() - t0;
    Text &t = stall_text;
    t.n = 0;
    t.b[0] = 0;
    t.cap = STALL_TEXT - SAMPLE_ROOM;
    char now[32], stamp[32];
    local_stamp(now, sizeof now, false);
    local_stamp(stamp, sizeof stamp, true);
    t.put("== Load stall report %d of at most %d (%s)\n", index, max, now);
    char waits[768];
    if (runtime::session_load_summary(waits, sizeof waits))
        t.put("%s", waits);
    t.put("%s\n", why);
    if (runtime::graphics_heap_report(waits, sizeof waits))
        t.put("%s", waits);
    t.put("%s", state);
    t.put("game: F1_25.exe stamp %08x%s, %llu s since the core loaded%s%s\n", process.exe_stamp,
          process.kb_build   ? " (the known build)"
          : process.ea_build ? " (EA diagnostics on)"
                             : "",
          (unsigned long long)((GetTickCount64() - process.start_ms) / 1000), process.wine_version ? ", Wine " : "",
          process.wine_version ? process.wine_version() : "");
    if (t.n + 1 < t.cap)
        t.n += runtime::session_loader_report(t.b + t.n, t.cap - t.n, stall_frame);
    if (t.n + 1 < t.cap)
        t.n += runtime::boot_route_report(t.b + t.n, t.cap - t.n, stall_frame);
    if (t.n + 1 < t.cap)
        t.n += runtime::team_hq_report(t.b + t.n, t.cap - t.n);
    if (t.n + 1 < t.cap)
        t.n += runtime::asset_loader_report(t.b + t.n, t.cap - t.n);
    if (t.n + 1 < t.cap)
        t.n += runtime::core_locks_report(t.b + t.n, t.cap - t.n);
    if (n < 0)
        t.put("\n== Threads\n  the thread list is not available (error %lu)\n", GetLastError());
    else {
        t.put("threads read in %llu ms (each suspended only while its context was read and its stack unwound)\n",
              (unsigned long long)took);
        if (cut)
            t.put("the reading was cut after %llu ms so that it holds the game up no longer: %d thread(s) not read\n",
                  (unsigned long long)took, cut);
        stall_wheel_text(n);
        stall_present_text(n);
        stall_camera_text(n);
        stall_running_text(n);
        stall_threads_text(n);
        stall_core_text(n);
        stall_locks_text(n);
    }
    stall_trail_text();
    t.put("\n== Black box: last events (%llu recorded, oldest first)\n", (unsigned long long)recorder.events.total());
    ULONGLONG ms = GetTickCount64();
    if (!recorder.events.each([&](const blackbox::Copy &c) {
            t.put("  -%9.3f s [%5lu] %-9s %s\n", double(ms - c.ms) / 1000, (unsigned long)c.tid, c.kind, c.text);
        }))
        t.put("  none\n");
    // Names only: a module's folder can hold the player's Windows name, and Send Logs sends this file as it is.
    t.put("\n== Loaded modules (%d)\n", modules.nmods);
    for (int i = 0; i < modules.nmods; i++)
        t.put("  %016llx %10llx  %s\n", (unsigned long long)modules.mods[i].base, (unsigned long long)modules.mods[i].size,
              modules.mods[i].name);
    const bool full = t.n + 1 >= t.cap;
    t.cap = STALL_TEXT;
    if (full)
        t.put("\n== The report is cut here: its text filled the buffer\n");
    // Nothing is logged and nothing is taken from the heap until the file holds the report: another thread may hold the
    // log's lock or the heap's for good.
    wchar_t path[MAX_PATH] = {};
    HANDLE f = INVALID_HANDLE_VALUE;
    const wchar_t *dir = process.swofty_dir.c_str();
    static wchar_t state_dir[MAX_PATH * 2];
    if (!create_stall(dir, stamp, path, f)) {
        const DWORD len = swofty_data_folder(state_dir, MAX_PATH * 2);
        if (crash_dir::to_state(state_dir, len, MAX_PATH * 2)) {
            CreateDirectoryW(state_dir, nullptr);
            if (create_stall(state_dir, stamp, path, f))
                dir = state_dir;
        }
    }
    DWORD wrote = 0;
    const size_t report_end = t.n;
    if (f != INVALID_HANDLE_VALUE)
        WriteFile(f, t.b, DWORD(report_end), &wrote, nullptr);
    static char where[MAX_PATH * 3];
    std::snprintf(where, sizeof where, "not written");
    if (f != INVALID_HANDLE_VALUE) {
        const bool own = dir != state_dir;
        const wchar_t *slash = wcsrchr(path, L'\\');
        static char name[MAX_PATH * 3];
        if (WideCharToMultiByte(CP_UTF8, 0, own && slash ? slash + 1 : path, -1, name, sizeof name, nullptr, nullptr) > 0)
            std::snprintf(where, sizeof where, "%s%s", own ? "swofty\\" : "", name);
    }
    cl("[stall] load-stall report %d of at most %d starting: %s", index, max, why);
    cl("[stall] load-stall report %d of at most %d: %s; %d thread(s) read in %llu ms%s; written to %s", index, max, why, n - cut,
       (unsigned long long)took, cut ? " (cut)" : "", where);
    auto log_line = [](const char *line, size_t len) { cl("[stall] %.*s", int(std::min<size_t>(len, 1000)), line); };
    report_text::each_line(t.b, log_line);
    // After the report is on disk and logged: the samples take seconds, and Windows may end a frozen game meanwhile.
    if (samples_on() && n > 0 && stall_samples_text(n)) {
        if (f != INVALID_HANDLE_VALUE)
            WriteFile(f, t.b + report_end, DWORD(t.n - report_end), &wrote, nullptr);
        report_text::each_line(t.b + report_end, log_line);
    }
    // Last, with the rest on disk and logged: it asks the graphics driver, which may never answer when it is hung.
    const size_t fences_at = t.n;
    if (t.n + 1 < t.cap)
        t.n += render::d3d12::fences::fence_report(t.b + t.n, t.cap - t.n);
    if (t.n > fences_at) {
        if (f != INVALID_HANDLE_VALUE)
            WriteFile(f, t.b + fences_at, DWORD(t.n - fences_at), &wrote, nullptr);
        report_text::each_line(t.b + fences_at, log_line);
    }
    if (f != INVALID_HANDLE_VALUE)
        CloseHandle(f);
    cl("[stall] end of load-stall report %d", index);
    if (f != INVALID_HANDLE_VALUE && index == 1)
        prune(dir, L"stall-*.txt", KEEP_STALLS);
    InterlockedExchange(&stall_busy, 0);
    return true;
}

}
