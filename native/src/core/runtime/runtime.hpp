#pragma once

#include "core/runtime/focus_logic.hpp"
#include "core/runtime/presence_id_logic.hpp"

#include "core/testing/direct_start_logic.hpp"
#include "core/events/session_lifecycle_logic.hpp"
#include <windows.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <functional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "core/boxes/era/box.hpp"
#include "core/career/online_career_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/files.hpp"
#include "core/runtime/hashing.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/loader/introspection.hpp"
#include "core/runtime/robin_map.hpp"
#include "core/runtime/stage.hpp"
#include "swofty_api.h"

namespace swofty_core::registry {
class Store;
}

namespace career::saves {
struct SlotRead;
}

namespace career::resume_list {
struct Row;
}

namespace runtime {

// The text of swofty/settings.json as the launcher wrote it (empty when absent).
const std::string &settings_json_text();
// The game's language code (`ger`, `eng`); empty when it is not known.
std::string game_language();

namespace myteam_heal {
struct Load;
}

struct OverlayErp {
    std::string path;
    uint64_t size = 0;
    size_t resources = 0;
    std::vector<std::string> targets;
};

struct Overlay {
    std::vector<OverlayErp> erps;
    size_t replaced = 0, added = 0;
};

const Overlay *resource_overlay(DWORD wait_ms);
struct BootOverlay {
    bool listed = false;
    size_t replaced = 0;
};
// The registered overlay archives of flow_boot.erp and how many of its stock resources they replace.
BootOverlay boot_overlay();
bool overlay_archive(uint64_t hash);
// The core's file route serves another file for this game path.
bool file_replaced(const std::string &game_path);
void overlay_registered(const std::vector<uint64_t> &erp_hashes, size_t groups);
void overlay_dropped(const std::string &why);
std::string erp_name(uint64_t hash);

const SwoftyAssets *assets_table();
const SwoftyEvents *events_table();
void frame_probe_name(const char *what);
const SwoftyOverlay *overlay_table();
// Loads the image file at `path` as the overlay image `id`: its slot, or -1. An id and path that failed once are not
// tried again.
int overlay_image(const std::string &id, const std::string &path, uint32_t *width, uint32_t *height);
const SwoftyTelemetry *telemetry_table();
const SwoftyDb *db_table();
// True once a db_table() call has resolved the database reader's signatures; the core's own readers check it so
// they never initialise the reader (and log its resolve) in a run where no addon reads the game database.
bool db_initialised();
const SwoftyStorage *storage_table();
std::wstring storage_write_path(const std::string &id, const std::string &path);
const SwoftyCareer *career_table();
const SwoftyPopup *popup_table();
const SwoftyLang *lang_table();
struct LangOp {
    bool clear = false;
    std::string language, key;
    const char *text = nullptr;
};
// Applies the string overrides in order for the calling addon in one pass (one lock, one registry update, one refresh of
// the changed keys), leaving the same state as the matching override_set and override_clear calls; returns how many failed.
size_t lang_batch(const std::vector<LangOp> &ops);
const SwoftyCharacters *characters_table();
const SwoftyCareerWizard *wizard_table();
void lang_override_setup();
const json::Value &sdk();
// Ends the addon asset registrations; false when they were already closed.
bool close_asset_registrations();
void ready();
void assets_setup();
void resources_setup();
void gamedb_setup();
void dbread_setup();
// One cell of a game database row written in place after the database loaded: an integer record keeps its class, a text
// record takes the new text.
struct GamedbCell {
    std::string field;
    bool is_int = false;
    int64_t i = 0;
    std::string text;
};
bool gamedb_write_row(const std::string &table, const std::string &label, const std::vector<GamedbCell> &cells, std::string &why);
// A data career's calendar (career/calendar.cpp): writes the content's calendar into the shared setup mode's track list.
// apply is idempotent per data group; pressed rewrites it when the tile is pressed.
bool career_calendar_apply(const std::string &data_group, const char *why);
void career_calendar_pressed(const std::string &data_group);
bool gamedb_read_row(const std::string &table, const std::string &label, const std::string &field, GamedbCell &out);
void overlay_setup();
void events_setup();
bool events_flow_armed();
bool events_session_enter_armed();
void events_drop_module(void *module);
size_t events_fire(const char *event, int64_t a, int64_t b, const void *data);
void session_emit(const session_life::Emit &e);
void session_flow(const char *known, int to);
// The live session's session_life::Kind and a counter that moves on every change of it; both are atomic loads.
int session_kind();
uint64_t session_serial();
// Arms or drops the Time Trial player name rename for the live session (player_name.cpp).
void player_name_session();

struct CoreMixins {
    const char *name;
    std::vector<SwoftyMixin> mixins;
};

enum class TileRoute { pending, live, off };

std::vector<CoreMixins> career_mixins();
void tile_route_want();
TileRoute tile_route_state();
void wizard_tile_routed(const std::string &group, void *out);
bool wizard_route_running(const std::string &route, void *name);
// Routes Vm_Run_Route has run on this thread (career_start.cpp; 0 while its hook is off). A route whose first step
// closes or opens a screen runs that sub-route inside the same call, so a fire that leaves the count exactly one
// higher found no route of that name.
uint64_t route_runs();
void career_setup();
void career_tick();
int career_block(const void *from, uint32_t mode, const char *title, const char *body);
int career_unblock(const void *from, uint32_t mode);
void career_start_setup();
void career_start_drop_module(void *module);
bool career_start_live();
bool era_picker_live();
bool ui_screen_site_live();
bool in_session_now();
bool main_menu_account(std::string &name);
uint32_t career_start_picked();
void popup_setup();
void popup_tick();
void hud_rebuilt();
bool typing(const char *what);
inline bool game_in_front()
{
    HWND w = GetForegroundWindow();
    DWORD pid = 0;
    if (w)
        GetWindowThreadProcessId(w, &pid);
    return focus::game_focused(pid, GetCurrentProcessId(), w && IsIconic(w));
}
void mfd_setup();
void mfd_tick();
void mfd_rows_setup();
void mfd_pip_guard_setup();
void ui_slots_guard_setup();
void ui_slots_menu_opened();
void osd_editor_setup();
void osd_editor_start();
void mfd_rows_tick();
int popup_show(const std::string &title, const std::string &body, const std::string &by);
int popup_confirm(const std::string &title, const std::string &body, void *fn, void *ctx, void (*failed)(void *),
                  const std::string &by);
int hud_toast(const std::string &text, const std::string &detail, float seconds, const std::string &by,
              const std::string &icon = {});
// A game UI message (one of the game's own ids) opened through the core's message system and held in a fixed slot
// until hud_message_close: a token, 0 when no slot or no message system. hud_message_live answers whether the game
// still has the message (it zeroes the held handle when it destroys it). hud_message_close closes a live message
// (Game_UiMessage_Close_Thunk) and unregisters the slot; true when it closed one. Flow thread.
uint32_t hud_message_open(const char *id);
bool hud_message_live(uint32_t token);
bool hud_message_close(uint32_t token);
// Whether the core refuses the game's construction of this UI message id (session_flags.cpp: the zone yellow messages
// while a red flag shown by the core is held), and whether it keeps a registered copy (Ne_ListenerHandle_Assign) of
// each one the game builds, so hud_message_close_watched can close the ones still open. Any thread.
bool hud_message_refused(const char *id);
bool hud_message_watched(const char *id);
// Closes and releases every watched message still open; the count closed. Flow thread.
int hud_message_close_watched();
const SwoftyCareerContent *career_content_table();
void career_content_tick();
void entitlements_tick();
void entitlements_flow(uint32_t hash, uint32_t to);
void hub_tick();
const SwoftyEra *era_table();
// The era boxes the addons registered, in picker order.
std::vector<era::Box> era_boxes();
// Whether the registry holds an era.box record. Its applier registers the box after the window stage's mixin commit,
// so the picker's hooks are offered on the record, not on the registered box.
bool era_registry_boxes();
const SwoftyRegistry *registry_table();
int registry_write_reports();
swofty_core::registry::Store &older_store();
std::string older_addon(const void *from);
// Makes an entrant list count as the box the player pressed, for a session started without the picker (a replay of that box): the
// session's car count follows the pressed box.
void era_press(const char *entrant_list);
// The player chose a route on the home screen: a replay read earlier does not name the next session.
void era_home_route(bool theatre);
// A recorded state of a replay is about to be applied (replay_load_note.hpp). Cheap after the first of a session.
void era_replay_read(bool no_cars);
void era_session_load();
// Logs why and closes the game at a session load it would crash on (exit code era::CONTINUE_STOP_EXIT).
[[noreturn]] void era_stop_session_load(const std::string &why);
// A session load begins in this game mode, which the co-op list guard (guards/career/coop_list_guard.cpp) words its
// stop by.
void coop_list_load(const std::string &game_mode);
// Whether the Time Trial session being loaded holds a list no box names (its name in `list`): its laps get no board.
bool era_session_unlisted(std::string &list);
// The running session's points system (boxes/picker/sessions.cpp): era_points_capture reads it from the session's game
// setup mode when StateSession starts, era_points_clear drops it with the session, era_points_system serves it
// (SwoftyStandings::points_system).
void era_points_capture();
void era_points_clear();
int era_points_system(SwoftyPointsSystem *out);
void era_session_trace(const char *state, int to);
void era_session_unloaded(const char *state, int to);
// Puts the career season's box rules back into the career's setup mode (boxes/picker/career_rules.cpp).
void era_career_unloaded();
// Before the game builds a career's standings (standings_drop.cpp hooks Career_Rebuild_ChampionshipStandings and
// Career_Rebuild_SeasonStandings): the career season's rules, points included, go into the career's setup mode first.
// Returns what the standings built next count with.
namespace standings_recount {
enum class Rules;
}
standings_recount::Rules era_career_standings_rebuild(const char *what, bool season_changed = false);
// Runs a season's standings rebuild (`rebuild`(arg)); a finished season of the career with box points of its own counts
// with them, and the setup mode gets the current ones back. `season` and `current` are indexes into the championship.
void era_career_season_points(size_t season, size_t current, void (*rebuild)(void *), void *arg);
// Whether the loaded career's season points are in its setup mode now; never for an online career.
bool era_career_points_in();
// Whether the last career rules written held points: one load, for a check every frame.
bool era_career_points_written();
// Career saves (career_saves.cpp): the career index and per-career addon data.
void career_saves_start();
// The loaded career becomes saves::current() before the first career.loaded handler runs (career.cpp's run_load); the
// core's own career.loaded handler writes its index record.
void career_saves_loaded(const std::string &id);
void career_saves_saving();
void career_saves_saved();
void career_saves_listed(const std::vector<career::saves::SlotRead> &slots, bool complete, bool at_load);
// Save sandbox (save_sandbox.cpp): under `swofty test` with a run token, or with the launcher's saves.
bool save_sandbox_test_mode();
bool save_sandbox_launcher_mode();
bool save_sandbox_armed();
std::string save_sandbox_source();
// The save file the last profile load read, or what read it when the core did not see the read.
std::string save_sandbox_file();
void career_saves_renamed(const std::string &from, const std::string &to);
// The index knows the career before its addon data is restored (online_career.cpp).
void career_saves_known(const std::string &career);
void career_saves_season_reported(const std::string &career, int index, int year);
int career_saves_season_year(const std::string &career, int index);
// Which year season `index` of the loaded career was (career/snapshots/clock.hpp); 0 when that isn't certain.
int career_season_year(int index);
// A past season's team name, with the year it was taken from and whether that year was worked out from the
// career's clock rather than recorded.
struct PastTeamName {
    std::string name;
    int year = 0;
    bool worked_out = false;
};
// What the team of `team_key` was called in season `season` of the loaded career, which is in season `current`.
// The name is empty when that isn't known.
PastTeamName career_past_team_name(uint32_t season, uint32_t current, uint32_t team_key);
// The team stat id of each career slot of a data group (career::set_slots); empty when none was set.
std::vector<uint32_t> career_slot_teams(const std::string &data_group);
std::string career_saves_id_for_slot(const std::string &key);
std::string career_saves_content_for_slot(const std::string &key);
std::string career_saves_slot_key(uint64_t slot_id, bool my_team);
std::vector<career::saves::SlotRead> career_listed_slots();
// Saves that reached the save device: FileWrite calls the Steam proxy served, or on the EA copy the profile saves
// written in place (save_sandbox_logic.hpp SaveSettle). save_sandbox_writes_what() names them for a log line.
uint32_t save_sandbox_writes();
const char *save_sandbox_writes_what();
// The test run `swofty test` started the game for (SWOFTY_TEST_RUN, SWOFTY_TEST_TOKEN and run.json, read
// once by save_sandbox.cpp, which ends the game when they disagree); null outside a test run.
struct TestRun {
    std::wstring dir;
    std::string id, token;
    bool sandbox = false;
    int agent_v = 0;
    std::vector<std::string> dlls;
};
const TestRun *test_run();
// run.json still holds the token: false once `swofty test` has retired the run.
bool test_run_live();
// W4 career snapshots (native/src/core/career/snapshots/runtime.cpp): started once the save splice settles.
void snapshots_start(bool splice_live);
// career::report_season from caller (an addon id): SWOFTY_ASSET_OK, _LATE, _INVALID or SWOFTY_REFUSED.
int snapshots_report_season(const std::string &caller, int year, int season_index);
// How the loaded career's years run, from the addon that owns its data group (SwoftyCareerOps set_career_clock).
int snapshots_set_career_clock(const std::string &caller, int start_year, bool single_season);
// The loaded career's id as the career snapshots know it (empty with none loaded); safe from any thread.
std::string snapshots_career_now();
// A data-only career's season start: sets the drivers' ratings from the career.driver_ratings records of the season of
// data_group and year (career/ops/career_ops.cpp). SWOFTY_ASSET_OK, _LATE off the flow thread, _INVALID when a driver was refused.
int career_apply_data_ratings(const std::string &data_group, int year);

// Dropped scores (standings_drop.cpp): while the loaded career is filed under data_group, the drivers' championship counts
// each driver's best N results; 0 counts every result.
int standings_drop_set(const std::string &data_group, uint32_t best);
void standings_rules_setup();
void season_names_setup();
// Every flow frame, one load while no rebuild is owed: has the game rebuild a career's standings once when it built them
// before the season's points were in. True when it did. standings_recount_unloaded allows the next career its own.
bool standings_recount_frame();
void standings_recount_unloaded();
// The addon that registered the career content of data_group (and its save container name), or empty.
std::string career_content_owner(const std::string &data_group, std::string *save_name = nullptr);
struct MyTeamContent {
    std::string id, data_group, mode, owner;
};
std::vector<MyTeamContent> career_content_my_team();
// The save slot a career load selects (site_Game_SaveSlot_Selected), the career id committed when the
// career tracker sees the career loaded (<mode>:<slot guid>, else the tracker's key), and that id for a
// tracker key.
void snapshots_slot_selected(uintptr_t manager, uint64_t slot_id, uint64_t slot_guid);
// room: the room's online career (online_career_logic.hpp), keyed by its shared id in place of its save slot, or by a
// provisional online id while shared is empty; snapshots_career_rekey moves that one, or an online career loaded under
// its save slot id before the game was in the room, to the shared id.
std::string snapshots_career_loaded(const char *key, unsigned mode, bool room = false, const std::string &shared = {});
void snapshots_career_rekey(const std::string &shared);
// The next career.loaded is a career new to this game (a room's new career): career.created follows it.
void snapshots_career_new();
std::string snapshots_career_id(const char *key);
// A tracker key a career went by before the tracker settled on its current one: what the career's snapshots, clock and
// save index hold under it moves to the current id.
void snapshots_career_alias(const std::string &from, const std::string &to);
// Online careers (career/online_career.cpp, online_career_logic.hpp). online_career_name is where a room career's
// shared id comes in, from the session plugin (which also opens and leaves a room with it) or from online_career_slot,
// which the game's online career manager calls in a career room when it moves its career to the save slot of
// career_id. load, hub and take decide a career.loaded edge, a held load's Team HQ and a held load that became due;
// unloaded is true when the unloaded career's load was held. online_career_terms takes the room's code and addon set
// (online_career_logic.hpp Terms); online_career_room_set copies that set while this game is in a room that has one.
void online_career_setup();
bool online_career_name(const std::string &shared, int role, const char *source, std::string &why);
void online_career_slot(uint64_t career_id);
career::online::Load online_career_load();
career::online::Load online_career_hub();
career::online::Load online_career_take();
bool online_career_held();
bool online_career_unloaded();
bool online_career_now();
void online_career_restore(const std::string &career, const std::string &shared);
bool online_career_may_write(const std::string &career, const char *addon);
bool online_career_terms(const std::string &json, std::string &why);
bool online_career_in_room();
bool online_career_guest(); // in a room, and not known to be its host
bool online_career_room_set(std::set<std::string> &out);
void myteam_vehicle_heal_entrants(const myteam_heal::Load &load);
bool myteam_keep_forced(const std::string &label);
bool myteam_keep_substitute(SwoftyContext *c, uint32_t stat, const std::string &label, bool skips, const char *&why);
void watchdog_flow(uint32_t hash, uint32_t to, const char *name);
// A flow state changed (career.cpp): the crash handler takes the game's root state exiting as its quit (crash.cpp).
void crash_flow(uint32_t hash, uint32_t to);
void watchdog_load(const char *why);
void watchdog_screen(const char *name);
void hub_calendar_flow(uint32_t hash, uint32_t to);
void hub_calendar_team_hq();
// career.contract.decide answered with `link`: the player's contract and the decision in the log.
void hub_calendar_contract_decided(uint32_t link);
void hub_calendar_tick();
// The career day from the game's clock; false without a career or when it does not read.
bool hub_calendar_day(unsigned &day);
// The stopped time advance log (time_advance.cpp): the flow and screen feeds, and the frame's look.
void time_advance_flow(uint32_t to, const char *name);
void time_advance_screen(const char *name);
void time_advance_tick();
void hub_calendar_load_loop();
std::string hub_calendar_now();
std::string standings_place();
void weekend_exit_flow(uint32_t to, const char *name);
void session_load_without_weekend(const std::string &mode);
void hub_calendar_added(void *calendar, const void *activity, uint32_t day);
void load_stall_flow(uint32_t hash, uint32_t to, const char *name);
// The race finish and start stall lines (finish_stall.cpp): whether the flag is out, every flow change with its state
// object, and a poll from the load-stall watchdog.
void finish_stall_flag(bool out);
void finish_stall_flow(uint32_t hash, uint32_t to, const char *name, uintptr_t object);
void finish_stall_poll(bool loading);
void session_job_probe_flow(uint32_t to, const char *name);
// The tyre effect list guard (tyre_vfx_guard.cpp), run from the entry probe's hook. tyre_vfx_entry gives the address to
// continue at when the call is to be skipped, else 0.
bool tyre_vfx_wanted();
void tyre_vfx_placed(const char *failure);
uintptr_t tyre_vfx_entry(uint32_t vehicle, uint32_t wheel, uint64_t visual, uint64_t stack);
void load_stall_screen(const char *name);
// The game's window was just asked to close, or the process is exiting. A wait that ends then did not get through.
bool game_closing();
// The flows out of None and the newest screen, as a load-stall report gives them; "not recorded" while the watch is off.
void load_stall_describe(char *out, size_t cap);
// A UI screen opened (ui.cpp), named in the blank UI element log (blank_element_guard.cpp).
void blank_element_screen(const char *name);
void load_stall_signal(uint32_t trigger, uint64_t detail_ms);
void load_stall_game_line(const char *line);
void load_stall_setup();
// The session loader entry probes behind the load-stall report's session loader section (session_loader.cpp).
void session_loader_setup();
// Logs the session loader's world tasks, one line each, at every StateUnloadSession Entering (session_loader.cpp).
void session_loader_flow(uint32_t to, const char *name);
// Hooks the render model part pool's allocator and logs how full the pool is at session load and 5 s after the session
// is ready (part_pool.cpp).
void part_pool_setup();
// The bytes allocated of the game heap `name` and its size, read from the heap object; the object is asked of the
// heap registry until it exists and kept while it still reads as that heap. One name only (part_pool.cpp).
bool named_heap_usage(const char *name, uint64_t &allocated, uint64_t &size);
// A room lobby's flipping scenario and ACTOR_MISC_POOL's level, logged (lobby_loop.cpp).
void lobby_loop_setup();
bool lobby_loop_on();
void lobby_scenario_set(uint8_t scenario, int role);
void lobby_loop_tick();
// The pit probe diagnostics switch, SWOFTY_PIT_PROBE (diagnostics/pit_probe.cpp).
void pit_probe_setup();
void field_census_setup();
void capacity_setup();
// Places the hooks the pit lane capacity plans need, ahead of the plans (capacity/pit_lane.cpp).
void pit_lane_capacity_setup();
// SWOFTY_PIT_STREAM_TRACE=1: trace-only hooks on the pit lane replay recordable pair (capacity/pit_stream_trace.cpp).
void pit_stream_trace_setup();
void part_pool_flow(uint32_t to, const char *name);
// Logs, as a session ends, how many too distant reflections the reflection delay guard muted in it.
void reflect_delay_flow(uint32_t to, const char *name);
// Logs when the game began to do without a refused spare block of graphics memory, and when it got one again. Only the
// load-stall thread calls this.
void spare_heap_poll();
// Lets the UI root children guard log again as a session loads.
void ui_root_children_flow(uint32_t to, const char *name);
// Forgets the session's parsed barrier components as a session unloads or loads, and the material pair overrides as
// it unloads; logs the parsed barrier components as a session starts and its barrier activity as it ends
// (hooks/physics_ops.cpp).
void physics_ops_flow(uint32_t to, const char *name);
// Logs the barrier components woken since the last tick, the first few of a session (hooks/physics_ops.cpp).
void physics_ops_tick();
// Finds the route record behind the load-stall report's front end boot route section (boot_route.cpp).
void boot_route_setup();
// The load-stall report's Team HQ scene section and the career states' long Entering lines (team_hq.cpp).
void team_hq_setup();
// Says whether this build has the ring wait the load-stall report's thread samples print (stall_report.cpp).
void stall_ring_setup();
void team_hq_flow(uint32_t hash, uint32_t to, const char *name, uint64_t state);
void team_hq_poll();
size_t team_hq_report(char *out, size_t cap);
// The asset group sets cutscenes still wait for, with their age (cutscene_wait.cpp).
size_t cutscene_sets_report(char *out, size_t cap);
// A game log line, kept where it names an asset group not found. Any thread.
void team_hq_game_line(const char *line);
// The load-stall watchdog's thread only: a front end scene change pending too long (scene_change_logic.hpp). due logs
// the line when one gets through, and says why a report is due, which of how many; taken spends it once written.
bool scene_change_due(bool in_session, char *why, size_t cap, int &index, int &max);
void scene_change_taken();
// Whether the front end's scene change is pending, and the game's name table behind the decal service's "body" lookup
// (0 where not found), for the decal material guard (team_hq.cpp).
bool front_end_switch_pending();
uint64_t decal_body_names();
// The game log's last decal and vehicle state changes, for the crash report.
size_t decal_steps_text(char *out, size_t cap);
// Finds the resource module behind the load-stall report's asset loader section (asset_loader.cpp).
void asset_loader_setup();
void tyre_models_tick();
void tyre_models_drop();
void garage_placement_reset();
bool garage_placement_listening();
bool save_heap_raised(uint64_t &bytes);
std::string track_select_time_trial();
// The track code of the track record the game last looked up (the track select's selected track), or empty.
std::string track_select_looked_up();
uint8_t *team_record_of(uint16_t stat);
void team_record_inserted(std::function<void(uint16_t, uint8_t *)> fn);
void quali_tyres_box(uint8_t mask, const std::string &line);
void hud_setup();
void hud_arm();
void hud_hook_window(HWND wnd);
void focus_setup();
void hud_fatal();
void grade_setup();
void srv_clamp_setup();
void rtas_guard_setup();
void removal_trace_setup();
void postfx_setup();
size_t core_locks_report(char *out, size_t cap);
void telemetry_setup();
void telemetry_tick();
void telemetry_session_enter();
void telemetry_session_end();
// Logs what the physics non-finite repair did in the session that ended (guards/engine/phys_nonfinite_guard.cpp).
void phys_nonfinite_session_end();
bool telemetry_wants_udp();
void telemetry_udp(const uint8_t *buf, size_t len);
struct LiveEvent {
    const char *name;
    int64_t a, b;
};
void live_setup();
bool live_on();
void live_tick(double now);
// Speech events (core/audio/speech.cpp): whether the core fires speech.line and its follow-ups, and the flow tick.
bool speech_live();
void speech_tick();
// Whether the game's own team radio (the player's engineer or driver reply) has a line on the air (speech.cpp), and the
// radio module (audio/radio.cpp): whether it fires radio.line and its follow-ups, and the flow tick.
bool speech_radio_active();
// Std radio through the game's own engineer (speech.cpp): asks the speech queue for a carrier line and hands Wwise the
// samples in place of its file, with the text as its subtitle; false when the game's pipeline cannot take it. Stop marks
// the radio line's carrier stopped, and ends hands over the radio lines whose carrier ended (true) or never played.
bool speech_carry(uint32_t radio, const int16_t *samples, size_t count, uint32_t rate, uint16_t channels,
                  const std::string &text);
void speech_carry_stop(uint32_t radio);
void speech_carry_ends(std::vector<std::pair<uint32_t, bool>> &out);
// A std radio line's text in the game's subtitle box (SWOFTY_SUBTITLE_SHOW=1): shown for ms as the engineer's or the
// driver's, hidden by speech_subtitle_end. False when the subtitles view model is not found.
bool speech_subtitle(uint32_t radio, const std::string &text, uint32_t ms, bool driver);
void speech_subtitle_end(uint32_t radio);
bool radio_live();
void radio_tick();
// Voice commands (core/audio/voice.cpp): whether the core fires voice.listen and voice.command, and the flow tick.
bool voice_live();
void voice_tick();
// The full path of a file of the addon `id`'s own folder (a relative path), and its size; empty when there is none.
std::wstring storage_file(const std::string &id, const std::string &path, uint64_t *size);
bool live_memory_verified();
bool live_collision_needs_udp();
bool live_events_from_memory();
bool live_bus_armed();
uint32_t live_fill_feed(SwoftyTelemetryFeed &f);
bool live_verify();
const SwoftyTelemetryFeed &live_memory_view();
std::vector<LiveEvent> live_take_events();
// The live state's UDP source (core/live/live_udp.hpp): one packet from the sendto hook, any thread.
void live_udp(const uint8_t *buf, size_t len);
void placed_record_setup();
void placed_record_crash_text(char *out, size_t cap);
// The session host (services/session_host.cpp): the core's reports to the session plugin's listeners. Each does
// nothing while no plugin listens; session_host_message answers true when the plugin took the message, and
// session_host_cover_signal -1 (failed) when nothing answers for the cover.
void session_host_ready();
// The tile list entries the core takes out (home_tiles.cpp).
void local_tiles_setup();
void session_host_flow(uint32_t hash, uint32_t to);
void session_host_screen(const char *name);
bool session_host_message(const char *id, void *reply, void *ctx);
void session_host_home(void *vm);
void session_host_exit();
int session_host_cover_signal();
// The season document names a track this game has no record of, at the championship's event `event`. True when the
// session plugin answers that it ends the join.
bool session_host_track_missing(uint32_t track, uint32_t event);
// The session plugin's restore of an online career's addon data before its career.loaded; false with no listener.
bool session_host_career_restore(const char *career, const char *shared_id);
void net_trace_setup();
// Before the process ends: waits up to half a second for the socket trace's waiting lines to be written.
void net_trace_flush();
void udp_ids_setup();
// Notes an added track's statId for the Swofty Track telemetry packet (udp_ids.cpp).
void udp_track(int64_t stat_id, const std::string &addon, const std::string &code);
// The test agent (native/src/core/testing/agent/agent.cpp): armed only by `swofty test`'s run token.
void testagent_setup();
void direct_start_setup();
void direct_start_tick();
void direct_start_profile_loaded(bool ok);
void direct_start_profile_read();
// The external target's setup (the session host registers a plugin's): polled on the flow thread after the profile has
// loaded, while StateFTUE is held, until it answers done or failed.
using DirectStartSetup = runtime::direct_start::Setup (*)(std::string &why);
void direct_start_register_room(DirectStartSetup setup);
// The Time Trial target's setup (a session request with "mode": "time_trial"; direct_start_tt.cpp registers it):
// polled the same way, with the request's text from direct_start_request_text().
void direct_start_register_time_trial(DirectStartSetup setup);
// Every screen the UI opens while a direct start is armed (ui.cpp's open hook), for the Time Trial's own steps.
void direct_start_register_time_trial_screen(void (*screen)(const char *name));
// The flow graph's root state (StateApp) once the flow has updated it, or null.
void *direct_start_flow_root();
// A listener on the flow machine's link site: it is called for every state whose update just returned, with the link the state returned
// (0 = stay), and may replace it. One listener; the hook is installed on the first call. False when the site did not resolve.
using FlowLinkListener = void (*)(uint8_t *state, uint32_t *link);
bool flow_link_listen(FlowLinkListener listener);
// Despawns the front end's main scene (the menu backdrop) once; a direct start never runs StateFrontend's exit.
void direct_start_despawn_frontend_scene(const char *when);
std::string direct_start_request_text();
// What a direct start holds the first-run state before the main menu for, or null when it doesn't. Takes no lock.
const char *direct_start_hold();
// For the cover: 0 while a session target is on its way, 1 once its session is on screen, -1 when it failed.
int direct_start_cover_signal();
// A UI screen opened (ui.cpp): the session's own screen takes the cover off.
void direct_start_screen(const char *name);
uintptr_t direct_start_set_mode();
// What the direct start knows on the flow thread from the profile load on: the game manager and [game manager+0xc0],
// an object with the shape of a game modes context. A scan of all 104 Game_Game_SetCurrentGameMode call sites found no
// caller passing [[0x14604c2c8]+0xc0].
struct DirectStartContext {
    void *game_manager = nullptr, *game_modes = nullptr;
};
DirectStartContext direct_start_context();
std::string code_where(uintptr_t a);
void testagent_tick();
void testagent_fired(const std::string &id, bool hot);
void testagent_screen(const char *name);
void testagent_flow(const std::string &name, uint32_t to);
void testagent_home_vm(void *vm);
void testagent_route_ran(const std::string &name);
bool frame_capture_request(const std::wstring &path);
int frame_capture_poll(std::string *why);
int group_add(const json::Value &entry);
int group_extend(const std::string &group, const std::string &erp);
// A stock group that lists `erp` (size bytes) first only while `box` is the session's box (content.box_assets kind scene).
int group_extend_box(const std::string &group, const std::string &erp, uint64_t size, const std::string &box);
// Switches the groups of group_extend_box to the box's ERP lists, or to their stock lists for any other box ("" = none).
void box_groups_select(const std::string &box);
// Video redirects per box (content.package videos, boxes/box_grid.cpp): the session's box ("" = none) whose redirects
// Ne_VideoPlayer_OpenFile applies.
void box_videos_select(const std::string &box);
void own_item(uint32_t key, const std::string &addon, const std::string &what);
int db_add(const json::Value &entry);
void db_older_edits(const std::function<void(uint64_t key, int tag, const std::string &text)> &fn);
int lang_add(const json::Value &entry);
int file_add(const json::Value &entry);
std::string file_route_prefix();
// A fallback must yield to existing routes, addon overlays and files already opened by the game.
bool file_route(const std::string &game_path, const std::string *target, const std::string &source, std::string &why,
                bool only_if_free = false);
bool file_route_target(const std::string &game_path, std::string &target);

}
