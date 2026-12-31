#pragma once
#include <cstddef>
#include <cstdint>

#include "swofty_api.h"

// The handler guard: an SEH frame around one SwoftyHookFn call. isolated_call catches access
// violations, C++ exceptions and the other faults a handler can recover from, and reports the code
// and address in seen. blamed_call lets every fault through to the crash path after calling blame,
// so the log and the black box name the handler first. guard.cpp is the only file built with
// -fms-extensions.

struct _EXCEPTION_RECORD;

namespace swofty_core::hooks::guard {

constexpr unsigned long MSVC_CXX = 0xE06D7363, GCC_CXX = 0x20474343;
// What the SDK entry functions raise once a C++ exception from the addon's handler has been caught in
// the addon's own runtime (swofty::detail::handler_threw_code); its one parameter points at what().
constexpr unsigned long HANDLER_THREW = 0xE0535746;

struct Seen {
    unsigned long code;
    uintptr_t at;
    char what[160];
};

using BlameFn = void (*)(const void *ctx, unsigned long code, uintptr_t at, const char *what);

int isolated_call(SwoftyHookFn fn, void *user, SwoftyHookCall *call, Seen *seen);
int blamed_call(SwoftyHookFn fn, void *user, SwoftyHookCall *call, BlameFn blame, const void *ctx);
bool recoverable(unsigned long code);
bool copy_memory(void *out, const void *from, size_t n);
// Both catch one fault of their own per copy: a read in the source or a write in the destination. A fault anywhere else,
// or a second one, goes on to the crash handling.
// copy_expecting_fault is for a page the game has just freed. It catches every fault such a read can raise (read_fault),
// and expected_fault() tells the crash handler, on this thread and until that fault is taken, to write no report for it.
bool copy_expecting_fault(void *out, const void *from, size_t n);
bool read_fault(unsigned long code);
// The loader's crash handler has the code alone; the core's passes the record, so another address is reported.
bool expected_fault(unsigned long code);
bool expected_fault(const _EXCEPTION_RECORD &record);
// The routine both copies call, which the guard test swaps for one that faults where it chooses.
using CopyFn = void(void *out, const void *from, size_t n);
CopyFn *swap_copy_routine(CopyFn *routine);
bool isolated_service(SwoftyServiceFn fn, void *user, const void *table, size_t size, uint32_t version, Seen *seen);

}
