#include "core/diagnostics/graphics_heap.hpp"
#include "core/diagnostics/graphics_heap_logic.hpp"
#include "core/runtime/hook_errors.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Logs every ID3D12Device::CreateHeap of the game that fails, with its error code and size.
//
// The game makes its graphics memory in heaps of 128 MiB and up (Render_Gfx2ResourceBlock_CreateHeap) and in one other
// place. It goes on after a heap that failed, and in five sent logs with the graphics memory nearly full it then hung:
// one thread held the lock of the memory pool, another the lock of the device, and each waited for the other. Nothing in
// loader.log named the heap.
//
// The mid hooks sit on the instruction after each call. The game holds the lock of its memory pool there, so they take no
// lock and write no file: they keep the failure, and the load-stall thread logs it within a second. That thread's freeze
// report names the newest failure. With SWOFTY_LOAD_STALL=0 nothing is logged. SWOFTY_GRAPHICS_HEAP_LOG=0 turns this off.

namespace {

namespace gh = runtime::graphics_heap;

const runtime::Sig BLOCK{"the CreateHeap call of a graphics memory block",
                         "48 8D 54 24 38 4C 89 F1 49 89 F9 FF 90 E0 00 00 00 8B 8B 80 08 00 00",
                         0x39bbe8e,
                         runtime::Sig::addr,
                         0,
                         17};
const runtime::Sig SINGLE{"the CreateHeap call of a single graphics heap",
                          "48 8D 94 24 A0 00 00 00 4C 89 F9 4D 89 F1 FF 90 E0 00 00 00 8B 8B 80 08 00 00",
                          0x39b94f3,
                          runtime::Sig::addr,
                          0,
                          20};
constexpr size_t BLOCK_DESC = 0x38, SINGLE_DESC = 0xa0;

safetyhook::MidHook block_hook, single_hook;
constinit gh::Failures failures;

template <size_t DESC> void created(safetyhook::Context &c)
{
    const auto hr = int32_t(c.rax);
    if (hr >= 0)
        return;
    uint64_t bytes;
    std::memcpy(&bytes, reinterpret_cast<const void *>(c.rsp + DESC), sizeof bytes);
    failures.note(hr, bytes, GetTickCount64());
}

bool place(const runtime::Sig &sig, safetyhook::MidHook &hook, safetyhook::MidHookFn to)
{
    const uintptr_t at = runtime::find(sig, "graphics heap log", "render");
    if (!at)
        return false;
    auto made = safetyhook::MidHook::create(reinterpret_cast<void *>(at), to);
    if (!made) {
        swofty::log("[render] graphics heap log: the hook on %s failed: %s", sig.what, runtime::hook_error(made.error()).c_str());
        return false;
    }
    hook = std::move(*made);
    return true;
}

}

namespace runtime {

void graphics_heap_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_GRAPHICS_HEAP_LOG", v, sizeof v);
    if (n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"))) {
        swofty::log("[render] graphics heap log off (SWOFTY_GRAPHICS_HEAP_LOG=%s)", v);
        return;
    }
    const bool block = place(BLOCK, block_hook, created<BLOCK_DESC>);
    const bool single = place(SINGLE, single_hook, created<SINGLE_DESC>);
    swofty::log("[render] graphics heap log: memory blocks %s, single heaps %s", block ? "hooked" : "NOT hooked",
                single ? "hooked" : "NOT hooked");
}

void graphics_heap_poll()
{
    failures.drain([](const gh::Failure &f, uint32_t number, bool last) {
        swofty::log("[render] graphics heap failure %u: CreateHeap of %.1f MiB returned 0x%08x, %.1f s ago%s", number,
                    double(f.bytes) / (1 << 20), uint32_t(f.hr), double(GetTickCount64() - f.ms) / 1000,
                    last ? " (further failures are not logged)" : "");
    });
}

size_t graphics_heap_report(char *out, size_t cap)
{
    graphics_heap_poll();
    return gh::report_line(failures, GetTickCount64(), out, cap);
}

}
