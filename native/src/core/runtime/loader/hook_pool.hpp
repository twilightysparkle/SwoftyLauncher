#pragma once

#include <cstdint>
#include <memory>
#include <mutex>
#include <string>

#include "safetyhook.hpp"

namespace runtime::loader {

/* Hooks reach their trampolines with a 5-byte jump, so the trampolines must sit within 2 GB of the code.
   The loader reserves a pool next to the image at attach (SwoftyLoaderHookPool); the core commits it and
   hands it to safetyhook's global allocator, which serves every later trampoline and stub from it. On a
   build whose core loads at the window stage the game has used the address space around the image by
   then, and every site and short wrap failed with no memory in range. The core keeps the pool's first
   kCoreShare bytes; the rest goes to addons in 64 KB steps (SwoftyCoreHookMemory), since an addon's own hook
   library has its own allocator, which never sees the core's and searches the same full space. */
class HookPool {
public:
    static constexpr size_t kCoreShare = 4u << 20;
    static constexpr size_t kStep = 64u << 10;

    void adopt(void (*loader_fn)());
    // Commits size bytes (rounded up to kStep) of the addons' share for owner; false when the share is used up.
    bool take(size_t size, void **at, size_t *got, const std::string &owner);
    // Logs the free address space around target once per run, for the first hook that found no memory in range.
    void dump_free_regions_near(uintptr_t target);

private:
    std::shared_ptr<safetyhook::Allocator> allocator_;
    uintptr_t pool_ = 0;
    std::mutex spare_mutex_;
    uintptr_t spare_ = 0, spare_end_ = 0;
    bool dumped_ = false;
};

HookPool &hook_pool();

const char *alloc_error(safetyhook::Allocator::Error e);
std::string target_bytes(uintptr_t at);

}
