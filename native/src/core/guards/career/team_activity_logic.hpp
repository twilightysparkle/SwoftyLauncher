#pragma once

#include <cstddef>
#include <cstdint>
#include <string_view>

namespace runtime::team_activity {

// From the site to the first instruction after the end block's two calls.
constexpr uint64_t SKIP = 0x2a;
// The second name the skipped code sets, which the tiles loop after it reads from r14.
constexpr uint64_t SECOND_NAME = 0xe8;

// The code from the site, with ?? for the displacements: the two calls on [r15+0x148] and where they end.
constexpr std::string_view CODE = "48 01 D9 48 8D 3D ?? ?? ?? ?? 48 89 FA E8 ?? ?? ?? ?? "
                                  "41 BE E8 00 00 00 49 8B 8F 48 01 00 00 4C 01 F1 48 89 FA E8 ?? ?? ?? ?? "
                                  "4C 8B BE E8 03 00 00";
constexpr size_t CODE_BYTES = (CODE.size() + 1) / 3;

inline bool code_is_read(const uint8_t (&code)[CODE_BYTES])
{
    auto nibble = [](char c) { return c <= '9' ? c - '0' : c - 'A' + 10; };
    for (size_t i = 0; i < CODE_BYTES; ++i) {
        const char high = CODE[i * 3], low = CODE[i * 3 + 1];
        if (high != '?' && code[i] != nibble(high) * 16 + nibble(low))
            return false;
    }
    return true;
}

// Runs in place of the site's first instruction: with no end block (rcx is the column's pointer to it) the game goes
// on past both calls.
template <class Context> bool skip_missing(Context &c, uint64_t site)
{
    if (!site || c.rcx)
        return false;
    c.r14 = SECOND_NAME;
    c.rip = site + SKIP;
    return true;
}

}
