// Host unit test for the LAN Car Category addon boxes (car_category_logic.hpp): the press commands, the
// option value name decoding, the value match, the handle release and the scenario a Game_Network_SetScenario call
// plays. native/test/run_tests.sh car_category builds and runs it.
#include "core/boxes/car_category_logic.hpp"

#include <cstdio>
#include <string>
#include <vector>

namespace cc = runtime::car_category;
namespace era = runtime::era;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

struct Node {
    alignas(8) uint8_t mem[0x30] = {};
    void *&holders() { return *reinterpret_cast<void **>(mem + era::NODE_HOLDERS); }
    int16_t &refs() { return *reinterpret_cast<int16_t *>(mem + era::NODE_REFS); }
};

int main()
{
    expect(cc::button_hash(1) == cc::BUTTON_1 && cc::button_hash(2) == cc::BUTTON_2, "button_N hashes match the handler's");
    expect(cc::added_box_of(cc::button_hash(3), 2) == 0, "button_3 is the first added box");
    expect(cc::added_box_of(cc::button_hash(4), 2) == 1, "button_4 is the second added box");
    expect(cc::added_box_of(cc::button_hash(5), 2) == -1, "a button past the added boxes is none");
    expect(cc::added_box_of(cc::BUTTON_1, 2) == -1 && cc::added_box_of(cc::BACK, 2) == -1,
           "stock buttons and back are not added boxes");
    expect(cc::added_box_of(cc::button_hash(3), 0) == -1, "no added boxes, no match");

    expect(cc::records_room(0) == cc::MAX_ADDED && cc::records_room(1) == cc::MAX_ADDED - 1,
           "record tiles get the slots the era boxes leave");
    expect(cc::records_room(cc::MAX_ADDED) == 0 && cc::records_room(cc::MAX_ADDED + 3) == 0, "a full screen leaves no room");
    expect(cc::slice_path("home_screen.tiles_multiplayer_6x12", "x") == "#overrides.home_screen.tiles_multiplayer_6x12[x]",
           "a slice becomes the image path FillTile resolves");
    expect(cc::added_box_of(cc::button_hash(3 + 2), 4) == 2 && cc::added_box_of(cc::button_hash(3 + 4), 8) == -1,
           "record tiles take button_N after the era boxes, never past the slots");

    const uint8_t key[4] = {0x17, 0x2d, 0x57, 0x5a};
    std::string plain = "cs_f1_2016";
    std::vector<uint8_t> enc(plain.size() + 1);
    for (size_t i = 0; i < plain.size(); ++i)
        enc[i] = uint8_t(plain[i]) ^ key[(i - 1) & 3];
    expect(cc::decode_name(enc.data(), enc.size(), key) == plain, "a value name decodes with the key");
    expect(cc::decode_name(enc.data(), 1, key).empty(), "a length below 2 decodes to nothing");
    expect(cc::decode_name(enc.data(), cc::VALUE_NAME_MAX + 1, key).empty(), "an oversized length decodes to nothing");
    expect(cc::decode_name(nullptr, 5, key).empty(), "no source decodes to nothing");

    std::vector<cc::Value> values = {
        {"f1_generic", "multiplayer_car_25"}, {"f1_generic_2026", "multiplayer_car_26"}, {"cs_f1_2016", "lng_cs_f1_2016"}};
    expect(cc::value_of(values, "cs_f1_2016") == 2, "a box finds its category value by game name");
    expect(cc::value_of(values, "cs_f1_2017") == -1, "a box without a value finds none");
    std::vector<cc::Scenario> scenarios = {{0, "f1"}, {5, "f1_generic_2026"}, {15, "cs_f1_2016"}};
    expect(cc::scenario_of(scenarios, "cs_f1_2016") == 15, "a category value finds its scenario by name");
    expect(cc::scenario_of(scenarios, "cs_f1_2017") == -1, "a value without a scenario finds none");
    expect(cc::decides_scenario(0) && cc::decides_scenario(1), "offline and the host decide the scenario");
    expect(!cc::decides_scenario(2) && !cc::decides_scenario(-1), "a client takes the host's scenario");

    constexpr uintptr_t L2025 = 0x1000, L2026 = 0x2000, L1990 = 0x3000, L1990_TT = 0x4000, LOTHER = 0x5000;
    constexpr int F1 = 1, F1_26 = 0, CLASSIC = 2, SWOFTY_F1 = 20;
    std::vector<cc::Scenario> rows = {{0, "f1", F1, L2025},
                                      {2, "classic_class_1", CLASSIC, 0},
                                      {13, "f1_2026", F1_26, L2026},
                                      {90, "f1_1990_gp", SWOFTY_F1, L1990},
                                      {91, "f1_1990_tt", SWOFTY_F1, L1990_TT}};
    auto pick = [&](uint8_t asked, int current, int setup_mode, uintptr_t list) {
        return cc::scenario_for(rows, asked, current, setup_mode, list);
    };
    auto is = [](cc::ScenarioChoice c, cc::Pick how, int stat, int row) {
        return c.how == how && c.stat_id == stat && c.row == row;
    };
    expect(cc::row_of(rows, 90) == 3 && cc::row_of(rows, 31) == -1, "a stat id finds its row, a missing one none");
    expect(is(pick(0, 90, SWOFTY_F1, L1990), cc::Pick::as_asked, 0, -1), "a stock id with a row plays as asked");
    expect(is(pick(13, 0, F1, L2025), cc::Pick::as_asked, 13, -1), "a stock room's scenario change is untouched");
    expect(is(pick(90, 0, F1, L2025), cc::Pick::as_asked, 90, -1), "the core's own box scenario plays as asked");
    expect(is(pick(31, 0, SWOFTY_F1, L1990), cc::Pick::same_setup, 90, 3),
           "an id with no row plays the box scenario of the game mode's setup, even from stock scenario 0");
    expect(is(pick(31, 90, SWOFTY_F1, L1990_TT), cc::Pick::same_setup, 91, 4),
           "the match follows the game mode's entrant list, not the session's scenario");
    expect(is(pick(31, 90, -1, 0), cc::Pick::kept, 90, 3), "an unreadable game mode keeps the session's scenario");
    expect(is(pick(31, 0, SWOFTY_F1, LOTHER), cc::Pick::kept, 0, 0), "no scenario of the setup and list keeps the current one");
    expect(is(pick(31, 0xff, -1, 0), cc::Pick::as_asked, 31, -1),
           "a forced scenario (0xff) with nothing to match plays as asked");
    expect(is(pick(31, 90, CLASSIC, 0), cc::Pick::kept, 90, 3), "no entrant list never matches a list-less scenario");
    expect(is(pick(31, 90, SWOFTY_F1, 0), cc::Pick::kept, 90, 3), "a setup mode without a list does not match");
    expect(is(cc::scenario_for({}, 31, 90, SWOFTY_F1, L1990), cc::Pick::as_asked, 31, -1),
           "no readable scenarios plays as asked");
    std::vector<cc::Scenario> twins = rows;
    twins.push_back({92, "f1_1990_gp_b", SWOFTY_F1, L1990});
    expect(is(cc::scenario_for(twins, 31, 0, SWOFTY_F1, L1990), cc::Pick::kept, 0, 0),
           "two scenarios of one setup and list are not guessed between");
    twins.back().stat_id = 90;
    expect(is(cc::scenario_for(twins, 31, 0, SWOFTY_F1, L1990), cc::Pick::same_setup, 90, 3),
           "rows of one setup and list with one stat id still match");

    constexpr uintptr_t L2014 = 0x6000, L2011 = 0x7000, L2012 = 0x8000;
    std::vector<cc::Scenario> pooled = {{0, "f1", F1, L2025},
                                        {13, "f1_2026", F1_26, L2026},
                                        {30, "swofty_2012_gp", SWOFTY_F1, L2012},
                                        {31, "swofty_2014_gp", SWOFTY_F1, L2014},
                                        {34, "swofty_2011_gp", SWOFTY_F1, L2011},
                                        {90, "f1_1990_gp", SWOFTY_F1, L1990}};
    auto host = [&](uint8_t asked, int setup_mode, uintptr_t list, bool from_host = true) {
        return cc::scenario_for(pooled, asked, 31, setup_mode, list, from_host);
    };
    expect(cc::clamped(31, true) && !cc::clamped(31, false) && !cc::clamped(30, true) && !cc::clamped(34, true),
           "only a 31 from the host's season document may stand for more");
    expect(cc::single_match(pooled, SWOFTY_F1, L2011, cc::WIRE_SCENARIO_MAX) == 4 &&
               cc::single_match(pooled, SWOFTY_F1, L2012, cc::WIRE_SCENARIO_MAX) == -1 &&
               cc::single_match(pooled, SWOFTY_F1, L2012) == 2,
           "a match from 31 up leaves the lower ids out");
    expect(is(host(31, SWOFTY_F1, L2011), cc::Pick::clamped, 34, 4),
           "a 31 from the host's document plays the scenario from 31 up of the game mode's setup, though 31 has a row");
    expect(is(host(31, SWOFTY_F1, L1990), cc::Pick::clamped, 90, 5), "the box scenario above 31 is found the same way");
    expect(is(host(31, SWOFTY_F1, L2014), cc::Pick::as_asked, 31, -1), "a room really on 31 stays on 31");
    expect(is(host(31, SWOFTY_F1, L2011, false), cc::Pick::as_asked, 31, -1),
           "a local switch to 31 is not matched by the game mode, which still holds the previous scenario");
    expect(is(host(31, F1, L2025), cc::Pick::as_asked, 31, -1),
           "a game mode on a scenario below 31 leaves the document's 31 as it is");
    expect(is(host(31, SWOFTY_F1, L2012), cc::Pick::as_asked, 31, -1),
           "a game mode on scenario 30 does not stand for 31 or more");
    expect(is(host(31, -1, 0), cc::Pick::as_asked, 31, -1), "an unreadable game mode leaves the document's 31 as it is");
    expect(is(host(34, SWOFTY_F1, L1990), cc::Pick::as_asked, 34, -1), "a document id other than 31 plays as asked");
    std::vector<cc::Scenario> shared = pooled;
    shared.push_back({35, "swofty_2011_gp_b", SWOFTY_F1, L2011});
    expect(is(cc::scenario_for(shared, 31, 31, SWOFTY_F1, L2011, true), cc::Pick::as_asked, 31, -1),
           "two scenarios from 31 up of one setup and list are not guessed between");
    std::vector<cc::Scenario> no31 = pooled;
    no31.erase(no31.begin() + 3);
    expect(is(cc::scenario_for(no31, 31, 0, SWOFTY_F1, L2011, true), cc::Pick::clamped, 34, 3),
           "without a row for 31 the document's 31 still finds the scenario from 31 up");
    expect(is(cc::scenario_for(no31, 31, 0, SWOFTY_F1, L2012, true), cc::Pick::same_setup, 30, 2),
           "and falls back to any scenario of the setup when none from 31 up has it");

    Node node;
    era::Handle a{}, b{}, c{};
    era::link(a, node.mem);
    era::link(b, node.mem);
    era::link(c, node.mem);
    expect(node.holders() == &c && node.refs() == 3, "three handles linked, newest first");
    int released = 0;
    auto release = [&](uint8_t *n) {
        expect(n == node.mem, "release gets the handle's node");
        --node.refs();
        ++released;
    };
    expect(cc::unlink(b, release), "the middle handle unlinks");
    expect(c.next == &a && a.prev == &c && node.holders() == &c, "its neighbours join");
    expect(cc::unlink(c, release), "the head unlinks");
    expect(node.holders() == &a && a.prev == nullptr, "the head moves to the next handle");
    expect(cc::unlink(a, release), "the last handle unlinks");
    expect(node.holders() == nullptr && node.refs() == 0 && released == 3, "the list is empty and every reference dropped");
    expect(!cc::unlink(a, release) && released == 3, "a cleared handle is left alone");

    printf("%s\n", fails ? "car category logic: FAIL" : "car category logic: ok");
    return fails ? 1 : 0;
}
