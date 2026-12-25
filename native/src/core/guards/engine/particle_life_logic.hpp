#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime::particle_life {

constexpr int LOG_FIRST = 4;
constexpr uint64_t MEASURE_RUNS = 5000;
constexpr uint64_t MAX_VALUES = 1u << 20;

constexpr bool not_a_number(uint32_t bits) { return (bits & 0x7fffffffu) > 0x7f800000u; }

// How many floats the vector [begin, end) holds, 0 when the two pointers make no vector.
constexpr uint64_t values_in(uint64_t begin, uint64_t end)
{
    if (!begin || end <= begin || begin % 4 || end % 4)
        return 0;
    uint64_t n = (end - begin) / 4;
    return n <= MAX_VALUES ? n : 0;
}

struct Cleared {
    uint64_t count = 0;
    uint64_t first = 0;
};

// Writes 0 over each value that is not a number. A pass that finds none writes nothing.
inline Cleared clear(uint32_t *values, uint64_t n)
{
    uint32_t any = 0;
    for (uint64_t i = 0; i < n; i++)
        any |= uint32_t(not_a_number(values[i]));
    Cleared c;
    if (!any)
        return c;
    for (uint64_t i = 0; i < n; i++) {
        if (!not_a_number(values[i]))
            continue;
        if (!c.count++)
            c.first = i;
        values[i] = 0;
    }
    return c;
}

}
