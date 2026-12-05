#pragma once
#include <cstddef>
#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <vector>

#include "core/frontend/tile_records.hpp"

// The Showroom's series tiles (FeTile_Build_List menu kind 4, button_1..button_7) and what an addon showroom tile copies
// from them. Pure logic; showroom_tiles.cpp places the tiles.
//
// Each stock series tile is a 0x1d0-byte item built by FeTile_ItemWithFiveStrings_Ctor and given its series' vtable (21
// slots). Slot 19 writes the item's strings: the game setup mode (+0x190), the entrant list (+0x198), the scene message
// (+0x1a0), the series byte (+0x16a), the title and description lang keys (+0x1a8, +0x1b0) and +0x1b8 = 1. Slot 4
// (populate) calls slot 19, fills the tile from those strings and builds the preview car from the list's first entrant
// (slot 20, FeTile_Get_ListFirstEntrantId). Slot 5 (press) finds the mode by name in the menu's mode list and the list
// by name in that mode's entrant setup modes, stores both for the Showroom screen, posts the scene message and routes to
// the item's id. The F1 2025 tile (id showroom_f1, mode f1, list f1_2025, scene f1) is the model an addon tile copies.
//
// The Showroom screen (Team_Build_TeamSelectTiles) finds the mode's showroom.scene_data row with a scan that has no end
// check, so a tile is added only when that row exists.

namespace frontend::showroom {

inline constexpr const char *MODEL_ID = "showroom_f1";
inline constexpr const char *DEFAULT_SCENE = "f1";

inline constexpr size_t ITEM_SIZE = 0x1d0;
inline constexpr size_t ITEM_ALIGN = 0x10;
inline constexpr size_t VTABLE_SLOTS = 21;
inline constexpr size_t POPULATE_SLOT = 4;
inline constexpr size_t PRESS_SLOT = 5;
inline constexpr size_t STRINGS_SLOT = 19;
inline constexpr size_t FIRST_ENTRANT_SLOT = 20;

inline constexpr size_t ITEM_MENU = 0x150;
inline constexpr size_t ITEM_SERIES = 0x16a;
inline constexpr size_t ITEM_MODE = 0x190;
inline constexpr size_t ITEM_LIST = 0x198;
inline constexpr size_t ITEM_SCENE = 0x1a0;
inline constexpr size_t ITEM_TITLE = 0x1a8;
inline constexpr size_t ITEM_DESCRIPTION = 0x1b0;
inline constexpr size_t ITEM_SHOWROOM = 0x1b8;
inline constexpr uint8_t SERIES_F1 = 0;

inline constexpr size_t LIST_ALLOCATOR = 0x08;
inline constexpr size_t TILE_ALLOCATOR = 0xc8;

inline constexpr size_t MENU_MODES_BEGIN = 0x48;
inline constexpr size_t MENU_MODES_END = 0x50;
inline constexpr size_t MODE_ENTRY = 0x10;
inline constexpr size_t MODE_ENTRY_AT = 0x08;
inline constexpr size_t MODE_NAME_HOLDER = 0xd8;
inline constexpr size_t HOLDER_TEXT = 0x10;
inline constexpr size_t MODE_SETUPS = 0x10;
inline constexpr size_t MODE_SETUP_COUNT = 0x70;
inline constexpr size_t SETUP_LISTS = 0x130;
inline constexpr size_t SETUP_LIST_COUNT = 0x230;
inline constexpr size_t LIST_NAME_HOLDER = 0x28;
inline constexpr size_t MAX_MODES = 256;
inline constexpr size_t MAX_SETUPS = 64;
inline constexpr size_t MAX_SETUP_LISTS = (SETUP_LIST_COUNT - SETUP_LISTS) / 8;

inline constexpr const char *LISTS_TABLE = "entrants.entrant_lists";
inline constexpr const char *MODES_TABLE = "game_setup.game_setup_modes";
inline constexpr const char *SCENE_COUNT_KEY = "showroom.scene_data._game_setup_mode_scene_data_instancecount_";
inline constexpr int64_t MAX_SCENE_ROWS = 64;

inline std::string scene_mode_key(int64_t row)
{
    return "showroom.scene_data.game_setup_mode_scene_data_" + std::to_string(row) + ".game_setup_mode";
}

// The index of the model tile among a list's item ids, when the list is the Showroom's.
inline std::optional<size_t> model_index(const std::vector<const char *> &ids)
{
    for (size_t i = 0; i < ids.size(); i++)
        if (ids[i] && std::string(ids[i]) == MODEL_ID)
            return i;
    return std::nullopt;
}

inline size_t room_for(size_t stock) { return stock >= tile_records::TILE_CAP ? 0 : tile_records::TILE_CAP - stock; }

inline std::string scene_of(const tile_records::Tile &t) { return t.scene.empty() ? DEFAULT_SCENE : t.scene; }

// What the game database answers about one tile: whether its entrant list and its game setup mode have rows, and the
// game setup mode of every showroom.scene_data row (nullopt when the table could not be read).
struct Db {
    std::function<bool(const std::string &)> list_row, mode_row;
    std::optional<std::vector<std::string>> scene_modes;
};

// Why a showroom tile cannot be added, or empty when it can.
inline std::string refusal(const tile_records::Tile &t, const Db &db)
{
    if (!db.list_row || !db.mode_row || !db.scene_modes)
        return "the game database cannot be read";
    if (!db.list_row(t.entrant_list))
        return "entrant list " + t.entrant_list + " has no row in " + LISTS_TABLE;
    if (!db.mode_row(t.game_setup_mode))
        return "game setup mode " + t.game_setup_mode + " has no row in " + MODES_TABLE;
    for (auto &mode : *db.scene_modes)
        if (mode == t.game_setup_mode)
            return {};
    return "game setup mode " + t.game_setup_mode +
           " has no showroom.scene_data row, and the Showroom screen reads past the table without one";
}

}
