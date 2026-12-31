#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

#include "../common/heap_guard.h"
#include "../common/track_guard.h"

// track.guard's side of the Windows exception system: a vectored handler that answers an access violation reading at a
// guarded instruction, through a null base register, by pointing the register at a zeroed stand-in entry and running
// the instruction again (track_guard.h). Anything else, at any other address or through any other register, is passed
// on untouched. Header only, so win.cpp and its Wine test (native/test/f1m/guard_wine_test.cpp) run the same code.
namespace f1m::guard {

static_assert(offsetof(CONTEXT, R15) - offsetof(CONTEXT, Rax) == (SWOFTY_F1M_GUARD_REGS - 1) * sizeof(DWORD64),
              "CONTEXT holds Rax to R15 in encoding order");

inline constexpr size_t SITES = 8;
inline constexpr size_t LEARN_SITES = 64;

struct State {
    alignas(16) uint8_t standin[SWOFTY_F1M_GUARD_STANDIN_BYTES];
    alignas(16) uint8_t learned_standin[LEARN_SITES][SWOFTY_F1M_GUARD_STANDIN_BYTES];
    uintptr_t sites[SITES];
    std::atomic<size_t> count{0};
    uintptr_t heap_sites[SITES];
    int heap_kinds[SITES];
    std::atomic<size_t> heap_count{0};
    void *handler = nullptr;
    void (*caught[SITES])(uintptr_t) = {};
    void (*heap_caught)(uintptr_t, int) = nullptr;
    uintptr_t image = 0;
    size_t image_size = 0;
    void (*learned)(uintptr_t) = nullptr;
    void (*answered)() = nullptr;
    void (*looped)(uintptr_t, const uint8_t *, const SwoftyF1mGuardRegs *, uint64_t) = nullptr;
    void (*damaged)(uintptr_t, uint64_t) = nullptr;
    SwoftyF1mLearnLoop loops[LEARN_SITES] = {};
    std::atomic<uintptr_t> learned_at[LEARN_SITES] = {};
    std::atomic<size_t> learned_count{0};
};

inline State &state()
{
    static State s;
    return s;
}

} // namespace f1m::guard

// The copy under the guarded copies' __try. A function of the core's own: it has unwind data, which the toolchain's
// memcpy does not, so the frame of the __try above it is worked out right when the copy faults. 1, 2, 4 and 8 bytes are
// one load and one store of that width, so a pointer or a flag the game's threads use meanwhile is never seen half
// written, which rep movsb does not promise; the rest is that one instruction, not a loop the compiler would turn into
// memcpy. Exported so that tools/unwind_check.py finds it in the stripped DLL.
typedef uint16_t __attribute__((may_alias, aligned(1))) SwoftyF1mWord2;
typedef uint32_t __attribute__((may_alias, aligned(1))) SwoftyF1mWord4;
typedef uint64_t __attribute__((may_alias, aligned(1))) SwoftyF1mWord8;

extern "C" __declspec(dllexport) __attribute__((noinline)) inline void SwoftyF1mGuardedCopy(void *to, const void *from, size_t n)
{
    switch (n) {
    case 1:
        *static_cast<volatile uint8_t *>(to) = *static_cast<const volatile uint8_t *>(from);
        return;
    case 2:
        *static_cast<volatile SwoftyF1mWord2 *>(to) = *static_cast<const volatile SwoftyF1mWord2 *>(from);
        return;
    case 4:
        *static_cast<volatile SwoftyF1mWord4 *>(to) = *static_cast<const volatile SwoftyF1mWord4 *>(from);
        return;
    case 8:
        *static_cast<volatile SwoftyF1mWord8 *>(to) = *static_cast<const volatile SwoftyF1mWord8 *>(from);
        return;
    default:
        asm volatile("rep movsb" : "+D"(to), "+S"(from), "+c"(n) : : "memory");
    }
}

namespace f1m::guard {

// Called through a volatile pointer: the compiler takes a call it can see into for one that cannot fault and drops the
// __try around it, and a copy it inlines is not one that __try catches.
inline void (*volatile copy_bytes)(void *, const void *, size_t) = SwoftyF1mGuardedCopy;

inline bool copy(void *to, const void *from, size_t n)
{
    __try {
        copy_bytes(to, from, n);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

inline LONG answered_continue(State &s)
{
    if (s.answered)
        s.answered();
    return EXCEPTION_CONTINUE_EXECUTION;
}

inline bool heap_fault(EXCEPTION_POINTERS *info, State &s, uintptr_t at)
{
    int kind = 0;
    for (size_t i = 0, n = s.heap_count.load(std::memory_order_acquire); i < n; i++)
        if (s.heap_sites[i] == at)
            kind = s.heap_kinds[i];
    if (!kind)
        return false;
    uint8_t code[8], before[16];
    if (!copy(code, reinterpret_cast<const void *>(at), sizeof code) ||
        !copy(before, reinterpret_cast<const void *>(at - sizeof before), sizeof before))
        return false;
    SwoftyF1mGuardRegs regs;
    std::memcpy(&regs, &info->ContextRecord->Rax, sizeof regs);
    SwoftyF1mHeapFix fix;
    if (!swofty_f1m_heap_repair(kind, &regs, before, sizeof before, code, sizeof code, at,
                                info->ExceptionRecord->ExceptionInformation[1], &fix))
        return false;
    CONTEXT *ctx = info->ContextRecord;
    if (fix.unwind) {
        uint64_t frame[0x13];
        size_t words = fix.unwind == 1 ? 0x7 : 0x13;
        if (!copy(frame, reinterpret_cast<const void *>(ctx->Rsp), words * sizeof(uint64_t)))
            return false;
        if (fix.unwind == 1) {
            ctx->Rdi = frame[4];
            ctx->Rbx = frame[6];
            ctx->Rip = frame[5];
            ctx->Rsp += 0x30;
        } else {
            ctx->R15 = frame[0xc];
            ctx->R14 = frame[0xd];
            ctx->R12 = frame[0xe];
            ctx->Rdi = frame[0xf];
            ctx->Rsi = frame[0x10];
            ctx->Rbp = frame[0x11];
            ctx->Rbx = frame[0x12];
            uint64_t ret = 0;
            if (!copy(&ret, reinterpret_cast<const void *>(ctx->Rsp + 0x98), sizeof ret))
                return false;
            ctx->Rip = ret;
            ctx->Rsp += 0xa0;
        }
    } else if (fix.return_false) {
        uint64_t ret = 0;
        if (!copy(&ret, reinterpret_cast<const void *>(ctx->Rsp), sizeof ret))
            return false;
        ctx->Rax = 0;
        ctx->Rip = ret;
        ctx->Rsp += sizeof ret;
    } else {
        uint64_t zero = 0;
        if (!copy(reinterpret_cast<void *>(fix.clear), &zero, sizeof zero))
            return false;
        if (fix.clear_count) {
            uint32_t none = 0;
            copy(reinterpret_cast<void *>(fix.clear + 8), &none, sizeof none);
        }
        if (kind == SWOFTY_F1M_HEAP_POP_RAX)
            ctx->Rax = 0;
        else
            ctx->Rsi = 0;
        ctx->Rip = fix.rip;
    }
    if (s.heap_caught)
        s.heap_caught(at, kind);
    return true;
}

// The slot of the game instruction at `at` among those the handler answers, given now when it has none and there is
// room (`fresh` is then set); -1 when there is no room. A slot keeps its stand-in for the run.
inline long learned_slot(State &s, uintptr_t at, bool *fresh)
{
    *fresh = false;
    for (;;) {
        size_t n = s.learned_count.load(std::memory_order_acquire);
        for (size_t i = 0; i < n; i++)
            if (s.learned_at[i].load(std::memory_order_acquire) == at)
                return static_cast<long>(i);
        if (n >= LEARN_SITES)
            return -1;
        if (s.learned_count.compare_exchange_weak(n, n + 1, std::memory_order_acq_rel)) {
            s.learned_at[n].store(at, std::memory_order_release);
            *fresh = true;
            return static_cast<long>(n);
        }
    }
}

inline LONG learn_fault(EXCEPTION_POINTERS *info, State &s, uintptr_t at, const uint8_t *code)
{
    if (at < s.image || at >= s.image + s.image_size)
        return EXCEPTION_CONTINUE_SEARCH;
    SwoftyF1mGuardRegs regs;
    std::memcpy(&regs, &info->ContextRecord->Rax, sizeof regs);
    uint64_t fault = info->ExceptionRecord->ExceptionInformation[1];
    if (swofty_f1m_learn_damaged(&regs, code, 16, fault)) {
        if (s.damaged)
            s.damaged(at, fault);
        return EXCEPTION_CONTINUE_SEARCH;
    }
    int base = swofty_f1m_learn_match(&regs, code, 16, fault);
    if (base < 0)
        return EXCEPTION_CONTINUE_SEARCH;
    bool fresh = false;
    long slot = learned_slot(s, at, &fresh);
    if (slot < 0)
        return EXCEPTION_CONTINUE_SEARCH;
    if (fresh && s.learned)
        s.learned(at);
    int loop = swofty_f1m_learn_loop(&s.loops[slot], GetCurrentThreadId(), GetTickCount64(), &regs);
    if (loop == SWOFTY_F1M_LOOP_ABANDON) {
        if (s.looped)
            s.looped(at, code, &regs, fault);
        return EXCEPTION_CONTINUE_SEARCH;
    }
    regs.reg[base] += reinterpret_cast<uint64_t>(s.learned_standin[slot]);
    std::memcpy(&info->ContextRecord->Rax, &regs, sizeof regs);
    return answered_continue(s);
}

inline LONG store_fault(EXCEPTION_POINTERS *info, State &s, uintptr_t at)
{
    uint8_t code[16];
    if (!s.image || at < s.image || at >= s.image + s.image_size || !copy(code, reinterpret_cast<const void *>(at), sizeof code))
        return EXCEPTION_CONTINUE_SEARCH;
    SwoftyF1mGuardRegs regs;
    std::memcpy(&regs, &info->ContextRecord->Rax, sizeof regs);
    size_t len = swofty_f1m_learn_store_skip(&regs, code, sizeof code, info->ExceptionRecord->ExceptionInformation[1]);
    if (!len)
        return EXCEPTION_CONTINUE_SEARCH;
    bool fresh = false;
    if (learned_slot(s, at, &fresh) < 0)
        return EXCEPTION_CONTINUE_SEARCH;
    if (fresh && s.learned)
        s.learned(at);
    info->ContextRecord->Rip += len;
    return answered_continue(s);
}

// Whether the guard answers a read of `target` at the game instruction `at`: it is one of the guarded sites or one the
// handler has learned, and the address is in the first page.
inline bool is_site(uintptr_t at, uint64_t target)
{
    State &s = state();
    if (target >= SWOFTY_F1M_LEARN_FAULT_MAX && !swofty_f1m_shot_target(target))
        return false;
    for (size_t i = 0, n = s.count.load(std::memory_order_acquire); i < n; i++)
        if (s.sites[i] == at)
            return true;
    for (size_t i = 0, n = s.learned_count.load(std::memory_order_acquire); i < n && i < LEARN_SITES; i++)
        if (s.learned_at[i].load(std::memory_order_acquire) == at)
            return true;
    return false;
}

inline void on_answered(void (*answered)()) { state().answered = answered; }

inline LONG CALLBACK fault(EXCEPTION_POINTERS *info)
{
    const EXCEPTION_RECORD *rec = info->ExceptionRecord;
    if (rec->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || rec->NumberParameters < 2 || rec->ExceptionInformation[0] > 1)
        return EXCEPTION_CONTINUE_SEARCH;
    State &s = state();
    auto at = reinterpret_cast<uintptr_t>(rec->ExceptionAddress);
    if (rec->ExceptionInformation[0] == 1)
        return store_fault(info, s, at);
    if (s.heap_count.load(std::memory_order_acquire) && heap_fault(info, s, at))
        return answered_continue(s);
    bool site = false;
    for (size_t i = 0, n = s.count.load(std::memory_order_acquire); i < n; i++)
        site = site || s.sites[i] == at;
    uint8_t code[16];
    if (!site && !s.image)
        return EXCEPTION_CONTINUE_SEARCH;
    if (!copy(code, rec->ExceptionAddress, sizeof code))
        return EXCEPTION_CONTINUE_SEARCH;
    if (!site)
        return learn_fault(info, s, at, code);
    SwoftyF1mGuardRegs regs;
    std::memcpy(&regs, &info->ContextRecord->Rax, sizeof regs);
    uint64_t target = rec->ExceptionInformation[1], standin = reinterpret_cast<uint64_t>(s.standin);
    if (!swofty_f1m_guard_repair(&regs, code, sizeof code, target, standin) &&
        !swofty_f1m_shot_repair(&regs, code, sizeof code, target, standin))
        return EXCEPTION_CONTINUE_SEARCH;
    std::memcpy(&info->ContextRecord->Rax, &regs, sizeof regs);
    for (size_t i = 0, n = s.count.load(std::memory_order_acquire); i < n; i++)
        if (s.sites[i] == at && s.caught[i])
            s.caught[i](at);
    return answered_continue(s);
}

// Guards the instruction at `at`; `caught` is called with its address each time the guard answers a fault there. "" once
// it is in, else why not.
// Has every read of a small address by a game instruction through a near-null base register answered too
// (track_guard.h, swofty_f1m_learn_repair), each instruction by an empty stand-in entry of its own, at most LEARN_SITES
// distinct instructions per run, each reported once to `learned`. `image` and `size` are the exe's image.
// An instruction whose answer makes the game fault again with the registers it just had, hundreds of times in a row (a
// chain walk through a map no stand-in ends), is left to the game from then on, so it ends there with the real access
// violation; `looped` is told each time with the instruction's bytes, the registers and the address it read.
// A read through a damaged pointer (swofty_f1m_learn_damaged) is never answered; `damaged` is told with the value, and
// must neither allocate nor take a lock.
inline void learn(uintptr_t image, size_t size, void (*learned)(uintptr_t),
                  void (*looped)(uintptr_t, const uint8_t *, const SwoftyF1mGuardRegs *, uint64_t) = nullptr,
                  void (*damaged)(uintptr_t, uint64_t) = nullptr)
{
    State &s = state();
    s.learned = learned;
    s.looped = looped;
    s.damaged = damaged;
    s.image_size = size;
    s.image = image;
}

inline std::string add_site(uintptr_t at, void (*caught)(uintptr_t))
{
    State &s = state();
    size_t n = s.count.load();
    if (!at || n >= SITES)
        return "no room for another guarded instruction";
    if (!s.handler) {
        s.handler = AddVectoredExceptionHandler(1, fault);
        if (!s.handler)
            return "the exception handler would not register";
    }
    s.caught[n] = caught;
    s.sites[n] = at;
    s.count.store(n + 1, std::memory_order_release);
    return {};
}

// Guards the allocator instruction at `at` of `kind` (SWOFTY_F1M_HEAP_*); `caught` is called with its address and kind
// each time the guard answers a fault there. "" once it is in, else why not.
inline std::string add_heap_site(uintptr_t at, int kind, void (*caught)(uintptr_t, int))
{
    State &s = state();
    size_t n = s.heap_count.load();
    if (!at || n >= SITES)
        return "no room for another guarded instruction";
    if (!s.handler) {
        s.handler = AddVectoredExceptionHandler(1, fault);
        if (!s.handler)
            return "the exception handler would not register";
    }
    s.heap_caught = caught;
    s.heap_sites[n] = at;
    s.heap_kinds[n] = kind;
    s.heap_count.store(n + 1, std::memory_order_release);
    return {};
}

} // namespace f1m::guard
