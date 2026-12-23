#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace runtime::tyre_allocation_sets {

constexpr uint64_t COMPONENT_LIST = 0x2b0, COMPONENT_LIST_END = 0x2b8;
constexpr uint64_t LIST_STRIDE = 0x10, LIST_ALLOCATION = 0x8;
constexpr uint64_t KEY = 0x0, PRESET = 0x4, GROUP_BEGIN = 0x20, GROUP_END = 0x28, GROUP_STRIDE = 0x28;
constexpr uint64_t SET_STRIDE = 0x6c, SETS_MAX = 64;
constexpr int GROUPS = 5, DRY_GROUPS = 3;
constexpr uint32_t PRESETS = 3, BALANCED = 1;
constexpr size_t ALLOCATIONS_MAX = 256;

using Read = bool(uint64_t address, void *out, size_t n, void *ctx);

struct Allocation {
    uint64_t at = 0;
    uint32_t key = 0, preset = 0;
    uint32_t sets[GROUPS] = {};

    uint32_t dry() const { return sets[0] + sets[1] + sets[2]; }
    unsigned driver() const { return key & 0xff; }
    unsigned id() const { return key >> 16; }
};

template <class T> bool get(uint64_t address, Read *read, void *ctx, T &out) { return read(address, &out, sizeof out, ctx); }

inline bool read_allocation(uint64_t at, Read *read, void *ctx, Allocation &a)
{
    a = {};
    a.at = at;
    if (!at || !get(at + KEY, read, ctx, a.key) || !get(at + PRESET, read, ctx, a.preset))
        return false;
    for (int g = 0; g < GROUPS; g++) {
        uint64_t begin = 0, end = 0;
        if (!get(at + GROUP_BEGIN + g * GROUP_STRIDE, read, ctx, begin) ||
            !get(at + GROUP_END + g * GROUP_STRIDE, read, ctx, end) || end < begin || (end - begin) % SET_STRIDE ||
            (end - begin) / SET_STRIDE > SETS_MAX)
            return false;
        a.sets[g] = uint32_t((end - begin) / SET_STRIDE);
    }
    return true;
}

inline std::vector<Allocation> read_field(uint64_t component, Read *read, void *ctx)
{
    std::vector<Allocation> field;
    uint64_t begin = 0, end = 0;
    if (!get(component + COMPONENT_LIST, read, ctx, begin) || !get(component + COMPONENT_LIST_END, read, ctx, end) || !begin ||
        end < begin || (end - begin) % LIST_STRIDE || (end - begin) / LIST_STRIDE > ALLOCATIONS_MAX)
        return field;
    for (uint64_t row = begin; row < end; row += LIST_STRIDE) {
        uint64_t at = 0;
        Allocation a;
        if (get(row + LIST_ALLOCATION, read, ctx, at) && read_allocation(at, read, ctx, a))
            field.push_back(a);
    }
    return field;
}

inline size_t without_dry(const std::vector<Allocation> &field)
{
    size_t n = 0;
    for (const Allocation &a : field)
        n += a.dry() == 0;
    return n;
}

inline bool refillable(const std::vector<Allocation> &field, const Allocation &a)
{
    return a.dry() == 0 && without_dry(field) < field.size();
}

inline std::vector<uint32_t> refill_presets(uint32_t preset)
{
    if (preset >= PRESETS || preset == BALANCED)
        return {BALANCED};
    return {preset, BALANCED};
}

inline std::string groups_text(const Allocation &a)
{
    std::string text;
    for (int g = 0; g < GROUPS; g++)
        text += (g ? "/" : "") + std::to_string(a.sets[g]);
    return text;
}

inline std::string preset_counts_text(const std::vector<Allocation> &field)
{
    size_t counts[PRESETS + 1] = {};
    for (const Allocation &a : field)
        counts[a.preset < PRESETS ? a.preset : PRESETS]++;
    return std::to_string(counts[0]) + "/" + std::to_string(counts[1]) + "/" + std::to_string(counts[2]) + "/" +
           std::to_string(counts[PRESETS]);
}

}
