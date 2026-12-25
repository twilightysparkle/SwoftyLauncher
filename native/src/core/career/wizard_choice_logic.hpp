#pragma once

#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

// The decisions behind wizard choices (wizard_choices.cpp), apart from the game so the host test can run them: the tile
// id hash the game raises, the step a choice's option leads to and when a My Team wizard is sent through the team
// icons step the game would skip, whether the launcher that built the game's UI files placed the team picker's
// routes, and what a press does when its handler's screen did not open.
namespace career::wizard::choice_logic {

inline constexpr uint8_t STEP_SETTINGS = 5, STEP_CONFIRM = 6, STEP_SETTINGS_A = 7, STEP_SETTINGS_B = 8, STEP_CLASSIC_DRIVERS = 14,
                         STEP_TEAM_ICONS = 16;
inline constexpr uint8_t OPT_TWO_PLAYER = 1, OPT_MY_TEAM = 3, OPT_CREATE_TEAM = 0x1b, OPT_KONNERSPORT = 0x1c, OPT_ZENITH = 0x1d,
                         OPT_TO_CONFIRM = 0xf, FIRST_CHOICE_OPTION = 0x20;

struct Choice {
    std::string group, id;
    uint32_t step = 0, option = 0, next_step = 0, needs_option = 0;
};

inline uint32_t djb2(std::string_view s)
{
    uint32_t h = 5381;
    for (unsigned char c : s)
        h = h * 33 + c;
    return h;
}

inline bool has(const std::vector<uint8_t> &v, uint32_t b)
{
    for (uint8_t x : v)
        if (x == b)
            return true;
    return false;
}

inline bool shows(const Choice &c, const std::vector<uint8_t> &options)
{
    return !c.needs_option || has(options, c.needs_option);
}

inline uint8_t after_team_icon(const std::vector<uint8_t> &options)
{
    return has(options, OPT_TWO_PLAYER) || has(options, OPT_MY_TEAM) ? STEP_CLASSIC_DRIVERS : STEP_CONFIRM;
}

inline uint8_t next_step(const Choice &c, const std::vector<uint8_t> &options)
{
    return c.next_step ? uint8_t(c.next_step) : after_team_icon(options);
}

inline const Choice *by_option(const std::vector<Choice> &choices, const std::string &group, uint32_t option)
{
    for (auto it = choices.rbegin(); it != choices.rend(); ++it)
        if (it->group == group && it->option == option)
            return &*it;
    return nullptr;
}

inline const Choice *by_hash(const std::vector<Choice> &choices, const std::string &group, uint32_t step, uint32_t hash,
                             const std::vector<uint8_t> &options)
{
    for (auto it = choices.rbegin(); it != choices.rend(); ++it)
        if (it->group == group && it->step == step && djb2(it->id) == hash && shows(*it, options))
            return &*it;
    return nullptr;
}

// A setting an addon makes for a choice's pick (a chosen text, hidden overview tiles, the picked team's seed) holds
// while the wizard it was made in still holds the choice's option. A new content tile press resets the options, Back
// past the team icons step takes the option off, and Create a Team or an icon pushes another option on that step.
struct Hold {
    uintptr_t wizard = 0;
    uint32_t option = 0;
};

inline uint32_t held_choice(const std::vector<uint8_t> &options)
{
    for (auto it = options.rbegin(); it != options.rend(); ++it)
        if (*it >= FIRST_CHOICE_OPTION)
            return *it;
    return 0;
}

inline bool holds(const Hold &h, uintptr_t wizard, const std::vector<uint8_t> &options)
{
    return h.wizard && h.option && h.wizard == wizard && has(options, h.option);
}

// The team picker's routes (packages/core .../ui/patch/team_picker.rs) give the Driver Career selects of
// routes_career_customisation.uir links back to and on from the team icons step; the stock file names no wizard screen.
// A choice on the team icons step opens the picker, so it shows only when they are in the game's files.
inline constexpr std::string_view PICKER_MARK = "career_wizard_team_icons_select";

inline bool picker_routes_in(std::string_view customisation_routes)
{
    return customisation_routes.find(PICKER_MARK) != std::string_view::npos;
}

inline bool needs_picker(const Choice &c) { return c.step == STEP_TEAM_ICONS; }

// What is known of those routes. A choice that needs them is not ready until they are known to be there.
enum class Routes { unknown, missing, present };

inline bool ready(const Choice &c, Routes r) { return !needs_picker(c) || r == Routes::present; }

// A fired route runs through Vm_Run_Route once, and a route the screen's group has runs its first sub-route (close or
// open) inside that call. Exactly one run means no route of that name; no run at all means the hook does not count.
inline bool route_found(uint64_t runs_before, uint64_t runs_after) { return runs_after != runs_before + 1; }

enum class Press { routed, stay, own_route };

// After a choice's handlers ran: a handler opened its screen (routed); a handler's screen did not open, so the
// option and step it pushed come off and the player stays on the step (stay); or no handler opened one, so the
// choice's own route opens (own_route).
inline Press after_press(bool routed, bool refused) { return routed ? Press::routed : refused ? Press::stay : Press::own_route; }

inline bool force_team_icons(const std::vector<Choice> &choices, const std::string &group, uint8_t pushed,
                             const std::vector<uint8_t> &steps_before, const std::vector<uint8_t> &options)
{
    if (pushed != STEP_CONFIRM && pushed != STEP_CLASSIC_DRIVERS)
        return false;
    if (steps_before.empty() || (steps_before.back() != STEP_SETTINGS && steps_before.back() != STEP_SETTINGS_A &&
                                 steps_before.back() != STEP_SETTINGS_B))
        return false;
    if (has(steps_before, STEP_TEAM_ICONS) || has(options, OPT_CREATE_TEAM) || has(options, OPT_KONNERSPORT) ||
        has(options, OPT_ZENITH))
        return false;
    bool visible = false;
    for (auto &c : choices) {
        if (c.group != group)
            continue;
        if (has(options, c.option))
            return false;
        visible |= c.step == STEP_TEAM_ICONS && shows(c, options);
    }
    return visible;
}

}
