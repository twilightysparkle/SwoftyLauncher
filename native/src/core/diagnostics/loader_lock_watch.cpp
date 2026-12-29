#include "core/diagnostics/loader_lock_watch.hpp"
#include "core/diagnostics/loader_lock_watch_logic.hpp"
#include "core/diagnostics/crash/capture.hpp"
#include "core/diagnostics/crash/exit_logic.hpp"
#include "core/diagnostics/crash/process.hpp"
#include "core/diagnostics/crash/stall_report.hpp"
#include "core/runtime/pages.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstdio>
#include <cstring>

// The loader lock watch's thread. Once it runs, nothing here may ask the loader for anything (GetModuleHandle,
// LoadLibrary, GetProcAddress, a new thread, a DLL that loads on first use): the thread it reports holds that lock for
// good. Module names come from the PEB's list, system functions from what the crash code looked up at attach.

namespace {

namespace ll = runtime::loader_lock;

// A report refused because another one is being written is asked for again while the thread keeps the lock.
constexpr uint64_t kRetryMs = 2000;
constexpr int kTries = 30;

constinit const std::atomic<bool> *started_flag{};
constinit std::atomic<unsigned long> watch_thread{0};

bool copy_from(uintptr_t a, void *out, size_t n)
{
    if (!runtime::pages::readable_now(a, n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(a), n);
    return true;
}

uintptr_t peb() { return *reinterpret_cast<const uintptr_t *>(reinterpret_cast<uintptr_t>(NtCurrentTeb()) + 0x60); }

// The number of loaded modules. With an address, name gets "module+0xoffset" of the module holding it.
uint32_t walk_modules(uintptr_t address, char *name, size_t cap)
{
    constexpr uint32_t kMost = 2048;
    uintptr_t ldr = 0, e = 0;
    if (!copy_from(peb() + 0x18, &ldr, sizeof ldr) || !ldr || !copy_from(ldr + 0x10, &e, sizeof e))
        return 0;
    const uintptr_t head = ldr + 0x10;
    uint32_t n = 0;
    for (; e && e != head && n < kMost; n++) {
        uintptr_t base = 0, chars = 0, next = 0;
        uint32_t size = 0;
        uint16_t len = 0;
        if (!copy_from(e + 0x30, &base, sizeof base) || !copy_from(e + 0x40, &size, sizeof size) ||
            !copy_from(e, &next, sizeof next))
            break;
        if (name && address >= base && address - base < size && copy_from(e + 0x58, &len, sizeof len) &&
            copy_from(e + 0x60, &chars, sizeof chars) && len && runtime::pages::readable_now(chars, len)) {
            char module[96];
            int k = WideCharToMultiByte(CP_UTF8, 0, reinterpret_cast<const wchar_t *>(chars), len / 2, module,
                                        int(sizeof module - 1), nullptr, nullptr);
            module[k > 0 ? k : 0] = 0;
            std::snprintf(name, cap, "%s+0x%llx", module, static_cast<unsigned long long>(address - base));
        }
        e = next;
    }
    return n;
}

bool cpu_time(HANDLE thread, uint64_t &ms)
{
    FILETIME created, exited, kernel, user;
    if (!thread || !GetThreadTimes(thread, &created, &exited, &kernel, &user))
        return false;
    ms = (((uint64_t(kernel.dwHighDateTime) << 32) | kernel.dwLowDateTime) +
          ((uint64_t(user.dwHighDateTime) << 32) | user.dwLowDateTime)) /
         10000;
    return true;
}

void start_place(HANDLE thread, char *out, size_t cap)
{
    // ThreadQuerySetWin32StartAddress
    constexpr int kStartAddress = 9;
    uintptr_t at = 0;
    if (!thread || !crash::process.query_thread ||
        crash::process.query_thread(thread, kStartAddress, &at, sizeof at, nullptr) < 0 || !at) {
        std::snprintf(out, cap, "an address that could not be read");
        return;
    }
    std::snprintf(out, cap, "0x%llx (no module)", static_cast<unsigned long long>(at));
    walk_modules(at, out, cap);
}

bool quiet()
{
    exit_logic::Exit e{};
    e.now_ms = GetTickCount64();
    e.close_ms = crash::capture.close_ms;
    return IsDebuggerPresent() != FALSE || exit_logic::window_closing(e);
}

DWORD WINAPI loop(void *)
{
    watch_thread.store(GetCurrentThreadId());
    static ll::Watch watch;
    static char why[512], state[512], place[160];
    int pending = 0, tries = 0; // the report still to be written, by its index
    uint64_t retry_at = 0;
    for (;;) {
        Sleep(DWORD(ll::kPollMs));
        ll::Look l;
        long recursion = 0;
        l.owner = runtime::loader_lock_owner(recursion);
        l.now = GetTickCount64();
        l.started = started_flag->load(std::memory_order_relaxed);
        l.quiet = quiet();
        HANDLE owner = l.owner ? OpenThread(THREAD_QUERY_INFORMATION, FALSE, l.owner) : nullptr;
        l.cpu_read = cpu_time(owner, l.cpu_ms);
        if (l.owner && watch.held_ms(l.now) >= ll::kCountAfterMs)
            l.modules = walk_modules(0, nullptr, 0);
        ll::Due d = watch.poll(l);
        if (d.released) {
            pending = 0;
            swofty::log("[stall] loader lock: thread %lu let it go after %.1f s", (unsigned long)d.owner,
                        double(d.held_ms) / 1000);
        }
        if (d.report) {
            start_place(owner, place, sizeof place);
            std::snprintf(why, sizeof why, "the loader lock has been held by thread %lu for %.1f s without a break",
                          (unsigned long)d.owner, double(d.held_ms) / 1000);
            std::snprintf(state, sizeof state,
                          "loader lock: thread %lu, recursion %ld, started at %s, %llu ms of CPU while it held the lock\n",
                          (unsigned long)d.owner, recursion, place, (unsigned long long)d.cpu_ms);
            // Said before the report, which can still stop on a lock the holder has.
            swofty::log("[stall] %s", why);
            swofty::log("[stall] %.*s", int(std::strcspn(state, "\n")), state);
            pending = d.index;
            tries = 0;
            retry_at = l.now;
        }
        if (pending && !l.quiet && l.now >= retry_at) {
            retry_at = l.now + kRetryMs;
            if (runtime::stall_report(pending, ll::kMaxReports, why, state))
                pending = 0;
            else if (++tries >= kTries) {
                swofty::log("[stall] loader lock: no report, %d tries were refused", tries);
                pending = 0;
            } else if (tries == 1)
                swofty::log("[stall] loader lock: the report was refused, trying again");
        }
        if (owner)
            CloseHandle(owner);
    }
}

}

namespace runtime {

unsigned long loader_lock_owner(long &recursion)
{
    recursion = 0;
    uintptr_t at = 0;
    RTL_CRITICAL_SECTION cs{};
    if (!copy_from(peb() + 0x110, &at, sizeof at) || !at || !copy_from(at, &cs, sizeof cs))
        return 0;
    recursion = cs.RecursionCount;
    return static_cast<unsigned long>(reinterpret_cast<uintptr_t>(cs.OwningThread));
}

unsigned long loader_lock_watch_thread() { return watch_thread.load(); }

void loader_lock_watch_start(const std::atomic<bool> &started)
{
    char v[4] = {};
    if (GetEnvironmentVariableA("SWOFTY_LOADER_LOCK_WATCH", v, sizeof v) == 1 && v[0] == '0') {
        swofty::log("[stall] loader lock watch off (SWOFTY_LOADER_LOCK_WATCH=0)");
        return;
    }
    started_flag = &started;
    HANDLE t = CreateThread(nullptr, 256 << 10, loop, nullptr, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (!t) {
        swofty::log("[stall] loader lock watch not started: CreateThread failed (error %lu)", GetLastError());
        return;
    }
    CloseHandle(t);
    swofty::log("[stall] loader lock watch armed: a report when one thread holds the lock for %llu s after the main menu "
                "(%llu s before it); at most %d per process",
                (unsigned long long)(ll::kHeldMs / 1000), (unsigned long long)(ll::kStartHeldMs / 1000), ll::kMaxReports);
}

}
