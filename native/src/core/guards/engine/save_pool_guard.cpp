#include "core/guards/engine/save_pool_fit.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// Save temp pool guard (re/db/subsystems/game.md, save heaps).
//
// Each save and load, each career slot packed or unpacked, and the career, events and mail data build a pool over the largest
// free block of SAVE_TEMP_ALLOC. The heap commits that whole block at once: 512 MiB with the core's heap size, where a save
// uses some 7 MiB. On a PC whose commit limit is nearly reached Windows refuses, and the game ends (Ne heap error 0x58 in
// SAVE_TEMP_ALLOC).
//
// All of them ask the heap for its largest free block and take exactly that much. When Windows is short of memory the guard
// tries whether the whole block and some room fit; only when they do not it answers a smaller size that does, never less than
// the heap has in the game's own files. The heap, the pool and their memory stay the game's.
//
// A smaller pool can be full sooner. Then the pool reports heap error 0xc and the game ends before it writes the file or uses
// what it read, except where the save step or a load built the pool without its fatal flag (a mid-race save): there the game
// would go on with a null block. So a pool of a reduced size gets the flag, and no other pool is changed.
//
// A PC with next to nothing left still ends in the game's own error. SAVE_TEMP_ALLOC_HUGE, which most loads use, keeps the
// game's size and is left alone.
//
// It hasn't run in the game yet, so only SWOFTY_SAVE_POOL_FIT=1 turns it on; without it none of the four hooks goes in.

namespace {

namespace guards = swofty_core::guards;
namespace pool = runtime::save_pool;

constexpr const char *MIXIN = "swofty_core.dll (save temp pool guard)";
constexpr const char *LARGEST = "Ne_MemoryHeap_GetLargestFreeBlock";
constexpr const char *SAVE_READY = "site_Game_SavePool_Ready";
constexpr const char *LOAD_READY_A = "site_Game_LoadPool_ReadyA";
constexpr const char *LOAD_READY_B = "site_Game_LoadPool_ReadyB";

constexpr uint64_t SAVE_POOL = 0x88, LOAD_POOL_A = 0xc8, LOAD_POOL_B = 0x198;

uintptr_t largest_at = 0;
uint64_t (*orig_largest)(void *heap, uint64_t align) = nullptr;

uint64_t largest(void *heap, uint64_t align)
{
    auto from = reinterpret_cast<uint64_t>(__builtin_return_address(0));
    return pool::answer(heap, orig_largest(heap, align), from);
}

void save_ready(SwoftyContext *c) { pool::stop_when_full(c->rsp + SAVE_POOL); }
void load_ready_a(SwoftyContext *c) { pool::stop_when_full(c->rsp + LOAD_POOL_A); }
void load_ready_b(SwoftyContext *c) { pool::stop_when_full(c->rsp + LOAD_POOL_B); }

void say(const char *line) { swofty::log("%s", line); }

void arm() { pool::arm(reinterpret_cast<uint64_t>(GetModuleHandleW(nullptr)), largest_at, &say); }

guards::SiteGuard guard{guards::CoreSetId::save_pool,
                        {
                            .set = MIXIN,
                            .name = "[saves] temp pool guard",
                            .env = "SWOFTY_SAVE_POOL_FIT",
                            .off_by_default = true,
                            .keeps = {{LARGEST, &largest_at}},
                            .needs = {LARGEST, SAVE_READY, LOAD_READY_A, LOAD_READY_B},
                            .mixins = {{LARGEST, SWOFTY_MIXIN_WRAP, 100, (void *)&largest, (void **)&orig_largest},
                                       {SAVE_READY, SWOFTY_MIXIN_SITE, 100, (void *)&save_ready, nullptr},
                                       {LOAD_READY_A, SWOFTY_MIXIN_SITE, 100, (void *)&load_ready_a, nullptr},
                                       {LOAD_READY_B, SWOFTY_MIXIN_SITE, 100, (void *)&load_ready_b, nullptr}},
                            .armed = "when Windows is short of memory a save takes a smaller temp pool that fits",
                            .on_armed = &arm,
                        }};

}
