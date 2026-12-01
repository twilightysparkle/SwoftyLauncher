// Host-native unit test for core/hooks/setup_row_text.hpp: which formatter output is a controlled row's value text,
// and that a row only matches while its view model slot still holds the entry node.

#include "core/hooks/setup_row_text.hpp"

#include "core/frontend/name_hash.hpp"

#include <cstdio>
#include <cstring>
#include <string>

namespace rt = swofty_core::hooks::setup_row_text;

static int failed = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    constexpr uint32_t value_str = frontend::name_hash::djb2("value_str");
    expect(value_str == 0xba4138dau, "value_str hashes as the scene's dbentry does");
    expect(rt::writes_leaf(value_str, 1, 0, value_str), "a formatter writing value_str is the row's");
    expect(!rt::writes_leaf(frontend::name_hash::djb2("min_value_str"), 1, 0, value_str), "min_value_str is not");
    expect(!rt::writes_leaf(value_str, 2, 0, value_str), "a longer path is not");
    expect(!rt::writes_leaf(value_str, 1, 1, value_str), "an absolute path is not");
    expect(!rt::writes_leaf(uint64_t(value_str) | 0x100000000ull, 1, 0, value_str), "an index segment is not");

    std::vector<rt::GroupRow> group;
    rt::add_group_rows(group, {{0x500, 26}});
    rt::add_group_rows(group, {{0x600, 37}, {0x610, 38}});
    expect(rt::slider_of(group, 0x610) == 38, "a list row's slider is found");
    expect(rt::slider_of(group, 0x700) == -1 && rt::slider_of(group, 0) == -1, "a node that is no list row has none");
    rt::add_group_rows(group, {{0x600, 21}});
    expect(group.size() == 3 && rt::slider_of(group, 0x600) == 21, "a rebuilt row on the same node replaces the old one");
    rt::add_group_rows(group, {{0x620, 38, 7, 0x40}});
    expect(group.size() == 3 && rt::slider_of(group, 0x610) == -1 && rt::slider_of(group, 0x620) == 38,
           "a slider's row on a new node replaces its old row");
    const rt::GroupRow *row = rt::group_row_of(group, 38);
    expect(row && row->node == 0x620 && row->tab == 7 && row->list == 0x40, "a slider's row keeps its tab and list");
    expect(!rt::group_row_of(group, 37) && !rt::group_row_of(group, -1), "a slider with no row has none");
    rt::add_group_rows(group, {{0x610, 38}});
    std::vector<rt::Row> texts{{"Standard", 37}, {"Balanced", 38}};
    const rt::Row *t = rt::row_of_slider(texts, rt::slider_of(group, 0x610));
    expect(t && t->text == "Balanced", "the formatter's list row gives the controlled row's text");
    expect(!rt::row_of_slider(texts, rt::slider_of(group, 0x500)), "a list row the layout does not control has no text");
    expect(!rt::row_of_slider(texts, -1), "no slider has no text");

    rt::VmPath p = rt::leaf_path(value_str);
    const auto *bytes = reinterpret_cast<const uint8_t *>(&p);
    uint64_t seg0 = 0;
    std::memcpy(&seg0, bytes, 8);
    expect(seg0 == value_str && bytes[0x78] == 1 && bytes[0x79] == 0, "a leaf path is one relative djb2 segment");
    rt::VmPath q = rt::group_row_path(frontend::name_hash::djb2("weight_distribution"), frontend::name_hash::djb2("group"),
                                      frontend::name_hash::djb2(rt::GROUP_ROW_NAMES[38]));
    uint64_t seg[3] = {};
    std::memcpy(seg, &q, sizeof seg);
    expect(seg[0] == 0x3f431f6cull && seg[1] == 0xf8746f2ull && seg[2] == frontend::name_hash::djb2("brake_ch_rear") &&
               q.count == 3 && !q.absolute,
           "a list row path is the tab's name, group and the slider's row name, as the builder makes them");
    expect(std::string(rt::GROUP_ROW_NAMES[0]) == "front_wing" && std::string(rt::GROUP_ROW_NAMES[15]) == "front_anti_roll_bar" &&
               std::string(rt::GROUP_ROW_NAMES[41]) == "brake_bm_input_end",
           "the row names follow the game's slider order");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
