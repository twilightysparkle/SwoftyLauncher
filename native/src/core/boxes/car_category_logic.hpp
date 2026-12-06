#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include "core/boxes/era_logic.hpp"

// Pure logic of the LAN Car Category addon boxes (car_category.cpp): the press commands, the option value
// name decoding, the value match, the handle release and the scenario a Game_Network_SetScenario call plays. No
// game calls, so the unit test runs on the host.

namespace runtime::car_category {

using era::djb2;
using era::Handle;

constexpr size_t STOCK_BOXES = 2;
// The launcher's UI build gives the screen this many addon box slots (SLOTS in packages/core/src/games/f1_25/ui/car_category.rs).
constexpr size_t MAX_ADDED = 4;
constexpr size_t VALUE_NAME_MAX = 128;

constexpr uint32_t BUTTON_1 = djb2("button_1");
constexpr uint32_t BUTTON_2 = djb2("button_2");
constexpr uint32_t BACK = djb2("back_pressed");
static_assert(BUTTON_1 == 0x324cce31 && BUTTON_2 == 0x324cce32 && BACK == 0x493fe92b);

inline uint32_t button_hash(size_t n)
{
    std::string s = "button_" + std::to_string(n);
    return djb2(s.c_str());
}

// How many ui.tile records the screen can still show once `used` addon slots hold era boxes: era boxes come first.
inline size_t records_room(size_t used) { return used >= MAX_ADDED ? 0 : MAX_ADDED - used; }

// A slice as the string FillTile resolves into the tile's image node.
inline std::string slice_path(const std::string &array, const std::string &name)
{
    return "#overrides." + array + "[" + name + "]";
}

// The added box a press command names: button_<stock + 1 + i> is added box i. -1 for anything else.
inline int added_box_of(uint32_t hash, size_t added)
{
    for (size_t i = 0; i < added && i < MAX_ADDED; ++i)
        if (hash == button_hash(STOCK_BOXES + 1 + i))
            return int(i);
    return -1;
}

// An option value's name as the game decodes it: byte i = key[(i - 1) & 3] ^ src[i] for i < len - 1, the
// last byte is the terminator. Empty for a length outside 2..VALUE_NAME_MAX.
inline std::string decode_name(const uint8_t *src, size_t len, const uint8_t key[4])
{
    if (!src || len < 2 || len > VALUE_NAME_MAX)
        return {};
    std::string out;
    for (size_t i = 0; i + 1 < len; ++i) {
        char c = char(key[(i - 1) & 3] ^ src[i]);
        if (!c)
            break;
        out.push_back(c);
    }
    return out;
}

struct Value {
    std::string name, display;
};

// The value a box selects: the one whose game name is the box's entrant list. -1 when none is.
inline int value_of(const std::vector<Value> &values, const std::string &entrant_list)
{
    for (size_t i = 0; i < values.size(); ++i)
        if (values[i].name == entrant_list)
            return int(i);
    return -1;
}

// A g_Game_Scenarios row: its stat id (+0), name, game setup mode stat id (+0x18) and entrant list (+0x20).
struct Scenario {
    uint8_t stat_id;
    std::string name;
    uint8_t setup_mode = 0;
    uintptr_t entrant_list = 0;
};

// The scenario a category value plays: the one with the value's game name, as setupFromUnranked looks it up.
// -1 when none has it.
inline int scenario_of(const std::vector<Scenario> &scenarios, const std::string &value)
{
    for (const auto &s : scenarios)
        if (s.name == value)
            return s.stat_id;
    return -1;
}

constexpr int CLIENT_ROLE = 2;

// Whether this game decides the session's scenario: setupFromUnranked and Game_Network_SetScenario act on a
// session role below 2 (offline or host); a client (2) takes the host's.
inline bool decides_scenario(int role) { return role >= 0 && role < CLIENT_ROLE; }

// The most the season document header's scenario field holds on the wire: every scenario id from it up reaches a
// client as this (car_category.cpp).
constexpr uint8_t WIRE_SCENARIO_MAX = 31;

// Whether `asked`, from the host's season document when `from_host`, may stand for any scenario from
// WIRE_SCENARIO_MAX up.
inline bool clamped(uint8_t asked, bool from_host) { return from_host && asked == WIRE_SCENARIO_MAX; }

// The row with this stat id, -1 when none has it.
inline int row_of(const std::vector<Scenario> &rows, int stat_id)
{
    for (size_t i = 0; i < rows.size(); ++i)
        if (rows[i].stat_id == stat_id)
            return int(i);
    return -1;
}

// The row of the one scenario from stat id `min_stat` up whose game setup mode and entrant list are these: -1 when
// none or several are, or when the setup mode (-1) or the list (0) is not known. Rows of one stat id count once.
inline int single_match(const std::vector<Scenario> &rows, int setup_mode, uintptr_t entrant_list, int min_stat = 0)
{
    if (setup_mode < 0 || !entrant_list)
        return -1;
    int match = -1;
    for (size_t i = 0; i < rows.size(); ++i) {
        if (rows[i].stat_id < min_stat || rows[i].setup_mode != setup_mode || rows[i].entrant_list != entrant_list)
            continue;
        if (match >= 0 && rows[size_t(match)].stat_id != rows[i].stat_id)
            return -1;
        if (match < 0)
            match = int(i);
    }
    return match;
}

enum class Pick : uint8_t { as_asked, same_setup, kept, clamped };

// What a Game_Network_SetScenario call plays: the stat id, how it was found and its row (-1 as asked).
struct ScenarioChoice {
    Pick how;
    uint8_t stat_id;
    int row;
};

// The scenario a Game_Network_SetScenario call asking for `asked` plays (car_category.cpp says why). A 31 from the
// host's season document (`from_host`) first plays the one scenario from 31 up whose game setup mode and entrant
// list are the game mode's current ones, when that is not 31 itself. Otherwise an id with a row plays as asked, so
// stock sessions are untouched. An id with no row plays the one scenario of the game mode's setup mode and entrant
// list (`setup_mode` -1 or `entrant_list` 0 when they are not readable), else the session's current scenario
// `current` when it has a row, else as asked.
inline ScenarioChoice scenario_for(const std::vector<Scenario> &rows, uint8_t asked, int current, int setup_mode,
                                   uintptr_t entrant_list, bool from_host = false)
{
    if (clamped(asked, from_host))
        if (int match = single_match(rows, setup_mode, entrant_list, WIRE_SCENARIO_MAX);
            match >= 0 && rows[size_t(match)].stat_id != asked)
            return {Pick::clamped, rows[size_t(match)].stat_id, match};
    if (row_of(rows, asked) >= 0)
        return {Pick::as_asked, asked, -1};
    if (int match = single_match(rows, setup_mode, entrant_list); match >= 0)
        return {Pick::same_setup, rows[size_t(match)].stat_id, match};
    if (int row = current >= 0 ? row_of(rows, current) : -1; row >= 0)
        return {Pick::kept, uint8_t(current), row};
    return {Pick::as_asked, asked, -1};
}

using era::unlink;

}
