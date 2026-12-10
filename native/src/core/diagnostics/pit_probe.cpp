#include "core/diagnostics/pit_probe_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <tlhelp32.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

// Pit probe: which threads enter the pit lane's .data1 bodies, and whether every entry comes through the body's .xtls
// thunk. A diagnostics switch for the pit lane capacity work (gt3 lanes/pit.md "Ways into the .data1 bodies"), off
// unless SWOFTY_PIT_PROBE names what to watch, and meant for the test box only. It writes no code: it uses the debug
// registers.
//
// SWOFTY_PIT_PROBE=name:thunk:body[,...] (up to 16 pairs; RVAs of the running exe, in C notation). Each thunk must be
// a jmp to its body, or the probe refuses to start. Every SWOFTY_PIT_PROBE_PERIOD_MS (default 10000) a thread puts
// execute breakpoints on the thunk and body of two pairs (all pairs when there are two or fewer) in every thread of the
// process, two other pairs the next period. The first vectored handler takes the breakpoint hits: a thunk hit raises
// this thread's flag for the pair and notes the thunk's caller (the return address on the stack); a body hit with the
// flag up is an entry through the thunk, without it an entry that came some other way, noted with the return address
// on the stack and the thread. The thread logs each new (pair, kind, thread, caller) once, with the thread's
// description, and a summary per pair every 30 s:
//   [pit] probe: <name> <thunk | body through its thunk | body NOT through its thunk> on thread <tid> (<description>)
//   from 0x<caller> (<module>+0x<rva>)

namespace {

namespace pp = runtime::pit_probe;

constexpr DWORD RESUME_FLAG = 0x10000;

constinit pp::Spec spec;
constinit pp::Table table;
constinit uint64_t base = 0;
constinit std::atomic<uint64_t> counts[pp::MAX_PAIRS][3] = {};
constinit uint64_t armed_ms[pp::MAX_PAIRS] = {};
DWORD period_ms = 10000;
DWORD probe_tid = 0;

// The per-thread thunk flags, keyed by thread id (no thread_local: the handler runs on game threads, and a first TLS
// access may allocate).
constexpr size_t THREAD_SLOTS = 512;
struct ThreadFlags {
    std::atomic<uint32_t> tid{0};
    uint32_t flags = 0;
};
constinit ThreadFlags threads[THREAD_SLOTS] = {};

uint32_t *flags_of(uint32_t tid)
{
    size_t start = (tid * 2654435761u) % THREAD_SLOTS;
    for (size_t k = 0; k < THREAD_SLOTS; k++) {
        ThreadFlags &t = threads[(start + k) % THREAD_SLOTS];
        uint32_t seen = t.tid.load(std::memory_order_acquire);
        if (seen == tid)
            return &t.flags;
        if (seen)
            continue;
        uint32_t expected = 0;
        if (t.tid.compare_exchange_strong(expected, tid, std::memory_order_acq_rel) || expected == tid)
            return &t.flags;
    }
    return nullptr;
}

LONG CALLBACK handler(EXCEPTION_POINTERS *e)
{
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_SINGLE_STEP)
        return EXCEPTION_CONTINUE_SEARCH;
    uint64_t rip = e->ContextRecord->Rip;
    pp::Hit h = pp::match(spec, base, rip);
    if (!h.hit)
        return EXCEPTION_CONTINUE_SEARCH;
    uint32_t tid = GetCurrentThreadId();
    uint32_t spare = 0, *flags = flags_of(tid);
    if (!flags)
        flags = &spare;
    uint8_t kind = pp::KIND_THUNK;
    if (h.body)
        kind = pp::body_kind(*flags, h.pair);
    else
        pp::thunk_entered(*flags, h.pair);
    counts[h.pair][kind].fetch_add(1, std::memory_order_relaxed);
    uint64_t caller = 0;
    std::memcpy(&caller, reinterpret_cast<const void *>(e->ContextRecord->Rsp), sizeof caller);
    table.note({uint8_t(h.pair), kind, tid, caller});
    e->ContextRecord->Dr6 = 0;
    e->ContextRecord->EFlags |= RESUME_FLAG;
    return EXCEPTION_CONTINUE_EXECUTION;
}

bool code_at(uint64_t at, size_t n)
{
    MEMORY_BASIC_INFORMATION m;
    return VirtualQuery(reinterpret_cast<void *>(at), &m, sizeof m) && m.State == MEM_COMMIT &&
           !(m.Protect & (PAGE_GUARD | PAGE_NOACCESS)) && at + n <= reinterpret_cast<uint64_t>(m.BaseAddress) + m.RegionSize;
}

// The thunk is a jmp rel32 to the body.
bool thunk_jumps_to_body(const pp::Pair &p)
{
    uint64_t thunk = base + p.thunk;
    if (!code_at(thunk, 5) || *reinterpret_cast<const uint8_t *>(thunk) != 0xe9)
        return false;
    int32_t rel = 0;
    std::memcpy(&rel, reinterpret_cast<const void *>(thunk + 1), sizeof rel);
    return thunk + 5 + int64_t(rel) == base + p.body;
}

// Puts the given addresses into the debug registers of every other thread of the process; returns the threads set.
size_t arm(const uint64_t (&at)[pp::DEBUG_SLOTS], size_t used)
{
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if (snap == INVALID_HANDLE_VALUE)
        return 0;
    size_t set = 0;
    THREADENTRY32 t{};
    t.dwSize = sizeof t;
    DWORD pid = GetCurrentProcessId();
    for (BOOL more = Thread32First(snap, &t); more; more = Thread32Next(snap, &t)) {
        if (t.th32OwnerProcessID != pid || t.th32ThreadID == probe_tid)
            continue;
        HANDLE h = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_SET_CONTEXT, FALSE, t.th32ThreadID);
        if (!h)
            continue;
        if (SuspendThread(h) != DWORD(-1)) {
            CONTEXT c{};
            c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
            if (GetThreadContext(h, &c)) {
                c.Dr0 = used > 0 ? at[0] : 0;
                c.Dr1 = used > 1 ? at[1] : 0;
                c.Dr2 = used > 2 ? at[2] : 0;
                c.Dr3 = used > 3 ? at[3] : 0;
                c.Dr7 = pp::dr7_for(used);
                set += SetThreadContext(h, &c) != 0;
            }
            ResumeThread(h);
        }
        CloseHandle(h);
    }
    CloseHandle(snap);
    return set;
}

void describe(uint32_t tid, char *out, size_t n)
{
    std::snprintf(out, n, "?");
    using GetDescription = HRESULT(WINAPI *)(HANDLE, PWSTR *);
    HMODULE kernel = GetModuleHandleW(L"kernel32.dll");
    auto get = kernel ? reinterpret_cast<GetDescription>(reinterpret_cast<void *>(GetProcAddress(kernel, "GetThreadDescription")))
                      : nullptr;
    if (!get)
        return;
    HANDLE h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, tid);
    if (!h)
        return;
    PWSTR text = nullptr;
    if (SUCCEEDED(get(h, &text)) && text) {
        if (*text)
            WideCharToMultiByte(CP_UTF8, 0, text, -1, out, int(n), nullptr, nullptr);
        LocalFree(text);
    }
    CloseHandle(h);
}

void log_one(const pp::Event &e)
{
    DWORD how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    HMODULE module = nullptr;
    char path[MAX_PATH] = "?";
    if (GetModuleHandleExA(how, reinterpret_cast<LPCSTR>(e.caller), &module))
        GetModuleFileNameA(module, path, sizeof path);
    const char *slash = std::strrchr(path, '\\');
    const char *name = slash ? slash + 1 : path;
    char thread[64];
    describe(e.tid, thread, sizeof thread);
    unsigned long long caller = e.caller, rva = e.caller - reinterpret_cast<uint64_t>(module);
    swofty::log("[pit] probe: %s %s on thread %u (%s) from 0x%llx (%s+0x%llx)", spec.pairs[e.pair].name, pp::kind_text(e.kind),
                e.tid, thread, caller, name, rva);
}

void log_summary()
{
    for (size_t i = 0; i < spec.count; i++) {
        unsigned long long thunk = counts[i][pp::KIND_THUNK].load(), through = counts[i][pp::KIND_THROUGH].load(),
                           direct = counts[i][pp::KIND_DIRECT].load(), armed = armed_ms[i] / 1000;
        swofty::log("[pit] probe: %s: %llu thunk, %llu body through its thunk, %llu body NOT through it; armed %llu s",
                    spec.pairs[i].name, thunk, through, direct, armed);
    }
    unsigned long long dropped = table.dropped();
    swofty::log("[pit] probe: %zu distinct entries, %llu not kept", table.size(), dropped);
}

DWORD WINAPI watcher(LPVOID)
{
    probe_tid = GetCurrentThreadId();
    uint64_t next_summary = GetTickCount64() + 30000;
    for (uint64_t period = 0;; period++) {
        size_t which[pp::PAIRS_ARMED] = {};
        size_t n = pp::armed(period, spec.count, which);
        uint64_t at[pp::DEBUG_SLOTS] = {};
        for (size_t i = 0; i < n; i++) {
            at[i * 2] = base + spec.pairs[which[i]].thunk;
            at[i * 2 + 1] = base + spec.pairs[which[i]].body;
        }
        size_t threads = arm(at, n * 2);
        if (period < 2)
            swofty::log("[pit] probe: period %llu armed %zu pairs in %zu threads", (unsigned long long)period, n, threads);
        Sleep(period_ms);
        for (size_t i = 0; i < n; i++)
            armed_ms[which[i]] += period_ms;
        table.each_new(log_one);
        if (GetTickCount64() >= next_summary) {
            next_summary = GetTickCount64() + 30000;
            log_summary();
        }
    }
}

DWORD env_ms(const char *name, DWORD fallback)
{
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    if (!n || n >= sizeof v)
        return fallback;
    unsigned long ms = std::strtoul(v, nullptr, 0);
    return ms ? DWORD(ms) : fallback;
}

}

namespace runtime {

void pit_probe_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    char text[768] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_PIT_PROBE", text, sizeof text);
    if (!n)
        return;
    char error[128] = {};
    if (n >= sizeof text || !pp::parse(text, spec, error, sizeof error)) {
        swofty::log("[pit] probe off: SWOFTY_PIT_PROBE: %s", n >= sizeof text ? "longer than 767 characters" : error);
        return;
    }
    base = reinterpret_cast<uint64_t>(GetModuleHandleW(nullptr));
    for (size_t i = 0; i < spec.count; i++)
        if (!thunk_jumps_to_body(spec.pairs[i])) {
            unsigned long long thunk = spec.pairs[i].thunk, body = spec.pairs[i].body;
            swofty::log("[pit] probe off: %s: +0x%llx is not a jmp to +0x%llx in this exe", spec.pairs[i].name, thunk, body);
            return;
        }
    period_ms = env_ms("SWOFTY_PIT_PROBE_PERIOD_MS", period_ms);
    if (!AddVectoredExceptionHandler(1, handler)) {
        swofty::log("[pit] probe off: AddVectoredExceptionHandler failed (%lu)", GetLastError());
        return;
    }
    HANDLE t = CreateThread(nullptr, 64 << 10, watcher, nullptr, 0, nullptr);
    if (!t) {
        swofty::log("[pit] probe off: CreateThread failed (%lu)", GetLastError());
        return;
    }
    CloseHandle(t);
    for (size_t i = 0; i < spec.count; i++) {
        unsigned long long thunk = spec.pairs[i].thunk, body = spec.pairs[i].body;
        swofty::log("[pit] probe: watching %s: thunk +0x%llx, body +0x%llx", spec.pairs[i].name, thunk, body);
    }
    swofty::log("[pit] probe: setup on thread %lu, two pairs at a time, %lu ms each", GetCurrentThreadId(), period_ms);
}

}
