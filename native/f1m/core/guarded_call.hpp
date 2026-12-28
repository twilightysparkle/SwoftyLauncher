#pragma once
#include <windows.h>

#include <cstdint>

#include "crash.hpp"

// The core's calls under SEH (win.cpp). A thread inside one is marked for the crash context, which counts its faults
// and records none.
namespace f1m::seh {

struct Caught {
    uint32_t code = 0;
    uint64_t at = 0;
};

template <class F> bool run(F body, Caught *caught = nullptr)
{
    uint32_t thread = GetCurrentThreadId();
    crash::guard_enter(thread);
    DWORD code = 0;
    uint64_t at = 0;
    bool ok = true;
    __try {
        body();
    } __except (code = GetExceptionCode(),
                at = reinterpret_cast<uint64_t>(GetExceptionInformation()->ExceptionRecord->ExceptionAddress),
                EXCEPTION_EXECUTE_HANDLER) {
        ok = false;
    }
    crash::guard_exit(thread);
    if (caught && !ok)
        *caught = {code, at};
    return ok;
}

// As run, for a call of the game's function at `fn`: a swallowed fault is handed to `line` as text, after the guard has
// returned, since the faulting thread may have been anywhere in the game. The module lookup walks the loader's list
// without its lock, so it and the format have a guard of their own, and a fault in them drops the line for good. `line`
// runs outside it: a fault under the log's mutex must not leave it held.
template <class F> bool call(uintptr_t fn, F body, void (*line)(const char *))
{
    Caught caught;
    if (run(body, &caught))
        return true;
    if (const size_t seq = crash::claim_swallowed(caught.at, fn)) {
        char text[256];
        size_t n = 0;
        run([&] {
            crash::Place at, callee;
            crash::place_of(caught.at, &at);
            crash::place_of(fn, &callee);
            n = crash::format_swallowed(caught.code, at, callee, seq, text, sizeof text);
        });
        if (n)
            line(text);
    }
    return false;
}

} // namespace f1m::seh
