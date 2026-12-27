#pragma once
#include <cstddef>
#include <cstdint>

namespace runtime::track_limit {

// The values an option's 64-bit mask has a bit for, which is also how many a caller of the option's value list has
// room for.
constexpr size_t BITS = 64;
// The key in swofty/assets.json with the tracks a build may hold, written only when the launcher's switch is on.
constexpr const char *ASSETS_KEY = "track_limit";

// Whether a build with this number under ASSETS_KEY needs the guard.
inline bool wanted(long long tracks) { return tracks > (long long)BITS; }
// The most rows the settings row is given. A track's stat id is one byte, so tracks never come near it.
constexpr size_t MAX_ROWS = 512;

// The bitset check of the benchmark track option: cmp eax, 0x40; jae; mov; bts; mov; inc eax.
constexpr uintptr_t BIT_CHECK_BYTES = 9, NEXT_TRACK_AT = 0x17;
// From the clamp's cmp edi, 0x40 to the mov eax, edi that returns the index as it is.
constexpr uintptr_t INDEX_ALLOWED_AT = 0x12;

// An option's rows: a vector of 0x50 bytes each at +0x80..+0x88.
constexpr uintptr_t OPTION_ROWS = 0x80, OPTION_ROWS_END = 0x88;
constexpr size_t ROW_BYTES = 0x50;

struct Value {
    uint32_t index;
    uint32_t pad;
    uintptr_t row;
};

// What the option's value list fills for its caller, which keeps it on its stack.
struct ValueList {
    Value values[BITS];
    uint64_t count;
};
static_assert(sizeof(Value) == 0x10 && offsetof(ValueList, count) == 0x400);

struct Rows {
    uintptr_t begin = 0;
    size_t count = 0;
    bool past_bits() const { return count > BITS; }
};

inline Rows rows(uintptr_t begin, uintptr_t end) { return {begin, end > begin ? size_t(end - begin) / ROW_BYTES : 0}; }

// Whether a value index the mask has no bit for names a row of the option.
inline bool names_row(uint32_t index, const Rows &r) { return index >= BITS && index < r.count; }

// Copies the values of `from` the mask has a bit for into `out`. `count` is what the game counted, which past BITS
// includes values it made from the memory after the mask.
inline void keep_masked(ValueList &out, const Value *from, uint64_t count)
{
    out.count = 0;
    for (uint64_t i = 0; i < count && i < BITS; i++)
        if (from[i].index < BITS)
            out.values[out.count++] = from[i];
}

// Writes the values of `masked` and then every row past the mask into `out` (MAX_ROWS long) and returns how many, or 0
// when the list stays as it is: an option with a bit for every row, one with too many rows, or one locked to a value.
inline size_t every_row(Value *out, const ValueList &masked, const Rows &r)
{
    if (!r.past_bits() || r.count > MAX_ROWS || masked.count < 2 || masked.count > BITS)
        return 0;
    size_t n = 0;
    for (; n < masked.count; n++)
        out[n] = masked.values[n];
    for (size_t i = BITS; i < r.count; i++)
        out[n++] = {uint32_t(i), 0, r.begin + i * ROW_BYTES};
    return n;
}

}
