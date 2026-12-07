#include "core/career/my_team/my_team.hpp"

#include "core/runtime/stage.hpp"

namespace career::my_team {
namespace {

int available() { return runtime::enabled("career", nullptr) ? 1 : 0; }

constexpr SwoftyMyTeam table = {
    SWOFTY_MY_TEAM_VERSION,
    available,
    team,
    grid_teams,
    adopt,
    adoption,
    clear_adoption,
    pick_team,
    hide_setup_tile,
    cash,
    add_cash,
    resource_points,
    add_resource_points,
    facilities,
    set_facility,
    renown,
    add_renown,
    add_sponsor_loyalty,
    snapshot,
    skip_setup_question,
    setup_text,
    switch_team,
    offers,
};

}
}

extern "C" __declspec(dllexport) const SwoftyMyTeam *SwoftyCoreMyTeam(void) { return &career::my_team::table; }
