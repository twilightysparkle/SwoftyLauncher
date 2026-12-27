// Host-native unit test for the core's empty stint list guard (native/src/core/guards/session/empty_stints_logic.hpp).
// Built and run by native/test/run_tests.sh empty_stints.

#include "core/guards/env.hpp"
#include "core/guards/session/empty_stints_logic.hpp"

#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace es = runtime::empty_stints;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static std::vector<std::string> bytes_of(const char *pattern)
{
    std::vector<std::string> out;
    for (const char *p = pattern; *p; p += p[2] ? 3 : 2)
        out.emplace_back(p, 2);
    return out;
}

static bool at(const std::vector<std::string> &b, size_t from, const std::vector<std::string> &want)
{
    if (from + want.size() > b.size())
        return false;
    for (size_t i = 0; i < want.size(); i++)
        if (b[from + i] != want[i])
            return false;
    return true;
}

static void site(const char *what, const char *pattern, uintptr_t none, const char *landing)
{
    auto b = bytes_of(pattern);
    bool loads =
        b.size() > 13 && b[1] == "8B" && at(b, 3, bytes_of("D0 00 00 00")) && b[8] == "8B" && at(b, 10, bytes_of("D8 00 00 00"));
    expect(loads, (std::string(what) + ": the hooked bytes are the loads of the list's begin and end").c_str());
    expect(at(b, none, bytes_of(landing)), (std::string(what) + ": the no stint path is where it lands").c_str());
}

static es::Candidate room[es::TYRE_GROUPS];
static int asked = 0;
static void *asked_of = nullptr;

static void *allocate(void *allocator)
{
    asked_of = allocator;
    return &room[asked++];
}

static void *allocate_nothing(void *) { return nullptr; }

static void candidates()
{
    es::CandidateList lists[es::TYRE_GROUPS] = {};
    es::Candidate real[2] = {{1, 0.2f, {9, 9, 9, 9}, 4, 1, 0, 0}, {1, 0.1f, {8, 8, 8, 8}, 5, 1, 0, 0}};
    es::Candidate stale{2, 0.5f, {3, 3, 3, 3}, 6, 0, 0, 0};
    int allocator = 0;
    lists[0].allocator = &allocator;
    lists[1] = {&allocator, real, real + 2, 2};
    lists[2] = {&allocator, &stale, &stale, 1};
    alignas(8) uint8_t strategy[es::CANDIDATES + es::TYRE_GROUPS * sizeof(void *)] = {};
    for (int group = 0; group < 4; group++) {
        es::CandidateList *list = &lists[group];
        std::memcpy(strategy + es::CANDIDATES + group * sizeof list, &list, sizeof list);
    }

    std::memset(room, 0xAA, sizeof room);
    expect(es::give_room(strategy, allocate_nothing) == 0 && !lists[0].begin && !lists[0].capacity,
           "a list whose allocator gives nothing stays as it was");
    expect(es::give_room(strategy, allocate) == 2 && asked == 2,
           "each list that was never filled gets room, a missing one does not");
    expect(lists[0].begin == &room[0] && lists[3].begin == &room[1], "the room is the allocator's");
    expect(lists[0].end == lists[0].begin && lists[3].end == lists[3].begin, "a list given room is still empty");
    expect(lists[0].capacity == 1 && lists[3].capacity == 1, "the room is one entry");
    expect(room[0].group == 0 && room[1].group == 3, "the entry names its own group");
    bool no_life = room[1].wear == 0 && !room[1].allowed && !room[1].recommended;
    for (float life : room[1].life)
        no_life = no_life && life == 0;
    expect(no_life, "the entry has no life left and is not allowed");
    expect(lists[1].begin == real && lists[1].end == real + 2 && lists[1].capacity == 2 && real[0].set == 4,
           "a filled list is left alone");
    expect(lists[2].begin == &stale && stale.set == 6 && stale.life[0] == 3, "a list emptied by the game is left alone");
    expect(es::give_room(strategy, allocate) == 0 && asked == 2, "a list gets room once");
    lists[0] = {};
    int other = 0;
    lists[0].allocator = &other;
    expect(es::give_room(strategy, allocate) == 1 && asked_of == &other, "the list's own allocator is asked");
    expect(es::give_room(nullptr, allocate) == 0, "no strategy gives no room");

    expect(es::no_candidate(nullptr), "no entry is no candidate");
    expect(es::no_candidate(&room[0]), "the entry of an empty list is no candidate");
    expect(!es::no_candidate(real) && !es::no_candidate(&stale), "the game's entries are evaluated");
}

static bool read_here(uint64_t address, void *out, size_t n, void *)
{
    std::memcpy(out, reinterpret_cast<const void *>(address), n);
    return true;
}

static bool read_nothing(uint64_t, void *, size_t, void *) { return false; }

static void fitted()
{
    static uint8_t tyres[es::TYRES_FITTED + 8], allocation[0x100], sets[3 * es::SET_STRIDE], table[0x100];
    auto put = [](uint8_t *at, auto value) { std::memcpy(at, &value, sizeof value); };
    put(tyres + es::TYRES_ALLOCATION, reinterpret_cast<uint64_t>(allocation));
    uint8_t *end = table + 0x80;
    put(tyres + es::TYRES_FITTED, reinterpret_cast<uint64_t>(end));
    put(end - es::FITTED_COPY, uint32_t(7));
    put(end - es::FITTED_GROUP, int32_t(2));
    put(end - es::FITTED_SET, uint8_t(1));
    uint8_t *group = allocation + es::GROUP_SETS + 2 * es::GROUP_STRIDE;
    put(group, reinterpret_cast<uint64_t>(sets));
    put(group + 8, reinterpret_cast<uint64_t>(sets + sizeof sets));
    const uint32_t tags[] = {5, 3, 16};
    const uint8_t flags[] = {1, 2, 0};
    for (int i = 0; i < 3; i++) {
        put(sets + i * es::SET_STRIDE, tags[i]);
        put(sets + i * es::SET_STRIDE + es::SET_FLAGS, flags[i]);
    }
    auto text = [&](es::Read *read) { return es::fitted_text(reinterpret_cast<uint64_t>(tyres), read, nullptr); };
    expect(text(read_here) == "fitted tyre group 2 set 1 tag 3 flags 0x2; the group has 3 sets, 2 left, tags 5 3 16",
           "the line names the fitted set, its tag and the sets of its group");
    put(end - es::FITTED_SET, uint8_t(3));
    expect(text(read_here) == "fitted tyre group 2 set 3 tag 7, not in the allocation; the group has 3 sets, 2 left, tags 5 3 16",
           "a set outside the allocation gives the car's own copy of its tag");
    put(group + 8, reinterpret_cast<uint64_t>(sets));
    expect(text(read_here) == "fitted tyre group 2 set 3 tag 7, not in the allocation; the group has 0 sets, 0 left",
           "a group without sets says so");
    put(end - es::FITTED_GROUP, int32_t(-1));
    expect(text(read_here) == "fitted tyre group -1 set 3 tag 7, not in the allocation; the group has 0 sets, 0 left",
           "a group out of range reads no allocation");
    expect(text(read_nothing) == "the fitted set can't be read" && es::fitted_text(0, read_here, nullptr) == text(read_nothing),
           "a car whose tyres can't be read says so");
}

int main()
{
    fitted();
    candidates();
    alignas(8) uint8_t strategy[0x100] = {};
    auto vector = [&](uint64_t begin, uint64_t end) {
        std::memcpy(strategy + es::WORKING_BEGIN, &begin, sizeof begin);
        std::memcpy(strategy + es::WORKING_END, &end, sizeof end);
    };

    expect(es::no_stints(strategy), "a list that was never allocated is empty");
    vector(0x30d1eca0, 0x30d1eca0);
    expect(es::no_stints(strategy), "a cleared list is empty");
    vector(0x30d1eca0, 0x30d1ecd8);
    expect(!es::no_stints(strategy), "a car with one stint runs the game's code");
    expect(!es::no_stints(nullptr), "no strategy is left to the game");

    strategy[es::CAR_INDEX] = 10;
    expect(es::car_of(strategy) == 10, "the car index is read at +0xc4");

    vector(0, 0);
    expect(es::skip_to(strategy, 0x1000, 0x51) == 0x1051, "a reader of an empty list goes to its no stint path");
    vector(0x30d1eca0, 0x30d1ecd8);
    expect(es::skip_to(strategy, 0x1000, 0x51) == 0, "a reader of a filled list runs the game's code");
    site("wheel display", es::WHEEL_DISPLAY, es::WHEEL_DISPLAY_NONE, "BD 01 00 00 00");
    site("tyre performance row", es::TYRE_ROW, es::TYRE_ROW_NONE, "48 8B 87 88 02 00 00");
    site("racing line", es::RACING_LINE, es::RACING_LINE_NONE, "45 31 C9");
    site("final lap test", es::FINAL_LAP, es::FINAL_LAP_NONE, "C5 C8 57 F6");
    site("pit lap value", es::PIT_LAP_VALUE, es::PIT_LAP_VALUE_NONE, "C5 F8 28 C6");

    site("laps to the stop", es::LAPS_TO_STOP, es::LAPS_TO_STOP_NONE, "C5 F8 28 C6");
    site("stint laps left", es::STINT_LAPS_LEFT, es::STINT_LAPS_LEFT_NONE, "48 83 C4 20");

    {
        auto loop = bytes_of(es::PIT_LAP_FLAG_LOOP);
        expect(at(loop, es::PIT_LAP_FLAG_LOOP_NONE, bytes_of("C5 F8 28 C6")),
               "pit lap flag: the no stint path is where it lands");
    }
    for (int padding : {0, 1, 2}) {
        const uint8_t loads[] = {0x48, 0x8B, 0x8F, 0xD0, 0, 0, 0, 0x48, 0x8B, 0x97, 0xD8, 0, 0, 0};
        const uint8_t step[] = {0x48, 0x83, 0xC1, 0x38};
        uint8_t code[0x40] = {};
        std::memcpy(code, loads, sizeof loads);
        code[14] = 0xEB;
        code[15] = uint8_t(4 + padding);
        std::memset(code + 16, 0x90, padding);
        std::memcpy(code + 16 + padding, step, sizeof step);
        const uint8_t *found = es::pit_lap_flag_load(code + 20 + padding);
        expect(found == (padding < 2 ? code : nullptr), "the pit lap flag's loads are found before its padded loop");
    }

    {
        using es::Site;
        auto count = [](bool value_readers) {
            int n = 0;
            for (int i = 0; i < static_cast<int>(Site::count); i++)
                n += es::wanted(static_cast<Site>(i), value_readers);
            return n;
        };
        for (Site site : {Site::pit_lap_flag, Site::laps_to_stop, Site::laps_left}) {
            expect(!es::wanted(site, swofty_core::guards::switch_on(nullptr)),
                   "the three stint values are not hooked by default");
            expect(!es::wanted(site, swofty_core::guards::switch_on("0")), "nor with SWOFTY_STINT_READERS=0");
            expect(es::wanted(site, swofty_core::guards::switch_on("1")), "SWOFTY_STINT_READERS=1 hooks them");
        }
        expect(count(false) == 5 && count(true) == 8, "the other five readers are hooked either way");

        auto all = [](Site) { return true; };
        auto no_laps_left = [](Site site) { return site != Site::laps_left; };
        auto no_final_lap = [](Site site) { return site != Site::final_lap; };
        const std::string off = "; switched off: pit lap flag, laps to stop, laps left (SWOFTY_STINT_READERS=1 turns them on)";
        expect(es::readers_line(all, false) == "5 of 5 stint readers hooked" + off, "the line says the three are switched off");
        expect(es::readers_line(no_final_lap, false) == "4 of 5 stint readers hooked; not hooked: final lap" + off,
               "and tells them from one that was not found");
        expect(es::readers_line(all, true) == "8 of 8 stint readers hooked", "all eight with the switch on");
        expect(es::readers_line(no_laps_left, true) == "7 of 8 stint readers hooked; not hooked: laps left",
               "one not found with the switch on");
    }

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
