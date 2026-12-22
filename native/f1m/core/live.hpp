#pragma once
#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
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
#include "capabilities.hpp"
#include "gui.hpp"
#include "humans.hpp"
#include "looks.hpp"
#include "looks_guard.hpp"
#include "race_rules.hpp"
#include "platform.hpp"
#include "race.hpp"
#include "track_fallback.hpp"
#include "sites.hpp"
#include "state.hpp"
#include "guard.hpp"
#include "status.hpp"

// The core's side of the running game: it puts in the hooks of every capability that is ok (a hook that does not go
// in turns off the capabilities that need it, and only those), answers the hooks' callbacks, and runs the capability
// methods over the rows and the platform. Every game call runs on the game thread through the queue, drained from
// the UGameEngine::Tick hook.
namespace f1m {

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

    // Hook callbacks, on the game thread.
    void on_engine_tick(float delta = 0);
    void on_race_tick(uintptr_t sim);
    // Whether the game's step of the sim runs (not while puppeted).
    bool on_sim_step(uintptr_t sim);
    // Whether the game refreshes this car's FCarData from the sim (not while puppeted).
    bool on_car_update(uintptr_t actor);
    // The controller byte for a car the sim sets up: the core's choice when it has one, else the game's.
    uint8_t on_controller_for(uint8_t car, bool is_player_team, uint8_t game_value);
    bool on_time_scale_push(uint8_t layer, bool on, float scale);
    bool on_time_scale_pop(uint8_t layer);
    void on_registrar(uintptr_t handlers);
    // Whether the game's AdvanceToNextEvent handler runs (not while held: the press is reported instead).
    bool on_advance_pressed(uintptr_t view);
    // `manager` is the UAITeamsManager the game ran the day end on (0 when a caller has none).
    void on_day_end(int32_t day, uintptr_t manager = 0);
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
    void on_string_guard(int32_t num);
    uint32_t string_guard_repairs() const { return string_repairs_.load(); }
    uint32_t sql_guard_repairs() const { return sql_repairs_.load(); }
    void on_heap_guard(uintptr_t site, int kind);
    uint32_t heap_guard_repairs() const { return heap_repairs_.load(); }
    uint32_t track_guard_repairs() const { return guard_repairs_.load(); }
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
    Status set_controllers(std::string_view json, std::string *result);
    Status command(int32_t car, std::string_view name, std::string_view args, Done done);
    Status no_pause_layers(std::string_view json);
    // race.control gate_arm / gate_release: arm or disarm the pre-session hold; release replays a held proceed once
    // (disarm also releases). Answers {armed, held}.
    Status gate_arm(bool armed, Done done);
    Status gate_release(bool disarm, std::string_view why, Done done);
    // race.control gate_state: {armed, held, passed (proceeds that ran untouched while armed), hooked}.
    Status gate_state(Done done);
    // race.puppet
    Status puppet(bool on);
    // race.puppet incidents: off sets every incident response of the local race control to None (kept to put back);
    // on, or the puppet's end, puts back the rows that still read. Answers {rows} on the game thread.
    Status incidents(bool on, Done done);
    // race.read debug_read {what: "sim" | "car", car, offset, len}: bytes of the sim object or one car block, inside
    // that object only (the box-only mapping read; gated by race.read.debug in shipped builds).
    Status debug_read(std::string_view json, std::string *result);
    // race.puppet apply: the host's frame and poses onto this game's cars (on the game thread, while puppeted); answers
    // {cars, fields, held, reverted} once written.
    Status apply(std::string frame, std::string poses, Done done);
    // race.puppet incidents rows: the local race control's response rows (read), and the host's written onto them.
    Status incident_rows_json(std::string *json);
    Status incident_rows_apply(std::string json, Done done);
    bool puppeted() const { return puppet_; }
    // career.live; the export answers the image's bytes, raw.
    Status career_export(Done done);
    Status career_import(std::string bytes, int mode, Done done);
    // The game's own save to, and load of, a std-owned slot; each answers {name, slot} once the game finished.
    Status save_slot(std::string_view name, Done done);
    Status load_slot(std::string_view name, Done done);
    // The self-healing marker of career.looks (looks_guard.hpp); set before the first look call.
    void set_looks_guard(std::unique_ptr<LooksGuard> guard);
    // SWOFTY_F1M_LOOKS from the environment, handed to career.looks (Looks::set_env).
    void set_looks_env(std::string env) { looks_env_ = std::move(env); }
    // career.looks: on the game thread through the queue; the status is read there too.
    Status looks_apply(std::string json, Done done);
    Status looks_restore(Done done);
    Status rules_set(std::string json, Done done);
    Status rules_restore(Done done);
    Status rules_status(Done done);
    Status rules_probe(std::string json, Done done);
    Status looks_status(Done done);
    Status looks_probe(std::string json, Done done);
    // career.humans
    Status set_human_teams(std::string_view json, std::string *result);
    Status human_teams(std::string *json);
    // What the game's AI evaluated for the human teams (score entries per team); answers on the game thread.
    Status humans_audit(Done done);
    // Hands one decision ("contract", "parts", "vote", "sponsors", "budget", "spending") back to the AI for a human
    // team, once: {team, decision}; answers {team, decision, actions} on the game thread.
    Status humans_handback(std::string_view json, Done done);
    // career.flow.views: the GUI views the inbox and fanfare closes will use, read only.
    Status flow_views(Done done);
    // career.flow; advance_to answers {day, target, stopped_by} and advance {day, stopped_by} once the run stops.
    Status flow_hold(std::string reason);
    Status flow_release();
    Status flow_advance_to(int64_t day, Done done);
    // Days as the player's Continue runs them, until the game stops by itself.
    Status flow_advance(Done done);

    // The sim the core knows: the one the race tick saw, else the command handlers', else the object array's.
    uintptr_t sim();

private:
    Looks *looks();
    uintptr_t row(const char *id) const;
    bool resolved(const char *id) const;
    // Empty when the frame may carry each car's FCarData fields (race.read's method "fields"), else why not.
    std::string fields_missing() const;
    uintptr_t save_handler();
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
    void install_hooks(bool first);
    Emit emit_;
    std::function<void(const std::string &)> log_;
    bool race_read_ = false;

    std::atomic<uintptr_t> sim_{0}, handlers_{0}, save_handler_{0};
    std::atomic<bool> puppet_{false}, career_busy_{false};
    std::atomic<int64_t> last_tick_ms_{0};
    float last_second_ = -1;
    int64_t last_pose_ms_ = 0;
    // Each incident row the core set to None and its three responses before, game thread only.
    std::map<uintptr_t, std::array<uint8_t, incidents::RESPONSE_COUNT>> incident_saved_;
    size_t restore_incidents();
    std::mutex m_;
    std::vector<std::pair<int64_t, int64_t>> track_bases_;
    std::set<uint8_t> track_base_logged_;
    std::atomic<uint32_t> guard_repairs_{0};
    std::atomic<uint32_t> heap_repairs_{0};
    std::atomic<uint32_t> sql_repairs_{0};
    std::atomic<uint32_t> string_repairs_{0};
    std::atomic<uint32_t> learned_{0};
    std::atomic<uint32_t> entry_misses_{0};
    std::atomic<uint32_t> lock_inserts_{0};
    TrackFallback fallback_;
    std::map<uint8_t, Controller> controllers_, applied_;
    TimeScaleFilter pause_;

    std::atomic<uintptr_t> event_manager_{0}, ai_manager_{0};
    uintptr_t ai_teams_manager();
    uintptr_t career_game_mode();
    std::atomic<bool> held_{false};
    // race.gate: armed by the engine, held while the pre-session stage's proceed is deferred (game thread writes held).
    std::atomic<bool> gate_armed_{false}, gate_held_{false};
    std::atomic<uintptr_t> gate_weekend_{0};
    std::atomic<int64_t> gate_since_ms_{0};
    std::atomic<uint64_t> gate_passed_{0};
    std::function<void(uintptr_t)> stage_replay_;
    bool gate_hooked_ = false;
    // career.looks' car setup hooks (car.setup.da_call, car.setup.func) and the game's TryLoad; the engine tick's thread.
    bool car_da_hooked_ = false, car_setup_hooked_ = false;
    std::string looks_env_;
    uintptr_t tryload_ = 0;
    std::atomic<uint32_t> game_thread_{0};
    // How often the car setup hooks ran, and off the game thread (where career.looks is not asked).
    std::atomic<uint64_t> car_da_calls_{0}, car_setups_{0}, car_off_thread_{0};
    bool on_game_thread() const;
    void gate_log(const std::string &text);
    void release_gate_now(std::string_view why, bool disarm);
    std::string hold_reason_;
    std::atomic<int64_t> last_day_{-1};
    struct Advance {
        // open: no target day, the game alone stops the run.
        bool on = false, started = false, open = false;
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
    void report_continue();
    std::unique_ptr<Looks> looks_;
    std::unique_ptr<RaceRules> rules_;
    RaceRules *rules();
    std::unique_ptr<LooksGuard> looks_guard_;
    std::set<int64_t> humans_, humans_applied_;
    TeamGuard team_guard_;
    bool list_built_ = false;
    std::atomic<bool> prune_pending_{false};
    int64_t last_prune_ms_ = 0;
    void prune_ai_list();

    std::atomic<bool> state_on_{false};
    StateRows state_rows_;
    std::string build_;
    int64_t last_poll_ms_ = 0;
    uint64_t ticks_ = 0;
    GameState state_;
    std::optional<int64_t> day_;
    void poll_state();
    Status start_advance(std::optional<int64_t> target, Done done);
    Status rate_command(const Command &c, int32_t car, std::string_view args, Done done);
    // UpdateCarSetup on the game thread: the car's current setup, the args on top, parc ferme, then the read-back.
    void setup_command(uintptr_t handlers, uintptr_t fn, int32_t car, const SetupArgs &args, const Done &done);
    struct SlotJob {
        bool load = false;
        std::string name, slot;
        Done done;
        int64_t started_ms = 0;
        uintptr_t world = 0, handler = 0;
    };
    std::optional<SlotJob> slot_job_;
    int64_t last_slot_poll_ms_ = 0;
    Status start_slot(bool load, std::string_view name, Done done);
    void reload_imported(Done done);
    void poll_slot();
    void finish_slot(const Status &s);
};

Live &live();

} // namespace f1m
