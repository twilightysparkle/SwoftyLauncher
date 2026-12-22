#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace runtime::penalty_car {

inline constexpr uintptr_t LIST = 0x88, LIST_END = 0x90;
inline constexpr uintptr_t ENTRY_CAR = 0x18, CAR_DATA = 0x58, DATA_INDEX = 0xe8;
inline constexpr size_t MAX_ENTRIES = 256;

// The game's own match, up to the list's end, which the game's walk does not test. An entry without a car or its data
// reads as index 0xff, as it does there.
template <class Read> bool listed(uintptr_t manager, uint8_t car, Read &&read)
{
    uintptr_t at = 0, end = 0;
    if (!read(manager + LIST, at) || !read(manager + LIST_END, end) || !at || end < at || (end - at) / sizeof at > MAX_ENTRIES)
        return false;
    for (; at < end; at += sizeof at) {
        uintptr_t entry = 0, object = 0, data = 0;
        uint8_t index = 0xff;
        if (!read(at, entry) || !entry)
            continue;
        if (!read(entry + ENTRY_CAR, object) || !object || !read(object + CAR_DATA, data) || !data ||
            !read(data + DATA_INDEX, index))
            index = 0xff;
        if (index == car)
            return true;
    }
    return false;
}

// The function's own return, from the branch that takes it when the car's flag is off: je at +0x4e of the hooked
// instruction, checked against the code the game has there. 0 when it is not that code.
inline constexpr size_t EXIT_BRANCH = 0x4e, AFTER_EXIT_BRANCH = 0x54;
inline constexpr std::array<uint8_t, 19> EXIT_CODE{0x31, 0xc0, 0x48, 0x83, 0xc4, 0x58, 0x5b, 0x5d, 0x5f, 0x5e,
                                                   0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f, 0xc3};

template <class Read> uintptr_t exit_of(uintptr_t site, Read &&read)
{
    std::array<uint8_t, AFTER_EXIT_BRANCH - EXIT_BRANCH> branch{};
    if (!read(site + EXIT_BRANCH, branch) || branch[0] != 0x0f || branch[1] != 0x84)
        return 0;
    int32_t rel = 0;
    std::memcpy(&rel, branch.data() + 2, sizeof rel);
    const uintptr_t at = site + AFTER_EXIT_BRANCH + rel;
    std::array<uint8_t, EXIT_CODE.size()> code{};
    return read(at, code) && code == EXIT_CODE ? at : 0;
}

}
