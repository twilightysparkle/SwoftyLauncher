#pragma once

#include "core/capacity/capacity.hpp"

#include <cstddef>
#include <cstdint>
#include <cstdio>

// Extension tables (lanes/COMMON.md item 11 in the GT3 repo): a per-id table the game sizes for its stock field keeps
// the ids below its stock capacity where they are, and the ids from that capacity up to VEHICLES - 1 live in extension
// storage at the end of the owner's grown allocation. Nothing in the stock table or after it moves. Every site that
// reaches the table for an id at or past the capacity adds one number, the extension's gap, to the address it computes.
// This header holds the descriptor and the arithmetic, with no Windows or decoder calls, so the host unit test runs it;
// relocate_logic.hpp places extensions in a plan's layout.
namespace swofty_core::capacity {

inline constexpr uint32_t NO_COUNT = UINT32_MAX;
inline constexpr size_t MAX_EXTENSIONS = 4;
inline constexpr uint32_t HEADER = 16;

struct Extension {
    const char *name = nullptr;
    // The stock table's offset in the owner, its slot size and its stock capacity.
    uint32_t base = 0;
    uint32_t stride = 0;
    uint32_t cap = 0;
    // The offset of the u64 count the game keeps for the table, or NO_COUNT. With a count the extension has a header
    // whose first u64 is the table's total, which ext_count sites read instead of the game's count.
    uint32_t count = NO_COUNT;
    // Extension slot `cap`'s offset in the grown owner; 0 derives it (extension_place).
    uint32_t start = 0;
    // Set only by a plan's prepare for a test knob (Plan::prepare): the plan's applied line carries it.
    const char *note = nullptr;
};

struct ExtLayout {
    uint32_t header = 0;
    uint32_t start = 0;
    uint32_t end = 0;
    int64_t gap = 0;
    // With ext_step sites: the owner's tag word for this table (0 for none), and tag - stock end, the displacement a
    // step stub reads at from its stepped pointer.
    uint32_t tag = 0;
    int64_t tag_delta = 0;
};

inline uint32_t stock_end(const Extension &x) { return x.base + x.cap * x.stride; }

inline bool has_count(const Extension &x) { return x.count != NO_COUNT; }

// Places x after `cursor` (the end of the owner and its moves so far) and advances it: the header, 16-aligned, when the
// table has a count, then slot `cap` at the first offset with stock_end's alignment mod 16, so every extension slot
// keeps the alignment it would have had in the stock table, then VEHICLES - cap slots. False, with why in error, when
// the descriptor does not fit an owner of `size` bytes.
inline bool extension_place(const Extension &x, uint32_t size, uint64_t &cursor, ExtLayout &out, char *error, size_t n)
{
    if (!x.name || !x.stride || !x.cap || x.cap >= VEHICLES) {
        std::snprintf(error, n, "extension %s needs a name, a stride and a capacity from 1 to %u", x.name ? x.name : "?",
                      VEHICLES - 1);
        return false;
    }
    uint64_t end = uint64_t(x.base) + uint64_t(x.cap) * x.stride;
    if (end > size) {
        std::snprintf(error, n, "extension %s: its stock table ends at 0x%llx, past the owner's 0x%x bytes", x.name,
                      (unsigned long long)end, size);
        return false;
    }
    if (has_count(x) && (uint64_t(x.count) + 8 > size || (x.count < end && uint64_t(x.count) + 8 > x.base))) {
        std::snprintf(error, n, "extension %s: its count at 0x%x is inside its table or past the owner", x.name, x.count);
        return false;
    }
    if (has_count(x)) {
        cursor = (cursor + 15) & ~uint64_t(15);
        out.header = uint32_t(cursor);
        cursor += HEADER;
    } else {
        out.header = 0;
    }
    uint64_t start = cursor + ((end - cursor) & 15);
    if (x.start) {
        if (x.start < cursor || ((uint64_t(x.start) - end) & 15)) {
            std::snprintf(error, n, "extension %s: start 0x%x is before 0x%llx or not aligned as its stock slots", x.name,
                          x.start, (unsigned long long)cursor);
            return false;
        }
        start = x.start;
    }
    out.start = uint32_t(start);
    out.gap = int64_t(start) - int64_t(end);
    cursor = start + uint64_t(VEHICLES - x.cap) * x.stride;
    out.end = uint32_t(cursor);
    return true;
}

// Slot id's offset in the grown owner: in the stock table below the capacity, in the extension up to VEHICLES - 1, and
// -1 past it.
inline int64_t slot_offset(const Extension &x, const ExtLayout &l, uint32_t id)
{
    if (id >= VEHICLES)
        return -1;
    return int64_t(x.base) + int64_t(id) * x.stride + (id >= x.cap ? l.gap : 0);
}

// ext_index: what `imul dst, id, stride` leaves in dst once the stub ran, at the instruction's width (bits).
inline uint64_t index_result(const Extension &x, const ExtLayout &l, uint64_t id, unsigned bits)
{
    uint64_t mask = bits >= 64 ? ~uint64_t(0) : (uint64_t(1) << bits) - 1;
    id &= mask;
    uint64_t v = id * x.stride;
    if (id >= x.cap)
        v += uint64_t(l.gap);
    return v & mask;
}

// ext_scaled: the index value that addresses slot `cap` in `[r + index*scale + disp]`. An index scaled by the stride is
// the id; one scaled by 1 is a byte offset, id * stride (`mov r9, [rcx + r8 + 0xb0]`). 0 for any other scale, which a
// site may not have.
inline constexpr uint64_t scaled_limit(const Extension &x, uint32_t scale)
{
    return scale == x.stride ? x.cap : scale == 1 ? uint64_t(x.cap) * x.stride : 0;
}

// ext_scaled: the base register the stub runs `[r + index*scale + disp]` with.
inline uint64_t scaled_base(const Extension &x, const ExtLayout &l, uint64_t r, uint64_t index, uint32_t scale)
{
    uint64_t limit = scaled_limit(x, scale);
    return limit && index >= limit ? r + uint64_t(l.gap) : r;
}

// ext_step. A step stub cannot tell which owner a walk is in, so each owner carries a tag per stepped table, written by
// the ready hook: its stock end xor the plan's key. After the step the stub reads the word at p + tag_delta and moves p
// to the extension only when that word is the tag of an owner whose stock end is p, the walk's own owner, so there is
// no table of owners to fill up or go stale. The key has its top bit set, so a zeroed word or a canonical pointer never
// reads as a tag. tag_place puts the tag where every read of a walk lands in bytes the game never writes: a stock walk
// (p from base + stride to the stock end) reads from past every extension up to the tag, an extension walk (p past
// start) past the tag, inside the grown owner (`need`). A new owner's ready hook zeroes those bytes, so a tag left by
// a freed owner whose memory it reuses is gone before it is walked.
inline uint64_t step_tag(const Extension &x, uint64_t owner, uint64_t key) { return (owner + stock_end(x)) ^ key; }

// The stub's result for a stepped pointer p, given the word it reads at p + tag_delta.
inline uint64_t stepped(const ExtLayout &l, uint64_t p, uint64_t word, uint64_t key)
{
    return (word ^ key) == p ? p + uint64_t(l.gap) : p;
}

// Places x's tag after `cursor` (past every extension and earlier tag) and raises `need` to the size its walks read up
// to.
inline void tag_place(const Extension &x, uint64_t &cursor, ExtLayout &l, uint64_t &need)
{
    uint64_t at = (cursor + uint64_t(x.cap - 1) * x.stride + 7) & ~uint64_t(7);
    l.tag = uint32_t(at);
    l.tag_delta = int64_t(at) - int64_t(stock_end(x));
    cursor = at + 8;
    uint64_t reads = uint64_t(int64_t(l.end) + l.tag_delta) + 8;
    need = need > reads ? need : reads;
}

// A walk's end pointer `owner + base + n*stride` for n >= cap slots moved into the extension, as an ext_scaled lea or
// an ext_index imul leaves it: a walk of exactly the stock slots ends at the extension's start, where its stepped
// pointer arrives (ext_step).
inline uint64_t end_pointer(const Extension &x, const ExtLayout &l, uint64_t owner, uint64_t e)
{
    return e >= owner + stock_end(x) ? e + uint64_t(l.gap) : e;
}

}
