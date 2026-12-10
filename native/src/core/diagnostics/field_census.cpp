#include "core/diagnostics/field_census.hpp"
#include "core/diagnostics/field_census_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

// Field census: which instructions touch a range of a game object. A diagnostics switch for the RE work on fixed
// per-vehicle arrays, off unless SWOFTY_FIELD_CENSUS names what to watch, and meant for the test box only.
//
// SWOFTY_FIELD_CENSUS=name:[*]address:lo:hi[,...] (up to 8 watches; numbers in C notation). The watched range is
// [base + lo, base + hi), where base is the address itself, or with '*' the pointer stored at it (a singleton global),
// read again every period so the watch follows the object when the game makes a new one. A watch name:@key:lo:hi
// takes as base the object core code last published under key (field_census.hpp), read again every period the same
// way.
//
// Every SWOFTY_FIELD_CENSUS_PERIOD_MS (default 200) a thread puts PAGE_GUARD on the pages of each range. An access to
// such a page raises STATUS_GUARD_PAGE_VIOLATION, which clears the guard; the first vectored handler notes the
// instruction (rip, offset into the watch, read or write) when the address is in a range, sets the trap flag and lets
// the instruction run, and on the single step puts the guard back while the window of SWOFTY_FIELD_CENSUS_WINDOW_MS
// (default 20) after the arming is open. Outside the window a page stays unguarded until the next period, so a hot
// page costs at most the window's share of the time. Guard violations on pages it did not guard and single steps it
// did not cause go to the next handler. The thread logs each new (instruction, offset) once, with its module.
//
// Under Wine, a thread that faults on a guarded page while another thread's fault is clearing that guard can get
// ACCESS_VIOLATION instead (seen on the box: two threads reading the VehicleSystem count at once). An access violation
// on a census page that is committed and not PAGE_NOACCESS is that race, so the handler runs the instruction again;
// more than RETRY_LIMIT in a row at one instruction within a second go to the next handler as a real fault.

namespace {

namespace fc = runtime::field_census;

constexpr size_t MAX_PAGES = 64;
constexpr size_t THREAD_SLOTS = 256;
constexpr uint64_t PAGE = 0x1000;
constexpr DWORD TRAP_FLAG = 0x100;
constexpr uint32_t RETRY_LIMIT = 64;
constexpr uint64_t RETRY_RESET_MS = 1000;

constinit fc::Spec spec;
constinit fc::Table table;
constinit fc::Board board;
constinit std::atomic<uint64_t> bases[fc::MAX_WATCHES] = {};
constinit std::atomic<uint64_t> pages[MAX_PAGES] = {};
constinit std::atomic<uint64_t> retired[MAX_PAGES] = {};
constinit std::atomic<uint64_t> window_end{0};
constinit std::atomic<uint64_t> traps{0};
DWORD protects[MAX_PAGES] = {};
DWORD retired_protects[MAX_PAGES] = {};
size_t page_count = 0;
DWORD period_ms = 200;
DWORD window_ms = 20;

thread_local uint64_t retry_rip;
thread_local uint64_t retry_tick;
thread_local uint32_t retries;

struct Pending {
    std::atomic<uint32_t> tid{0};
    std::atomic<uint64_t> page{0};
};
constinit Pending pending[THREAD_SLOTS] = {};

bool ours(uint64_t page)
{
    for (size_t i = 0; i < MAX_PAGES; i++)
        if (pages[i].load(std::memory_order_relaxed) == page)
            return true;
    return false;
}

bool retired_page(uint64_t page)
{
    for (size_t i = 0; i < MAX_PAGES; i++)
        if (retired[i].load(std::memory_order_relaxed) == page)
            return true;
    return false;
}

DWORD protect_of(uint64_t page)
{
    for (size_t i = 0; i < MAX_PAGES; i++)
        if (pages[i].load(std::memory_order_relaxed) == page)
            return protects[i];
    return 0;
}

void guard(uint64_t page)
{
    DWORD base = protect_of(page), old = 0;
    if (base)
        VirtualProtect(reinterpret_cast<void *>(page), PAGE, base | PAGE_GUARD, &old);
}

bool raced(uint64_t page, uint64_t rip)
{
    if (!ours(page) && !retired_page(page))
        return false;
    MEMORY_BASIC_INFORMATION m;
    if (!VirtualQuery(reinterpret_cast<void *>(page), &m, sizeof m) || m.State != MEM_COMMIT || (m.Protect & PAGE_NOACCESS))
        return false;
    uint64_t now = GetTickCount64();
    if (rip != retry_rip || now - retry_tick > RETRY_RESET_MS)
        retries = 0;
    retry_rip = rip, retry_tick = now;
    return ++retries <= RETRY_LIMIT;
}

LONG CALLBACK handler(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    uint32_t tid = GetCurrentThreadId();
    if (r->ExceptionCode == STATUS_GUARD_PAGE_VIOLATION && r->NumberParameters >= 2) {
        uint64_t address = r->ExceptionInformation[1];
        uint64_t page = address & ~(PAGE - 1);
        if (!ours(page))
            return retired_page(page) ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
        traps.fetch_add(1, std::memory_order_relaxed);
        fc::Hit h = fc::match(bases, spec, address);
        if (h.hit)
            table.note(fc::pack(e->ContextRecord->Rip, h.offset, h.watch), fc::kind_of(r->ExceptionInformation[0]));
        for (size_t i = 0; i < THREAD_SLOTS; i++) {
            uint32_t expected = 0;
            if (pending[i].tid.load(std::memory_order_relaxed) == tid ||
                pending[i].tid.compare_exchange_strong(expected, tid, std::memory_order_acq_rel)) {
                pending[i].page.store(page, std::memory_order_release);
                e->ContextRecord->EFlags |= TRAP_FLAG;
                break;
            }
        }
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION && r->NumberParameters >= 2) {
        uint64_t page = r->ExceptionInformation[1] & ~(PAGE - 1);
        return raced(page, e->ContextRecord->Rip) ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
    }
    if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) {
        for (size_t i = 0; i < THREAD_SLOTS; i++) {
            if (pending[i].tid.load(std::memory_order_acquire) != tid)
                continue;
            uint64_t page = pending[i].page.exchange(0, std::memory_order_acq_rel);
            pending[i].tid.store(0, std::memory_order_release);
            if (!page)
                return EXCEPTION_CONTINUE_SEARCH;
            e->ContextRecord->EFlags &= ~TRAP_FLAG;
            if (GetTickCount64() < window_end.load(std::memory_order_relaxed))
                guard(page);
            return EXCEPTION_CONTINUE_EXECUTION;
        }
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

void unguard(const std::atomic<uint64_t> *list, const DWORD *protect)
{
    for (size_t i = 0; i < MAX_PAGES; i++) {
        uint64_t page = list[i].load(std::memory_order_relaxed);
        DWORD old = 0;
        if (page)
            VirtualProtect(reinterpret_cast<void *>(page), PAGE, protect[i], &old);
    }
}

bool read_pointer(uint64_t at, uint64_t &out)
{
    MEMORY_BASIC_INFORMATION m;
    if (!VirtualQuery(reinterpret_cast<void *>(at), &m, sizeof m) || m.State != MEM_COMMIT ||
        (m.Protect & (PAGE_GUARD | PAGE_NOACCESS)))
        return false;
    std::memcpy(&out, reinterpret_cast<const void *>(at), sizeof out);
    return true;
}

void retarget()
{
    unguard(retired, retired_protects);
    bool changed = false;
    uint64_t next[fc::MAX_WATCHES] = {};
    for (size_t i = 0; i < spec.count; i++) {
        const fc::Watch &w = spec.watches[i];
        uint64_t b = w.at;
        if (w.key[0])
            b = board.find(w.key);
        else if (w.deref && !read_pointer(w.at, b))
            b = 0;
        next[i] = b;
        if (b != bases[i].load())
            changed = true;
    }
    if (!changed)
        return;
    window_end.store(0);
    for (size_t i = 0; i < MAX_PAGES; i++) {
        retired_protects[i] = protects[i];
        retired[i].store(pages[i].load());
    }
    unguard(pages, protects);
    for (size_t i = 0; i < MAX_PAGES; i++)
        pages[i].store(0);
    page_count = 0;
    for (size_t i = 0; i < spec.count; i++) {
        uint64_t old = bases[i].exchange(next[i]);
        if (old != next[i])
            swofty::log("[census] %s: base 0x%llx (was 0x%llx)", spec.watches[i].name, (unsigned long long)next[i],
                        (unsigned long long)old);
        if (!next[i])
            continue;
        uint64_t first = (next[i] + spec.watches[i].lo) & ~(PAGE - 1);
        uint64_t last = (next[i] + spec.watches[i].hi - 1) & ~(PAGE - 1);
        for (uint64_t page = first; page <= last && page_count < MAX_PAGES; page += PAGE) {
            if (ours(page))
                continue;
            MEMORY_BASIC_INFORMATION m;
            if (!VirtualQuery(reinterpret_cast<void *>(page), &m, sizeof m) || m.State != MEM_COMMIT ||
                (m.Protect & (PAGE_GUARD | PAGE_NOACCESS)))
                continue;
            protects[page_count] = m.Protect;
            pages[page_count].store(page);
            page_count++;
        }
    }
}

void log_one(uint64_t key, uint8_t kind, uint32_t hits)
{
    uint64_t rip = fc::key_rip(key);
    DWORD flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    HMODULE module = nullptr;
    char path[MAX_PATH] = "?";
    if (GetModuleHandleExA(flags, reinterpret_cast<LPCSTR>(rip), &module))
        GetModuleFileNameA(module, path, sizeof path);
    const char *slash = std::strrchr(path, '\\');
    const char *name = slash ? slash + 1 : path;
    unsigned long long at = rip, rva = rip - reinterpret_cast<uint64_t>(module);
    const char *watch = spec.watches[fc::key_watch(key)].name;
    unsigned offset = fc::key_offset(key);
    const char *what = fc::kind_text(kind);
    swofty::log("[census] %s +0x%x %s at 0x%llx (%s+0x%llx), %u hits so far", watch, offset, what, at, name, rva, hits);
}

void log_new() { table.each_new(log_one); }

void log_summary()
{
    unsigned long long trapped = traps.load(), dropped = table.dropped(), unpublished = board.dropped();
    swofty::log("[census] %zu sites, %llu traps, %llu not kept, %llu publishes past the key limit", table.size(), trapped,
                dropped, unpublished);
}

DWORD WINAPI watcher(LPVOID)
{
    uint64_t next_summary = GetTickCount64() + 30000;
    for (;;) {
        retarget();
        window_end.store(GetTickCount64() + window_ms);
        for (size_t i = 0; i < page_count; i++)
            guard(pages[i].load());
        Sleep(period_ms);
        log_new();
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

void field_census_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    char text[512] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_FIELD_CENSUS", text, sizeof text);
    if (!n)
        return;
    char error[128] = {};
    if (n >= sizeof text || !fc::parse(text, spec, error, sizeof error)) {
        swofty::log("[census] off: SWOFTY_FIELD_CENSUS: %s", n >= sizeof text ? "longer than 511 characters" : error);
        return;
    }
    period_ms = env_ms("SWOFTY_FIELD_CENSUS_PERIOD_MS", period_ms);
    window_ms = env_ms("SWOFTY_FIELD_CENSUS_WINDOW_MS", window_ms);
    if (!AddVectoredExceptionHandler(1, handler)) {
        swofty::log("[census] off: AddVectoredExceptionHandler failed (%lu)", GetLastError());
        return;
    }
    HANDLE t = CreateThread(nullptr, 64 << 10, watcher, nullptr, 0, nullptr);
    if (!t) {
        swofty::log("[census] off: CreateThread failed (%lu)", GetLastError());
        return;
    }
    CloseHandle(t);
    for (size_t i = 0; i < spec.count; i++) {
        const fc::Watch &w = spec.watches[i];
        const char *star = w.deref ? "*" : "";
        unsigned long long at = w.at;
        if (w.key[0])
            swofty::log("[census] watching %s: @%s + [0x%x, 0x%x)", w.name, w.key, w.lo, w.hi);
        else
            swofty::log("[census] watching %s: %s0x%llx + [0x%x, 0x%x)", w.name, star, at, w.lo, w.hi);
    }
    swofty::log("[census] armed every %lu ms for %lu ms", period_ms, window_ms);
}

}

namespace runtime::field_census {

void publish(const char *key, const void *object) { board.publish(key, reinterpret_cast<uint64_t>(object)); }

bool requested()
{
    static std::atomic<int> state{-1};
    int s = state.load(std::memory_order_relaxed);
    if (s < 0) {
        char v[2] = {};
        s = GetEnvironmentVariableA("SWOFTY_FIELD_CENSUS", v, sizeof v) ? 1 : 0;
        state.store(s, std::memory_order_relaxed);
    }
    return s == 1;
}

}
