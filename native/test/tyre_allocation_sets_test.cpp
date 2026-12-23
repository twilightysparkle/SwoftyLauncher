#include "core/guards/session/tyre_allocation_sets_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <vector>

namespace tas = runtime::tyre_allocation_sets;

int failures = 0;

void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

std::map<uint64_t, uint8_t> memory;

bool read(uint64_t address, void *out, size_t n, void *)
{
    for (size_t i = 0; i < n; i++) {
        auto it = memory.find(address + i);
        if (it == memory.end())
            return false;
        static_cast<uint8_t *>(out)[i] = it->second;
    }
    return true;
}

template <class T> void put(uint64_t address, T value)
{
    uint8_t bytes[sizeof value];
    std::memcpy(bytes, &value, sizeof value);
    for (size_t i = 0; i < sizeof value; i++)
        memory[address + i] = bytes[i];
}

void allocation(uint64_t at, uint32_t key, uint32_t preset, std::vector<uint32_t> sets)
{
    put<uint32_t>(at + tas::KEY, key);
    put<uint32_t>(at + tas::PRESET, preset);
    for (int g = 0; g < tas::GROUPS; g++) {
        uint64_t begin = 0x100000 + g * 0x10000;
        put<uint64_t>(at + tas::GROUP_BEGIN + g * tas::GROUP_STRIDE, begin);
        put<uint64_t>(at + tas::GROUP_END + g * tas::GROUP_STRIDE, begin + sets[g] * tas::SET_STRIDE);
    }
}

int main()
{
    constexpr uint64_t COMPONENT = 0x1000, LIST = 0x2000;
    put<uint64_t>(COMPONENT + tas::COMPONENT_LIST, LIST);
    put<uint64_t>(COMPONENT + tas::COMPONENT_LIST_END, LIST + 2 * tas::LIST_STRIDE);
    put<uint64_t>(LIST + tas::LIST_ALLOCATION, 0x3000);
    put<uint64_t>(LIST + tas::LIST_STRIDE + tas::LIST_ALLOCATION, 0x4000);
    allocation(0x3000, 54u << 16, 2, {0, 0, 0, 4, 4});
    allocation(0x4000, 81u << 16, 1, {8, 3, 2, 4, 3});

    auto field = tas::read_field(COMPONENT, read, nullptr);
    expect(field.size() == 2, "both allocations are read");
    expect(field[0].id() == 54 && field[0].driver() == 0 && field[0].preset == 2, "the key and preset type are read");
    expect(tas::groups_text(field[0]) == "0/0/0/4/4", "the sets per group");
    expect(tas::without_dry(field) == 1, "one allocation has no dry sets");
    expect(tas::refillable(field, field[0]), "the empty one is refilled");
    expect(!tas::refillable(field, field[1]), "one with sets is never touched");
    expect(tas::preset_counts_text(field) == "0/1/1/0", "the preset types of the field");

    allocation(0x4000, 81u << 16, 1, {0, 0, 0, 4, 3});
    field = tas::read_field(COMPONENT, read, nullptr);
    expect(!tas::refillable(field, field[0]), "a field without any dry set is left alone");

    expect(tas::refill_presets(2) == std::vector<uint32_t>({2, 1}), "its own preset, then the balanced one");
    expect(tas::refill_presets(0) == std::vector<uint32_t>({0, 1}), "the softer preset, then the balanced one");
    expect(tas::refill_presets(1) == std::vector<uint32_t>({1}), "the balanced preset once");
    expect(tas::refill_presets(7) == std::vector<uint32_t>({1}), "an unknown preset type takes the balanced one");

    put<uint64_t>(COMPONENT + tas::COMPONENT_LIST_END, LIST - 1);
    expect(tas::read_field(COMPONENT, read, nullptr).empty(), "a broken list reads as no allocations");
    return failures != 0;
}
