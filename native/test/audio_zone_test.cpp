#include "core/guards/session/audio_zone_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace az = runtime::audio_zone;

struct Mem {
    std::map<uint64_t, uint64_t> words;

    bool u64(uint64_t a, uint64_t &out)
    {
        auto it = words.find(a);
        if (it == words.end())
            return false;
        out = it->second;
        return true;
    }
};

int main()
{
    CHECK(az::empty_line(0, 0), "a line with no entries is skipped");
    CHECK(!az::empty_line(1, 0), "a line with one entry is left to the game");
    CHECK(!az::empty_line(146, 0), "a filled line is left to the game");

    Mem mem;
    // Line 0 holds three entries, line 1 is empty.
    mem.words = {{0x1020, 0x5000}, {0x1028, 0x5000 + 3 * az::ENTRY}, {0x1040, 0x7000}, {0x1048, 0x7000}};
    CHECK(az::entries(mem, 0x1000, 0) == 3, "a filled list is counted");
    CHECK(az::entries(mem, 0x1000, 1) == 0, "an empty list holds none");
    CHECK(az::entries(mem, 0x2000, 0) == 0, "an unreadable list holds none");

    // A pattern byte takes three characters.
    CHECK(std::strncmp(az::WRAP + 3 * az::WRAP_AT, "49 01 C0 4C 39 C1", 17) == 0, "the hook sits where the count is complete");
    CHECK(std::strncmp(az::NO_NODE + 3 * az::NO_NODE_AT, "0F 84", 5) == 0 && az::NO_NODE_DISP_AT == az::NO_NODE_AT + 2 &&
              az::NO_NODE_LEN == 6,
          "the branch is read from the game's own jump");
    return failures ? 1 : 0;
}
