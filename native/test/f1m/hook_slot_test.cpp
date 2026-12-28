// What UE4SS makes of the bytes an inline hook's slot held in the shipped builds, and of any relay's address.
#include <cstdint>
#include <cstdio>
#include <cstring>

#include "ue4ss_follow.hpp"

namespace {

int failed = 0;

void check(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

// Where the slot was in the crash reports.
constexpr uint64_t SLOT = 0x13fff0012;

uint64_t followed(uint64_t address, bool *read)
{
    uint8_t slot[16] = {};
    std::memcpy(slot, &address, 8);
    return follow(SLOT, [&](uint64_t at) -> const uint8_t * { return at == SLOT ? slot : nullptr; }, read);
}

} // namespace

int main()
{
    bool read = false;
    uint64_t end = followed(0x7ffafc3a0000 + 0x15e940, &read);
    check(!read && end == 0x1bff9fc67, "1.13.62's UGameEngine::Tick detour sends the follower to the address UE4SS died reading");
    end = followed(0x7ffafc3a0000 + 0x15cb80, &read);
    check(read && end == SLOT, "1.13.61's detour did not");
    bool all = true;
    for (uint64_t middle = 0; middle <= 0xffff; middle++) {
        end = followed(0x7ff000000000 | (middle << 16), &read);
        all = all && read && end == SLOT;
    }
    check(all, "no address on a 64 KiB boundary reads as a jump or a call");
    return failed ? 1 : 0;
}
