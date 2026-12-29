// The core's inline hooks against a follower that reads them as UE4SS does (ASMHelper's
// resolve_function_address_from_potential_jmp), with the detour at an address whose low bytes spell a jump. And the order
// they go in: the slot holds the original by the time the target's code is opened to write the jump.
#include <windows.h>

#include <cstdint>
#include <cstdio>
#include <cstring>

#include "hook_slot.hpp"
#include "ue4ss_follow.hpp"

namespace {

int failed = 0;

void check(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

bool readable(const void *at)
{
    MEMORY_BASIC_INFORMATION info{};
    return VirtualQuery(at, &info, sizeof info) && info.State == MEM_COMMIT && !(info.Protect & (PAGE_NOACCESS | PAGE_GUARD));
}

__attribute__((noinline)) int target(int x)
{
    volatile int sum = x;
    for (int i = 0; i < 3; i++)
        sum = sum + i;
    return sum;
}

extern "C" decltype(&VirtualProtect) __imp_VirtualProtect;

decltype(&VirtualProtect) protect = nullptr;
safetyhook::InlineHook hook;
int opened = 0, opened_empty = 0;

// safetyhook's VirtualProtect, through the import table: what the slot holds each time the target is made writable.
BOOL WINAPI watched_protect(void *at, SIZE_T size, DWORD how, DWORD *was)
{
    if (at == reinterpret_cast<void *>(&target) && (how == PAGE_READWRITE || how == PAGE_EXECUTE_READWRITE)) {
        opened++;
        opened_empty += !hook.original<void *>();
    }
    return protect(at, size, how, was);
}

bool import_protect(decltype(&VirtualProtect) to)
{
    DWORD was = 0;
    if (!protect(&__imp_VirtualProtect, sizeof to, PAGE_READWRITE, &was))
        return false;
    __imp_VirtualProtect = to;
    return protect(&__imp_VirtualProtect, sizeof to, was, &was);
}

} // namespace

int main()
{
    auto *region = static_cast<uint8_t *>(VirtualAlloc(nullptr, 0x10000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    if (!region)
        return 2;
    uint8_t *detour = region + 0xE940;
    const uint8_t seven[] = {0xB8, 7, 0, 0, 0, 0xC3};
    std::memcpy(detour, seven, sizeof seven);

    int (*volatile call)(int) = &target;
    check(call(1) == 4, "the target answers before the hook");
    protect = __imp_VirtualProtect;
    if (!import_protect(watched_protect))
        return 2;
    const bool in = f1m::hook_into(hook, reinterpret_cast<void *>(&target), detour).has_value();
    import_protect(protect);
    check(in, "the hook goes in");
    if (!in)
        return 1;
    check(opened && !opened_empty, "the slot holds the original before the jump is written");
    check(hook.call<int>(1) == 4, "the slot calls the original");
    check(call(1) == 7, "a call of the target reaches the detour");
    bool read = false;
    const uint64_t end = follow(
        reinterpret_cast<uint64_t>(&target),
        [](uint64_t at) -> const uint8_t * {
            auto *bytes = reinterpret_cast<const uint8_t *>(at);
            return readable(bytes) ? bytes : nullptr;
        },
        &read);
    check(read, "a follower of the hook's jump stays in memory that is there");
    const auto *slot = reinterpret_cast<const uint8_t *>(end);
    check(read && !(slot[0] | slot[1]), "it stops at a slot whose address begins 00 00");
    return failed ? 1 : 0;
}
