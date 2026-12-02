#pragma once

#include "core/apply/tracks/base.hpp"
#include "core/frontend/name_hash.hpp"

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

// The track selects' Base / Addon tabs (packages/core/src/games/f1_25/ui/track_select.rs and track_select_gp.rs build
// the screens). The Time Trial screen raises track_tabs_refresh when it opens and fades in, and track_tab_base or
// track_tab_addon when a tab is highlighted; the core then fills the view model list track_tab_list with the game's
// track_list entries of that tab. The Grand Prix screen raises the two tab commands from LT/RT; the core gives every
// round a list of that tab's track_list entries (round_rows), which the round's track toggle steps through, after
// each refresh of the rounds and on each tab command. A track is an addon track when the core's track base has it as
// a record or an older addon track; a stock track, a track the base doesn't know, and every track before the boot
// pass fills the base are Base tracks.

namespace frontend::track_tabs {

using name_hash::djb2;

constexpr uint32_t REFRESH = djb2("track_tabs_refresh"), BASE_PRESSED = djb2("track_tab_base"),
                   ADDON_PRESSED = djb2("track_tab_addon"), SELECT_PRESSED = 0x2b0357au;
constexpr uint32_t TRACK_LIST = djb2("track_list"), ROWS = djb2("track_tab_list"), TABS = djb2("track_tabs");
constexpr const char *SELECTED_TRACK = "selected_track", *SELECTED_TAB = "selected_track_tab", *ADDON_SHOWN = "track_tab_addon",
                     *EMPTY = "track_tab_empty";
constexpr const char *TAB_NODES[2] = {"base", "addon"};
constexpr uint32_t ROUNDS = djb2("rounds");
constexpr const char *ROUND_TRACKS = "track_list", *READY = "track_tab_ready";
constexpr size_t NO_ROW = SIZE_MAX;

static_assert(TRACK_LIST == 0x34253695u);

enum class Tab : uint8_t { base, addon };

enum class Command : uint8_t { refresh, base, addon, select, other };

// The Grand Prix commands that add, move or remove rounds (Trk_GrandPrixTrackSelectVm_OnCommandRaised 0x141c06dc0):
// insert_track_above, insert_track_at_end and remove_this_track.
constexpr bool changes_rounds(uint32_t hash) { return hash == 0x56f9ad5au || hash == 0x376c04d8u || hash == 0xcf84cb3eu; }

constexpr Command command(uint32_t hash)
{
    if (hash == REFRESH)
        return Command::refresh;
    if (hash == BASE_PRESSED)
        return Command::base;
    if (hash == ADDON_PRESSED)
        return Command::addon;
    return hash == SELECT_PRESSED ? Command::select : Command::other;
}

constexpr const char *tab_name(Tab t) { return t == Tab::addon ? "Addon" : "Base"; }

inline Tab tab_of(const swofty_core::apply::tracks::BaseTrack &t)
{
    return t.kind == swofty_core::apply::tracks::Kind::stock ? Tab::base : Tab::addon;
}

// The tab of the track_list entry named `hash` (djb2 of its track code).
inline Tab tab_of(const swofty_core::apply::tracks::Base &base, uint32_t hash)
{
    if (!base.ready)
        return Tab::base;
    for (const auto &t : base.tracks)
        if (djb2(t.code) == hash)
            return tab_of(t);
    return Tab::base;
}

// The tab the screen opens on: the selected track's, named by the track the screen last looked up, else by the last
// confirmed Time Trial track, else Base.
inline Tab initial(const swofty_core::apply::tracks::Base &base, std::string_view looked_up, std::string_view confirmed)
{
    if (!base.ready)
        return Tab::base;
    for (std::string_view code : {looked_up, confirmed}) {
        if (code.empty())
            continue;
        if (const auto *t = base.by_code(code))
            return tab_of(*t);
    }
    return Tab::base;
}

// The indexes of `entries` (track_list's names, in order) that belong in `tab`.
inline std::vector<size_t> rows_of(const swofty_core::apply::tracks::Base &base, const std::vector<uint32_t> &entries, Tab tab)
{
    std::vector<size_t> rows;
    for (size_t i = 0; i < entries.size(); i++)
        if (tab_of(base, entries[i]) == tab)
            rows.push_back(i);
    return rows;
}

// The row the selection lands on: the one named `selected` (the selected track's name hash), else the first row.
inline size_t selected_row(const std::vector<uint32_t> &entries, const std::vector<size_t> &rows, uint32_t selected)
{
    for (size_t k = 0; k < rows.size(); k++)
        if (entries[rows[k]] == selected)
            return k;
    return 0;
}

// The track_list indexes a Grand Prix round's toggle steps through on a tab: the tab's rows `picked` with the round's
// own track (its track_list index `own`, NO_ROW when the round has none) in its place, so the round keeps its track;
// all `count` entries when that leaves none.
inline std::vector<size_t> round_rows(const std::vector<size_t> &picked, size_t own, size_t count)
{
    std::vector<size_t> rows;
    bool placed = own >= count;
    for (size_t i : picked) {
        if (!placed && own <= i) {
            if (own != i)
                rows.push_back(own);
            placed = true;
        }
        rows.push_back(i);
    }
    if (!placed)
        rows.push_back(own);
    if (rows.empty())
        for (size_t i = 0; i < count; i++)
            rows.push_back(i);
    return rows;
}

// The tab a Grand Prix screen opens on: the tab of the first round with a track (`owns`, each round's track_list
// index), else Base.
inline Tab opening_tab(const swofty_core::apply::tracks::Base &base, const std::vector<uint32_t> &entries,
                       const std::vector<size_t> &owns)
{
    for (size_t own : owns)
        if (own < entries.size())
            return tab_of(base, entries[own]);
    return Tab::base;
}

// The name of the core's list for the Grand Prix round at `index`, a child of the view model's root.
inline std::string round_list_name(size_t index) { return "track_tab_round_" + std::to_string(index); }

// A select on an empty tab has no track to confirm.
constexpr bool refuse_select(bool built, size_t rows) { return built && rows == 0; }

}
