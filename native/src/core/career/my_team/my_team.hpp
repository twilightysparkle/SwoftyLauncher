#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include <swofty_api.h>

// SwoftyCoreMyTeam's slots. table.cpp builds the table; each lane defines its own block in its own files:
// adopt*.cpp (ADOPT), picker*.cpp (WIZARD), economy*.cpp (ECON), switch*.cpp (SWITCH).

namespace career::my_team {

int team(SwoftyMyTeamInfo *out);
int grid_teams(const char *data_group, char *json, size_t cap, size_t *len);
int adopt(SwoftyText request_json);
int adoption(char *json, size_t cap, size_t *len);
int clear_adoption();
// An adopted career's sessions load the stock world, not the My Team one (adopt.cpp); career.cpp calls these on the
// load and unload edges.
void career_loaded(uint32_t mode, bool saved);
void career_unloaded();
void hub_entered();
// True when route opens one of a created team's livery, colour, badge or decal editors and the loaded career runs an
// adopted team; the route is refused with a popup (career_start.cpp's route wrap).
bool editor_route(const std::string &route);
// The game's name for a database team label in the current language (grid.cpp); the label when it has none.
std::string team_display_name(const std::string &label);

int pick_team(SwoftyText request_json);
int hide_setup_tile(const char *tile, int on);
int skip_setup_question(const char *question, int on);
int setup_text(const char *key, const char *text);
// The team picker's hooks (picker.cpp): a route the game runs while the picker is open (true when renamed), and Back
// to the team icons step.
bool picker_route(const std::string &route, void *name);
void picker_back();
// The My Team overview (picker.cpp, installed with the wizard choices): each tile's build (Career_Build_MyTeamSetupSummaryPage)
// and the setup record's init (Career_MyTeamSetupRecord_InitDefault), and the reset when the team icons step builds.
using OverviewTile = void(void *page, const void *id, uint8_t index, uint8_t enabled);
using SetupInit = void(void *record);
extern OverviewTile *orig_overview_tile;
extern SetupInit *orig_setup_init;
void overview_tile(void *page, const void *id, uint8_t index, uint8_t enabled);
void setup_init(void *record);
// The Background tile's view model action (Career_MyTeamOwnerBackgroundVM_OnAction, installed with the wizard
// choices): after a select moves the question on, a skipped question is answered and passed over.
using BackgroundAction = void(void *vm, void *message, void *args);
extern BackgroundAction *orig_background_action;
void background_action(void *vm, void *message, void *args);
// Drops the hidden tiles and the picked team's seed once the wizard no longer holds the choice option they were set for.
// Gives the setup record the adopted team's colours while an adoption is pending (identity.cpp).
void seed_identity(uintptr_t rec);
void overview_sweep(uintptr_t wizard, const std::vector<uint8_t> &options);

int cash(int64_t *balance);
int add_cash(int64_t amount);
int resource_points(int64_t *points);
int add_resource_points(int64_t amount);
int facilities(char *json, size_t cap, size_t *len);
int set_facility(SwoftyText request_json);
int renown(double *points, int32_t *level);
int add_renown(double delta);
int add_sponsor_loyalty(int32_t amount, uint32_t reason);
int snapshot(char *json, size_t cap, size_t *len);

// The Team Principal move and the offers popup (switch.cpp, the SWITCH block of SwoftyMyTeam). switch_tick runs on the
// flow tick (popup_tick) and signs an accepted offer outside the popup's answer callback. The test agent's my_team.switch,
// my_team.offers (sets) and my_team.switch_state (read).
int switch_team(uint32_t to_team, uint32_t to_kind, uint32_t flags, char *json, size_t cap, size_t *len);
int offers(SwoftyText request_json, uint32_t *token);
void switch_tick();
bool switch_test_set(const std::string &path, const std::string &text, std::string &out, std::string &why);
bool switch_test_read(const std::string &path, std::string &out, std::string &why);

}
