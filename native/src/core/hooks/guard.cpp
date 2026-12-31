#include <windows.h>

#include "core/hooks/guard.hpp"

namespace swofty_core::hooks::guard {

// A function of the core's own: it has unwind data, which the toolchain's memcpy does not, so the frame of the __try
// above it is worked out right when the copy faults. One instruction, not a loop the compiler would turn into memcpy.
// Exported so that tools/unwind_check.py finds it in the stripped DLL.
extern "C" __declspec(dllexport) __attribute__((noinline)) void SwoftyCoreGuardedCopy(void *out, const void *from, size_t n)
{
    asm volatile("rep movsb" : "+D"(out), "+S"(from), "+c"(n) : : "memory");
}

namespace {

// Called through a volatile pointer: the compiler takes a call it can see into for one that cannot fault and drops the
// __try around it.
CopyFn *volatile copy_bytes = SwoftyCoreGuardedCopy;

// The copy this thread is in. armed: its one fault has not been taken yet.
struct Copy {
    uintptr_t out, from;
    size_t n;
    bool quiet, armed;
};

thread_local Copy *volatile current;

bool canonical(uintptr_t a) { return uintptr_t(intptr_t(a << 16) >> 16) == a; }

bool within(uintptr_t at, uintptr_t start, size_t n) { return at - start < n; }

bool wild(uintptr_t start, size_t n) { return n && (!canonical(start) || !canonical(start + n - 1)); }

// A read in the copy's source or a write in its destination. Windows reports an access through a pointer that is not
// canonical as a read of -1, whichever side it was.
bool own_fault(const Copy &c, const EXCEPTION_RECORD &r)
{
    if (r.NumberParameters < 2 || r.ExceptionInformation[0] > 1)
        return false;
    uintptr_t at = r.ExceptionInformation[1];
    if (within(at, r.ExceptionInformation[0] ? c.out : c.from, c.n))
        return true;
    return at == UINTPTR_MAX && (wild(c.from, c.n) || wild(c.out, c.n));
}

// A second fault, from whatever recovering from the first one ran into, goes on to the crash handling.
int take(const EXCEPTION_RECORD &r, bool catches)
{
    Copy *c = current;
    if (!c || !c->armed || !catches || !own_fault(*c, r))
        return EXCEPTION_CONTINUE_SEARCH;
    c->armed = false;
    return EXCEPTION_EXECUTE_HANDLER;
}

bool copy_catching_read_faults(void *out, const void *from, size_t n)
{
    __try {
        copy_bytes(out, from, n);
        return true;
    } __except (take(*GetExceptionInformation()->ExceptionRecord, read_fault(GetExceptionCode()))) {
        return false;
    }
}

bool copy_catching_violations(void *out, const void *from, size_t n)
{
    __try {
        copy_bytes(out, from, n);
        return true;
    } __except (take(*GetExceptionInformation()->ExceptionRecord, GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION)) {
        return false;
    }
}

bool run_copy(bool (*copy)(void *, const void *, size_t), bool quiet, void *out, const void *from, size_t n)
{
    Copy mine{uintptr_t(out), uintptr_t(from), n, quiet, true};
    Copy *outer = current;
    current = &mine;
    bool ok = false;
    __try {
        ok = copy(out, from, n);
    } __finally {
        current = outer;
    }
    return ok;
}

void thrown_what(const EXCEPTION_RECORD *r, char *out, size_t cap)
{
    out[0] = 0;
    if (r->ExceptionCode != HANDLER_THREW || r->NumberParameters < 1 || !r->ExceptionInformation[0])
        return;
    auto text = reinterpret_cast<const char *>(r->ExceptionInformation[0]);
    if (IsBadReadPtr(text, 1))
        return;
    size_t i = 0;
    for (; i + 1 < cap && text[i]; i++)
        out[i] = text[i];
    out[i] = 0;
}

int isolate_filter(EXCEPTION_POINTERS *e, Seen *seen)
{
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (!recoverable(code))
        return EXCEPTION_CONTINUE_SEARCH;
    seen->code = code;
    seen->at = reinterpret_cast<uintptr_t>(e->ExceptionRecord->ExceptionAddress);
    thrown_what(e->ExceptionRecord, seen->what, sizeof seen->what);
    return EXCEPTION_EXECUTE_HANDLER;
}

int blame_filter(EXCEPTION_POINTERS *e, BlameFn blame, const void *ctx)
{
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (recoverable(code) && blame) {
        char what[160];
        thrown_what(e->ExceptionRecord, what, sizeof what);
        blame(ctx, code, reinterpret_cast<uintptr_t>(e->ExceptionRecord->ExceptionAddress), what);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

}

bool recoverable(unsigned long code)
{
    switch (code) {
    case EXCEPTION_ACCESS_VIOLATION:
    case EXCEPTION_ILLEGAL_INSTRUCTION:
    case EXCEPTION_INT_DIVIDE_BY_ZERO:
    case EXCEPTION_INT_OVERFLOW:
    case EXCEPTION_PRIV_INSTRUCTION:
    case EXCEPTION_IN_PAGE_ERROR:
    case EXCEPTION_ARRAY_BOUNDS_EXCEEDED:
    case EXCEPTION_DATATYPE_MISALIGNMENT:
    case EXCEPTION_FLT_DIVIDE_BY_ZERO:
    case EXCEPTION_FLT_INVALID_OPERATION:
    case MSVC_CXX:
    case GCC_CXX:
    case HANDLER_THREW:
        return true;
    default:
        return false;
    }
}

int isolated_call(SwoftyHookFn fn, void *user, SwoftyHookCall *call, Seen *seen)
{
    __try {
        return fn(user, call);
    } __except (isolate_filter(GetExceptionInformation(), seen)) {
        return 0;
    }
}

bool isolated_service(SwoftyServiceFn fn, void *user, const void *table, size_t size, uint32_t version, Seen *seen)
{
    __try {
        fn(user, table, size, version);
        return true;
    } __except (isolate_filter(GetExceptionInformation(), seen)) {
        return false;
    }
}

int blamed_call(SwoftyHookFn fn, void *user, SwoftyHookCall *call, BlameFn blame, const void *ctx)
{
    __try {
        return fn(user, call);
    } __except (blame_filter(GetExceptionInformation(), blame, ctx)) {
        return 0;
    }
}

bool copy_memory(void *out, const void *from, size_t n) { return run_copy(copy_catching_violations, false, out, from, n); }

bool copy_expecting_fault(void *out, const void *from, size_t n)
{
    return run_copy(copy_catching_read_faults, true, out, from, n);
}

CopyFn *swap_copy_routine(CopyFn *routine)
{
    CopyFn *was = copy_bytes;
    copy_bytes = routine;
    return was;
}

bool read_fault(unsigned long code)
{
    return code == EXCEPTION_ACCESS_VIOLATION || code == EXCEPTION_IN_PAGE_ERROR || code == EXCEPTION_GUARD_PAGE;
}

bool expected_fault(unsigned long code)
{
    Copy *c = current;
    return c && c->quiet && c->armed && read_fault(code);
}

bool expected_fault(const EXCEPTION_RECORD &r)
{
    Copy *c = current;
    return expected_fault(r.ExceptionCode) && own_fault(*c, r);
}

}
