#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime::audio_zone {

// The track audio update's table (this + TABLE_AT) holds, per track line, a vector of zone entries ENTRY bytes each.
constexpr uintptr_t THIS_AT_RSP = 0x48;
constexpr uintptr_t TABLE_AT = 0xc50;
constexpr uintptr_t LINE_STRIDE = 0x20;
constexpr uintptr_t BEGIN_AT = 0x20;
constexpr uintptr_t END_AT = 0x28;
constexpr uint64_t ENTRY = 0x90;

// The end of the count of a line's entries and the wrap of a node index by it. The count is r8 + rax at WRAP_AT.
constexpr const char *WRAP = "48 29 FA 49 B8 39 8E E3 38 8E E3 38 0E 48 89 D0 49 F7 E8 49 89 D0 48 89 D0 48 C1 E8 3F 49 C1 F8 03 "
                             "49 01 C0 4C 39 C1 72 09 89 C8 31 D2 41 F7 F0";
constexpr int WRAP_AT = 33;
// The branch the update takes when its search finds no node, with the je's rel32 at NO_NODE_DISP_AT.
constexpr const char *NO_NODE = "48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 4C 24 48 48 8B 91 50 0C 00 00 C5 F8 28 44 24 60 44 0F B6 "
                                "00 44 8B 48 04";
constexpr int NO_NODE_AT = 3;
constexpr int NO_NODE_DISP_AT = 5;
constexpr int NO_NODE_LEN = 6;
// Where that branch lands: it loads this again into the register the block above overwrote.
constexpr uint8_t NO_NODE_HEAD[] = {0x48, 0x8B, 0x7C, 0x24, 0x48};

inline bool empty_line(uint64_t r8, uint64_t rax) { return r8 + rax == 0; }

template <class Mem> uint64_t entries(Mem &mem, uint64_t table, int line)
{
    const uint64_t at = table + uint64_t(line) * LINE_STRIDE;
    uint64_t begin = 0, end = 0;
    if (!mem.u64(at + BEGIN_AT, begin) || !mem.u64(at + END_AT, end) || end < begin)
        return 0;
    return (end - begin) / ENTRY;
}

}
