#include "wine_test.hpp"

// An addon with a hook library of its own: it takes hook memory from the core (SwoftyCoreHookMemory), checks that
// it lies within 2 GB of the whole image and runs a stub written there, as a trampoline would.

SWOFTY_ON_LOAD
{
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    auto get =
        core ? reinterpret_cast<SwoftyCoreHookMemoryFn>(reinterpret_cast<void *>(GetProcAddress(core, "SwoftyCoreHookMemory")))
             : nullptr;
    const SwoftyHookMemory *t = get ? get() : nullptr;
    if (!t || t->version < 1) {
        swofty::log("[t_hookmem] no hook memory table");
        return;
    }
    void *at = nullptr;
    size_t got = 0;
    if (!t->take(200u << 10, &at, &got)) {
        swofty::log("[t_hookmem] the core has no hook memory to give");
        return;
    }
    auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS *>(base + reinterpret_cast<const IMAGE_DOS_HEADER *>(base)->e_lfanew);
    uintptr_t end = base + nt->OptionalHeader.SizeOfImage, lo = reinterpret_cast<uintptr_t>(at), hi = lo + got;
    bool in_reach = hi <= base + 0x80000000ULL && lo + 0x80000000ULL >= end;
    auto *stub = static_cast<uint8_t *>(at) + got - 16;
    stub[0] = 0xB8;
    stub[1] = 0x2A;
    stub[2] = stub[3] = stub[4] = 0;
    stub[5] = 0xC3;
    FlushInstructionCache(GetCurrentProcess(), stub, 6);
    int ran = reinterpret_cast<int (*)()>(reinterpret_cast<void *>(stub))();
    void *more = nullptr;
    size_t more_got = 0;
    int too_much = t->take(64u << 20, &more, &more_got);
    swofty::log("[t_hookmem] took %zu KB %s 2 GB of the image; a stub there returned %d; 64 MB more answered %d", got >> 10,
                in_reach ? "within" : "outside", ran, too_much);
}

SWOFTY_ADDON()
