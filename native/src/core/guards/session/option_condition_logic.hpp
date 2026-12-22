#pragma once

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <utility>

namespace runtime::option_condition {

inline constexpr uintptr_t ENTRY_STRIDE = 0x48;
inline constexpr uintptr_t OPTION_ENTRIES = 0x148, OPTION_ENTRIES_END = 0x150;
inline constexpr uintptr_t ENTRY_KIND = 0x28, STACK_OPTION = 0x40;
inline constexpr uintptr_t STORE_OPTIONS = 0x288, STORE_OPTIONS_END = 0x290, STORE_STRIDE = 0x10, STORE_OPTION = 0x8;
inline constexpr size_t MAX_OPTIONS = 4096, MAX_NAME = 64, MAX_LOGGED = 16, MAX_LIFTED = 64;

// The game's variant holds a bit mask (0) or a range (1); any other index throws bad_variant_access.
inline bool known_kind(uint8_t kind) { return kind <= 1; }

// -1 when the entry is not one of the list's.
inline int index_of(uintptr_t entry, uintptr_t begin, uintptr_t end)
{
    if (!begin || entry < begin || entry >= end || (entry - begin) % ENTRY_STRIDE)
        return -1;
    return int((entry - begin) / ENTRY_STRIDE);
}

// The walk keeps the end it read on entry. first_begin is the list's start at the walk's first entry, 0 when that was not
// recorded. A list that only grew where it is has not moved: the walk's own range is still inside it.
inline bool moved(uintptr_t entry, uintptr_t walk_end, uintptr_t begin, uintptr_t end, uintptr_t first_begin)
{
    return index_of(entry, begin, end) < 0 || walk_end > end || (first_begin && begin != first_begin);
}

enum class Step { run, skip, leave };

// kind is only called for an entry that is still in the list.
template <class Kind>
Step step(uintptr_t entry, uintptr_t walk_end, uintptr_t begin, uintptr_t end, uintptr_t first_begin, Kind &&kind)
{
    if (moved(entry, walk_end, begin, end, first_begin))
        return Step::leave;
    return known_kind(kind()) ? Step::run : Step::skip;
}

// 0 keeps the game's code.
inline uintptr_t redirect(Step s, uintptr_t next_entry, uintptr_t loop_exit)
{
    return s == Step::skip ? next_entry : s == Step::leave ? loop_exit : 0;
}

// The walks a thread is in, one per stack frame: an entry can set other options, which walks their lists deeper down.
struct Walks {
    struct Walk {
        uintptr_t frame, walk_end, begin;
    };
    std::array<Walk, 8> at{};
    size_t next = 0;

    uintptr_t first_begin(uintptr_t frame, uintptr_t walk_end, uintptr_t entry, uintptr_t begin)
    {
        Walk *found = nullptr;
        for (auto &w : at)
            if (w.frame == frame)
                found = &w;
        if (entry == begin) {
            if (!found)
                found = &at[next++ % at.size()];
            *found = {frame, walk_end, begin};
        }
        return found && found->walk_end == walk_end ? found->begin : 0;
    }
};

// The exit of the walk, from the loop's own branch in the matched bytes at next_entry (add r13, 0x48; cmp r13, rbp;
// je exit), checked against the code the game has there; 0 when it is not that code.
inline constexpr size_t EXIT_BRANCH = 7, AFTER_EXIT_BRANCH = 0xd;
inline constexpr std::array<uint8_t, 20> EXIT_CODE{0x4c, 0x8b, 0x6c, 0x24, 0x40, 0x49, 0x8b, 0x45, 0x08, 0x48,
                                                   0x8b, 0x40, 0x08, 0x80, 0xb8, 0xb8, 0x04, 0x00, 0x00, 0x00};

template <class Read> uintptr_t loop_exit(uintptr_t next_entry, Read &&read)
{
    std::array<uint8_t, AFTER_EXIT_BRANCH> head{};
    if (!read(next_entry, head) || head[EXIT_BRANCH] != 0x0f || head[EXIT_BRANCH + 1] != 0x84)
        return 0;
    int32_t rel = 0;
    std::memcpy(&rel, head.data() + EXIT_BRANCH + 2, sizeof rel);
    const uintptr_t at = next_entry + AFTER_EXIT_BRANCH + rel;
    std::array<uint8_t, EXIT_CODE.size()> code{};
    return read(at, code) && code == EXIT_CODE ? at : 0;
}

struct Lifted {
    std::array<std::atomic<uintptr_t>, MAX_LIFTED> options{};
    std::atomic<bool> full{};

    void mark(uintptr_t option)
    {
        if (!option)
            return;
        for (auto &slot : options) {
            uintptr_t empty = 0;
            if (slot.compare_exchange_strong(empty, option) || empty == option)
                return;
        }
        full = true;
    }

    const char *has(uintptr_t option) const
    {
        for (const auto &slot : options)
            if (option && slot.load() == option)
                return "yes";
        return full.load() ? "unknown" : "no";
    }
};

struct ReplayRead {
    std::atomic<bool> watched{};
    std::atomic<int> reading{};
    std::atomic<int64_t> read_ms{};

    std::string text(int64_t now) const
    {
        if (!watched.load())
            return "not watched on this build";
        if (reading.load() > 0)
            return "being read now";
        const int64_t at = read_ms.load();
        return at ? "last read " + std::to_string((now - at) / 1000) + " s ago" : "none read since the game started";
    }
};

struct Seen {
    std::array<std::pair<uintptr_t, uintptr_t>, MAX_LOGGED> at{};
    size_t n = 0;

    bool fresh(uintptr_t option, uintptr_t entry)
    {
        for (size_t i = 0; i < n; i++)
            if (at[i].first == option && at[i].second == entry)
                return false;
        if (n == MAX_LOGGED)
            return false;
        at[n++] = {option, entry};
        return true;
    }
};

inline Lifted lifted;
inline ReplayRead replay;

}
