#include "core/guards/cars/tyre_compounds_logic.hpp"
#include "core/guards/cars/tyre_slots_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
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

namespace tc = runtime::tyre_compounds;
namespace ts = runtime::tyre_slots;

static std::map<uint64_t, uint8_t> memory;

static bool read(uint64_t address, void *out, std::size_t n, void *)
{
    for (std::size_t i = 0; i < n; i++) {
        auto it = memory.find(address + i);
        if (it == memory.end())
            return false;
        static_cast<uint8_t *>(out)[i] = it->second;
    }
    return true;
}

template <class T> static void put(uint64_t address, T value)
{
    uint8_t bytes[sizeof value];
    std::memcpy(bytes, &value, sizeof value);
    for (std::size_t i = 0; i < sizeof value; i++)
        memory[address + i] = bytes[i];
}

template <class T> static T take(uint64_t address)
{
    T value{};
    if (!read(address, &value, sizeof value, nullptr)) {
        printf("FAIL: the builder reads unmapped memory at 0x%llx\n", static_cast<unsigned long long>(address));
        failures++;
    }
    return value;
}

// The stat ids of the game's tyres.physical_compounds.
enum Id : uint32_t { INTER = 7, WET = 8, F2_SS = 11, F2_S = 12, F2_M = 13, F2_H = 14, F2_WET = 15, C5, C4, C3, C2, C1, C0, C6 };

constexpr uint64_t PHYSICAL = 0x10000, PHYSICAL_SIZE = 0x28, VISUAL = 0x20000, VISUAL_SIZE = 0x58;
constexpr uint32_t F1_MODE = 1u << 20, F2_MODE = 1u << 1, S2024 = 1u << 6, S2025 = 1u << 7, S2026 = 1u << 8;
constexpr uint32_t WEEKEND = 1, SPRINT = 2;

static uint64_t physical(uint32_t id) { return PHYSICAL + id * PHYSICAL_SIZE; }
static uint32_t bit(uint32_t id) { return 1u << id; }

static uint64_t at_next = 0x100000;
static uint64_t room(uint64_t size)
{
    uint64_t at = at_next;
    at_next += (size + 0xff) & ~uint64_t(0xff);
    return at;
}

static uint64_t compound_class(uint32_t modes, uint32_t seasons, const std::array<uint32_t, 5> &options)
{
    uint64_t cls = room(0x1f0), list[2] = {room(0x200), room(0x200)}, end[2] = {list[0], list[1]};
    uint32_t all = 0;
    for (uint32_t o : options)
        all |= o;
    for (uint32_t id = 0; id < 32; id++)
        if (all & bit(id))
            for (int side = 0; side < 2; side++) {
                put<uint64_t>(end[side], side ? VISUAL + id * VISUAL_SIZE : physical(id));
                put<uint32_t>(end[side] + 8, bit(id));
                end[side] += 0x10;
            }
    put<uint32_t>(cls + tc::CLASS_MODES, modes);
    put<uint32_t>(cls + tc::CLASS_SEASONS, seasons);
    put<uint64_t>(cls + tc::CLASS_PHYSICAL_BEGIN, list[0]);
    put<uint64_t>(cls + tc::CLASS_PHYSICAL_END, end[0]);
    put<uint64_t>(cls + 0x170, list[1]);
    put<uint64_t>(cls + 0x178, end[1]);
    for (std::size_t i = 0; i < 5; i++) {
        put<uint32_t>(cls + tc::CLASS_OPTIONS + i * 4, options[i]);
        put<uint32_t>(cls + 0x1bc + i * 4, options[i]);
    }
    return cls;
}

struct Set {
    uint32_t modes, seasons, formats;
    std::vector<std::array<int, 3>> tracks;
};

constexpr std::array<int, 3> NO_TRACK = {-2, -2, -2};

static std::vector<std::vector<uint64_t>> rows;

static uint64_t track_data(const std::vector<Set> &sets)
{
    uint64_t system = room(0x80), list = room(sets.size() * tc::SET_STRIDE);
    rows.clear();
    for (std::size_t s = 0; s < sets.size(); s++) {
        uint64_t set = list + s * tc::SET_STRIDE, items = room(sets[s].tracks.size() * tc::TRACK_STRIDE);
        rows.emplace_back();
        for (std::size_t t = 0; t < sets[s].tracks.size(); t++) {
            uint64_t row = 0;
            if (sets[s].tracks[t] != NO_TRACK) {
                uint64_t record = room(8);
                row = room(0x60);
                put<uint8_t>(record + tc::RECORD_INDEX, uint8_t(t));
                put<uint64_t>(row, record);
                for (std::size_t i = 0; i < 3; i++) {
                    int id = sets[s].tracks[t][i];
                    put<uint64_t>(row + tc::TRACK_COMPOUNDS + i * 8, id < 0 ? 0 : physical(uint32_t(id)));
                }
            }
            put<uint64_t>(items + t * tc::TRACK_STRIDE + tc::TRACK_AT, row);
            rows.back().push_back(row);
        }
        put<uint64_t>(set + tc::SET_TRACKS_BEGIN, items);
        put<uint64_t>(set + tc::SET_TRACKS_END, items + sets[s].tracks.size() * tc::TRACK_STRIDE);
        put<uint32_t>(set + tc::SET_MODES, sets[s].modes);
        put<uint32_t>(set + tc::SET_SEASONS, sets[s].seasons);
        put<uint32_t>(set + tc::SET_FORMATS, sets[s].formats);
    }
    put<uint64_t>(system + tc::SYSTEM_SETS_BEGIN, list);
    put<uint64_t>(system + tc::SYSTEM_SETS_END, list + sets.size() * tc::SET_STRIDE);
    return system;
}

// The game's builder (0x14f463120), step by step.
static std::vector<ts::Slot> build(uint64_t cls, const tc::Compounds &selection)
{
    std::vector<ts::Slot> slots;
    auto join = [&](uint64_t field, uint32_t ids) {
        uint32_t out = 0;
        for (uint64_t at = take<uint64_t>(cls + field), end = take<uint64_t>(cls + field + 8); at != end; at += 0x10)
            if (ids >> (take<uint32_t>(take<uint64_t>(at)) & 0x1f) & 1)
                out |= take<uint32_t>(at + 8);
        return out;
    };
    for (uint32_t option = 0; option < 5; option++) {
        uint32_t next = take<uint32_t>(cls + 0x1a8 + option * 4), seen = take<uint32_t>(cls + 0x1bc + option * 4), own, visual;
        if (!next)
            continue;
        if (option < 3 && __builtin_popcount(next) > 1 && selection[option])
            next = 1u << (take<uint8_t>(selection[option]) & 0x1f);
        do {
            visual = seen;
            own = next;
            seen = join(0x190, own) & visual;
            next = join(0x170, seen) & own;
        } while (visual != seen || own != next);
        if (own || visual)
            slots.push_back({option, own ? physical(uint32_t(__builtin_ctz(own))) : 0,
                             visual ? VISUAL + uint32_t(__builtin_ctz(visual)) * VISUAL_SIZE : 0});
    }
    return slots;
}

static tc::Compounds stock(uint64_t row)
{
    tc::Compounds c{};
    read(row + tc::TRACK_COMPOUNDS, c.data(), sizeof c, nullptr);
    return c;
}

static std::vector<ts::Slot> guarded(uint64_t cls, uint64_t row, uint64_t system)
{
    return build(cls, tc::choose(cls, row + tc::TRACK_COMPOUNDS, system, read, nullptr).compounds);
}

static uint64_t physical_for(const std::vector<ts::Slot> &slots, uint32_t option)
{
    int at = ts::find(slots.data(), slots.size(), option);
    return at < 0 ? 0 : slots[std::size_t(at)].physical;
}

static bool same(const std::vector<ts::Slot> &a, const std::vector<ts::Slot> &b)
{
    if (a.size() != b.size())
        return false;
    for (std::size_t i = 0; i < a.size(); i++)
        if (a[i].option != b[i].option || a[i].physical != b[i].physical || a[i].visual != b[i].visual)
            return false;
    return true;
}

int main()
{
    for (uint32_t id = 0; id < 32; id++) {
        put<uint32_t>(physical(id), id);
        put<uint32_t>(VISUAL + id * VISUAL_SIZE, id);
    }
    const uint32_t f2_dry = bit(F2_SS) | bit(F2_S) | bit(F2_M) | bit(F2_H);
    const uint32_t f1_dry = bit(C0) | bit(C1) | bit(C2) | bit(C3) | bit(C4) | bit(C5) | bit(C6);
    const uint64_t f2_2024 = compound_class(F2_MODE, S2024, {0, f2_dry, f2_dry, 0, bit(F2_WET)});
    const uint64_t f1_26 = compound_class(F1_MODE, S2026, {f1_dry, f1_dry, f1_dry, bit(INTER), bit(WET)});
    const uint64_t system = track_data({
        {F1_MODE, S2026, WEEKEND, {{C3, C2, C1}, {C5, C4, C3}, NO_TRACK, {C4, C3, C2}}},
        {F2_MODE, S2025, WEEKEND | SPRINT, {{-1, F2_SS, F2_S}, {-1, F2_SS, F2_S}, NO_TRACK, NO_TRACK}},
        {F2_MODE, S2024, WEEKEND | SPRINT, {{-1, F2_S, F2_H}, {-1, F2_SS, F2_M}, NO_TRACK, NO_TRACK}},
    });
    const uint64_t bahrain = rows[0][0], jeddah = rows[0][1], added = rows[0][3];

    auto before = build(f2_2024, stock(bahrain));
    CHECK(before.size() == 1 && before[0].option == 4 && before[0].physical == physical(F2_WET),
          "reports 10681 to 10684: an F2 2024 class under F1 track data is built with its Wet slot alone");
    CHECK(physical_for(before, 0) == 0, "the lap time estimate's option 0 finds no slot in that table, the crash");

    auto after = guarded(f2_2024, bahrain, system);
    CHECK(after.size() == 3 && after[0].option == 1 && after[1].option == 2 && after[2].option == 4,
          "with the guard the same class has Medium, Harder and Wet");
    CHECK(physical_for(after, 1) == physical(F2_S) && physical_for(after, 2) == physical(F2_H),
          "with the compounds the F2 2024 track data names at that track");
    bool all = true;
    for (uint32_t option = 0; option < 5; option++)
        all = all && physical_for(after, option) != 0;
    CHECK(all, "every option of an F1 allocation finds a slot");
    CHECK(physical_for(after, 0) == physical(F2_S) && physical_for(after, 3) == physical(F2_WET),
          "Softer runs the Medium compound and Intermediate the Wet one, as in an F2 session");
    CHECK(same(after, build(f2_2024, stock(rows[2][0]))), "the table is the one an F2 2024 session builds at that track");
    CHECK(same(guarded(f2_2024, jeddah, system), build(f2_2024, stock(rows[2][1]))), "and at another track");
    CHECK(same(guarded(f2_2024, bahrain, system), after), "the same class and track always build the same table");

    CHECK(same(guarded(f2_2024, added, system), build(f2_2024, stock(rows[2][0]))),
          "a track the class's data does not have takes its first track, as the game does");

    auto blind = guarded(f2_2024, bahrain, 0);
    CHECK(blind.size() == 3 && physical_for(blind, 1) == physical(F2_SS) && physical_for(blind, 2) == physical(F2_SS),
          "without the track data each dry option takes the class's first compound");

    for (uint64_t row : {bahrain, jeddah, added}) {
        auto c = tc::choose(f1_26, row + tc::TRACK_COMPOUNDS, system, read, nullptr);
        CHECK(!c.dropped && c.compounds == stock(row), "an F1 class keeps the track's own compounds");
    }
    auto f2 = tc::choose(f2_2024, rows[2][0] + tc::TRACK_COMPOUNDS, system, read, nullptr);
    CHECK(!f2.dropped && f2.compounds == stock(rows[2][0]), "an F2 class in an F2 session keeps the track's own compounds");

    const uint64_t classic = compound_class(F2_MODE, S2024, {0, bit(9), 0, 0, bit(10)});
    CHECK(!tc::choose(classic, bahrain + tc::TRACK_COMPOUNDS, system, read, nullptr).dropped,
          "a class with one compound per option, which the game never narrows, is left alone");

    const uint64_t mixed = compound_class(F2_MODE, S2024, {bit(C3) | bit(C4), f2_dry, 0, 0, bit(F2_WET)});
    auto part = tc::choose(mixed, bahrain + tc::TRACK_COMPOUNDS, system, read, nullptr);
    CHECK(part.dropped == 2 && part.compounds[0] == physical(C3) && part.compounds[1] == physical(F2_S),
          "only the option the class has no compound for is replaced");

    const uint64_t own_mode = compound_class(F1_MODE, S2026, {0, f2_dry, f2_dry, 0, bit(F2_WET)});
    auto none = tc::choose(own_mode, bahrain + tc::TRACK_COMPOUNDS, system, read, nullptr);
    CHECK(none.dropped == 6 && none.replaced == 0 && !none.compounds[1] && !none.compounds[2],
          "a class whose own track data names compounds it lacks falls back to its first compound");

    CHECK(!tc::choose(0, bahrain + tc::TRACK_COMPOUNDS, system, read, nullptr).dropped, "no class changes nothing");
    CHECK(!tc::choose(0x9000000, bahrain + tc::TRACK_COMPOUNDS, system, read, nullptr).dropped,
          "an unreadable class changes nothing");
    CHECK(tc::choose(f2_2024, bahrain + tc::TRACK_COMPOUNDS, 0x9000000, read, nullptr).replaced == 0,
          "an unreadable track data system leaves the class's first compound");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
