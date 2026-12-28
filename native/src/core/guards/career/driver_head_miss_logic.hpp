#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::driver_head_miss {

constexpr uint64_t INVALID_ROW = 0x64696c61766e49ull;
constexpr char STAND_IN[] = "male_ls222";
constexpr uint64_t VALUE_STRING = 0x48;
constexpr size_t LABEL_MAX = 96;
constexpr size_t LOG_LIMIT = 16;
constexpr uintptr_t KEY_CALL_REL = 0xe;
constexpr uintptr_t KEY_CALL_NEXT = 0x12;
constexpr uintptr_t SKIP_FROM_SITE = 0x20;

// The menu driver's head group (the frontend driver spawn): an index into the entrants' table of 0x40 byte groups. The
// game computes a null group for an index past the table, such as the 0xff of a career driver without a look record, and
// reads it. Hooked at the test after that, with rcx = the group, r14 = the entrants, rax = the index.
constexpr const char *GROUP_PATTERN = "31 C9 48 39 C2 49 0F 47 C8 41 80 BC 24 A0 03 00 00 00 74 07 C5 FA 10 41 38";
constexpr uintptr_t GROUP_ANCHOR = 9;
constexpr uint64_t GROUPS_BEGIN = 0x490, GROUPS_END = 0x498, GROUP_SIZE = 0x40;

// Gives a menu driver without a group the table's first one; false when the game has its own or there is none.
template <class Game, class Context> bool stock_group(Game &game, Context &c)
{
    uint64_t begin = 0, end = 0;
    if (c.rcx || !game.u64(c.r14 + GROUPS_BEGIN, begin) || !game.u64(c.r14 + GROUPS_END, end) || !begin ||
        end < begin + GROUP_SIZE)
        return false;
    c.rcx = begin;
    return true;
}

inline bool missed(uint64_t first_word) { return first_word == INVALID_ROW; }

inline bool printable(const std::string &s)
{
    if (s.empty())
        return false;
    for (unsigned char ch : s)
        if (ch < 0x20 || ch > 0x7e)
            return false;
    return true;
}

template <class Game> std::string field_text(Game &game, uint64_t path, const char *field)
{
    uint64_t cell = game.find(path, field);
    uint64_t value = 0, data = 0;
    if (!cell || !game.u64(cell, value) || !value || !game.u64(value + VALUE_STRING, data) || !data)
        return "";
    std::string text = game.text(data, LABEL_MAX);
    return printable(text) ? text : "";
}

struct Miss {
    std::string row, label;
    bool worn = false;
};

template <class Game> Miss describe(Game &game, uint64_t path)
{
    Miss m;
    m.label = field_text(game, path, "head");
    m.row = field_text(game, path, "_metadata_");
    return m;
}

inline std::string line(const Miss &m)
{
    char out[320];
    const char *row = m.row.empty() ? "(unread)" : m.row.c_str();
    const char *label = m.label.empty() ? "(unread)" : m.label.c_str();
    if (m.worn)
        snprintf(out, sizeof out,
                 "driver head: driver row %s names head %s, which has no entrants.animation.driver_heads row; it wears the "
                 "stand-in head %s",
                 row, label, STAND_IN);
    else
        snprintf(out, sizeof out,
                 "driver head: driver row %s names head %s, which has no entrants.animation.driver_heads row, and the "
                 "stand-in head %s has none either; the head stat id is left at 0",
                 row, label, STAND_IN);
    return out;
}

}
