#pragma once
#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include "../common/track_guard.h"
#include "season_rollover.h"
#include "capabilities.hpp"
#include "career.hpp"
#include "frame_limit.hpp"
#include "grid.hpp"
#include "gui.hpp"
#include "humans.hpp"
#include "load.hpp"
#include "looks.hpp"
#include "looks_guard.hpp"
#include "render_check.hpp"
#include "race_rules.hpp"
#include "orders.hpp"
#include "platform.hpp"
#include "events.hpp"
#include "feedback.hpp"
#include "knowledge.hpp"
#include "laps.hpp"
#include "practice.hpp"
#include "race.hpp"
#include "recording.hpp"
#include "replay.hpp"
#include "restart.hpp"
#include "track_fallback.hpp"
#include "sites.hpp"
#include "state.hpp"
#include "guard.hpp"
#include "status.hpp"
#include "stints.hpp"
#include "weather.hpp"

// The core's side of the running game: it puts in the hooks of every capability that is ok (a hook that does not go
// in turns off the capabilities that need it, and only those), answers the hooks' callbacks, and runs the capability
// methods over the rows and the platform. Every game call runs on the game thread through the queue, drained from
// the UGameEngine::Tick hook.
namespace f1m {

// The game's own objective generator and what it is called with.
struct BoardObjective {
    uintptr_t make = 0, dbm = 0;
    int64_t season = 0, team = 0;
    uint8_t flag = 0;
};

class Live {
public:
    using Done = std::function<void(const Status &status, std::string result)>;
    using Emit = std::function<void(std::string_view event, const std::string &json)>;

    // Puts in the hooks for the capabilities `table` has ok, on `platform` (nullptr on a host with no game: every
    // such capability is then unavailable: hooks). Turns off what a failed hook needs, and the queue goes on with the
    // engine tick. `log` gets a line per hook.
    void start(Platform *platform, const std::map<std::string, RowResult> &rows, CapabilityTable &table, Emit emit,
               const std::function<void(const std::string &)> &log, std::string build = {});

    // Rows that did not resolve at start and have since (core.cpp's retry): puts in the hooks the capabilities that came
    // on need, once, and turns the queue on with the engine tick. The table is the one given to start.
    void rows_resolved(const std::map<std::string, RowResult> &rows);
    // The table took a capability into use: its hooks go in. Any thread.
    void capabilities_changed();

    // Hook callbacks, on the game thread.
    void on_engine_tick(float delta = 0);
    void on_race_tick(uintptr_t sim);
    // The time the game's tick of the race gets, before it runs.
    float race_delta(uintptr_t sim, float delta);
    // Whether the game's step of the sim runs (not while it shows a host's race: that second is written instead).
    bool on_sim_step(uintptr_t sim);
    // The game refreshed this car's FCarData from the sim's recording.
    void on_car_updated(uintptr_t actor);
    // The controller byte for a car the sim sets up: the core's choice when it has one, else the game's.
    uint8_t on_controller_for(uint8_t car, bool is_player_team, uint8_t game_value);
    // The tyre set a car starts the session on that the game builds: the one another player's car_setup gave it, else
    // the game's.
    uint8_t on_start_tyre(uint8_t car, uint8_t game_value);
    // Whether a car keeps the set-up it has as a practice starts. The game gives every car but its own player's one its AI
    // picks, which another player's game knows nothing of.
    bool keeps_setup(uint8_t car);
    // Whether the game notes on its player's pit card that a car was sent out. It takes any car but his first for his
    // second, so another player's car sent out would leave his second one without its "Send out".
    bool shows_release(uint8_t car);
    bool on_time_scale_push(uint8_t layer, bool on, float scale);
    // The game hands the event at `event` on to its messages.
    void on_race_event(uintptr_t event);
    // `use` gets what happened in the host's race, each event once and in its second, on the game thread of a guest.
    void on_host_event(std::function<void(const events::Event &)> use);
    // Whether a guest's game makes its messages of it: on, unless a connection turned it off and is still there.
    Status messages(bool on, uint64_t conn = 0);
    // Whether there may be any at all, whatever a room says.
    void allow_messages(bool may) { messages_allowed_ = may; }
    void allow_render_check(bool may) { render_check_allowed_ = may; }
    bool render_check_allowed() const { return render_check_allowed_; }
    // Around the game's pick of the first practice's drivers for one team (practice.hpp); `cars` are its two.
    practice::Held practice_begin(uintptr_t manager, uint8_t team);
    void practice_end(const practice::Held &held, uintptr_t manager, uintptr_t car1, uintptr_t car2);
    // Before the game puts the car of the start entry at `entry` on the grid (grid.hpp): with the first of them the grid is
    // logged, and a race's broken one mended in a game that was shown sessions of the room's host. Not the game thread.
    void on_grid_place(uintptr_t sim, uintptr_t entry);
    void on_registrar(uintptr_t handlers);
    // Whether the game's AdvanceToNextEvent handler runs (not while held: the press is reported instead).
    bool on_advance_pressed(uintptr_t view);
    // Right before the game's AI runs its day: takes the teams players run off `manager`'s (the UAITeamsManager the game
    // passes in) AI team list, and puts back the ones taken off before that no player runs any more.
    void on_day_begin(int32_t day, uintptr_t manager);
    void on_day_end(int32_t day);
    void on_can_advance_day(bool can, uintptr_t dbm = 0);
    // Whether the game's AdvanceDays runs. While held, a season step (the new-season screen's day, the team change's
    // skip to pre-season) is kept, reported as a Continue press, and run by the next advance or the release.
    bool on_advance_days(uintptr_t gem, int32_t days, uint8_t mode);
    // career.advance_lock: CanAdvanceDay answered false to the day body (`caller` is its return address). When the day
    // is one a sponsor engagement period starts and the player team has no row in the engagement lock table, writes the
    // row through the game's own writer and asks again through `again`; answers what the game's check says in the end.
    bool on_can_advance_refused(uintptr_t dbm, uintptr_t caller, const std::function<bool()> &again);
    uint32_t advance_lock_inserts() const { return lock_inserts_.load(); }
    // race.gate: the weekend stage proceed. Holds the pre-session stage (inner step 2, PreStageUI) while armed; any other
    // proceed runs. Answers whether the game's proceed runs now.
    bool on_stage_proceed(uintptr_t weekend);
    // The game's own proceed, called once for a released hold (set by the hook install).
    void set_stage_replay(std::function<void(uintptr_t)> replay);
    // Whether the game's AI team list filter sees this team (a human team never reaches it, so it stays off the list).
    bool on_ai_team_filter(int64_t team);
    // The track id the AI strategist's setup sees for the sim's `id`: the slot's base track for an own-id slot, else 0.
    uint8_t on_ai_setup_track(uint8_t id);
    // career.guard: the team row getter found no row for `team` (`row` is the caller's storage for it) / found one.
    void on_team_row_missing(uintptr_t row, int64_t team);
    void on_team_row_found(uintptr_t row);
    // Whether GetTeamData skips building its FTeamData from `row`, which the getter found no team for.
    bool on_team_data_build(uintptr_t row);
    const TeamGuard &team_guard() const { return team_guard_; }
    // track.guard: the circuit-info builder's load found no TrackDataMap entry and the guard gave it a stand-in. May run
    // on any thread, inside the exception handler.
    void on_track_guard(uintptr_t site);
    void on_shot_guard(uintptr_t site);
    void on_track_learn(uintptr_t rva);
    void on_track_loop(uintptr_t rva, const uint8_t *code, const SwoftyF1mGuardRegs &regs, uint64_t fault);
    uint32_t track_learned() const { return learned_.load(); }
    void on_track_entry_miss(uint8_t track);
    uint32_t track_entry_misses() const { return entry_misses_.load(); }
    // track.fallback: a sim track data getter answered `miss` for the sim `sim`'s track; the entry to answer instead (the
    // Hungaroring's), or `miss` again. May run on any thread.
    uintptr_t on_track_getter_miss(TrackGetter getter, uintptr_t sim, uintptr_t miss);
    const TrackFallback &track_fallback() const { return fallback_; }
    void on_sql_guard(uintptr_t site);
    // string.guard: the string variant constructor got a source of `num` characters it cannot copy and an empty variant
    // was built instead. May run on any thread.
    // `callers` is what swofty_f1m_string_caller built, wanted for the refusals that are logged.
    void on_string_guard(int32_t num, const char *callers = "");
    bool string_callers_wanted() const;
    uint32_t string_guard_repairs() const { return string_repairs_.load(); }
    // career.season_rollover: the pre-season start built the game's settings at `settings`, for the career behind `dbm`.
    // True once the first season was set aside: the career's season is before 2024.
    bool on_preseason_settings(uintptr_t dbm, uintptr_t settings);
    // The flag the pre-season start gives the sponsor reset for `dbm`: `flag`, unless `run` says it must be cleared.
    bool on_preseason_sponsors(const Preseason &run, uintptr_t dbm, bool flag);
    // career.board_objectives: one team's turn in a board objective generator of the pre-season start, `closure` and
    // `team_row` being what the game gave it. True when the game would leave team 32 out and `run` says it must not: then
    // `out` is the call that makes its objective.
    bool on_board_objective(const Preseason &run, uintptr_t closure, uintptr_t team_row, bool season_objective,
                            BoardObjective &out);
    uint32_t sql_guard_repairs() const { return sql_repairs_.load(); }
    void on_heap_guard(uintptr_t site, int kind);
    uint32_t heap_guard_repairs() const { return heap_repairs_.load(); }
    uint32_t track_guard_repairs() const { return guard_repairs_.load(); }
    uint32_t shot_guard_repairs() const { return shot_repairs_.load(); }
    // career.looks: CarActor_Setup's load of the car data asset, `path` the actor's own CarDataAssetObject. The path to
    // load first (0 for the actor's own), then whether what it gave back may be used (false: the stock path is loaded).
    uintptr_t on_car_da_path(uintptr_t path);
    bool on_car_da_loaded(uintptr_t path, uintptr_t obj);
    // career.looks: CarActor_Setup of `actor` returned.
    void on_car_setup_pre(uintptr_t actor);
    void on_car_setup(uintptr_t actor);
    void set_track_bases(std::vector<std::pair<int64_t, int64_t>> bases);

    // game.state: a fresh read on the game thread, with the day; and the engine tick's last read, from any thread.
    Status game_state(Done done);
    std::string last_state();

    // race.read
    Status frame(std::string *json);
    // race.control
    // The map holds until the bridge connection `conn` (0: none) that gave it closes, or another career is loaded; the
    // cars are the game's again then. While there is one a room wants this game's seconds, and only then are they
    // recorded.
    Status set_controllers(std::string_view json, std::string *result, uint64_t conn = 0);
    Status command(int32_t car, std::string_view name, std::string_view args, Done done, uint64_t conn = 0);
    // The page's player set a car's fuel for the start: for the log, next to what the game then holds.
    void fuel_asked(int32_t car, double kg, std::optional<double> laps);
    // After the player changed something on a car's set-up screen or its race plan: the car_setup args that say all of it,
    // or nothing while a session runs, where only the screen's confirm (`submit`) changes the car.
    Status setup_changed(int32_t car, bool submit, std::function<void(std::string)> done);
    // The layers stop pausing until another list, or until the connection that gave them closes.
    Status no_pause_layers(std::string_view json, uint64_t conn = 0);
    Status practice_drivers(std::string_view json, uint64_t conn = 0);
    // race.control line_up: before the first practice starts it puts the drivers into their cars; after that it changes
    // nothing. Answers {"cars": [[car, driver id], ...]}, who sits in every car then.
    Status line_up(std::string_view json, Done done);
    // The order car_driver: one car's driver, only before the first practice starts.
    Status car_driver(int32_t car, std::string_view args, Done done);
    // The car_driver order the player's own pick for seat 1 or 2 is, as its page reports it: its car and args, or -1.
    Status driver_picked(std::string_view args, std::function<void(int32_t, std::string)> done);
    // race.puppet keep_near {"on"}: off, a guest that falls behind jumps late and never hurries to where the host's session stands,
    // until the connection that turned it off is gone.
    Status keep_near(bool on, uint64_t conn = 0);
    bool keeps_near() const { return puppet_.keeps_near(); }
    // race.puppet knowledge: off, a host's frames carry no practice knowledge and a guest's game takes none (knowledge.hpp).
    // On again with the end of the connection that turned it off.
    Status knowledge(bool on, uint64_t conn = 0);
    // race.puppet feedback: the same for what the drivers say of the cars' set-ups (feedback.hpp), which goes with it too.
    Status feedback(bool on, uint64_t conn = 0);
    // race.puppet host_state {"on"}: off, a guest's session keeps its own state, until the connection that turned it off is
    // gone.
    Status host_state(bool on, uint64_t conn = 0);
    // race.puppet hold_start {"on"}: this game's own race stands before its lights until the host's runs, it is told to go
    // on, the connection is gone or HOLD_START_MS are over. Told again while it is at its lights, it stands again.
    // The end of race.puppet and a begin from another connection turn it off. {"renews": true}: it also ends HOLD_RENEW_MS
    // after it was last told, for a launcher that hangs; the answer is {renewed_within_ms}.
    Status hold_start(bool on, uint64_t conn = 0, bool renews = false);
    // race.puppet weather {"on"}: off leaves the weather on a guest's page as its session began, until the connection that
    // turned it off is gone.
    Status weather(bool on, uint64_t conn = 0);
    // race.puppet tyres {"on"}: off gives a guest's cars no compounds of the host's any more, until the connection that turned
    // it off is gone.
    Status tyres(bool on, uint64_t conn = 0);
    // race.puppet stints {"on"}: off sends no car's stints and draws none on a guest's tyre history, until the connection
    // that turned it off is gone.
    Status stints(bool on, uint64_t conn = 0);
    // race.puppet restart_camera {"on"}: a guest takes the camera view of a restart after a red flag (restart.hpp). Off
    // unless a connection turned it on and is still there.
    Status restart_camera(bool on, uint64_t conn = 0);
    // race.control session_setup: the host's game can set up this player's cars during a session, so a confirm goes to it.
    // Off, or once the connection that said so is closed, it stays in this game.
    Status session_setup(bool on, uint64_t conn = 0);
    // race.control practice_setups: off, the game's AI sets up another player's cars for a practice, as it does alone,
    // until it is on again or the connection is gone.
    Status practice_setups(bool on, uint64_t conn = 0);
    // race.control setup_answer: whether the host's game took the set-up `args` this game's player confirmed in a session.
    Status setup_answer(int32_t car, bool taken, std::string_view args, Done done);
    // race.puppet laps: the same for a race's finished laps and stops (laps.hpp).
    Status share_laps(bool on, uint64_t conn = 0);
    // The part of them a guest's save would keep: the stints and the stop counts (laps.hpp). Off, as nothing asks for it.
    void allow_saved_laps(bool on) { saved_laps_ = on; }
    // race.control gate_arm / gate_release: arm or disarm the pre-session hold; release replays a held proceed once
    // (disarm also releases). Answers {armed, held}.
    Status gate_arm(bool armed, Done done);
    Status gate_release(bool disarm, std::string_view why, Done done);
    // race.control gate_state: {armed, held, passed (proceeds that ran untouched while armed), hooked}.
    Status gate_state(Done done);
    // race.puppet begin and end, from the bridge connection `conn` (0: none). A game that shows the host's race already
    // does not go back to its own: after an end it stands still until its session is left. begin {"frees": true}: whoever
    // begins it ends it when nothing comes from the host any more. Only then does a guest's own race stand with the host's.
    Status puppet(bool on, uint64_t conn = 0, bool frees = false);
    // A bridge connection closed: a puppet it began is ended, its controller map is dropped, and what it held of Continue
    // goes on for GONE_MS, for a launcher that starts again.
    void closed(uint64_t conn);
    static constexpr int64_t GONE_MS = 60000;
    // For the tests.
    void set_gone_after(int64_t ms) { gone_ms_ = ms; }
    void set_doubt_for(int64_t ms) { doubt_ms_ = ms; }
    // race.puppet stand {"clock": seconds | null, "paused": bool}: the host's session clock while its session stands, for a game that shows
    // it, which plays up to there and stops with the player's own pause on; null goes on. From the first call on until the
    // puppet's end nothing else pauses this game's session.
    Status puppet_stand(std::string_view json, Done done);
    // race.puppet replay {"type", "car", "other", "second"}: this game plays the
    // clip it has of that, as its own banner would. Its end is the game's own.
    Status replay_play(std::string_view json, Done done);
    // race.puppet replay_stop: ends the one on screen.
    Status replay_stop(Done done);
    // race.puppet replays {"on"}: off keeps the host's race out of a guest's list
    // of replays, until the connection that turned it off is gone.
    Status replays(bool on, uint64_t conn);
    bool shares_replays() const;
    // Gives this game's list of replays what happened in the host's race.
    void list_replay(const events::Event &e);
    // race.puppet feed: {state, why, on, attached, second, host_state, ms_since_second, quiet, left}, which also goes out
    // as race.puppet_feed when state, why, quiet or left changes. left: the room is gone and this session stands still.
    Status puppet_feed(Done done);
    // race.puppet finish: the host's result ends this game's session; race.puppet_feed says whether it did.
    Status puppet_finish(std::string_view json, Done done);
    // race.puppet incidents: off sets every incident response of the local race control to None (kept to put back);
    // on, or the puppet's end, puts back the rows that still read. Answers {rows} on the game thread.
    Status incidents(bool on, Done done);
    // race.read debug_read {what: "sim" | "car", car, offset, len}: bytes of the sim object or one car block, inside
    // that object only (the box-only mapping read; gated by race.read.debug in shipped builds).
    Status debug_read(std::string_view json, std::string *result);
    // race.read session_start: where the race weekend stands on its way into a session (state.hpp session_start_json).
    Status session_start(std::string *json);
    // race.puppet apply: the host's frame, whose recorded seconds the sim's step writes in place of its own; answers
    // {cars, seconds (new ones taken), buffered, second (the last written), attached (whether this game shows them)}.
    Status apply(std::string frame, Done done, uint64_t conn = 0);
    // race.puppet incidents rows: the local race control's response rows (read), and the host's written onto them.
    Status incident_rows_json(std::string *json);
    Status incident_rows_apply(std::string json, Done done);
    bool puppeted() const { return puppet_.on() || puppet_.attached(); }
    // Whether the player's answer to a team radio message is this game's alone: the host's game takes none for another
    // player's car, and what an answer opens is a panel of the guest's own page. Any thread.
    bool keeps_answers() const { return puppet_.on(); }
    // career.live; the export answers the image's bytes, raw.
    // `stage`, when given, is filled before the answer: whether the image carries the weekend's stage.
    // `by`: whose export it is, which that addon's import in place compares with.
    Status career_export(Done done, std::shared_ptr<ExportStage> stage = nullptr, std::string by = {});
    Status career_import(std::string bytes, int mode, Done done, ImportAs as = {}, uint64_t conn = 0);
    // career.import_file: the image as a save file in a std-owned slot, then the game's own load of it; answers
    // {name, slot} once the career is in. The reload mode of career_import is the same.
    Status import_file(std::string bytes, Done done, ImportAs as = {}, uint64_t conn = 0);
    // career.import_in_place, the mode in_place of career.live's import: a received career put in under the page the player is on, without a load, and the screens told
    // of the tables that differ. It waits while the page has something open (page_free), and `from` is whose day it is, for
    // the line that says so. Answers {tables, told, waited_ms, took_ms}. busy: nothing was changed; one reason is that the
    // career is not the last exported one any more, for the player went on with it: the caller exports it again first. Any other failure means
    // that the screens may be stale, and the caller loads the career instead.
    Status import_in_place(std::string bytes, Done done, ImportAs as, std::string from, uint64_t conn);
    // Whether the page shows a screen that may change under the player: one that only shows, with no dialog over it. From
    // any thread. A page that never says so is never free.
    void page_free(bool on, uint64_t conn = 0);
    // For the tests: how long the page has to be free, and how long an import in place waits for that.
    void set_free_wait(int64_t quiet_ms, int64_t limit_ms) { free_quiet_ms_ = quiet_ms, free_limit_ms_ = limit_ms; }
    // The game's Saved folder.
    // A received career's slot left there by a game that ended during its load is removed: Continue would open it.
    // Undoes what a game that ended during a received career's load left there, and says what it did ("" for nothing).
    std::string set_saved_dir(std::filesystem::path dir);
    // The page shows `id`, a screen's name ("hub" is the career's). From any thread.
    void page_screen(std::string_view id, uint64_t conn = 0);
    // For the tests: how long the screen has to stand still before a load, how long a load waits for the hub or the race on
    // it, and when it is given up because nothing ever stands still.
    void set_settle(int64_t quiet_ms, int64_t limit_ms, int64_t give_up_ms = GIVE_UP_MS, int64_t notice_ms = NOTICE_MS,
                    int64_t job_ms = JOB_LIMIT_MS)
    {
        quiet_ms_ = quiet_ms, settle_limit_ms_ = limit_ms, give_up_ms_ = give_up_ms;
        notice_ms_ = notice_ms, job_ms_ = job_ms;
    }
    // The game's own save to, and load of, a std-owned slot; each answers {name, slot} once the game finished.
    // `addon`: whose slot it is; empty for a multiplayer room's own.
    Status save_slot(std::string_view name, Done done, std::string addon = {});
    // For an addon the career that runs and an autosave of another one are backed up first (ImportAs::backup_for).
    Status load_slot(std::string_view name, Done done, uint64_t conn = 0, std::string addon = {});
    // Where the running career goes before an addon replaces it; the tests name the free space.
    void set_backups(std::filesystem::path dir, std::function<uint64_t(const std::filesystem::path &)> space = {});
    // The self-healing marker of career.looks (looks_guard.hpp); set before the first look call.
    void set_looks_guard(std::unique_ptr<LooksGuard> guard);
    // SWOFTY_F1M_LOOKS from the environment, handed to career.looks (Looks::set_env).
    void set_looks_env(std::string env) { looks_env_ = std::move(env); }
    // Whether a race starts another player's car with the fuel that player chose (SWOFTY_F1M_ROOM_START_FUEL).
    void write_start_fuel(bool on) { write_start_fuel_ = on; }
    // career.looks: on the game thread through the queue; the status is read there too.
    Status looks_apply(std::string json, Done done);
    Status looks_restore(Done done);
    // The season's limit of ERS units a car may use, for the game's grid penalty check: none while the rules hold ERS off.
    uint8_t on_ers_limit(uint8_t game_value);
    // The same for the game's warning before a session, which asks for each part's limit by its id in the regulations.
    int32_t on_warned_limit(uint8_t change, int32_t game_value);
    void stock_skipped_wear(bool on) { stock_skipped_wear_ = on; }
    Status rules_set(std::string json, Done done);
    Status rules_restore(Done done);
    Status rules_status(Done done);
    Status rules_probe(std::string json, Done done);
    Status looks_status(Done done);
    Status looks_probe(std::string json, Done done);
    // career.humans
    // They are the players' until other teams are named, also after `conn` closed for as long as the career it had runs.
    // {"teams": [...], "daily": false} leaves a list the game has built alone, as a room's way to turn on_day_begin off.
    Status set_human_teams(std::string_view json, std::string *result, uint64_t conn = 0);
    Status human_teams(std::string *json);
    // What the game's AI evaluated for the human teams (score entries per team); answers on the game thread.
    Status humans_audit(Done done);
    // Hands one decision ("contract", "parts", "vote", "sponsors", "budget", "spending") back to the AI for a human
    // team, once: {team, decision}; answers {team, decision, actions} on the game thread.
    Status humans_handback(std::string_view json, Done done);
    // career.flow.views: the GUI views the inbox and fanfare closes will use, read only.
    Status flow_views(Done done);
    // career.flow; advance_to answers {day, target, stopped_by} and advance {day, stopped_by} once the run stops.
    // Released by itself GONE_MS after the last connection that asked for it closed.
    Status flow_hold(std::string reason, uint64_t conn = 0);
    Status flow_release(uint64_t conn = 0);
    // `after_save`: busy, and no day starts, while the game saves, or has an autosave to start for no longer than
    // SAVE_START_MS. A launcher tries again for longer than that, so an autosave the game cannot start does not keep the days.
    static constexpr int64_t SAVE_START_MS = 3000;
    Status flow_advance_to(int64_t day, Done done, bool after_save = false);
    // Days as the player's Continue runs them, until the game stops by itself.
    Status flow_advance(Done done, bool after_save = false);

    // race.control frame_limit (frame_limit.hpp): `on` for FrameLimit::LEASE_MS from now or until `conn` closes, or off.
    Status frame_limit(bool on, uint64_t conn = 0);
    // What the hooks add their time to, for the line a minute in the log.
    Load &load() { return load_; }

    // The sim of the game mode that runs now, 0 without one: a pointer kept from an earlier tick may be of a level that is
    // gone.
    uintptr_t sim();

    // For the ue and mixin tables: the game's memory and calls (nullptr where there is no game), whether this is the thread
    // the queue runs on (false until the first engine tick), and the rows as this build has them.
    Platform *platform() const { return p_; }
    bool on_game_thread() const;
    std::optional<RowResult> found(std::string_view id) const;
    uintptr_t row(const char *id) const;
    // Every place a hook or guard of the core's own is, or may still go in while the game runs, and the row it is of.
    std::vector<std::pair<uintptr_t, std::string>> own_sites() const;

private:
    Looks *looks();
    bool resolved(const char *id) const;
    // Empty when the frame may carry each car's FCarData fields (race.read's method "fields"), else why not.
    std::string fields_missing() const;
    uintptr_t save_handler();
    // The same without a walk over the game's objects, for each tick: 0 when the game has none now.
    uintptr_t current_save_handler();
    bool session_running();
    uintptr_t event_manager();
    bool advancing(uintptr_t gem);
    void finish_advance(const char *why);

    Platform *p_ = nullptr;
    mutable std::mutex rows_m_;
    std::map<std::string, RowResult> rows_;
    const CapabilityTable *table_ = nullptr;
    CapabilityTable *table_mut_ = nullptr;
    std::set<Hook> attempted_;
    bool tick_hooked_ = false, gate_final_ = false;
    std::mutex install_m_;
    // Puts in the hooks of the capabilities in use that are not in yet; `when` says in the log when that was, if not at the
    // start.
    void install_hooks(const char *when);
    Emit emit_;
    std::function<void(const std::string &)> log_;
    std::atomic<bool> race_read_{false};

    std::atomic<uintptr_t> handlers_{0}, save_handler_{0};
    // The race's command handlers, when they are those of the sim that runs now.
    uintptr_t command_handlers();
    std::atomic<bool> career_busy_{false}, writes_ok_{false};
    recording::Puppet puppet_;
    orders::Echo echo_;
    knowledge::Sender knowledge_;
    feedback::Sender feedback_;
    events::Sender events_out_;
    events::Receiver events_in_;
    std::vector<std::function<void(const events::Event &)>> event_uses_;
    std::string events_why_;
    bool shares_events() const;
    void take_events(const std::string &frame, int64_t shown);
    void hand_out_events();
    void show_message(const events::Event &e);
    // race.replay {on, asked, type, car, other, second}: a replay is on this
    // game's screen, and whether it was asked for by replay_play or by its
    // player. Sent when it changes, also in a game that shows a host's race.
    void report_replay();
    uintptr_t replay_manager();
    std::atomic<bool> replays_off_{false};
    std::atomic<uint64_t> replays_conn_{0};
    uintptr_t replay_function_ = 0;
    bool replay_looked_ = false, replay_on_ = false, replay_asked_ = false;
    std::string replays_why_;
    replay::Cut cut_;
    std::atomic<uint64_t> state_conn_{0}, start_conn_{0};
    void say_problem();
    std::atomic<bool> weather_off_{false};
    std::atomic<uint64_t> weather_conn_{0};
    weather::Page weather_;
    uintptr_t weather_sim_ = 0;
    unsigned weather_pairing_ = 0;
    std::string weather_plan_;
    int64_t weather_look_ms_ = 0;
    // Says once a session which weather this game made for it, on the host's side and the guest's.
    void tell_weather();
    void show_weather();
    std::atomic<bool> restart_on_{false};
    std::atomic<uint64_t> restart_conn_{0};
    restart::Camera restart_;
    void show_restart();
    std::atomic<bool> messages_off_{false}, messages_allowed_{true};
    std::atomic<uint64_t> messages_conn_{0};
    std::string messages_why_;
    bool messages_told_ = false;
    int64_t messages_since_ms_ = 0;
    unsigned messages_shown_ = 0;
    // One list of the host's frames that goes into this game's own cars, and whether a connection turned it off.
    struct Taught {
        const char *key, *what;
        std::atomic<bool> off{false};
        std::atomic<uint64_t> conn{0};
        // The frame whose values wait for the host's race to be on screen, and which two sessions it came for. Of two whose
        // values were bad once, no more are taken.
        std::string frame{}, why{};
        std::optional<unsigned> stopped{};
        unsigned pairing = 0;
        bool told = false;
        Status turn(bool on, uint64_t by);
        void closed(uint64_t by);
    };
    Taught known_{"knowledge", "what practice taught"}, spoken_{"feedback", "what the drivers say of the set-ups of"};
    bool shares_knowledge() const;
    bool shares_feedback() const;
    void take_taught(Taught *t, bool shares, const std::string &frame);
    void show_taught(Taught *t, bool shares, uintptr_t sim, const std::function<knowledge::Shown(const std::string &)> &show);
    void take_practice(const std::string &frame);
    void show_practice(uintptr_t sim);
    laps::Sender laps_;
    laps::Pages pages_;
    unsigned stints_told_ = 0, pages_drops_ = 0;
    bool laps_told_ = false;
    std::atomic<bool> laps_off_{false}, saved_laps_{false};
    std::atomic<uint64_t> laps_conn_{0}, far_conn_{0};
    bool shares_laps() const;
    void show_laps(uintptr_t sim);
    // What was kept for a session the game has left goes with it.
    void old_laps_go();
    stints::Sender stints_out_;
    stints::Page stints_;
    std::atomic<bool> stints_off_{false};
    std::atomic<uint64_t> stints_conn_{0}, tyres_conn_{0};
    unsigned stints_pairing_ = 0;
    bool stints_drawn_told_ = false;
    bool shares_stints() const;
    void show_stints(uintptr_t sim);
    recording::Recorder recorder_;
    // Where in the sim this build keeps its playback rate; 0 leaves race.puppet.writes off.
    uintptr_t rate_at_ = 0;
    std::atomic<uint64_t> puppet_conn_{0};
    // Off after a grid that did not read as one.
    std::atomic<bool> grid_off_{false};
    // The connection that began the puppet, also after its end; the last one that released Continue and has not asked for
    // anything of a session since, as a room does when it is left; and when a guest counts as having left (0: has not).
    std::atomic<uint64_t> puppet_owner_{0}, bye_conn_{0};
    std::atomic<int64_t> left_at_ms_{0}, gone_ms_{GONE_MS};
    bool guest_left(const recording::Puppet::Feed &f) const;
    void stays(uint64_t conn);
    bool guest_save_logged_ = false;
    void hold_guest_save();
    void follow_host_rate();
    // When the last new second of the host's came, and the last feed that was reported.
    int64_t second_at_ms_ = 0;
    std::string feed_seen_;
    bool feed_quiet(const recording::Puppet::Feed &f) const;
    std::string feed_json(const recording::Puppet::Feed &f) const;
    void report_feed();
    // In a room's race, a log line per lap with the battery of each player's car: all of them on the host, a guest's own
    // on its PC. By car: the lap last told and the lowest percent since then; for this sim, up to this second.
    struct ToldBattery {
        int32_t lap = 0, lowest = 0;
    };
    std::map<unsigned, ToldBattery> battery_told_;
    uintptr_t battery_sim_ = 0;
    int64_t battery_second_ = -1;
    void report_battery();
    std::optional<int64_t> weekend_stage();
    // The sim whose session was looked at last, its last finished second then, and whether the session passed its check.
    // Game thread.
    uintptr_t checked_sim_ = 0;
    unsigned checked_second_ = 0, checked_drops_ = 0;
    bool checked_ok_ = false;
    // A session that does not fit: when that was first seen, the looks since then that counted, the second and the time of
    // the last one, and how many and how long it takes before live goes off.
    static constexpr unsigned DOUBT_LOOKS = 3;
    static constexpr int64_t DOUBT_MS = 5000;
    bool doubt_ = false;
    unsigned doubt_second_ = 0, doubt_looks_ = 0;
    int64_t doubt_since_ms_ = 0, doubt_look_ms_ = 0;
    std::atomic<int64_t> doubt_ms_{DOUBT_MS};
    bool check_session(uintptr_t sim);
    std::atomic<int64_t> last_tick_ms_{0};
    // The last sim that ticked. Only the game's thread uses it.
    uintptr_t ticked_sim_ = 0;
    float last_second_ = -1;
    int64_t last_pose_ms_ = 0;
    // Each incident row the core set to None and its three responses before, game thread only.
    std::map<uintptr_t, std::array<uint8_t, incidents::RESPONSE_COUNT>> incident_saved_;
    size_t restore_incidents();
    std::mutex m_;
    std::vector<std::pair<int64_t, int64_t>> track_bases_;
    std::set<uint8_t> track_base_logged_;
    std::atomic<uint32_t> guard_repairs_{0};
    std::atomic<uint32_t> shot_repairs_{0};
    std::atomic<uint32_t> heap_repairs_{0};
    std::atomic<uint32_t> sql_repairs_{0};
    std::atomic<uint32_t> string_repairs_{0};
    std::atomic<uint32_t> learned_{0};
    std::atomic<uint32_t> entry_misses_{0};
    std::atomic<uint32_t> lock_inserts_{0};
    TrackFallback fallback_;
    Controllers controllers_;
    uint64_t controllers_conn_ = 0;
    // The career the map was given in, once it read.
    std::string controllers_career_;
    std::atomic<bool> controlled_{false};
    void drop_controllers(const char *why);
    void watch_career(uintptr_t handler);
    std::map<uint8_t, Controller> applied_;
    // Who drives each car of the session, for the frame.
    std::map<uint8_t, Controller> driving(uintptr_t sim);
    orders::Drivers drivers_;
    // The tyre sets the cars were given before the session, until it runs; on the game thread.
    std::map<uint8_t, uint8_t> start_tyres_;
    std::atomic<bool> start_off_thread_{false};
    // The fuel another player's car_setup gave each car for the start of one weekend stage, kept through a restart of its
    // session and dropped with the stage; on the game thread.
    struct StartFuel {
        float kg;
        int64_t stage;
    };
    std::map<uint8_t, StartFuel> start_fuel_;
    std::atomic<bool> write_start_fuel_{false};
    void keep_start_fuel(uintptr_t sim, uint8_t car, float kg);
    void give_start_fuel(uint8_t car);
    // Each player's car's fuel around the start of a race or sprint, for the log alone (race.fuel): what the page last asked
    // for and what the stored set-up last held, in kg with the laps the game makes of it, by car, in the session being looked
    // at; on the game thread.
    std::map<uint8_t, std::string> fuel_asked_, fuel_held_;
    uintptr_t fuel_sim_ = 0;
    int64_t fuel_stage_ = 0, fuel_state_ = 0, fuel_look_ms_ = 0;
    // When a session that has begun is looked at again, 0 for not.
    int64_t fuel_again_ms_ = 0;
    bool fuel_session(const GameState &g);
    void follow_fuel();
    void note_start_fuel(uint8_t car);
    void note_weekend_load(const GameState &g);
    // Whether another player of the room drives the car.
    bool remote_car(uintptr_t sim, uint8_t car);
    std::atomic<bool> setups_off_{false};
    std::atomic<uint64_t> setups_conn_{0};
    std::atomic<bool> ers_rules_off_{false}, ers_limit_told_{false}, stock_skipped_wear_{false};
    void keep_drivers(uintptr_t sim);
    TimeScaleFilter pause_;
    // The connection that gave pause_'s layers, 0 for a plugin; under m_.
    uint64_t pause_conn_ = 0;
    // The room's say in the first practice's drivers and the connection that gave it; under m_.
    std::optional<practice::Choice> practice_;
    // The host's last qualifying result, the first car first, until its next race is over; under m_.
    std::vector<uint8_t> host_order_;
    void keep_host_order(int64_t stage, const std::vector<recording::Puppet::Result> &cars);
    uint64_t practice_conn_ = 0;
    std::optional<uint64_t> setup_conn_;
    std::atomic<bool> session_setup_{false};
    bool host_sets_up();

    std::atomic<uintptr_t> event_manager_{0}, ai_manager_{0};
    uintptr_t ai_teams_manager();
    uintptr_t career_game_mode();
    std::atomic<bool> held_{false};
    // race.gate: armed by the engine, held while the pre-session stage's proceed is deferred (game thread writes held).
    std::atomic<bool> gate_armed_{false}, gate_held_{false};
    std::atomic<uintptr_t> gate_weekend_{0};
    std::atomic<int64_t> gate_since_ms_{0};
    std::atomic<uint64_t> gate_passed_{0};
    // The last press on Continue the log still follows (game thread).
    int64_t pressed_at_ms_ = 0;
    void note_press();
    void follow_press();
    std::function<void(uintptr_t)> stage_replay_;
    std::atomic<bool> gate_hooked_{false};
    // career.looks' car setup hooks (car.setup.da_call, car.setup.func) and the game's TryLoad; the engine tick's thread.
    std::atomic<bool> car_da_hooked_{false}, car_setup_hooked_{false};
    std::string looks_env_;
    uintptr_t tryload_ = 0;
    std::atomic<uint32_t> game_thread_{0};
    // How often the car setup hooks ran, and off the game thread (where career.looks is not asked).
    std::atomic<uint64_t> car_da_calls_{0}, car_setups_{0}, car_off_thread_{0};
    void gate_log(const std::string &text);
    void release_gate_now(std::string_view why, bool disarm);
    std::string hold_reason_;
    std::set<uint64_t> hold_conns_;
    int64_t hold_lost_ms_ = 0;
    void check_hold();
    Status run_kept_step();
    std::atomic<int64_t> last_day_{-1};
    struct Advance {
        // open: no target day, the game alone stops the run.
        bool on = false, started = false, open = false, after_save = false;
        int64_t target = 0;
        std::string stopped_by;
        std::vector<std::string> blockers;
        Done done;
    } advance_;
    struct SeasonStep {
        int32_t days = 0;
        uint8_t mode = 0;
        std::optional<int32_t> day;
    };
    std::optional<SeasonStep> season_step_;
    std::atomic<bool> own_advance_{false};
    std::optional<SeasonStep> take_season_step();
    bool call_advance_days(uintptr_t gem, uintptr_t days, uint8_t mode);
    // What CanAdvanceDay refuses the day for, read from the functions its own code calls. Empty when unreadable.
    std::vector<std::string> day_blockers(uintptr_t dbm);
    static constexpr int64_t REFUSAL_LOOK_MS = 5000;
    void say_refusal(uintptr_t dbm);
    int64_t refusal_day_ = -1, refusal_at_ms_ = -REFUSAL_LOOK_MS;
    std::set<std::string> refusal_said_;
    void report_continue();
    std::unique_ptr<Looks> looks_;
    std::unique_ptr<RaceRules> rules_;
    RaceRules *rules();
    std::unique_ptr<LooksGuard> looks_guard_;
    // The render data check (render_check.hpp), started at the first tick that reads state.
    RenderCheck render_check_;
    bool render_check_allowed_ = true, render_check_started_ = false, render_check_unstarted_said_ = false;
    void check_render_data();
    FrameLimit frame_limit_;
    Load load_;
    // The teams players run, the ones kept or taken off the game's AI team list, and the ones the list's build asked for
    // since the last day; why the list could not be set, as logged.
    std::set<int64_t> humans_, humans_applied_, list_seen_;
    std::set<std::string> list_failures_;
    uint64_t humans_conn_ = 0;
    // Whether that connection is gone, whether a career ran under it, and the last one's CareerID.
    bool humans_left_ = false, humans_played_ = false;
    bool humans_daily_ = true;
    std::string humans_career_;
    void watch_humans(uintptr_t handler);
    TeamGuard team_guard_;
    bool list_built_ = false;

    std::atomic<bool> state_on_{false};
    StateRows state_rows_;
    // The build, and its version without the store it is from.
    std::string build_, version_;
    int64_t last_poll_ms_ = 0;
    uint64_t ticks_ = 0;
    GameState state_;
    std::optional<int64_t> day_;
    void poll_state();
    Status start_advance(std::optional<int64_t> target, Done done, bool after_save);
    // The log's lines on the game's saves: how long each took, and how long days waited for one.
    void follow_save();
    uintptr_t saves_of_ = 0;
    uint8_t save_state_ = 0;
    int64_t save_since_ms_ = 0, advance_waits_since_ms_ = 0;
    // Since when the game has an autosave to start, or nothing.
    std::optional<int64_t> save_asked_ms_;
    Saving follow_asked(uintptr_t handler);
    int advance_waits_ = 0;
    Status rate_command(const Command &c, int32_t car, std::string_view args, Done done);
    Status pause_command(const Command &c, int32_t car, std::string_view args, Done done, uint64_t conn);
    // Follows the host's session with the player's own pause.
    void follow_stand();
    std::atomic<bool> with_host_{false}, stands_paused_{true};
    // race.standing {on, clock, layers, replay}: whether this game's own session stands, whatever holds it, where, the
    // pause layers that do, and whether a replay runs meanwhile. Sent when it changes.
    void report_standing(uintptr_t sim);
    std::string standing_told_;
    float standing_clock_ = 0;
    int64_t moved_at_ms_ = 0, looked_ms_ = 0;
    // The tries in a row to have the pause follow, and when the last one was.
    unsigned pause_tries_ = 0;
    bool pressed_ = false;
    int64_t pause_tried_ms_ = 0;
    // Whether the player's pause is on in this session, whoever set it; nullopt when it does not read.
    std::optional<bool> user_paused(uintptr_t sim);
    // Whether that pause is the one `conn` ordered. Once the player ends it, a later one is the player's.
    bool pause_is_of(uint64_t conn, uintptr_t sim);
    // SimPauseChange(on, layer) for an order, on the game thread. False when it faulted.
    bool order_pause(uintptr_t handlers, bool on, uint8_t layer = USER_PAUSE);
    // Takes off the pause of a screen that was open before this game followed the host, once the host's race can be shown
    // here: no later one gets in, and the race would wait for that one. The screen stays open.
    void drop_screen_pauses(uintptr_t handlers, uintptr_t sim);
    unsigned screen_tries_ = 0;
    int64_t screen_tried_ms_ = 0;
    // The session an order paused, until anything else in the game sets the same pause; 0 for none.
    std::atomic<uintptr_t> ordered_pause_{0};
    std::atomic<bool> ordering_pause_{false};
    uint64_t ordered_pause_conn_ = 0;
    // UpdateCarSetup on the game thread: the car's current setup, the args on top, parc ferme, then the read-back.
    void setup_command(uintptr_t handlers, uintptr_t fn, int32_t car, const SetupArgs &args, const Done &done);
    struct SlotJob {
        bool load = false;
        std::string name, slot;
        Done done;
        int64_t started_ms = 0, until_ms = 0;
        uintptr_t world = 0, handler = 0;
        bool own = false;
        // An addon's career, not a room's.
        bool addon = false;
    };
    std::optional<SlotJob> slot_job_;
    struct Import {
        std::string bytes;
        Done done;
        ImportAs as;
        int64_t asked_ms = 0;
    };
    // A load over a career or a weekend waits until the game's screen has settled: one that comes while the game still
    // makes a screen leaves it broken. Settled is the same world with the hub, the race or, between two sessions, the
    // weekend's overview or set-up screen on its page, the same stage and session state, and no save or load, all for
    // quiet_ms_. A page that names no screen leaves the world, the stage and the saves. Game thread, but for page_says_,
    // page_up_ and page_between_. A wait ends without its load when the world changes, or when the page or the connection
    // that asked is gone: it must never run over another career.
    struct WaitingLoad {
        std::function<void()> run;
        Done refuse;
        uint64_t conn = 0;
        bool received = false;
        int64_t since_ms = 0;
        uintptr_t world = 0;
        bool said = false, told = false;
    };
    std::optional<WaitingLoad> waiting_load_;
    // The room module gives a call 300 s, so a job has one deadline for its wait, its save and its load together.
    static constexpr int64_t QUIET_MS = 10000, SETTLE_LIMIT_MS = 30000, NOTICE_MS = 60000, GIVE_UP_MS = 100000,
                             JOB_LIMIT_MS = 240000;
    int64_t quiet_ms_ = QUIET_MS, settle_limit_ms_ = SETTLE_LIMIT_MS, give_up_ms_ = GIVE_UP_MS;
    int64_t notice_ms_ = NOTICE_MS, job_ms_ = JOB_LIMIT_MS;
    std::atomic<uint32_t> page_says_{0};
    std::atomic<bool> page_up_{false}, page_between_{false};
    std::atomic<uint64_t> page_conn_{0};
    uint32_t page_heard_ = 0;
    uintptr_t world_ = 0, page_world_ = 0;
    int64_t steady_since_ms_ = 0, world_look_ms_ = 0;
    std::optional<int64_t> stage_seen_, session_seen_;
    // The world whose career was replaced in place.
    uintptr_t changed_world_ = 0;
    struct InPlace {
        std::string bytes;
        Done done;
        ImportAs as;
        std::string from;
        uint64_t conn = 0;
        int64_t since_ms = 0;
        uintptr_t world = 0;
        bool told = false;
        // How often the page had said whether it is free when it was asked once more, right before the import.
        std::optional<uint64_t> asked = std::nullopt;
    };
    std::optional<InPlace> in_place_;
    // The image of the last export and whose it is, which that addon's import in place compares the running career with.
    std::string exported_, exported_by_;
    static constexpr int64_t FREE_QUIET_MS = 700, FREE_LIMIT_MS = 90000;
    int64_t free_quiet_ms_ = FREE_QUIET_MS, free_limit_ms_ = FREE_LIMIT_MS;
    std::atomic<bool> page_free_{false};
    std::atomic<int64_t> page_free_ms_{0};
    std::atomic<uint64_t> page_free_said_{0};
    std::atomic<uint64_t> page_free_conn_{0};
    void poll_in_place();
    void end_in_place(Status st, std::string result = {});
    // Backs up the career that runs under `handler`, 0 for none, and the autosave on disk when it is of another career:
    // the next career's first autosave goes over it. For no addon it does nothing.
    Status back_up(uintptr_t handler, const std::string &addon);
    Status write_backups(uintptr_t handler, const std::string &addon, std::string *names);
    CareerBackups backups_;
    // The player was told that a backup failed; again only after one that worked.
    bool backup_told_ = false;
    Status put_in(uintptr_t handler, const std::string &bytes, const ImportAs &as, TablesDiffer *changed);
    void see_world(const GameState &g);
    bool steady() const;
    bool page_shows(const GameState &g) const;
    void when_settled(const GameState &g, WaitingLoad load);
    WaitingLoad end_wait();
    void cancel_wait(const std::string &why);
    void connection_over(uint64_t conn);
    void tell_waiting(bool on);
    void tell_in_place(bool on, const std::string &from);
    void poll_settled();
    // Whether the game has loaded the very career that came in.
    bool holds_already(const GameState &g, const Import &in);
    void load_import(Import in);
    // The game's committed memory, once a minute and around each load.
    int64_t memory_at_ms_ = 0, memory_mb_ = 0;
    uint64_t memory_ticks_ = 0;
    void log_memory(const char *when);
    int64_t last_slot_poll_ms_ = 0;
    Status start_slot(bool load, std::string_view name, Done done, uint64_t conn, std::string addon);
    SlotSites slot_sites() const;
    CareerSites career_sites() const;
    // Whether no worker thread is computing the race's next second, which reads and writes what a save step reads.
    bool sim_idle();
    std::filesystem::path saved_dir_;
    AutosaveHold autosave_;
    // Whether a career load of this core's runs.
    bool loading();
    // The database holds a career that is not the player's and that no import or load has replaced since. Autosaves are
    // held for as long.
    bool lost_ = false;
    uint64_t failed_told_ = 0;
    void lose_career(uintptr_t handler);
    void follow_autosave();
    // One line when a hold on autosaves starts, one when it ends, and one with the game's flag once a career stands still
    // after it.
    void tell_hold();
    bool career_stands(const GameState &g);
    bool hold_told_ = false, hold_flag_due_ = false;
    void tell_failed(bool restored);
    // The career in the game is the player's own.
    void give_autosave();
    AutosaveCopy autosave_copy() const;
    std::string put_autosave_back(bool over);
    void poll_slot();
    void finish_slot(const Status &s);
};

Live &live();

} // namespace f1m
