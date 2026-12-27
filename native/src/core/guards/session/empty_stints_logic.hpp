#pragma once

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <iterator>
#include <string>

namespace runtime::empty_stints {

constexpr uint64_t WORKING_BEGIN = 0xd0;
constexpr uint64_t WORKING_END = 0xd8;
constexpr uint64_t CAR_INDEX = 0xc4;

constexpr uint64_t CANDIDATES = 0x188;
constexpr int TYRE_GROUPS = 5;
constexpr uint8_t NO_SET = 0xff;

struct Candidate {
    int32_t group;
    float wear;
    float life[4];
    uint8_t set;
    uint8_t allowed;
    uint8_t recommended;
    uint8_t pad;
};
static_assert(sizeof(Candidate) == 0x1c);

struct CandidateList {
    void *allocator;
    Candidate *begin;
    Candidate *end;
    uint64_t capacity;
};
static_assert(sizeof(CandidateList) == 0x20);

using AllocateCandidate = void *(void *allocator);

inline int give_room(void *strategy, AllocateCandidate *allocate)
{
    if (!strategy)
        return 0;
    int given = 0;
    for (int group = 0; group < TYRE_GROUPS; group++) {
        CandidateList *list = nullptr;
        std::memcpy(&list, static_cast<const uint8_t *>(strategy) + CANDIDATES + group * sizeof list, sizeof list);
        if (!list || list->begin || list->end || list->capacity)
            continue;
        auto *room = static_cast<Candidate *>(allocate(list->allocator));
        if (!room)
            continue;
        *room = Candidate{group, 0, {}, NO_SET, 0, 0, 0};
        list->begin = list->end = room;
        list->capacity = 1;
        given++;
    }
    return given;
}

constexpr uint64_t SESSION_VEHICLES = 0xd8;
constexpr uint64_t TYRES_ALLOCATION = 0x9c68;
constexpr uint64_t TYRES_FITTED = 0x9c98;
constexpr uint64_t FITTED_COPY = 0x70;
constexpr uint64_t FITTED_GROUP = 0x6c;
constexpr uint64_t FITTED_SET = 0x68;
constexpr uint64_t GROUP_SETS = 0x20;
constexpr uint64_t GROUP_STRIDE = 0x28;
constexpr uint64_t SET_STRIDE = 0x6c;
constexpr uint64_t SET_FLAGS = 0x9;
constexpr uint8_t SET_GONE = 0x9;
constexpr uint64_t SETS_READ = 32;

using Read = bool(uint64_t address, void *out, size_t n, void *ctx);

inline std::string fitted_text(uint64_t tyres, Read *read, void *ctx)
{
    uint64_t fitted = 0, allocation = 0, sets[2] = {};
    int32_t group = 0;
    uint8_t set = 0;
    if (!tyres || !read(tyres + TYRES_FITTED, &fitted, sizeof fitted, ctx) || fitted < FITTED_COPY ||
        !read(fitted - FITTED_GROUP, &group, sizeof group, ctx) || !read(fitted - FITTED_SET, &set, sizeof set, ctx))
        return "the fitted set can't be read";
    char text[96];
    std::snprintf(text, sizeof text, "fitted tyre group %d set %u", int(group), unsigned(set));
    std::string out = text;
    uint64_t count = 0;
    if (group >= 0 && group < TYRE_GROUPS && read(tyres + TYRES_ALLOCATION, &allocation, sizeof allocation, ctx) && allocation &&
        read(allocation + GROUP_SETS + uint64_t(group) * GROUP_STRIDE, sets, sizeof sets, ctx) && sets[1] >= sets[0])
        count = std::min((sets[1] - sets[0]) / SET_STRIDE, SETS_READ);
    uint32_t tag = 0;
    uint8_t flags = 0;
    if (set < count) {
        uint64_t at = sets[0] + set * SET_STRIDE;
        if (read(at, &tag, sizeof tag, ctx) && read(at + SET_FLAGS, &flags, sizeof flags, ctx)) {
            std::snprintf(text, sizeof text, " tag %u flags 0x%x", unsigned(tag), unsigned(flags));
            out += text;
        }
    } else if (read(fitted - FITTED_COPY, &tag, sizeof tag, ctx)) {
        out += " tag " + std::to_string(tag) + ", not in the allocation";
    }
    uint64_t left = 0;
    std::string tags;
    for (uint64_t i = 0; i < count; i++) {
        if (!read(sets[0] + i * SET_STRIDE, &tag, sizeof tag, ctx) ||
            !read(sets[0] + i * SET_STRIDE + SET_FLAGS, &flags, sizeof flags, ctx))
            break;
        left += !(flags & SET_GONE);
        tags += (tags.empty() ? "" : " ") + std::to_string(tag);
    }
    out += "; the group has " + std::to_string(count) + " sets, " + std::to_string(left) + " left";
    return tags.empty() ? out : out + ", tags " + tags;
}

inline bool no_candidate(const Candidate *candidate) { return !candidate || candidate->set == NO_SET; }

inline bool no_stints(const void *strategy)
{
    if (!strategy)
        return false;
    const auto *at = static_cast<const uint8_t *>(strategy);
    uint64_t begin = 0, end = 0;
    std::memcpy(&begin, at + WORKING_BEGIN, sizeof begin);
    std::memcpy(&end, at + WORKING_END, sizeof end);
    return begin == end;
}

inline uint8_t car_of(const void *strategy) { return static_cast<const uint8_t *>(strategy)[CAR_INDEX]; }

inline uintptr_t skip_to(const void *strategy, uintptr_t load, uintptr_t none) { return no_stints(strategy) ? load + none : 0; }

constexpr const char *WHEEL_DISPLAY =
    "48 8B 81 D0 00 00 00 48 8B 89 D8 00 00 00 EB 04 48 83 C0 38 48 39 C8 74 0E 83 78 14 FF 74 F1 83 78 08 FF 75 EB EB 07 "
    "48 83 C1 C8 48 89 C8 8B 40 1C 83 F8 FF 74 1B 48 8B 8E 70 0A 00 00 0F B7 51 08 66 33 51 10 0F BF CA BD 02 00 00 00 39 "
    "C8 7E 05 BD 01 00 00 00";
constexpr uintptr_t WHEEL_DISPLAY_NONE = 0x51;

constexpr const char *TYRE_ROW =
    "48 8B 81 D0 00 00 00 48 8B 89 D8 00 00 00 EB 04 48 83 C0 38 48 39 C8 74 0E 83 78 14 FF 74 F1 83 78 08 FF 75 EB EB 07 "
    "48 83 C1 C8 48 89 C8 8B 40 0C 89 44 24 30 48 8B 5E 50 48 85 DB 74 59 48 3B 1D ?? ?? ?? ?? 74 50 F6 43 26 01 75 4A 48 "
    "8B 03 48 89 D9 FF 50 20 84 C0 74 3D 48 8B 4B 58 48 8B 01 FF 50 08 48 8B 10 48 89 C1 FF 52 10 89 C5 48 8B 05 ?? ?? ?? "
    "?? 48 8D 0D ?? ?? ?? ?? FF 50 10 39 C5 75 13 48 8D 54 24 30 48 89 D9 45 31 C0 45 31 C9 E8 ?? ?? ?? ?? 48 8B 87 88 02 "
    "00 00";
constexpr uintptr_t TYRE_ROW_NONE = 0x97;

constexpr const char *RACING_LINE =
    "49 8B 8D D0 00 00 00 49 8B 95 D8 00 00 00 EB 04 48 83 C1 38 48 39 D1 74 13 83 79 14 FF 74 F1 83 79 08 FF 75 EB EB 0C "
    "45 31 C9 EB 19 48 83 C2 C8 48 89 D1";
constexpr uintptr_t RACING_LINE_NONE = 0x27;

constexpr const char *FINAL_LAP =
    "48 8B 8F D0 00 00 00 48 8B 97 D8 00 00 00 EB 12 66 66 66 66 66 2E 0F 1F 84 00 00 00 00 00 48 83 C1 38 48 39 D1 74 17 "
    "83 79 14 FF 74 F1 83 79 08 FF 75 EB 3B 41 20 74 12 C5 C8 57 F6 EB 14 48 83 C2 C8 48 89 D1 3B 41 20 75 EE";
constexpr uintptr_t FINAL_LAP_NONE = 0x38;

constexpr const char *PIT_LAP_VALUE =
    "48 8B 88 D0 00 00 00 48 8B 80 D8 00 00 00 EB 11 66 66 66 66 2E 0F 1F 84 00 00 00 00 00 48 83 C1 38 48 39 C1 74 0E 83 "
    "79 14 FF 74 F1 83 79 08 FF 75 EB EB 07 48 83 C0 C8 48 89 C1 C5 FA 2A 71 1C C5 F8 28 C6";
constexpr uintptr_t PIT_LAP_VALUE_NONE = 0x40;

constexpr const char *PIT_LAP_FLAG_LOOP =
    "48 39 D1 74 17 83 79 14 FF 74 F1 83 79 08 FF 75 EB 3B 41 1C 74 12 C5 C8 57 F6 EB 14 48 83 C2 C8 48 89 D1 3B 41 1C "
    "75 EE C5 FA 10 35 ?? ?? ?? ?? C5 F8 28 C6";
constexpr uintptr_t PIT_LAP_FLAG_LOOP_NONE = 0x30;

// The pit lap flag's loop is padded to another alignment in KB build 1.0.141 than in Steam build 26566308, so the
// loads of the list are found by the jump into the loop, which lies before its step.
inline const uint8_t *pit_lap_flag_load(const uint8_t *loop)
{
    constexpr uint8_t BEGIN[] = {0x48, 0x8B, 0x8F, 0xD0, 0x00, 0x00, 0x00}, END[] = {0x48, 0x8B, 0x97, 0xD8, 0x00, 0x00, 0x00};
    constexpr uint8_t STEP[] = {0x48, 0x83, 0xC1, 0x38};
    if (std::memcmp(loop - sizeof STEP, STEP, sizeof STEP) != 0)
        return nullptr;
    for (const uint8_t *jump : {loop - 6, loop - 7}) {
        const uint8_t *load = jump - sizeof BEGIN - sizeof END;
        if (jump[0] == 0xEB && jump + 2 + jump[1] == loop && std::memcmp(load, BEGIN, sizeof BEGIN) == 0 &&
            std::memcmp(load + sizeof BEGIN, END, sizeof END) == 0)
            return load;
    }
    return nullptr;
}

constexpr const char *LAPS_TO_STOP =
    "48 8B 8F D0 00 00 00 48 8B 97 D8 00 00 00 EB 06 66 90 48 83 C1 38 48 39 D1 74 0E 83 79 14 FF 74 F1 83 79 08 FF 75 EB "
    "EB 07 48 83 C2 C8 48 89 D1 03 41 1C 31 C9 85 C0 0F 4F C8 C5 FA 2A F1 C5 F8 28 C6";
constexpr uintptr_t LAPS_TO_STOP_NONE = 0x3e;

constexpr const char *STINT_LAPS_LEFT =
    "48 8B 87 D0 00 00 00 48 8B 8F D8 00 00 00 48 39 C8 74 24 49 89 C0 EB 0F 66 0F 1F 44 00 00 49 83 C0 38 49 39 C8 74 10 "
    "41 83 78 14 FF 74 F0 41 83 78 08 FF 75 E9 EB 04 4C 8D 41 C8 0F BF D2 45 8B 40 1C EB 0E 66 2E 0F 1F 84 00 00 00 00 00 "
    "48 83 C0 38 48 39 C8 74 0E 83 78 14 FF 74 F1 83 78 08 FF 75 EB EB 07 48 83 C1 C8 48 89 C8 8B 40 20 41 39 D0 41 0F 4F "
    "D0 29 D0 31 C9 85 C0 0F 4F C8 C5 F2 2A C1 48 83 C4 20";
constexpr uintptr_t STINT_LAPS_LEFT_NONE = 0x83;

enum class Site { wheel, tyre_row, racing_line, final_lap, pit_lap, pit_lap_flag, laps_to_stop, laps_left, count };

constexpr const char *VALUE_READERS_ENV = "SWOFTY_STINT_READERS";

// The three values read from the stint, whose code lies in .data1.
constexpr bool value_reader(Site site)
{
    return site == Site::pit_lap_flag || site == Site::laps_to_stop || site == Site::laps_left;
}

// Whether a reader is hooked: the three values only with SWOFTY_STINT_READERS=1.
constexpr bool wanted(Site site, bool value_readers) { return value_readers || !value_reader(site); }

// How many of the wanted readers `hooked(site)` holds for, and by name those it doesn't and those switched off.
template <class Hooked> std::string readers_line(Hooked &&hooked, bool value_readers)
{
    constexpr const char *NAMES[] = {"wheel display", "tyre row",     "racing line",  "final lap",
                                     "pit lap",       "pit lap flag", "laps to stop", "laps left"};
    static_assert(std::size(NAMES) == static_cast<size_t>(Site::count));
    std::string missing, off;
    int on = 0, of = 0;
    for (int i = 0; i < static_cast<int>(Site::count); i++) {
        const Site site = static_cast<Site>(i);
        if (!wanted(site, value_readers)) {
            off += (off.empty() ? "; switched off: " : ", ") + std::string(NAMES[i]);
            continue;
        }
        of++;
        if (hooked(site))
            on++;
        else
            missing += (missing.empty() ? "; not hooked: " : ", ") + std::string(NAMES[i]);
    }
    if (!off.empty())
        off += std::string(" (") + VALUE_READERS_ENV + "=1 turns them on)";
    return std::to_string(on) + " of " + std::to_string(of) + " stint readers hooked" + missing + off;
}

}
