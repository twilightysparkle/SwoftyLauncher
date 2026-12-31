#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include "core/career/calendar_needs_logic.hpp"

// The codes of the sponsors the player's My Team has a record for, and of every sponsor the game has a definition for.
// The career index keeps them so the launcher can warn when the build lacks one (career_saves_logic.hpp).

namespace career::sponsor_codes {

inline constexpr size_t MAX_CODE = 64, MAX_ENTRANTS = 0x1000, MAX_DEFS = 4096, MAX_TEAMS = 256, MAX_RECORDS = 512;
inline constexpr uint32_t HUMAN_FLAG = 0x10000000u;

// CareerSponsorsComponent and its records.
inline constexpr size_t DEFS = 0x500, DEF_CODE = 0x10, TEAMS = 0x298, TEAM_SIZE = 0x88, TEAM_KEY = 0x8, RECORDS = 0x18,
                        RECORD_SIZE = 0x160, RECORD_CODE = 0x10;

// Where CareerEntity holds its entrants, and an EntrantRecord its flags and team.
struct Entrants {
    size_t begin, end, size, flags, team;
};

struct Codes {
    std::vector<std::string> recorded, defined;
};

// Why nothing could be said, else null. Every read is `read`'s, and one that fails anywhere gives up the whole walk:
// part of a list would forget a sponsor, and part of a code would name one the game does not have.
template <class Read> const char *walk(uintptr_t entity, uintptr_t component, const Entrants &layout, Read &&read, Codes &out)
{
    namespace cn = career::calendar_needs;
    out = {};
    if (!component)
        return "the career has no sponsors component (only My Team has one)";
    if (!entity)
        return "no career is loaded";

    // The {begin, end} array of `stride` byte items at `at`; an empty one is zero long.
    auto array = [&](uintptr_t begin_at, uintptr_t end_at, size_t stride, size_t most, uint64_t &begin, size_t &n) {
        uint64_t end = 0;
        n = 0;
        if (!read(begin_at, begin) || !read(end_at, end))
            return false;
        if (begin == end)
            return true;
        if (!cn::pointer(begin) || end < begin || (end - begin) % stride || (end - begin) / stride > most)
            return false;
        n = size_t(end - begin) / stride;
        return true;
    };
    // A code is read to its terminator or not at all.
    auto code = [&](uint64_t at, std::vector<std::string> &to) {
        uint64_t text = 0;
        if (!read(uintptr_t(at), text) || !text)
            return false;
        std::string s;
        for (size_t i = 0; i < MAX_CODE; ++i) {
            char c = 0;
            if (!read(uintptr_t(text + i), c))
                return false;
            if (!c) {
                if (s.empty())
                    return false;
                to.push_back(std::move(s));
                return true;
            }
            s.push_back(c);
        }
        return false;
    };

    uint64_t begin = 0;
    size_t n = 0;
    if (!array(entity + layout.begin, entity + layout.end, layout.size, MAX_ENTRANTS, begin, n))
        return "the entrants do not read";
    uint32_t team = 0, humans = 0;
    for (size_t i = 0; i < n; ++i) {
        uintptr_t at = uintptr_t(begin) + i * layout.size;
        uint32_t flags = 0;
        if (!read(at + layout.flags, flags))
            return "the entrants do not read";
        if (!(flags & HUMAN_FLAG))
            continue;
        if (!read(at + layout.team, team))
            return "the entrants do not read";
        ++humans;
    }
    if (humans != 1)
        return "the career does not have one human entrant";

    Codes codes;
    if (!array(component + DEFS, component + DEFS + 8, 8, MAX_DEFS, begin, n) || !n)
        return "the sponsor definitions do not read";
    for (size_t i = 0; i < n; ++i) {
        uint64_t def = 0;
        if (!read(uintptr_t(begin) + i * 8, def) || !cn::pointer(def) || !code(def + DEF_CODE, codes.defined))
            return "a sponsor definition does not read";
    }
    if (!array(component + TEAMS, component + TEAMS + 8, TEAM_SIZE, MAX_TEAMS, begin, n))
        return "the team sponsor records do not read";
    for (size_t t = 0; t < n; ++t) {
        uintptr_t at = uintptr_t(begin) + t * TEAM_SIZE;
        uint32_t key = 0;
        if (!read(at + TEAM_KEY, key))
            return "the team sponsor records do not read";
        // The kind and the team id; the byte between them is not part of the key.
        if ((key ^ team) & 0xffff00ffu)
            continue;
        uint64_t records = 0;
        size_t count = 0;
        if (!array(at + RECORDS, at + RECORDS + 8, RECORD_SIZE, MAX_RECORDS, records, count))
            return "the player's sponsor records do not read";
        for (size_t i = 0; i < count; ++i)
            if (!code(records + i * RECORD_SIZE + RECORD_CODE, codes.recorded))
                return "a sponsor record does not read";
        out = std::move(codes);
        return nullptr;
    }
    return "the player's team has no sponsor list";
}

}
