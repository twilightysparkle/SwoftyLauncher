#pragma once

#include <string>

#include "core/career/my_team/my_team.hpp"

// The test agent's my_team.* paths over the ECON slots (economy.cpp): read my_team.snapshot | cash | resource_points |
// renown | facilities; set my_team.add_cash | add_resource_points | add_renown (a number) or my_team.set_facility (the
// request as a JSON string). Flow thread only. econ_test_arm subscribes a career.hub probe that calls the reads from
// the event, the way an addon does, and logs each result.
namespace career::my_team {

bool econ_test_read(const std::string &path, std::string &out, std::string &why);
bool econ_test_set(const std::string &path, double number, const std::string &text, std::string &out, std::string &why);
void econ_test_arm();

}
