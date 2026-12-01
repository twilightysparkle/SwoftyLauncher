#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

// The setup screen's row text over the game's number formatter (setup_layout_hooks.cpp).
//
// Each of the nine row slots of garage_monitor_car_settings.ui shows the `value_str` leaf of a row of the tab's list,
// which BuildSetupGroupList makes as `<tab name>.group.<row name>`, a link to the slider's entry ending at a node of its
// own, and the slot's number formatter element (UIVF `value_format`) writes that leaf from the entry's `value` and
// `value_format` unit every time the value changes or the slot is bound to another row, a frame or more after the core
// wrote its own text. So the core keeps the list rows each build made and the text of each row it controls here, and
// after a formatter publishes it writes the text back when the formatter's output is `value_str` and its scope is the
// list row of one of those sliders.

namespace swofty_core::hooks::setup_row_text {

// One controlled row: its text and the slider.
struct Row {
    std::string text;
    int slider = -1;
};

// One row of the setup list as BuildSetupGroupList builds it: the node its link to the slider's entry ends at, which
// the row slot binds and whose `value_str` the slot's formatter writes (not the view model's entry node), with the
// slider, the tab and the list it was built under.
struct GroupRow {
    uintptr_t node = 0;
    int slider = -1;
    uint32_t tab = 0;
    uintptr_t list = 0;
};

// A view model path as the game keeps it (Vm_Path_Parse_ToHashedSegments): up to 15 segments of 8 bytes, a name as its
// djb2 hash, then the segment count and the absolute flag.
struct VmPath {
    uint64_t segments[15] = {};
    uint8_t count = 0, absolute = 0;
    uint8_t pad[6] = {};
};
static_assert(sizeof(VmPath) == 0x80 && offsetof(VmPath, count) == 0x78 && offsetof(VmPath, absolute) == 0x79);

// The relative path of one name.
inline VmPath leaf_path(uint32_t hash)
{
    VmPath p;
    p.segments[0] = hash;
    p.count = 1;
    return p;
}

// The name BuildSetupGroupList gives each slider's row under a tab's `group` node (its table of 42), the row being a
// link to the slider's entry.
inline constexpr const char *GROUP_ROW_NAMES[42] = {"front_wing",
                                                    "rear_wing",
                                                    "on_throttle",
                                                    "off_throttle",
                                                    "mid_corner",
                                                    "diff_high_speed",
                                                    "diff_preload",
                                                    "front_camber",
                                                    "rear_camber",
                                                    "front_toe",
                                                    "rear_toe",
                                                    "front_suspension",
                                                    "rear_suspension",
                                                    "front_suspension_height",
                                                    "rear_suspension_height",
                                                    "front_anti_roll_bar",
                                                    "rear_anti_roll_bar",
                                                    "brake_pressure",
                                                    "brake_bias",
                                                    "brake_bm",
                                                    "brake_bm_input_start",
                                                    "front_right_tyre_pressure",
                                                    "front_left_tyre_pressure",
                                                    "rear_right_tyre_pressure",
                                                    "rear_left_tyre_pressure",
                                                    "ballast",
                                                    "fuel_load",
                                                    "engine_braking_fraction",
                                                    "ramp_differential",
                                                    "front_right_tyre_pressure_inter",
                                                    "front_left_tyre_pressure_inter",
                                                    "rear_right_tyre_pressure_inter",
                                                    "rear_left_tyre_pressure_inter",
                                                    "front_right_tyre_pressure_wet",
                                                    "front_left_tyre_pressure_wet",
                                                    "rear_right_tyre_pressure_wet",
                                                    "rear_left_tyre_pressure_wet",
                                                    "brake_ch_front",
                                                    "brake_ch_rear",
                                                    "brake_bd_factor_front",
                                                    "brake_bd_factor_rear",
                                                    "brake_bm_input_end"};

// The relative path of a slider's row as BuildSetupGroupList makes it under the node it is given:
// `<tab name>.group.<row name>`, from the djb2 hashes of the three names.
inline VmPath group_row_path(uint32_t tab, uint32_t group, uint32_t row)
{
    VmPath p;
    p.segments[0] = tab;
    p.segments[1] = group;
    p.segments[2] = row;
    p.count = 3;
    return p;
}

// The formatter's output path is the single relative name `leaf` (a VM path keeps each name as its djb2 hash).
inline bool writes_leaf(uint64_t first, uint8_t count, uint8_t absolute, uint32_t leaf)
{
    return count == 1 && !absolute && first == uint64_t(leaf);
}

// Adds a tab's list rows, replacing any older row on the same node or of the same slider.
inline void add_group_rows(std::vector<GroupRow> &group, const std::vector<GroupRow> &rows)
{
    for (const auto &r : rows) {
        std::erase_if(group, [&](const GroupRow &g) { return g.node == r.node || g.slider == r.slider; });
        group.push_back(r);
    }
}

// The list row of `slider`, or nullptr.
inline const GroupRow *group_row_of(const std::vector<GroupRow> &group, int slider)
{
    for (const auto &g : group)
        if (slider >= 0 && g.slider == slider)
            return &g;
    return nullptr;
}

// The slider whose list row is `node`, or -1.
inline int slider_of(const std::vector<GroupRow> &group, uintptr_t node)
{
    if (!node)
        return -1;
    for (const auto &g : group)
        if (g.node == node)
            return g.slider;
    return -1;
}

// The controlled row of `slider`, or nullptr.
inline const Row *row_of_slider(const std::vector<Row> &rows, int slider)
{
    if (slider < 0)
        return nullptr;
    for (const auto &r : rows)
        if (r.slider == slider)
            return &r;
    return nullptr;
}

}
