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
    uintptr_t learned_at[LEARN_SITES] = {};
    std::atomic<size_t> learned_count{0};
};

inline State &state()
{
    static State s;
    return s;
}

inline bool copy(void *to, const void *from, size_t n)
{
    __try {
        std::memcpy(to, from, n);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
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

inline LONG learn_fault(EXCEPTION_POINTERS *info, State &s, uintptr_t at, const uint8_t *code)
{
    if (at < s.image || at >= s.image + s.image_size)
        return EXCEPTION_CONTINUE_SEARCH;
    SwoftyF1mGuardRegs regs;
    std::memcpy(&regs, &info->ContextRecord->Rax, sizeof regs);
    if (!swofty_f1m_learn_repair(&regs, code, 16, info->ExceptionRecord->ExceptionInformation[1],
                                 reinterpret_cast<uint64_t>(s.standin)))
        return EXCEPTION_CONTINUE_SEARCH;
    size_t n = s.learned_count.load(std::memory_order_acquire);
    bool known = false;
    for (size_t i = 0; i < n; i++)
        known = known || s.learned_at[i] == at;
    if (!known) {
        if (n >= LEARN_SITES)
            return EXCEPTION_CONTINUE_SEARCH;
        s.learned_at[n] = at;
        s.learned_count.store(n + 1, std::memory_order_release);
        if (s.learned)
            s.learned(at);
    }
    std::memcpy(&info->ContextRecord->Rax, &regs, sizeof regs);
    return EXCEPTION_CONTINUE_EXECUTION;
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
    size_t n = s.learned_count.load(std::memory_order_acquire);
    bool known = false;
    for (size_t i = 0; i < n; i++)
        known = known || s.learned_at[i] == at;
    if (!known) {
        if (n >= LEARN_SITES)
            return EXCEPTION_CONTINUE_SEARCH;
        s.learned_at[n] = at;
        s.learned_count.store(n + 1, std::memory_order_release);
        if (s.learned)
            s.learned(at);
    }
    info->ContextRecord->Rip += len;
    return EXCEPTION_CONTINUE_EXECUTION;
}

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
        return EXCEPTION_CONTINUE_EXECUTION;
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
    if (!swofty_f1m_guard_repair(&regs, code, sizeof code, rec->ExceptionInformation[1], reinterpret_cast<uint64_t>(s.standin)))
        return EXCEPTION_CONTINUE_SEARCH;
    std::memcpy(&info->ContextRecord->Rax, &regs, sizeof regs);
    for (size_t i = 0, n = s.count.load(std::memory_order_acquire); i < n; i++)
        if (s.sites[i] == at && s.caught[i])
            s.caught[i](at);
    return EXCEPTION_CONTINUE_EXECUTION;
}

// Guards the instruction at `at`; `caught` is called with its address each time the guard answers a fault there. "" once
// it is in, else why not.
// Has every read of a small address by a game instruction through a near-null base register answered by the stand-in
// entry too (track_guard.h, swofty_f1m_learn_repair), at most LEARN_SITES distinct instructions per run, each reported
// once to `learned`. `image` and `size` are the exe's image.
inline void learn(uintptr_t image, size_t size, void (*learned)(uintptr_t))
{
    State &s = state();
    s.learned = learned;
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
