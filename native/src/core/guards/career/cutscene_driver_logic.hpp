#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

// Which callers of Game_Entrants_FindDriverStatIdByEntrant read its result without a check, which other driver of the
// scene stands in for one with no record, and when that is logged; cutscene_driver_guard.cpp reads the game.

namespace runtime::cutscene_driver {

constexpr int NO_SLOT = -1;
constexpr uint8_t NO_CAR = 0xff;
constexpr uint64_t MAX_SLOTS = 64;
constexpr size_t AFTER_BYTES = 16;

// True when the code at a return address from the lookup reads the record without testing it: the 12 such calls of the
// celebration, parc ferme, podium and TV screen scripts, by what each does next. A pattern byte of -1 is any byte.
inline bool unchecked(const uint8_t *after)
{
    static constexpr int16_t READ_ID[] = {0x8b, 0x10};
    static constexpr int16_t SCREEN_FIRST[] = {0x48, 0x89, 0xc7, 0x48, 0x89, 0xf1, 0xba, 0x01, 0x00, 0x00, 0x00};
    static constexpr int16_t SCREEN_SECOND[] = {0x48, 0x89, 0xc3, 0x48, 0x89, 0xf1, 0xba, 0x02, 0x00, 0x00, 0x00};
    static constexpr int16_t READ_BYTE[] = {0x48, 0x8b, 0x0d, -1, -1, -1, -1, 0x48, 0x8b, 0x89, -1, -1, 0x00, 0x00, 0x0f, 0xb6};
    auto is = [after](const int16_t *pattern, size_t n) {
        for (size_t i = 0; i < n; ++i)
            if (pattern[i] >= 0 && after[i] != pattern[i])
                return false;
        return true;
    };
    return is(READ_ID, sizeof READ_ID / 2) || is(SCREEN_FIRST, sizeof SCREEN_FIRST / 2) ||
           is(SCREEN_SECOND, sizeof SCREEN_SECOND / 2) || is(READ_BYTE, sizeof READ_BYTE / 2);
}

// One place of the scene's order: whether the session holds an entrant for its car, and that entrant's record.
struct Car {
    bool present = false;
    uint8_t vehicle = NO_CAR;
    uint64_t record = 0;
};

struct Pick {
    uint64_t record = 0;
    int slot = NO_SLOT;
    uint8_t vehicle = NO_CAR;
    uint64_t missing = 0, cars = 0;
};

// The record of the next place after `asked`, going round, whose own entrant has one. `car(slot)` answers for a place
// of the scene's order; a place without a present entrant is never asked for a record by the guard.
template <class Lookup> Pick pick(uint64_t asked, uint64_t count, Lookup car)
{
    Pick p;
    if (count > MAX_SLOTS)
        return p;
    for (uint64_t step = 1; step <= count; ++step) {
        const uint64_t slot = (asked + step) % count;
        const Car c = car(slot);
        if (!c.present)
            continue;
        ++p.cars;
        if (!c.record)
            ++p.missing;
        else if (!p.record && slot != asked) {
            p.record = c.record;
            p.slot = int(slot);
            p.vehicle = c.vehicle;
        }
    }
    return p;
}

// A scene asks each frame or several times over; it is logged once, and again only after QUIET_MS without asking.
struct Scenes {
    static constexpr size_t KEPT = 8;
    static constexpr uint64_t QUIET_MS = 60000;
    struct Seen {
        uint64_t script = 0, at = 0;
    } seen[KEPT];
    size_t next = 0;

    bool first(uint64_t script, uint64_t now)
    {
        for (Seen &s : seen)
            if (s.script == script && s.at) {
                const bool again = now - s.at >= QUIET_MS;
                s.at = now;
                return again;
            }
        seen[next] = {script, now ? now : 1};
        next = (next + 1) % KEPT;
        return true;
    }
};

struct Asked {
    uint64_t slot = 0, caller_rva = 0;
    uint8_t vehicle = NO_CAR, domain = 0;
    uint16_t id = 0;
    bool entrant = false;
};

inline std::string line(const Asked &a, const Pick &p)
{
    char who[96], head[256], tail[256];
    if (a.entrant)
        snprintf(who, sizeof who, "car %u (entrant driver type %u, id %u)", a.vehicle, a.domain, a.id);
    else
        snprintf(who, sizeof who, "car %u (no entrant read)", a.vehicle);
    snprintf(head, sizeof head,
             "[cutscene] driver guard: the scene at F1_25.exe+0x%llx asked for place %llu, %s, which has no driver record",
             (unsigned long long)a.caller_rva, (unsigned long long)a.slot + 1, who);
    if (p.record)
        snprintf(tail, sizeof tail, "; car %u's driver stands in, so the scene may show another driver", p.vehicle);
    else
        snprintf(tail, sizeof tail, "; no other car of the scene has one, so nothing stands in");
    char count[96];
    snprintf(count, sizeof count, " (%llu of %llu cars have no driver record)", (unsigned long long)p.missing,
             (unsigned long long)p.cars);
    return std::string(head) + tail + count;
}

}
