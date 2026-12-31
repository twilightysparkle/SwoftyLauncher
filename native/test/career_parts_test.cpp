// Walks the exported career structs over bytes laid out at the game's own offsets and strides.
#include <swofty/game/career.hpp>

#include <cstdio>
#include <cstring>

namespace g = swofty::game;

static int failures;

#define CHECK(x)                                                                                                                 \
    do {                                                                                                                         \
        if (!(x)) {                                                                                                              \
            std::printf("FAIL %d: %s\n", __LINE__, #x);                                                                          \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

template <class T> static void put(uint8_t *at, T value) { std::memcpy(at, &value, sizeof value); }

alignas(16) static uint8_t records[2 * 0xa60];
alignas(16) static uint8_t holders[2][2][0x48];
alignas(16) static uint8_t units[2][2][2 * 0x10];
alignas(16) static uint8_t seasons[2 * 0x10];

int main()
{
    for (int r = 0; r < 2; r++) {
        put<uint32_t>(records + r * 0xa60, 100 + r);
        put<uint32_t>(records + r * 0xa60 + 4, 200 + r);
        for (int p = 0; p < 2; p++) {
            put<uint8_t *>(records + r * 0xa60 + 0x10 + p * 0x10 + 8, holders[r][p]);
            put<uint8_t *>(holders[r][p] + 0x8, units[r][p]);
            put<uint8_t *>(holders[r][p] + 0x10, units[r][p] + sizeof units[r][p]);
            for (int u = 0; u < 2; u++) {
                put<float>(units[r][p] + u * 0x10 + 4, float(r * 4 + p * 2 + u));
                put<float>(units[r][p] + u * 0x10 + 8, float(10 + r * 4 + p * 2 + u));
            }
        }
    }

    auto *record = reinterpret_cast<g::EnginePartsRecord *>(records);
    for (int r = 0; r < 2; r++, ++record) {
        CHECK(record->driver == 100u + r);
        CHECK(record->team == 200u + r);
        for (int p = 0; p < 2; p++) {
            g::EnginePartHolder *holder = record->parts[p].holder;
            CHECK(reinterpret_cast<uint8_t *>(holder) == holders[r][p]);
            if (reinterpret_cast<uint8_t *>(holder) != holders[r][p])
                continue;
            CHECK(holder->units_end - holder->units_begin == 2);
            for (int u = 0; u < 2; u++) {
                CHECK(holder->units_begin[u].wear == float(r * 4 + p * 2 + u));
                CHECK(holder->units_begin[u].laps == float(10 + r * 4 + p * 2 + u));
            }
        }
    }

    for (int s = 0; s < 2; s++) {
        put<int64_t>(seasons + s * 0x10, 1000 + s);
        put<int64_t>(seasons + s * 0x10 + 8, 2000 + s);
    }
    auto *season = reinterpret_cast<g::CareerSeasonDates *>(seasons);
    for (int s = 0; s < 2; s++) {
        CHECK(season[s].start == 1000 + s);
        CHECK(season[s].end == 2000 + s);
    }

    if (!failures)
        std::printf("career parts: ok\n");
    return failures ? 1 : 0;
}
