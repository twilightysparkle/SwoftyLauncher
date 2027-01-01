// Host unit test for the era picker logic (era_logic.hpp): the box check, the default title and image,
// the box order, the Time Trial list and car limit, the press guard, the addon row's handle links, the DRS
// group swap and the restore stack of list cuts. native/test/run_tests.sh era_logic builds and runs it.
#include "core/apply/content/slices.hpp"
#include "core/boxes/era/replay_load_note.hpp"
#include "core/boxes/era_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <set>
#include <string>
#include <type_traits>
#include <vector>

namespace era = runtime::era;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static era::Box box(const char *list, const char *title = "", const char *image = "", int32_t order = 0)
{
    return era::Box{list, title, image, order, "test", 0, {}};
}

// A game setup mode object as Sess_Parse_GameSetupMode builds it: string fields are holders whose +0x10 is the label.
struct Mode {
    alignas(8) uint8_t mem[0x200] = {};
    era::DrsHolder own;
    explicit Mode(const char *group)
    {
        own.text = group;
        *reinterpret_cast<void **>(mem + era::MODE_DRS_GROUP) = &own;
    }
    void *field() const { return *reinterpret_cast<void *const *>(mem + era::MODE_DRS_GROUP); }
    std::string group() const { return era::holder_text(field()) ? era::holder_text(field()) : ""; }
};

static void press_rows_tests()
{
    auto row_of = [](const std::string &name) {
        if (name == "pick_a")
            return std::string("entrants.entrant_lists.entrant_list_10000");
        if (name == "pick_b")
            return std::string("entrants.entrant_lists.entrant_list_10001");
        return std::string();
    };
    const std::string own = "entrants.entrant_lists.entrant_list_10002";
    std::vector<std::string> out;
    auto rows = era::press_rows({"pick_b", "pick_a"}, row_of, own, out);
    expect(rows == std::vector<std::string>{"entrants.entrant_lists.entrant_list_10001",
                                            "entrants.entrant_lists.entrant_list_10000"} &&
               out.empty(),
           "a virtual box reads its from_lists rows in order");
    rows = era::press_rows({}, row_of, own, out);
    expect(rows == std::vector<std::string>{own}, "a virtual box without from_lists reads its own row");
    rows = era::press_rows({"f1_2026", "pick_a"}, row_of, own, out);
    expect(rows == std::vector<std::string>{"entrants.entrant_lists.entrant_list_10000"} &&
               out == std::vector<std::string>{"f1_2026"},
           "a named list that is not virtual is left out and reported");
    out.clear();
    rows = era::press_rows({"f1_2026"}, row_of, own, out);
    expect(rows == std::vector<std::string>{own} && out.size() == 1,
           "a virtual box whose named lists are all left out reads its own row");
    out.clear();
    rows = era::press_rows({"pick_a", "pick_b"}, row_of, "", out);
    expect(rows.size() == 2 && out.empty(), "a list the game loaded reads its from_lists rows in place");
    rows = era::press_rows({}, row_of, "", out);
    expect(rows.empty(), "a list the game loaded without from_lists reads nothing and keeps its own entrants");
    rows = era::press_rows({"f1_2026"}, row_of, "", out);
    expect(rows.empty() && out.size() == 1, "a loaded list whose named lists are all left out keeps its own entrants");
}

static void swap_in_piece_tests()
{
    auto make = [](const std::string &list) { return list.substr(0, list.find('_')); };
    auto same_make = [&](const std::string &named, const std::string &picked) { return make(named) == make(picked); };
    const std::vector<std::string> field = {"bmw_m4", "audi_r8", "bmw_m6", "ford_mustang"};
    size_t at = 0;
    auto lists = era::swap_in_piece(field, "audi_r8", same_make, at);
    expect(lists == field && at == 1, "a pick the field already holds leaves the lists as they are and joins its place");
    lists = era::swap_in_piece(field, "bmw_z4", same_make, at);
    expect(lists == std::vector<std::string>{"bmw_z4", "audi_r8", "bmw_m6", "ford_mustang"} && at == 0,
           "a pick from outside the field replaces the first piece of its make");
    lists = era::swap_in_piece(field, "lexus_rcf", same_make, at);
    expect(lists == std::vector<std::string>{"bmw_m4", "audi_r8", "bmw_m6", "lexus_rcf"} && at == 3,
           "a pick whose make the field lacks replaces the last piece");
    lists = era::swap_in_piece({}, "lexus_rcf", same_make, at);
    expect(lists.empty() && at == std::string::npos, "with no lists there is nothing to swap into");
    lists = era::swap_in_piece(field, "", same_make, at);
    expect(lists == field && at == std::string::npos, "no pick leaves the lists as they are");
}

static void take_seats_tests()
{
    auto record = [](uint8_t *at, uint16_t driver, uint32_t look, uint16_t team, uint16_t car, uint32_t livery, uint32_t badge,
                     uint8_t number, uint16_t position, uint32_t reg) {
        uint32_t key = uint32_t(driver) << 16, team_id = uint32_t(team) << 16, car_ref = uint32_t(car) << 16;
        memcpy(at + 0x50, &key, 4);
        memcpy(at + 0x54, &look, 4);
        memcpy(at + 0x58, &team_id, 4);
        memcpy(at + 0x5c, &car_ref, 4);
        memcpy(at + 0x60, &reg, 4);
        memcpy(at + 0x64, &livery, 4);
        memcpy(at + 0x68, &badge, 4);
        memcpy(at + 0x80, &position, 2);
        at[0x83] = number;
    };
    auto u32 = [](const uint8_t *at, size_t off) {
        uint32_t v;
        memcpy(&v, at + off, 4);
        return v;
    };
    std::vector<uint8_t> composed(3 * era::ENTRANT_RECORD), own(2 * era::ENTRANT_RECORD);
    for (int k = 0; k < 3; k++)
        record(composed.data() + k * era::ENTRANT_RECORD, 900, 7, uint16_t(300 + k / 2), uint16_t(500 + k / 2), 11, 13, 99,
               uint16_t(k % 2), 17);
    record(own.data(), 210, 21, 41, 61, 81, 101, 4, 0, 121);
    record(own.data() + era::ENTRANT_RECORD, 211, 22, 42, 62, 82, 102, 44, 1, 122);
    std::vector<uint8_t> before = composed;
    size_t seated = era::take_seats(composed.data(), 3, own.data(), 2);
    const uint8_t *c0 = composed.data(), *c1 = c0 + era::ENTRANT_RECORD, *c2 = c1 + era::ENTRANT_RECORD;
    expect(seated == 2, "seats up to the box's own entrants take a driver");
    expect(u32(c0, 0x50) == 210u << 16 && u32(c0, 0x54) == 21 && u32(c0, 0x68) == 101 && c0[0x83] == 4 &&
               u32(c1, 0x50) == 211u << 16 && u32(c1, 0x54) == 22 && u32(c1, 0x68) == 102 && c1[0x83] == 44,
           "each seat takes the driver, look, badge and number of the box's entrant in that seat");
    expect(u32(c0, 0x58) == 300u << 16 && u32(c0, 0x5c) == 500u << 16 && u32(c0, 0x64) == 11 && u32(c0, 0x60) == 17 &&
               u32(c1, 0x58) == 300u << 16 && c1[0x80] == 1 && c0[0x80] == 0,
           "the team, car, livery, registry value and team position stay the composed entrant's");
    expect(!memcmp(c2, before.data() + 2 * era::ENTRANT_RECORD, era::ENTRANT_RECORD),
           "a seat past the box's own entrants keeps its driver");
    bool rest = true;
    for (size_t k = 0; k < 2; k++)
        for (size_t b = 0; b < era::ENTRANT_RECORD; b++) {
            bool driver = (b >= 0x50 && b < 0x58) || (b >= 0x68 && b < 0x6c) || b == 0x83;
            if (!driver && composed[k * era::ENTRANT_RECORD + b] != before[k * era::ENTRANT_RECORD + b])
                rest = false;
        }
    expect(rest, "no other byte of a seated record changes");
    expect(era::take_seats(composed.data(), 3, own.data(), 0) == 0, "a box with no entrants of its own seats nobody");
}

static void drs_swap_tests()
{
    era::DrsSwaps swaps;
    Mode a("f1_2024"), b("f1_2024");
    era::DrsHolder *never = swaps.holder("swofty_drs_never_1a2b3c4d");
    expect(never && era::holder_text(never) == std::string("swofty_drs_never_1a2b3c4d") &&
               swaps.holder("swofty_drs_never_1a2b3c4d") == never,
           "one holder per label, at a stable address, its +0x10 the label");
    expect(!swaps.holder("") && !swaps.holder(std::string(64, 'x')), "an empty label or one past 63 characters has no holder");

    swaps.swap(a.mem, never);
    swaps.swap(b.mem, never);
    expect(a.group() == "swofty_drs_never_1a2b3c4d" && b.group() == "swofty_drs_never_1a2b3c4d" && swaps.active() == 2,
           "a press points every host mode's DRS group at the rule's group");

    era::DrsHolder *late = swaps.holder("swofty_drs_late_00ff00ff");
    swaps.swap(a.mem, late);
    expect(a.group() == "swofty_drs_late_00ff00ff" && swaps.active() == 2,
           "a second swap without a put back keeps the game's holder once");
    expect(swaps.put_back() == 2 && a.field() == &a.own && b.field() == &b.own && swaps.active() == 0,
           "put back restores the game's holder in every swapped mode");
    expect(swaps.put_back() == 0 && a.group() == "f1_2024", "a second put back changes nothing");

    swaps.swap(a.mem, never);
    era::DrsHolder other;
    other.text = "f2_2023";
    *reinterpret_cast<void **>(a.mem + era::MODE_DRS_GROUP) = &other;
    expect(swaps.put_back() == 0 && a.group() == "f2_2023", "put back leaves a field the game changed since the swap");

    swaps.swap(nullptr, never);
    swaps.swap(b.mem, nullptr);
    expect(swaps.active() == 0 && b.field() == &b.own, "no mode or no holder: nothing is swapped");
    expect(era::MODE_DRS_GROUP == 0x1e0 && era::MODE_NAME == 0xd8 && era::HOLDER_TEXT == 0x10,
           "GameSetupMode +0x1e0 DRS group and +0xd8 name holders, text at holder +0x10 (re/db structs/GameSetupMode.h)");
}

static void warmer_swap_tests()
{
    era::WarmerSwaps swaps;
    Mode a("f1_2024"), b("f1_2024");
    a.mem[era::MODE_TYRE_WARMERS] = 1;
    b.mem[era::MODE_TYRE_WARMERS] = 1;
    swaps.swap(a.mem, false);
    swaps.swap(b.mem, false);
    expect(a.mem[era::MODE_TYRE_WARMERS] == 0 && b.mem[era::MODE_TYRE_WARMERS] == 0 && swaps.active() == 2,
           "a press writes the box's tyre warmer rule into every host mode");
    swaps.swap(a.mem, true);
    expect(a.mem[era::MODE_TYRE_WARMERS] == 1 && swaps.active() == 2,
           "a second press without a put back keeps the game's value once");
    expect(swaps.put_back() == 2 && a.mem[era::MODE_TYRE_WARMERS] == 1 && b.mem[era::MODE_TYRE_WARMERS] == 1 &&
               swaps.active() == 0,
           "put back restores the game's value in every swapped mode");

    a.mem[era::MODE_TYRE_WARMERS] = 0;
    swaps.swap(a.mem, true);
    a.mem[era::MODE_TYRE_WARMERS] = 0; // the game reloaded the mode since the press
    expect(swaps.put_back() == 0 && a.mem[era::MODE_TYRE_WARMERS] == 0, "put back leaves a byte the game changed since the swap");

    swaps.swap(a.mem, true);
    a.mem[era::MODE_TYRE_WARMERS] = 7;
    expect(swaps.forget() == 1 && swaps.active() == 0 && a.mem[era::MODE_TYRE_WARMERS] == 7 && swaps.put_back() == 0,
           "forget drops the swaps and writes nothing into the modes");
    swaps.swap(nullptr, true);
    expect(swaps.active() == 0, "no mode: nothing is swapped");
    expect(era::MODE_TYRE_WARMERS == 0x1c8 && era::MODE_TYRE_WARMERS < era::MODE_DRS_GROUP,
           "GameSetupMode +0x1c8 has_tyre_warmers (re/db structs/GameSetupMode.h)");
}

static void rev_lights_swap_tests()
{
    era::EngineSwaps swaps;
    Mode a("f1_2024"), b("f1_2024"), c("f1_2024");
    a.mem[era::MODE_EQUAL_ENGINE] = 2;
    a.mem[era::MODE_EQUAL_ENGINE_SET] = 1;
    b.mem[era::MODE_EQUAL_ENGINE] = 2;
    b.mem[era::MODE_EQUAL_ENGINE_SET] = 1;
    expect(swaps.swap(a.mem, 27) && swaps.swap(b.mem, 27) && a.mem[era::MODE_EQUAL_ENGINE] == 27 &&
               b.mem[era::MODE_EQUAL_ENGINE] == 27 && a.mem[era::MODE_EQUAL_ENGINE_SET] == 1 && swaps.active() == 2,
           "a press writes the box's engine stat id into every host mode's equal_performance_engine");
    expect(!swaps.swap(c.mem, 27) && c.mem[era::MODE_EQUAL_ENGINE] == 0 && swaps.active() == 2,
           "a mode without an equal_performance_engine is left alone (each car shows its own engine)");
    swaps.swap(a.mem, 25);
    expect(a.mem[era::MODE_EQUAL_ENGINE] == 25 && swaps.active() == 2,
           "a second press without a put back keeps the game's engine once");
    expect(swaps.put_back() == 2 && a.mem[era::MODE_EQUAL_ENGINE] == 2 && b.mem[era::MODE_EQUAL_ENGINE] == 2 &&
               swaps.active() == 0,
           "put back restores the game's engine in every swapped mode");

    swaps.swap(a.mem, 27);
    a.mem[era::MODE_EQUAL_ENGINE] = 3; // the game reloaded the mode since the press
    expect(swaps.put_back() == 0 && a.mem[era::MODE_EQUAL_ENGINE] == 3,
           "put back leaves an engine the game changed since the swap");

    swaps.swap(a.mem, 27);
    expect(swaps.forget() == 1 && swaps.active() == 0 && a.mem[era::MODE_EQUAL_ENGINE] == 27 && swaps.put_back() == 0,
           "forget drops the swaps and writes nothing into the modes");
    expect(!swaps.swap(nullptr, 27) && swaps.active() == 0, "no mode: nothing is swapped");
    expect(era::MODE_EQUAL_ENGINE == 0xfa && era::MODE_EQUAL_ENGINE_SET == 0xfb,
           "GameSetupMode +0xfa equal_performance_engine stat id, +0xfb its set flag (re/db structs/GameSetupMode.h)");
}

static void time_limit_swap_tests()
{
    era::TimeLimitSwaps swaps;
    Mode a("swofty_f1"), b("swofty_f1");
    auto lim = [](Mode &m) { return reinterpret_cast<uint32_t *>(m.mem + era::MODE_RACE_TIME_LIMIT); };
    for (int i = 0; i < 3; ++i)
        lim(a)[i] = lim(b)[i] = 7200;
    lim(a)[3] = 3600; // the sprint limit right behind (+0xc0)
    swaps.swap(a.mem, 10800);
    swaps.swap(b.mem, 10800);
    expect(lim(a)[0] == 10800 && lim(a)[1] == 10800 && lim(a)[2] == 10800 && lim(b)[2] == 10800 && lim(a)[3] == 3600 &&
               swaps.active() == 2,
           "a press writes the box's race time limit into the three values of every host mode, not the sprint limit");
    swaps.swap(a.mem, 5400);
    expect(lim(a)[0] == 5400 && swaps.active() == 2, "a second press without a put back keeps the game's values once");
    expect(swaps.put_back() == 2 && lim(a)[0] == 7200 && lim(a)[2] == 7200 && lim(b)[1] == 7200 && swaps.active() == 0,
           "put back restores the game's limits in every swapped mode");
    swaps.swap(a.mem, 10800);
    lim(a)[1] = 7200; // the game reloaded the mode since the press
    expect(swaps.put_back() == 0 && lim(a)[0] == 10800, "put back leaves values the game changed since the swap");
    swaps.swap(a.mem, 10800);
    expect(swaps.forget() == 1 && swaps.put_back() == 0 && lim(a)[0] == 10800, "forget writes nothing into the modes");
    swaps.swap(nullptr, 10800);
    expect(swaps.active() == 0, "no mode: nothing is swapped");
    expect(era::MODE_RACE_TIME_LIMIT == 0xb4 && era::MODE_RACE_TIME_LIMIT + 4 * era::RACE_TIME_LIMITS == 0xc0 &&
               era::MODE_RACE_TIME_LIMIT + 12 <= era::MODE_NAME,
           "GameSetupMode +0xb4 race_time_limit_in_seconds[3], sprint limits from +0xc0 (re/db structs/GameSetupMode.h)");
}

static void weekend_swap_tests()
{
    era::WeekendSwaps swaps;
    Mode host("swofty_f1"), one("swofty_f1_one_practice"), two("swofty_f1_one_shot");
    auto q = [](Mode &m) { return reinterpret_cast<uint64_t *>(m.mem + era::MODE_WEEKEND_OPTIONS); };
    for (uint64_t i = 0; i < 4; ++i) {
        q(host)[i] = 0x100 + i;
        q(one)[i] = 0x200 + i;
        q(two)[i] = 0x300 + i;
    }
    q(host)[4] = 0xaaaa; // the field right behind (+0x1b0) stays put
    auto tag = [](Mode &m) { return reinterpret_cast<uint64_t *>(m.mem + era::MODE_OPTIONS_TAG); };
    *tag(host) = 0xf1, *tag(one) = 0xf50, *tag(two) = 0xf53;
    expect(swaps.swap(host.mem, one.mem) && q(host)[0] == 0x200 && q(host)[3] == 0x203 && q(one)[0] == 0x100 &&
               q(one)[3] == 0x103 && q(host)[4] == 0xaaaa && swaps.active() == 1,
           "a press exchanges the four weekend option qwords of the host and the helper mode");
    expect(*tag(host) == 0xf50 && *tag(one) == 0xf1,
           "a press exchanges the options tag (+0x00) too: the menu offers the helper's values");
    expect(swaps.swap(host.mem, one.mem) && q(host)[0] == 0x200 && q(one)[0] == 0x100,
           "pressing the same box again keeps the exchange (no double swap)");
    expect(swaps.swap(host.mem, two.mem) && q(host)[0] == 0x300 && q(two)[0] == 0x100 && q(one)[0] == 0x200 &&
               swaps.helper() == two.mem,
           "a box with another helper puts the first helper's container back before it exchanges");
    expect(swaps.put_back() == 1 && q(host)[0] == 0x100 && q(host)[3] == 0x103 && q(two)[0] == 0x300 && *tag(host) == 0xf1 &&
               *tag(two) == 0xf53 && *tag(one) == 0xf50 && swaps.active() == 0,
           "put back gives every mode its own container again");
    expect(swaps.put_back() == 0, "nothing held: put back writes nothing");

    swaps.swap(host.mem, one.mem);
    q(host)[2] = 0xdead; // the game rebuilt the host's container
    expect(swaps.put_back() == 0 && q(host)[2] == 0xdead && q(one)[0] == 0x100,
           "put back leaves the modes alone when the game changed them since the swap");
    for (uint64_t i = 0; i < 4; ++i) {
        q(host)[i] = 0x100 + i;
        q(one)[i] = 0x200 + i;
    }

    swaps.swap(host.mem, one.mem);
    expect(swaps.forget() == 1 && swaps.put_back() == 0 && q(host)[0] == 0x200 && q(one)[0] == 0x100,
           "forget drops the pair without writing (each container is still owned by exactly one mode)");
    expect(!swaps.swap(host.mem, host.mem) && !swaps.swap(nullptr, one.mem) && !swaps.swap(host.mem, nullptr) &&
               swaps.active() == 0,
           "no host, no helper or the host itself: nothing is exchanged");
    expect(era::MODE_WEEKEND_OPTIONS == 0x190 && era::WEEKEND_SWAP_OFFSETS[era::WEEKEND_OPTION_QWORDS - 1] == 0x1a8 &&
               era::MODE_WEEKEND_OPTIONS + 0x20 <= era::MODE_TYRE_WARMERS && era::WEEKEND_SWAP_OFFSETS[0] == 0,
           "GameSetupMode +0x00 options tag and +0x190..+0x1a8 weekend options container (re/db structs/GameSetupMode.h)");
}

// The store of every parsed setup mode (g_Game_Scenarios +0x40): 16-byte entries {allocator, GameSetupMode *} by stat
// id, null where no row has the id. A weekend helper listed in no game mode is found here.
static void stored_mode_tests()
{
    struct Named {
        alignas(8) uint8_t mem[0x200] = {};
        era::DrsHolder label;
        explicit Named(const char *name)
        {
            label.text = name;
            *reinterpret_cast<void **>(mem + era::MODE_NAME) = &label;
        }
    };
    Named f1("f1"), host("swofty_f1"), helper("f50_wk"), longer("f50_wk_2");
    struct Entry {
        void *allocator;
        uint8_t *mode;
    };
    static_assert(sizeof(Entry) == era::STORE_SETUP_MODE_ENTRY && offsetof(Entry, mode) == era::STORE_SETUP_MODE_PTR);
    Entry entries[22] = {};
    entries[0].mode = f1.mem;
    entries[20].mode = host.mem;
    entries[21].mode = helper.mem;
    entries[7].mode = longer.mem;
    alignas(8) uint8_t registry[0x80] = {};
    auto set_range = [&](Entry *b, Entry *e) {
        *reinterpret_cast<Entry **>(registry + era::STORE_SETUP_MODES_BEGIN) = b;
        *reinterpret_cast<Entry **>(registry + era::STORE_SETUP_MODES_END) = e;
    };
    set_range(entries, entries + 22);
    auto all = [](const void *, size_t) { return true; };
    size_t seen = 0;
    expect(era::find_stored_mode(registry, "f50_wk", all, &seen) == helper.mem && seen == 4,
           "the helper mode (stat id 21, listed in no game mode) is found in the store; null ids are skipped");
    expect(era::find_stored_mode(registry, "swofty_f1", all) == host.mem, "the host mode is in the store too");
    std::vector<std::string> labels;
    expect(!era::find_stored_mode(registry, "f51_wk", all, &seen, &labels) && seen == 4 &&
               labels == std::vector<std::string>{"f1", "f50_wk_2", "swofty_f1", "f50_wk"},
           "a helper that is not stored: the labels of the stored modes are collected for the log");
    expect(!era::find_stored_mode(registry, "f50", all) && !era::find_stored_mode(registry, "f50_wk_", all),
           "a label must match whole, not as a prefix");
    expect(!era::find_stored_mode(registry, "", all) && !era::find_stored_mode(nullptr, "f50_wk", all),
           "no name or no registry: nothing found");
    expect(!era::find_stored_mode(registry, "f50_wk", [](const void *, size_t) { return false; }),
           "unreadable memory: nothing is read");
    set_range(entries + 22, entries);
    expect(!era::find_stored_mode(registry, "f50_wk", all), "a store whose end lies before its begin is not walked");
    set_range(entries, reinterpret_cast<Entry *>(reinterpret_cast<uint8_t *>(entries) + 24));
    expect(!era::find_stored_mode(registry, "f1", all), "a store that is not a whole number of entries is not walked");
    set_range(entries, entries + 22);
    expect(era::STORE_SETUP_MODES_BEGIN == 0x48 && era::STORE_SETUP_MODES_END == 0x50 && era::MODE_NAME == 0xd8,
           "Sess_Load_GameSetupModes (0x142a148f0) store at g_Game_Scenarios +0x40: begin +0x48, end +0x50");
}

// A parsed points level as the game holds it: rule byte, bonus, the points column (i32s at +0x08..+0x10).
struct Column {
    uint8_t mem[0x18] = {};
    std::vector<int32_t> v;
    explicit Column(std::vector<int32_t> p) : v(std::move(p)) { v.resize(26, 0); }
    uint8_t *link() // after the column sits in its final place
    {
        int32_t *b = v.data(), *e = v.data() + v.size();
        std::memcpy(mem + era::COLUMN_BEGIN, &b, 8);
        std::memcpy(mem + era::COLUMN_END, &e, 8);
        return mem;
    }
};

struct Preset {
    std::vector<Column> cols;
    std::vector<uint8_t> levels;
    void fill(uint8_t *at, uint8_t rule, int32_t bonus)
    {
        levels.assign(cols.size() * era::LEVEL_SIZE, 0);
        for (size_t i = 0; i < cols.size(); i++) {
            uint8_t *l = levels.data() + i * era::LEVEL_SIZE;
            l[era::LEVEL_RULE] = rule;
            std::memcpy(l + era::LEVEL_BONUS, &bonus, 4);
            uint8_t *c = cols[i].link();
            std::memcpy(l + era::LEVEL_POINTS, &c, 8);
        }
        uint8_t *b = levels.data(), *e = levels.data() + levels.size();
        std::memcpy(at + era::PRESET_LEVELS_BEGIN, &b, 8);
        std::memcpy(at + era::PRESET_LEVELS_END, &e, 8);
    }
};

static void points_tests()
{
    era::Readable ok = [](const void *p, size_t) { return p != nullptr; };
    std::vector<uint8_t> presets(3 * era::PRESET_SIZE, 0);
    Preset stock{{Column({25, 18, 15, 12, 10, 8, 6, 4, 2, 1}), Column({19, 14, 12}), Column({13, 10, 8}), Column({6, 5, 4})}};
    Preset other{{Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2})}};
    Preset era1950{{Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2}), Column({8, 6, 4, 3, 2})}};
    stock.fill(presets.data(), 0, 0);
    other.fill(presets.data() + era::PRESET_SIZE, 0, 0); // same points, no fastest lap point
    era1950.fill(presets.data() + 2 * era::PRESET_SIZE, 1, 1);
    std::vector<int32_t> full = {8, 6, 4, 3, 2};
    full.resize(26, 0);
    era::PointsWant want{full, {full, full, full}, 1, 1};
    const uint8_t *found = era::find_points_preset(ok, presets.data(), presets.data() + presets.size(), want);
    expect(found == presets.data() + 2 * era::PRESET_SIZE, "the box's preset is found by its points, fastest lap rule and bonus");
    want.bonus = 2;
    expect(!era::find_points_preset(ok, presets.data(), presets.data() + presets.size(), want), "another bonus: no preset");
    want.bonus = 1;
    want.reduced[2][0] = 4;
    expect(!era::find_points_preset(ok, presets.data(), presets.data() + presets.size(), want),
           "other reduced points: no preset");
    want.reduced[2][0] = 8;
    expect(!era::find_points_preset(ok, presets.data(), presets.data() + presets.size() - 1, want) &&
               !era::find_points_preset(ok, nullptr, nullptr, want),
           "a preset vector that is not whole presets, or none: no preset");

    // two weekend structures, the second a sprint weekend; sessions: practice, race, race_2 without a preset
    std::vector<uint8_t> mode(0x200, 0), weekends(2 * era::WEEKEND_SIZE, 0), s0(3 * era::SESSION_SIZE, 0),
        s1(era::SESSION_SIZE, 0);
    auto session = [](std::vector<uint8_t> &v, size_t i, uint64_t preset, uint32_t id) {
        std::memcpy(v.data() + i * era::SESSION_SIZE, &preset, 8);
        std::memcpy(v.data() + i * era::SESSION_SIZE + era::SESSION_ID, &id, 4);
    };
    uint64_t stock_ptr = reinterpret_cast<uint64_t>(presets.data());
    session(s0, 0, stock_ptr, 1);
    session(s0, 1, stock_ptr, 15);
    session(s0, 2, 0, 16);
    session(s1, 0, stock_ptr, 15);
    auto span = [](uint8_t *at, size_t b, size_t e, std::vector<uint8_t> &v) {
        uint8_t *p = v.data(), *q = v.data() + v.size();
        std::memcpy(at + b, &p, 8);
        std::memcpy(at + e, &q, 8);
    };
    span(weekends.data(), era::WEEKEND_SESSIONS_BEGIN, era::WEEKEND_SESSIONS_END, s0);
    span(weekends.data() + era::WEEKEND_SIZE, era::WEEKEND_SESSIONS_BEGIN, era::WEEKEND_SESSIONS_END, s1);
    weekends[era::WEEKEND_SIZE + era::WEEKEND_SPRINT] = 1;
    span(mode.data(), era::MODE_WEEKENDS_BEGIN, era::MODE_WEEKENDS_END, weekends);
    auto races = era::race_sessions(ok, mode.data(), true);
    expect(races.size() == 1 && races[0] == reinterpret_cast<uint64_t *>(s0.data() + era::SESSION_SIZE),
           "only the race of the non-sprint weekend that holds a preset is swapped");

    // a sprint weekend beside a plain one: sprint, qualifying, main race
    std::vector<uint8_t> two(0x200, 0), pair(2 * era::WEEKEND_SIZE, 0), s3(3 * era::SESSION_SIZE, 0);
    const uint64_t sprint_points = reinterpret_cast<uint64_t>(presets.data() + era::PRESET_SIZE);
    session(s3, 0, sprint_points, 15);
    session(s3, 1, stock_ptr, 5);
    session(s3, 2, stock_ptr, 16);
    span(pair.data(), era::WEEKEND_SESSIONS_BEGIN, era::WEEKEND_SESSIONS_END, s0);
    span(pair.data() + era::WEEKEND_SIZE, era::WEEKEND_SESSIONS_BEGIN, era::WEEKEND_SESSIONS_END, s3);
    pair[era::WEEKEND_SIZE + era::WEEKEND_SPRINT] = 1;
    span(two.data(), era::MODE_WEEKENDS_BEGIN, era::MODE_WEEKENDS_END, pair);
    auto *sprint = reinterpret_cast<uint64_t *>(s3.data());
    auto *main_race = reinterpret_cast<uint64_t *>(s3.data() + 2 * era::SESSION_SIZE);
    auto with_sprint = era::race_sessions(ok, two.data(), true);
    era::PointsSwaps box;
    for (uint64_t *s : with_sprint)
        box.swap(s, reinterpret_cast<uint64_t>(found));
    expect(with_sprint.size() == 2 && *main_race == reinterpret_cast<uint64_t>(found),
           "a sprint weekend's main race runs on the box's points");
    expect(*sprint == sprint_points, "and its sprint keeps the game's");
    expect(box.put_back() == 2 && *main_race == stock_ptr && *sprint == sprint_points, "put back restores the main race");
    expect(era::race_sessions(ok, two.data(), false).size() == 1, "without the switch sprint weekends are left out");
    expect(!era::sprint_weekends_run(false, false) && era::sprint_weekends_run(true, false),
           "sprint weekends run on the box's points only with the switch on");
    expect(!era::sprint_weekends_run(true, true), "a co-op career keeps the game's on both sides");

    era::PointsSwaps swaps;
    uint64_t ours = reinterpret_cast<uint64_t>(found);
    for (uint64_t *s : races)
        swaps.swap(s, ours);
    expect(*races[0] == ours && swaps.active() == 1, "a press points the race at the box's preset");
    swaps.swap(races[0], ours);
    expect(swaps.put_back() == 1 && *races[0] == stock_ptr && swaps.active() == 0, "put back restores the game's preset once");
    swaps.swap(races[0], ours);
    *races[0] = 0x1234; // the game parsed the mode again
    expect(swaps.put_back() == 0 && *races[0] == 0x1234, "put back leaves a pointer the game changed since the swap");
    swaps.swap(races[0], ours);
    expect(swaps.forget() == 1 && *races[0] == ours && swaps.put_back() == 0, "forget writes nothing");

    *races[0] = stock_ptr;
    uint64_t era_ptr = reinterpret_cast<uint64_t>(presets.data() + 2 * era::PRESET_SIZE);
    auto active = era::active_points(ok, mode.data(), presets.data(), presets.data() + presets.size());
    expect(active && active->race == std::vector<int32_t>({25, 18, 15, 12, 10, 8, 6, 4, 2, 1}) && active->sprint.empty() &&
               active->race_index == 0 && active->bonus == 0 && active->rule == 0 && active->fastest_lap_limit() == 0,
           "the active points are the main race's preset: places without the trailing zeros, no sprint, no fastest lap");

    std::vector<uint8_t> sprint_weekend(era::WEEKEND_SIZE, 0), s2(3 * era::SESSION_SIZE, 0), sprint_mode(0x200, 0);
    session(s2, 0, stock_ptr, 5);
    session(s2, 1, stock_ptr, 15);
    session(s2, 2, era_ptr, 16);
    span(sprint_weekend.data(), era::WEEKEND_SESSIONS_BEGIN, era::WEEKEND_SESSIONS_END, s2);
    sprint_weekend[era::WEEKEND_SPRINT] = 1;
    span(sprint_mode.data(), era::MODE_WEEKENDS_BEGIN, era::MODE_WEEKENDS_END, sprint_weekend);
    active = era::active_points(ok, sprint_mode.data(), presets.data(), presets.data() + presets.size());
    expect(active && active->race == std::vector<int32_t>({8, 6, 4, 3, 2}) &&
               active->sprint == std::vector<int32_t>({25, 18, 15, 12, 10, 8, 6, 4, 2, 1}) && active->race_index == 2 &&
               active->bonus == 1 && active->rule == 1 && active->fastest_lap_limit() == era::FASTEST_LAP_LIMIT &&
               active->race_preset == era_ptr && active->sprint_preset == stock_ptr,
           "a sprint-only mode: the last race session is the race, the first the sprint, the fastest lap from the race");

    std::vector<uint8_t> both_mode(0x200, 0), both(2 * era::WEEKEND_SIZE, 0);
    std::memcpy(both.data(), weekends.data(), era::WEEKEND_SIZE);
    std::memcpy(both.data() + era::WEEKEND_SIZE, sprint_weekend.data(), era::WEEKEND_SIZE);
    span(both_mode.data(), era::MODE_WEEKENDS_BEGIN, era::MODE_WEEKENDS_END, both);
    active = era::active_points(ok, both_mode.data(), presets.data(), presets.data() + presets.size());
    expect(active && active->race == std::vector<int32_t>({25, 18, 15, 12, 10, 8, 6, 4, 2, 1}) &&
               active->sprint == std::vector<int32_t>({25, 18, 15, 12, 10, 8, 6, 4, 2, 1}) && active->race_preset == stock_ptr,
           "a non-sprint structure's race wins over the sprint structure's main race, whose first race is the sprint");
    SwoftyPointsSystem report = era::points_report(*active, "");
    expect(report.source == SWOFTY_POINTS_FROM_GAME && report.preset == 0 && report.race_count == 10 && report.race[0] == 25 &&
               report.sprint_count == 10 && report.fastest_lap_bonus == 0 && report.fastest_lap_limit == 0 && !report.box[0],
           "the report of a game preset names its index");
    active = era::active_points(ok, sprint_mode.data(), presets.data(), presets.data() + presets.size());
    report = era::points_report(*active, "swofty.progressive/1950");
    expect(report.source == SWOFTY_POINTS_FROM_BOX && report.preset == -1 && report.race_count == 5 &&
               report.sprint_count == 10 && report.fastest_lap_bonus == 1 && report.fastest_lap_limit == 10 &&
               std::string(report.box) == "swofty.progressive/1950",
           "the report of a box's preset names the rule and no index");
    expect(!era::active_points(ok, nullptr, nullptr, nullptr) &&
               !era::active_points(ok, std::vector<uint8_t>(0x200, 0).data(), nullptr, nullptr) &&
               !era::active_points([](const void *, size_t) { return false; }, mode.data(), nullptr, nullptr),
           "no mode, no weekend structures or unreadable memory: no active points");
    active = era::active_points(ok, mode.data(), nullptr, nullptr);
    expect(active && active->race_index == -1, "a preset outside the game's list has no index");

    swaps.swap(races[0], ours);
    swaps.name("swofty.progressive/1950");
    expect(swaps.wrote(ours) && !swaps.wrote(stock_ptr) && swaps.name() == "swofty.progressive/1950",
           "the swaps know the box's preset and rule they wrote");
    *races[0] = 0x1234;
    expect(!swaps.wrote(ours), "a pointer the game changed is no longer ours");
    swaps.put_back();
    expect(swaps.name().empty(), "put back forgets the rule");
    expect(era::MODE_WEEKENDS_BEGIN == 0x198 && era::WEEKEND_SIZE == 0x88 && era::SESSION_RACE == 15,
           "GameSetupMode +0x190 weekend structures (re/db structs/GameSetupMode.h, WeekendStructure.h)");
}

static void tyre_change_tests()
{
    era::TyreChangeSwaps swaps;
    Mode a("f1_2024"), b("f1_2024");
    for (size_t i = 0; i < era::TYRE_REQUIREMENT_BYTES; i++) {
        a.mem[era::MODE_TYRE_REQUIREMENTS + i] = uint8_t(i % 3 == 0);
        b.mem[era::MODE_TYRE_REQUIREMENTS + i] = 1;
    }
    a.mem[era::MODE_TYRE_REQUIREMENTS - 1] = 7; // tyre_setup_enabled, next to the flags
    a.mem[era::MODE_TYRE_REQUIREMENTS + era::TYRE_REQUIREMENT_BYTES] = 9;
    auto all = [](Mode &m, uint8_t v) {
        for (size_t i = 0; i < era::TYRE_REQUIREMENT_BYTES; i++)
            if (m.mem[era::MODE_TYRE_REQUIREMENTS + i] != v)
                return false;
        return true;
    };
    swaps.swap(a.mem, false);
    swaps.swap(b.mem, false);
    expect(all(a, 0) && all(b, 0) && swaps.active() == 2 && a.mem[era::MODE_TYRE_REQUIREMENTS - 1] == 7 &&
               a.mem[era::MODE_TYRE_REQUIREMENTS + era::TYRE_REQUIREMENT_BYTES] == 9,
           "a press clears the 39 requirement flags of every host mode and nothing next to them");
    swaps.swap(a.mem, true);
    expect(all(a, 1) && swaps.active() == 2, "a second press keeps the game's flags once");
    expect(swaps.put_back() == 2 && a.mem[era::MODE_TYRE_REQUIREMENTS] == 1 && a.mem[era::MODE_TYRE_REQUIREMENTS + 1] == 0 &&
               all(b, 1) && swaps.active() == 0,
           "put back restores the game's flags in every swapped mode");
    swaps.swap(a.mem, false);
    a.mem[era::MODE_TYRE_REQUIREMENTS + 5] = 1; // the game reloaded the mode since the press
    expect(swaps.put_back() == 0 && a.mem[era::MODE_TYRE_REQUIREMENTS + 5] == 1, "put back leaves flags the game changed");
    swaps.swap(a.mem, true);
    expect(swaps.forget() == 1 && all(a, 1) && swaps.put_back() == 0, "forget writes nothing");
    swaps.swap(nullptr, true);
    expect(swaps.active() == 0, "no mode: nothing is swapped");
    expect(era::MODE_TYRE_REQUIREMENTS == 0x8b && era::MODE_TYRE_REQUIREMENTS + era::TYRE_REQUIREMENT_BYTES == 0xb2 &&
               era::MODE_TYRE_REQUIREMENTS + era::TYRE_REQUIREMENT_BYTES < era::MODE_TYRE_WARMERS,
           "GameSetupMode +0x8b..+0xb1 tyre regulation requirements (re/db structs/GameSetupMode.h)");
}

static void setup_guard_tests()
{
    era::DrsSwaps swaps;
    Mode a("f1_2024"), b("f1_2024");
    era::DrsHolder *never = swaps.holder("swofty_drs_never_1a2b3c4d");
    swaps.swap(a.mem, never);
    swaps.swap(b.mem, never);
    void *reused = reinterpret_cast<void *>(uintptr_t(0x5eed5eed5eed));
    *reinterpret_cast<void **>(a.mem + era::MODE_DRS_GROUP) = reused;
    *reinterpret_cast<void **>(b.mem + era::MODE_DRS_GROUP) = never;
    expect(swaps.forget() == 2 && swaps.active() == 0 && a.field() == reused && b.field() == never,
           "forget drops every swap and writes nothing into the modes, even one that still holds the rule's holder");
    expect(swaps.put_back() == 0 && b.field() == never, "a put back after forget has nothing to write back");
    expect(swaps.holder("swofty_drs_never_1a2b3c4d") == never, "forget keeps the holders at their addresses");
    swaps.swap(a.mem, never);
    expect(swaps.active() == 1 && a.field() == never, "a press after a rebuild swaps the new mode again");

    expect(era::availability_drop_line({}).empty(), "a rebuild with nothing kept logs nothing");
    std::string line = era::availability_drop_line({2, 3, true});
    expect(line.find("2 narrowed entrant setup mode(s)") != std::string::npos &&
               line.find("3 DRS group swap(s)") != std::string::npos && line.find("the Time Trial hold") != std::string::npos &&
               line.find("without writing them back") != std::string::npos,
           "the drop line names the narrowing, the DRS swaps and the Time Trial hold: " + line);
    std::string drs_only = era::availability_drop_line({0, 1, false});
    expect(drs_only.find("1 DRS group swap(s) without") != std::string::npos && drs_only.find("narrowed") == std::string::npos,
           "the drop line names only what was kept: " + drs_only);
}

// A VM node as the game constructs a reference node (0x14083c570): its own handle at +0x8 heads its holder list.
struct Node {
    alignas(8) uint8_t mem[0x30] = {};
    Node()
    {
        self() = {mem, nullptr, nullptr};
        holders() = &self();
        refs() = 2;
    }
    era::Handle &self() { return *reinterpret_cast<era::Handle *>(mem + 8); }
    void *&holders() { return *reinterpret_cast<void **>(mem + era::NODE_HOLDERS); }
    int16_t &refs() { return *reinterpret_cast<int16_t *>(mem + era::NODE_REFS); }
};

static Node &node_of(uint8_t *mem) { return *reinterpret_cast<Node *>(mem); }

struct Set {
    era::Handle list, selected;
};

// The handle part of FeTile_Clear_EraTileSet_Thunk (0x14bd31910): unlink from the holder list, release.
static void game_unlink(era::Handle &h)
{
    if (!h.node)
        return;
    auto *next = static_cast<era::Handle *>(h.next), *prev = static_cast<era::Handle *>(h.prev);
    if (prev)
        prev->next = next;
    if (next)
        next->prev = prev;
    if (node_of(h.node).holders() == &h)
        node_of(h.node).holders() = next;
    node_of(h.node).refs()--;
    h = {};
}

// The holder walk of the game's node teardown (0x1442b3e30): every holder but the node's own is cut loose
// and releases the node it holds.
static void game_teardown(Node &n)
{
    for (void *p = n.holders(); p;) {
        auto *h = static_cast<era::Handle *>(p);
        p = h->next;
        h->next = h->prev = nullptr;
        if (h == &n.self() || !h->node)
            continue;
        if (node_of(h->node).holders() == h)
            node_of(h->node).holders() = nullptr;
        node_of(h->node).refs()--;
        h->node = nullptr;
    }
}

static std::vector<era::Handle *> chain(Node &n)
{
    std::vector<era::Handle *> out;
    for (void *p = n.holders(); p && out.size() < 16; p = static_cast<era::Handle *>(p)->next)
        out.push_back(static_cast<era::Handle *>(p));
    return out;
}

static bool consistent(Node &n)
{
    void *prev = nullptr;
    for (era::Handle *h : chain(n)) {
        if (h->prev != prev || h->node != n.mem)
            return false;
        prev = h;
    }
    return chain(n).size() < 16;
}

static bool holds(Node &n, const era::Handle &h)
{
    for (era::Handle *p : chain(n))
        if (p == &h)
            return true;
    return false;
}

static void coop_tests()
{
    const uint64_t LIST = 0x3b7b786e0;
    era::CoopLoad load;
    expect(load.stops(0) == era::LIST_STOP, "co-op list: a read before any load is worded as no career's");
    load.begin("online_career");
    expect(load.stops(0) == era::COOP_STOP, "co-op list: a Co-op career without a list stops");
    expect(!load.stops(LIST), "co-op list: a Co-op career with a list goes on, also when the list came after the load began");
    for (const char *mode : {"driver_career", "my_team", "grand_prix", "online_custom", "time_trial", ""}) {
        era::CoopLoad other;
        other.begin(mode);
        expect(other.stops(0) == era::LIST_STOP, std::string("co-op list: any other mode stops without a list: ") + mode);
        expect(!other.stops(LIST), std::string("co-op list: a list goes on: ") + mode);
    }
    load.begin("driver_career");
    expect(load.stops(0) == era::LIST_STOP, "co-op list: the load after a Co-op career's is worded anew");
    expect(std::string(era::COOP_STOP).find("Co-op career load stopped: ") == 0 &&
               std::string(era::LIST_STOP).find("Entrant list load stopped: ") == 0,
           "co-op list: the launcher finds the stop by its first words");
}

static void coop_rows_tests()
{
    std::map<uintptr_t, uint8_t> bytes;
    auto put = [&](uintptr_t at, uint64_t value, size_t size) {
        for (size_t i = 0; i < size; ++i)
            bytes[at + i] = uint8_t(value >> (8 * i));
    };
    auto read = [&](uintptr_t at, auto &value) {
        uint64_t got = 0;
        for (size_t i = 0; i < sizeof value; ++i) {
            auto b = bytes.find(at + i);
            if (b == bytes.end())
                return false;
            got |= uint64_t(b->second) << (8 * i);
        }
        value = static_cast<std::remove_reference_t<decltype(value)>>(got);
        return true;
    };
    const uintptr_t MANAGER = 0x10000, SYSTEM = 0x20000, ENTRANTS = 0x30000, TEAMS = 0x40000, CARS = 0x50000;
    auto table = [&](uintptr_t at, uintptr_t slots, uint16_t count, std::set<uint16_t> loaded) {
        put(at + 0x8, slots, 8);
        put(at + 0x10, slots + count * 0x10u, 8);
        for (uint16_t id = 0; id < count; ++id)
            put(slots + id * 0x10u + 0x8, loaded.count(id) ? 0x99000 : 0, 8);
    };
    struct Seat {
        uint16_t team, car;
        uint8_t team_kind = 0, car_kind = 0;
    };
    auto grid = [&](const std::vector<Seat> &seats) {
        put(MANAGER + 0x2e0, ENTRANTS, 8);
        put(MANAGER + 0x2e8, ENTRANTS + seats.size() * 0x88, 8);
        for (size_t i = 0; i < seats.size(); ++i) {
            put(ENTRANTS + i * 0x88 + 0x58, seats[i].team_kind, 1);
            put(ENTRANTS + i * 0x88 + 0x5a, seats[i].team, 2);
            put(ENTRANTS + i * 0x88 + 0x5c, seats[i].car_kind, 1);
            put(ENTRANTS + i * 0x88 + 0x5e, seats[i].car, 2);
        }
    };
    auto line = [&] { return era::coop_rows_line("StateLoadSession Entering", era::coop_rows(read, MANAGER)); };
    put(MANAGER + 0x2f8, 0, 1);
    put(MANAGER + 0xf78, SYSTEM, 8);
    put(SYSTEM + 0x2c8, TEAMS, 8);
    put(SYSTEM + 0x328, CARS, 8);
    table(TEAMS, 0x60000, 660, {476, 477, 659});
    table(CARS, 0x70000, 700, {208, 209, 644});

    grid({{476, 208}, {477, 209}, {659, 644}, {16383, 16383}});
    std::string l = line();
    expect(l == "co-op rows StateLoadSession Entering: entrants 4, not loaded on this PC: 0 of 3 teams, 0 of 3 cars, list being "
                "changed: no",
           "co-op rows: a career whose rows are all here counts none, and an empty seat is never counted: " + l);
    grid({{476, 893}, {477, 894}, {693, 904}, {693, 904}, {16383, 16383}});
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: entrants 5, not loaded on this PC: 2 of 4 teams (693), 4 of 4 cars "
                "(893,894,904), list being changed: no",
           "co-op rows: ids past the table's end are missing, counted per entrant and named once: " + l);
    grid({{478, 210}, {476, 208}});
    l = line();
    expect(l.find("1 of 2 teams (478), 1 of 2 cars (210)") != std::string::npos,
           "co-op rows: an empty slot inside the table is missing: " + l);
    grid({{900, 900, 1, 1}, {476, 208}});
    l = line();
    expect(l.find("0 of 1 teams, 0 of 1 cars") != std::string::npos, "co-op rows: a custom team or car is no row: " + l);
    std::vector<Seat> many;
    for (uint16_t i = 0; i < 26; ++i)
        many.push_back({476, uint16_t(800 + i)});
    grid(many);
    l = line();
    expect(l.find("26 of 26 cars (800,") != std::string::npos && l.find(",823 and 2 more)") != std::string::npos,
           "co-op rows: the line names at most 24 ids: " + l);
    grid({{476, 208}});
    put(SYSTEM + 0x328, 0xdead0000, 8);
    l = line();
    expect(l.find("0 of 1 teams, 0 of 1 cars [1 not read]") != std::string::npos,
           "co-op rows: a table that can't be read is not a missing car: " + l);
    put(MANAGER + 0x2e8, ENTRANTS + 1, 8);
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: not checked: no entrants found (list of 1 bytes), list being changed: no",
           "co-op rows: a broken entrants vector is not walked and not called good: " + l);
    grid({});
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: not checked: no entrants found (list of 0 bytes), list being changed: no",
           "co-op rows: an empty list is not a good result: " + l);
    put(SYSTEM + 0x328, CARS, 8);
    grid({{900, 900, 1, 1}, {16383, 16383}});
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: entrants 2, not loaded on this PC: teams not checked (no entrant "
                "names one), cars not checked (no entrant names one), list being changed: no",
           "co-op rows: custom teams and empty seats alone are not a good result: " + l);
    many.assign(212, {476, 208});
    many[64] = {693, 208};
    many[211] = {476, 904};
    grid(many);
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: entrants 212, not loaded on this PC: 1 of 212 teams (693), 1 of 212 "
                "cars (904), list being changed: no",
           "co-op rows: a career's whole list is checked, past a grid's 64 entrants: " + l);
    put(MANAGER + 0x2e8, ENTRANTS + 1024 * 0x88, 8);
    expect(era::coop_rows(read, MANAGER).entrants == 1024, "co-op rows: 1024 entrants are still a career's list");
    put(MANAGER + 0x2e8, ENTRANTS + 1025 * 0x88, 8);
    l = line();
    expect(
        l ==
            "co-op rows StateLoadSession Entering: not checked: no entrants found (list of 139400 bytes), list being changed: no",
        "co-op rows: a list longer than any career's is not walked: " + l);
    bytes.erase(MANAGER + 0x2e8);
    l = line();
    expect(
        l ==
            "co-op rows StateLoadSession Entering: not checked: no entrants found (list of unknown size), list being changed: no",
        "co-op rows: a list that can't be read is not a good result: " + l);
    grid({{476, 208}});
    put(MANAGER + 0x2f8, 1, 1);
    l = line();
    expect(l == "co-op rows StateLoadSession Entering: entrants 1, not loaded on this PC: 0 of 1 teams, 0 of 1 cars, list "
                "being changed: yes",
           "co-op rows: a list the game is changing says so: " + l);
    grid({});
    l = line();
    expect(l.find("(list of 0 bytes), list being changed: yes") != std::string::npos,
           "co-op rows: an empty list the game is changing says so too: " + l);
    put(MANAGER + 0x2f8, 7, 1);
    l = line();
    expect(l.find(", list being changed: unknown value 7") != std::string::npos,
           "co-op rows: a value nobody has seen is not called yes: " + l);
    bytes.erase(MANAGER + 0x2f8);
    grid({{476, 208}});
    l = line();
    expect(l.find("0 of 1 teams, 0 of 1 cars, list being changed: not read") != std::string::npos,
           "co-op rows: a byte that can't be read is not called no, and the rows are still counted: " + l);
}

static void continue_tests()
{
    std::vector<uint16_t> saved{518, 517, 514, 520, 512, 519, 518, 513, 513, 516, 520,
                                511, 510, 519, 514, 515, 515, 511, 517, 512, 516, 510};
    std::vector<era::ListTeams> lists{
        {"f1_2025", {0, 1, 2, 3, 4, 5, 6, 7, 8, 9}},
        {"cs_f1_2017", {521, 522, 523, 524, 525, 526, 527, 528, 529, 530}},
        {"cs_f1_2016", {510, 511, 512, 513, 514, 515, 516, 517, 518, 519, 520, era::NO_TEAM}},
    };
    era::ContinuePick p = era::continue_list(lists, saved, "", "swofty_f1");
    expect(p.index == 2 && p.line.find("loading cs_f1_2016, which holds all 11 teams") != std::string::npos,
           "Continue with an empty list loads the list holding every team of the saved entrants: " + p.line);
    p = era::continue_list(lists, saved, "cs_f1_2017", "swofty_f1");
    expect(p.index == 2, "the teams win over a pressed box whose list doesn't hold them");
    std::vector<era::ListTeams> twice{lists[2], {"cs_f1_2016_copy", lists[2].teams}};
    p = era::continue_list(twice, saved, "cs_f1_2016_copy", "swofty_f1");
    expect(p.index == 1, "of two lists holding the teams, the pressed box's is loaded");
    std::vector<uint16_t> moved{646, 652, 559, 572, 600, 601, 602, 603, 604, 605, 606};
    p = era::continue_list(lists, moved, "cs_f1_2017", "swofty_f1");
    expect(p.index == 1 && p.line.find("the box pressed last") != std::string::npos,
           "teams no list holds fall back to the pressed box's list: " + p.line);
    p = era::continue_list(lists, moved, "", "swofty_f1");
    expect(p.index < 0 && p.line.find("no box was pressed") != std::string::npos, "nothing to load is said: " + p.line);
    std::string stop = era::continue_stop("", p, true);
    expect(stop.find("Grand Prix load stopped: ") == 0 && stop.find("646") != std::string::npos &&
               stop.find("start a new Grand Prix") != std::string::npos,
           "no list and no press stops the load with the teams it looked for: " + stop);
    expect(era::continue_stop("", p, false).empty(), "a list the game set is never stopped for");
    p = era::continue_list(lists, {}, "", "swofty_f1");
    expect(p.index < 0, "no saved entrants match no list");
    p = era::continue_list(lists, {era::NO_TEAM, 0}, "", "f1");
    expect(p.index < 0, "unresolved team ids match no list");

    std::vector<std::string> names{"f1_2025", "cs_f1_2016", "f1_career_progressive"};
    era::CareerListPick c = era::career_list(names, "f1_career_progressive", {}, "f1_26");
    expect(c.index == 2 && c.line.find("named like the career's data group") != std::string::npos,
           "a Driver Career with an empty list loads the list named like its data group: " + c.line);
    c = era::career_list(names, "other_group", {"cs_f1_2016"}, "f1_26");
    expect(c.index == 1 && c.line.find("content the career runs") != std::string::npos,
           "without a list for the data group, the list of the career's content is loaded: " + c.line);
    c = era::career_list(names, "", {"nothing"}, "f1_26");
    expect(c.index < 0 && c.line.find("(none)") != std::string::npos, "no data group and no matching content picks nothing");
    c = era::career_list({}, "f1_career_progressive", {}, "");
    expect(c.index < 0 && c.line.find("offers 0 lists") != std::string::npos && c.line.find("setup mode ?") != std::string::npos,
           "a setup mode without lists picks nothing: " + c.line);
    expect(era::career_stop(c).find("Driver Career load stopped: ") == 0 &&
               era::career_stop(c).find("instead of crashing") != std::string::npos,
           "no list stops the load with the reason");
    expect(era::career_stops(c, false), "a Driver Career whose pick finds no list stops");

    c = era::career_list(names, "f1_career_progressive", {}, "f1_26", true);
    expect(c.index == 2 && c.line.find("in an online career in a room") != std::string::npos &&
               c.line.find("named like the career's data group") != std::string::npos && !era::career_stops(c, true),
           "an online career in a room whose addon set is known loads the list named like its data group: " + c.line);
    expect(era::career_list(names, "f1_career_progressive", {}, "f1_26").line.find("in a Driver Career") != std::string::npos,
           "a Driver Career's pick reads as before");
    c = era::career_list({"f1_2025", "f1_custom_team"}, "f1_career_2025", {}, "f1", true);
    expect(c.index < 0 && !era::career_stops(c, true) &&
               era::career_kept(c).find("the online career's session loads as the game set it up") != std::string::npos,
           "an online career in a room whose pick finds no list goes on; no game of the room closes alone: " +
               era::career_kept(c));
    expect(swofty_core::apply::facts::box_mode("online_career", false) == "online_career" &&
               swofty_core::apply::facts::box_mode("online_career", true) == "driver_career",
           "only in a room with a known addon set does an online career's session load take the Driver Career list path");

    era::IdAliases aliases;
    std::string doc =
        R"({"version":1,"tables":{"teams":{"646":510,"652":511,"559":512,"3":9,"0":4,"99999":5},"vehicles":{"700":701}}})";
    expect(era::parse_aliases(doc, aliases), "the alias file parses");
    expect(aliases.teams.size() == 4 && !aliases.teams.count(0) && !aliases.teams.count(uint16_t(99999)) &&
               aliases.teams.at(646) == 510 && aliases.vehicles.at(700) == 701,
           "ids outside the saved range or zero are left out");
    expect(!era::parse_aliases("{\"version\":2}", aliases) && !era::parse_aliases("nope", aliases),
           "an unknown version or text is refused");
    std::vector<uint16_t> hashed{646, 652, 559, 646, 652};
    era::AliasedPick ap = era::continue_list_aliased(lists, hashed, "", "swofty_f1", aliases);
    expect(ap.remapped && ap.pick.index == 2 && ap.teams == std::vector<uint16_t>({510, 511, 512, 510, 511}) &&
               ap.pick.line.find("after mapping the saved team ids 559,646,652 to 510,511,512") != std::string::npos,
           "saved hashed teams map to the current ones and a list holds them: " + ap.pick.line);
    ap = era::continue_list_aliased(lists, saved, "", "swofty_f1", aliases);
    expect(!ap.remapped && ap.pick.index == 2 && ap.teams == saved, "teams a list already holds are not mapped");
    ap = era::continue_list_aliased(lists, hashed, "", "swofty_f1", era::IdAliases{});
    expect(!ap.remapped && ap.pick.index < 0, "without aliases the teams stay unmatched");
    expect(era::saved_predates(aliases, {9, 646, 4}) && !era::saved_predates(aliases, {9, 4, 510}) &&
               !era::saved_predates(aliases, {0, era::NO_TEAM}) && !era::saved_predates(era::IdAliases{}, hashed),
           "a career vector is mapped only when one of its teams is an earlier id");
    expect(era::saved_predates(aliases, {9, 4}, {700, 5}, {}) && !era::saved_predates(aliases, {9, 4}, {701, 5}, {}) &&
               !era::saved_predates(aliases, {9, 4}, {era::NO_TEAM, 0}, {era::NO_TEAM}),
           "a career vector whose teams kept their ids is mapped when one of its vehicles is an earlier id");
    std::vector<uint16_t> stray{646, 4000};
    ap = era::continue_list_aliased(lists, stray, "cs_f1_2017", "swofty_f1", aliases);
    expect(!ap.remapped && ap.pick.index == 1, "a mapping no list holds falls back to the pressed box as before");

    namespace trk = swofty_core::apply::tracks;
    trk::Base base;
    expect(era::track_missing(base, "game/bahrain24").empty(), "a base not built yet stops nothing");
    base.ready = true;
    trk::BaseTrack bahrain;
    bahrain.id = "game/bahrain";
    bahrain.code = "bahrain";
    bahrain.stat_id = 3;
    trk::BaseTrack hockenheim;
    hockenheim.id = "mod.hockenheim/hockenheim";
    hockenheim.code = "hockenheim";
    hockenheim.stat_id = 43;
    hockenheim.kind = trk::Kind::older;
    base.tracks = {bahrain, hockenheim};
    base.dormant = {"game/bahrain24", "game/sochi"};
    expect(era::track_missing(base, "game/bahrain").empty(), "a stock track of the base loads");
    expect(era::track_missing(base, "game/hockenheim").empty(), "a track made for 1.5 found by its code loads");
    expect(era::track_missing(base, "mod.hockenheim/hockenheim").empty(), "a track found by its id loads");
    expect(era::track_missing(base, "").empty(), "an unread track stops nothing");
    std::string gone = era::track_missing(base, "game/bahrain24");
    expect(gone.find("game/bahrain24 is not a track of this build") != std::string::npos &&
               gone.find("dormant row with no track archive") != std::string::npos,
           "a saved weekend at a dormant row whose addon is off is named: " + gone);
    trk::BaseTrack sepang;
    sepang.id = "mod.bahrain24/bahrain24";
    sepang.code = "bahrain24";
    sepang.kind = trk::Kind::record;
    base.tracks.push_back(sepang);
    expect(era::track_missing(base, "game/bahrain24").empty(), "the same row filled by its track record loads");
    base.tracks.pop_back();
    trk::Base none;
    none.ready = true;
    expect(era::track_missing(none, "game/melbourne").empty() && era::track_missing(none, "game/silverstone").empty(),
           "a stock track loads when the base holds no tracks (no track addon on)");
    expect(era::track_missing(none, "game/austria_reverse").empty() &&
               era::track_missing(none, "game/silverstone_reverse").empty() &&
               era::track_missing(none, "game/zandvoort_reverse").empty(),
           "a stock reverse layout loads when the base holds no tracks (no track addon on)");
    expect(era::track_missing(base, "game/austria_reverse").empty(), "a stock reverse layout missing from a built base loads");
    expect(!era::track_missing(none, "game/monza_reverse").empty(), "a reverse layout the game does not ship still stops");
    expect(!era::track_missing(none, "game/bahrain24").empty(), "a dormant row still stops with no track addon on");
    expect(!era::track_missing(none, "mod.hockenheim/hockenheim").empty(), "an addon track whose addon is off still stops");
    expect(era::track_missing(base, "game/melbourne").empty(), "a stock track missing from a built base loads");
    era::ContinuePick fine;
    fine.index = 0;
    stop = era::continue_stop(gone, fine, false);
    expect(stop.find("Grand Prix load stopped: the saved weekend's track game/bahrain24") == 0,
           "a missing track stops the load even when the list is set: " + stop);
    stop = era::continue_stop(gone, p, true);
    expect(stop.find("bahrain24") != std::string::npos && stop.find("no list holds") != std::string::npos,
           "both reasons are named together: " + stop);
}

struct GridSetup {
    alignas(8) uint8_t mem[0x300] = {};
    explicit GridSetup(int32_t limit) { set(limit); }
    void set(int32_t v) { *reinterpret_cast<int32_t *>(mem + era::ENTRANT_SETUP_MAX_ENTRANTS) = v; }
    int32_t get() const { return *reinterpret_cast<const int32_t *>(mem + era::ENTRANT_SETUP_MAX_ENTRANTS); }
};

// An entrant setup mode's list array (the lists at +0x130, their count at +0x230, max_entrants at +0x268) over 16 fake
// list objects, laid out like swofty_f1's Time Trial mode in the illanori bundle: the 24-car bdy_s5_2010 first.
struct Esm {
    alignas(8) uint8_t mem[0x300] = {};
    int objects[era::ESM_LIST_SLOTS] = {};
    std::vector<void *> original;
    explicit Esm(size_t n, int32_t max_entrants = 24)
    {
        for (size_t i = 0; i < n; ++i)
            original.push_back(&objects[i]);
        reset();
        limit() = max_entrants;
    }
    void reset()
    {
        memcpy(era::esm_lists(mem), original.data(), original.size() * sizeof(void *));
        era::esm_list_count(mem) = int64_t(original.size());
    }
    void *list(size_t i) { return &objects[i]; }
    int32_t &limit() { return *reinterpret_cast<int32_t *>(mem + era::ENTRANT_SETUP_MAX_ENTRANTS); }
    std::vector<void *> now()
    {
        int64_t n = era::esm_list_count(mem);
        void **arr = era::esm_lists(mem);
        return std::vector<void *>(arr, arr + std::max<int64_t>(n, 0));
    }
    bool whole() { return now() == original; }
};

struct TtLoad {
    era::ListCut stack[16];
    size_t used = 0;
    era::TtHold held;
    bool holding = false;
    std::vector<const era::ListCut *> failed;
    auto on_failed()
    {
        return [this](const era::ListCut &n) { failed.push_back(&n); };
    }
    void load(Esm &esm, size_t fit_slot, const std::vector<size_t> &cut)
    {
        held = {};
        held.esm = esm.mem;
        era::swap_into_first(held, esm.mem, fit_slot);
        held.limit_was = esm.limit();
        esm.limit() = era::time_trial_limit(esm.limit());
        holding = true;
        for (size_t i : cut)
            era::cut_list(stack, used, std::size(stack), esm.mem, esm.list(i));
    }
};

static void cut_restore_tests()
{
    {
        Esm esm(16);
        TtLoad tt;
        tt.load(esm, 5, {7, 9, 12, 14});
        expect(esm.now().size() == 12 && esm.now()[0] == esm.list(5) && tt.used == 1 && esm.limit() == 23,
               "the 2010 load swaps the Time Trial list into slot 0, cuts 4 lists after it and lowers max_entrants");
        era::CutsPutBack r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, true, tt.on_failed());
        expect(r.put == 1 && r.failed == 0 && tt.failed.empty() && esm.whole() && esm.limit() == 24 && tt.used == 0 &&
                   !tt.holding,
               "the unload puts the cut back before the swap: all 16 lists are back in their order, max_entrants 24");
    }
    {
        Esm esm(16);
        TtLoad tt;
        tt.load(esm, 5, {7, 9, 12, 14});
        era::put_back_hold(tt.held);
        tt.holding = false;
        era::CutsPutBack r = era::put_back_cuts(tt.stack, tt.used, true, tt.on_failed());
        auto out = tt.failed.empty() ? std::vector<void *>{} : era::left_out(*tt.failed[0]);
        expect(r.put == 0 && r.failed == 1 && esm.now().size() == 12 && tt.used == 0,
               "the old order (swap first, then the cut) changes the array, so the cut is not put back and not counted");
        expect(out == std::vector<void *>{esm.list(7), esm.list(9), esm.list(12), esm.list(14)},
               "the failed entry names the 4 lists it left out, in the mode's order");
    }
    {
        Esm esm(16);
        TtLoad tt;
        tt.load(esm, 5, {1, 2, 9});
        era::CutsPutBack r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, true, tt.on_failed());
        expect(r.put == 1 && r.failed == 0 && esm.whole(),
               "a cut before the swapped slot shifts it, and the cut-first order still puts every list back unswapped");
    }
    {
        Esm esm(16);
        TtLoad tt;
        tt.load(esm, 5, {1, 2, 9});
        era::put_back_hold(tt.held);
        era::put_back_cuts(tt.stack, tt.used, true, tt.on_failed());
        expect(esm.now().size() == 16 && esm.now()[0] == esm.list(5) && !esm.whole(),
               "the old order with a cut before the swapped slot leaves the Time Trial list stuck in slot 0");
    }
    {
        Esm esm(16);
        TtLoad tt;
        for (size_t i : {3, 4})
            era::cut_list(tt.stack, tt.used, std::size(tt.stack), esm.mem, esm.list(i));
        expect(tt.used == 1 && tt.stack[0].kept == 14 && tt.stack[0].count == 16,
               "a second cut of the same mode extends its entry instead of pushing another");
        tt.load(esm, 6, {10, 11});
        expect(tt.used == 1 && tt.stack[0].kept == 12, "the load's cut extends the entry of a stock press's keep");
        era::CutsPutBack r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, true, tt.on_failed());
        expect(r.put == 1 && esm.whole() && esm.limit() == 24,
               "the entry made before the swap puts the whole array back; the swap then finds nothing to undo");
    }
    {
        Esm host(16), other(8);
        TtLoad tt;
        tt.load(host, 5, {7, 9});
        era::cut_list(tt.stack, tt.used, std::size(tt.stack), other.mem, other.list(2));
        era::ListCut &narrowed = tt.stack[tt.used++];
        narrowed = {};
        Esm press(4);
        narrowed.setup = press.mem;
        narrowed.count = 4;
        narrowed.kept = 1;
        memcpy(narrowed.lists, press.original.data(), 4 * sizeof(void *));
        narrowed.kept_lists[0] = press.list(2);
        era::esm_lists(press.mem)[0] = press.list(2);
        era::esm_list_count(press.mem) = 1;
        era::esm_lists(other.mem)[0] = other.list(7);
        era::CutsPutBack r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, true, tt.on_failed());
        expect(r.put == 1 && r.failed == 1 && tt.failed.size() == 1 && host.whole() && !other.whole(),
               "a mode the game changed since is not overwritten: 1 of 2 Time Trial entries put back, 1 counted failed");
        expect(tt.used == 1 && tt.stack[0].setup == press.mem && era::esm_list_count(press.mem) == 1,
               "the unload leaves a box press's narrowing on the stack and in its mode");
        era::put_back_cuts(tt.stack, tt.used, false, tt.on_failed());
        expect(tt.used == 0 && press.whole(), "a restore of every entry puts the narrowing back too");
    }
    {
        Esm esm(16);
        TtLoad tt;
        era::cut_list(tt.stack, tt.used, std::size(tt.stack), esm.mem, esm.list(3));
        era::CutsPutBack r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, false, tt.on_failed());
        expect(r.put == 0 && tt.used == 1 && esm.now().size() == 15,
               "a press without a held swap leaves the Time Trial cuts for the unload");
        tt.used = 0;
        esm.reset();
        tt.load(esm, 5, {8});
        r = era::end_hold(tt.stack, tt.used, tt.held, tt.holding, false, tt.on_failed());
        expect(r.put == 1 && tt.used == 0 && esm.whole() && !tt.holding,
               "a press or a load that ends a held swap puts that load's cut back first");
    }
    {
        Esm esm(4);
        era::ListCut full[2];
        size_t used = 2;
        full[0].setup = full[1].setup = nullptr;
        expect(!era::cut_list(full, used, 2, esm.mem, esm.list(1)) && esm.whole() && used == 2,
               "with the restore stack full a cut is not made");
    }
    std::string line =
        era::put_back_failed_line({"bdx_s5_2012", "bdx_s5_2012_tt", "ms_f1_2014", "f1_2022_supercar"}, 12, 12, true);
    expect(line.find("Time Trial guard") != std::string::npos &&
               line.find("bdx_s5_2012, bdx_s5_2012_tt, ms_f1_2014, f1_2022_supercar stay out") != std::string::npos &&
               line.find("12 now, 12 left") != std::string::npos,
           "a failed put-back names the lists that stay out (" + line + ")");
}

static void grid_limit_tests()
{
    GridSetup press(20);
    era::GridLimit pressed;
    std::string line = pressed.raise(press.mem, 22);
    expect(press.get() == 22 && !line.empty() && line.find("20 -> 22") != std::string::npos &&
               line.find("clamped") == std::string::npos,
           "a box press on a 22-car list raises max_entrants from 20 to 22");
    pressed.restore();
    expect(press.get() == 20, "the put-back restores max_entrants to 20");
    pressed.restore();
    expect(press.get() == 20, "a second put-back changes nothing");

    GridSetup small(20);
    era::GridLimit none;
    expect(none.raise(small.mem, 18).empty() && small.get() == 20, "a list within the limit leaves max_entrants alone");
    expect(none.raise(small.mem, 20).empty() && small.get() == 20, "a list equal to the limit leaves max_entrants alone");
    expect(none.raise(small.mem, 0).empty() && none.raise(nullptr, 24).empty(),
           "an unread car count or setup mode changes nothing");
    GridSetup unset(0);
    expect(none.raise(unset.mem, 24).empty() && unset.get() == 0, "a max_entrants of 0 is left alone");

    GridSetup clamp(20);
    era::GridLimit clamped;
    line = clamped.raise(clamp.mem, 40);
    expect(clamp.get() == 22 && line.find("clamped to 22 cars") != std::string::npos,
           "a 40-car list clamps max_entrants to the stock 22 cars and says so");
    clamped.restore();
    expect(clamp.get() == 20, "the clamped limit is restored too");
    GridSetup at_table(26);
    expect(none.raise(at_table.mem, 40).empty() && at_table.get() == 26,
           "a limit already at the table size is not lowered or logged");

    GridSetup moved(20);
    era::GridLimit stale;
    stale.raise(moved.mem, 21);
    moved.set(22);
    stale.restore();
    expect(moved.get() == 22, "a limit someone else changed since the raise is not overwritten on put-back");

    GridSetup career(20);
    era::GridLimit box, cont;
    box.raise(career.mem, 22);
    expect(cont.raise(career.mem, 22).empty() && career.get() == 22,
           "the Continue path finds a limit a box press already raised");
    cont.restore();
    expect(career.get() == 22, "...and its put-back leaves the press's raise to the press's put-back");
    box.restore();
    expect(career.get() == 20, "the press's put-back restores it");

    GridSetup resume(20);
    era::GridLimit load;
    line = load.raise(resume.mem, 22);
    expect(resume.get() == 22 && line.find("clamped") == std::string::npos,
           "the Continue path (no box press) raises max_entrants to a 22-car list's count");
    line = load.raise(resume.mem, 24);
    expect(resume.get() == 22 && line.find("clamped to 22 cars") != std::string::npos,
           "a 24-car list is clamped to the stock 22 cars");
    line = load.raise(resume.mem, 21);
    expect(resume.get() == 21 && line.find("20 -> 21") != std::string::npos, "a new raise first puts the earlier one back");
    load.restore();
    expect(resume.get() == 20, "the Continue path's put-back restores max_entrants to 20");

    expect(era::grid_raise_cap(0) == 22 && era::grid_raise_cap(20) == 22 && era::grid_raise_cap(22) == 22 &&
               era::grid_raise_cap(23) == 23 && era::grid_raise_cap(24) == 24 && era::grid_raise_cap(26) == 24,
           "a package past 22 seats raises the cap to its seats, at most the 24 of My Team's stock grid");

    GridSetup after_2013(22);
    era::GridLimit sw2010;
    line = sw2010.raise(after_2013.mem, 24, 24);
    expect(after_2013.get() == 24 && line.find("22 -> 24 for a list of 24 cars") != std::string::npos &&
               line.find("clamped") == std::string::npos,
           "a 24-seat package box raises the 22 a 22-seat package left at boot to 24 (" + line + ")");
    sw2010.restore();
    expect(after_2013.get() == 22, "its put-back restores the boot's 22");

    GridSetup boot_24(24);
    era::GridLimit sw2011;
    expect(sw2011.raise(boot_24.mem, 24, 24).empty() && boot_24.get() == 24,
           "a 24-seat package box leaves a boot limit of 24 alone");
    GridSetup boot_20(20);
    line = sw2011.raise(boot_20.mem, 24, 24);
    expect(boot_20.get() == 24 && line.find("20 -> 24") != std::string::npos, "from 20 too");
    sw2011.restore();

    GridSetup raw(22);
    era::GridLimit raw_list;
    expect(raw_list.raise(raw.mem, 24).empty() && raw.get() == 22,
           "a 24-car list with no content.package stays at the stock 22 cars");
    GridSetup raw_20(20);
    line = raw_list.raise(raw_20.mem, 24, 0);
    expect(raw_20.get() == 22 && line.find("clamped to 22 cars, the stock grid") != std::string::npos,
           "and is clamped to 22 from 20 (" + line + ")");
    raw_list.restore();

    GridSetup sw2013(20);
    era::GridLimit eleven;
    line = eleven.raise(sw2013.mem, 22, 22);
    expect(sw2013.get() == 22 && line.find("clamped") == std::string::npos, "a 22-seat package box races its 22 cars");
    eleven.restore();
    GridSetup grown(20);
    line = eleven.raise(grown.mem, 24, 22);
    expect(grown.get() == 22 && line.find("clamped to 22 cars") != std::string::npos,
           "a list grown past its 22-seat package keeps the stock 22");
    eleven.restore();

    GridSetup wide(20);
    era::GridLimit big;
    line = big.raise(wide.mem, 26, 26);
    expect(wide.get() == 24 && line.find("clamped to 24 cars, the stock My Team grid") != std::string::npos,
           "a 26-seat package box is clamped to the 24 cars of My Team's stock grid (" + line + ")");
    big.restore();
    expect(wide.get() == 20, "its put-back restores 20");
}

static void front_end_leak_tests()
{
    struct Pick {
        bool narrowed = false;
        std::string last_pick, selected;
    };
    auto press = [](Pick &p, const char *list) {
        p.narrowed = true;
        p.last_pick = list;
        p.selected = list;
    };
    auto load = [](Pick &p, const char *mode, bool room_set = false) {
        era::FrontEndLeave l = era::leaving_front_end(mode, !p.selected.empty(), room_set);
        if (l.restore)
            p.narrowed = false;
        if (l.clear_selected)
            p.selected.clear();
        if (l.forget_pick)
            p.last_pick.clear();
    };
    auto clean = [](const Pick &p) { return !p.narrowed && p.last_pick.empty() && p.selected.empty(); };

    Pick gp;
    press(gp, "cs_f1_2023");
    load(gp, "grand_prix_23");
    expect(gp.narrowed && gp.last_pick == "cs_f1_2023" && gp.selected == "cs_f1_2023",
           "a Grand Prix session load keeps the box pick");
    load(gp, "driver_career_progressive");
    expect(clean(gp), "GP box press then career Continue: narrowing, last pick and selected list are put back");

    Pick tt;
    press(tt, "bdy_s5_2010_tt");
    load(tt, "time_trial");
    expect(tt.narrowed && tt.selected == "bdy_s5_2010_tt", "a Time Trial session load keeps the box pick");
    load(tt, "driver_career_progressive");
    expect(clean(tt), "TT box press then career New: everything is put back");

    Pick two;
    press(two, "ms_f1_2015");
    press(two, "bdy_s5_2010");
    load(two, "driver_career_progressive");
    expect(clean(two), "two box presses then a career load: nothing of either survives");

    Pick none;
    era::FrontEndLeave l = era::leaving_front_end("my_team_career_25", false);
    expect(l.restore && !l.clear_selected && l.forget_pick, "a career load with no box list selected leaves the selection alone");
    expect(!era::leaving_front_end("grand_prix_splitscreen", true).restore &&
               !era::leaving_front_end("solo_testing", true).restore,
           "Grand Prix and Time Trial front ends are not left");

    Pick room;
    press(room, "sw_f1_2014");
    load(room, "career_27_online", true);
    expect(clean(room), "GP box press then an online career in a room whose addon set is known: narrowing, last pick and "
                        "selected list are put back, as for a Driver Career");
    Pick host, partner;
    press(host, "sw_f1_2014");
    press(partner, "cs_f1_2016");
    load(host, "career_25_online", true);
    load(partner, "career_25_online", true);
    expect(clean(host) && clean(partner), "host and partner of the room leave with no box of their own front end selected");
    Pick outside;
    press(outside, "sw_f1_2014");
    load(outside, "career_25_online");
    expect(outside.narrowed && outside.last_pick == "sw_f1_2014" && outside.selected == "sw_f1_2014",
           "outside a room with a known addon set an online career's session load keeps the box pick, unchanged");
    expect(!era::leaving_front_end("career_25_online", true, false).restore,
           "an online career outside such a room is not a front end leave");
    expect(!era::leaving_front_end("grand_prix_23", true, true).restore &&
               !era::leaving_front_end("solo_testing", true, true).restore,
           "a room leaves a Grand Prix's and a Time Trial's pick as it is");
}

static void replay_load_lists()
{
    const era::ReplayIds replay{{23, 24, 24, 22}, {11, 12, 13, 14}, {1, 2, 3, 4}};
    std::vector<era::ReplayList> lists{{"cs_f1_2016", {{0, 1}, {5, 6}, {1, 2}}, false},
                                       {"bdy_tt", {{22, 23, 24}, {11, 12, 13, 14}, {1, 2, 3, 4}}, true},
                                       {"bdy", {{22, 23, 24, 25}, {11, 12, 13, 14}, {1, 2, 3, 4}}, false}};
    era::ReplayPick p = era::replay_list(lists, replay, "swofty_f1");
    expect(p.index == 2, "a replay loads the race list that holds its teams, vehicles and drivers");
    lists[2].ids.drivers = {1};
    expect(era::replay_list(lists, replay, "swofty_f1").index == 1, "more of its drivers beats the race list");

    const era::ReplayIds two{{22}, {31, 32}, {1, 2}};
    const std::vector<era::ReplayList> seasons{{"season_a", {{22}, {21, 22}, {1, 2}}, false},
                                               {"season_b", {{22}, {31, 32}, {9}}, true}};
    expect(era::replay_list(seasons, two, "swofty_f1").index == 1,
           "a tie between seasons on a one or two entrant replay goes to the season of its vehicles");
    p = era::replay_list({seasons[0], seasons[0]}, two, "swofty_f1");
    expect(p.index == 0 && p.line.find("matching as well: season_a") != std::string::npos, "a tie takes the first and says so");

    expect(era::replay_list(seasons, two, "swofty_f1", &seasons[0].ids).index == 1,
           "a list left from an earlier session is replaced by one that fits better");
    expect(era::replay_list(seasons, two, "swofty_f1", &seasons[1].ids).index == -1, "the list that fits best is kept");
    const era::ReplayIds partly{{22, 40}, {31, 32}, {1, 2}};
    expect(era::replay_list({{"both", {{22, 40}, {31}, {1}}, false}}, partly, "swofty_f1", &seasons[1].ids).index == 0,
           "a list with only some of the replay's teams is replaced");

    p = era::replay_list({lists[0]}, replay, "swofty_f1");
    expect(p.index == -1 && p.line.find("22,23,24") != std::string::npos, "another season's list is not loaded");
    expect(era::replay_list({}, replay, "swofty_f1").index == -1, "a setup mode with no list loads none");
    expect(era::replay_list({lists[0]}, replay, "swofty_f1", &lists[0].ids).index == -1, "nothing better leaves the game's list");
    expect(era::replay_crashes_without_list(0) && era::replay_crashes_without_list(3) && !era::replay_crashes_without_list(1) &&
               !era::replay_crashes_without_list(2) && !era::replay_crashes_without_list(4) &&
               !era::replay_crashes_without_list(0xff),
           "only the loader cases that read the list unchecked stop a load");
    const std::string stop = era::replay_stop(p.line);
    expect(stop.find("Replay load stopped: ") == 0 && stop.find("custom or unknown team") != std::string::npos,
           "the stop names the replay and does not put it all on add-ons");
}

static void replay_refusals()
{
    const era::ReplayRestored crash{true, false, false, 0, "swofty_f1"};
    expect(era::replay_refused(crash), "a replay no list holds is refused where its session load would crash");
    era::ReplayRestored r = crash;
    r.entrants_changed = false;
    expect(!era::replay_refused(r), "entrants from before the read say nothing about the replay");
    r = crash;
    r.has_list = true;
    expect(!era::replay_refused(r), "a replay the game has a list for goes on");
    r = crash;
    r.list_found = true;
    expect(!era::replay_refused(r), "a replay a list holds goes on");
    r = crash;
    r.list_kind = 1;
    expect(!era::replay_refused(r), "a session load that checks the list goes on");
    r = crash;
    r.setup_mode = "f1_2025";
    expect(!era::replay_refused(r), "a replay of the game's own modes goes on");
    const std::string line = era::replay_refusal("no list");
    expect(line.find("Replay load refused: no list") == 0 && line.find("another player's room") != std::string::npos &&
               line.find("closes") == std::string::npos,
           "the refusal names a room's ids and does not say the game closes");
}

static void replay_again_and_after_a_press()
{
    const era::ReplayIds none, bad{{657, 658}, {700, 701}, {1, 2}}, own{{500, 501}, {510, 511}, {1, 2}};
    expect(era::replay_entrants(bad, none, none), "entrants that changed with the read are the replay's");
    expect(!era::replay_entrants(own, own, none), "entrants the read left alone are not");
    expect(era::replay_entrants(bad, none, bad), "a refused replay opened again is judged again");
    expect(era::replay_entrants(bad, bad, bad), "also when the first try left its entrants behind");
    expect(!era::replay_entrants(own, own, bad) && !era::replay_entrants(none, none, none),
           "a refusal says nothing about other entrants, or about none");

    uint8_t esm[0x240] = {}, other[0x240] = {};
    int a = 0, b = 0, c = 0;
    void *all[] = {&a, &b, &c};
    era::ListCut cut;
    cut.setup = esm;
    cut.count = 3;
    cut.kept = 1;
    memcpy(cut.lists, all, sizeof all);
    cut.kept_lists[0] = &b;
    era::esm_lists(esm)[0] = &b;
    era::esm_list_count(esm) = 1;
    std::vector<void *> out = era::left_out_of(&cut, 1, esm);
    expect(out == std::vector<void *>{&a, &c} && era::esm_list_count(esm) == 1,
           "after a box press the other seasons' lists are found, and stay out");
    expect(era::left_out_of(&cut, 1, other).empty() && era::left_out_of(&cut, 0, esm).empty(),
           "another mode, or no press, leaves none out");

    const era::ReplayIds replay{{510}, {41}, {1}};
    const era::ReplayList pressed{"season_a", {{500}, {31}, {1}}, false}, season{"season_b", {{510}, {41}, {1}}, false};
    era::ReplayRestored r{true, false, era::replay_list({pressed}, replay, "swofty_f1").index >= 0, 0, "swofty_f1"};
    expect(era::replay_refused(r), "judged on the pressed season alone, another season's replay would be refused");
    r.list_found = era::replay_list({pressed, season}, replay, "swofty_f1").index == 1;
    expect(!era::replay_refused(r), "with the lists the press left out it is not");
}

// A setup mode's list array as the session load reads it, with the core's cut stack over it.
struct PressedMode {
    struct Load {
        std::vector<void *> ptrs;
        era::ReplayPick pick;
        bool selected_holds = false;
    };

    uint8_t esm[0x240] = {};
    era::ListCut stack[2];
    size_t used = 0;
    int restored = 0;
    const era::ReplayList *selected = nullptr;

    explicit PressedMode(std::vector<const era::ReplayList *> lists)
    {
        for (size_t i = 0; i < lists.size(); ++i)
            era::esm_lists(esm)[i] = const_cast<era::ReplayList *>(lists[i]);
        era::esm_list_count(esm) = int64_t(lists.size());
    }

    void press(const era::ReplayList &list)
    {
        era::ListCut &n = stack[used++];
        n.setup = esm;
        n.count = era::esm_list_count(esm);
        n.kept = 1;
        memcpy(n.lists, era::esm_lists(esm), size_t(n.count) * sizeof(void *));
        n.kept_lists[0] = const_cast<era::ReplayList *>(&list);
        era::esm_lists(esm)[0] = n.kept_lists[0];
        era::esm_list_count(esm) = 1;
        selected = &list;
    }

    // The list the replay loads with.
    std::string load(const era::ReplayIds &replay)
    {
        Load r;
        auto read = [&](Load &l, bool left_out) {
            l.ptrs.assign(era::esm_lists(esm), era::esm_lists(esm) + era::esm_list_count(esm));
            if (left_out)
                for (void *list : era::left_out_of(stack, used, esm))
                    l.ptrs.push_back(list);
            std::vector<era::ReplayList> lists;
            for (void *list : l.ptrs)
                lists.push_back(*static_cast<era::ReplayList *>(list));
            l.pick = era::replay_list(lists, replay, "swofty_f1", selected ? &selected->ids : nullptr);
            l.selected_holds = selected && std::get<0>(era::replay_fit(replay, selected->ids));
            return true;
        };
        era::read_replay_whole(r, used != 0, read, [&] {
            restored++;
            era::put_back_cuts(stack, used, false, [](const era::ListCut &) {});
        });
        if (r.pick.index >= 0)
            return static_cast<era::ReplayList *>(r.ptrs[size_t(r.pick.index)])->name;
        return r.selected_holds ? selected->name : "";
    }
};

static void replay_after_a_press()
{
    const era::ReplayList a{"season_a", {{500, 501}, {510, 511}, {1, 2}}, false};
    const era::ReplayList same_teams{"season_b", {{500, 501}, {520, 521}, {1, 3}}, false};
    const era::ReplayList other{"season_c", {{502, 503}, {530, 531}, {4, 5}}, false};
    const era::ReplayList copy{"copy_of_a", {{500, 501}, {510, 511}, {1, 2}}, false};

    for (bool selected : {true, false}) {
        const std::string how = selected ? " (its list still selected)" : " (no list selected)";
        PressedMode m({&a, &same_teams, &other});
        m.press(a);
        if (!selected)
            m.selected = nullptr;
        expect(m.load(same_teams.ids) == "season_b" && m.restored == 1 && era::esm_list_count(m.esm) == 3 && !m.used,
               "a season with the same teams as the pressed one loads with its own cars" + how);
        PressedMode n({&a, &same_teams, &other});
        n.press(a);
        if (!selected)
            n.selected = nullptr;
        expect(n.load(other.ids) == "season_c" && n.restored == 1, "so does one with other teams" + how);
        PressedMode k({&copy, &a, &other});
        k.press(a);
        if (!selected)
            k.selected = nullptr;
        expect(k.load(a.ids) == "season_a" && !k.restored && era::esm_list_count(k.esm) == 1 && k.used == 1,
               "the pressed season's own replay leaves the press as it is, also beside one with the same ids" + how);
    }
    PressedMode none({&a, &same_teams});
    none.press(a);
    expect(none.load({{900}, {1}, {1}}).empty() && !none.restored, "a replay no list holds leaves the press as it is");
    PressedMode open({&a, &same_teams});
    expect(open.load(same_teams.ids) == "season_b" && !open.restored, "with no box pressed there is nothing to put back");
}

static void replays_of_a_room()
{
    // The host installed 2017 first; the guest 2019 first and 2017 second. Ids count from 500 on both.
    const std::string rooms = R"({"version":1,"sets":[
        {"rows":{"classic":{"entrants.teams.team/cs_ferrari":600,"entrants.vehicles.vehicle/cs_sf16":610,"tracks.Track/x":9}},
         "registry":{"s17":{"team.identity:s17/ferrari":500,"team.identity:s17/mercedes":501,"vehicle:s17/sf70h":510,
                            "vehicle:s17/w08":511,"driver.identity:s17/kvyat":241,"driver.head:s17/kvyat":77}}},
        {"registry":{"s17":{"team.identity:s17/ferrari":900}}}],
        "starts":[{"at":1000,"set":0},{"at":5000},{"at":9000,"set":1}]})";
    auto own = [](const std::string &registry, const std::string &record) -> int64_t {
        static const std::map<std::string, int64_t> ids{{"team.identity:s19/ferrari", 500}, {"team.identity:s19/mercedes", 501},
                                                        {"team.identity:s17/ferrari", 502}, {"team.identity:s17/mercedes", 503},
                                                        {"vehicle:s17/sf70h", 512},         {"vehicle:s17/w08", 513},
                                                        {"driver.identity:s17/kvyat", 230}};
        auto it = ids.find(registry + ":" + record);
        return it == ids.end() ? -1 : it->second;
    };
    const auto rows = era::kept_rows(R"({"version":2,"rows":{"classic/entrants.teams.team/cs_ferrari":{"id":650,"from":"next"},
        "classic/entrants.vehicles.vehicle/cs_sf16":{"id":660}}})");

    expect(!era::room_at(rooms, 999).any() && era::room_at(rooms, 1000).any() && era::room_at(rooms, 4999).any(),
           "a room's ids count from its start");
    expect(!era::room_at(rooms, 5000).any() && !era::room_at(rooms, 8999).any(), "a start on the install's own ids ends them");
    expect(era::room_at(rooms, 9100).registry.at("team.identity:s17/ferrari") == 900, "a second room of the day has its own");
    expect(era::room_at(rooms, 9000 + era::ROOM_LASTS_S).any() && !era::room_at(rooms, 9001 + era::ROOM_LASTS_S).any(),
           "when the start after a room was not noted, its ids still end after a day");
    expect(!era::room_at(R"({"version":2,"sets":[{"registry":{"a":{"team.identity:a/b":500}}}],"starts":[{"at":1,"set":0}]})", 2)
                   .any() &&
               !era::room_at("", 2).any() && !era::room_at("{ not json", 2).any() &&
               !era::room_at(R"({"version":1,"sets":[],"starts":[{"at":1,"set":4}]})", 2).any(),
           "a newer launcher's file, a missing, a damaged or a cut off one gives no ids");
    expect(era::unix_seconds(116444736000000000) == 0 && era::unix_seconds(116444736010000000) == 1,
           "file times are Unix seconds");

    const era::RoomMap map = era::room_map(era::room_at(rooms, 2000), rows, own);
    expect(map.ids.teams == std::map<uint16_t, uint16_t>{{500, 502}, {501, 503}, {600, 650}} &&
               map.ids.vehicles == std::map<uint16_t, uint16_t>{{510, 512}, {511, 513}, {610, 660}} &&
               map.ids.drivers == std::map<uint16_t, uint16_t>{{241, 230}} && map.unknown.empty(),
           "the host's team, vehicle and driver ids map to this install's, of rows and of records");

    const era::ReplayList s17{"s17", {{502, 503}, {512, 513}, {1, 230}}, false};
    const era::ReplayList s19{"s19", {{500, 501}, {510, 511}, {1, 241}}, false};
    const era::ReplayIds replay{{500, 501, 500}, {510, 511}, {1, 241}};
    expect(era::replay_list({s19, s17}, replay, "swofty_f1").index == 0, "as it is, the replay fits the guest's 2019 season");
    era::RoomPick p = era::room_replay_list({s19, s17}, replay, "swofty_f1", map);
    expect(p.pick.index == 1 && p.translate && !p.refuse, "with the room's ids it loads the guest's 2017 season");
    expect(era::to_own_ids(map, replay) == era::ReplayIds{{502, 503, 502}, {512, 513}, {1, 230}},
           "its entrants take the guest's ids, and a driver of the game's own keeps his");
    p = era::room_replay_list({s19, s17}, replay, "swofty_f1", map, &s19.ids);
    expect(p.pick.index == 1 && p.translate, "2019 left selected from an earlier session is replaced");
    p = era::room_replay_list({s19, s17}, replay, "swofty_f1", map, &s17.ids);
    expect(p.pick.index == -1 && p.translate && !p.refuse, "2017 already selected stays, and the ids are still mapped");
    p = era::room_replay_list({s19}, replay, "swofty_f1", map);
    expect(p.pick.index == -1 && !p.translate && p.refuse, "with 2017 off it is refused, not loaded with 2019's cars");
    const era::ReplayRestored off{true, true, false, 1, "swofty_f1", true};
    expect(era::replay_refused(off), "also where the game has a list and would not crash");

    const era::RoomMap same = era::room_map(era::room_at(rooms, 2000), rows, [](const std::string &, const std::string &r) {
        return r == "s17/ferrari" ? 500 : 501;
    });
    const era::ReplayList equal{"equal", {{500, 501}, {510, 511}, {1}}, false};
    expect(era::room_replay_list({equal}, {{500, 501}, {510}, {1}}, "swofty_f1", same).pick.index == 0,
           "a season with the same ids on both installs opens as before");

    const era::RoomMap never =
        era::room_map(era::room_at(rooms, 2000), {}, [](const std::string &, const std::string &) { return -1; });
    p = era::room_replay_list({s19, s17}, replay, "swofty_f1", never);
    expect(never.any() && p.refuse && p.pick.line.find("another player's room") != std::string::npos,
           "a season this install never had is refused and named as a room's");

    const era::ReplayList stock{"f1_2025", {{1, 2}, {3, 4}, {5}}, false};
    p = era::room_replay_list({s19, stock}, {{1, 2}, {3, 4}, {5}}, "f1_2025", map);
    expect(p.pick.index == 1 && !p.translate && !p.refuse, "a room's replay of the game's own teams is left alone");
    const era::ReplayList mine{"mine", {{700, 500}, {1}, {1}}, false};
    p = era::room_replay_list({mine}, {{700, 500}, {1}, {1}}, "swofty_f1", map);
    expect(p.pick.index == 0 && !p.translate && !p.refuse,
           "a grid with a team that is not the room's is taken as it is when that fits");
    expect(!era::room_replay_list({s17}, {{800}, {1}, {1}}, "swofty_f1", map).refuse,
           "a replay with none of its teams is not the room's");
}

// The memory a restored replay leaves: the setup manager with its list, the championship down to the weekend's sessions,
// each with its own list, and the entrants system's vehicle table.
struct RestoredReplay {
    struct Car {
        uint16_t team, vehicle, driver;
        uint8_t kind = 0;
    };
    using List = std::vector<uint8_t>;

    std::vector<uint8_t> setup = std::vector<uint8_t>(0x1100), champ = setup, season = setup, round = setup, system = setup,
                         table = setup, records;
    std::vector<uint64_t> seasons = std::vector<uint64_t>(4), rounds = std::vector<uint64_t>(3), slots;
    List manager;
    std::vector<List> sessions;

    static uintptr_t at(const void *p) { return reinterpret_cast<uintptr_t>(p); }
    template <class T> static void put(std::vector<uint8_t> &m, size_t off, T v) { std::memcpy(m.data() + off, &v, sizeof v); }

    static List list(const std::vector<Car> &cars)
    {
        List out(cars.size() * era::ENTRANT_RECORD);
        for (size_t i = 0; i < cars.size(); ++i) {
            const size_t e = i * era::ENTRANT_RECORD;
            const std::pair<size_t, uint16_t> ids[] = {{era::ENTRANT_TEAM, cars[i].team},
                                                       {era::ENTRANT_VEHICLE_ID, cars[i].vehicle},
                                                       {era::ENTRANT_DRIVER, cars[i].driver}};
            for (auto &[off, id] : ids) {
                out[e + off - 2] = cars[i].kind;
                put(out, e + off, id);
            }
        }
        return out;
    }

    RestoredReplay(const std::vector<Car> &grid, const std::vector<std::vector<Car>> &of_sessions, uint32_t current,
                   const std::vector<uint16_t> &vehicles, size_t table_slots = 700)
        : records(of_sessions.size() * era::SESSION_RECORD), slots(table_slots * 2), manager(list(grid))
    {
        for (auto &cars : of_sessions)
            sessions.push_back(list(cars));
        for (size_t i = 0; i < sessions.size(); ++i) {
            put(records, i * era::SESSION_RECORD + era::SESSION_ENTRANTS_BEGIN, at(sessions[i].data()));
            put(records, i * era::SESSION_RECORD + era::SESSION_ENTRANTS_END, at(sessions[i].data() + sessions[i].size()));
        }
        for (uint16_t v : vehicles)
            slots[size_t(v) * 2 + 1] = 1;
        put(round, era::ROUND_SESSIONS_BEGIN, at(records.data()));
        put(round, era::ROUND_SESSIONS_END, at(records.data() + records.size()));
        put(round, era::ROUND_SESSION, current);
        rounds[1] = at(round.data());
        put(season, era::SEASON_ROUNDS_BEGIN, at(rounds.data()));
        put(season, era::SEASON_ROUNDS_END, at(rounds.data() + rounds.size()));
        put(season, era::SEASON_ROUND, uint32_t(1));
        seasons[3] = at(season.data());
        put(champ, era::CHAMP_SEASONS_BEGIN, at(seasons.data()));
        put(champ, era::CHAMP_SEASONS_END, at(seasons.data() + seasons.size()));
        put(champ, era::CHAMP_SEASON, uint32_t(1));
        put(table, era::TABLE_BEGIN, at(slots.data()));
        put(table, era::TABLE_END, at(slots.data() + slots.size()));
        put(system, era::SYSTEM_VEHICLES, at(table.data()));
        put(setup, era::SETUP_CHAMPIONSHIP, at(champ.data()));
        put(setup, era::SETUP_ENTRANTS_SYSTEM, at(system.data()));
    }
    RestoredReplay(const RestoredReplay &) = delete;

    static era::EntrantSpan span(const List &l) { return {at(l.data()), at(l.data() + l.size())}; }
    static bool read(uintptr_t from, void *to, size_t n)
    {
        std::memcpy(to, reinterpret_cast<const void *>(from), n);
        return true;
    }

    era::ReplaySessions found() const { return era::replay_sessions(at(setup.data()), reader); }
    era::VehicleCheck check(const era::IdAliases *ids = nullptr) const
    {
        return era::missing_vehicles(at(setup.data()), found().now(), ids, reader);
    }
    // As the core does it for a load: the manager's list, and the sessions' with it.
    era::MappedSessions map(const era::IdAliases &ids, uint32_t &in_manager)
    {
        const auto teams = era::database_ids(span(manager), era::ENTRANT_TEAM, reader);
        in_manager = era::map_database_ids(span(manager), ids, reader, writer);
        return era::map_sessions(found(), teams, span(manager), ids, reader, writer);
    }

    static constexpr auto reader = [](uintptr_t from, auto &to) { return read(from, &to, sizeof to); };
    static constexpr auto writer = [](uintptr_t to, uint16_t id) {
        std::memcpy(reinterpret_cast<void *>(to), &id, sizeof id);
        return true;
    };
};

static void replay_session_ids()
{
    using R = RestoredReplay;
    // The host's 510 and 511 are 512 and 513 here, and his 512 is 514: the map chains.
    era::IdAliases ids;
    ids.teams = {{500, 502}, {501, 503}, {502, 504}};
    ids.vehicles = {{510, 512}, {511, 513}, {512, 514}};
    ids.drivers = {{241, 230}, {230, 231}};
    const std::vector<R::Car> grid{{500, 510, 241}, {501, 511, 1}, {500, 510, 230}};
    const std::vector<R::Car> here{{502, 512, 230}, {503, 513, 1}, {502, 512, 231}};
    uint32_t n = 0;

    {
        R r(grid, {grid, grid, {}}, 1, {512, 513});
        expect(r.found().why.empty() && r.found().lists.size() == 3 && r.found().now() == R::span(r.sessions[1]),
               "the current session's list is found through the championship, its season and the weekend");
        expect(r.check().known && r.check().entrants == 3 && r.check().missing == 3 && r.check().stops(),
               "with the host's ids the game builds no car of the session");
        expect(!r.check(&ids).stops(), "and before the ids are mapped the check knows what they become");
        const era::MappedSessions m = r.map(ids, n);
        expect(n == 8 && m.ids == 16 && m.lists == 2 && m.entrants == 6 && !m.left,
               "the manager's list and every session's list of the weekend are mapped");
        expect(r.manager == R::list(here) && r.sessions[0] == R::list(here) && r.sessions[1] == R::list(here),
               "each once, also where one id becomes another of the map");
        expect(r.check().missing == 0 && !r.check().stops(), "then every entrant of the session has its car");
    }
    {
        R r(grid, {grid}, 0, {512, 513});
        era::map_database_ids(R::span(r.manager), ids, R::reader, R::writer);
        expect(r.check().missing == 3 && r.sessions[0] == R::list(grid),
               "with the manager's list mapped alone the session still has none of its cars");
    }
    {
        R r(grid, {grid}, 0, {512, 513});
        R::put(r.records, era::SESSION_ENTRANTS_BEGIN, R::at(r.manager.data()));
        R::put(r.records, era::SESSION_ENTRANTS_END, R::at(r.manager.data() + r.manager.size()));
        expect(!r.map(ids, n).lists && r.manager == R::list(here), "a session on the manager's own list does not map it again");
    }
    {
        std::vector<R::Car> kinds = grid;
        kinds[0].kind = 1;
        kinds[1].kind = 2;
        R r(kinds, {kinds}, 0, {512, 513});
        const era::MappedSessions m = r.map(ids, n);
        std::vector<R::Car> want = kinds;
        want[2] = here[2];
        expect(n == 3 && m.ids == 3 && r.sessions[0] == R::list(want),
               "only ids of the database are mapped, not those of user made or network rows");
        expect(r.check().entrants == 1 && !r.check().stops(), "and only those are looked for in its table");
    }
    {
        const std::vector<R::Car> own{{502, 512, 230}, {503, 513, 1}};
        R r(own, {own}, 0, {512, 513});
        const era::MappedSessions m = r.map({}, n);
        expect(!n && !m.ids && r.sessions[0] == R::list(own) && !r.check().stops(), "a replay of the own room stays as it is");
        const std::vector<R::Car> stock{{1, 2, 3}, {4, 5, 6}};
        R s(stock, {stock}, 0, {2, 5});
        const era::MappedSessions k = s.map(ids, n);
        expect(!n && !k.ids && s.sessions[0] == R::list(stock) && !s.check(&ids).stops(),
               "and so does one of another player's room with the game's own teams");
    }
    {
        const std::vector<R::Car> other{{640, 512, 230}};
        R r(grid, {other, grid}, 1, {512, 513});
        const era::MappedSessions m = r.map(ids, n);
        expect(m.left == 1 && m.lists == 1 && r.sessions[0] == R::list(other) && r.sessions[1] == R::list(here),
               "a session list with a team the replay does not have is left");
    }
    {
        std::vector<R::Car> all;
        for (uint16_t i = 0; i < 20; ++i)
            all.push_back({uint16_t(i / 2), i, i});
        const std::vector<R::Car> drove(all.begin(), all.begin() + 16);
        std::vector<uint16_t> cars;
        for (const R::Car &c : drove)
            cars.push_back(c.vehicle);
        R r(all, {drove}, 0, cars);
        expect(r.check().known && r.check().entrants == 16 && !r.check().stops(),
               "a session of 16 in a grid of 20 is whole: only its own list counts");
        expect(era::cars_stop(r.check(), r.found(), true, true).empty() &&
                   era::cars_stop(r.check(), r.found(), false, false).empty(),
               "so it opens, from another player's room too");
    }
    {
        R r(grid, {grid}, 0, {}, 511);
        expect(r.check().missing == 3 && r.check().ids == "510,511,510" &&
                   era::missing_text(r.check()).find("no car for 3 of the 3") != std::string::npos,
               "an id past the table's end has no car");
        expect(!era::cars_stop(r.check(), r.found(), true, false).empty() &&
                   era::cars_stop(r.check(), r.found(), false, false).empty(),
               "that stops a replay of another player's room and no other");
        R::put(r.table, era::TABLE_END, uintptr_t(0));
        expect(!r.check().known && !r.check().stops() && !era::cars_stop(r.check(), r.found(), true, true).empty() &&
                   era::cars_stop(r.check(), r.found(), true, false).empty(),
               "a table that does not read stops a replay whose ids were mapped, and no other");
        R::put(r.round, era::ROUND_SESSION, uint32_t(1));
        const era::MappedSessions m = r.map(ids, n);
        expect(r.found().why == "no current session" && !m.lists && r.sessions[0] == R::list(grid),
               "with no current session the session lists are left");
        expect(era::cars_stop(r.check(), r.found(), true, true).find("no current session") != std::string::npos &&
                   era::cars_stop(r.check(), r.found(), true, false).empty() &&
                   era::cars_stop(r.check(), r.found(), false, true).empty(),
               "and a room's replay whose mapping found no session does not go on");
        R::put(r.setup, era::SETUP_CHAMPIONSHIP, uintptr_t(0));
        expect(r.found().why == "no championship" && !r.found().now().first, "and so are they without a championship");
    }
}

static void replay_then_grand_prix()
{
    era::ReplayHold hold;
    uintptr_t before = 0;
    hold.game_loaded(false, 0, 100);
    expect(!hold.take(100), "reading a replay's header is not a replay load");
    hold.game_loaded(true, 1, 100);
    expect(!hold.take(100), "a replay the game refused loads no session");
    hold.game_loaded(true, 0, 100);
    hold.game_loaded(false, 0, 200);
    hold.game_loaded(false, 1, 200);
    expect(hold.take(2300), "a header read between the Theatre's load and the session load keeps it");
    hold.filled(0x1000, 0x2000, 0);
    expect(hold.release(0x1000, 0x2000, before) && !before, "the replay's list is taken back when its session unloads");
    expect(!hold.take(3000), "the Grand Prix after it is not a replay load");
    expect(!hold.release(0x1000, 0x2000, before), "a list the Grand Prix then gets is its own");

    hold.game_loaded(true, 0, 100);
    hold.left();
    expect(!hold.take(200), "choosing something on the home screen drops a replay whose session never loaded");
    hold.game_loaded(true, 0, 100);
    expect(!hold.take(100 + era::REPLAY_LOAD_WINDOW_MS + 1), "a session long after the read is not the replay's");

    hold.filled(0x1000, 0x2000, 0x3000);
    expect(hold.release(0x1000, 0x2000, before) && before == 0x3000, "a replaced list is put back");
    hold.filled(0x1000, 0x2000, 0);
    expect(!hold.release(0x1000, 0x3000, before), "a list picked since is kept");
    hold.filled(0x1000, 0x2000, 0);
    expect(!hold.release(0x4000, 0x2000, before), "another mode's setup is left alone");
}

static void replay_load_note_tests()
{
    expect(era::replay_file_shape("C:\\Users\\someone\\replays/Jane Doe.FRR") == "(extension .frr, 12 characters)",
           "a replay's folder and name are not logged");
    expect(era::replay_file_shape("x/race.JaneDoe") == "(extension other, 12 characters)" &&
               era::replay_file_shape("x/Zo\xc3\xab") == "(extension none, 3 characters)" &&
               era::replay_file_shape("") == "unknown",
           "an unknown extension may be part of a name");

    using Step = era::NoteStep;
    for (int to = 0; to <= 3; ++to) {
        expect(era::note_step("StateSession", to) == (to == 2 ? Step::session_started : Step::none),
               "a session has started when StateSession updates, step " + std::to_string(to));
        expect(era::note_step("StateLoadSession", to) == (to == 1 ? Step::session_load : Step::none),
               "the note reads the session as StateLoadSession is entered, step " + std::to_string(to));
        expect(era::note_step("StateUnloadSession", to) == Step::none && era::note_step("StateFrontEnd", to) == Step::none,
               "other states are nothing to the note, step " + std::to_string(to));
    }
    expect(!era::trace_flow("StateSession", 2), "the session trace does not take that step, so the note cannot sit behind it");

    era::ReplayLoadNote n;
    n.session(3, 2, {10, 11});
    expect(!n.read_start(2, false), "an instant replay of an ordinary session writes no line");
    n.started(2);
    expect(!n.pending, "an ordinary session that started is not asked again");
    n.route(true);
    n.loaded("a\\menu.frr", false, 0);
    n.session(62, 2, {529, 533});
    n.started(0);
    expect(n.pending, "a Theatre load stays until its first recorded state");
    expect(n.read_start(0, false) == "[replay] load: file unknown (last header read: (extension .frr, 8 characters), result 0), "
                                     "full-load hook not passed, result -, track stat id -, cars 2, teams 529,533, session "
                                     "vehicles 0",
           "a Theatre load that passed no full load");
    expect(!n.read_start(0, true), "one line per load");
    n.route(false);
    expect(!n.loaded("b/race.frr", true, 0), "a full load that was read waits for its session");
    n.session(3, 1, {529});
    n.started(1);
    expect(n.read_start(-1, false) == "[replay] load: file (extension .frr, 8 characters), full-load hook passed, result 0, "
                                      "track stat id -, cars 1, teams 529, session vehicles -",
           "a full load");
    n.route(true);
    const int cancelled = int(era::REPLAY_LOAD_CANCELLED);
    expect(n.loaded("b/bad.frr", true, cancelled) ==
               "[replay] load: file (extension .frr, 7 characters), full-load hook passed, result " + std::to_string(cancelled) +
                   ", track stat id -, cars -, teams -, session vehicles -",
           "a cancelled load is written at once as cancelled");
    n.route(false);
    n.session(3, 0, {});
    expect(!n.read_start(0, false), "a cancelled load leaves nothing for a later session's line");
    n.started(0);
    expect(n.read_start(0, true) == "[replay] load: file unknown, full-load hook not passed, result -, track stat id 3, cars 0, "
                                    "teams -, session vehicles 0",
           "car records in a session with no cars are a load worth a line");
}

int main()
{
    replay_load_lists();
    replay_refusals();
    replay_again_and_after_a_press();
    replay_after_a_press();
    replays_of_a_room();
    replay_session_ids();
    replay_then_grand_prix();
    std::vector<era::Box> have;

    era::Box a = box("cs_f1_2016", "lng_cs_f1_2016", "", 2016);
    expect(era::check(a, have).empty(), "a box with a list, a title and an order is accepted");
    expect(era::image_of(a) == "#overrides.home_screen.tiles_solo_6x6[cs_f1_2016]",
           "an empty image is the list's tiles_solo_6x6 entry");
    a.seq = have.size();
    have.push_back(a);

    era::Box untitled = box("cs_f1_2017");
    expect(era::check(untitled, have).empty() && untitled.title == "lng_cs_f1_2017", "an empty title is lng_<entrant list>");

    era::Box dup = box("cs_f1_2016", "lng_other");
    expect(!era::check(dup, have).empty(), "a second box for the same entrant list is refused");

    for (const char *bad :
         {"", "has space", "dots.in.name", "slash/name", "0123456789012345678901234567890123456789012345678901234567890123"}) {
        era::Box b = box(bad);
        expect(!era::check(b, have).empty(), std::string("entrant list '") + bad + "' is refused");
    }

    era::Box image = box("cs_f1_2018", "lng_cs_f1_2018", "#overrides.home_screen.tiles_solo_6x6[f1]");
    expect(era::check(image, have).empty() && era::image_of(image) == "#overrides.home_screen.tiles_solo_6x6[f1]",
           "a given image is kept");

    {
        namespace sl = swofty_core::apply::content::slices;
        std::set<std::string> have_slices{"home_screen.tiles_solo_6x6|cs_f1_2018"};
        era::Box provided = box("cs_f1_2018", "lng_cs_f1_2018", "#overrides.home_screen.tiles_solo_6x6[cs_f1_2018]");
        expect(sl::missing_slice(era::image_of(provided), have_slices, provided.entrant_list).empty(),
               "a box image a ui.texture_slice record provides does not warn");
        era::Box missing = box("cs_f1_2019", "lng_cs_f1_2019", "#overrides.home_screen.tiles_solo_6x6[cs_typo]");
        std::string why = sl::missing_slice(era::image_of(missing), have_slices, missing.entrant_list);
        expect(why.find("image slice cs_typo of home_screen.tiles_solo_6x6 is not provided") == 0,
               "a box image no record provides warns with the slice and array");
        era::Box plain = box("cs_f1_2020");
        expect(sl::missing_slice(era::image_of(plain), have_slices, plain.entrant_list).empty(),
               "a box with no image falls back to its entrant list's stock slice and does not warn");
        era::Box literal = box("cs_f1_2021", "lng_cs_f1_2021", "art/tile.png");
        expect(sl::missing_slice(era::image_of(literal), have_slices, literal.entrant_list).empty(),
               "a plain non-# image is not checked");
        expect(sl::missing_slice(era::image_of(missing), have_slices, "x", {"cs_typo"}).empty(),
               "a base package's entrant list name is a stock slice");
    }

    era::Box nul = box("cs_f1_2019");
    nul.title = std::string("lng_a\0b", 7);
    expect(!era::check(nul, have).empty(), "a title with a NUL byte is refused");

    std::vector<era::Box> full;
    for (size_t i = 0; i < era::MAX_BOXES; i++)
        full.push_back(box(("l" + std::to_string(i)).c_str()));
    era::Box over = box("one_more");
    expect(!era::check(over, full).empty(), "a box past the 255th is refused");

    std::vector<era::Box> mixed = {box("y2018", "", "", 2018), box("y2016", "", "", 2016), box("late_a"),
                                   box("y2017", "", "", 2017), box("late_b")};
    for (size_t i = 0; i < mixed.size(); i++)
        mixed[i].seq = i;
    std::vector<era::Box> sorted = era::ordered(mixed);
    std::string got;
    for (const auto &b : sorted)
        got += b.entrant_list + " ";
    expect(got == "late_a late_b y2016 y2017 y2018 ", "boxes sort by order, then by registration (" + got + ")");

    expect(era::press_refusal(true, true, 13, 11, 2).empty(), "a press with the last build's stock and addon tiles goes through");
    expect(!era::press_refusal(false, true, 13, 11, 2).empty(), "a press from another view model is refused");
    expect(!era::press_refusal(true, false, 13, 11, 2).empty(), "a press without the addon nodes is refused");
    expect(!era::press_refusal(true, true, 11, 11, 0).empty(), "a press with no addon boxes is refused");
    expect(!era::press_refusal(true, true, 12, 11, 2).empty(), "a press with fewer tiles than the last build is refused");

    {
        Node a_list, a_sel, b_list, b_sel;
        era::Handle a_ui{}, b_ui{};
        era::link(a_ui, a_list.mem);
        era::link(b_ui, b_list.mem);
        int16_t a0 = a_list.refs(), as0 = a_sel.refs(), b0 = b_list.refs(), bs0 = b_sel.refs();
        Set set{};
        int clears = 0;
        auto clear = [&](Set &s) {
            game_unlink(s.list);
            game_unlink(s.selected);
            clears++;
        };
        auto build = [&](Node &list, Node &sel) {
            era::relink(set, list.mem, clear);
            era::link(set.selected, sel.mem);
        };

        build(a_list, a_sel);
        expect(!clears && a_list.holders() == &set.list && a_sel.holders() == &set.selected && consistent(a_list) &&
                   consistent(a_sel) && a_list.refs() == a0 + 1,
               "the first build links the set at the head of A's holder lists");

        build(b_list, b_sel);
        expect(clears == 1, "a build for view model B clears the set that A's nodes still hold");
        expect(!holds(a_list, set.list) && !holds(a_sel, set.selected) && consistent(a_list) && consistent(a_sel) &&
                   chain(a_list).size() == 2 && a_list.refs() == a0 && a_sel.refs() == as0,
               "A's nodes no longer reference the set and have their references back");
        expect(b_list.holders() == &set.list && b_sel.holders() == &set.selected && consistent(b_list) && consistent(b_sel) &&
                   b_list.refs() == b0 + 1 && b_sel.refs() == bs0 + 1,
               "B's nodes hold the set once, with consistent holder lists");

        game_teardown(a_list);
        game_teardown(a_sel);
        expect(set.list.node == b_list.mem && set.selected.node == b_sel.mem && b_sel.self().node == b_sel.mem &&
                   consistent(b_list) && consistent(b_sel) && b_list.refs() == b0 + 1 && b_sel.refs() == bs0 + 1,
               "tearing A down leaves B's nodes and the set alone");

        build(b_list, b_sel);
        expect(clears == 2 && chain(b_list).size() == 3 && consistent(b_list) && b_list.refs() == b0 + 1,
               "a rebuild of B links the set once");

        game_teardown(b_list);
        game_teardown(b_sel);
        expect(!set.list.node && !set.list.next && !set.selected.node && !set.selected.prev,
               "tearing B down unlinks the set and releases its nodes");
        Node c_list, c_sel;
        build(c_list, c_sel);
        expect(clears == 2 && consistent(c_list) && consistent(c_sel) && c_sel.holders() == &set.selected,
               "a build after the game tore the set's nodes down links them without a clear");

        Node old_a, old_b;
        Set old{};
        era::link(old.selected, old_a.mem);
        old = {};
        era::link(old.selected, old_b.mem);
        int16_t ob = old_b.refs();
        game_teardown(old_a);
        expect(old_b.refs() < ob && !old_b.self().node,
               "1.5.4's reset left A's holder list running into B's, so tearing A down released B's node");
    }

    {
        std::vector<era::Box> none;
        era::Box tt = box("bdx_2012", "lng_bdx_2012", "", 2012);
        tt.time_trial = "bdx_2012_tt";
        expect(era::check(tt, none).empty() && tt.time_trial == "bdx_2012_tt", "a box with a Time Trial list is accepted");
        expect(era::list_for(tt, true) == "bdx_2012_tt" && era::list_for(tt, false) == "bdx_2012",
               "the Time Trial picker uses the box's Time Trial list, the Grand Prix picker its own");
        tt.owner = "bdx.f1-2012";
        std::vector<era::Box> owned = {tt};
        expect(era::box_content(owned, "bdx_2012_tt") == "bdx.f1-2012/bdx_2012_tt" &&
                   era::box_content(owned, "bdx_2012") == "bdx.f1-2012/bdx_2012",
               "a session on an addon box's list files under the box's addon and that list");
        expect(era::box_content(owned, "f1_custom_team").empty() && era::box_content(owned, "").empty(),
               "a list no box names, or none, has no box content");
        tt.owner.clear();
        expect(era::box_content({tt}, "bdx_2012_tt").empty(), "a box with no owner has no box content");
        era::Box plain = box("cs_f1_2016");
        expect(era::check(plain, none).empty() && era::list_for(plain, true) == "cs_f1_2016",
               "a box without a Time Trial list uses its own list in Time Trial");
        era::Box same = box("cs_f1_2017");
        same.time_trial = "cs_f1_2017";
        expect(era::check(same, none).empty() && same.time_trial.empty(), "a Time Trial list equal to the box's list is dropped");
        era::Box bad = box("cs_f1_2018");
        bad.time_trial = "has space";
        expect(!era::check(bad, none).empty(), "a Time Trial list that is not a plain name is refused");
        std::vector<era::Box> shared = {tt};
        era::Box other = box("bdx_2012_alt");
        other.time_trial = "bdx_2012_tt";
        expect(era::check(other, shared).empty(), "two boxes may share a Time Trial list");

        expect(era::TT_MAX_CARS == 23, "Time Trial holds 23 cars of a list (26 slots, 3 the game adds)");
        expect(era::time_trial_refusal(plain, 22).empty() && era::time_trial_refusal(plain, 23).empty(),
               "a list of 22 or 23 cars is offered in Time Trial");
        std::string why = era::time_trial_refusal(plain, 24);
        expect(why.find("cs_f1_2016 holds 24 cars") != std::string::npos && why.find("at most 23") != std::string::npos &&
                   why.find("Give the box a Time Trial entrant list") != std::string::npos,
               "a 24-car list without a Time Trial list is refused, naming the fix (" + why + ")");
        why = era::time_trial_refusal(tt, 24);
        expect(why.find("bdx_2012_tt holds 24 cars") != std::string::npos && why.find("Give the box") == std::string::npos,
               "an oversized Time Trial list is refused by its own name (" + why + ")");
        expect(era::time_trial_refusal(plain, -1).empty(), "an unread car count refuses nothing");

        era::Box both = box("bdx_any"), tt_only = box("bdx_tt_only"), gp_only = box("bdx_gp_only");
        tt_only.only = era::ONLY_TIME_TRIAL;
        gp_only.only = era::ONLY_GRAND_PRIX;
        expect(era::check(tt_only, none).empty() && era::check(gp_only, none).empty(), "a box with only set is accepted");
        expect(era::shown(both, false) && era::shown(both, true), "a box without only shows on both pickers");
        expect(!era::shown(tt_only, false) && era::shown(tt_only, true),
               "a Time Trial only box is off the Grand Prix picker and on the Time Trial picker");
        expect(era::shown(gp_only, false) && !era::shown(gp_only, true),
               "a Grand Prix only box is on the Grand Prix picker and off the Time Trial picker");
        era::Box odd = box("bdx_odd");
        odd.only = 3;
        expect(!era::check(odd, none).empty(), "an only past 2 is refused");

        expect(era::entrant_count(0x1000, 0x1000 + 24 * 0x88) == 24, "24 entrant records of 0x88 bytes count 24");
        expect(era::entrant_count(0x1000, 0x1000) == 0, "an empty list counts 0");
        expect(era::entrant_count(0, 0x88) < 0 && era::entrant_count(0x2000, 0x1000) < 0 &&
                   era::entrant_count(0x1000, 0x1000 + 0x89) < 0 && era::entrant_count(0x1000, 0x1000 + 65 * 0x88) < 0,
               "a null, reversed, misaligned or over-long entrant vector is unread");

        std::vector<era::ListCars> host = {{"cs_f1_2016", 22}, {"cs_f1_2017", 20}, {"bdx_s5_2012", 24}, {"unread", -1}};
        expect(!era::oversized(23) && era::oversized(24) && !era::oversized(-1),
               "past 23 cars is oversized, an unread count is not");
        auto keep = era::time_trial_keep(host);
        expect(keep == std::vector<size_t>{0, 1, 3}, "a stock press in Time Trial keeps swofty_f1's lists of at most 23 cars and "
                                                     "the unread ones, and drops the 24-car list");
        std::vector<era::ListCars> fine = {{"cs_f1_2016", 22}, {"cs_f1_2017", 20}};
        expect(era::time_trial_keep(fine).size() == fine.size(), "lists that all fit are all kept");
        std::vector<era::ListCars> big = {{"a", 24}, {"b", 30}};
        expect(era::time_trial_keep(big).empty(), "lists that all overflow keep nothing");
        expect(
            era::time_trial_narrows(big, era::time_trial_keep(big)),
            "lists that all overflow still narrow swofty_f1, to no list at all, so a stock Time Trial takes none of their teams");
        std::vector<era::ListCars> only_2012 = {{"bdx_s5_2012", 24}};
        expect(
            era::time_trial_narrows(only_2012, era::time_trial_keep(only_2012)) && era::time_trial_keep(only_2012).empty(),
            "F1 2012 Season alone (swofty_f1 offers only bdx_s5_2012, 24 cars) leaves swofty_f1 offering nothing in Time Trial");
        expect(era::time_trial_narrows(host, keep) && !era::time_trial_narrows(fine, era::time_trial_keep(fine)) &&
                   !era::time_trial_narrows({}, {}),
               "a mix narrows to the lists that fit; lists that all fit, or none at all, are left as they are");

        std::vector<era::ListCars> esm = {{"bdx_s5_2012", 24}, {"cs_f1_2016", 22}, {"f1_2025", 20}, {"tt_list", 12}};
        expect(era::time_trial_fallback(esm, {"f1_2025"}) == 2, "an oversized session list falls back to the box pressed");
        expect(era::time_trial_fallback(esm, {"bdx_s5_2012", "tt_list"}) == 3,
               "an oversized box pressed falls back to its Time Trial list");
        expect(era::time_trial_fallback(esm, {"missing"}) == 1, "with no preferred list, the first list that fits");
        expect(era::time_trial_fallback(esm, {}) == 1, "with no box pressed, the first list that fits");
        std::vector<era::ListCars> none_fit = {{"bdx_s5_2012", 24}, {"unread", -1}};
        expect(era::time_trial_fallback(none_fit, {"unread"}) == -1,
               "an unread list is never a fallback, nor is an oversized one");

        std::string swap = era::time_trial_swap("bdx_s5_2012", 24, "swofty_f1", "cs_f1_2016", 0);
        expect(swap.find("bdx_s5_2012 (setup mode swofty_f1) holds 24 cars") != std::string::npos &&
                   swap.find("at most 23") != std::string::npos && swap.find("loading cs_f1_2016 instead") != std::string::npos &&
                   swap.find("max_entrants") == std::string::npos,
               "the swap line names the list, its setup mode, its count and the list loaded instead (" + swap + ")");
        swap = era::time_trial_swap("bdx_s5_2012", 24, "bdx_2012_mode", "", 24);
        expect(swap.find("offers no list of at most 23 cars") != std::string::npos &&
                   swap.find("max_entrants 24 -> 23 until the session ends") != std::string::npos,
               "with nothing to load instead, the line says the session draws at most 23 cars (" + swap + ")");

        expect(era::time_trial_limit(24) == 23 && era::time_trial_limit(-1) == 23 && era::time_trial_limit(0) == 23,
               "an entrant setup mode allowing more than 23 cars, or any number, is held to 23 for a Time Trial session");
        expect(era::time_trial_limit(23) == 23 && era::time_trial_limit(20) == 20 && era::time_trial_limit(5) == 5,
               "a limit of at most 23 is left as it is");

        uintptr_t b = 0x10000;
        expect(era::session_vehicles(b, b + 27 * 8) == 27 && era::session_vehicles(b, b + 25 * 8) == 25 &&
                   era::session_vehicles(b, b) == 0 && era::session_vehicles(b + 8, b) == 0,
               "the session's vehicle count is its pointer vector's length, 0 when empty or reversed");
        expect(era::vehicles_end_within_table(b, b + 27 * 8) == b + 26 * 8,
               "27 vehicles (a 24-car list plus the game's 3) are handed over as the first 26, the table's size");
        expect(era::vehicles_end_within_table(b, b + 26 * 8) == b + 26 * 8 &&
                   era::vehicles_end_within_table(b, b + 25 * 8) == b + 25 * 8,
               "26 vehicles or fewer are handed over as they are");

        {
            std::vector<bool> fixed(28, false);
            fixed[0] = fixed[1] = fixed[27] = true;
            auto keep = era::table_entrants(fixed);
            bool firsts = keep.size() == 26 && keep.back() == 27;
            for (size_t i = 0; firsts && i + 1 < keep.size(); ++i)
                firsts = keep[i] == i;
            expect(firsts, "28 entrants (2 human first, the fill's own record last) keep the first 25 and the last, leaving "
                           "out the 2 list cars before the last");
            std::vector<bool> human(30, false);
            human[29] = true;
            keep = era::table_entrants(human);
            expect(keep.size() == 26 && keep.back() == 29 && keep[24] == 24,
                   "a fixed entrant past the table's room is kept, and the others give way for it (25 AI, then it)");
            human.assign(26, false);
            expect(era::table_entrants(human).size() == 26, "26 entrants or fewer are all kept");
            human.assign(27, true);
            expect(era::table_entrants(human).size() == 27, "human entrants are never left out");

            constexpr size_t N = 30;
            std::vector<uint8_t> records(N * era::ENTRANT_RECORD);
            for (size_t i = 0; i < N; ++i)
                std::memset(records.data() + i * era::ENTRANT_RECORD, int(i + 1), era::ENTRANT_RECORD);
            uint8_t *end = era::keep_entrants(records.data(), keep);
            bool moved = end == records.data() + 26 * era::ENTRANT_RECORD && records[25 * era::ENTRANT_RECORD] == 30 &&
                         records[25 * era::ENTRANT_RECORD + era::ENTRANT_RECORD - 1] == 30 &&
                         records[24 * era::ENTRANT_RECORD] == 25;
            expect(moved, "the kept records move to the front in their order and the end follows the last of them");
            std::string line = era::entrant_cap_line(30, 26, 1);
            expect(line.find("selected 30 entrants for a vehicle table of 26; it keeps 26 (1 human) and leaves 4 of the lists' "
                             "cars out") != std::string::npos,
                   "the cap's line names the entrants, the table and what is left out (" + line + ")");
        }

        auto refs = [](uint32_t first, size_t n) {
            std::vector<uint32_t> r;
            for (size_t i = 0; i < n; ++i)
                r.push_back((first + uint32_t(i)) << 16);
            return r;
        };
        era::TtList custom{"f1_custom_team", true, false, refs(1, 11)};
        era::TtList f1_2025{"f1_2025", false, false, refs(1, 10)};
        auto stock = era::time_trial_budget({custom, f1_2025});
        expect(stock.dropped.empty() && stock.cars == 11 && stock.cars + era::TT_OWN_ENTRIES == 15,
               "a stock F1 2025 Time Trial draws 11 distinct cars (f1_2025's 10 are among f1_custom_team's 11): 15 vehicles");
        era::TtList bdx{"bdx_s5_2012", false, true, refs(700, 12)};
        auto with_2012 = era::time_trial_budget({custom, f1_2025, bdx});
        expect(with_2012.dropped == std::vector<size_t>{2} && with_2012.cars == 11,
               "F1 2012 Season's 12 cars would make 27 vehicles: its list is left out and the session keeps 15");
        era::TtList a{"ex_a", false, true, refs(800, 10)}, bb{"ex_b", false, true, refs(820, 10)};
        auto two = era::time_trial_budget({custom, a, bb});
        expect(two.dropped == std::vector<size_t>{2} && two.cars == 21,
               "two kept boxes of f1_2025's leaderboard (15 + 10 + 10): the first fits (25 vehicles), the second is left out");
        {
            era::TtList own{"swofty_cs_2016_list", true, true, refs(2000, 22)};
            auto alone = era::time_trial_budget({own});
            expect(alone.dropped.empty() && alone.cars == 22 && alone.cars + era::TT_OWN_ENTRIES == 26,
                   "a box on a leaderboard of its own keeps its 22 cars: 26 vehicles, the full table");
            expect(era::leaderboard_text(6) == "6, added" && era::leaderboard_text(1) == "1, classic" &&
                       era::leaderboard_text(4) == "4",
                   "the log names a descriptor an addon added, and the stock ones");
        }
        era::TtList wide{"ex_23", false, true, refs(900, 12)};
        wide.refs.resize(23, wide.refs.back());
        expect(era::distinct_cars(wide.refs) == 12 && era::time_trial_budget({custom, wide}).dropped == std::vector<size_t>{1},
               "a 23-car list over 12 cars passes the 23-car check but makes 27 vehicles: it is left out");
        era::TtList other_mode{"ex_mode_list", false, false, refs(950, 12)};
        auto foreign = era::time_trial_budget({custom, other_mode});
        expect(foreign.dropped == std::vector<size_t>{1} && foreign.cars == 11,
               "another addon's setup mode on the Time Trial mode with a 12-car list of the leaderboard is left out too");
        era::TtList stock_extra{"stock_extra", false, false, refs(400, 5)}, addon_small{"ex_small", false, true, refs(420, 8)};
        auto order = era::time_trial_budget({custom, addon_small, stock_extra});
        expect(order.dropped == std::vector<size_t>{1} && order.cars == 16,
               "stock lists join before addon lists, so the addon list is the one left out (11 + 5, then 8 would pass 22)");
        era::TtList big_selected{"ex_selected", true, true, refs(1000, 24)};
        auto sel = era::time_trial_budget({big_selected, f1_2025});
        expect(sel.dropped == std::vector<size_t>{1} && sel.cars == 24,
               "the selected list always stays; the others are left out when it fills the table by itself");
        {
            era::TtList prev{"cs_f1_2020", true, false, refs(3000, 20)};
            std::vector<era::ListCars> esm = {{"bdx_s5_2012", 24}, {"bdx_s5_2012_tt", 12}, {"cs_f1_2020", 20}};
            era::ListCars session{"cs_f1_2020", 20}, first{"bdx_s5_2012", 24};
            int64_t loaded = era::time_trial_loaded(session, first, esm, {"f1_2025", "bdx_s5_2012_tt"});
            expect(loaded == 1 && esm[size_t(loaded)].name == "bdx_s5_2012_tt",
                   "after a previous session on cs_f1_2020, a 24-car first list swaps to its _tt list, which is what loads");
            expect(era::time_trial_loaded({"cs_f1_2020", 20}, {"cs_f1_2020", 20}, esm, {}) == -1,
                   "no swap while the selected and first lists fit: the selected list is what loads");
            era::TtList tt{"bdx_s5_2012_tt", true, true, refs(700, 12)};
            era::TtList stock_a{"cs_f1_2021", false, false, refs(3100, 10)}, stock_b{"cs_f1_2022", false, false, refs(3200, 10)};
            auto fresh = era::time_trial_budget({tt, stock_a, stock_b});
            expect(
                fresh.cars + era::TT_OWN_ENTRIES <= era::TT_TABLE && fresh.dropped == std::vector<size_t>{2},
                "the budget built for the list that loads (12 cars) keeps the table within 26 and leaves out what does not fit");
            auto wrong = era::time_trial_budget({prev, stock_a});
            expect(wrong.cars + era::TT_OWN_ENTRIES + 12 > era::TT_TABLE,
                   "a budget built for the pre-swap list leaves room that the swapped list's 12 cars then overflow");
        }
        era::TtList empty_refs{"ex_empty", false, true, {0x3fff0000u, 0x3fff0000u}};
        expect(era::time_trial_budget({custom, empty_refs}).dropped.empty() && era::distinct_cars(empty_refs.refs) == 2,
               "entrants without a vehicle ref (0x3fff) each take a slot: the fill makes one vehicle for each");
        {
            era::TtList f2{"f2_2024", true, false, std::vector<uint32_t>(20, 0x3fff0000u)};
            f2.refs.push_back(465u << 16);
            f2.refs.push_back(466u << 16);
            auto f2_budget = era::time_trial_budget({f2});
            expect(f2_budget.cars == 22 && f2_budget.cars + era::TT_OWN_ENTRIES == 26,
                   "a stock F2 list of 22 cars (20 without a vehicle ref) makes 26 vehicles, as the fill did (not 6)");
            era::TtList f2_extra{"mb_motorbikes_2025", false, true, refs(59, 11)};
            auto f2_two = era::time_trial_budget({f2, f2_extra});
            expect(f2_two.dropped == std::vector<size_t>{1} && f2_two.cars == 22,
                   "a second list of the F2 leaderboard that would pass the 26 vehicles is left out");
        }
        std::string bl = era::time_trial_budget_line({custom, f1_2025, bdx}, with_2012, 0);
        expect(bl ==
                   "the Time Trial session's list f1_custom_team (leaderboard 0, f1) names 11 distinct cars in 2 list(s) of its "
                   "leaderboard; "
                   "with the game's 4 entries at least 15 of the 26-slot vehicle table; left out until the session unloads: "
                   "bdx_s5_2012 "
                   "(12 cars)",
               "the budget line names the list, leaderboard, cars, vehicles and what it left out (" + bl + ")");
        {
            alignas(8) uint8_t slots[4 * era::OVERRIDE_SLOT] = {};
            uint8_t meta[4] = {0, 3, 0, 5};
            int base = 0, f1_custom_team = 0, other = 0;
            slots[1 * era::OVERRIDE_SLOT] = 9;
            *reinterpret_cast<void **>(slots + 1 * era::OVERRIDE_SLOT + 8) = &f1_custom_team;
            slots[3 * era::OVERRIDE_SLOT] = 12;
            *reinterpret_cast<void **>(slots + 3 * era::OVERRIDE_SLOT + 8) = &other;
            slots[0] = 7;
            *reinterpret_cast<void **>(slots + 8) = &base;
            expect(era::override_for(9, slots, meta, 4).to == &f1_custom_team &&
                       era::override_for(12, slots, meta, 4).to == &other,
                   "an entrant setup mode with an override row is swapped for its override, as slot 0x1d8 does");
            expect(!era::override_for(7, slots, meta, 4).found && !era::override_for(8, slots, meta, 4).found,
                   "a slot whose metadata byte is 0 is empty, so stale key bytes there match nothing; no row, no swap");
            expect(!era::override_for(9, nullptr, meta, 4).found &&
                       !era::override_for(9, slots, meta, era::MAX_OVERRIDE_SLOTS + 1).found,
                   "an unread or over-long override map swaps nothing");
            *reinterpret_cast<void **>(slots + 3 * era::OVERRIDE_SLOT + 8) = nullptr;
            auto null_row = era::override_for(12, slots, meta, 4);
            expect(null_row.found && !null_row.to,
                   "a row whose override is null is still installed, as the game does: that mode slot is left empty");
        }
        expect(era::ref_key(0x02a5001fu) == era::ref_key(0x02a5ff1fu) && era::ref_key(0x02a5001fu) != era::ref_key(0x02a60020u),
               "vehicle refs are the same car when byte +0 and the u16 +2 match, whatever byte +1 holds");
        era::TtList pool{"entrants system pools", false, false, refs(1, 3)};
        pool.fixed = true;
        pool.refs.push_back(60u << 16);
        auto with_pool = era::time_trial_budget({custom, pool, bdx});
        expect(with_pool.cars == 12 && with_pool.dropped == std::vector<size_t>{2},
               "entrants system pool refs always count (11 + 1 new) and never leave; the 12-car list still does");
        std::string pl = era::time_trial_budget_line({custom, pool, bdx}, with_pool, 3);
        expect(pl.find("in 1 list(s) of its leaderboard and the entrants system pools (4)") != std::string::npos &&
                   pl.find("16 of the 26-slot") != std::string::npos,
               "the budget line names the pools and their cars (" + pl + ")");
        {
            std::vector<uint8_t> pool(3001 * era::POOL_SLOT, 0);
            uint32_t high = 3000u << 16, low = 5u << 16;
            *reinterpret_cast<uint32_t **>(pool.data() + 3000 * era::POOL_SLOT + 8) = &high;
            *reinterpret_cast<uint32_t **>(pool.data() + 5 * era::POOL_SLOT + 8) = &low;
            auto read = [](uintptr_t a, auto &v) {
                std::memcpy(&v, reinterpret_cast<const void *>(a), sizeof(v));
                return true;
            };
            auto b0 = reinterpret_cast<uintptr_t>(pool.data());
            auto got = era::pool_refs_from(b0, b0 + pool.size(), read);
            expect(got.refs == std::vector<uint32_t>{low, high} && !got.capped,
                   "a pool is as long as its highest vehicle stat id + 1: an addon car at id 3000 is counted");
            std::vector<uint8_t> huge((era::MAX_POOL + 10) * era::POOL_SLOT, 0);
            uint32_t past = 1u << 16;
            *reinterpret_cast<uint32_t **>(huge.data() + (era::MAX_POOL + 5) * era::POOL_SLOT + 8) = &past;
            auto hb = reinterpret_cast<uintptr_t>(huge.data());
            auto capped = era::pool_refs_from(hb, hb + huge.size(), read);
            expect(capped.capped && capped.refs.empty(), "a pool past 8192 slots is counted to 8192 and reported as capped");
            expect(era::pool_refs_from(b0, b0 + 0x18, read).refs.empty() && era::pool_refs_from(0, 0x100, read).refs.empty(),
                   "a misaligned or null pool counts nothing");
        }
        {
            era::SessionTrace bt;
            bt.where = "Sess_Setup_VehicleComponents";
            bt.budget = 15;
            bt.vehicles = 27;
            expect(era::budget_mismatch(bt) ==
                       "Time Trial fill at Sess_Setup_VehicleComponents made 27 vehicles; the list budget counted 15 "
                       "distinct cars (the game can make one for each list entry)",
                   "a fill that made more vehicles than the budget expected logs a line");
            bt.vehicles = 15;
            expect(era::budget_mismatch(bt).empty(), "a fill that matches the budget logs nothing more");
            bt.vehicles = -1;
            bt.gm_session = 27;
            bt.where = "StateLoadSession Exiting";
            expect(!era::budget_mismatch(bt).empty(), "before the vehicle setup the descriptor's participants are compared");
            bt.gm_session = 0;
            expect(era::budget_mismatch(bt).empty(), "an empty descriptor (no fill yet) is not a mismatch");
            bt.budget = -1;
            bt.gm_session = 27;
            expect(era::budget_mismatch(bt).empty(), "outside a budgeted Time Trial nothing is compared");

            int64_t previous = 25;
            bool any = false;
            for (auto [where, seen] : {std::pair<const char *, int64_t>{"StateLoadSession Entering", 25},
                                       {"StateLoadSession Updating", 25},
                                       {"StateLoadSession Exiting", 15},
                                       {"StateSession Entering", 15}}) {
                era::SessionTrace st;
                st.where = where;
                st.budget = 15;
                st.gm_session = seen;
                st.previous = previous;
                any = any || !era::budget_mismatch(st).empty();
                previous = seen;
            }
            expect(!any, "a Time Trial after a 2012 GP (participants 25, 25, then the fill's 15, 15) logs no mismatch: "
                         "the GP's 25 before the fill are not compared");
            era::SessionTrace early;
            early.where = "StateLoadSession Entering";
            early.budget = 15;
            early.gm_session = 27;
            early.previous = 25;
            expect(!era::budget_mismatch(early).empty(), "a count that changed before Entering (a fill there) is compared");
            early.where = "StateLoadSession Exiting";
            early.gm_session = 25;
            early.previous = 25;
            expect(!era::budget_mismatch(early).empty(), "from Exiting on, any count is compared, changed or not");
            expect(era::leaderboard_text(0) == "0, f1" && era::leaderboard_text(1) == "1, classic" &&
                       era::leaderboard_text(4) == "4" && era::leaderboard_text(40) == "40, added",
                   "stock leaderboard ids print with their names (f1 is 0); ids past them print as added");
        }
        expect(era::vehicle_flags(era::TAKES_LIST, 0) == era::TAKES_LIST &&
                   era::vehicle_flags(0, era::TAKES_POOL_A) == era::TAKES_POOL_A && era::vehicle_flags(0, 0) == 0,
               "the fill's human record reads the player or the second player flag word, so both are taken together");
        expect(era::cut_recordable(15, 16, false) && !era::cut_recordable(16, 16, false) && era::cut_recordable(16, 16, true),
               "a cut needs a free restore slot, or an entry already holding that mode; with the stack full it is skipped");
        expect(era::LIST_LEADERBOARD == 0xe0 && era::LIST_LEADERBOARD_SET == 0xf0 && era::ENTRANT_VEHICLE == 0x5c &&
                   era::TT_ROOM == 22,
               "a list's leaderboard is +0xe0 (engaged +0xf0), an entrant's vehicle ref +0x5c, and 22 cars fit beside the 4 "
               "entries");

        expect(era::trace_flow("StateLoadSession", 1) && era::trace_flow("StateLoadSession", 2) &&
                   era::trace_flow("StateLoadSession", 3) && era::trace_flow("StateSession", 1),
               "the session trace runs at StateLoadSession Entering, Updating and Exiting and at StateSession Entering");
        expect(era::trace_flow("StateSession", 3) && era::trace_flow("StateUnloadSession", 1) &&
                   era::trace_flow("StateUnloadSession", 2) && era::trace_flow("StateUnloadSession", 3),
               "a restart or retry is traced too: StateSession Exiting and every StateUnloadSession step");
        expect(!era::trace_flow("StateLoadSession", 0) && !era::trace_flow("StateSession", 2) &&
                   !era::trace_flow("StateUnloadSession", 0) && !era::trace_flow("#957880c6", 1) && !era::trace_flow("", 1),
               "no trace when a state leaves, while a session runs or on menu flows");
        expect(era::time_trial_cut_off("StateUnloadSession", 3) && !era::time_trial_cut_off("StateUnloadSession", 1) &&
                   !era::time_trial_cut_off("StateUnloadSession", 2) && !era::time_trial_cut_off("StateSession", 3) &&
                   !era::time_trial_cut_off("StateLoadSession", 3),
               "the Time Trial cut comes off at StateUnloadSession Exiting, after the onStateEnter keep check, not at Entering");
        uintptr_t d = 0x200000;
        expect(era::participant_count(d, d + 27 * era::PARTICIPANT) == 27 && era::participant_count(d, d) == 0,
               "a descriptor's participants count in 0x6780-byte steps");
        expect(era::participant_count(0, 0x6780) < 0 && era::participant_count(d, d + 0x6781) < 0 &&
                   era::participant_count(d + 8, d) < 0 && era::participant_count(d, d + 65 * era::PARTICIPANT) < 0,
               "a null, misaligned, reversed or over-long participant vector is unread");
        era::SessionTrace tr;
        tr.where = "StateLoadSession Exiting";
        tr.mode = "time_trial";
        tr.entrants = 3;
        tr.teams = {700, 701, 1};
        tr.list = "f1_custom_team";
        tr.list_cars = 22;
        tr.setup_mode = "f1";
        tr.gm_session = 27;
        tr.module_session = 27;
        std::string tl = era::session_trace_line(tr);
        expect(tl == "session trace StateLoadSession Exiting (time_trial): entrants 3 (teams 700,701,1), list f1_custom_team "
                     "(22 cars) of setup mode f1; participants: game manager 27, game module 27 (next -); session vehicles -",
               "the trace line names the step, mode, entrants with their teams, list, setup mode and participant counts (" + tl +
                   ")");
        expect(era::session_trace_line(era::SessionTrace{}).find("(?): entrants -, list ? (- cars)") != std::string::npos,
               "unread values print as - and ?");
        expect(era::MGR_SESSION_BEGIN == 0x2e0 && era::ENTRANT_TEAM == 0x5a && era::DESC_PARTICIPANTS_BEGIN == 0xad8 &&
                   era::GM_SESSION == 0x1a8 && era::GM_MODULE == 0x140,
               "the trace reads EntrantsManager +0x2e0, an entrant's team at +0x5a and descriptor participants at +0xad8");

        for (const char *m : {"time_trial", "solo_testing"})
            expect(era::time_trial_mode(m), std::string(m) + " is a Time Trial picker");
        for (const char *m : {"grand_prix_23", "grand_prix_splitscreen", "", "my_team_career_25"})
            expect(!era::time_trial_mode(m), std::string("'") + m + "' is not a Time Trial picker");
    }

    expect(era::ADDON_PRESS == 0x8fb68dffu && era::SELECT_PRESS == 0x2b0357au && era::ADDON_TILES == 0xf2614e2bu,
           "djb2 of addon_select_pressed, select_pressed and addon_tiles");

    press_rows_tests();
    swap_in_piece_tests();
    take_seats_tests();
    drs_swap_tests();
    warmer_swap_tests();
    rev_lights_swap_tests();
    points_tests();
    tyre_change_tests();
    time_limit_swap_tests();
    weekend_swap_tests();
    stored_mode_tests();
    coop_tests();
    coop_rows_tests();
    continue_tests();
    setup_guard_tests();
    grid_limit_tests();
    cut_restore_tests();
    front_end_leak_tests();
    replay_load_note_tests();

    printf("%s\n", fails ? "era_logic_test: FAILED" : "era_logic_test: all passed");
    return fails ? 1 : 0;
}
