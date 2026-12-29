#pragma once
#include <windows.h>

#include <cstdint>
#include <cstring>
#include <expected>

#include <safetyhook.hpp>

// An inline hook's jump into the core goes through a slot holding the destination's address. UE4SS follows the jump from
// a hooked UGameEngine::Tick to that slot and reads the address there as an instruction, so an address whose low bytes
// spell a jump or a call (swofty_std.dll+0x15E940 does: 40 E9) sends it into nowhere. A region of its own starts on a
// 64 KiB boundary, so a relay at its start has an address beginning 00 00, which is neither.
namespace f1m {

// A relay to `detour`, never freed; null when there is no memory for it.
inline void *relay_to(void *detour)
{
    uint8_t jmp[14] = {0xFF, 0x25};
    std::memcpy(jmp + 6, &detour, 8);
    auto *region = VirtualAlloc(nullptr, sizeof jmp, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!region)
        return nullptr;
    std::memcpy(region, jmp, sizeof jmp);
    DWORD old = 0;
    if (!VirtualProtect(region, sizeof jmp, PAGE_EXECUTE_READ, &old)) {
        VirtualFree(region, 0, MEM_RELEASE);
        return nullptr;
    }
    FlushInstructionCache(GetCurrentProcess(), region, sizeof jmp);
    return region;
}

// Every inline hook into the game goes through here. With no relay there is no hook: the detour's own address is what
// must not reach the slot. The hook is in `slot` before it goes live, since another thread can call the function at once
// and a detour that finds its slot empty returns without running the original. One that will not go live stays in the
// slot, switched off.
inline std::expected<void, safetyhook::InlineHook::Error> hook_into(safetyhook::InlineHook &slot, void *at, void *detour)
{
    void *relay = relay_to(detour);
    if (!relay)
        return std::unexpected(safetyhook::InlineHook::Error::bad_allocation(safetyhook::Allocator::Error::NO_MEMORY_IN_RANGE));
    auto made = safetyhook::InlineHook::create(at, relay, safetyhook::InlineHook::StartDisabled);
    if (!made)
        return std::unexpected(made.error());
    slot = std::move(*made);
    return slot.enable();
}

} // namespace f1m
