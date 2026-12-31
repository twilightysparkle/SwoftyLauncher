#include "core/guards/career/leverage_event_logic.hpp"

#include <cstdio>
#include <map>
#include <string>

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

namespace le = runtime::leverage_event;

struct Fake {
    std::map<uint64_t, uint64_t> q;
    std::map<uint64_t, uint8_t> b;
    std::map<uint64_t, uint16_t> w;

    bool u64(uint64_t a, uint64_t &out)
    {
        auto it = q.find(a);
        if (it == q.end())
            return false;
        out = it->second;
        return true;
    }

    bool u8(uint64_t a, uint8_t &out)
    {
        auto it = b.find(a);
        if (it == b.end())
            return false;
        out = it->second;
        return true;
    }

    bool u16(uint64_t a, uint16_t &out)
    {
        auto it = w.find(a);
        if (it == w.end())
            return false;
        out = it->second;
        return true;
    }

    void item(uint64_t list, size_t slot, uint64_t entry, uint32_t key)
    {
        q[list + slot * 8] = entry;
        b[entry + le::ENTRY_LOW] = static_cast<uint8_t>(key);
        w[entry + le::ENTRY_HIGH] = static_cast<uint16_t>(key >> 16);
    }
};

int main()
{
    constexpr uint64_t LIST = 0x2a74cc00, ENTRY = 0x34500000;
    constexpr uint32_t KEY = 0x00230005;

    Fake season;
    for (size_t i = 0; i < 16; i++)
        season.item(LIST, i, ENTRY + i * 0x100, 0x00010000 + static_cast<uint32_t>(i));
    season.q[LIST + 16 * 8] = 0x2950f61bb27b93e8ull;
    le::Search none = le::find(season, LIST, KEY);
    CHECK(!none.found && none.read == 16, "a driver the entrant list does not hold is not found after its 16 items");

    le::Search first = le::find(season, LIST, 0x00010000);
    CHECK(first.found && first.read == 1, "a driver at the first item is found at once");
    le::Search last = le::find(season, LIST, 0x0001000f);
    CHECK(last.found && last.read == 16, "a driver at the last item is found");

    Fake close = season;
    close.b[ENTRY + 5 * 0x100 + le::ENTRY_LOW] = 0x05;
    close.w[ENTRY + 5 * 0x100 + le::ENTRY_HIGH] = 0x0024;
    CHECK(!le::find(close, LIST, KEY).found, "an item whose high word differs does not match");
    close.w[ENTRY + 5 * 0x100 + le::ENTRY_HIGH] = 0x0023;
    CHECK(le::find(close, LIST, KEY).found, "the same item with the right high word matches");
    close.b[ENTRY + 5 * 0x100 + le::ENTRY_LOW] = 0x06;
    CHECK(!le::find(close, LIST, KEY).found, "an item whose low byte differs does not match");

    Fake empty;
    empty.q[LIST] = 0;
    le::Search nothing = le::find(empty, LIST, KEY);
    CHECK(!nothing.found && nothing.read == 0, "a list whose first pointer is null holds nothing");
    CHECK(!le::find(empty, 0, KEY).found, "no list holds nothing");
    Fake unread;
    CHECK(!le::find(unread, LIST, KEY).found, "an unreadable list holds nothing");

    Fake broken;
    broken.q[LIST] = ENTRY;
    CHECK(!le::find(broken, LIST, KEY).found, "an item whose key bytes do not read ends the walk");

    Fake endless;
    for (size_t i = 0; i < le::MAX_ENTRIES + 8; i++)
        endless.item(LIST, i, 0x40000000 + i * 0x100, 0x00010000);
    le::Search capped = le::find(endless, LIST, KEY);
    CHECK(!capped.found && capped.read == le::MAX_ENTRIES, "a list that never ends is cut at the cap");

    CHECK(le::resume_matches(le::RESUME_CODE), "the proven exit bytes are accepted");
    uint8_t other[sizeof le::RESUME_CODE];
    std::memcpy(other, le::RESUME_CODE, sizeof other);
    other[3] ^= 1;
    CHECK(!le::resume_matches(other), "any other bytes at the resume point are refused");

    std::string line = le::skipped(KEY, 16);
    CHECK(line.find("driver 00230005") != std::string::npos && line.find("16 entrant(s)") != std::string::npos,
          "the skip line names the driver and the list length");

    le::Tally tally;
    int logged = 0;
    for (int i = 0; i < 10; i++)
        logged += tally.first() ? 1 : 0;
    CHECK(logged == le::LOG_LIMIT, "only the first skips are logged");
    CHECK(tally.skipped.load() == 10, "every skip is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
