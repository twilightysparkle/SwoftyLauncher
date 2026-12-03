#pragma once

#include <string>

#include <swofty_api.h>

// SwoftyCareerRnd (rnd.cpp): every team's R&D in both career modes. test_read and test_set are the test agent's
// rnd.* paths: read rnd.teams | rnd.upgrades | rnd.upgrades.<team key> | rnd.last; set rnd.research | develop | fit |
// unfit | cancel | reset with the request as the value. Flow thread only.
namespace career::rnd {

extern const SwoftyCareerRnd table;

bool test_read(const std::string &path, std::string &out, std::string &why);
bool test_set(const std::string &path, const std::string &request, std::string &out, std::string &why);

}
