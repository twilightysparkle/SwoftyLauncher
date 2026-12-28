#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "core/career/resume_list_logic.hpp"

namespace career::resume_list {

struct Target {
    Selection sel;
    bool my_team = false, ask = false;
    size_t row = 0;
    std::string body, group, suffix, game_mode;
};

bool wanted();
bool armed();
void set_armed(bool on);
size_t rows();
const char *pressed(size_t index);
void set_wizard_group_early(size_t row, const std::string &group, const std::string &suffix);
bool target_set();
bool peek_target(bool my_team, Target &t);
bool take_target(bool my_team, Target &t);
void route_ran(const std::string &route);
bool new_career_requested();
void career_loaded(bool my_team, bool from_slot);
bool started_unlisted(bool my_team);
void press_noted(const std::string &state);
bool press_recent(std::string &state);

}
