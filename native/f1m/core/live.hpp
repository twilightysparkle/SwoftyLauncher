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

#include "capabilities.hpp"
#include "gui.hpp"
#include "humans.hpp"
#include "looks.hpp"
#include "platform.hpp"
#include "race.hpp"
#include "sites.hpp"
#include "state.hpp"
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

    // Hook callbacks, on the game thread.
    void on_engine_tick();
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
    void on_can_advance_day(bool can);
    // race.gate: the weekend stage proceed. Holds the pre-session stage (inner step 2, PreStageUI) while armed; any other
    // proceed runs. Answers whether the game's proceed runs now.
    bool on_stage_proceed(uintptr_t weekend);
    // The game's own proceed, called once for a released hold (set by the hook install).
    void set_stage_replay(std::function<void(uintptr_t)> replay);
    // Whether the game's AI team list filter sees this team (a human team never reaches it, so it stays off the list).
    bool on_ai_team_filter(int64_t team);
    // The track id the AI strategist's setup sees for the sim's `id`: the slot's base track for an own-id slot, else 0.
    uint8_t on_ai_setup_track(uint8_t id);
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
    // career.looks: on the game thread through the queue; the status is read there too.
    Status looks_apply(std::string json, Done done);
    Status looks_restore(Done done);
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
    std::map<std::string, RowResult> rows_;
    const CapabilityTable *table_ = nullptr;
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
    void gate_log(const std::string &text);
    void release_gate_now(std::string_view why, bool disarm);
    std::string hold_reason_;
    std::atomic<int64_t> last_day_{-1};
    struct Advance {
        // open: no target day, the game alone stops the run.
        bool on = false, started = false, open = false;
        int64_t target = 0;
        std::string stopped_by;
        Done done;
    } advance_;
    std::unique_ptr<Looks> looks_;
    std::set<int64_t> humans_, humans_applied_;
    bool list_built_ = false;

    bool state_on_ = false;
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
    void poll_slot();
    void finish_slot(const Status &s);
};

Live &live();

} // namespace f1m
