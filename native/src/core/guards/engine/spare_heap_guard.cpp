#include "core/guards/engine/spare_heap_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <utility>

// Spare heap guard (the pool threads of the game's graphics memory, F1_25.exe+0x39be020 on Steam build 26566308).
//
// The game keeps its graphics memory in pools of blocks of 128 MiB and up. Each pool has a thread that orders a spare
// block when none is empty and the emptiest is less than half free. When Windows refuses that block, the thread reports
// the error while it still holds the pool's lock (pool +0x110), and the report takes the device's lock (device +0x2668).
// A thread that creates a resource takes the two the other way round, so the game froze (ten times, 10736 to 11042).
// Without another thread in the way the report ended the game itself (11009): it treats out of memory as fatal.
//
// Nothing needs the spare block yet. When it is refused for lack of memory, the guard takes the half-made block back the
// way the game drops a block and lets the thread go on, and no spare is asked for again for a second. A resource that
// finds no room in the pool still orders its own block, on its own thread; that request, a lost device and every other
// error are left to the game. So a game that is out of memory can still end later.
//
// The hooks run under the pool's lock: they take no other lock but the ones the game's own drop of a block takes there,
// and they write no file. The load-stall thread logs the changes, so SWOFTY_LOAD_STALL=0 leaves the lines out.
//
// Off until it has run in the real game: only SWOFTY_GRAPHICS_HEAP_SPARE=1 turns it on. Off, neither hook goes in, so
// there is no change to tell either.

namespace {

namespace sh = runtime::spare_heap;

// The first instruction the graphics heap log's hook (diagnostics/graphics_heap.cpp) leaves alone after CreateHeap
// returned; the six bytes before it are that hook's.
const runtime::Sig S_REFUSED{"the answer to a request for graphics memory",
                             "49 89 F9 FF 90 E0 00 00 00 ?? ?? ?? ?? ?? ?? 8D 91 7A 7F FF FF 83 FA 02 72",
                             0x39bbe94,
                             runtime::Sig::addr,
                             0,
                             15};
const runtime::Sig S_ORDER{"the order of a spare block",
                           "45 85 ED 75 10 C5 F8 2E F7 76 0A 48 89 F1 31 D2 E8 ?? ?? ?? ?? 48 8B 8E 10 01 00 00",
                           0x39bbc1d,
                           runtime::Sig::addr,
                           0,
                           11};

safetyhook::MidHook h_refused, h_order;
constinit sh::Spares spares;
uintptr_t order_done, maker_exit;

void delete_lock(uintptr_t lock) { DeleteCriticalSection(reinterpret_cast<CRITICAL_SECTION *>(lock)); }

void give_back(uintptr_t allocator, uintptr_t block)
{
    const uintptr_t call = sh::pointer_at(sh::pointer_at(allocator) + sh::ALLOCATOR_FREE);
    reinterpret_cast<void (*)(uintptr_t, uintptr_t)>(call)(allocator, block);
}

void order_spare(safetyhook::Context &c)
{
    if (!spares.may_order(GetTickCount64()))
        c.rip = order_done;
}

void answered(safetyhook::Context &c)
{
    const uintptr_t pool = c.rsi, block = c.rdi;
    const sh::Answer answer{.hr = int32_t(c.rax),
                            .spare = sh::pointer_at(c.rsp + sh::RETURN_SLOT) == order_done,
                            .empty = block && !sh::pointer_at(block + sh::BLOCK_HEAP)};
    if (!spares.leave_out(answer, GetTickCount64()))
        return;
    sh::take_back(pool, block, delete_lock, give_back);
    c.rip = maker_exit;
}

bool asked_for()
{
    char value[16] = {};
    const DWORD n = GetEnvironmentVariableA("SWOFTY_GRAPHICS_HEAP_SPARE", value, sizeof value);
    return n && n < sizeof value && sh::turned_on(value);
}

uintptr_t site()
{
    if (!asked_for()) {
        swofty::log("[render] spare heap guard off: only SWOFTY_GRAPHICS_HEAP_SPARE=1 turns it on");
        return 0;
    }
    const uintptr_t refused = runtime::find(S_REFUSED, "spare heap guard", "render");
    const uintptr_t order = runtime::find(S_ORDER, "spare heap guard", "render");
    if (!refused || !order) {
        swofty::log("[render] spare heap guard off: needs %s, which this build does not resolve",
                    refused ? S_ORDER.what : S_REFUSED.what);
        return 0;
    }
    if (!sh::same_code(refused, order)) {
        swofty::log("[render] spare heap guard off: the game's code for a spare block is not the code it was proven on");
        return 0;
    }
    order_done = order + sh::ORDER_DONE;
    maker_exit = refused - sh::MAKER_REFUSED + sh::MAKER_EXIT;
    auto wait = safetyhook::MidHook::create(reinterpret_cast<void *>(order), order_spare);
    if (!wait) {
        swofty::log("[render] spare heap guard off: the order of a spare block could not be guarded");
        return 0;
    }
    h_order = std::move(*wait);
    return refused;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[render] spare heap guard",
    .env = "SWOFTY_GRAPHICS_HEAP_SPARE",
    .site = site,
    .destination = answered,
    .hook = h_refused,
    .armed = "a spare block of graphics memory that Windows refuses is left out instead of freezing or ending the game",
};

}

namespace runtime {

void spare_heap_poll()
{
    sh::Spares::Change c;
    if (!spares.change(c))
        return;
    const auto times = static_cast<unsigned long long>(c.left_out);
    const char *tail = c.last ? " (further changes are not logged)" : "";
    if (c.refused)
        swofty::log("[render] spare graphics memory: Windows refused the game a spare block, so it goes on without one (left "
                    "out %llu time(s) since the start)%s",
                    times, tail);
    else
        swofty::log("[render] spare graphics memory: the game got a spare block again (left out %llu time(s) since the start)%s",
                    times, tail);
}

}

SWOFTY_MID_HOOK_GUARD(spare_heap, "spare heap guard", spec)
