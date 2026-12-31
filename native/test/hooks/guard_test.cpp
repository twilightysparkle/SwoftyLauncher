// Wine test for the 1.6 handler guard (src/core/hooks/guard.cpp) built the way native/build.sh builds it:
// zig c++ -target x86_64-windows-gnu -fms-extensions. The host hooks test swaps in a C++ try/catch
// Platform, so nothing else runs the real __try/__except frames. Each case runs in its own process
// (guard_test.exe <case>) because a failing case takes the process down. Cases: a clean handler; an access violation
// with no C++ locals; an access violation in a handler that has C++ locals to destroy (every SDK handler does:
// std::function and swofty::events::Context); a libc++ throw with and without locals; an MSVC-code exception; an SDK-
// shaped after handler (std::function + a Context-like local) that faults; blamed_call letting the fault reach an
// outer frame; a copy that expects its fault, at every size the live state copies; which faults a copy takes, and the
// unwind data of its routine; a physics update of the session freeze watch
// (src/core/diagnostics/session_freeze_step.cpp) that returns, faults or throws and still counts as ended; a Present
// (src/core/render/d3d12/window_wait_leave.cpp) that returns, faults or throws and is not followed any longer.
#include <windows.h>

#include <cstdio>
#include <cstring>
#include <functional>
#include <optional>
#include <stdexcept>
#include <string>
#include <vector>

#include <swofty/hooks.hpp>
#include <swofty/services.hpp>

#include "core/diagnostics/session_freeze.hpp"
#include "core/hooks/guard.hpp"
#include "core/render/d3d12/window_wait_leave.hpp"
#include "core/render/d3d12/window_wait_logic.hpp"

using namespace swofty_core::hooks::guard;

namespace sf = runtime::session_freeze;

constinit sf::Beats sf::beats{};

static void say(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    fflush(stdout);
}

static int fine(void *, SwoftyHookCall *) { return 5; }

static int av_plain(void *, SwoftyHookCall *)
{
    volatile int *p = nullptr;
    *p = 1;
    return 7;
}

__attribute__((noinline)) static void poke(size_t n)
{
    volatile size_t *p = nullptr;
    *p = n;
}

static int av_locals(void *, SwoftyHookCall *)
{
    std::string s(64, 'x');
    std::vector<int> v(16, 1);
    poke(s.size() + v.size());
    return 7;
}

static int throw_plain(void *, SwoftyHookCall *) { throw 42; }

static int throw_locals(void *, SwoftyHookCall *)
{
    return swofty::detail::guarded_entry([] {
        std::string s(64, 'x');
        std::vector<int> v(16, 1);
        if (s.size() + v.size())
            throw std::runtime_error("stoi");
        return 7;
    });
}

static int msvc_code(void *, SwoftyHookCall *)
{
    RaiseException(MSVC_CXX, 0, 0, nullptr);
    return 7;
}

struct FakeContext {
    explicit FakeContext(const void *h) : handle(h) {}
    const void *handle;
    std::optional<std::string> content;
    std::optional<std::vector<std::string>> participants;
};

struct Payload {
    uint32_t size, payload_version;
    int value;
};

static int sdk_after_entry(void *user, SwoftyHookCall *call)
{
    (*static_cast<std::function<void(const Payload &, const FakeContext &)> *>(user))(
        *static_cast<const Payload *>(call->payload), FakeContext(call->context));
    return 0;
}

static int raised, reported;

static LONG CALLBACK like_the_crash_handler(EXCEPTION_POINTERS *e)
{
    raised++;
    reported += !expected_fault(*e->ExceptionRecord);
    return EXCEPTION_CONTINUE_SEARCH;
}

static bool copy_fault()
{
    auto page = static_cast<char *>(VirtualAlloc(nullptr, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    if (!page)
        return false;
    page[0] = 5;
    char out[64]{};
    void *handler = AddVectoredExceptionHandler(1, like_the_crash_handler);
    bool ok = copy_expecting_fault(out, page, sizeof out) && out[0] == 5 && !raised;
    DWORD was;
    VirtualProtect(page, 0x1000, PAGE_READWRITE | PAGE_GUARD, &was);
    ok = !copy_expecting_fault(out, page, sizeof out) && raised == 1 && !reported && ok;
    VirtualFree(page, 0, MEM_RELEASE);
    ok = !copy_expecting_fault(out, page, sizeof out) && raised == 2 && !reported && ok;
    ok = !copy_memory(out, page, sizeof out) && raised == 3 && reported == 1 && ok;
    RemoveVectoredExceptionHandler(handler);
    printf("      %d fault(s) raised, %d to report\n", raised, reported);
    return ok && !expected_fault(EXCEPTION_ACCESS_VIOLATION);
}

// Every size live_copy.hpp copies at once (COPY_STEP), read from a page that is gone and across the end of the last one
// that is there: the fault has to be caught wherever in the copy it comes.
static bool copy_fault_sizes()
{
    auto page = static_cast<char *>(VirtualAlloc(nullptr, 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    if (!page || !VirtualFree(page + 0x1000, 0x1000, MEM_DECOMMIT))
        return false;
    raised = reported = 0;
    void *handler = AddVectoredExceptionHandler(1, like_the_crash_handler);
    char out[64];
    int caught = 0, tried = 0;
    for (size_t n = 1; n <= sizeof out; n++)
        for (size_t there = 0; there < n; there++) {
            tried++;
            caught += !copy_expecting_fault(out, page + 0x1000 - there, n);
        }
    bool whole = copy_expecting_fault(out, page + 0x1000 - sizeof out, sizeof out);
    RemoveVectoredExceptionHandler(handler);
    VirtualFree(page, 0, MEM_RELEASE);
    printf("      %d of %d copies caught, %d fault(s) raised, %d to report\n", caught, tried, raised, reported);
    return whole && caught == tried && raised == tried && !reported;
}

// A copy routine that raises the fault the case asks for, in place of one the memory makes.
static struct {
    DWORD code;
    ULONG_PTR access, at;
    bool again;
} inject;

static void raise_injected()
{
    ULONG_PTR info[2] = {inject.access, inject.at};
    RaiseException(inject.code, 0, 2, info);
}

// Faults, and with again set faults once more while the first is being recovered from.
static void faulting_copy(void *, const void *, size_t)
{
    __try {
        raise_injected();
    } __finally {
        if (inject.again) {
            inject.again = false;
            raise_injected();
        }
    }
}

enum Ending { returned_false, returned_true, went_on };

static Ending faulted_copy(bool (*copy)(void *, const void *, size_t), void *out, const void *from, size_t n)
{
    raised = reported = 0;
    __try {
        return copy(out, from, n) ? returned_true : returned_false;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return went_on;
    }
}

static bool ends(const char *what, Ending want, int faults, int to_report, bool (*copy)(void *, const void *, size_t), DWORD code,
                 ULONG_PTR access, uintptr_t at, uintptr_t out, uintptr_t from, size_t n, bool again = false)
{
    inject = {code, access, at, again};
    Ending got = faulted_copy(copy, reinterpret_cast<void *>(out), reinterpret_cast<const void *>(from), n);
    bool ok = got == want && raised == faults && reported == to_report && !expected_fault(EXCEPTION_ACCESS_VIOLATION);
    if (!ok)
        printf("      %s: ended %d, %d fault(s) raised, %d to report\n", what, got, raised, reported);
    return ok;
}

static bool copy_fault_ranges()
{
    constexpr DWORD AV = EXCEPTION_ACCESS_VIOLATION, INPAGE = EXCEPTION_IN_PAGE_ERROR;
    constexpr uintptr_t DST = 0x20000, SRC = 0x10000, WILD = 0xdead000000000000ull, NOWHERE = UINTPTR_MAX;
    auto quiet = copy_expecting_fault;
    auto plain = copy_memory;
    void *handler = AddVectoredExceptionHandler(1, like_the_crash_handler);
    CopyFn *real = swap_copy_routine(faulting_copy);
    bool ok = ends("first byte read", returned_false, 1, 0, quiet, AV, 0, SRC, DST, SRC, 64);
    ok &= ends("last byte read", returned_false, 1, 0, quiet, AV, 0, SRC + 63, DST, SRC, 64);
    ok &= ends("write in the destination", returned_false, 1, 0, quiet, AV, 1, DST + 8, DST, SRC, 64);
    ok &= ends("one past the source", went_on, 1, 1, quiet, AV, 0, SRC + 64, DST, SRC, 64);
    ok &= ends("before the source", went_on, 1, 1, quiet, AV, 0, SRC - 1, DST, SRC, 64);
    ok &= ends("write in the source", went_on, 1, 1, quiet, AV, 1, SRC, DST, SRC, 64);
    ok &= ends("zero length", went_on, 1, 1, quiet, AV, 0, SRC, DST, SRC, 0);
    ok &= ends("range that wraps", returned_false, 1, 0, quiet, AV, 0, 3, DST, UINTPTR_MAX - 7, 16);
    ok &= ends("no address, wild source", returned_false, 1, 0, quiet, AV, 0, NOWHERE, DST, WILD, 8);
    ok &= ends("no address, good source", went_on, 1, 1, quiet, AV, 0, NOWHERE, DST, SRC, 8);
    ok &= ends("read from -1", returned_false, 1, 0, quiet, AV, 0, NOWHERE, DST, NOWHERE, 8);
    ok &= ends("wild destination", returned_false, 1, 0, quiet, AV, 0, NOWHERE, WILD, SRC, 8);
    ok &= ends("execute in the source", went_on, 1, 1, quiet, AV, 8, SRC, DST, SRC, 64);
    ok &= ends("in-page error", returned_false, 1, 0, quiet, INPAGE, 0, SRC + 5, DST, SRC, 64);
    ok &= ends("in-page error elsewhere", went_on, 1, 1, quiet, INPAGE, 0, 5, DST, SRC, 64);
    ok &= ends("second fault", went_on, 2, 1, quiet, AV, 0, SRC, DST, SRC, 64, true);
    ok &= ends("second in-page error", went_on, 2, 1, quiet, INPAGE, 0, SRC, DST, SRC, 64, true);
    ok &= ends("the next copy", returned_false, 1, 0, quiet, AV, 0, SRC, DST, SRC, 64);
    ok &= ends("plain copy, inside", returned_false, 1, 1, plain, AV, 0, SRC, DST, SRC, 64);
    ok &= ends("plain copy, outside", went_on, 1, 1, plain, AV, 0, SRC + 64, DST, SRC, 64);
    ok &= ends("plain copy, second fault", went_on, 2, 2, plain, AV, 0, SRC, DST, SRC, 64, true);
    ok &= ends("plain copy, in-page error", went_on, 1, 1, plain, INPAGE, 0, SRC, DST, SRC, 64);
    swap_copy_routine(real);
    RemoveVectoredExceptionHandler(handler);
    return ok;
}

static ULONG_PTR seen_access, seen_at;

static LONG CALLBACK note_fault(EXCEPTION_POINTERS *e)
{
    seen_access = e->ExceptionRecord->ExceptionInformation[0];
    seen_at = e->ExceptionRecord->ExceptionInformation[1];
    return like_the_crash_handler(e);
}

// Faults the processor raises, with the address and access Windows names for each: every one is the copy's own.
static bool copy_fault_real()
{
    constexpr uintptr_t WILD = 0xdead000000000000ull, KERNEL = 0xffff800000000000ull, TOP = 0x00007ffffffffff8ull;
    static char good[64];
    const uintptr_t fine = reinterpret_cast<uintptr_t>(good);
    const struct {
        const char *what;
        uintptr_t out, from;
    } cases[] = {
        {"read null", fine, 0},           {"write null", 0, fine},
        {"read -1", fine, UINTPTR_MAX},   {"write -1", UINTPTR_MAX, fine},
        {"read wild", fine, WILD},        {"write wild", WILD, fine},
        {"read kernel", fine, KERNEL},    {"write kernel", KERNEL, fine},
        {"read past the top", fine, TOP}, {"write past the top", TOP, fine},
    };
    void *handler = AddVectoredExceptionHandler(1, note_fault);
    bool ok = true;
    for (const auto &c : cases)
        for (auto copy : {copy_expecting_fault, copy_memory}) {
            bool quiet = copy == copy_expecting_fault;
            seen_access = seen_at = 0;
            Ending got = faulted_copy(copy, reinterpret_cast<void *>(c.out), reinterpret_cast<const void *>(c.from), 16);
            printf("      %s, %s: access %llu at %llx\n", c.what, quiet ? "expecting" : "plain", (unsigned long long)seen_access,
                   (unsigned long long)seen_at);
            if (got != returned_false || raised != 1 || reported != !quiet) {
                printf("      ended %d, %d fault(s) raised, %d to report\n", got, raised, reported);
                ok = false;
            }
        }
    RemoveVectoredExceptionHandler(handler);
    return ok;
}

// Without an entry the unwinder takes the routine for a leaf and works out the frame of the __try above it wrongly.
static bool copy_has_unwind_data()
{
    CopyFn *routine = swap_copy_routine(nullptr);
    swap_copy_routine(routine);
    DWORD64 base = 0;
    PRUNTIME_FUNCTION entry = RtlLookupFunctionEntry(DWORD64(reinterpret_cast<uintptr_t>(routine)), &base, nullptr);
    return entry && base + entry->BeginAddress == DWORD64(reinterpret_cast<uintptr_t>(routine));
}

static int blamed;

struct ServiceTable {
    static constexpr const char *name = "t.service";
    static constexpr uint32_t version = 1;
    uint32_t size;
};

static std::string blamed_what;

static void blame(const void *, unsigned long, uintptr_t, const char *what)
{
    blamed++;
    blamed_what = what ? what : "";
}

static int outer(SwoftyHookFn fn)
{
    __try {
        SwoftyHookCall c{sizeof c, 0, "t.point", nullptr, 0, nullptr};
        blamed_call(fn, nullptr, &c, blame, nullptr);
        return 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 1;
    }
}

static uint32_t inside_during;

static void step_fine(void *) { inside_during = sf::beats.inside.load(); }

static void step_av(void *)
{
    inside_during = sf::beats.inside.load();
    poke(1);
}

static void step_throw(void *)
{
    inside_during = sf::beats.inside.load();
    throw 42;
}

static bool step_escapes(void (*update)(void *))
{
    __try {
        sf::step(update, nullptr);
        return false;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return true;
    }
}

static bool step_ends(void (*update)(void *), bool escapes)
{
    bool escaped = step_escapes(update);
    printf("      escaped %d, inside %u during and %u after, %llu finished\n", escaped, inside_during, sf::beats.inside.load(),
           (unsigned long long)sf::beats.steps.load());
    return escaped == escapes && inside_during == 1 && sf::beats.inside.load() == 0 && sf::beats.steps.load() == 1;
}

struct Leaving {
    render::window_wait::Presents presents;
    int depth = 0, slot = -1;
    uint32_t during = 0;

    bool followed() const
    {
        uint64_t ms;
        return presents.inside(1, 1000, ms);
    }
};

static bool leave_escapes(Leaving &l, void (*present)(void *))
{
    l.depth++;
    l.slot = l.presents.enter(1, 1000);
    auto work = [&] {
        l.during += l.followed();
        present(nullptr);
    };
    auto left = [&] {
        l.presents.leave(l.slot);
        l.depth--;
    };
    __try {
        render::window_wait::run_then(work, left);
        return false;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return true;
    }
}

// More times than there are slots, so one that is not given back shows.
static bool leave_ends(void (*present)(void *), bool escapes)
{
    static Leaving l;
    for (int i = 0; i < 8; i++) {
        bool escaped = leave_escapes(l, present);
        if (escaped != escapes || l.followed() || l.depth || l.during != uint32_t(i) + 1) {
            printf("      call %d: escaped %d, followed %d, depth %d, followed during %u\n", i, escaped, l.followed(), l.depth,
                   l.during);
            return false;
        }
    }
    return true;
}

static bool isolated(SwoftyHookFn fn, void *user, unsigned long want, const char *what = nullptr)
{
    Payload pl{sizeof pl, 1, 3};
    SwoftyHookCall c{sizeof c, 2, "t.point", &pl, 0, nullptr};
    Seen s{0, 0, {}};
    int r = isolated_call(fn, user, &c, &s);
    printf("      returned %d, seen code 0x%08lx, what '%s'\n", r, s.code, s.what);
    if (what && strcmp(s.what, what))
        return false;
    bool caught = false;
    try {
        throw std::runtime_error("after");
    } catch (const std::exception &) {
        caught = true;
    }
    return r == 0 && s.code == want && caught;
}

int main(int argc, char **argv)
{
    const char *k = argc > 1 ? argv[1] : "";
    bool ok = false;
    if (!strcmp(k, "fine")) {
        SwoftyHookCall c{sizeof c, 2, "t.point", nullptr, 0, nullptr};
        Seen s{0, 0, {}};
        ok = isolated_call(fine, nullptr, &c, &s) == 5 && !s.code;
        say(ok, "fine: a clean handler's result passes through");
    } else if (!strcmp(k, "av_plain")) {
        ok = isolated(av_plain, nullptr, EXCEPTION_ACCESS_VIOLATION);
        say(ok, "av_plain: an access violation with no C++ locals is isolated");
    } else if (!strcmp(k, "av_locals")) {
        ok = isolated(av_locals, nullptr, EXCEPTION_ACCESS_VIOLATION);
        say(ok, "av_locals: an access violation in a handler with C++ locals is isolated");
    } else if (!strcmp(k, "throw_plain")) {
        ok = isolated(throw_plain, nullptr, GCC_CXX);
        say(ok, "throw_plain: a libc++ throw with no locals is isolated");
    } else if (!strcmp(k, "throw_locals")) {
        ok = isolated(throw_locals, nullptr, HANDLER_THREW, "stoi");
        say(ok, "throw_locals: a libc++ throw from a handler with C++ locals, through the SDK's guarded entry, is isolated");
    } else if (!strcmp(k, "msvc_code")) {
        ok = isolated(msvc_code, nullptr, MSVC_CXX);
        say(ok, "msvc_code: an MSVC C++ exception code is isolated");
    } else if (!strcmp(k, "sdk_av")) {
        auto *fn = new std::function<void(const Payload &, const FakeContext &)>(
            [](const Payload &p, const FakeContext &) { poke(size_t(p.value)); });
        ok = isolated(sdk_after_entry, fn, EXCEPTION_ACCESS_VIOLATION);
        say(ok, "sdk_av: an SDK-shaped after handler (std::function + Context) that faults is isolated");
    } else if (!strcmp(k, "sdk_throw")) {
        auto *fn = new std::function<void(const Payload &, const swofty::hooks::Outcome &)>(
            [](const Payload &, const swofty::hooks::Outcome &) {
                std::string local(64, 'y');
                throw std::runtime_error("handler fault");
            });
        ok = isolated(&swofty::hooks::detail::after_entry<Payload>, fn, HANDLER_THREW, "handler fault");
        say(ok, "sdk_throw: an SDK after handler (hooks::after) that throws is isolated and its what() reaches the core");
    } else if (!strcmp(k, "sdk_service_throw")) {
        static const ServiceTable table{sizeof(ServiceTable)};
        auto *fn = new std::function<void(const ServiceTable &)>([](const ServiceTable &) { throw std::out_of_range("at"); });
        Seen s{0, 0, {}};
        bool done = isolated_service(&swofty::services::detail::when_entry<ServiceTable>, fn, &table, sizeof table, 1, &s);
        printf("      returned %d, seen code 0x%08lx, what '%s'\n", done, s.code, s.what);
        ok = !done && s.code == HANDLER_THREW && !strcmp(s.what, "at");
        say(ok, "sdk_service_throw: a services::when callback that throws is isolated");
    } else if (!strcmp(k, "sdk_blamed")) {
        auto *fn = new std::function<bool(Payload &)>([](Payload &) -> bool { throw std::runtime_error("replace fault"); });
        blamed = 0;
        int r = 0;
        __try {
            Payload pl{sizeof pl, 1, 3};
            SwoftyHookCall c{sizeof c, 1, "t.point", &pl, 0, nullptr};
            blamed_call(&swofty::hooks::detail::replace_entry<Payload>, fn, &c, blame, nullptr);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            r = 1;
        }
        ok = r == 1 && blamed == 1 && blamed_what == "replace fault";
        say(ok, "sdk_blamed: a throwing SDK replace handler is named (with what()) and takes the crash path");
    } else if (!strcmp(k, "blamed")) {
        blamed = 0;
        ok = outer(av_plain) == 1 && blamed == 1;
        blamed = 0;
        ok = ok && outer(fine) == 0 && blamed == 0;
        say(ok, "blamed: blamed_call names the handler and lets the fault reach the outer frame");
    } else if (!strcmp(k, "copy_fault")) {
        ok = copy_fault();
        say(ok, "copy_fault: a copy that expects a fault returns false on a guard page and a freed page, and only an ordinary "
                "copy's fault is reported");
    } else if (!strcmp(k, "copy_fault_sizes")) {
        ok = copy_fault_sizes();
        say(ok, "copy_fault_sizes: a copy of 1 to 64 bytes that runs into a lost page at any byte returns false");
    } else if (!strcmp(k, "copy_fault_ranges")) {
        ok = copy_fault_ranges();
        say(ok, "copy_fault_ranges: a copy takes one fault inside its own ranges; any other fault, or a second one, goes on "
                "to the crash handling");
    } else if (!strcmp(k, "copy_fault_real")) {
        ok = copy_fault_real();
        say(ok, "copy_fault_real: null, -1, wild and kernel pointers, read and written, are each the copy's own fault");
    } else if (!strcmp(k, "copy_unwind")) {
        ok = copy_has_unwind_data();
        say(ok, "copy_unwind: the copy routine has a .pdata entry");
    } else if (!strcmp(k, "step_fine")) {
        ok = step_ends(step_fine, false);
        say(ok, "step_fine: a physics update that returns is counted as ended");
    } else if (!strcmp(k, "step_av")) {
        ok = step_ends(step_av, true);
        say(ok, "step_av: a physics update that faults is counted as ended and the fault passes on");
    } else if (!strcmp(k, "step_throw")) {
        ok = step_ends(step_throw, true);
        say(ok, "step_throw: a physics update that throws is counted as ended and the exception passes on");
    } else if (!strcmp(k, "leave_fine")) {
        ok = leave_ends(step_fine, false);
        say(ok, "leave_fine: a Present that returns is over");
    } else if (!strcmp(k, "leave_av")) {
        ok = leave_ends(step_av, true);
        say(ok, "leave_av: a Present that faults is over and the fault passes on");
    } else if (!strcmp(k, "leave_throw")) {
        ok = leave_ends(step_throw, true);
        say(ok, "leave_throw: a Present that throws is over and the exception passes on");
    } else {
        printf("usage: guard_test.exe fine|av_plain|av_locals|throw_plain|throw_locals|msvc_code|sdk_av|sdk_throw|"
               "sdk_service_throw|sdk_blamed|blamed|copy_fault|copy_fault_sizes|copy_fault_ranges|copy_fault_real|copy_unwind|"
               "step_fine|step_av|"
               "step_throw|leave_fine|leave_av|"
               "leave_throw\n");
        return 2;
    }
    return ok ? 0 : 1;
}
