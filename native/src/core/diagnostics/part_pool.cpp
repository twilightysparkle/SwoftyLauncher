#include "core/diagnostics/crash/crash_heap.hpp"
#include "core/diagnostics/part_pool_logic.hpp"
#include "core/diagnostics/small_pool_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/hook_errors.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <iterator>

// Logs how full the game's render model part pool is. A trace-only mid hook on the call of Ne_BitAllocator_AllocBit in
// the render model slot loop (found by signature, Steam 0x3d3d845) keeps the allocator object the call gets in
// rcx, one relaxed store per part. The pool is read with the core's page-table checked reads, which never raise an
// exception and never touch a page: at every StateLoadSession Entering and about 5 s after StateSession starts running
// it logs the set bits, the capacity and the high-water index (part_pool_logic.hpp). It reads without the allocator's
// lock, so a count taken while a model loads can be a few slots behind. Steam 1.0.145 only: the bit layout was read
// there. SWOFTY_PART_POOL_LOG=0 turns it off. The same two moments log the GLOBAL_SMALL_ALLOCS pool (small_pool_logic.hpp),
// found by signature in the code that constructs it and only read, with no hook. They also log how much of the GAME_DEFAULT
// and AUDIO_WWISE heaps is allocated: the heap registry is asked for each once, at the first StateLoadSession, on the thread
// that runs the flow, and the heap objects are only read after that.

namespace {

namespace bp = runtime::build_proof;
namespace pp = runtime::part_pool;
namespace sp = runtime::small_pool;

const runtime::Sig SITE{"the bit allocator call in the render model slot loop",
                        "49 8B 4C 24 20 E8 ?? ?? ?? ?? 49 8B 4C 24 58 89 04 B9 48 FF C7 0F B7 46 48 48 39 C7 72",
                        0x3d3d845,
                        runtime::Sig::addr,
                        0,
                        5};
const runtime::Sig SMALL_POOL{"the GLOBAL_SMALL_ALLOCS pool in its constructor call",
                              "48 8D 35 ?? ?? ?? ?? 48 8D 15 ?? ?? ?? ?? 4C 8D 44 24 28 48 89 F1 45 31 C9 E8",
                              0x614a700,
                              runtime::Sig::riprel,
                              0,
                              3,
                              7,
                              ".data1"};
const runtime::Sig HEAP_REGISTRY{
    "the heap registry in a GAME_DEFAULT lookup",
    "48 8B 0D ?? ?? ?? ?? 48 8B 01 48 8D 15 ?? ?? ?? ?? FF 50 08 48 89 C6 48 8B 05 ?? ?? ?? ?? 48 8B "
    "58 68 45 31 F6 4C 8D 3D",
    0x612c410,
    runtime::Sig::riprel,
    0,
    3,
    7};
constexpr DWORD SETTLE_MS = 5000;

constexpr bp::Proof LAYOUT{"the model part pool's allocator layout (+0x8, +0x10, +0x20, +0x24, +0x59)",
                           bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate GATE{"the model part pool log", &LAYOUT};

safetyhook::MidHook hook;
constinit std::atomic<uint64_t> allocator{0};
constinit std::atomic<uint64_t> small_allocs{0};
constinit std::atomic<uint64_t> heap_registry{0};
constexpr const char *HEAPS[] = {"GAME_DEFAULT", "AUDIO_WWISE"};
constinit std::atomic<uint64_t> heaps[std::size(HEAPS)]{};
constinit std::atomic<bool> armed{false};
constinit std::atomic<uint32_t> running_serial{0};

void on_alloc(safetyhook::Context &c) { allocator.store(c.rcx, std::memory_order_relaxed); }

bool read_game(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !swofty::mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

struct GameReader {
    bool read(uintptr_t at, void *out, size_t n) { return read_game(at, out, n); }
};

void find_heaps()
{
    uint64_t registry = 0, vtable = 0, get = 0;
    if (!read_game(heap_registry.load(), &registry, sizeof registry) || !read_game(registry, &vtable, sizeof vtable) ||
        !read_game(vtable + 8, &get, sizeof get) || !get)
        return;
    using Get = uint64_t (*)(uint64_t, const char *);
    for (size_t i = 0; i < std::size(HEAPS); i++)
        if (!heaps[i].load())
            heaps[i].store(reinterpret_cast<Get>(get)(registry, HEAPS[i]));
}

void report_heaps(const char *when)
{
    for (size_t i = 0; i < std::size(HEAPS); i++) {
        GameReader rd;
        neheap::Heap heap;
        if (heaps[i].load() && neheap::decode(rd, uintptr_t(heaps[i].load()), heap) && !std::strcmp(heap.name, HEAPS[i]))
            swofty::log("[heap] %s heap: %llu of %llu MiB allocated at %s", HEAPS[i], (unsigned long long)(heap.allocated >> 20),
                        (unsigned long long)(heap.size >> 20), when);
    }
}

void report(const char *when)
{
    pp::Reading r = pp::capture(read_game, allocator.load(std::memory_order_relaxed));
    char text[320];
    pp::line(r, when, text, sizeof text);
    swofty::log("%s", text);
    report_heaps(when);
    if (uint64_t pool = small_allocs.load(std::memory_order_relaxed)) {
        sp::Reading blocks = sp::capture(read_game, pool);
        sp::line(blocks, when, text, sizeof text);
        swofty::log("[heap] %s", text);
        sp::census_line(sp::census(read_game, blocks), when, text, sizeof text);
        swofty::log("[heap] %s", text);
    }
}

DWORD WINAPI settle(LPVOID arg)
{
    uint32_t serial = uint32_t(reinterpret_cast<uintptr_t>(arg));
    Sleep(SETTLE_MS);
    if (running_serial.load() == serial)
        report("session ready + 5 s");
    return 0;
}

}

namespace runtime {

bool named_heap_usage(const char *name, uint64_t &allocated, uint64_t &size)
{
    static const uintptr_t registry_at = runtime::find(HEAP_REGISTRY, "setup", "heap");
    static uint64_t heap;
    uint64_t registry = 0, vtable = 0, get = 0;
    if (!heap) {
        if (!read_game(registry_at, &registry, sizeof registry) || !read_game(registry, &vtable, sizeof vtable) ||
            !read_game(vtable + 8, &get, sizeof get) || !get)
            return false;
        heap = reinterpret_cast<uint64_t (*)(uint64_t, const char *)>(get)(registry, name);
    }
    GameReader rd;
    neheap::Heap found;
    if (!heap || !neheap::decode(rd, uintptr_t(heap), found) || std::strcmp(found.name, name)) {
        heap = 0;
        return false;
    }
    allocated = found.allocated;
    size = found.size;
    return true;
}

void part_pool_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_PART_POOL_LOG", v, sizeof v);
    if (n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"))) {
        swofty::log("[render] model part pool log off (SWOFTY_PART_POOL_LOG=%s)", v);
        return;
    }
    if (!runtime::holds(GATE))
        return;
    uintptr_t at = runtime::find(SITE, "setup", "render");
    if (!at) {
        swofty::log("[render] model part pool log off: %s did not resolve on this build", SITE.what);
        return;
    }
    auto made = safetyhook::MidHook::create(reinterpret_cast<void *>(at), on_alloc);
    if (!made) {
        swofty::log("[render] model part pool log: the hook failed: %s", runtime::hook_error(made.error()).c_str());
        return;
    }
    hook = std::move(*made);
    small_allocs.store(runtime::find(SMALL_POOL, "setup", "heap"));
    heap_registry.store(runtime::find(HEAP_REGISTRY, "setup", "heap"));
    armed.store(true);
    swofty::log("[render] model part pool log hooked at 0x%llx (%s): it logs the part pool's set bits, capacity and "
                "high-water index at StateLoadSession and 5 s after the session is ready",
                (unsigned long long)at, SITE.what);
}

void part_pool_flow(uint32_t to, const char *name)
{
    if (!armed.load(std::memory_order_relaxed) || !name)
        return;
    if (to == 1 && !std::strcmp(name, "StateLoadSession")) {
        running_serial.fetch_add(1);
        find_heaps();
        report("StateLoadSession");
    } else if (to == 2 && !std::strcmp(name, "StateSession")) {
        uint32_t serial = running_serial.fetch_add(1) + 1;
        if (HANDLE t = CreateThread(nullptr, 64 << 10, settle, reinterpret_cast<LPVOID>(uintptr_t(serial)), 0, nullptr))
            CloseHandle(t);
    }
}

}
