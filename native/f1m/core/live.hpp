#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include "capabilities.hpp"
#include "looks.hpp"
#include "platform.hpp"
#include "race.hpp"
#include "sites.hpp"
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
               const std::function<void(const std::string &)> &log);

    // Hook callbacks, on the game thread.
    void on_engine_tick();
    void on_race_tick(uintptr_t sim);
    // Whether the game's step of the sim runs (not while puppeted).
    bool on_sim_step(uintptr_t sim);
    // The controller byte for a car the sim sets up: the core's choice when it has one, else the game's.
    uint8_t on_controller_for(uint8_t car, bool is_player_team, uint8_t game_value);
    bool on_time_scale_push(uint8_t layer, bool on, float scale);
    bool on_time_scale_pop(uint8_t layer);
    void on_registrar(uintptr_t handlers);
    // Whether the game's AdvanceToNextEvent handler runs (not while held: the press is reported instead).
    bool on_advance_pressed(uintptr_t view);
    void on_day_end(int32_t day);
    void on_can_advance_day(bool can);
    // Whether the game's AI team list filter sees this team (a human team never reaches it, so it stays off the list).
    bool on_ai_team_filter(int64_t team);
    // The track id the AI strategist's setup sees for the sim's `id`: the slot's base track for an own-id slot, else 0.
    uint8_t on_ai_setup_track(uint8_t id);
    void set_track_bases(std::vector<std::pair<int64_t, int64_t>> bases);

    // race.read
    Status frame(std::string *json);
    // race.control
    Status set_controllers(std::string_view json, std::string *result);
    Status command(int32_t car, std::string_view name, std::string_view args, Done done);
    Status no_pause_layers(std::string_view json);
    // race.puppet
    Status puppet(bool on);
    bool puppeted() const { return puppet_; }
    // career.live; the export answers the image's bytes, raw.
    Status career_export(Done done);
    Status career_import(std::string bytes, int mode, Done done);
    // career.looks: on the game thread through the queue; the status is read there too.
    Status looks_apply(std::string json, Done done);
    Status looks_restore(Done done);
    Status looks_status(Done done);
    Status looks_probe(std::string json, Done done);
    // career.humans
    Status set_human_teams(std::string_view json, std::string *result);
    Status human_teams(std::string *json);
    // career.flow; advance_to answers {day, stopped_by} once the run stops.
    Status flow_hold(std::string reason);
    Status flow_release();
    Status flow_advance_to(int64_t day, Done done);

    // The sim the core knows: the one the race tick saw, else the command handlers', else the object array's.
    uintptr_t sim();

private:
    Looks *looks();
    uintptr_t row(const char *id) const;
    bool resolved(const char *id) const;
    uintptr_t save_handler();
    bool session_running();
    uintptr_t event_manager();
    bool advancing(uintptr_t gem);
    void finish_advance(const char *why);

    Platform *p_ = nullptr;
    std::map<std::string, RowResult> rows_;
    Emit emit_;
    std::function<void(const std::string &)> log_;
    bool race_read_ = false;

    std::atomic<uintptr_t> sim_{0}, handlers_{0}, save_handler_{0};
    std::atomic<bool> puppet_{false}, career_busy_{false};
    std::atomic<int64_t> last_tick_ms_{0};
    float last_second_ = -1;
    std::mutex m_;
    std::vector<std::pair<int64_t, int64_t>> track_bases_;
    std::set<uint8_t> track_base_logged_;
    std::map<uint8_t, Controller> controllers_, applied_;
    TimeScaleFilter pause_;

    std::atomic<uintptr_t> event_manager_{0};
    std::atomic<bool> held_{false};
    std::string hold_reason_;
    std::atomic<int64_t> last_day_{-1};
    struct Advance {
        bool on = false, started = false;
        int64_t target = 0;
        std::string stopped_by;
        Done done;
    } advance_;
    std::unique_ptr<Looks> looks_;
    std::set<int64_t> humans_, humans_applied_;
    bool list_built_ = false;
};

Live &live();

} // namespace f1m
