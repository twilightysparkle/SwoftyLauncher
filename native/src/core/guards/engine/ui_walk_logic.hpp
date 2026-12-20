#pragma once
#include <atomic>
#include <cstdint>
#include <cstring>

namespace runtime::ui_walk {

constexpr uintptr_t EXIT_BEFORE_ABORT = 0xc1;
constexpr uint8_t EXIT_BYTES[] = {0x48, 0x8d, 0x8c, 0x24, 0xa0, 0x06, 0x00, 0x00, 0xff, 0x15};

inline uintptr_t exit_site(uintptr_t abort_site, const uint8_t *exit)
{
    if (abort_site < EXIT_BEFORE_ABORT || !exit || std::memcmp(exit, EXIT_BYTES, sizeof EXIT_BYTES) != 0)
        return 0;
    return abort_site - EXIT_BEFORE_ABORT;
}

struct Tally {
    static constexpr uint64_t FIRST = 3, EVERY = 600;
    std::atomic<uint64_t> stopped{0};

    bool hit(uint64_t &n)
    {
        n = stopped.fetch_add(1, std::memory_order_relaxed) + 1;
        return n <= FIRST || n % EVERY == 0;
    }
};

}
