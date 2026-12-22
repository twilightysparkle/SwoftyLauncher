#pragma once
#include <cstddef>
#include <cstdint>

namespace runtime::mfd_pip {

// The HUD's page pips: a vector of 64-byte holders at view model +0x2f8 (begin) and +0x300 (end), six in the game.
constexpr uintptr_t PIPS_END = 0x300;
constexpr size_t HOLDER_BYTES = 0x40;

// The three writes to a pip, as offsets of the instruction after the holder address is made: the open page's pip when
// the pip count changed and the left page's pip (both from the count-changed match, holder in rcx), then the open
// page's pip when only the page changed (from the page-changed match, holder in rdi).
constexpr uintptr_t COUNT_HOOK_AT = 11, LEAVE_HOOK_AT = 0x34, PAGE_HOOK_AT = 17;
constexpr uintptr_t PAGE_MATCH_AT = 0x40;

// Whether a holder address the game worked out from the open page's index lies past the pips it has.
inline bool past_pips(uintptr_t holder, uintptr_t end) { return holder >= end; }

inline size_t page_of(uintptr_t holder, uintptr_t end, size_t pips) { return (holder - end) / HOLDER_BYTES + pips; }

}
