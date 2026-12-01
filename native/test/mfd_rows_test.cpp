// Host-native unit test for the race MFD's addon rows (native/src/core/frontend/mfd_rows_logic.hpp): the slots rows
// take, the commands their left and right raise, and what a step does to a row.
// Built and run by native/test/run_tests.sh mfd_rows.

#include "core/frontend/mfd_rows_logic.hpp"

#include <cstdio>
#include <string>

namespace mr = frontend::mfd_rows;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static mr::RowSpec spec(const char *id, const char *page, std::initializer_list<const char *> values, uint32_t value = 0,
                        bool read_only = false)
{
    mr::RowSpec r{id, page, {}, value, read_only};
    for (auto *v : values)
        r.values.push_back(v);
    return r;
}

static void rows_take_slots_in_load_order_up_to_each_pages_capacity()
{
    mr::AddonSpec a{"a.one", true, false, {}};
    for (int k = 0; k < 5; k++)
        a.rows.push_back(spec(("p" + std::to_string(k)).c_str(), "pit_settings", {"X", "Y"}));
    a.rows.push_back(spec("c0", "car_settings", {"X"}));
    mr::AddonSpec off{"b.off", false, true, {spec("p", "pit_settings", {"X"}), spec("q", "addon", {"X"})}};
    mr::AddonSpec b{"c.two", true, true, {spec("c1", "car_settings", {"X", "Y", "Z"}, 9), spec("g", "addon", {"ASK"})}};
    mr::AddonSpec c{"d.three", true, true, {spec("h", "addon", {"ASK"}), spec("bad", "elsewhere", {"X"})}};
    auto rows = mr::select({a, off, b, c});
    CHECK(rows.size() == 7);
    if (rows.size() != 7)
        return;
    CHECK(rows[0].id == "p0" && rows[3].id == "p3");
    CHECK(rows[4].id == "c0" && rows[4].page == mr::Page::car_settings);
    CHECK(rows[5].addon == "c.two" && rows[5].id == "c1" && rows[5].value == 0);
    CHECK(rows[6].id == "g" && rows[6].page == mr::Page::addon);
}

static void commands_name_the_slot_and_the_side()
{
    CHECK(mr::command(0, false) == "swofty_mfd_0_left");
    CHECK(mr::command(11, true) == "swofty_mfd_11_right");
    CHECK(mr::data_path(3) == "ui_menu_data.swofty.mfd_r3");
    mr::Commands c(3);
    auto p = c.find(frontend::name_hash::djb2("swofty_mfd_2_right"));
    CHECK(p && p->slot == 2 && p->right);
    p = c.find(frontend::name_hash::djb2("swofty_mfd_0_left"));
    CHECK(p && p->slot == 0 && !p->right);
    CHECK(!c.find(frontend::name_hash::djb2("swofty_mfd_3_left")));
    CHECK(!c.find(frontend::name_hash::djb2("mfd_left")));
    CHECK(mr::entry_name(4) == "swofty_mfd_4");
    CHECK(mr::list_path(mr::Page::car_settings) ==
          "view_model_data.hud.content.mfd_complete.mfd.attacher.car_settings_panel.settings_list");
    CHECK(!mr::panel(mr::Page::addon) && std::string(mr::panel(mr::Page::pit_settings)) == "pit_settings_panel");
    CHECK(mr::list_count(0x1000, 0x1018) == 3 && mr::list_count(0x1000, 0x1000) == 0);
    CHECK(mr::list_count(0, 0x18) == 0 && mr::list_count(0x1018, 0x1000) == 0 && mr::list_count(0x1000, 0x1004) == 0);
}

static void a_step_moves_one_value_and_stops_at_the_ends()
{
    mr::Row r{"a", "r", mr::Page::pit_settings, {"LOW", "MEDIUM", "HIGH"}, 1, false, {}, 0};
    auto s = mr::step(r, true);
    CHECK(s.changed && s.old_value == 1 && s.new_value == 2 && mr::shown(r) == "HIGH");
    s = mr::step(r, true);
    CHECK(!s.changed && r.value == 2);
    mr::step(r, false);
    s = mr::step(r, false);
    CHECK(s.changed && r.value == 0 && mr::shown(r) == "LOW");
    s = mr::step(r, false);
    CHECK(!s.changed && !s.pressed);
}

static void a_set_text_shows_until_the_value_changes()
{
    mr::Row r{"a", "r", mr::Page::pit_settings, {"A", "B"}, 0, false, "LIVE", 0};
    CHECK(mr::shown(r) == "LIVE");
    mr::step(r, false);
    CHECK(mr::shown(r) == "LIVE");
    mr::step(r, true);
    CHECK(mr::shown(r) == "B");
}

static void read_only_rows_do_not_move_and_one_value_rows_press()
{
    mr::Row ro{"a", "r", mr::Page::pit_settings, {"LOW", "HIGH"}, 0, true, {}, 0};
    auto s = mr::step(ro, true);
    CHECK(!s.changed && !s.pressed && ro.value == 0);
    mr::Row act{"a", "r", mr::Page::addon, {"ASK"}, 0, false, {}, 0};
    s = mr::step(act, true);
    CHECK(s.pressed && !s.changed);
    s = mr::step(act, false);
    CHECK(s.pressed && !s.changed);
}

static void addon_sets_check_their_values_and_mark_the_row_for_writing()
{
    std::vector<mr::Row> rows{{"a.one", "traffic", mr::Page::pit_settings, {"LOW", "MEDIUM", "HIGH"}, 0, true, {}, 0},
                              {"b.two", "traffic", mr::Page::pit_settings, {"X", "Y"}, 0, false, {}, 0}};
    mr::Row *r = mr::find(rows, "a.one", "traffic");
    CHECK(r == &rows[0] && mr::find(rows, "b.two", "traffic") == &rows[1] && !mr::find(rows, "a.one", "gaps"));
    CHECK(mr::set_value(*r, 3) == mr::BAD_VALUE && !r->dirty);
    CHECK(mr::set_value(*r, 2) == mr::OK && r->dirty && r->value == 2 && mr::shown(*r) == "HIGH");
    r->dirty = false;
    CHECK(mr::set_value(*r, 2) == mr::OK && !r->dirty);
    CHECK(mr::set_text(*r, "HIGH 3 CARS") == mr::OK && r->dirty && mr::shown(*r) == "HIGH 3 CARS");
    CHECK(mr::set_text(*r, "SEVENTEEN CHARS!!") == mr::BAD_VALUE);
    CHECK(mr::set_text(*r, "TAB\tHERE") == mr::BAD_VALUE);
    r->dirty = false;
    CHECK(mr::set_tone(*r, 4) == mr::BAD_VALUE && mr::set_tone(*r, 3) == mr::OK && r->dirty && r->tone == 3);
    CHECK(mr::set_value(*r, 2) == mr::OK && mr::shown(*r) == "HIGH");
    CHECK(std::string(mr::TONE_NAMES[r->tone]) == "red");
}

static void the_pit_info_line_takes_a_label_a_value_and_a_tone()
{
    mr::AddonSpec a{"a.traffic", true, false, {}, true};
    mr::AddonSpec b{"b.off", false, false, {}, true};
    mr::AddonSpec c{"c.rows", true, false, {spec("x", "pit_settings", {"X"})}, false};
    std::vector<mr::AddonSpec> addons{a, b, c};
    CHECK(mr::pit_info_declared(addons, "a.traffic"));
    CHECK(!mr::pit_info_declared(addons, "b.off") && !mr::pit_info_declared(addons, "c.rows"));
    CHECK(!mr::pit_info_declared(addons, "d.unknown"));
    mr::PitInfo p;
    CHECK(mr::set_pit_info(p, "PITTING INTO TRAFFIC", "HIGH", 3) == mr::OK && p.dirty && p.value == "HIGH" && p.tone == 3);
    p.dirty = false;
    CHECK(mr::set_pit_info(p, "PITTING INTO TRAFFIC", "HIGH", 3) == mr::OK && !p.dirty);
    CHECK(mr::set_pit_info(p, "A LABEL LONGER THAN TWENTY FOUR", "X", 0) == mr::BAD_VALUE);
    CHECK(mr::set_pit_info(p, "TRAFFIC", "SEVENTEEN CHARS!!", 0) == mr::BAD_VALUE);
    CHECK(mr::set_pit_info(p, "TRAFFIC", "LOW", 4) == mr::BAD_VALUE && p.value == "HIGH");
    CHECK(mr::set_pit_info(p, "", "LOW", 0) == mr::OK && p.dirty && p.label.empty() && p.value.empty());
}

static void the_addon_page_starts_on_its_first_row_the_player_can_change()
{
    mr::AddonSpec a{"a.one", true, true, {}};
    a.rows.push_back(spec("p0", "pit_settings", {"X", "Y"}));
    a.rows.push_back(spec("info", "addon", {"LOW"}, 0, true));
    a.rows.push_back(spec("gaps", "addon", {"ASK"}));
    a.rows.push_back(spec("box", "addon", {"STAY OUT", "BOX"}));
    auto rows = mr::select({a});
    CHECK(mr::first_selectable(rows, mr::Page::addon) == std::optional<size_t>(2));
    CHECK(mr::entry_name(*mr::first_selectable(rows, mr::Page::addon)) == "swofty_mfd_2");
    CHECK(mr::first_selectable(rows, mr::Page::pit_settings) == std::optional<size_t>(0));
    CHECK(!mr::first_selectable(rows, mr::Page::car_settings));
    mr::AddonSpec only_info{"b.info", true, true, {spec("info", "addon", {"LOW"}, 0, true)}};
    CHECK(mr::first_selectable(mr::select({only_info}), mr::Page::addon) == std::optional<size_t>(0));
}

int main()
{
    the_addon_page_starts_on_its_first_row_the_player_can_change();
    the_pit_info_line_takes_a_label_a_value_and_a_tone();
    addon_sets_check_their_values_and_mark_the_row_for_writing();
    rows_take_slots_in_load_order_up_to_each_pages_capacity();
    commands_name_the_slot_and_the_side();
    a_step_moves_one_value_and_stops_at_the_ends();
    a_set_text_shows_until_the_value_changes();
    read_only_rows_do_not_move_and_one_value_rows_press();
    if (g_fail)
        std::printf("%d failure(s)\n", g_fail);
    else
        std::printf("mfd_rows: ok\n");
    return g_fail ? 1 : 0;
}
