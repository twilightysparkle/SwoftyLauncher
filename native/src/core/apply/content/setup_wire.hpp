#pragma once

#include <algorithm>
#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <span>
#include <string>
#include <vector>

#include "core/apply/content/setup_steps.hpp"
#include "core/runtime/hashing.hpp"

// How the game sends car setups to the other players of a session (F1CarSetupDataManagerBase, Steam 1.0.145). One car is
//   3 bits   the preset (0 to 5)
//   1 bit    the custom setup flag
//   42 times the slider's step in as many bits as its steps cell + 1 needs, then its lock bit
// and the width comes from the car_setup.sliders steps cells of the game that writes, and again of the game that reads. A
// setup layout that changes a steps cell therefore changes the message: two games that do not have the same layout on at
// that moment read every car after the first out of step. A car has the same size as every other car of its message, so
// the length of the message says which cells the sender had. Pure, for the host test.
//
// serialize():      8 bits version (0), 8 bits count, then per car 14 bits driver number, 2 bits driver kind, the car
// sendNetMessage(): 16 bits driver number and kind, the car

namespace swofty_core::apply::content {

inline constexpr uint32_t WIRE_PRESET_BITS = 3, WIRE_ID_BITS = 16, WIRE_KINDS = 3;

inline constexpr uint32_t wire_width(int steps) { return steps < 0 ? 1 : uint32_t(std::bit_width(uint32_t(steps) + 1)); }

inline constexpr uint32_t wire_car_bits(const SetupSteps &steps)
{
    uint32_t bits = WIRE_PRESET_BITS + 1;
    for (int s : steps)
        bits += wire_width(s) + 1;
    return bits;
}

struct WireTable {
    std::string name;
    SetupSteps steps{};
};

// The game's bit buffer as it reads: `total` bits in `data`, the next one at `at`, the lowest bit of a byte first.
struct WireBits {
    std::span<const uint8_t> data;
    uint32_t total = 0, at = 0;

    bool has(uint32_t at_bit, uint32_t n) const
    {
        return uint64_t(at_bit) + n <= total && uint64_t(at_bit) + n <= uint64_t(data.size()) * 8;
    }
    uint32_t read(uint32_t at_bit, uint32_t n) const
    {
        uint32_t v = 0;
        for (uint32_t i = 0; i < n; i++)
            v |= uint32_t((data[(at_bit + i) / 8] >> ((at_bit + i) % 8)) & 1) << i;
        return v;
    }
};

enum class WireRead { own, other, drop };

struct WireChoice {
    WireRead read = WireRead::drop;
    size_t table = 0;
};

// Every driver kind of the message is one of the game's three; a kind of 3 is what a message read out of step gives.
inline bool wire_kinds_ok(const WireBits &b, uint32_t first, uint32_t count, uint32_t car_bits)
{
    for (uint32_t i = 0; i < count; i++) {
        uint32_t at = first + i * (WIRE_ID_BITS + car_bits);
        if (!b.has(at, WIRE_ID_BITS + car_bits) || b.read(at + 14, 2) >= WIRE_KINDS)
            return false;
    }
    return true;
}

// tables[0] are this game's cells. The table whose cars end exactly where the message ends is the sender's; this game's
// go first when more than one does. When none does, this game's cells are kept as long as the message holds that many
// cars with a real driver kind, as the game itself would read it, and otherwise the message is dropped.
inline WireChoice choose_bulk(const WireBits &b, std::span<const WireTable> tables)
{
    if (tables.empty())
        return {};
    if (!b.has(b.at, 16) || b.read(b.at, 8) != 0)
        return {WireRead::own, 0};
    uint32_t count = b.read(b.at + 8, 8), first = b.at + 16;
    if (!count)
        return {WireRead::own, 0};
    for (size_t i = 0; i < tables.size(); i++) {
        uint32_t car = wire_car_bits(tables[i].steps);
        if (uint64_t(first) + uint64_t(count) * (WIRE_ID_BITS + car) == b.total && wire_kinds_ok(b, first, count, car))
            return {i ? WireRead::other : WireRead::own, i};
    }
    if (wire_kinds_ok(b, first, count, wire_car_bits(tables[0].steps)))
        return {WireRead::own, 0};
    return {};
}

inline WireChoice choose_car(const WireBits &b, std::span<const WireTable> tables)
{
    if (tables.empty())
        return {};
    for (size_t i = 0; i < tables.size(); i++)
        if (uint64_t(b.at) + wire_car_bits(tables[i].steps) == b.total)
            return {i ? WireRead::other : WireRead::own, i};
    if (b.has(b.at, wire_car_bits(tables[0].steps)))
        return {WireRead::own, 0};
    return {};
}

inline void add_wire_table(std::vector<WireTable> &tables, WireTable t)
{
    for (const auto &have : tables)
        if (have.steps == t.steps)
            return;
    tables.push_back(std::move(t));
}

// A number of the game's own steps and of the ids and steps of the layouts, whatever their order; never 0. Two games with the
// same number read each other's messages.
inline uint32_t wire_tables_print(const SetupSteps &stock, std::vector<WireTable> layouts)
{
    std::sort(layouts.begin(), layouts.end(),
              [](const WireTable &a, const WireTable &b) { return a.name != b.name ? a.name < b.name : a.steps < b.steps; });
    std::string text;
    auto add = [&](const std::string &name, const SetupSteps &steps) {
        text += name + '\n';
        for (int s : steps)
            text += std::to_string(s) + ' ';
        text += '\n';
    };
    add({}, stock);
    for (const auto &t : layouts)
        add(t.name, t.steps);
    const uint32_t print = ::runtime::fnv32(text);
    return print ? print : 1;
}

}
