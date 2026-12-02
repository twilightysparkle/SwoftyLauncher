// Host-native unit test for the track selects' Base / Addon tabs (native/src/core/frontend/track_tabs_logic.hpp): which
// commands are the tabs', which tab a track_list entry belongs in, the tab the screen opens on, the rows of a tab,
// where the selection lands, and the list each Grand Prix round steps through. Built and run by
// native/test/run_tests.sh track_tabs.

#include "core/frontend/track_tabs_logic.hpp"

#include <cstdio>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace tt = frontend::track_tabs;
namespace trk = swofty_core::apply::tracks;

static trk::BaseTrack track(const char *code, trk::Kind kind)
{
    trk::BaseTrack t;
    t.id = code;
    t.code = code;
    t.kind = kind;
    t.name = code;
    return t;
}

int main()
{
    CHECK(tt::command(tt::djb2("track_tabs_refresh")) == tt::Command::refresh, "track_tabs_refresh refreshes the tabs");
    CHECK(tt::command(tt::djb2("track_tab_base")) == tt::Command::base, "track_tab_base shows the Base tab");
    CHECK(tt::command(tt::djb2("track_tab_addon")) == tt::Command::addon, "track_tab_addon shows the Addon tab");
    CHECK(tt::command(0x2b0357au) == tt::Command::select, "select_pressed is the screen's confirm");
    CHECK(tt::command(0xdcd54bcbu) == tt::Command::other && tt::command(0x493fe92bu) == tt::Command::other,
          "selected_track_changed and back_pressed reach the game");

    trk::Base base;
    base.tracks = {track("melbourne", trk::Kind::stock), track("monza", trk::Kind::stock), track("okayama", trk::Kind::record),
                   track("magny_cours", trk::Kind::older)};
    uint32_t melbourne = tt::djb2("melbourne"), monza = tt::djb2("monza"), okayama = tt::djb2("okayama"),
             magny = tt::djb2("magny_cours"), unknown = tt::djb2("not_in_the_base");

    CHECK(tt::tab_of(base, okayama) == tt::Tab::base, "before the boot pass every track is a Base track");
    CHECK(tt::initial(base, "okayama", "") == tt::Tab::base, "before the boot pass the screen opens on Base");
    base.ready = true;
    CHECK(tt::tab_of(base, melbourne) == tt::Tab::base, "a stock track is a Base track");
    CHECK(tt::tab_of(base, okayama) == tt::Tab::addon, "a track record from an addon is an Addon track");
    CHECK(tt::tab_of(base, magny) == tt::Tab::addon, "an older addon track is an Addon track");
    CHECK(tt::tab_of(base, unknown) == tt::Tab::base, "a track the base doesn't know is a Base track");

    CHECK(tt::initial(base, "okayama", "monza") == tt::Tab::addon, "the screen opens on the looked-up track's tab");
    CHECK(tt::initial(base, "", "magny_cours") == tt::Tab::addon, "with no lookup it opens on the confirmed track's tab");
    CHECK(tt::initial(base, "not_in_the_base", "okayama") == tt::Tab::addon,
          "an unknown lookup falls back to the confirmed track");
    CHECK(tt::initial(base, "", "") == tt::Tab::base, "with neither it opens on Base");
    CHECK(tt::initial(base, "monza", "okayama") == tt::Tab::base, "a looked-up Base track wins over a confirmed Addon track");

    std::vector<uint32_t> entries = {melbourne, okayama, monza, unknown, magny};
    std::vector<size_t> rows = tt::rows_of(base, entries, tt::Tab::base);
    CHECK((rows == std::vector<size_t>{0, 2, 3}), "the Base tab keeps the stock and unknown entries in the game's order");
    std::vector<size_t> addon = tt::rows_of(base, entries, tt::Tab::addon);
    CHECK((addon == std::vector<size_t>{1, 4}), "the Addon tab keeps the addon entries in the game's order");
    CHECK(tt::selected_row(entries, rows, monza) == 1, "the selection lands on the selected track's row");
    CHECK(tt::selected_row(entries, addon, monza) == 0, "a selected track on the other tab puts the selection on the first row");
    CHECK(tt::selected_row(entries, {}, monza) == 0, "an empty tab has row 0 as its (unused) selection");

    trk::Base stock_only;
    stock_only.ready = true;
    stock_only.tracks = {track("melbourne", trk::Kind::stock)};
    CHECK(tt::rows_of(stock_only, {melbourne}, tt::Tab::addon).empty(), "with no addon tracks the Addon tab is empty");

    CHECK(tt::refuse_select(true, 0), "a select on an empty tab is refused");
    CHECK(!tt::refuse_select(true, 3), "a select on a tab with rows reaches the game");
    CHECK(!tt::refuse_select(false, 0), "a select before the tabs were built reaches the game");

    CHECK(tt::changes_rounds(0x56f9ad5au) && tt::changes_rounds(0x376c04d8u) && tt::changes_rounds(0xcf84cb3eu),
          "inserting or removing a Grand Prix round refills the rounds' lists");
    CHECK(!tt::changes_rounds(0xdcd54bcbu) && !tt::changes_rounds(0xfc8f026cu),
          "a track change or the confirm leaves the rounds' lists alone");

    CHECK((tt::round_rows(addon, 1, entries.size()) == std::vector<size_t>{1, 4}),
          "a round on an Addon track steps through the Addon tab");
    CHECK((tt::round_rows(addon, 2, entries.size()) == std::vector<size_t>{1, 2, 4}),
          "a round on a Base track keeps it in its place among the Addon tracks");
    CHECK((tt::round_rows(addon, 0, entries.size()) == std::vector<size_t>{0, 1, 4}), "its track can come first");
    CHECK((tt::round_rows(rows, 4, entries.size()) == std::vector<size_t>{0, 2, 3, 4}), "or last");
    CHECK((tt::round_rows(addon, tt::NO_ROW, entries.size()) == std::vector<size_t>{1, 4}),
          "a round with no track steps through the tab");
    CHECK((tt::round_rows({}, 2, entries.size()) == std::vector<size_t>{2}), "on an empty tab a round keeps only its track");
    CHECK((tt::round_rows({}, tt::NO_ROW, 3) == std::vector<size_t>{0, 1, 2}),
          "a round with no track on an empty tab keeps every track, so no list is empty");
    CHECK(tt::round_rows({}, tt::NO_ROW, 0).empty(), "with no tracks at all there is nothing to step through");

    CHECK(tt::opening_tab(base, entries, {tt::NO_ROW, 1, 0}) == tt::Tab::addon,
          "the Grand Prix screen opens on the first round with a track's tab");
    CHECK(tt::opening_tab(base, entries, {2, 1}) == tt::Tab::base, "a first round on a Base track opens Base");
    CHECK(tt::opening_tab(base, entries, {tt::NO_ROW}) == tt::Tab::base, "with no round on a track it opens on Base");
    CHECK(tt::round_list_name(3) == "track_tab_round_3", "each round's list is named after its index");

    if (failures) {
        printf("%d failure(s)\n", failures);
        return 1;
    }
    printf("all track tabs checks passed\n");
    return 0;
}
