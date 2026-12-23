#include "core/guards/session/overtake_log_logic.hpp"

#include <cstdio>
#include <cstring>
#include <vector>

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

namespace ol = runtime::overtake_log;

struct Log {
    std::vector<std::vector<ol::Entry>> entries;
    std::vector<ol::List> lists;

    explicit Log(const std::vector<uint64_t> &counts, size_t n = ol::GAME_LISTS) : entries(n), lists(n)
    {
        for (size_t i = 0; i < n; i++) {
            entries[i].resize(i < counts.size() ? size_t(counts[i]) : 0);
            for (size_t k = 0; k < entries[i].size(); k++)
                entries[i][k] = {uint8_t(i), uint32_t(k), 0, 0};
            ol::Entry *p = entries[i].data();
            lists[i] = {entries[i].size(), nullptr, p, p + entries[i].size(), p + entries[i].size()};
        }
    }
};

// The game's keyframe writer: what it writes for a table of lists.
static std::vector<uint8_t> game_writes(const ol::List *lists, size_t n)
{
    std::vector<uint8_t> out;
    auto put = [&](const void *p, size_t size) {
        const auto *b = static_cast<const uint8_t *>(p);
        out.insert(out.end(), b, b + size);
    };
    const uint64_t count = n;
    put(&count, 8);
    for (size_t i = 0; i < n; i++) {
        put(&lists[i].count, 8);
        for (uint64_t k = 0; k < lists[i].count; k++) {
            put(&lists[i].begin[k].other, 1);
            put(&lists[i].begin[k].a, 12);
        }
    }
    return out;
}

static uint64_t sum(const ol::List *lists, size_t n)
{
    uint64_t s = 0;
    for (size_t i = 0; i < n; i++)
        s += lists[i].count;
    return s;
}

int main()
{
    const size_t n = ol::GAME_LISTS;
    ol::List table[ol::MAX_LISTS];
    uint64_t entries = 0, per_car = 0;

    CHECK(ol::state_bytes(n, 0) == 216, "an empty log is a count of the lists and 26 counts");
    CHECK(ol::entry_limit(n) == 5024, "5024 overtakes fit a 16 bit size");
    CHECK(ol::state_bytes(n, 5024) <= 0xffff && ol::state_bytes(n, 5025) > 0xffff, "one more does not");
    CHECK(ol::entry_limit(ol::MAX_LISTS) * ol::ENTRY_BYTES + 8 * (1 + ol::MAX_LISTS) <= 0xffff, "64 lists stay within 16 bits");

    Log quiet({3, 0, 12, 7});
    CHECK(!ol::limit(quiet.lists.data(), n, table, entries, per_car), "a normal race runs the game's code on its own lists");
    std::vector<uint64_t> full(22, 228);
    full[0] += 5024 - 22 * 228;
    Log edge(full);
    CHECK(sum(edge.lists.data(), n) == 5024 && !ol::limit(edge.lists.data(), n, table, entries, per_car),
          "a log of exactly the limit is left alone");
    full[1]++;
    Log over(full);
    CHECK(ol::limit(over.lists.data(), n, table, entries, per_car) && entries == 5025 && sum(table, n) <= 5024,
          "one entry more is limited");

    std::vector<uint64_t> oval(22, 459);
    oval[21] += 10115 - 22 * 459;
    Log race(oval);
    CHECK(game_writes(race.lists.data(), n).size() > 0x20250, "the race of room F1-6DYZ4E reached the crashed global");
    CHECK(ol::limit(race.lists.data(), n, table, entries, per_car) && entries == 10115 && per_car == 228,
          "its log is limited to 228 overtakes a car");
    const std::vector<uint8_t> state = game_writes(table, n);
    CHECK(state.size() <= 0xffff && state.size() == ol::state_bytes(n, sum(table, n)), "the state has a size of 16 bits");
    CHECK(sum(race.lists.data(), n) == 10115 && race.lists[21].end == race.lists[21].begin + oval[21],
          "the race keeps every overtake");
    bool first = true;
    for (size_t i = 0; i < n; i++)
        first = first && table[i].begin == race.lists[i].begin && table[i].count <= race.lists[i].count;
    CHECK(first, "every car keeps its first overtakes");

    Log uneven({9000, 10, 3, 4000});
    CHECK(ol::limit(uneven.lists.data(), n, table, entries, per_car) && table[1].count == 10 && table[2].count == 3 &&
              table[0].count == per_car && table[3].count == per_car && 2 * per_car + 13 <= 5024 && 2 * (per_car + 1) + 13 > 5024,
          "a car with few overtakes keeps them all and the others share the rest");

    ol::List frame[ol::MAX_LISTS];
    uint64_t frame_level = 0;
    ol::limit(race.lists.data(), n, table, entries, per_car);
    ol::limit(race.lists.data(), n, frame, entries, frame_level);
    bool same = true;
    for (size_t i = 0; i < n; i++)
        same = same && frame[i].count == table[i].count;
    CHECK(same, "a frame and a keyframe of the same moment hold the same counts");
    bool grows = true;
    for (uint64_t add = 1; add <= 500; add++) {
        std::vector<uint64_t> later = oval;
        later[add % 22] += add;
        Log next(later);
        ol::limit(next.lists.data(), n, frame, entries, frame_level);
        for (size_t i = 0; i < n; i++)
            grows = grows && frame[i].count <= table[i].count;
    }
    CHECK(grows, "a later frame's count never points past the entries of the keyframe before it");

    Log rewound({6000, 100});
    rewound.lists[0].count = 5500;
    CHECK(ol::limit(rewound.lists.data(), n, table, entries, per_car) && table[0].count <= 5500,
          "a list a flashback set back is limited");
    ol::trim(rewound.lists.data(), n);
    CHECK(rewound.lists[0].end == rewound.lists[0].begin + 5500 && rewound.lists[1].end == rewound.lists[1].begin + 100,
          "and is cut to its count, as the game's writer does");
    Log ahead({10, 20});
    ahead.lists[0].count = 9000;
    CHECK(ol::limit(ahead.lists.data(), n, table, entries, per_car) && table[0].count == 10,
          "a count past the end of its list is lowered to the entries it has");
    ol::trim(ahead.lists.data(), n);
    CHECK(ahead.lists[0].count == 10 && ahead.lists[0].end == ahead.lists[0].begin + 10 && ahead.lists[1].count == 20,
          "and the live count too, as the game's writer does");
    CHECK(!ol::limit(race.lists.data(), 25, table, entries, per_car) &&
              !ol::limit(race.lists.data(), 65, table, entries, per_car),
          "a table of another size runs the game's code");

    const uint64_t base = 0x146cc6ec0;
    CHECK(!ol::too_large(base + 0xffff, base) && ol::too_large(base + 0x10000, base),
          "a keyframe state past 16 bits is left out");
    CHECK(!ol::too_large(base, base) && !ol::too_large(base - 1, base), "an empty one is not");
    CHECK(ol::limited_line(10115, n, 228) ==
              "[replay] overtake log: 10115 overtakes need 131711 bytes of replay state, more than the 65535 a replay can hold; "
              "replay and flashback keep the first 228 of each car",
          "the limit's line names the overtakes, the bytes and what is kept");
    CHECK(ol::dropped_line("SessionEventsLog", 70000, 22) ==
              "[replay] keyframe: SessionEventsLog wrote 70000 bytes with 22 cars in the session, more than the 65535 a replay "
              "can hold; its state is left out of this keyframe",
          "the drop's line names the recordable, its size and the cars");
    CHECK(ol::dropped_line("", 70000, -1).find("? wrote 70000 bytes with ? cars") != std::string::npos, "or a question mark");
    ol::Once once;
    CHECK(once.enter() && !once.enter() && (once.leave(), once.enter()), "the limit logs once until a log fits again");

    printf("%d failure(s)\n", failures);
    return failures != 0;
}
