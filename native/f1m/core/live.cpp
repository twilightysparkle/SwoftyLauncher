#include "live.hpp"

#include <algorithm>
#include <chrono>
#include <climits>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <utility>

#include <swofty/json.hpp>

#include "career.hpp"
#include "clock.hpp"
#include "crash.hpp"
#include "database.hpp"
#include "queue.hpp"
#include "season_rollover.h"
#include "ue.hpp"
#include "ws.hpp"

namespace f1m {

namespace {

// A session is running while the race tick came within this.
// A held pre-session proceed is released by the watchdog after this long (the engine's release comes well before).
constexpr int64_t GATE_MAX_HOLD_MS = 600000;
constexpr int64_t TICK_FRESH_MS = 2000;
// UGameEventManager, as the AdvanceToNextEvent handler's view holds it.
constexpr uintptr_t VIEW_EVENT_MANAGER = 0x38, EVENT_MANAGER_DB = 0x248;
// How often the engine tick reads game.state for its events.
constexpr int64_t STATE_POLL_MS = 500;
// A paused host sends nothing either, so this is reported and never acted on.
constexpr int64_t FEED_QUIET_MS = 5000;
// A session whose clock has not moved for this long stands, also when no layer pauses it.
constexpr int64_t STANDS_MS = 500;
// A pause the game does not take is tried again after this long, and logged after so many tries.
constexpr int64_t PAUSE_AGAIN_MS = 250;
constexpr unsigned PAUSE_TRIES = 4;
// A healthy start has its session 4 to 9 s after the press.
constexpr int64_t START_LOOK_MS = 10000;
// How often the log looks at the fuel before a race, and how long after its start once more.
constexpr int64_t FUEL_LOOK_MS = 250, FUEL_AGAIN_MS = 30000, RACE_STAGE = 9, SPRINT_STAGE = 12;
// The clock of a replay is further behind the session's than this.
constexpr float REPLAY_BEHIND = 0.05f;
// How long a save or a load may take before its call answers failed.
// race.pose at most 30 times a second.
constexpr int64_t POSE_INTERVAL_MS = 33;
constexpr const char *RELOAD_SLOT = "mp-reload";
constexpr int64_t SAVE_TIMEOUT_MS = 60000, LOAD_TIMEOUT_MS = 180000, SLOT_POLL_MS = 250;
// The core's own page tells the guest to stay on the hub while a received career waits: {"waiting": bool}.
constexpr char LOAD_WAITS_EVENT[] = "career.load_waits";
// Asks the page to say page_free again now.
constexpr char PAGE_ASK_EVENT[] = "career.page_ask";
// A received career did not get in: {"restored": whether the career from before is whole}.
constexpr char LOAD_FAILED_EVENT[] = "career.load_failed";
// An addon's career did not go in because the running one could not be backed up.
constexpr char NO_BACKUP_EVENT[] = "career.no_backup";
constexpr char STANDING_EVENT[] = "race.standing";
constexpr char REPLAY_EVENT[] = "race.replay";

// Whether a pause layer with this scale slows the sim or stops it.
bool holds_back(std::optional<float> scale) { return scale && *scale >= 0 && *scale < 1; }

constexpr uint32_t TRACK_GUARD_LOGGED = 4;
constexpr int64_t MEMORY_LINE_MS = 60000, WEATHER_LOOK_MS = 1000;

struct Need {
    Hook hook;
    const char *row;
    // The capabilities that need the hook; empty for every one that needs the game (the engine tick, which every such
    // capability's @game has), so not those the loader applies.
    std::vector<const char *> caps;
};

constexpr const char *PRACTICE_SETUPS = "race.control.practice_setups";
constexpr const char *RELEASE_CARDS = "race.control.release_cards";

const std::vector<Need> &needs()
{
    static const std::vector<Need> list = {
        {Hook::engine_tick, "ue.game_engine_tick", {}},
        {Hook::race_tick,
         "race.manager_tick",
         {"race.read", "race.control", "race.control.no_pause", "race.puppet.writes", "race.puppet.knowledge",
          "race.puppet.feedback", "race.puppet.events", "race.puppet.laps", "race.puppet.weather"}},
        {Hook::sim_step,
         "race.sim_step",
         {"race.puppet", "race.puppet.writes", "race.puppet.knowledge", "race.puppet.feedback", "race.puppet.events",
          "race.puppet.laps", "race.puppet.weather"}},
        {Hook::car_update,
         "race.read.car_actor_update",
         {"race.puppet", "race.puppet.writes", "race.puppet.knowledge", "race.puppet.feedback", "race.puppet.events",
          "race.puppet.laps", "race.puppet.weather"}},
        {Hook::controller_for, "race.control.controller_for", {"race.control", "race.control.no_pause"}},
        {Hook::start_tyre, "race.control.start_tyre", {"race.control.start_tyres"}},
        {Hook::practice_setup, "race.control.practice_setup", {PRACTICE_SETUPS}},
        {Hook::release_card, "race.control.release_card", {RELEASE_CARDS}},
        {Hook::ers_limit, "race.rules.ers_limit_call", {"race.rules.ers_limit"}},
        {Hook::warned_limit, "race.rules.part_limit_warning", {"race.rules.ers_limit"}},
        {Hook::time_scale_push, "race.time_scale_push", {"race.control", "race.control.no_pause"}},
        {Hook::race_event, "race.puppet.events", {"race.puppet.events"}},
        {Hook::practice_pick, "race.practice.pick", {"race.control.practice_drivers"}},
        {Hook::registrar,
         "race.cmd_registrar",
         {"race.control", "race.control.no_pause", "race.puppet.knowledge", "race.puppet.feedback", "race.puppet.laps"}},
        {Hook::advance_handler, "career.flow.advance_handler", {"career.flow"}},
        {Hook::advance_days, "career.flow.advance_days", {"career.flow"}},
        {Hook::day_end, "career.humans.ai_teams_dayend", {"career.flow", "career.humans"}},
        {Hook::can_advance_day, "career.flow.can_advance_day", {"career.flow", "career.advance_lock"}},
        {Hook::ai_team_filter, "career.humans.ai_team_filter_site", {"career.humans"}},
        {Hook::ai_setup, "race.ai_setup", {"track.ai_base"}},
        {Hook::team_data_build, "career.guard.team_data_build", {"career.guard"}},
        {Hook::team_row_copy, "career.guard.team_row_copy", {"career.guard"}},
        {Hook::track_guard, "track.guard.circuit_info", {"track.guard"}},
        {Hook::shot_last, "track.guard.shot_last", {"track.guard"}},
        {Hook::shot_last_again, "track.guard.shot_last_again", {"track.guard"}},
        {Hook::shot_tail, "track.guard.shot_tail", {"track.guard"}},
        {Hook::track_entry, "track.entry.getter", {"track.entry"}},
        {Hook::track_fallback_data, "track.fallback.trackdata", {"track.fallback"}},
        {Hook::track_fallback_autogen, "track.fallback.autogen", {"track.fallback"}},
        {Hook::sql_guard, "sql.guard.step_busy", {"sql.guard"}},
        {Hook::string_guard, "string.guard.variant_fstring", {"string.guard"}},
        {Hook::preseason_start, "career.season_rollover.preseason", {"career.season_rollover"}},
        {Hook::preseason_settings, "career.season_rollover.settings_call", {"career.season_rollover"}},
        {Hook::preseason_sponsors, "career.season_rollover.sponsor_reset", {"career.season_rollover"}},
        {Hook::preseason_sponsors_quiet, "career.season_rollover.sponsor_reset_quiet", {"career.season_rollover"}},
        {Hook::board_long_term, "career.board_objectives.long_term", {"career.board_objectives"}},
        {Hook::board_season, "career.board_objectives.season", {"career.board_objectives"}},
        {Hook::heap_pop_rax, "heap.guard.pop_rax", {"heap.guard"}},
        {Hook::heap_pop_rsi, "heap.guard.pop_rsi", {"heap.guard"}},
        {Hook::heap_owner, "heap.guard.owner", {"heap.guard"}},
        {Hook::heap_pop_rax2, "heap.guard.pop_rax2", {"heap.guard"}},
        {Hook::heap_free_fast, "heap.guard.free_fast", {"heap.guard"}},
        {Hook::heap_free_slow, "heap.guard.free_slow", {"heap.guard"}},
    };
    return list;
}

// A hook on one instruction of the game's (its row's site), not on a function's start.
bool at_site(Hook h)
{
    switch (h) {
    case Hook::preseason_settings:
    case Hook::preseason_sponsors:
    case Hook::preseason_sponsors_quiet:
    case Hook::controller_for:
    case Hook::start_tyre:
    case Hook::practice_setup:
    case Hook::release_card:
    case Hook::ers_limit:
    case Hook::warned_limit:
    case Hook::ai_team_filter:
    case Hook::team_data_build:
    case Hook::team_row_copy:
    case Hook::car_da_load:
        return true;
    default:
        return false;
    }
}

std::string team_names(const std::vector<int64_t> &teams)
{
    std::string out = teams.size() == 1 ? "team " : "teams ";
    for (size_t i = 0; i < teams.size(); i++)
        out += (i ? ", " : "") + std::to_string(teams[i]);
    return out;
}

} // namespace

const char *hook_name(Hook h)
{
    switch (h) {
    case Hook::engine_tick:
        return "UGameEngine::Tick";
    case Hook::race_tick:
        return "RaceSimManager::Tick";
    case Hook::sim_step:
        return "RaceSimManager::StepSecond";
    case Hook::car_update:
        return "CarActor_UpdateCarData";
    case Hook::controller_for:
        return "RaceSim_ControllerForCar";
    case Hook::start_tyre:
        return "RaceTeamStrategy_FirstTyreSet";
    case Hook::practice_setup:
        return "RaceWeekend_PickPracticeSetup";
    case Hook::release_card:
        return "RaceScreens_CarSentOut";
    case Hook::ers_limit:
        return "the grid penalty check's ERS limit";
    case Hook::warned_limit:
        return "the penalty warning's part limit";
    case Hook::time_scale_push:
        return "RaceSimManager::SetLayerTimeScale";
    case Hook::race_event:
        return "RaceSimNotificationsManager::ProcessRaceSimEvent";
    case Hook::practice_pick:
        return "the weekend manager's practice driver pick";
    case Hook::grid_place:
        return "RaceSim's place on the grid";
    case Hook::registrar:
        return "RaceGUIEvents::RegisterEvents";
    case Hook::advance_handler:
        return "ManagementGUIEvents::OnAdvanceToNextEvent";
    case Hook::advance_days:
        return "GameEventManager::AdvanceDays";
    case Hook::day_end:
        return "AITeamsManager::ProcessEvent_DayEnd";
    case Hook::can_advance_day:
        return "CanAdvanceDay";
    case Hook::stage_proceed:
        return "RaceWeekendManager::StageProceed";
    case Hook::ai_team_filter:
        return "BuildAITeamList's filter";
    case Hook::ai_setup:
        return "RaceAIStrategist::Setup";
    case Hook::team_data_build:
        return "GetTeamData's team data build";
    case Hook::team_row_copy:
        return "the team row getter's copy";
    case Hook::track_guard:
        return "the circuit info builder's TrackDataMap load";
    case Hook::shot_last:
        return "the cinematic's last shot check";
    case Hook::shot_last_again:
        return "the cinematic's second last shot check";
    case Hook::shot_tail:
        return "the cinematic's last shot teardown read";
    case Hook::track_entry:
        return "the TrackDataMap getter";
    case Hook::track_fallback_data:
        return "the sim's track data getter";
    case Hook::track_fallback_autogen:
        return "the sim's autogenerated track data getter";
    case Hook::sql_guard:
        return "the SQL step loop's statement holder load";
    case Hook::string_guard:
        return "the string variant constructor";
    case Hook::preseason_start:
        return "the pre-season start";
    case Hook::preseason_settings:
        return "the settings of the pre-season start";
    case Hook::preseason_sponsors:
        return "the sponsor reset of the pre-season start";
    case Hook::preseason_sponsors_quiet:
        return "the sponsor reset of a pre-season start without its popup";
    case Hook::board_long_term:
        return "the long-term board objectives of the pre-season start";
    case Hook::board_season:
        return "the season board objectives of the pre-season start";
    case Hook::heap_pop_rax:
        return "the allocator's first free-list pop";
    case Hook::heap_pop_rsi:
        return "the allocator's second free-list pop";
    case Hook::heap_owner:
        return "the allocator's owner query";
    case Hook::heap_pop_rax2:
        return "the allocator's refill free-list pop";
    case Hook::heap_free_fast:
        return "the allocator's fast free";
    case Hook::heap_free_slow:
        return "the allocator's slow free";
    case Hook::car_setup:
        return "CarActor_Setup";
    case Hook::car_da_load:
        return "CarActor_Setup's car data asset load";
    }
    return "?";
}

void Live::start(Platform *platform, const std::map<std::string, RowResult> &rows, CapabilityTable &table, Emit emit,
                 const std::function<void(const std::string &)> &log, std::string build)
{
    p_ = platform;
    attempted_.clear();
    tick_hooked_ = gate_final_ = false;
    state_on_ = false;
    {
        std::lock_guard<std::mutex> lock(rows_m_);
        rows_ = rows;
    }
    table_ = &table;
    table_mut_ = &table;
    emit_ = std::move(emit);
    log_ = log;
    team_guard_.set_log(log);
    fallback_.set_log(log);
    build_ = std::move(build);
    auto digits = std::find_if(build_.begin(), build_.end(), [](char c) { return c >= '0' && c <= '9'; });
    version_ = std::string(digits, std::find(digits, build_.end(), ' '));
    puppet_.set_build(version_);
    install_hooks("");
}

void Live::rows_resolved(const std::map<std::string, RowResult> &rows)
{
    {
        std::lock_guard<std::mutex> lock(rows_m_);
        for (const auto &[id, r] : rows)
            rows_[id] = r;
    }
    if (table_mut_)
        install_hooks(" (after its row resolved late)");
}

void Live::capabilities_changed()
{
    if (table_mut_)
        install_hooks(" (at the first call)");
}

void Live::install_hooks(const char *when)
{
    const bool first = !*when;
    std::lock_guard<std::mutex> installing(install_m_);
    CapabilityTable &table = *table_mut_;
    if (!tick_hooked_)
        state_rows_ = {row("ue.guobjectarray"), row("ue.name_pool"), row("ue.gengine"), row("game.db.get_day")};
    for (const auto &n : needs()) {
        if (attempted_.count(n.hook))
            continue;
        std::vector<std::string> caps;
        for (const auto &[name, s] : table.all())
            if (n.caps.empty() ? !standalone(name) : std::find_if(n.caps.begin(), n.caps.end(), [&](const char *c) {
                                                         return name == c;
                                                     }) != n.caps.end())
                caps.push_back(name);
        bool wanted = false;
        for (const auto &c : caps)
            wanted = wanted || table.status(c).ok();
        if (!wanted)
            continue;
        attempted_.insert(n.hook);
        auto it = rows_.find(n.row);
        std::string why;
        if (!p_)
            why = "no game to hook";
        else if (it == rows_.end() || !it->second.why.empty())
            why = n.row;
        else if (n.hook == Hook::ai_team_filter && it->second.address != row("career.humans.ai_team_filter"))
            why = "the lea does not load career.humans.ai_team_filter";
        else if (at_site(n.hook))
            why = p_->hook(n.hook, it->second.site, it->second.address, it->second.thunk);
        else
            why = p_->hook(n.hook, it->second.address, 0, it->second.thunk);
        if (why.empty()) {
            log_("hook " + std::string(hook_name(n.hook)) + ": in" + when);
            tick_hooked_ = tick_hooked_ || n.hook == Hook::engine_tick;
            continue;
        }
        log_("hook " + std::string(hook_name(n.hook)) + ": not in (" + why + "); off: the capabilities that need it");
        for (const auto &c : caps)
            if (table.status(c).ok())
                table.set_unavailable(c, "hook " + std::string(hook_name(n.hook)) + ": " + why);
    }
    race_read_ = table.status("race.read").ok();
    session_setup_ = table.status("race.control.session_setup").ok();
    writes_ok_ = p_ && table.status("race.puppet.writes").ok();
    rate_at_ = p_ ? recording::rate_offset(*p_, row("race.puppet.rate")) : 0;
    if (writes_ok_ && !rate_at_) {
        writes_ok_ = false;
        table.set_unavailable("race.puppet.writes", "race.puppet.rate: its operand is not an offset into the sim");
        log_("race.puppet.writes: off, race.puppet.rate's operand is not an offset into the sim");
    }
    recorder_.set_rate_at(rate_at_);
    puppet_.set_rate_at(rate_at_);
    puppet_.set_grow(row("race.puppet.records_grow"));
    puppet_.set_tyres(p_ && table.status("race.puppet.tyres").ok());
    puppet_.set_grow_laps(row("race.puppet.laps_grow"));
    if (!gate_final_) {
        auto it = rows_.find("race.gate.stage_proceed");
        bool control = table.status("race.control").ok();
        std::string gate_why;
        if (!p_)
            gate_why = "no game to hook";
        else if (!control)
            gate_why = "race.control is off";
        else if (it == rows_.end() || !it->second.why.empty())
            gate_why = "race.gate.stage_proceed";
        else
            gate_why = p_->hook(Hook::stage_proceed, it->second.address, 0, it->second.thunk);
        gate_hooked_ = gate_why.empty();
        gate_final_ = control || !p_;
        if (first || control)
            log_(gate_hooked_ ? std::string("hook RaceWeekendManager::StageProceed: in (race.gate)")
                              : "hook RaceWeekendManager::StageProceed: not in (" + gate_why + "); race.gate is unavailable");
    }
    if (writes_ok_ && attempted_.insert(Hook::grid_place).second) {
        const uintptr_t at = row("race.grid.place");
        const std::string why = at ? p_->hook(Hook::grid_place, at, 0, false) : "race.grid.place";
        log_("hook " + std::string(hook_name(Hook::grid_place)) + (why.empty() ? ": in" : ": not in (" + why + ")"));
    }
    if (!attempted_.count(Hook::car_da_load) && table.status("career.looks").ok()) {
        auto install = [&](Hook h, const char *id) {
            attempted_.insert(h);
            auto it = rows_.find(id);
            std::string why;
            if (!p_)
                why = "no game to hook";
            else if (it == rows_.end() || !it->second.why.empty())
                why = id;
            else if (at_site(h))
                why = p_->hook(h, it->second.site, it->second.address, it->second.thunk);
            else
                why = p_->hook(h, it->second.address, 0, it->second.thunk);
            log_("hook " + std::string(hook_name(h)) +
                 (why.empty() ? std::string(": in (career.looks)")
                              : ": not in (" + why + "); career.looks writes the class defaults for it instead"));
            return why.empty();
        };
        car_da_hooked_ = install(Hook::car_da_load, "car.setup.da_call");
        if (car_da_hooked_)
            tryload_ = row("car.setup.da_call");
        car_setup_hooked_ = tryload_ && install(Hook::car_setup, "car.setup.func");
    }
    Status game = table.status("game");
    game_queue().set_available(tick_hooked_ && game.ok(), tick_hooked_ ? std::string() : game.reason);
    if (!state_on_)
        state_on_ = tick_hooked_ && game.ok() && p_ && table.check_ready(SWOFTY_F1M_CAP_GAME, "state").ok();
    if (!state_on_ && render_check_allowed_ && !render_check_unstarted_said_ && log_) {
        render_check_unstarted_said_ = true;
        log_("render data check: not started: state reading is off");
    }
}

void Live::poll_state()
{
    int64_t now = now_ms();
    if (now - last_poll_ms_ < STATE_POLL_MS)
        return;
    last_poll_ms_ = now;
    GameState s = read_state(*p_, state_rows_, false);
    saves_of_ = s.save_handler;
    // The day is asked of the game until it is known; day ends move it after that.
    if (s.career_loaded && s.db_here) {
        std::unique_lock<std::mutex> lock(m_);
        if (!day_) {
            lock.unlock();
            const auto day = read_state(*p_, state_rows_, true).day;
            lock.lock();
            if (day && *day > 0)
                day_ = day;
        }
    }
    if (s.career_loaded)
        watch_career(s.save_handler);
    if (s.career_loaded)
        watch_humans(s.save_handler);
    GameState was;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (s.same(state_))
            return;
        was = state_;
        state_ = s;
        if (!s.career_loaded)
            day_.reset();
        s.day = day_;
    }
    if (s.weekend_stage)
        std::erase_if(start_fuel_, [&](const auto &f) { return f.second.stage != *s.weekend_stage; });
    if (s.screen == Screen::main_menu || s.screen == Screen::career) {
        start_fuel_.clear();
        puppet_.left();
        handlers_ = checked_sim_ = 0;
    }
    std::string json = state_json(s, build_);
    crash::note_state(screen_name(s.screen), static_cast<int32_t>(s.session_state.value_or(-1)));
    if (log_)
        log_("state (engine tick " + std::to_string(ticks_) + "): " + json);
    if (!emit_)
        return;
    emit_(SWOFTY_F1M_EVENT_STATE_CHANGED, json);
    if (s.career_loaded != was.career_loaded)
        emit_(s.career_loaded ? SWOFTY_F1M_EVENT_CAREER_LOADED : SWOFTY_F1M_EVENT_CAREER_UNLOADED, json);
    if (s.weekend_stage && s.weekend_stage != was.weekend_stage)
        emit_(SWOFTY_F1M_EVENT_WEEKEND_STAGE_CHANGED, "{\"weekend_stage\":" + std::to_string(*s.weekend_stage) + "}");
    if (s.in_session() != was.in_session())
        emit_(s.in_session() ? SWOFTY_F1M_EVENT_SESSION_STARTED : SWOFTY_F1M_EVENT_SESSION_ENDED, json);
}

Status Live::game_state(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        GameState s = read_state(*p_, state_rows_, true);
        {
            std::lock_guard<std::mutex> lock(m_);
            if (s.day)
                day_ = s.day;
            else if (s.career_loaded)
                s.day = day_;
        }
        done(Status::good(), state_json(s, build_));
    });
}

std::string Live::last_state()
{
    std::lock_guard<std::mutex> lock(m_);
    GameState s = state_;
    s.day = day_;
    return state_json(s, build_);
}

void Live::check_render_data()
{
    if (!p_ || !log_ || !render_check_allowed_)
        return;
    if (!render_check_started_) {
        render_check_started_ = true;
        render_check_.start(*p_, row("ue.ism.render_data_table"), log_);
    }
    if (!render_check_.on())
        return;
    std::optional<int64_t> stage;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (state_.screen == Screen::race_weekend)
            stage = state_.weekend_stage;
    }
    render_check_.tick(*p_, Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")), stage, log_);
}

void Live::on_engine_tick(float delta)
{
    if (ticks_++ == 0 && p_) {
        game_thread_ = p_->thread_id();
        crash::context().game_thread.store(game_thread_.load(), std::memory_order_relaxed);
        if (log_)
            log_("engine tick: first call, on thread " + std::to_string(game_thread_.load()));
        if (auto line = p_->reserve_stack(); !line.empty() && log_)
            log_(line);
    }
    if (int64_t now = now_ms(); p_ && load_.frame(now)) {
        auto line = load_.line(now, {p_->process_cpu_us(), bridge_cpu_us});
        if (line && log_)
            log_(*line);
    }
    if (looks_ && delta > looks::HITCH_SECONDS)
        looks_->hitch(now_ms());
    game_queue().drain();
    if (p_ && autosave_.active())
        follow_autosave();
    if (p_)
        tell_hold();
    if (lost_ && !autosave_.foreign())
        lost_ = false;
    // Every new page says it again, for as long as that career is in the game.
    if (lost_ && !career_busy_ && page_conn_ && page_conn_ != failed_told_)
        tell_failed(false);
    if (gate_held_ && now_ms() - gate_since_ms_ > GATE_MAX_HOLD_MS)
        release_gate_now("the hold ran past its limit (watchdog)", false);
    check_hold();
    if (state_on_) {
        poll_state();
        follow_save();
        check_render_data();
    }
    if (puppet_.finishing())
        puppet_.follow_finish(*p_, read_state(*p_, state_rows_, false).weekend, now_ms());
    hold_guest_save();
    hand_out_events();
    tell_weather();
    show_weather();
    show_restart();
    follow_host_rate();
    report_replay();
    follow_stand();
    // The game may tick no session at all while it stands.
    if (uintptr_t shown = p_ ? sim() : 0)
        report_standing(shown);
    report_feed();
    report_battery();
    if (p_ && log_) {
        follow_press();
        follow_fuel();
    }
    poll_settled();
    poll_in_place();
    poll_slot();
    if (now_ms() - memory_at_ms_ >= MEMORY_LINE_MS)
        log_memory("running");
    if (looks_ && (looks_->pending() || looks_->following()) && !advancing(event_manager()))
        looks_->tick(now_ms());
    if (rules_)
        rules_->tick(now_ms());
    if (int64_t now = now_ms(); p_ && frame_limit_.due(now))
        frame_limit_.tick(*p_, Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")), row("ue.process_event"),
                          read_state(*p_, state_rows_, false).world, now, log_);
    bool on;
    {
        std::lock_guard<std::mutex> lock(m_);
        on = advance_.on && advance_.started;
    }
    if (on && !advancing(event_manager()))
        finish_advance(nullptr);
}

// Whether the host's may be written into the session `sim` runs. Each session is checked once it has a finished second and
// computes nothing; the game runs the next one in the same sim, from second 0. What does not fit may be a session the game
// is still setting up or taking down: nothing goes in until it fits, and live goes off only when the session has run on and
// still does not: it finished a few more seconds, however far each took its clock, or stood there for a few more looks if it
// shows the host's and so never runs on by itself, and some time went by as well.
bool Live::check_session(uintptr_t sim)
{
    if (!p_ || !sim || !writes_ok_ || puppet_.barred())
        return false;
    unsigned second = recording::published(*p_, sim);
    if (sim != checked_sim_ || second < checked_second_ || !second || puppet_.drops() != checked_drops_)
        checked_ok_ = doubt_ = false;
    checked_drops_ = puppet_.drops();
    checked_sim_ = sim;
    checked_second_ = second;
    // Nor does anything go into one with a finished second that has not passed yet.
    puppet_.hold(second && !checked_ok_);
    if (checked_ok_ || !second || !recording::idle(*p_, sim))
        return checked_ok_;
    std::string why = recording::session_problem(*p_, sim, rate_at_);
    if (why.empty()) {
        puppet_.hold(false);
        return checked_ok_ = true;
    }
    why += " of the running session is not laid out as expected";
    if (uint8_t state = 0; !p_->get(sim + sim::SESSION_TYPE, &state) || state == recording::STATE_OVER) {
        doubt_ = false;
        return false;
    }
    if (!std::exchange(doubt_, true)) {
        doubt_second_ = second;
        doubt_since_ms_ = doubt_look_ms_ = now_ms();
        doubt_looks_ = 0;
        if (log_)
            log_("race.puppet: nothing is written yet, " + why);
        return false;
    }
    const int64_t now = now_ms();
    if (puppet_.attached() ? now - doubt_look_ms_ >= doubt_ms_ / DOUBT_LOOKS / 2 : second != doubt_second_) {
        doubt_second_ = second;
        doubt_look_ms_ = now;
        doubt_looks_++;
    }
    if (doubt_looks_ < DOUBT_LOOKS || now - doubt_since_ms_ < doubt_ms_)
        return false;
    writes_ok_ = false;
    puppet_.bar("live is off until the game starts again: " + why);
    table_mut_->set_unavailable("race.puppet.writes", why);
    if (log_)
        log_("race.puppet.writes: off, " + why);
    return false;
}

void Live::on_race_tick(uintptr_t sim)
{
    last_tick_ms_ = now_ms();
    ticked_sim_ = sim;
    if (p_)
        puppet_.ticked(*p_, sim);
    old_laps_go();
    const bool sound = check_session(sim);
    if (p_)
        puppet_.top_up(*p_, sim);
    if (sound)
        show_practice(sim);
    // With a room but nothing of the host's in it yet, this race is still the player's own.
    if (sound && puppet_.shows(sim))
        show_laps(sim);
    if (sound && puppet_.shows(sim))
        show_stints(sim);
    else if (p_ && race_read_ && shares_stints() && !puppeted())
        stints_out_.see(*p_, sim);
    report_standing(sim);
    if (!race_read_ || !p_ || !emit_)
        return;
    if (int64_t now = now_ms(); now - last_pose_ms_ >= POSE_INTERVAL_MS && fields_missing().empty()) {
        last_pose_ms_ = now;
        emit_(SWOFTY_F1M_EVENT_RACE_POSE, poses_json(*p_, sim));
    }
    bool records = writes_ok_ && controlled_ && !puppeted() && fields_missing().empty(),
         fresh = records && recorder_.see(*p_, sim);
    float second = 0;
    if (!p_->get(sim + sim::SECOND, &second) || (second == last_second_ && !fresh))
        return;
    last_second_ = second;
    keep_drivers(sim);
    // The step after a finished second: that one's frame went out as it finished.
    if (records && !fresh && recorder_.last() && float(recorder_.last()) + 1 >= second)
        return;
    std::string recorded, known, spoken, happened, laps, stints;
    const auto who = driving(sim);
    if (fresh) {
        recorded = recorder_.frame(*p_, sim, weekend_stage(), version_);
        if (shares_knowledge())
            known = knowledge_.due(*p_, sim, command_handlers(), who, now_ms());
        if (const std::string bad = knowledge_.problem(); !bad.empty() && log_)
            log_("race.puppet: what practice taught the other players' cars is not sent for the rest of this session: " + bad);
        if (shares_feedback())
            spoken = feedback_.due(*p_, sim, command_handlers(), who, now_ms());
        if (const std::string bad = feedback_.problem(); !bad.empty() && log_)
            log_("race.puppet: what the drivers say of the set-ups of the other players' cars is not sent for the rest of this "
                 "session: " +
                 bad);
        if (shares_events())
            happened = events_out_.due(*p_, sim);
        if (shares_laps())
            laps = laps_.due(*p_, sim, who);
        if (const std::string bad = laps_.problem(); !bad.empty() && log_)
            log_("race.puppet: the laps of the other players' cars are not sent for the rest of this session: " + bad);
        if (shares_stints())
            stints = stints_out_.due();
    }
    std::string frame = frame_json(*p_, sim, who, fields_missing(), recorded, command_handlers());
    if (!known.empty())
        frame.insert(frame.size() - 1, ",\"knowledge\":" + known);
    if (!spoken.empty())
        frame.insert(frame.size() - 1, ",\"feedback\":" + spoken);
    if (!happened.empty())
        frame.insert(frame.size() - 1, ",\"events\":" + happened);
    if (!laps.empty())
        frame.insert(frame.size() - 1, ",\"laps\":" + laps);
    if (!stints.empty())
        frame.insert(frame.size() - 1, ",\"stints\":" + stints);
    emit_(SWOFTY_F1M_EVENT_RACE_TICK, frame);
}

bool Live::shares_events() const { return table_ && table_->status("race.puppet.events").ok(); }

void Live::on_race_event(uintptr_t event)
{
    if (!p_ || (game_thread_ && p_->thread_id() != game_thread_) || !writes_ok_ || !controlled_ || puppeted() || !shares_events())
        return;
    const uintptr_t at = sim();
    if (!at)
        return;
    events_out_.saw(*p_, at, event, [&](uint8_t car) {
        const auto who = driving(at);
        const auto it = who.find(car);
        return it != who.end() && it->second != Controller::ai && !orders::own_car(*p_, at, car);
    });
}

void Live::take_events(const std::string &frame, int64_t shown)
{
    if (!shares_events())
        return;
    std::string why;
    events_in_.take(*p_, sim(), frame, shown, &why);
    if (!why.empty() && why != events_why_ && log_)
        log_("race.puppet: what happened in the host's race is not taken: " + why);
    if (!why.empty())
        events_why_ = why;
}

void Live::hand_out_events()
{
    if (!puppet_.on() || !puppet_.attached())
        return;
    const auto jumped = puppet_.jumped();
    if (!events_in_.waiting())
        return;
    if (const int64_t now = now_ms(); now - messages_since_ms_ >= 1000) {
        messages_since_ms_ = now;
        messages_shown_ = 0;
    }
    std::optional<events::Jump> jump;
    if (jumped) {
        jump = {jumped->first, jumped->second};
        messages_shown_ = 0;
    }
    for (const auto &[e, told, shown] : events_in_.reached(
             puppet_.feed().second, jump, events::MAX_MESSAGES - std::min(messages_shown_, events::MAX_MESSAGES))) {
        for (const auto &use : event_uses_)
            use(e);
        if (told)
            show_message(e);
        if (shown)
            list_replay(e);
    }
}

bool Live::shares_replays() const { return !replays_off_ && table_ && table_->status("race.puppet.replays").ok(); }

uintptr_t Live::replay_manager() { return replay::manager(*p_, read_state(*p_, state_rows_, false).comms, sim()); }

void Live::list_replay(const events::Event &e)
{
    if (!shares_replays())
        return;
    if (!std::exchange(replay_looked_, true))
        replay_function_ = Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool"))
                               .find_function("RaceSimReplayManager", "OnRaceSimEventReceived");
    const uintptr_t to = replay_manager();
    uintptr_t ret = 0;
    alignas(16) auto raw = events::raw_of(e);
    const char *why = !replay_function_ ? "the game's function for them is not there"
                      : !to             ? "the race weekend's replays are not there"
                      : !p_->call(row("ue.process_event"), to, replay_function_, reinterpret_cast<uintptr_t>(raw.data()), &ret)
                          ? "the game's function for them faulted"
                          : "";
    if (*why && why != replays_why_ && log_)
        log_(std::string("race.puppet: the host's race gives this game no replays: ") + why);
    replays_why_ = why;
}

void Live::report_replay()
{
    // A clip that began later here than on the host ends later too: once the host's seconds stop, its end may never come.
    if (p_ && puppet_.shows(sim()) && puppet_.spent(*p_))
        if (const uintptr_t from = replay_manager(); replay::plays_on(*p_, from))
            cut_.now(*p_, from);
    const bool shares = p_ && shares_replays() && (controlled_ || puppet_.on());
    if (!p_ || (!shares && !replay_on_ && !cut_.pending())) {
        puppet_.replays(false);
        return;
    }
    const uintptr_t from = replay_manager();
    const bool up = replay::shows(*p_, from), on = up && shares;
    puppet_.replays(on);
    if (!up)
        cut_.put_back(*p_, from);
    if (on == replay_on_) {
        replay_asked_ = replay_asked_ && on;
        return;
    }
    const auto clip = replay::current(*p_, from);
    if (on && !clip)
        return;
    replay_on_ = on;
    swofty::json::Object o;
    o["on"] = on;
    o["asked"] = on ? replay_asked_ : std::exchange(replay_asked_, false);
    if (clip) {
        o["type"] = static_cast<int64_t>(clip->type);
        o["car"] = static_cast<int64_t>(clip->car);
        o["other"] = static_cast<int64_t>(clip->other);
        o["second"] = static_cast<double>(clip->second);
    }
    if (emit_)
        emit_(REPLAY_EVENT, swofty::json::dump(swofty::json::Value(std::move(o))));
}

Status Live::replay_play(std::string_view json, Done done)
{
    swofty::json::Error err;
    const auto args = swofty::json::parse(json, &err);
    const auto byte = [&](const char *name, uint8_t *out) {
        const auto *v = err.ok() && args.is_object() ? args.find(name) : nullptr;
        if (!v || !v->is_int() || v->as_int() < 0 || v->as_int() > 0xff)
            return false;
        *out = static_cast<uint8_t>(v->as_int());
        return true;
    };
    replay::Clip like;
    const auto *second = err.ok() && args.is_object() ? args.find("second") : nullptr;
    if (!byte("type", &like.type) || !byte("car", &like.car) || !byte("other", &like.other) || !second || !second->is_number() ||
        !(second->as_double() >= 0 && second->as_double() <= double(recording::MAX_SECOND)))
        return Status::refused("replay takes {\"type\": n, \"car\": n, \"other\": n, \"second\": <when>}");
    like.second = static_cast<float>(second->as_double());
    if (!p_)
        return Status::unavailable("hooks");
    if (!shares_replays())
        return table_ && !replays_off_ ? table_->status("race.puppet.replays") : Status::refused("the room's replays are off");
    return game_queue().post([this, like, done = std::move(done)] {
        const uintptr_t from = replay_manager();
        const auto index = replay::find(*p_, from, like);
        uintptr_t ret = 0;
        if (replay::shows(*p_, from)) {
            done(Status::refused("a replay is on this game's screen already"), {});
            return;
        }
        if (!index) {
            done(Status::refused("this game has no replay of that"), {});
            return;
        }
        if (!puppet_.on() && user_paused(sim()).value_or(false)) {
            done(Status::refused("this game is paused, which would hold the replay too"), {});
            return;
        }
        // The pause it stands with would hold the replay too.
        puppet_.replays(true);
        follow_stand();
        replay_asked_ = true;
        const bool ran = p_->call(row("race.puppet.replay_play"), from, static_cast<uintptr_t>(*index), replay::PLAIN, &ret);
        if (!ran || !replay::shows(*p_, from)) {
            replay_asked_ = false;
            puppet_.replays(false);
            done(ran ? Status::refused("the game did not take the replay") : Status::failed("the game's replay function faulted"),
                 {});
            return;
        }
        report_replay();
        done(Status::good(), {});
    });
}

Status Live::replay_stop(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        const uintptr_t from = replay_manager();
        const bool on = replay::shows(*p_, from);
        done(!on || cut_.now(*p_, from) ? Status::good() : Status::failed("the replay on screen does not read"), {});
    });
}

Status Live::replays(bool on, uint64_t conn)
{
    replays_off_ = !on;
    replays_conn_ = on ? 0 : conn;
    return Status::good();
}

// The game's own message of what happened in the host's race. Without the pause filter in, one could hold the guest's game.
void Live::show_message(const events::Event &e)
{
    if (messages_off_ || !messages_allowed_ || !events::has_message(e.type) || !table_->status("race.control").ok() ||
        messages_shown_ >= events::MAX_MESSAGES)
        return;
    messages_shown_++;
    const std::string why = events::show(*p_, row("race.puppet.events"), read_state(*p_, state_rows_, false).comms, sim(), e);
    if (!log_)
        return;
    if (why.empty() && !std::exchange(messages_told_, true))
        log_("race.puppet: the game tells what happens in the host's race");
    if (!why.empty() && why != messages_why_)
        log_("race.puppet: what happened in the host's race is not told: " + why);
    if (!why.empty())
        messages_why_ = why;
}

Status Live::weather(bool on, uint64_t conn)
{
    weather_off_ = !on;
    weather_conn_ = on ? 0 : conn;
    return Status::good();
}

void Live::tell_weather()
{
    const int64_t now = now_ms();
    if (!p_ || !log_ || now - weather_look_ms_ < WEATHER_LOOK_MS || !fields_missing().empty())
        return;
    weather_look_ms_ = now;
    const uintptr_t at = sim();
    const bool guest = puppet_.on() && puppet_.shows(at);
    if (!guest && (!writes_ok_ || !controlled_ || puppeted()))
        return;
    const std::string plan = weather::plan(*p_, at);
    if (plan.empty() || plan == weather_plan_)
        return;
    weather_plan_ = plan;
    log_(std::string("race.puppet: the weather this game made as ") + (guest ? "a guest: " : "the host: ") + plan);
}

void Live::show_weather()
{
    const uintptr_t at = p_ && puppet_.on() && puppet_.attached() ? sim() : 0;
    if (!at || !puppet_.shows(at) || puppet_.shows_replay() || puppet_.finish_asked() || weather_off_ || !table_ ||
        !table_->status("race.puppet.weather").ok())
        return;
    if (at != weather_sim_ || puppet_.pairing() != weather_pairing_) {
        weather_sim_ = at;
        weather_pairing_ = puppet_.pairing();
        weather_.reset();
    }
    if (const std::string why = weather_.follow(*p_, at, row("race.puppet.weather")); !why.empty() && log_)
        log_("race.puppet: the weather on this game's page stays as the session began: " + why);
}

Status Live::messages(bool on, uint64_t conn)
{
    messages_off_ = !on;
    messages_conn_ = on ? 0 : conn;
    return Status::good();
}

void Live::on_host_event(std::function<void(const events::Event &)> use) { event_uses_.push_back(std::move(use)); }

bool Live::shares_knowledge() const { return !known_.off && table_ && table_->status("race.puppet.knowledge").ok(); }

bool Live::shares_feedback() const
{
    return !known_.off && !spoken_.off && table_ && table_->status("race.puppet.feedback").ok();
}

void Live::take_taught(Taught *t, bool shares, const std::string &frame)
{
    if (!shares || t->stopped == puppet_.pairing() || frame.find('"' + std::string(t->key) + '"') == std::string::npos)
        return;
    if (t->pairing != puppet_.pairing())
        t->why.clear();
    t->frame = frame;
    t->pairing = puppet_.pairing();
}

// With a room but nothing of the host's in it yet, or with the host in another session, this one is still the player's own.
void Live::show_taught(Taught *t, bool shares, uintptr_t sim, const std::function<knowledge::Shown(const std::string &)> &show)
{
    if (t->pairing != puppet_.pairing())
        t->frame.clear();
    if (t->frame.empty() || !shares || !puppet_.on() || !puppet_.shows(sim) || puppet_.replaced(*p_, sim) || puppet_.host_ahead())
        return;
    const auto [changed, why, bad] = show(std::exchange(t->frame, {}));
    if (!bad.empty())
        t->stopped = puppet_.pairing();
    if (!log_)
        return;
    const std::string what = "race.puppet: " + std::string(t->what);
    if (!bad.empty())
        log_(what + " the player's own cars is not shown for the rest of this session: " + bad);
    if (changed && !std::exchange(t->told, true))
        log_(what + " the player's own cars follows the host's game");
    if (!why.empty() && why != t->why)
        log_(what + " one of the player's own cars is not shown: " + why);
    if (!why.empty())
        t->why = why;
}

Status Live::keep_near(bool on, uint64_t conn)
{
    puppet_.keep_near(on);
    far_conn_ = on ? 0 : conn;
    return Status::good();
}

void Live::take_practice(const std::string &frame)
{
    take_taught(&known_, shares_knowledge(), frame);
    take_taught(&spoken_, shares_feedback(), frame);
}

void Live::show_practice(uintptr_t sim)
{
    show_taught(&known_, shares_knowledge(), sim,
                [&](const std::string &frame) { return knowledge::show(*p_, sim, command_handlers(), frame, host_sets_up()); });
    show_taught(&spoken_, shares_feedback(), sim,
                [&](const std::string &frame) { return feedback::show(*p_, sim, command_handlers(), frame); });
}

Status Live::Taught::turn(bool on, uint64_t by)
{
    off = !on;
    conn = on ? 0 : by;
    return Status::good();
}

void Live::Taught::closed(uint64_t by)
{
    if (conn.compare_exchange_strong(by, 0))
        off = false;
}

Status Live::knowledge(bool on, uint64_t conn) { return known_.turn(on, conn); }

Status Live::feedback(bool on, uint64_t conn) { return spoken_.turn(on, conn); }

void Live::say_problem()
{
    if (std::string why = puppet_.problem(); !why.empty() && log_)
        log_("race.puppet: " + why);
}

Status Live::host_state(bool on, uint64_t conn)
{
    puppet_.follow_state(on);
    state_conn_ = on ? 0 : conn;
    return Status::good();
}

Status Live::hold_start(bool on, uint64_t conn, bool renews)
{
    puppet_.hold_start(on, renews);
    start_conn_ = on ? conn : 0;
    return Status::good();
}

Status Live::restart_camera(bool on, uint64_t conn)
{
    restart_conn_ = on ? conn : 0;
    restart_on_ = on;
    return Status::good();
}

void Live::show_restart()
{
    if (!restart_on_)
        return restart_.leave();
    if (!p_ || !table_ || !table_->status("race.puppet.restart_camera").ok())
        return;
    const uintptr_t s = sim();
    const bool live = puppet_.on() && puppet_.shows(s) && !puppet_.barred() && !puppet_.shows_replay() && !puppet_.finish_asked();
    restart_.follow(*p_, row("race.puppet.restart"), s, puppet_.pairing(), live, [this](const std::string &line) {
        if (log_)
            log_(line);
    });
}

float Live::race_delta(uintptr_t sim, float delta)
{
    if (!p_ || (game_thread_ && p_->thread_id() != game_thread_))
        return delta;
    delta = puppet_.advance(*p_, sim, delta);
    say_problem();
    return delta;
}

void Live::report_standing(uintptr_t sim)
{
    if (!race_read_ || !p_ || !emit_ || !rate_at_ || !controlled_ || puppeted()) {
        standing_told_.clear();
        return;
    }
    float clock = 0, top = 0, rate = 0;
    uint8_t state = 0;
    if (!p_->get(sim + recording::CLOCK, &clock) || !p_->get(sim + recording::CLOCK_MAX, &top) ||
        !p_->get(sim + rate_at_, &rate) || !p_->get(sim + sim::SESSION_TYPE, &state))
        return;
    const int64_t now = now_ms();
    // A stutter of the whole game says nothing of its session.
    const bool stuttered = now - std::exchange(looked_ms_, now) > STANDS_MS / 2;
    if (clock != std::exchange(standing_clock_, clock) || !moved_at_ms_ || stuttered)
        moved_at_ms_ = now;
    const uintptr_t layers_at = sim + rate_at_ - LAYERS_BEFORE_RATE;
    const bool finished = recording::published(*p_, sim) > 0, under_way = finished && state != recording::STATE_OVER,
               replay = clock < top - REPLAY_BEHIND && layer_scale(*p_, layers_at, PAUSE_REPLAY).value_or(-1) >= 0;
    bool on = under_way && (rate == 0 || replay || now - moved_at_ms_ >= STANDS_MS);
    // Before its first second a session stands only when a layer holds it. One that loads is in neither state (1 runs, 2
    // stands before a race's lights), or has not ticked yet.
    const bool starts = !finished && sim == ticked_sim_ && (state == 1 || state == 2) && rate == 0;
    swofty::json::Array layers;
    if (on || starts)
        for (uint8_t layer = 0; layer < PAUSE_LAYERS; layer++) {
            const auto scale = layer_scale(*p_, layers_at, layer);
            if (scale && (*scale == 0 || (layer == PAUSE_REPLAY && *scale > 0)))
                layers.emplace_back(static_cast<int64_t>(layer));
        }
    on = on || (starts && !layers.empty());
    swofty::json::Object o;
    o["on"] = on;
    o["layers"] = std::move(layers);
    o["replay"] = under_way && replay;
    if (on)
        o["clock"] = static_cast<double>(std::max({clock, top, 0.0f}));
    std::string told = swofty::json::dump(swofty::json::Value(std::move(o)));
    if (told == standing_told_)
        return;
    standing_told_ = std::move(told);
    emit_(STANDING_EVENT, standing_told_);
}

bool Live::shares_laps() const { return !laps_off_ && table_ && table_->status("race.puppet.laps").ok(); }

void Live::old_laps_go()
{
    if (std::exchange(pages_drops_, puppet_.drops()) != puppet_.drops())
        pages_.forget();
}

void Live::show_laps(uintptr_t sim)
{
    if (!shares_laps())
        return;
    pages_.follow(*p_, sim, command_handlers(),
                  {row("race.puppet.laps"), row("race.puppet.stint_plan"), row("race.puppet.stint")}, saved_laps_);
    if (!log_)
        return;
    if (pages_.points() && !std::exchange(laps_told_, true))
        log_("race.puppet: the lap graph of the player's own cars follows the host's game");
    if (pages_.stints() != stints_told_)
        log_("race.puppet: stints of the player's own cars begun after a stop in the host's game: " +
             std::to_string(stints_told_ = pages_.stints()));
    if (const std::string why = pages_.problem(); !why.empty())
        log_("race.puppet: laps or stops of the player's own cars are not shown: " + why);
}

bool Live::shares_stints() const { return !stints_off_ && table_ && table_->status("race.puppet.stints").ok(); }

void Live::show_stints(uintptr_t sim)
{
    if (!shares_stints() || puppet_.shows_replay() || puppet_.finish_asked() || puppet_.host_ahead())
        return;
    stints_.follow(*p_, sim, row("race.puppet.stints"));
    if (!log_)
        return;
    if (stints_.drawn() && !std::exchange(stints_drawn_told_, true))
        log_("race.puppet: the tyre history follows the host's game");
    if (const std::string why = stints_.problem(); !why.empty())
        log_("race.puppet: stints of the tyre history are not shown: " + why);
}

Status Live::tyres(bool on, uint64_t conn)
{
    puppet_.leave_tyres(!on);
    tyres_conn_ = on ? 0 : conn;
    return Status::good();
}

Status Live::stints(bool on, uint64_t conn)
{
    stints_off_ = !on;
    stints_conn_ = on ? 0 : conn;
    return Status::good();
}

Status Live::share_laps(bool on, uint64_t conn)
{
    laps_off_ = !on;
    laps_conn_ = on ? 0 : conn;
    return Status::good();
}

bool Live::on_sim_step(uintptr_t sim)
{
    if (!p_ || (game_thread_ && p_->thread_id() != game_thread_))
        return true;
    // The game's step moves the cars on, so the second that just finished is read before it.
    if (writes_ok_ && controlled_ && !puppeted())
        recorder_.see(*p_, sim);
    keep_drivers(sim);
    if (!start_tyres_.empty() && !orders::before_session(*p_, sim))
        start_tyres_.clear();
    check_session(sim);
    bool runs = puppet_.step(*p_, sim, weekend_stage());
    say_problem();
    return runs;
}

bool Live::feed_quiet(const recording::Puppet::Feed &f) const
{
    return std::string_view(f.state) == "showing" && now_ms() - second_at_ms_ > FEED_QUIET_MS;
}

// The session of a guest whose room is gone. One the game is ending goes on by itself.
bool Live::guest_left(const recording::Puppet::Feed &f) const
{
    int64_t at = left_at_ms_;
    std::string_view state(f.state);
    return at && now_ms() >= at && puppet_.attached() && !puppet_.on() && state != "ending" && state != "ended";
}

std::string Live::feed_json(const recording::Puppet::Feed &f) const
{
    using swofty::json::Value;
    swofty::json::Object o;
    o["state"] = std::string(f.state);
    o["why"] = std::string(f.why);
    o["on"] = puppet_.on();
    o["attached"] = puppet_.attached();
    o["second"] = static_cast<int64_t>(f.second);
    o["host_state"] = f.host_state ? Value(*f.host_state) : Value();
    o["ms_since_second"] = second_at_ms_ ? Value(now_ms() - second_at_ms_) : Value();
    o["quiet"] = feed_quiet(f);
    o["left"] = guest_left(f);
    return swofty::json::dump(Value(std::move(o)));
}

void Live::report_feed()
{
    auto f = puppet_.feed();
    std::string seen = std::string(f.state) + "|" + f.why + (feed_quiet(f) ? "|quiet" : "") + (guest_left(f) ? "|left" : "");
    if (seen == feed_seen_ || (feed_seen_.empty() && !puppet_.on() && !puppet_.attached()))
        return;
    feed_seen_ = std::move(seen);
    std::string json = feed_json(f);
    if (log_)
        log_("race.puppet: feed " + json);
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_RACE_PUPPET_FEED, json);
}

void Live::report_battery()
{
    if (!p_ || !log_ || (!puppeted() && !controlled_) || !fields_missing().empty())
        return;
    const uintptr_t at = sim();
    float clock = 0;
    if (!at || !p_->get(at + sim::SECOND, &clock) || !(clock >= 0) || clock > float(recording::MAX_SECOND))
        return;
    const auto second = static_cast<int64_t>(clock);
    if (at == battery_sim_ && second == battery_second_)
        return;
    if (at != battery_sim_ || second < battery_second_)
        battery_told_.clear();
    battery_sim_ = at;
    battery_second_ = second;
    const bool guest = puppeted();
    const auto who = guest ? std::map<uint8_t, Controller>() : driving(at);
    const unsigned cars = car_count(*p_, at);
    for (unsigned car = 0; car < cars; car++) {
        const bool own = orders::own_car(*p_, at, car);
        const auto it = who.find(static_cast<uint8_t>(car));
        if (!own && (it == who.end() || it->second == Controller::ai))
            continue;
        const auto b = battery(*p_, at, car);
        if (!b)
            continue;
        auto [told, first] = battery_told_.try_emplace(car, ToldBattery{b->lap, b->percent});
        told->second.lowest = std::min(told->second.lowest, b->percent);
        if (!first && told->second.lap == b->lap)
            continue;
        log_(std::string("race.battery: ") + (guest ? "guest" : "host") + ", second " + std::to_string(second) + ", car " +
             std::to_string(car) + (own ? ", own" : ", another player's") + ", lap " + std::to_string(b->lap) + ": " +
             std::to_string(b->percent) + " %, lowest since the last line " + std::to_string(told->second.lowest) +
             " %, ers mode " + std::to_string(b->mode));
        told->second = {b->lap, b->percent};
    }
}

Status Live::puppet_feed(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] { done(Status::good(), feed_json(puppet_.feed())); });
}

void Live::on_car_updated(uintptr_t actor)
{
    if (!p_)
        return;
    if (const std::string line = puppet_.car_updated(*p_, actor); !line.empty() && log_)
        log_(line);
}

std::optional<int64_t> Live::weekend_stage()
{
    std::lock_guard<std::mutex> lock(m_);
    return state_.weekend_stage;
}

uint8_t Live::on_controller_for(uint8_t car, bool, uint8_t game_value)
{
    std::lock_guard<std::mutex> lock(m_);
    if (car == 0) {
        applied_.clear();
        drivers_.session();
    }
    auto it = controllers_.cars.find(car);
    if (it == controllers_.cars.end())
        return game_value;
    applied_[car] = it->second;
    return controller_value(it->second, car);
}

uint8_t Live::on_start_tyre(uint8_t car, uint8_t game_value)
{
    if (!on_game_thread()) {
        if (!start_off_thread_.exchange(true) && log_)
            log_("race.control.start_tyres: the session is built on thread " + std::to_string(p_ ? p_->thread_id() : 0) +
                 ", not on the game thread " + std::to_string(game_thread_.load()) + ": the game picks every set");
        return game_value;
    }
    give_start_fuel(car);
    note_start_fuel(car);
    const auto ordered = start_tyres_.find(car);
    if (ordered == start_tyres_.end() || puppeted())
        return game_value;
    const uint8_t set = ordered->second;
    const uintptr_t s = sim();
    const auto has = s ? car_setup::stored(*p_, command_handlers(), car) : std::nullopt;
    if (!has || has->tyre_id != set || orders::own_car(*p_, s, car))
        return game_value;
    bool given = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        given = drivers_.take(*p_, s, controllers_.teams, car);
    }
    if (log_)
        log_("race.control.start_tyres: car " + std::to_string(car) +
             (given ? " starts on its set " + std::to_string(set) : ": the game picks its set, no player drives it"));
    return given ? set : game_value;
}

void Live::keep_start_fuel(uintptr_t sim, uint8_t car, float kg)
{
    if (!orders::before_session(*p_, sim))
        return;
    start_fuel_.erase(car);
    if (puppeted() || orders::own_car(*p_, sim, car))
        return;
    if (!std::isfinite(kg) || kg <= 0 || kg > grid::MAX_START_FUEL_KG)
        return;
    if (const auto stage = read_state(*p_, state_rows_, false).weekend_stage)
        start_fuel_[car] = {kg, *stage};
}

// The game builds a race with its own fuel in every car's stored set-up, and starts each car with what that holds.
void Live::give_start_fuel(uint8_t car)
{
    if (!p_ || puppeted())
        return;
    const GameState g = read_state(*p_, state_rows_, false);
    uintptr_t session = 0, entries = 0;
    uint8_t kind = 0;
    if (!g.sim || !p_->get(g.sim + sim::SESSION, &session) || !session || !p_->get(session + car_setup::STAGE, &kind) ||
        (kind != car_setup::RACE && kind != car_setup::SPRINT) || !remote_car(g.sim, car))
        return;
    int32_t number = -1;
    float has = 0;
    if (!p_->get(g.sim + grid::ENTRIES, &entries) || !entries)
        return;
    const uintptr_t entry = entries + car * grid::ENTRY_STRIDE;
    if (!p_->get(entry + grid::ENTRY_CAR, &number) || number != car || !p_->get(entry + grid::ENTRY_FUEL, &has))
        return;
    auto kg = [](float v) {
        char text[32];
        std::snprintf(text, sizeof text, "%.2f kg", static_cast<double>(v));
        return std::string(text);
    };
    const auto found = start_fuel_.find(car);
    const bool ordered = found != start_fuel_.end() && g.weekend_stage == found->second.stage;
    const bool differs = ordered && !(std::abs(has - found->second.kg) <= 0.05f);
    const bool on = write_start_fuel_;
    const bool written = on && differs && p_->put(entry + grid::ENTRY_FUEL, found->second.kg);
    if (!log_)
        return;
    const auto stored = car_setup::stored(*p_, command_handlers(), car);
    log_("race.control.start_fuel: car " + std::to_string(car) + ", ordered " +
         (ordered ? kg(found->second.kg) : std::string("none")) + ", stored " +
         (stored ? kg(stored->fuel) : std::string("unread")) + ", the game's " + kg(has) + ", " +
         (!on       ? std::string("off, nothing written")
          : written ? "written " + kg(found->second.kg)
                    : std::string(differs ? "the write failed" : "nothing written")));
}

namespace {

std::string kg_text(float v)
{
    char text[32];
    std::snprintf(text, sizeof text, "%.2f kg", static_cast<double>(v));
    return text;
}

// The kg and what the set-up screen makes of it now: "98.18 kg = 50.10 of 52 laps at 1.9597 kg".
std::string fuel_text(Platform &p, uintptr_t sim, unsigned car, float kg)
{
    const auto need = laps::need(p, sim, car);
    if (!need)
        return kg_text(kg) + " (its laps do not read)";
    char text[96];
    std::snprintf(text, sizeof text, " = %.2f of %u laps at %.4f kg", static_cast<double>(kg) / need->lap, need->laps, need->lap);
    return kg_text(kg) + text +
           (need->screen != need->laps ? ", its screen counts " + std::to_string(need->screen) : std::string());
}

std::string fuel_place(Platform &p, const GameState &g)
{
    uint8_t built = 0;
    const bool read = g.weekend && p.get(g.weekend + state::WEEKEND_SESSION, &built);
    return " (weekend stage " + std::to_string(g.weekend_stage.value_or(-1)) + ", session " +
           (read ? std::to_string(built) : std::string("unread")) + ", state " + std::to_string(g.session_state.value_or(-1)) +
           ")";
}

} // namespace

// Whether the game is at a race or a sprint. What was seen of another session or of another sim is dropped.
bool Live::fuel_session(const GameState &g)
{
    const int64_t stage = g.screen == Screen::race_weekend && g.sim ? g.weekend_stage.value_or(0) : 0;
    if (g.sim != fuel_sim_ || stage != fuel_stage_) {
        fuel_asked_.clear();
        fuel_held_.clear();
        fuel_sim_ = g.sim;
        fuel_stage_ = stage;
        fuel_state_ = fuel_again_ms_ = 0;
    }
    return stage == RACE_STAGE || stage == SPRINT_STAGE;
}

void Live::fuel_asked(int32_t car, double kg, std::optional<double> laps)
{
    if (!p_)
        return;
    game_queue().post([this, car, kg, laps] {
        const GameState g = read_state(*p_, state_rows_, false);
        if (!log_ || !fuel_session(g) || car < 0 || static_cast<unsigned>(car) >= car_count(*p_, g.sim))
            return;
        char counted[48] = "";
        if (laps)
            std::snprintf(counted, sizeof counted, ", the page's %.2f laps", std::clamp(*laps, -1e6, 1e6));
        const std::string asked = fuel_text(*p_, g.sim, static_cast<unsigned>(car), static_cast<float>(kg)) + counted;
        fuel_asked_[static_cast<uint8_t>(car)] = asked;
        log_("race.fuel: car " + std::to_string(car) + ", the page asks for " + asked + fuel_place(*p_, g));
    });
}

// Before a race every change of a stored fuel or of the laps the game makes of it, and what each car has in it as the session
// waits for its lights, as it runs, and FUEL_AGAIN_MS later.
void Live::follow_fuel()
{
    if (now_ms() - fuel_look_ms_ < FUEL_LOOK_MS)
        return;
    fuel_look_ms_ = now_ms();
    const GameState g = read_state(*p_, state_rows_, false);
    if (!fuel_session(g))
        return;
    const int64_t now = g.session_state.value_or(0);
    const bool moved = std::exchange(fuel_state_, now) != now, again = fuel_again_ms_ && fuel_look_ms_ >= fuel_again_ms_;
    if (moved)
        fuel_again_ms_ = g.in_session() ? fuel_look_ms_ + FUEL_AGAIN_MS : 0;
    else if (again)
        fuel_again_ms_ = 0;
    if (g.in_session() && !moved && !again)
        return;
    const uintptr_t handlers = command_handlers();
    for (unsigned i = 0; i < car_count(*p_, g.sim); i++) {
        const auto car = static_cast<uint8_t>(i);
        if (!orders::own_car(*p_, g.sim, car) && !remote_car(g.sim, car))
            continue;
        const std::string name = "race.fuel: car " + std::to_string(i);
        if (g.in_session()) {
            const uintptr_t at = g.sim + sim::CARS + i * sim::CAR_STRIDE;
            float has = 0, spare = 0;
            uint8_t on = 0;
            const bool read = p_->get(at + car_setup::CAR_FUEL_KG, &has);
            const bool told = p_->get(at + laps::CAR_SPARE_ON, &on) && on && p_->get(at + laps::CAR_SPARE, &spare);
            log_(name + " has " + (read ? fuel_text(*p_, g.sim, i, has) : std::string("unread")) + " in it, to spare " +
                 (told ? kg_text(spare) : std::string("none told")) + fuel_place(*p_, g));
            continue;
        }
        const auto stored = car_setup::stored(*p_, handlers, i);
        if (!stored)
            continue;
        const std::string holds = fuel_text(*p_, g.sim, i, stored->fuel);
        std::string &was = fuel_held_[car];
        if (was == holds)
            continue;
        log_(name + "'s set-up holds " + holds + (was.empty() ? std::string() : ", before " + was) + fuel_place(*p_, g));
        was = holds;
    }
}

// The game has taken the stored set-ups for the start, a stored 0 as 110 kg (rva 0x22891cc).
void Live::note_start_fuel(uint8_t car)
{
    if (!p_ || !log_)
        return;
    const GameState g = read_state(*p_, state_rows_, false);
    uintptr_t entries = 0;
    float has = 0;
    if (!fuel_session(g) || (!orders::own_car(*p_, g.sim, car) && !remote_car(g.sim, car)))
        return;
    const bool read = p_->get(g.sim + grid::ENTRIES, &entries) && entries &&
                      p_->get(entries + car * grid::ENTRY_STRIDE + grid::ENTRY_FUEL, &has);
    const auto stored = car_setup::stored(*p_, command_handlers(), car);
    const auto asked = fuel_asked_.find(car);
    log_("race.fuel: car " + std::to_string(car) + " starts with " +
         (read ? fuel_text(*p_, g.sim, car, has) : std::string("unread")) + ", its set-up holds " +
         (stored ? kg_text(stored->fuel) : std::string("unread")) +
         (stored && stored->fuel == 0 ? ", which the game makes 110 kg" : "") + ", the page asked for " +
         (asked != fuel_asked_.end() ? asked->second : std::string("none")) + fuel_place(*p_, g));
}

void Live::note_weekend_load(const GameState &g)
{
    if (log_ && g.screen == Screen::race_weekend)
        log_("race.fuel: that load is made in a race weekend, and the game sets every car up again after it" +
             fuel_place(*p_, g));
}

bool Live::remote_car(uintptr_t sim, uint8_t car)
{
    if (orders::own_car(*p_, sim, car))
        return false;
    const auto teams = car_teams(*p_, sim);
    std::lock_guard<std::mutex> lock(m_);
    const auto who = car < teams.size() ? controllers_.teams.find(teams[car]) : controllers_.teams.end();
    return who != controllers_.teams.end() && who->second == Controller::remote;
}

bool Live::keeps_setup(uint8_t car)
{
    if (setups_off_ || !on_game_thread() || puppeted())
        return false;
    const uintptr_t s = sim();
    if (!s || !remote_car(s, car))
        return false;
    if (log_)
        log_("race.control.practice_setups: car " + std::to_string(car) + " keeps its player's set-up in this practice");
    return true;
}

bool Live::shows_release(uint8_t car)
{
    const uintptr_t s = sim();
    if (!s || !orders::others_car(*p_, s, car))
        return true;
    if (log_)
        log_("race.control.release_cards: car " + std::to_string(car) +
             " was sent out by another player, the pit card of the own second car stays as it is");
    return false;
}

Status Live::practice_setups(bool on, uint64_t conn)
{
    setups_off_ = !on;
    setups_conn_ = on ? 0 : conn;
    return Status::good();
}

bool Live::on_time_scale_push(uint8_t layer, bool on, float scale)
{
    if (ordering_pause_)
        return true;
    if (layer == USER_PAUSE)
        ordered_pause_ = 0;
    if (p_ && puppet_.on() && puppet_.attached()) {
        // The host's race waits for no guest's message, nor for the pit options one can open.
        const bool holds = on && scale < 1;
        if (holds && (layer == events::MESSAGE_LAYER || layer == PAUSE_PIT_OPTIONS_UI))
            return false;
        // A message that held the game before may still let go; any other would keep the guest at normal speed.
        if (layer == events::MESSAGE_LAYER &&
            !(rate_at_ && sim() && holds_back(layer_scale(*p_, sim() + rate_at_ - LAYERS_BEFORE_RATE, layer))))
            return false;
    }
    // A replay runs with its own layer, and the end of the session has pauses of its own.
    if (with_host_ && on && scale == 0 && layer != PAUSE_REPLAY && puppet_.attached() && !puppet_.finish_asked())
        return false;
    return pause_.push(layer, on, scale);
}

practice::Held Live::practice_begin(uintptr_t manager, uint8_t team)
{
    std::optional<practice::Choice> choice;
    {
        std::lock_guard<std::mutex> lock(m_);
        choice = practice_;
    }
    return choice && p_ ? practice::begin(*p_, manager, team, *choice) : practice::Held{};
}

void Live::practice_end(const practice::Held &held, uintptr_t manager, uintptr_t car1, uintptr_t car2)
{
    if (!p_ || held.team < 0)
        return;
    practice::finish(*p_, held);
    if (log_)
        log_("race.practice_drivers: team " + std::to_string(held.team) + (held.kept ? ", a player's: " : ": ") +
             std::to_string(practice::driver(*p_, manager, car1)) + " and " +
             std::to_string(practice::driver(*p_, manager, car2)));
}

void Live::on_grid_place(uintptr_t sim, uintptr_t entry)
{
    uintptr_t entries = 0, session = 0;
    uint8_t stage = 0;
    if (!p_ || grid_off_)
        return;
    const bool reads = p_->get(sim + grid::ENTRIES, &entries) && entries && p_->get(sim + sim::SESSION, &session) && session &&
                       p_->get(session + car_setup::STAGE, &stage);
    if (reads && entry != entries)
        return;
    const auto places = reads ? grid::read(*p_, sim, entries) : std::nullopt;
    if (!places) {
        grid_off_ = true;
        log_("race.grid: the starting grid does not read; it is left alone from now on");
        return;
    }
    const bool whole = grid::whole(*places);
    log_("race.grid: session " + std::to_string(stage) + ", the places by car " + grid::text(*places) +
         (whole ? "" : ": not one for each car"));
    if (whole || (stage != car_setup::RACE && stage != car_setup::SPRINT) || !puppet_owner_)
        return;
    std::vector<uint8_t> order;
    {
        std::lock_guard<std::mutex> lock(m_);
        order = host_order_;
    }
    const auto after = grid::mended(*places, order);
    const bool written = grid::write(*p_, sim, entries, *places, after);
    log_("race.grid: " + std::string(written ? "mended to " : "could not be mended to ") + grid::text(after) +
         (order.empty() ? ", with no result of the host" : ""));
}

void Live::on_registrar(uintptr_t handlers) { handlers_ = handlers; }

bool Live::on_advance_pressed(uintptr_t view)
{
    uintptr_t gem = 0;
    if (p_ && p_->get(view + VIEW_EVENT_MANAGER, &gem) && gem)
        event_manager_ = gem;
    if (!held_)
        return true;
    report_continue();
    return false;
}

void Live::report_continue()
{
    std::string reason;
    {
        std::lock_guard<std::mutex> lock(m_);
        reason = hold_reason_;
    }
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_CONTINUE_PRESSED,
              swofty::json::dump(swofty::json::Value(swofty::json::Object{{"reason", reason}})));
}

bool Live::on_advance_days(uintptr_t gem, int32_t days, uint8_t mode)
{
    constexpr uint8_t NEW_SEASON = 3, TEAM_CHANGE = 4;
    if (gem)
        event_manager_ = gem;
    if (!held_ || own_advance_ || (mode != NEW_SEASON && mode != TEAM_CHANGE))
        return true;
    GameState g = read_state(*p_, state_rows_, true);
    {
        std::lock_guard<std::mutex> lock(m_);
        season_step_ = SeasonStep{days, mode, g.day};
    }
    if (log_)
        log_("career.flow: held the " + std::string(mode == NEW_SEASON ? "new season's day" : "team change's skip") + " (" +
             std::to_string(days) + " days)");
    report_continue();
    return false;
}

std::optional<Live::SeasonStep> Live::take_season_step()
{
    std::optional<SeasonStep> step;
    {
        std::lock_guard<std::mutex> lock(m_);
        step.swap(season_step_);
    }
    if (!step || !step->day)
        return step;
    GameState g = read_state(*p_, state_rows_, true);
    return g.day && *g.day != *step->day ? std::nullopt : step;
}

bool Live::call_advance_days(uintptr_t gem, uintptr_t days, uint8_t mode)
{
    uintptr_t ret = 0;
    own_advance_ = true;
    bool ok = p_->call(row("career.flow.advance_days"), gem, days, mode, &ret);
    own_advance_ = false;
    return ok;
}

std::vector<std::string> Live::day_blockers(uintptr_t dbm)
{
    uintptr_t fn = row("career.flow.can_advance_day");
    if (!p_ || !dbm || !fn)
        return {};
    auto target = [&](uintptr_t at, std::initializer_list<uint8_t> op) -> uintptr_t {
        uint8_t code[7] = {};
        int32_t rel = 0;
        size_t n = op.size() + 4;
        if (!p_->read(fn + at, code, n) || !std::equal(op.begin(), op.end(), code))
            return 0;
        std::memcpy(&rel, code + op.size(), 4);
        return fn + at + n + static_cast<intptr_t>(rel);
    };
    auto callee = [&](uintptr_t at) { return target(at, {0xE8}); };
    auto named = [&](uintptr_t at, std::string_view want) -> uintptr_t {
        uintptr_t text = target(at, {0x48, 0x8D, 0x15});
        char got[32] = {};
        return text && p_->read(text, got, want.size() + 1) && want == got ? text : 0;
    };
    const uintptr_t player_team = callee(0x1d), season_of = callee(0x2d), name_of = callee(0x47), count_of = callee(0x5a),
                    day_of = callee(0x67), race_on = callee(0x7b), date_of = callee(0xc7), epoch = callee(0xcf),
                    pit_locked = callee(0x13d), pit_plan = callee(0x150), packages = callee(0x16c), deadline = callee(0x17a),
                    engagement = callee(0x18d);
    const uintptr_t mail = named(0x38, "GetMailBlockerCount"), popups = named(0xfd, "GetFanfaresCount");
    uint8_t first[7] = {};
    constexpr uint8_t FIRST_SEASON[7] = {0x48, 0x81, 0xFB, 0xE8, 0x07, 0x00, 0x00};
    if (!player_team || !season_of || !name_of || !count_of || !day_of || !race_on || !date_of || !epoch || !pit_locked ||
        !pit_plan || !packages || !deadline || !engagement || !mail || !popups || !p_->read(fn + 0x196, first, sizeof first) ||
        std::memcmp(first, FIRST_SEASON, sizeof first))
        return {};

    uintptr_t ret = 0;
    bool ok = true;
    auto ask = [&](uintptr_t f, uintptr_t a, uintptr_t b = 0, uintptr_t c = 0) {
        ret = 0;
        ok = ok && p_->call(f, a, b, c, &ret);
        return ret;
    };
    auto yes = [&](uintptr_t f, uintptr_t b = 0) { return (ask(f, dbm, b) & 0xff) != 0; };
    auto count = [&](uintptr_t text) {
        uint64_t name = 0;
        ask(name_of, reinterpret_cast<uintptr_t>(&name), text, 1);
        return static_cast<int32_t>(ask(count_of, dbm, reinterpret_cast<uintptr_t>(&name)));
    };
    int64_t team = 0, season = -1, race = -1;
    ask(player_team, reinterpret_cast<uintptr_t>(&team), dbm);
    ask(season_of, reinterpret_cast<uintptr_t>(&season), dbm);
    const auto t = static_cast<uintptr_t>(team);
    std::vector<std::string> out;
    if (count(mail))
        out.push_back("mail");
    if (count(popups))
        out.push_back("popup");
    const auto day = static_cast<int32_t>(ask(day_of, dbm));
    const bool sponsor_day = yes(deadline, 0x0f);
    if (sponsor_day && !yes(packages, t))
        out.push_back("sponsor_packages");
    if (((season == 2024 && sponsor_day) || yes(deadline, 0x10)) && !yes(engagement, t))
        out.push_back("sponsor_engagement");
    if (!yes(pit_locked) && !yes(pit_plan, t))
        out.push_back("pit_crew");
    const auto last = std::chrono::sys_days(std::chrono::year(static_cast<int>(season == -1 ? 2024 : season)) / 12 / 31) -
                      std::chrono::sys_days(std::chrono::year(1899) / 12 / 30);
    if (day == last.count())
        out.push_back("season_end");
    ask(race_on, reinterpret_cast<uintptr_t>(&race), dbm, static_cast<uintptr_t>(day + 2));
    if (race != -1)
        out.push_back("race_weekend");
    return ok ? out : std::vector<std::string>{};
}

void Live::on_day_end(int32_t day)
{
    crash::note_day(day);
    last_day_ = day;
    {
        std::lock_guard<std::mutex> lock(m_);
        day_ = day;
    }
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_DAY_ADVANCED, "{\"day\":" + std::to_string(day) + "}");
    bool stop = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (advance_.on && !advance_.open && day >= advance_.target && advance_.stopped_by.empty()) {
            advance_.stopped_by = "day";
            stop = true;
        }
    }
    uintptr_t ret = 0;
    if (stop && p_)
        p_->call(row("career.flow.request_stop"), event_manager(), 0, 0, &ret);
}

void Live::on_can_advance_day(bool can, uintptr_t dbm)
{
    if (can)
        return;
    bool run = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (advance_.on) {
            if (!advance_.stopped_by.empty())
                return;
            advance_.stopped_by = "blocker";
            run = true;
        }
    }
    if (!run) {
        say_refusal(dbm);
        return;
    }
    auto blockers = day_blockers(dbm);
    std::lock_guard<std::mutex> lock(m_);
    advance_.blockers = std::move(blockers);
}

// Outside a run: each reason once a day, asked again no sooner than REFUSAL_LOOK_MS.
void Live::say_refusal(uintptr_t dbm)
{
    uintptr_t get_day = row("game.db.get_day"), ret = 0;
    int64_t day = -1;
    if (p_ && dbm && get_day && p_->call(get_day, dbm, 0, 0, &ret))
        day = static_cast<int32_t>(ret);
    const int64_t now = now_ms();
    {
        std::lock_guard<std::mutex> lock(m_);
        if (day == refusal_day_ && now - refusal_at_ms_ < REFUSAL_LOOK_MS)
            return;
        if (day != refusal_day_)
            refusal_said_.clear();
        refusal_day_ = day;
        refusal_at_ms_ = now;
    }
    const auto blockers = day_blockers(dbm);
    std::string line;
    {
        std::lock_guard<std::mutex> lock(m_);
        for (const auto &b : blockers)
            if (refusal_said_.insert(b).second)
                line += (line.empty() ? "" : ", ") + b;
    }
    if (!line.empty() && log_)
        log_("career.flow: CanAdvanceDay refuses day " + std::to_string(day) + ": " + line);
}

bool Live::on_can_advance_refused(uintptr_t dbm, uintptr_t caller, const std::function<bool()> &again)
{
    constexpr uint8_t SPONSOR_PERIOD_DEADLINE = 0x10;
    if (!p_ || !dbm || !table_ || !table_->status("career.advance_lock").ok())
        return false;
    uintptr_t body = row("career.advance.day_body");
    if (!body || caller != body)
        return false;
    uintptr_t player_team = row("career.advance.player_team"), deadline = row("career.advance.deadline_today"),
              locked = row("career.advance.lock_check"), writer = row("career.advance.lock_write");
    if (!player_team || !deadline || !locked || !writer)
        return false;
    uintptr_t ret = 0;
    int64_t team = 0;
    if (!p_->call(player_team, reinterpret_cast<uintptr_t>(&team), dbm, 0, &ret) || team <= 0)
        return false;
    if (!p_->call(deadline, dbm, SPONSOR_PERIOD_DEADLINE, 0, &ret) || !(ret & 0xff))
        return false;
    if (!p_->call(locked, dbm, static_cast<uintptr_t>(team), 0, &ret) || (ret & 0xff))
        return false;
    int64_t day = -1;
    if (uintptr_t get_day = row("game.db.get_day")) {
        if (p_->call(get_day, dbm, 0, 0, &ret))
            day = static_cast<int32_t>(ret);
    }
    bool wrote = p_->call(writer, dbm, static_cast<uintptr_t>(team), 0, &ret);
    bool now = wrote && again && again();
    uint32_t n = ++lock_inserts_;
    if (n <= TRACK_GUARD_LOGGED && log_)
        log_("can_advance refused: engagement lock missing for player team " + std::to_string(team) + ", day " +
             std::to_string(day) + ": " +
             (!wrote ? "insert failed"
              : now  ? "inserted"
                     : "inserted, still refused (another term)") +
             (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
    return now;
}

Status Live::session_start(std::string *json)
{
    if (!p_)
        return Status::unavailable("hooks");
    *json = session_start_json(*p_, read_state(*p_, state_rows_, false));
    return json->empty() ? Status::refused("no race weekend on this game") : Status::good();
}

void Live::note_press()
{
    std::string at;
    if (!log_ || !session_start(&at).ok())
        return;
    log_("race.start: a press to go on in the weekend, before the game takes it: " + at);
    pressed_at_ms_ = now_ms();
}

void Live::follow_press()
{
    if (!pressed_at_ms_ || now_ms() - pressed_at_ms_ < START_LOOK_MS)
        return;
    pressed_at_ms_ = 0;
    const GameState s = read_state(*p_, state_rows_, false);
    if (s.weekend && !s.in_session())
        log_("race.start: no session yet 10 s after the last press: " + session_start_json(*p_, s));
}

bool Live::on_stage_proceed(uintptr_t weekend)
{
    note_press();
    uint8_t step = 0;
    if (!p_ || !weekend || !p_->get(weekend + stage::INNER_STEP, &step) || step != stage::PRE_STAGE_UI || !gate_armed_) {
        if (gate_armed_ && p_ && weekend)
            gate_passed_++;
        return true;
    }
    if (gate_held_.exchange(true))
        return false;
    gate_weekend_ = weekend;
    gate_since_ms_ = now_ms();
    gate_log("held the weekend stage proceed at inner step " + std::to_string(step) + " (PreStageUI, the pre-session screen)");
    return false;
}

void Live::set_stage_replay(std::function<void(uintptr_t)> replay) { stage_replay_ = std::move(replay); }

void Live::gate_log(const std::string &text)
{
    if (log_)
        log_("race.gate: " + text);
}

void Live::release_gate_now(std::string_view why, bool disarm)
{
    if (disarm)
        gate_armed_ = false;
    if (!gate_held_.exchange(false))
        return;
    uintptr_t weekend = gate_weekend_.exchange(0);
    gate_log("released the held stage proceed (" + std::string(why) + "), replayed once, weekend " + std::to_string(weekend) +
             ", armed " + (gate_armed_ ? "yes" : "no"));
    if (stage_replay_ && weekend)
        stage_replay_(weekend);
}

Status Live::gate_state(Done done)
{
    swofty::json::Object o;
    o["armed"] = gate_armed_.load();
    o["held"] = gate_held_.load();
    o["passed"] = static_cast<int64_t>(gate_passed_.load());
    o["hooked"] = gate_hooked_.load();
    done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    return Status::good();
}

Status Live::gate_arm(bool armed, Done done)
{
    if (!gate_hooked_)
        return Status::unavailable("hook race.gate.stage_proceed: not in");
    if (!armed) {
        return gate_release(true, "disarmed", std::move(done));
    }
    gate_armed_ = true;
    gate_log("armed (the pre-session stage's proceed is held until released)");
    swofty::json::Object o;
    o["armed"] = true;
    o["held"] = gate_held_.load();
    done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    return Status::good();
}

Status Live::gate_release(bool disarm, std::string_view why, Done done)
{
    if (!gate_hooked_)
        return Status::unavailable("hook race.gate.stage_proceed: not in");
    if (!p_)
        return Status::unavailable("hooks");
    std::string reason(why);
    return game_queue().post([this, disarm, reason, done = std::move(done)] {
        release_gate_now(reason, disarm);
        swofty::json::Object o;
        o["armed"] = gate_armed_.load();
        o["held"] = gate_held_.load();
        done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    });
}

bool Live::on_game_thread() const { return p_ && game_thread_ && p_->thread_id() == game_thread_; }

uintptr_t Live::on_car_da_path(uintptr_t path)
{
    if (car_da_calls_++ == 0 && log_)
        log_("career.looks: CarActor_Setup's car data asset load: first call, on thread " +
             std::to_string(p_ ? p_->thread_id() : 0) + " (game thread " + std::to_string(game_thread_.load()) + ")" +
             (looks_ ? "" : "; no look was ever applied"));
    if (!on_game_thread()) {
        car_off_thread_++;
        return 0;
    }
    if (looks_)
        looks_->repair_now(now_ms());
    return looks_ ? looks_->car_da_path(path) : 0;
}

bool Live::on_car_da_loaded(uintptr_t path, uintptr_t obj)
{
    return looks_ && on_game_thread() && looks_->car_da_loaded(path, obj);
}

void Live::on_car_setup_pre(uintptr_t actor)
{
    if (looks_ && on_game_thread())
        looks_->car_setup_pre(actor);
}

void Live::on_car_setup(uintptr_t actor)
{
    if (car_setups_++ == 0 && log_)
        log_("career.looks: CarActor_Setup: first call, on thread " + std::to_string(p_ ? p_->thread_id() : 0) +
             " (game thread " + std::to_string(game_thread_.load()) + ")");
    if (!on_game_thread()) {
        car_off_thread_++;
        return;
    }
    if (looks_)
        looks_->car_setup(actor);
}

void Live::on_track_guard(uintptr_t site)
{
    uint32_t n = ++guard_repairs_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    char at[32];
    std::snprintf(at, sizeof at, "%llx", static_cast<unsigned long long>(site));
    log_("track.guard: the circuit info builder at " + std::string(at) +
         " found no TrackDataMap entry for a track of the calendar; a default entry stands in" +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

void Live::on_shot_guard(uintptr_t site)
{
    uint32_t n = ++shot_repairs_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    char at[32];
    std::snprintf(at, sizeof at, "%llx", static_cast<unsigned long long>(site));
    log_("track.guard: the cinematic at " + std::string(at) + " has an empty shot list; an empty last shot stands in" +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

void Live::on_track_learn(uintptr_t rva)
{
    ++learned_;
    if (!log_)
        return;
    char at[32];
    std::snprintf(at, sizeof at, "%llx", static_cast<unsigned long long>(rva));
    log_("track.guard: the game read a missing entry's field at +" + std::string(at) +
         " (a row or map entry it did not find); an empty entry of this instruction's own stood in");
}

void Live::on_track_loop(uintptr_t rva, const uint8_t *code, const SwoftyF1mGuardRegs &regs, uint64_t fault)
{
    if (!log_)
        return;
    auto hex = [](unsigned long long v) {
        char b[24];
        std::snprintf(b, sizeof b, "%llx", v);
        return std::string(b);
    };
    std::string bytes;
    for (size_t i = 0; i < 8; i++) {
        char b[4];
        std::snprintf(b, sizeof b, "%02x", code[i]);
        bytes += (i ? " " : "") + std::string(b);
    }
    std::string text = "track.guard: fatal at +" + hex(rva) + ": the game faulted here " + std::to_string(SWOFTY_F1M_LOOP_LIMIT) +
                       " times in a row with the same registers, reading 0x" + hex(fault) + " (code " + bytes +
                       "); no stand-in entry ends it, so the fault is left to the game and it ends here";
    int key = swofty_f1m_learn_key(code, 8);
    if (key >= 0 && key < 16)
        text += "; the walk compares a map element against key " + std::string(crash::REGISTER_NAMES[key]) + "=0x" +
                hex(regs.reg[key]);
    log_(text);
}

void Live::on_track_entry_miss(uint8_t track)
{
    uint32_t n = ++entry_misses_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    log_("track.entry: TrackDataMap has no entry for track " + std::to_string(track) +
         "; the Hungaroring's entry stands in (an empty one if it has none)" +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

uintptr_t Live::on_track_getter_miss(TrackGetter getter, uintptr_t sim, uintptr_t miss)
{
    return fallback_.on_miss(getter, sim, miss);
}

void Live::on_sql_guard(uintptr_t site)
{
    uint32_t n = ++sql_repairs_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    char at[32];
    std::snprintf(at, sizeof at, "%llx", static_cast<unsigned long long>(site));
    log_("sql.guard: the SQL step loop at " + std::string(at) + " was given no statement holder; the clear was skipped" +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

bool Live::string_callers_wanted() const { return string_repairs_.load() < TRACK_GUARD_LOGGED; }

void Live::on_string_guard(int32_t num, const char *callers)
{
    uint32_t n = ++string_repairs_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    log_("string.guard: a string variant was built from a string of length " + std::to_string(num) +
         " that cannot be copied; an empty one stands in" +
         (callers && *callers ? std::string("; called from") + callers : std::string()) +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

bool Live::on_preseason_settings(uintptr_t dbm, uintptr_t settings)
{
    auto say = [&](const std::string &s) {
        if (log_)
            log_("career.season_rollover: " + s);
    };
    if (season_rollover_off(std::getenv("SWOFTY_F1M_SEASON_ROLLOVER")))
        return say("off (SWOFTY_F1M_SEASON_ROLLOVER); nothing changed"), false;
    uintptr_t get = row("career.season_rollover.current_season"), ret = 0;
    int64_t season = 0;
    if (!p_ || !get || !p_->call(get, reinterpret_cast<uintptr_t>(&season), dbm, 0, &ret))
        return say("the current season could not be read; nothing changed"), false;
    if (!season_before_game(season))
        return false;
    int64_t first = 0, none = 0;
    uintptr_t at = settings + SETTINGS_FIRST_SEASON;
    if (!p_->read(at, &first, sizeof first) || first != GAME_FIRST_SEASON || !p_->write(at, &none, sizeof none))
        return say("the game's first season is not where it was; nothing changed"), false;
    say("pre-season start of a career in season " + std::to_string(season) +
        ": the game's first season (2024) is set aside, so the season changes");
    return true;
}

bool Live::on_preseason_sponsors(const Preseason &run, uintptr_t dbm, bool flag)
{
    bool keep = keep_first_season_flag(run, dbm, flag);
    if (keep != flag && log_)
        log_("career.season_rollover: sponsor packages are made for the custom team too, as in any later season");
    return keep;
}

bool Live::on_board_objective(const Preseason &run, uintptr_t closure, uintptr_t team_row, bool season_objective,
                              BoardObjective &out)
{
    uintptr_t holder = 0;
    BoardObjective o;
    if (!run.earlier || !p_ || !p_->read(closure, &holder, sizeof holder) || !p_->read(holder, &o.dbm, sizeof o.dbm) ||
        !p_->read(closure + 8, &o.season, sizeof o.season) || !p_->read(closure + 0x10, &o.flag, sizeof o.flag) ||
        !p_->read(team_row, &o.team, sizeof o.team))
        return false;
    // The long-term objectives are made for the season that starts, the season objective from the one before it.
    int64_t skipped = season_objective ? GAME_FIRST_SEASON - 1 : GAME_FIRST_SEASON;
    if (!make_first_season_objective(run, o.dbm, o.season, skipped, o.team))
        return false;
    o.make = row(season_objective ? "career.board_objectives.season_make" : "career.board_objectives.long_term_make");
    if (!o.make)
        return false;
    out = o;
    if (log_)
        log_(std::string("career.board_objectives: the custom team gets its ") + (season_objective ? "season" : "long-term") +
             " objective too, as in any later season");
    return true;
}

void Live::on_heap_guard(uintptr_t site, int kind)
{
    uint32_t n = ++heap_repairs_;
    if (n > TRACK_GUARD_LOGGED || !log_)
        return;
    char at[32];
    std::snprintf(at, sizeof at, "%llx", static_cast<unsigned long long>(site));
    log_("heap.guard: the allocator at " + std::string(at) + " (kind " + std::to_string(kind) +
         ") met a freed block whose link was overwritten with a small value; it was sent down its empty-list path" +
         (n == TRACK_GUARD_LOGGED ? " (not logged again)" : ""));
}

void Live::set_track_bases(std::vector<std::pair<int64_t, int64_t>> bases)
{
    std::lock_guard<std::mutex> lock(m_);
    track_bases_ = std::move(bases);
}

uint8_t Live::on_ai_setup_track(uint8_t id)
{
    if (id < TRACK_AI_TABLE)
        return 0;
    uint8_t base = 0;
    bool first = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        for (const auto &[slot, b] : track_bases_)
            if (slot == id)
                base = static_cast<uint8_t>(b);
        first = track_base_logged_.insert(id).second;
    }
    if (first && log_)
        log_(base ? "track.ai_base: the AI strategist reads track " + std::to_string(base) + "'s tables for track " +
                        std::to_string(id)
                  : "track.ai_base: track " + std::to_string(id) +
                        " has no base in arm.json; the AI strategist reads past its tables");
    return base;
}

// The game evaluates, queues and runs the day's AI decisions by this list, all inside the day end that follows: a team
// that is off it by now gets none.
void Live::on_day_begin(int32_t day, uintptr_t manager)
{
    if (!p_ || !manager)
        return;
    std::set<int64_t> off, back;
    bool daily;
    {
        std::lock_guard<std::mutex> lock(m_);
        // Another list than the last one, and none the filter saw: what was off that one says nothing about it.
        if (manager != ai_manager_ && list_seen_.empty())
            humans_applied_.clear();
        list_seen_.clear();
        off = humans_;
        daily = humans_daily_;
        std::set_difference(humans_applied_.begin(), humans_applied_.end(), off.begin(), off.end(),
                            std::inserter(back, back.end()));
    }
    ai_manager_ = manager;
    if (!daily || (off.empty() && back.empty()))
        return;
    std::string why;
    if (!back.empty()) {
        // The team this game's own player has is never the AI's to run, whatever the room says.
        if (auto own = read_state(*p_, state_rows_, false).team_id) {
            back.erase(*own);
            std::set<int64_t> fit = humans::scored(*p_, manager, back);
            if (fit.size() < back.size())
                why = "the game's AI has no scores for " + std::to_string(back.size() - fit.size()) +
                      " team(s) no player runs any more, so they stay off its list";
            back = std::move(fit);
        } else {
            back.clear();
            why = "the player's own team does not read, so no team goes back to the AI";
        }
    }
    humans::Listed r = humans::set_teams(*p_, manager, off, back);
    if (!r.why.empty())
        why = r.why;
    bool tell;
    {
        std::lock_guard<std::mutex> lock(m_);
        humans_applied_.insert(r.removed.begin(), r.removed.end());
        for (int64_t t : r.added)
            humans_applied_.erase(t);
        tell = why.empty() ? (list_failures_.clear(), false) : list_failures_.insert(why).second;
    }
    if (!log_)
        return;
    std::string at = "career.humans: before the AI's pass of day " + std::to_string(day) + ": ";
    if (!r.removed.empty())
        log_(at + "took " + team_names(r.removed) + " off the AI team list");
    if (!r.added.empty())
        log_(at + "gave " + team_names(r.added) + " back to the AI");
    if (tell)
        log_(at + why);
}

bool Live::on_ai_team_filter(int64_t team)
{
    std::lock_guard<std::mutex> lock(m_);
    // Each build asks for every team once, so a team asked for again is the next build's.
    if (list_seen_.empty() || list_seen_.count(team)) {
        list_seen_.clear();
        humans_applied_.clear();
    }
    list_seen_.insert(team);
    list_built_ = true;
    if (!humans_.count(team))
        return true;
    humans_applied_.insert(team);
    return false;
}

void Live::on_team_row_missing(uintptr_t row, int64_t team) { team_guard_.missing(row, team); }

void Live::on_team_row_found(uintptr_t row) { team_guard_.found(row); }

bool Live::on_team_data_build(uintptr_t row) { return team_guard_.skip_build(row); }

uintptr_t Live::row(const char *id) const
{
    std::lock_guard<std::mutex> lock(rows_m_);
    auto it = rows_.find(id);
    return it == rows_.end() || !it->second.why.empty() ? 0 : it->second.address;
}

bool Live::resolved(const char *id) const { return row(id) != 0; }

std::optional<RowResult> Live::found(std::string_view id) const
{
    std::lock_guard<std::mutex> lock(rows_m_);
    auto it = rows_.find(std::string(id));
    return it == rows_.end() ? std::nullopt : std::optional(it->second);
}

std::vector<std::pair<uintptr_t, std::string>> Live::own_sites() const
{
    std::vector<std::pair<uintptr_t, std::string>> out;
    auto add = [&](Hook h, const char *id) {
        const auto r = found(id);
        if (const uintptr_t at = r && r->why.empty() ? (at_site(h) ? r->site : r->address) : 0)
            out.emplace_back(at, id);
    };
    for (const auto &n : needs())
        add(n.hook, n.row);
    add(Hook::stage_proceed, "race.gate.stage_proceed");
    add(Hook::grid_place, "race.grid.place");
    add(Hook::car_setup, "car.setup.func");
    add(Hook::car_da_load, "car.setup.da_call");
    return out;
}

std::string Live::fields_missing() const
{
    if (!table_)
        return "race.read.fields";
    Status s = table_->check_ready(SWOFTY_F1M_CAP_RACE_READ, "fields");
    return s.ok() ? std::string() : s.reason;
}

uintptr_t Live::sim() { return p_ ? read_state(*p_, state_rows_, false).sim : 0; }

uintptr_t Live::command_handlers()
{
    uintptr_t h = handlers_, s = sim(), own = 0;
    return h && s && p_->get(h + sim::HANDLER_SIM, &own) && own == s ? h : 0;
}

// The last one found stands in while the game has no world to reach it through, as long as it is still an object of the
// game's.
uintptr_t Live::current_save_handler()
{
    if (uintptr_t h = read_state(*p_, state_rows_, false).save_handler) {
        save_handler_ = h;
        return h;
    }
    uintptr_t h = save_handler_;
    if (!h || !resolved("ue.guobjectarray") || !resolved("ue.name_pool"))
        return 0;
    Reflection r(*p_, row("ue.guobjectarray"), row("ue.name_pool"));
    int32_t slot = r.index_of(h);
    if (slot >= 0 && r.object(slot) == h && r.class_name(h) == "SaveGameHandler" &&
        !(r.item_flags(slot) & (ue::ITEM_GARBAGE | ue::ITEM_UNREACHABLE | ue::ITEM_PENDING_KILL)))
        return h;
    save_handler_ = 0;
    return 0;
}

uintptr_t Live::save_handler()
{
    if (!p_ || !resolved("ue.guobjectarray") || !resolved("ue.name_pool"))
        return 0;
    if (uintptr_t h = current_save_handler())
        return h;
    uintptr_t h = Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")).find_by_class("SaveGameHandler");
    save_handler_ = h;
    return h;
}

bool Live::session_running() { return last_tick_ms_ && now_ms() - last_tick_ms_ < TICK_FRESH_MS; }

uintptr_t Live::event_manager()
{
    if (!p_ || !resolved("ue.guobjectarray") || !resolved("ue.name_pool"))
        return event_manager_;
    Reflection r(*p_, row("ue.guobjectarray"), row("ue.name_pool"));
    uintptr_t g = event_manager_;
    if (g && r.class_name(g) == "GameEventManager")
        return g;
    g = r.find_by_class("GameEventManager");
    event_manager_ = g;
    return g;
}

bool Live::advancing(uintptr_t gem)
{
    uintptr_t ret = 0;
    return p_ && gem && resolved("career.flow.is_advancing") && p_->call(row("career.flow.is_advancing"), gem, 0, 0, &ret) &&
           (ret & 0xff);
}

void Live::finish_advance(const char *why)
{
    Advance a;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (!advance_.on)
            return;
        a = std::move(advance_);
        advance_ = {};
    }
    int64_t day = last_day_;
    std::string stopped_by = why ? why : a.stopped_by.empty() ? "game" : a.stopped_by;
    swofty::json::Object o;
    o["day"] = day;
    if (!a.open)
        o["target"] = a.target;
    o["stopped_by"] = stopped_by;
    if (stopped_by == "blocker") {
        uintptr_t dbm = 0;
        if (a.blockers.empty() && p_ && read_state(*p_, state_rows_, false).db_here &&
            p_->get(event_manager() + EVENT_MANAGER_DB, &dbm))
            a.blockers = day_blockers(dbm);
        swofty::json::Array names;
        std::string line;
        for (const auto &b : a.blockers) {
            names.push_back(swofty::json::Value(b));
            line += (line.empty() ? "" : ", ") + b;
        }
        if (!names.empty())
            o["blockers"] = std::move(names);
        if (log_)
            log_("career.flow: the game stopped after day " + std::to_string(day) + ": " + (line.empty() ? "unknown" : line));
    }
    std::string json = swofty::json::dump(swofty::json::Value(std::move(o)));
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_ADVANCED, json);
    if (stopped_by == "day" && day != a.target)
        a.done(Status::failed("the run stopped at day " + std::to_string(day) + ", not day " + std::to_string(a.target) +
                              " (the day-end guard and the game's day disagree)"),
               json);
    else
        a.done(Status::good(), json);
}

std::map<uint8_t, Controller> Live::driving(uintptr_t sim)
{
    const auto teams = car_teams(*p_, sim);
    std::lock_guard<std::mutex> lock(m_);
    auto out = applied_;
    for (size_t car = 0; car < teams.size(); car++)
        if (auto it = controllers_.teams.find(teams[car]); it != controllers_.teams.end())
            out[static_cast<uint8_t>(car)] = it->second;
    return out;
}

Status Live::frame(std::string *json)
{
    if (!p_)
        return Status::unavailable("hooks");
    uintptr_t s = sim();
    if (!s)
        return Status::refused("no race session is loaded (the game has no race sim yet)");
    *json = frame_json(*p_, s, driving(s), fields_missing());
    return Status::good();
}

void Live::keep_drivers(uintptr_t sim)
{
    if (puppeted())
        return;
    std::lock_guard<std::mutex> lock(m_);
    drivers_.keep(*p_, sim, controllers_.teams);
}

void Live::drop_controllers(const char *why)
{
    {
        std::lock_guard<std::mutex> lock(m_);
        controllers_ = {};
        controllers_conn_ = 0;
        controllers_career_.clear();
        controlled_ = false;
    }
    if (log_)
        log_("race.control: the controller map is dropped: " + std::string(why));
    // The cars of a session that runs go back to the game now, not with its next second.
    if (p_)
        game_queue().post([this] {
            if (uintptr_t s = sim())
                keep_drivers(s);
        });
}

void Live::watch_career(uintptr_t handler)
{
    if (!controlled_)
        return;
    std::string id = running_career_id(*p_, handler);
    if (id.empty())
        return;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (controllers_career_.empty())
            controllers_career_ = id;
        if (controllers_career_ == id)
            return;
    }
    drop_controllers("another career is loaded");
}

// Days can pass in the room's career while nothing is connected (the hold is let go after GONE_MS), so its players keep
// their teams there. In any other career they have none.
void Live::watch_humans(uintptr_t handler)
{
    {
        std::lock_guard<std::mutex> lock(m_);
        if (humans_.empty())
            return;
        humans_played_ = true;
    }
    std::string id = running_career_id(*p_, handler);
    std::lock_guard<std::mutex> lock(m_);
    if (id.empty())
        return;
    if (!humans_left_ || humans_career_.empty())
        humans_career_ = id;
    else if (humans_career_ != id) {
        humans_.clear();
        humans_daily_ = true;
    }
}

Status Live::set_controllers(std::string_view json, std::string *result, uint64_t conn)
{
    std::string why;
    auto map = parse_controllers(json, &why);
    if (!map)
        return Status::refused(why);
    bool teams = !map->teams.empty();
    size_t n = teams ? map->teams.size() : map->cars.size();
    {
        std::lock_guard<std::mutex> lock(m_);
        controllers_ = std::move(*map);
        controllers_conn_ = conn;
        controllers_career_.clear();
        controlled_ = n != 0;
    }
    swofty::json::Object o;
    o["applies"] = std::string(session_running() ? (teams ? "now" : "next_session") : "session_load");
    o[teams ? "teams" : "cars"] = static_cast<int64_t>(n);
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

Status Live::command(int32_t car, std::string_view name, std::string_view args, Done done, uint64_t conn)
{
    if (name == "pit_call_in" && swofty::json::parse(args.empty() ? "null" : args)["value"].is_bool() &&
        !swofty::json::parse(args)["value"].as_bool())
        name = PIT_CANCEL;
    const Command *c = f1m::command(name);
    if (!c)
        return Status::refused("unknown command " + std::string(name));
    if (c->args == CommandArgs::unmapped || !resolved(c->row))
        return Status::unavailable(c->row);
    if (c->args == CommandArgs::session_rate)
        return rate_command(*c, car, args, std::move(done));
    if (c->args == CommandArgs::session_pause)
        return pause_command(*c, car, args, std::move(done), conn);
    if (car == NO_CAR)
        return Status::refused(std::string(c->name) + " is a car's order: car is the sim index");
    std::string why;
    auto params = command_params(*c, args, &why);
    if (!params)
        return Status::refused(why);
    if (car < 0 || car >= static_cast<int32_t>(sim::MAX_CARS))
        return Status::refused("car " + std::to_string(car) + " is not a car index");
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, c, car, params = *params, done = std::move(done)] {
        uintptr_t v = params.rest[0];
        uintptr_t s = sim();
        unsigned n = car_count(*p_, s);
        if (!s || !n) {
            done(Status::refused("no race session is running"), {});
            return;
        }
        if (static_cast<unsigned>(car) >= n) {
            done(Status::refused("car " + std::to_string(car) + " is not in this session (" + std::to_string(n) + " cars)"), {});
            return;
        }
        if (std::string_view(c->name) == "pit_release") {
            uint32_t flags = 0;
            uint8_t hold = 0;
            if (!p_->get(s + sim::FLAGS, &flags) ||
                !p_->get(car_block(s, static_cast<unsigned>(car)) + sim::CAR_RELEASE_HOLD, &hold)) {
                done(Status::failed("the car's pit state does not read"), {});
                return;
            }
            if (auto refusal = pit_release_refusal(flags, hold)) {
                done(Status::refused(*refusal), {});
                return;
            }
        }
        auto u_car = static_cast<unsigned>(car);
        std::string_view name(c->name);
        std::optional<std::string> refusal;
        if (name == PIT_CANCEL || name == "auto_stop" || (name == "pit_release" && !orders::own_car(*p_, s, u_car))) {
            refusal = name == PIT_CANCEL    ? orders::pit_cancel(*p_, s, u_car)
                      : name == "auto_stop" ? orders::run_plan_stop(*p_, s, u_car)
                                            : orders::pit_release(*p_, s, u_car);
            done(refusal ? Status::refused(*refusal) : Status::good(), refusal ? "" : "{\"via\":\"sim\"}");
            return;
        }
        if (c->args == CommandArgs::car_setup) {
            std::string note;
            refusal = car_setup::apply(*p_, s, command_handlers(),
                                       {row(c->row), row("race.cmd.setup_submit"), row("race.setup.pit_lane"), session_setup_},
                                       u_car, *params.car, &note);
            if (refusal) {
                done(Status::refused(*refusal), {});
                return;
            }
            keep_start_fuel(s, static_cast<uint8_t>(car), params.car->fuel);
            if (!params.car->start_tyre)
                start_tyres_.erase(static_cast<uint8_t>(car));
            else if (orders::before_session(*p_, s))
                start_tyres_[static_cast<uint8_t>(car)] = params.car->tyre_id;
            swofty::json::Object said;
            said["via"] = std::string("handler");
            if (!orders::own_car(*p_, s, u_car))
                if (const auto has = car_setup::stored(*p_, command_handlers(), u_car)) {
                    swofty::json::Error err;
                    said["setup"] = swofty::json::parse(car_setup::dump(*has), &err);
                }
            if (!note.empty()) {
                log_("car_setup of car " + std::to_string(car) + ": " + note);
                said["note"] = note;
            }
            done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(said))));
            return;
        }
        if (name == "pit_call_in" || name == "pit_request")
            refusal = orders::pit_call_refusal(*p_, s, u_car);
        else if ((name == "strategy" || name == "radio") && !orders::own_car(*p_, s, u_car))
            refusal = name == "radio" ? "only the player's own team can answer this game's team radio"
                                      : "the race plan of another player's car is kept in that player's game";
        else if (name == "delegation" && !orders::own_car(*p_, s, u_car))
            refusal = "another player's car stays with that player while its game is in the room";
        else if ((name == "tyre_select" || name == "fuel_load" || name == "setup_submit") && !orders::own_car(*p_, s, u_car))
            refusal = "the game changes these only for its own player's cars; car_setup gives another player's";
        if (refusal) {
            done(Status::refused(*refusal), {});
            return;
        }
        uintptr_t ret = 0;
        uintptr_t handlers = command_handlers();
        const char *via = nullptr;
        bool ran = false;
        if (c->args == CommandArgs::setup) {
            if (!handlers) {
                done(Status::unavailable("the race's command handlers are not captured yet"), {});
                return;
            }
            setup_command(handlers, row(c->row), car, *params.setup, done);
            return;
        }
        if (c->args == CommandArgs::radio) {
            uintptr_t comms = read_state(*p_, state_rows_, false).comms;
            if (!comms) {
                done(Status::refused("the race weekend's notifications manager is not there"), {});
                return;
            }
            ran = p_->call4(row(c->row), comms, static_cast<uintptr_t>(car), params.rest[0], params.rest[1], &ret);
            via = "comms";
        } else if (handlers) {
            auto u = static_cast<uintptr_t>(car);
            const auto &r = params.rest;
            uintptr_t fn = row(c->row);
            const bool silent = resolved("race.cmd.driver_reply") && !orders::own_car(*p_, s, u_car);
            const orders::NoReply quiet(*p_, silent ? handlers : 0);
            if (params.fuel)
                ran = p_->call_float3(fn, handlers, u, *params.fuel, r[0], &ret);
            else if (params.count == 4)
                ran = p_->call6(fn, {handlers, u, r[0], r[1], r[2], r[3]}, &ret);
            else if (params.count == 2)
                ran = p_->call4(fn, handlers, u, r[0], r[1], &ret);
            else
                ran = p_->call(fn, handlers, u, v, &ret);
            via = "handler";
        } else if (c->sim_row && resolved(c->sim_row)) {
            ran = p_->call(row(c->sim_row), s, static_cast<uintptr_t>(car), c->fixed >= 0 ? static_cast<uintptr_t>(c->fixed) : v,
                           &ret);
            via = "sim";
        } else {
            done(Status::unavailable("the race's command handlers are not captured yet (they are when a race weekend's "
                                     "screen registers its events)"),
                 {});
            return;
        }
        if (!ran) {
            done(Status::failed(std::string("the game's ") + c->name + " faulted"), {});
            return;
        }
        if (auto why = orders::not_taken(*p_, s, u_car, name, static_cast<uint8_t>(c->fixed >= 0 ? c->fixed : v))) {
            done(Status::refused(*why), {});
            return;
        }
        if (name == "quali_replace_part" &&
            !car_setup::part_is(*p_, handlers, u_car, static_cast<uint8_t>(params.rest[0]), params.rest[1] != 0).value_or(true)) {
            done(Status::refused("the game did not take the part change for this car"), {});
            return;
        }
        done(Status::good(), std::string("{\"via\":\"") + via + "\"}");
    });
}

namespace {

float read_f32(const uint8_t *data, uintptr_t offset)
{
    float v = 0;
    std::memcpy(&v, data + offset, sizeof v);
    return v;
}

uint32_t read_u32(const uint8_t *data, uintptr_t offset)
{
    uint32_t v = 0;
    std::memcpy(&v, data + offset, sizeof v);
    return v;
}

} // namespace

void Live::setup_command(uintptr_t handlers, uintptr_t fn, int32_t car, const SetupArgs &args, const Done &done)
{
    uintptr_t weekend = 0;
    if (!p_->get(handlers + setup::WEEKEND, &weekend) || !weekend) {
        done(Status::failed("the weekend's strategy object does not read"), {});
        return;
    }
    uintptr_t at = setup::block(weekend, static_cast<unsigned>(car));
    std::array<uint8_t, setup::SIZE> current{};
    if (!p_->read(at, current.data(), current.size())) {
        done(Status::failed("the car's session setup does not read"), {});
        return;
    }
    std::string why;
    auto next = apply_setup(current, args, &why);
    if (!next) {
        done(Status::refused(why), {});
        return;
    }
    uintptr_t ret = 0;
    if (!p_->call(fn, handlers, static_cast<uintptr_t>(car), reinterpret_cast<uintptr_t>(next->data()), &ret)) {
        done(Status::failed("the game's UpdateCarSetup faulted"), {});
        return;
    }
    std::array<uint8_t, setup::SIZE> after{};
    if (!p_->read(at, after.data(), after.size())) {
        done(Status::failed("the car's session setup does not read back"), {});
        return;
    }
    swofty::json::Object o;
    o["via"] = std::string("handler");
    o["fuel"] = static_cast<double>(read_f32(after.data(), setup::FUEL));
    o["tyre_type"] = static_cast<int64_t>(after[setup::TYRE_TYPE]);
    o["tyre_id"] = static_cast<int64_t>(after[setup::TYRE_ID]);
    o["driver"] = static_cast<int64_t>(read_u32(after.data(), setup::DRIVER));
    swofty::json::Object values;
    for (const auto &k : setup::KEYS)
        values[k.name] = static_cast<double>(read_f32(after.data(), k.offset));
    o["setup"] = std::move(values);
    o["locked"] = args.locked;
    done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
}

Status Live::setup_changed(int32_t car, bool submit, std::function<void(std::string)> done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, car, submit, done = std::move(done)] {
        uintptr_t s = sim();
        if (!s || car < 0 || static_cast<unsigned>(car) >= car_count(*p_, s) || (!submit && !orders::before_session(*p_, s)))
            return done("");
        // The host's game takes a confirmed set-up through the records of its own player's two cars. Another player's car
        // has none, and the game reads and writes past them (rva 0x2288160), so a guest's confirm in a session stays here
        // unless the host's core gives it another way (race.control.session_setup).
        if (submit && puppeted() && !host_sets_up() && !orders::before_session(*p_, s))
            return done("");
        auto v = car_setup::read(*p_, s, command_handlers(), static_cast<unsigned>(car));
        if (v)
            v->submit = submit;
        done(v ? car_setup::dump(*v) : "");
    });
}

Status Live::rate_command(const Command &c, int32_t car, std::string_view args, Done done)
{
    if (car != NO_CAR)
        return Status::refused(std::string(c.name) + " is session-wide: car is null");
    std::string why;
    auto rate = command_rate(args, &why);
    if (!rate)
        return Status::refused(why);
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, row = row(c.row), r = *rate, done = std::move(done)] {
        uintptr_t handlers = command_handlers(), ret = 0;
        if (!handlers) {
            done(Status::unavailable("the race's command handlers are not captured yet (they are when a race weekend's "
                                     "screen registers its events)"),
                 {});
            return;
        }
        if (!p_->call_float(row, handlers, r, &ret)) {
            done(Status::failed("the game's SetPlaybackRate faulted"), {});
            return;
        }
        swofty::json::Object o;
        o["via"] = std::string("handler");
        o["rate"] = static_cast<double>(r);
        o["puppeted"] = puppeted();
        done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    });
}

std::optional<bool> Live::user_paused(uintptr_t s)
{
    return s && rate_at_ ? layer_pauses(*p_, s + rate_at_ - LAYERS_BEFORE_RATE, USER_PAUSE) : std::nullopt;
}

void Live::follow_stand()
{
    if (!p_ || !with_host_)
        return;
    const uintptr_t s = sim(), handlers = command_handlers();
    if (s && handlers && rate_at_ && puppet_.on() && !puppet_.finish_asked() && !puppet_.shows_replay())
        drop_screen_pauses(handlers, s);
    if (!puppet_.attached())
        return;
    const bool on = puppet_.on(), stands = on && stands_paused_ && puppet_.stands(*p_) && !puppet_.shows_replay();
    const auto paused = handlers ? user_paused(s) : std::nullopt;
    // At the end of a session only the pause that came from here is taken off.
    if (!paused || *paused == stands || (puppet_.finish_asked() && !pressed_)) {
        // Only once the pause is off as well.
        with_host_ = on;
        pause_tries_ = 0;
        pressed_ = pressed_ && paused && *paused;
        return;
    }
    const int64_t now = now_ms();
    if (pause_tries_ && now - pause_tried_ms_ < PAUSE_AGAIN_MS)
        return;
    pause_tried_ms_ = now;
    if (++pause_tries_ == PAUSE_TRIES && log_)
        log_("race.puppet: the game does not take the host's " + std::string(stands ? "pause" : "end of a pause"));
    pressed_ = pressed_ || stands;
    if (!order_pause(handlers, stands)) {
        with_host_ = false;
        if (log_)
            log_("race.puppet: the game's SimPauseChange faulted; the session no longer pauses with the host's");
    } else if (user_paused(s) == stands) {
        pause_tries_ = 0;
    }
}

void Live::drop_screen_pauses(uintptr_t handlers, uintptr_t s)
{
    const uintptr_t layers = s + rate_at_ - LAYERS_BEFORE_RATE;
    const auto holds = [&](uint8_t layer) { return screen_pauses(*p_, layers, layer); };
    if (std::ranges::none_of(SCREEN_LAYERS, holds)) {
        screen_tries_ = 0;
        return;
    }
    // Paused, this game never comes to the second it would start to show the host's race with.
    if (!puppet_.attached() && !puppet_.can_start(*p_, s, weekend_stage()))
        return;
    const int64_t now = now_ms();
    if (screen_tries_ && now - screen_tried_ms_ < PAUSE_AGAIN_MS)
        return;
    screen_tried_ms_ = now;
    const bool last_word = ++screen_tries_ == PAUSE_TRIES;
    for (uint8_t layer : SCREEN_LAYERS) {
        if (!holds(layer))
            continue;
        if (!order_pause(handlers, false, layer)) {
            with_host_ = false;
            if (log_)
                log_("race.puppet: the game's SimPauseChange faulted; the session no longer pauses with the host's");
            return;
        }
        const bool off = !holds(layer);
        if (log_ && (off || last_word))
            log_("race.puppet: the pause of a screen that was open before (layer " + std::to_string(layer) +
                 (off ? ") is off" : ") does not come off"));
    }
}

Status Live::puppet_stand(std::string_view json, Done done)
{
    swofty::json::Error err;
    const auto args = swofty::json::parse(json, &err);
    const auto *clock = err.ok() && args.is_object() ? args.find("clock") : nullptr;
    if (!clock || !(clock->is_null() ||
                    (clock->is_number() && clock->as_double() >= 0 && clock->as_double() < double(recording::MAX_SECOND) + 1)))
        return Status::refused("stand takes {\"clock\": <the host's session clock> | null}");
    if (!p_)
        return Status::unavailable("hooks");
    if (!puppet_.on())
        return Status::refused("race.puppet stand needs race.puppet begin first");
    auto at = clock->is_null() ? std::nullopt : std::optional(static_cast<float>(clock->as_double()));
    const auto *held = args.find("paused");
    const bool paused = !held || !held->is_bool() || held->as_bool();
    return game_queue().post([this, at, paused, done = std::move(done)] {
        if (!puppet_.on()) {
            done(Status::refused("the puppet ended before the stand ran"), {});
            return;
        }
        with_host_ = true;
        stands_paused_ = paused;
        puppet_.stand(at);
        done(Status::good(), {});
    });
}

bool Live::pause_is_of(uint64_t conn, uintptr_t s)
{
    return s && ordered_pause_ == s && ordered_pause_conn_ == conn && user_paused(s).value_or(false);
}

bool Live::order_pause(uintptr_t handlers, bool on, uint8_t layer)
{
    uintptr_t ret = 0;
    ordering_pause_ = true;
    const bool ran = p_->call(row("race.cmd.sim_pause"), handlers, on ? 1 : 0, layer, &ret);
    ordering_pause_ = false;
    return ran;
}

Status Live::pause_command(const Command &c, int32_t car, std::string_view args, Done done, uint64_t conn)
{
    if (car != NO_CAR)
        return Status::refused(std::string(c.name) + " is session-wide: car is null");
    std::string why;
    auto on = command_pause(args, &why);
    if (!on)
        return Status::refused(why);
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, on = *on, conn, done = std::move(done)] {
        if (puppeted()) {
            done(Status::refused("this game shows the host's session, and only the host's game pauses it"), {});
            return;
        }
        const uintptr_t handlers = command_handlers(), s = sim();
        if (!s || !handlers) {
            done(Status::unavailable("no race weekend session is loaded"), {});
            return;
        }
        const auto before = user_paused(s);
        if (!before) {
            done(Status::failed("the session's pauses do not read"), {});
            return;
        }
        // A pause that is on already stays whose it is, and only its own connection's order ends one.
        if (on ? !*before : pause_is_of(conn, s)) {
            if (!order_pause(handlers, on)) {
                done(Status::failed("the game's SimPauseChange faulted"), {});
                return;
            }
            ordered_pause_conn_ = conn;
            ordered_pause_ = on ? s : 0;
        }
        swofty::json::Object o;
        o["via"] = std::string("handler");
        o["paused"] = user_paused(s).value_or(on);
        o["own"] = pause_is_of(conn, s);
        done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    });
}

Status Live::no_pause_layers(std::string_view json, uint64_t conn)
{
    std::string why;
    auto layers = parse_layers(json, &why);
    if (!layers)
        return Status::refused(why);
    std::lock_guard<std::mutex> lock(m_);
    pause_.set(*layers);
    pause_conn_ = conn;
    return Status::good();
}

Status Live::practice_drivers(std::string_view json, uint64_t conn)
{
    std::string why;
    auto choice = practice::parse(json, &why);
    if (!choice)
        return Status::refused(why);
    std::lock_guard<std::mutex> lock(m_);
    practice_ = std::move(*choice);
    practice_conn_ = practice_ ? conn : 0;
    return Status::good();
}

Status Live::line_up(std::string_view json, Done done)
{
    std::string why;
    auto seats = practice::parse_line_up(json, &why);
    if (!seats)
        return Status::refused(why);
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, seats = std::move(*seats), done = std::move(done)] {
        const uintptr_t s = sim();
        const unsigned n = car_count(*p_, s);
        if (!s || !n) {
            done(Status::refused("no race session is loaded"), {});
            return;
        }
        if (practice::open(*p_, s))
            if (auto refusal =
                    practice::put(*p_, s, command_handlers(), {row("race.practice.assign"), row("race.practice.seat")}, seats))
                log_("race.line_up: " + *refusal);
        swofty::json::Array cars;
        for (unsigned i = 0; i < n; i++)
            cars.emplace_back(swofty::json::Array{static_cast<int64_t>(i), practice::seated(*p_, s, i)});
        swofty::json::Object o;
        o["cars"] = std::move(cars);
        done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    });
}

Status Live::car_driver(int32_t car, std::string_view args, Done done)
{
    std::string why;
    auto driver = practice::parse_driver(args, &why);
    if (!driver)
        return Status::refused(why);
    if (car < 0 || car >= static_cast<int32_t>(sim::MAX_CARS))
        return Status::refused("car_driver is a car's order: car is the sim index");
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, car = static_cast<unsigned>(car), driver = *driver, done = std::move(done)] {
        const uintptr_t s = sim();
        if (!s || car >= car_count(*p_, s)) {
            done(Status::refused("car " + std::to_string(car) + " is not in this session"), {});
            return;
        }
        if (!practice::open(*p_, s)) {
            done(Status::refused("a driver changes cars only before the first practice starts"), {});
            return;
        }
        auto refusal =
            practice::put(*p_, s, command_handlers(), {row("race.practice.assign"), row("race.practice.seat")}, {{car, driver}});
        done(refusal ? Status::refused(*refusal) : Status::good(), refusal ? "" : "{\"via\":\"handler\"}");
    });
}

Status Live::driver_picked(std::string_view args, std::function<void(int32_t, std::string)> done)
{
    std::string why;
    auto driver = practice::parse_driver(args, &why);
    const auto seat = swofty::json::parse(args)["seat"];
    if (!driver || !seat.is_int())
        return Status::refused("car_driver needs the seat and the driver");
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, seat = seat.as_int(), driver = *driver, done = std::move(done)] {
        const auto car = practice::own_seat(*p_, sim(), seat);
        done(car ? static_cast<int32_t>(*car) : -1, "{\"driver\":" + std::to_string(driver) + "}");
    });
}

Status Live::session_setup(bool on, uint64_t conn)
{
    std::lock_guard<std::mutex> lock(m_);
    if (on)
        setup_conn_ = conn;
    else
        setup_conn_.reset();
    return Status::good();
}

Status Live::setup_answer(int32_t car, bool taken, std::string_view args, Done done)
{
    std::string why;
    auto v = car_setup::parse(args, &why);
    if (!v)
        return Status::refused(why);
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, car, taken, v = *v, done = std::move(done)] {
        uintptr_t s = sim();
        if (!s || car < 0 || static_cast<unsigned>(car) >= car_count(*p_, s)) {
            done(Status::refused("no race session has car " + std::to_string(car)), {});
            return;
        }
        if (!puppeted()) {
            done(Status::refused("this game does not show another game's race"), {});
            return;
        }
        auto refusal = car_setup::settle(*p_, s, command_handlers(), {row("race.cmd.setup_update"), 0, 0, false},
                                         static_cast<unsigned>(car), v, taken);
        done(refusal ? Status::refused(*refusal) : Status::good(), {});
    });
}

bool Live::host_sets_up()
{
    std::lock_guard<std::mutex> lock(m_);
    return setup_conn_.has_value();
}

Status Live::frame_limit(bool on, uint64_t conn)
{
    if (!on) {
        frame_limit_.drop();
        return Status::good();
    }
    if (!p_)
        return Status::unavailable("hooks");
    for (const char *id : {"ue.guobjectarray", "ue.name_pool", "ue.process_event"})
        if (!resolved(id))
            return Status::unavailable(id);
    frame_limit_.ask(conn, now_ms());
    return Status::good();
}

Status Live::puppet(bool on, uint64_t conn, bool frees)
{
    puppet_conn_ = on ? conn : 0;
    // The hold is one for whoever shows the session now: another module may not know how to end it.
    if (!on || start_conn_ != conn)
        hold_start(false, conn);
    if (on) {
        puppet_owner_ = conn;
        left_at_ms_ = 0;
        stays(conn);
    }
    puppet_.freed(on && frees);
    puppet_.set_on(on);
    if (p_)
        game_queue().post([this, on] {
            echo_.clear();
            if (!on || !puppet_.attached())
                for (Taught *t : {&known_, &spoken_})
                    t->frame.clear();
            if (on && !puppet_.attached())
                pages_.forget();
            if (!on)
                restore_incidents();
        });
    return Status::good();
}

void Live::stays(uint64_t conn)
{
    if (conn)
        bye_conn_.compare_exchange_strong(conn, 0);
}

void Live::closed(uint64_t conn)
{
    if (!conn)
        return;
    frame_limit_.closed(conn);
    if (uint64_t off = conn; far_conn_.compare_exchange_strong(off, 0))
        puppet_.keep_near(true);
    known_.closed(conn);
    spoken_.closed(conn);
    if (uint64_t off = conn; messages_conn_.compare_exchange_strong(off, 0))
        messages_off_ = false;
    if (uint64_t off = conn; state_conn_.compare_exchange_strong(off, 0))
        puppet_.follow_state(true);
    if (uint64_t held = conn; start_conn_.compare_exchange_strong(held, 0))
        puppet_.hold_start(false);
    if (uint64_t off = conn; setups_conn_.compare_exchange_strong(off, 0))
        setups_off_ = false;
    if (uint64_t off = conn; weather_conn_.compare_exchange_strong(off, 0))
        weather_off_ = false;
    if (uint64_t held = conn; restart_conn_.compare_exchange_strong(held, 0))
        restart_on_ = false;
    if (uint64_t off = conn; replays_conn_.compare_exchange_strong(off, 0))
        replays_off_ = false;
    if (uint64_t off = conn; tyres_conn_.compare_exchange_strong(off, 0))
        puppet_.leave_tyres(false);
    if (uint64_t off = conn; stints_conn_.compare_exchange_strong(off, 0))
        stints_off_ = false;
    if (uint64_t off = conn; laps_conn_.compare_exchange_strong(off, 0))
        laps_off_ = false;
    bool mapped;
    {
        std::lock_guard<std::mutex> lock(m_);
        mapped = controllers_conn_ == conn;
        if (hold_conns_.erase(conn) && hold_conns_.empty())
            hold_lost_ms_ = now_ms();
        if (humans_conn_ == conn) {
            humans_left_ = true;
            humans_conn_ = 0;
            if (!humans_played_) {
                humans_.clear();
                humans_daily_ = true;
            }
        }
        if (pause_conn_ == conn) {
            pause_.set({});
            pause_conn_ = 0;
        }
        if (setup_conn_ == conn)
            setup_conn_.reset();
        if (practice_conn_ == conn) {
            practice_.reset();
            practice_conn_ = 0;
        }
    }
    if (p_)
        game_queue().post([this, conn] { connection_over(conn); });
    if (mapped)
        drop_controllers("the connection that gave it closed");
    if (uint64_t owner = conn; puppet_owner_.compare_exchange_strong(owner, 0))
        left_at_ms_ = now_ms() + (bye_conn_ == conn ? 0 : gone_ms_.load());
    if (!puppet_conn_.compare_exchange_strong(conn, 0))
        return;
    puppet_.freed(false);
    puppet_.set_on(false, recording::Puppet::End::closed);
    if (p_)
        game_queue().post([this] { restore_incidents(); });
}

size_t Live::restore_incidents()
{
    if (incident_saved_.empty())
        return 0;
    auto live = incident_rows(*p_, sim(), [this](uintptr_t o, std::string_view c) { return is_a(*p_, state_rows_, o, c); });
    size_t put = 0;
    for (const auto &[row, before] : incident_saved_)
        if (std::find(live.begin(), live.end(), row) != live.end() &&
            p_->write(row + incidents::ROW_RESPONSES, before.data(), before.size()))
            put++;
    incident_saved_.clear();
    return put;
}

Status Live::incidents(bool on, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, on, done = std::move(done)] {
        if (on) {
            size_t put = restore_incidents();
            done(Status::good(), "{\"rows\":" + std::to_string(put) + "}");
            return;
        }
        uintptr_t s = sim();
        auto rows = incident_rows(*p_, s, [this](uintptr_t o, std::string_view c) { return is_a(*p_, state_rows_, o, c); });
        if (rows.empty()) {
            done(Status::refused("no race control incident table reads (no race session, or not of its class)"), {});
            return;
        }
        const std::array<uint8_t, incidents::RESPONSE_COUNT> none{};
        size_t set = 0;
        for (uintptr_t row : rows) {
            std::array<uint8_t, incidents::RESPONSE_COUNT> before{};
            if (!p_->read(row + incidents::ROW_RESPONSES, before.data(), before.size()))
                continue;
            if (!incident_saved_.count(row))
                incident_saved_[row] = before;
            if (p_->write(row + incidents::ROW_RESPONSES, none.data(), none.size()))
                set++;
        }
        done(Status::good(), "{\"rows\":" + std::to_string(set) + "}");
    });
}

Status Live::set_human_teams(std::string_view json, std::string *result, uint64_t conn)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    const auto *arr = err.ok() ? v.if_array() : nullptr;
    if (!arr && err.ok() && v.if_object())
        arr = v["teams"].if_array();
    if (!arr)
        return Status::refused("set_human_teams takes [team_id, ...] or {\"teams\": [team_id, ...]}");
    bool daily = true;
    if (v.if_object() && v["daily"].is_bool())
        daily = v["daily"].as_bool();
    std::set<int64_t> teams;
    for (const auto &t : *arr) {
        if (!t.is_int())
            return Status::refused("a team id is a whole number");
        teams.insert(t.as_int());
    }
    bool loaded;
    {
        std::lock_guard<std::mutex> lock(m_);
        humans_ = std::move(teams);
        humans_daily_ = daily;
        humans_conn_ = conn;
        humans_left_ = false;
        humans_played_ = state_.career_loaded;
        humans_career_.clear();
        loaded = list_built_;
    }
    *result = std::string("{\"applies\":\"") + (loaded ? "now" : "career_load") + "\"}";
    return Status::good();
}

Status Live::human_teams(std::string *json)
{
    swofty::json::Array a;
    {
        std::lock_guard<std::mutex> lock(m_);
        for (auto t : humans_applied_)
            a.emplace_back(t);
    }
    *json = swofty::json::dump(swofty::json::Value(std::move(a)));
    return Status::good();
}

uintptr_t Live::ai_teams_manager()
{
    // Never by its class alone: the game mode's default object has an AITeamsManager of its own, which comes first among
    // the game's objects and has no teams and no actions.
    uintptr_t mode = career_game_mode(), m = 0;
    if (mode && p_->get(mode + state::MANAGEMENT_AI_TEAMS, &m) && is_a(*p_, state_rows_, m, "AITeamsManager"))
        return m;
    return ai_manager_;
}

uintptr_t Live::career_game_mode()
{
    if (!p_)
        return 0;
    GameState g = read_state(*p_, state_rows_, false);
    uintptr_t mode = 0;
    if (g.screen != Screen::career || !g.world || !p_->get(g.world + state::WORLD_GAME_MODE, &mode))
        return 0;
    return mode;
}

Status Live::humans_audit(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        uintptr_t m = ai_teams_manager();
        if (!m) {
            done(Status::refused("no AI teams manager (no career is loaded)"), {});
            return;
        }
        std::vector<int64_t> teams;
        {
            std::lock_guard<std::mutex> lock(m_);
            teams.assign(humans_applied_.begin(), humans_applied_.end());
            for (auto t : humans_)
                if (!humans_applied_.count(t))
                    teams.push_back(t);
        }
        if (teams.empty())
            teams = {0};
        done(Status::good(), humans::audit_json(*p_, m, teams));
    });
}

Status Live::humans_handback(std::string_view json, Done done)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    if (!err.ok() || !v["team"].is_int() || !v["decision"].is_string())
        return Status::refused("handback takes {\"team\": n, \"decision\": \"contract\" | \"parts\" | \"vote\" | \"sponsors\" | "
                               "\"budget\" | \"spending\"}");
    int64_t team = v["team"].as_int();
    std::string decision(v["decision"].as_string());
    uint8_t type = humans::decision_type(decision);
    if (!type)
        return Status::refused("unknown decision " + decision);
    {
        std::lock_guard<std::mutex> lock(m_);
        if (!humans_.count(team))
            return Status::refused("team " + std::to_string(team) + " is not a human team (set_human_teams first)");
    }
    if (!p_ || !resolved("career.humans.ai_set_team_actions") || !resolved("career.humans.ai_team_process") ||
        !resolved("ue.fmemory_malloc") || !resolved("ue.fmemory_free"))
        return Status::unavailable("career.humans.ai_set_team_actions");
    return game_queue().post([this, team, decision, type, done = std::move(done)] {
        GameState g = read_state(*p_, state_rows_, false);
        if (g.advancing.value_or(false) || g.saving.value_or(false)) {
            done(Status::busy("days are advancing or the game is saving (the database is another thread's)"), {});
            return;
        }
        if (g.screen != Screen::career) {
            done(Status::refused("a handback runs at a career screen"), {});
            return;
        }
        uintptr_t m = ai_teams_manager();
        int64_t day = last_day_;
        if (!m || day < 0) {
            done(Status::refused("the AI has not run a day yet in this career (no day end seen)"), {});
            return;
        }
        humans::Rows rows{row("career.humans.ai_set_team_actions"), row("career.humans.ai_team_process"),
                          row("ue.fmemory_malloc"), row("ue.fmemory_free")};
        humans::Handback h = humans::handback(*p_, rows, m, team, type, static_cast<int32_t>(day));
        if (!h.refused.empty()) {
            done(Status::refused(h.refused), {});
            return;
        }
        swofty::json::Object o;
        o["team"] = team;
        o["decision"] = decision;
        o["due_day"] = day;
        o["by"] = std::string("ai");
        o["scope"] = std::string("type");
        o["actions"] = static_cast<int64_t>(h.actions);
        std::string out = swofty::json::dump(swofty::json::Value(std::move(o)));
        if (emit_)
            emit_(SWOFTY_F1M_EVENT_DEADLINE_HANDLED, out);
        done(Status::good(), out);
    });
}

Status Live::flow_views(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        std::string json;
        gui::Rows rows{row("career.gui.fanfares_class"), row("career.gui.mail_class")};
        Status s = gui::views_json(
            *p_, rows, career_game_mode(), [this](uintptr_t o, std::string_view c) { return is_a(*p_, state_rows_, o, c); },
            &json);
        done(s, json);
    });
}

void Live::check_hold()
{
    {
        std::lock_guard<std::mutex> lock(m_);
        if (!hold_lost_ms_ || now_ms() - hold_lost_ms_ < gone_ms_)
            return;
        hold_lost_ms_ = 0;
        held_ = false;
    }
    if (log_)
        log_("career.flow: released Continue: nothing that held it has come back");
    run_kept_step();
}

Status Live::flow_hold(std::string reason, uint64_t conn)
{
    stays(conn);
    {
        std::lock_guard<std::mutex> lock(m_);
        hold_reason_ = std::move(reason);
        hold_conns_.insert(conn);
        hold_lost_ms_ = 0;
        held_ = true;
    }
    return Status::good();
}

Status Live::flow_release(uint64_t conn)
{
    if (conn)
        bye_conn_ = conn;
    {
        std::lock_guard<std::mutex> lock(m_);
        hold_conns_.clear();
        hold_lost_ms_ = 0;
        held_ = false;
    }
    return run_kept_step();
}

Status Live::run_kept_step()
{
    {
        std::lock_guard<std::mutex> lock(m_);
        if (!season_step_)
            return Status::good();
    }
    return game_queue().post([this] {
        if (held_)
            return;
        uintptr_t gem = event_manager();
        if (auto step = take_season_step(); step && gem && !advancing(gem))
            call_advance_days(gem, static_cast<uintptr_t>(step->days), step->mode);
    });
}

Status Live::flow_advance_to(int64_t day, Done done, bool after_save)
{
    if (!p_)
        return Status::unavailable("hooks");
    return start_advance(day, std::move(done), after_save);
}

Status Live::flow_advance(Done done, bool after_save)
{
    if (!p_)
        return Status::unavailable("hooks");
    return start_advance(std::nullopt, std::move(done), after_save);
}

Saving Live::follow_asked(uintptr_t handler)
{
    Saving s = saving(*p_, handler);
    if (s != Saving::asked)
        save_asked_ms_.reset();
    else if (!save_asked_ms_)
        save_asked_ms_ = now_ms();
    return s;
}

void Live::follow_save()
{
    follow_asked(saves_of_);
    uint8_t state = 0;
    if (!saves_of_ || !p_->get(saves_of_ + career::HANDLER_SAVE_STATE, &state) || state > career::SAVE_STATE_SLOT)
        state = 0;
    if (state == save_state_)
        return;
    int64_t now = now_ms();
    if (save_state_ && log_)
        log_("career.flow: the game saved " +
             std::string(save_state_ == career::SAVE_STATE_AUTOSAVE ? "its autosave" : "a slot") + " in " +
             std::to_string(now - save_since_ms_) + " ms");
    save_state_ = state;
    save_since_ms_ = now;
}

Status Live::start_advance(std::optional<int64_t> target_day, Done done, bool after_save)
{
    {
        std::lock_guard<std::mutex> lock(m_);
        if (advance_.on)
            return Status::busy(advance_.open ? "an advance is running" : "an advance_to is running");
        advance_.on = true;
        advance_.open = !target_day;
        advance_.target = target_day.value_or(0);
        advance_.after_save = after_save;
        advance_.done = std::move(done);
    }
    Status s = game_queue().post([this] {
        uintptr_t gem = event_manager();
        auto fail = [this](Status st) {
            Advance a;
            {
                std::lock_guard<std::mutex> lock(m_);
                a = std::move(advance_);
                advance_ = {};
            }
            a.done(st, {});
        };
        if (!gem) {
            fail(Status::busy("no career is loaded (no game event manager yet)"));
            return;
        }
        if (advancing(gem)) {
            fail(Status::busy("days are advancing already"));
            return;
        }
        GameState now = read_state(*p_, state_rows_, true);
        if (now.day)
            last_day_ = int64_t{*now.day} - 1;
        int64_t today = last_day_, target;
        bool open, after_save;
        {
            std::lock_guard<std::mutex> lock(m_);
            target = advance_.target;
            open = advance_.open;
            after_save = advance_.after_save;
        }
        if (!open && today >= 0 && target <= today) {
            fail(Status::refused("day " + std::to_string(target) + " is not ahead (the last day that ended is " +
                                 std::to_string(today) + ")"));
            return;
        }
        Saving save = after_save ? follow_asked(now.save_handler) : Saving::no;
        int64_t asked_ms = save == Saving::asked ? now_ms() - *save_asked_ms_ : 0;
        if (save == Saving::busy || (save == Saving::asked && asked_ms < SAVE_START_MS)) {
            if (!advance_waits_++) {
                advance_waits_since_ms_ = now_ms();
                if (log_)
                    log_("career.flow: no day starts after day " + std::to_string(today) + ": the game saves");
            }
            fail(Status::busy("the game is saving"));
            return;
        }
        if (save == Saving::asked && log_)
            log_("career.flow: days start without the autosave the game has not begun in " + std::to_string(asked_ms) + " ms");
        if (int waits = std::exchange(advance_waits_, 0); waits && log_)
            log_("career.flow: days start " + std::to_string(now_ms() - advance_waits_since_ms_) + " ms after the first of " +
                 std::to_string(waits) + " tries the game's save refused");
        auto step = take_season_step();
        {
            std::lock_guard<std::mutex> lock(m_);
            advance_.started = true;
        }
        uintptr_t days = !open && today >= 0 ? static_cast<uintptr_t>(std::min<int64_t>(target - today, INT_MAX)) : INT_MAX;
        if (!call_advance_days(gem, step ? static_cast<uintptr_t>(step->days) : days, step ? step->mode : 1)) {
            fail(Status::failed("the game's AdvanceDays faulted"));
            return;
        }
        if (!advancing(gem))
            finish_advance("blocker");
    });
    if (!s.ok()) {
        std::lock_guard<std::mutex> lock(m_);
        advance_ = {};
    }
    return s;
}

void Live::set_looks_guard(std::unique_ptr<LooksGuard> guard) { looks_guard_ = std::move(guard); }

Looks *Live::looks()
{
    if (!looks_ && p_ && resolved("ue.guobjectarray") && resolved("ue.name_pool") && resolved("ue.process_event")) {
        looks_ =
            std::make_unique<Looks>(*p_, Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")), row("ue.process_event"));
        looks_->set_setup_hooks(car_da_hooked_, car_setup_hooked_, tryload_);
        looks_->set_env(looks_env_);
        looks_->on_session([this] { return session_running(); });
        looks_->on_career([this] {
            if (state_on_) {
                std::lock_guard<std::mutex> lock(m_);
                if (state_.screen == Screen::main_menu)
                    return false;
            }
            return event_manager() != 0;
        });
        if (looks_guard_) {
            looks_->on_pause([this] { return looks_guard_->reason(); });
            looks_->on_applied([this] { looks_guard_->applied(); });
            looks_->on_trusted([this] { looks_guard_->trusted(); });
        }
        looks_->on_log([this](const std::string &line) {
            if (log_)
                log_(line);
        });
    }
    return looks_.get();
}

RaceRules *Live::rules()
{
    if (!rules_ && p_ && resolved("ue.guobjectarray") && resolved("ue.name_pool")) {
        rules_ = std::make_unique<RaceRules>(*p_, Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")));
        rules_->stock_skipped_wear(stock_skipped_wear_);
        rules_->on_log([this](const std::string &line) {
            if (log_)
                log_(line);
        });
    }
    return rules_.get();
}

uint8_t Live::on_ers_limit(uint8_t game_value)
{
    if (!ers_rules_off_)
        return game_value;
    if (!ers_limit_told_.exchange(true) && log_)
        log_("race.rules: the season has no ERS, so its ERS units count towards no limit (the game's is " +
             std::to_string(game_value) + ")");
    return race_rules::NO_LIMIT;
}

int32_t Live::on_warned_limit(uint8_t change, int32_t game_value)
{
    return change == race_rules::ERS_LIMIT_CHANGE && ers_rules_off_ ? race_rules::NO_LIMIT : game_value;
}

Status Live::rules_set(std::string json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, json = std::move(json), done = std::move(done)] {
        RaceRules *r = rules();
        std::string result;
        Status st = r ? r->set(json, &result) : Status::unavailable("ue.guobjectarray");
        ers_rules_off_ = r && r->ers_off();
        ers_limit_told_ = false;
        done(st, std::move(result));
    });
}

Status Live::rules_restore(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        RaceRules *r = rules();
        std::string result;
        Status st = r ? r->restore(&result) : Status::good();
        ers_rules_off_ = r && r->ers_off();
        if (log_)
            log_("race.rules restore: " + text(st) + (result.empty() ? "" : " " + result));
        done(st, std::move(result));
    });
}

Status Live::rules_probe(std::string json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, json = std::move(json), done = std::move(done)] {
        RaceRules *r = rules();
        std::string result;
        Status st = r ? r->probe(json, &result) : Status::unavailable("ue.guobjectarray");
        done(st, std::move(result));
    });
}

Status Live::rules_status(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        RaceRules *r = rules();
        done(r ? Status::good() : Status::unavailable("ue.guobjectarray"),
             r ? r->status_json() : std::string("{\"drs_off\":false,\"ers_off\":false}"));
    });
}

Status Live::looks_apply(std::string json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, json = std::move(json), done = std::move(done)] {
        Looks *l = looks();
        std::string result;
        Status st = !l                           ? Status::unavailable("ue.process_event")
                    : advancing(event_manager()) ? Status::busy("days are advancing")
                                                 : l->apply(json, &result);
        if (log_)
            log_("career.looks apply: " + text(st) + (result.empty() ? "" : " " + result));
        done(st, std::move(result));
    });
}

Status Live::looks_restore(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        Looks *l = looks();
        std::string result;
        Status st = l ? l->restore(&result) : Status::good();
        if (log_)
            log_("career.looks restore: " + text(st) + (result.empty() ? "" : " " + result));
        done(st, std::move(result));
    });
}

Status Live::looks_probe(std::string json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, json = std::move(json), done = std::move(done)] {
        Looks *l = looks();
        std::string result;
        Status st = l ? l->probe(json, &result) : Status::unavailable("ue.process_event");
        if (log_)
            log_("career.looks probe: " + text(st) + (result.empty() ? "" : " " + result));
        done(st, std::move(result));
    });
}

Status Live::looks_status(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, done = std::move(done)] {
        Looks *l = looks();
        done(l ? Status::good() : Status::unavailable("ue.process_event"),
             l ? l->status_json() : std::string("{\"applied\":false}"));
    });
}

Status Live::career_export(Done done, std::shared_ptr<ExportStage> stage, std::string by)
{
    if (!p_)
        return Status::unavailable("hooks");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post([this, done = std::move(done), stage = std::move(stage), by = std::move(by)]() mutable {
        std::string bytes;
        if (GameState g; stage && state_on_ && (g = read_state(*p_, state_rows_, false)).save_handler) {
            stage->weekend = g.screen == Screen::race_weekend;
            stage->stage = g.weekend_stage;
            read_carried(*p_, g.save_handler, stage.get());
            stage->known = stage->known && (stage->weekend || g.screen == Screen::career);
        }
        Status st = advancing(event_manager()) ? Status::busy("days are advancing")
                    : !sim_idle()              ? Status::busy("the race is computing a second")
                                               : export_career(*p_, career_sites(), save_handler(), &bytes);
        career_busy_ = false;
        exported_ = st.ok() ? bytes : std::string();
        exported_by_ = std::move(by);
        done(st, std::move(bytes));
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

Status Live::save_slot(std::string_view name, Done done, std::string addon)
{
    return start_slot(false, name, std::move(done), 0, std::move(addon));
}

Status Live::load_slot(std::string_view name, Done done, uint64_t conn, std::string addon)
{
    return start_slot(true, name, std::move(done), conn, std::move(addon));
}

SlotSites Live::slot_sites() const
{
    return {row("ue.fmemory_malloc"), row("ue.fmemory_free"), row("career.slots.save"), row("career.slots.load_params"),
            row("career.slots.start_game")};
}

Status Live::start_slot(bool load, std::string_view name, Done done, uint64_t conn, std::string addon)
{
    std::string slot = addon.empty() ? slot_for(name) : slot_for(name, addon);
    if (slot.empty())
        return Status::refused("a slot name is 1 to " + std::to_string(career::MAX_SLOT_NAME) + " of a-z, 0-9, _ and -" +
                               (addon.empty() ? "" : ", and begins with something else than mp-"));
    if (!p_ || !state_on_)
        return Status::unavailable("hooks");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    std::function<void()> run = [this, load, name = std::string(name), slot, done, addon = std::move(addon),
                                 asked = now_ms()]() mutable {
        GameState g = read_state(*p_, state_rows_, false);
        SlotSites sites = slot_sites();
        uint8_t state = 0;
        if (g.save_handler)
            p_->get(g.save_handler + career::HANDLER_SAVE_STATE, &state);
        Status st = Status::good();
        if (g.advancing.value_or(false))
            st = Status::busy("days are advancing");
        else if (g.saving.value_or(false) || state != 0)
            st = Status::busy(state > career::STATE_LAST_SAVE ? "the game is loading" : "the game is saving");
        else if (load && g.screen != Screen::main_menu && g.screen != Screen::career && g.screen != Screen::race_weekend)
            st = Status::refused("a load runs from the main menu, the career or a race weekend");
        else if (!load && (g.screen != Screen::career && g.screen != Screen::race_weekend))
            st = Status::refused("no career is loaded");
        if (st.ok() && load && !addon.empty()) {
            const bool runs = g.screen != Screen::main_menu;
            std::error_code ec;
            if (!saved_dir_.empty() && !std::filesystem::exists(saved_dir_ / "SaveGames" / (slot + ".sav"), ec))
                st = Status::refused("this addon has saved nothing in the slot " + name);
            else if (runs && advancing(event_manager()))
                st = Status::busy("days are advancing");
            else if (runs && !sim_idle())
                st = Status::busy("the race is computing a second");
            else if (runs && !g.save_handler)
                st = Status::busy("the running career can't be read yet");
            else
                st = back_up(runs ? g.save_handler : 0, addon);
        }
        if (st.ok())
            st = load ? start_load(*p_, sites, g.world, slot) : start_save(*p_, sites, g.save_handler, slot);
        if (!st.ok()) {
            career_busy_ = false;
            done(st, {});
            return;
        }
        if (log_)
            log_(std::string(load ? "career.live: loading slot " : "career.live: saving slot ") + slot);
        if (load) {
            note_weekend_load(g);
            log_memory("a load begins");
        }
        const int64_t now = now_ms(), until = std::min(now + (load ? LOAD_TIMEOUT_MS : SAVE_TIMEOUT_MS), asked + job_ms_);
        std::lock_guard<std::mutex> lock(m_);
        slot_job_ = SlotJob{load,  std::move(name), std::move(slot), std::move(done), now,
                            until, g.world,         g.save_handler,  false,           !addon.empty()};
    };
    Status s = game_queue().post([this, load, conn, done, run = std::move(run)]() mutable {
        if (load)
            when_settled(read_state(*p_, state_rows_, false), WaitingLoad{std::move(run), std::move(done), conn});
        else
            run();
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

void Live::poll_slot()
{
    if (now_ms() - last_slot_poll_ms_ < SLOT_POLL_MS)
        return;
    last_slot_poll_ms_ = now_ms();
    bool load;
    int64_t started, until;
    uintptr_t world, handler;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (!slot_job_)
            return;
        load = slot_job_->load;
        started = slot_job_->started_ms;
        until = slot_job_->until_ms;
        world = slot_job_->world;
        handler = slot_job_->handler;
    }
    int64_t waited = now_ms() - started;
    if (load) {
        GameState g = read_state(*p_, state_rows_, false);
        bool in = g.world && g.world != world && (g.screen == Screen::career || g.screen == Screen::race_weekend);
        uint8_t state = 1;
        // The load's own autosave may still be on its way to the disk.
        bool idle = g.save_handler && p_->get(g.save_handler + career::HANDLER_SAVE_STATE, &state) && state == 0;
        if (in && idle && !g.saving.value_or(false)) {
            GameState d = read_state(*p_, state_rows_, true);
            last_day_ = d.day ? int64_t{*d.day} - 1 : -1;
            if (resolved("career.image_take") && resolved("ue.fmemory_free"))
                drop_loaded(*p_, career_sites(), g.save_handler);
            {
                std::lock_guard<std::mutex> lock(m_);
                season_step_.reset();
            }
            finish_slot(Status::good());
        } else if (now_ms() > until)
            finish_slot(Status::failed(
                (in ? "the career is loaded but the game did not finish saving in " : "the load did not reach the career in ") +
                std::to_string(waited / 1000) + " s"));
        return;
    }
    uint8_t state = 1;
    if (p_->get(handler + career::HANDLER_SAVE_STATE, &state) && state == 0)
        finish_slot(Status::good());
    else if (now_ms() > until)
        finish_slot(Status::failed("the save did not finish in " + std::to_string(waited / 1000) + " s"));
}

void Live::finish_slot(const Status &s)
{
    std::optional<SlotJob> job;
    {
        std::lock_guard<std::mutex> lock(m_);
        job.swap(slot_job_);
    }
    if (!job)
        return;
    career_busy_ = false;
    // A load that never took place leaves the player's own career in.
    if (job->load && !job->own && !s.ok() && !lost_)
        autosave_.load_failed(*p_, current_save_handler());
    if (job->load && job->name == RELOAD_SLOT) {
        // A load that ran out of time can still write the autosave, so the copy stays for the next import or start.
        std::string line = put_autosave_back(s.ok());
        if (log_ && !line.empty())
            log_(line);
        if (s.ok())
            remove_slot(saved_dir_ / "SaveGames", job->slot);
        if (s.ok() && job->own)
            give_autosave();
    }
    if (job->load && s.ok())
        lost_ = false;
    else if (lost_)
        tell_failed(false);
    else if (job->load && job->name == RELOAD_SLOT && !job->own && !job->addon && !autosave_.foreign() &&
             read_state(*p_, state_rows_, false).world == job->world)
        tell_failed(true);
    else if (job->load && job->own && !job->addon && !s.ok() && log_)
        log_("career.live: the player's own career did not come back after the room; it is in their saves");
    if (log_)
        log_("career.live: " + std::string(job->load ? "load of " : "save to ") + job->slot + ": " + text(s));
    if (job->load)
        log_memory("a load is over");
    swofty::json::Object o;
    o["name"] = job->name;
    o["slot"] = job->slot;
    job->done(s, s.ok() ? swofty::json::dump(swofty::json::Value(std::move(o))) : std::string());
}

CareerSites Live::career_sites() const
{
    CareerSites s{row("career.export"),         row("career.import_step1"), row("career.import_step2"),
                  row("career.import_restore"), row("career.import_step3"), row("ue.fmemory_malloc"),
                  row("ue.fmemory_free")};
    s.image_take = row("career.image_take");
    s.save_refresh = row("career.save_refresh");
    s.save_to_memory = row("career.save_to_memory");
    return s;
}

bool Live::sim_idle()
{
    uintptr_t s = sim(), task = 0;
    int32_t running = 0;
    return !session_running() || !s || !p_->get(s + sim::STEP_TASK, &task) || !task ||
           !p_->get(task + sim::STEP_TASK_RUNNING, &running) || running == 0;
}

Status Live::career_import(std::string bytes, int mode, Done done, ImportAs as, uint64_t conn)
{
    if (mode != SWOFTY_F1M_IMPORT_LIVE && mode != SWOFTY_F1M_IMPORT_RELOAD)
        return Status::refused("an import's mode is live or reload");
    if (mode == SWOFTY_F1M_IMPORT_RELOAD)
        return import_file(std::move(bytes), std::move(done), std::move(as), conn);
    if (!as.career.empty() && !valid_career_id(as.career))
        return Status::refused("a career is its CareerID, 32 hex digits");
    if (as.owned() && saved_dir_.empty())
        return Status::unavailable("the game's save folder is not known");
    if (!p_)
        return Status::unavailable("hooks");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post([this, bytes = std::move(bytes), done = std::move(done), as = std::move(as)] {
        uintptr_t handler = save_handler();
        uint8_t state = 0;
        if (handler)
            p_->get(handler + career::HANDLER_SAVE_STATE, &state);
        Status st = advancing(event_manager()) ? Status::busy("days are advancing")
                    : !sim_idle()              ? Status::busy("the race is computing a second")
                    : state != 0               ? Status::busy("the game is saving or loading")
                                               : Status::good();
        if (st.ok())
            st = back_up(handler, as.backup_for);
        if (st.ok())
            st = put_in(handler, bytes, as, nullptr);
        career_busy_ = false;
        done(st, {});
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

void Live::set_backups(std::filesystem::path dir, std::function<uint64_t(const std::filesystem::path &)> space)
{
    backups_.set(std::move(dir), std::move(space));
    backup_told_ = false;
}

Status Live::back_up(uintptr_t handler, const std::string &addon)
{
    if (addon.empty())
        return Status::good();
    const int64_t began = now_ms();
    std::string names;
    Status st = write_backups(handler, addon, &names);
    if (st.code == Code::busy)
        return st;
    if (log_)
        log_("career.live: " + (st.ok() ? (names.empty() ? "nothing to back up" : "backed up " + names) + " for " + addon +
                                              " in " + std::to_string(now_ms() - began) + " ms"
                                        : "no backup of the player's career for " + addon + ": " + text(st)));
    if (st.ok()) {
        backup_told_ = false;
        return st;
    }
    if (emit_ && !backup_told_) {
        swofty::json::Object o;
        o["addon"] = addon;
        o["reason"] = st.reason;
        emit_(NO_BACKUP_EVENT, swofty::json::dump(swofty::json::Value(std::move(o))));
        backup_told_ = true;
    }
    st.reason = "the running career was not replaced, because no backup of it could be made: " + st.reason;
    return st;
}

Status Live::write_backups(uintptr_t handler, const std::string &addon, std::string *names)
{
    if (saved_dir_.empty())
        return Status::unavailable("the game's save folder is not known");
    auto keep = [&](const std::string &file, const std::string &career, const char *what) {
        std::string name;
        const auto now = std::chrono::system_clock::now().time_since_epoch();
        Status st = backups_.keep(file, career, addon, std::chrono::duration_cast<std::chrono::seconds>(now).count(), &name);
        if (st.ok())
            *names += (names->empty() ? "" : " and ") + std::string(what) + " as " + name;
        return st;
    };
    std::string running;
    if (handler) {
        for (const char *id : {"career.save_refresh", "career.save_to_memory", "ue.fmemory_malloc", "ue.fmemory_free"})
            if (!resolved(id))
                return Status::unavailable(id);
        std::string file;
        if (Status st = running_to_save(*p_, career_sites(), handler, &file); !st.ok())
            return st;
        const auto id = read_save_id(file);
        if (!id)
            return Status::failed("the game's save file is not whole");
        if (Status st = keep(file, id->career, "the running career"); !st.ok())
            return st;
        running = id->career;
    }
    // What a room left there goes first, so that the copy is of the player's own.
    bool changed = false;
    if (Status st = autosave_copy().put_back(true, &changed); !st.ok())
        return st;
    std::optional<std::string> own;
    std::filesystem::file_time_type time{};
    if (Status st = autosave_copy().read(&own, &time); !st.ok())
        return st;
    const auto id = own ? read_save_id(*own) : std::nullopt;
    if (!own || (id && id->career == running) || backups_.has_autosave(time))
        return Status::good();
    if (Status st = keep(*own, id ? id->career : "unknown", "the autosave"); !st.ok())
        return st;
    backups_.took_autosave(time);
    return Status::good();
}

Status Live::put_in(uintptr_t handler, const std::string &bytes, const ImportAs &as, TablesDiffer *changed)
{
    if (as.owned())
        if (Status st = autosave_copy().keep_old(as.career); !st.ok())
            return st;
    bool lost = false;
    Status st = import_career(*p_, career_sites(), handler, bytes.data(), bytes.size(), as.career, &lost, changed);
    if (lost)
        lose_career(handler);
    if (!st.ok())
        return st;
    lost_ = false;
    see_world(read_state(*p_, state_rows_, false));
    changed_world_ = world_;
    if (as.owned())
        give_autosave();
    else if (as.received())
        autosave_.received(*p_, handler, false);
    return st;
}

Status Live::import_in_place(std::string bytes, Done done, ImportAs as, std::string from, uint64_t conn)
{
    if (!p_ || !state_on_)
        return Status::unavailable("hooks");
    if (!resolved("career.table_notice"))
        return Status::unavailable("career.table_notice");
    if (!as.career.empty() && !valid_career_id(as.career))
        return Status::refused("a career is its CareerID, 32 hex digits");
    if (as.owned() && saved_dir_.empty())
        return Status::unavailable("the game's save folder is not known");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post(
        [this, in = InPlace{std::move(bytes), std::move(done), std::move(as), std::move(from), conn, now_ms()}]() mutable {
            GameState g = read_state(*p_, state_rows_, false);
            see_world(g);
            in.world = world_;
            in_place_ = std::move(in);
            poll_in_place();
        });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

void Live::page_free(bool on, uint64_t conn)
{
    page_free_conn_ = conn;
    if (page_free_.exchange(on) != on)
        page_free_ms_ = now_ms();
    ++page_free_said_;
}

void Live::end_in_place(Status st, std::string result)
{
    InPlace in = std::move(*in_place_);
    in_place_.reset();
    if (in.told)
        tell_in_place(false, in.from);
    career_busy_ = false;
    if (log_ && !st.ok())
        log_("career.live: the day does not go in in place after " + std::to_string(now_ms() - in.since_ms) + " ms: " + text(st));
    in.done(st, std::move(result));
}

void Live::poll_in_place()
{
    if (!in_place_)
        return;
    GameState g = read_state(*p_, state_rows_, false);
    const uintptr_t handler = save_handler(), events = event_manager();
    uint8_t state = 1;
    if (g.screen != Screen::career || g.world != in_place_->world)
        return end_in_place(Status::busy("the game left the career"));
    const bool still = !advancing(events) && !g.saving.value_or(false) && handler &&
                       p_->get(handler + career::HANDLER_SAVE_STATE, &state) && state == 0;
    const int64_t began = now_ms(), waited = began - in_place_->since_ms;
    const bool free = page_free_ && began - page_free_ms_ >= free_quiet_ms_;
    if (!still || !free) {
        if (waited >= free_limit_ms_)
            return end_in_place(Status::unavailable(free ? "the game did not stand still" : "a page stayed open"));
        if (!free && !page_free_ && !in_place_->told) {
            in_place_->told = true;
            tell_in_place(true, in_place_->from);
        }
        in_place_->asked.reset();
        return;
    }
    // The page looks at itself a few times a second, so a dialog may have opened since it last said so.
    if (!in_place_->asked) {
        in_place_->asked = page_free_said_.load();
        if (emit_)
            emit_(PAGE_ASK_EVENT, "{}");
        return;
    }
    if (*in_place_->asked == page_free_said_) {
        if (waited >= free_limit_ms_)
            end_in_place(Status::unavailable("the page did not answer"));
        return;
    }
    uintptr_t dbm = 0, theirs = 0;
    if (!events || !p_->get(handler + career::HANDLER_DBM, &dbm) || !dbm || !p_->get(events + EVENT_MANAGER_DB, &theirs) ||
        theirs != dbm)
        return end_in_place(Status::unavailable("the event manager is not this career's"));
    // What the player did since the caller last saw this career would be lost under it.
    std::string running;
    if (Status st = export_career(*p_, career_sites(), handler, &running); !st.ok())
        return end_in_place(st);
    if (exported_by_ != in_place_->as.by)
        return end_in_place(Status::busy("the career changed since its export: another addon exported it last"));
    if (const TablesDiffer since = compare_tables(exported_, running); !since.same) {
        exported_.clear();
        return end_in_place(Status::busy("the career changed since its export: " + since.why));
    }
    if (Status st = back_up(handler, in_place_->as.backup_for); !st.ok())
        return end_in_place(st);
    TablesDiffer changed;
    if (Status st = put_in(handler, in_place_->bytes, in_place_->as, &changed); !st.ok())
        return end_in_place(st);
    int told = 0;
    const Reflection r(*p_, row("ue.guobjectarray"), row("ue.name_pool"));
    Status st = tell_tables(*p_, row("career.table_notice"), r, dbm, events, changed.tables, &told);
    const int64_t took = now_ms() - began;
    if (log_)
        log_("career.live: the day is in in place after a wait of " + std::to_string(waited) + " ms, in " + std::to_string(took) +
             " ms; " + (changed.same ? "no table differed" : changed.why) + "; " + std::to_string(told) + " told: " + text(st));
    swofty::json::Array tables;
    for (auto &t : changed.tables)
        tables.emplace_back(std::move(t));
    swofty::json::Object o;
    o["tables"] = std::move(tables);
    o["told"] = static_cast<int64_t>(told);
    o["waited_ms"] = waited;
    o["took_ms"] = took;
    end_in_place(st, swofty::json::dump(swofty::json::Value(std::move(o))));
}

void Live::tell_in_place(bool on, const std::string &from)
{
    if (!emit_)
        return;
    swofty::json::Object o;
    o["waiting"] = on;
    o["in_place"] = true;
    o["from"] = from;
    emit_(LOAD_WAITS_EVENT, swofty::json::dump(swofty::json::Value(std::move(o))));
}

std::string Live::set_saved_dir(std::filesystem::path dir)
{
    bool fresh = !dir.empty() && dir != saved_dir_;
    saved_dir_ = std::move(dir);
    if (!fresh)
        return {};
    remove_slot(saved_dir_ / "SaveGames", slot_for(RELOAD_SLOT));
    return put_autosave_back(true);
}

AutosaveCopy Live::autosave_copy() const { return AutosaveCopy(saved_dir_ / "SaveGames", saved_dir_ / "Swofty"); }

std::string Live::put_autosave_back(bool over)
{
    bool changed = false;
    Status st = autosave_copy().put_back(over, &changed);
    if (!st.ok())
        return "career.live: the player's autosave after a received career: " + text(st);
    return changed ? "career.live: a received career's load had written the autosave; it is as the player left it" : "";
}

Status Live::import_file(std::string bytes, Done done, ImportAs as, uint64_t conn)
{
    if (!p_ || !state_on_)
        return Status::unavailable("hooks");
    for (const char *id : {"career.save_refresh", "career.save_to_memory", "career.slots.load_params", "career.slots.start_game"})
        if (!resolved(id))
            return Status::unavailable(id);
    if (saved_dir_.empty())
        return Status::unavailable("the game's save folder is not known");
    if (!as.career.empty() && !valid_career_id(as.career))
        return Status::refused("a career is its CareerID, 32 hex digits");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post([this, conn, in = Import{std::move(bytes), std::move(done), std::move(as), now_ms()}]() mutable {
        GameState g = read_state(*p_, state_rows_, false);
        see_world(g);
        if (holds_already(g, in)) {
            if (in.as.received())
                autosave_.received(*p_, g.save_handler, false);
            career_busy_ = false;
            in.done(Status::good(), "{\"name\":\"" + std::string(RELOAD_SLOT) + "\",\"loaded\":false}");
            return;
        }
        // The player's own career comes back when the room is over, so that load outlives the room's connection.
        const bool received = !in.as.owned();
        Done refuse = in.done;
        when_settled(g, WaitingLoad{[this, in = std::move(in)]() mutable { load_import(std::move(in)); }, std::move(refuse),
                                    received ? conn : 0, received});
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

void Live::see_world(const GameState &g)
{
    world_look_ms_ = now_ms();
    uint8_t state = 0;
    if (g.save_handler)
        p_->get(g.save_handler + career::HANDLER_SAVE_STATE, &state);
    bool ours = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        ours = slot_job_.has_value();
    }
    // The core's own save before a reload is no reason to leave the imported career waiting for its load.
    const bool busy = !ours && (state != 0 || g.saving.value_or(false));
    const uint32_t said = page_says_;
    const bool moved = g.weekend_stage != stage_seen_ || g.session_state != session_seen_;
    stage_seen_ = g.weekend_stage;
    session_seen_ = g.session_state;
    if (g.world != world_ || said != page_heard_ || busy || moved)
        steady_since_ms_ = world_look_ms_;
    if (said != page_heard_)
        page_world_ = g.world;
    page_heard_ = said;
    if (g.world == world_)
        return;
    world_ = g.world;
    changed_world_ = 0;
    if (g.screen == Screen::career)
        log_memory("a career opened");
}

void Live::page_screen(std::string_view id, uint64_t conn)
{
    page_conn_ = conn;
    page_up_ = id == "hub" || id == "weekend";
    page_between_ = id == "preparation" || id == "overview";
    page_says_++;
}

bool Live::steady() const { return now_ms() - steady_since_ms_ >= quiet_ms_; }

bool Live::page_shows(const GameState &g) const
{
    return page_up_ || !page_heard_ ||
           (page_between_ && g.screen == Screen::race_weekend && g.weekend_stage &&
            (g.session_state == state::SESSION_NONE || g.session_state == state::SESSION_OVER));
}

void Live::when_settled(const GameState &g, WaitingLoad load)
{
    see_world(g);
    if ((g.screen != Screen::career && g.screen != Screen::race_weekend) || (steady() && page_shows(g))) {
        load.run();
        return;
    }
    if (log_)
        log_("career.live: a load waits until the game's screen has settled");
    load.since_ms = now_ms();
    load.world = world_;
    waiting_load_ = std::move(load);
}

Live::WaitingLoad Live::end_wait()
{
    WaitingLoad load = std::move(*waiting_load_);
    waiting_load_.reset();
    if (load.told)
        tell_waiting(false);
    return load;
}

void Live::cancel_wait(const std::string &why)
{
    WaitingLoad load = end_wait();
    if (log_)
        log_("career.live: the load that waited is not made after " + std::to_string(now_ms() - load.since_ms) + " ms: " + why);
    career_busy_ = false;
    load.refuse(Status::busy(why), {});
}

void Live::connection_over(uint64_t conn)
{
    if (const uintptr_t handlers = command_handlers(); handlers && pause_is_of(conn, sim())) {
        const bool ended = order_pause(handlers, false);
        ordered_pause_ = 0;
        if (log_)
            log_(std::string("race.control: the connection that paused the session closed; its pause ") +
                 (ended ? "is off" : "did not come off"));
    }
    uint64_t page = conn;
    const bool was_page = page_conn_.compare_exchange_strong(page, 0);
    if (was_page) {
        page_up_ = page_between_ = false;
        steady_since_ms_ = now_ms();
    }
    if (page_free_conn_ == conn)
        page_free_ = false;
    if (in_place_ && in_place_->conn == conn)
        end_in_place(Status::busy("the connection that asked for it closed"));
    if (!waiting_load_)
        return;
    if (waiting_load_->conn == conn)
        cancel_wait("the connection that asked for it closed");
    else if (was_page && page_world_ == waiting_load_->world)
        cancel_wait("the game's page is gone");
}

void Live::tell_waiting(bool on)
{
    if (emit_)
        emit_(LOAD_WAITS_EVENT, on ? "{\"waiting\":true}" : "{\"waiting\":false}");
}

bool Live::holds_already(const GameState &g, const Import &in)
{
    // What an import in place put into the database is not yet what the game shows: only a load makes it that.
    if (g.screen != Screen::career || in.as.owned() || !g.save_handler || changed_world_ == g.world)
        return false;
    uint8_t state = 1;
    if (!p_->get(g.save_handler + career::HANDLER_SAVE_STATE, &state) || state || g.advancing.value_or(false) ||
        advancing(event_manager()))
        return false;
    TablesDiffer d;
    std::string running;
    const int64_t began = now_ms();
    if (!in.as.career.empty() && running_career_id(*p_, g.save_handler) != in.as.career)
        d.why = "another CareerID";
    else if (Status st = export_career(*p_, career_sites(), g.save_handler, &running); !st.ok())
        d.why = text(st);
    else
        d = compare_tables(running, in.bytes);
    if (log_)
        log_((d.same ? "career.live: the received career is the one the game has loaded: it is not loaded again"
                     : "career.live: the received career is not the one the game has loaded (" + d.why + ")") +
             "; compared in " + std::to_string(now_ms() - began) + " ms");
    return d.same;
}

void Live::poll_settled()
{
    if (!p_ || !state_on_ || (page_says_ == page_heard_ && now_ms() - world_look_ms_ < SLOT_POLL_MS))
        return;
    GameState g = read_state(*p_, state_rows_, false);
    see_world(g);
    if (!waiting_load_)
        return;
    if (g.screen != Screen::career && g.screen != Screen::race_weekend) {
        cancel_wait("the game left the career");
        return;
    }
    if (world_ != waiting_load_->world) {
        cancel_wait("the game opened another career or session");
        return;
    }
    const int64_t waited = now_ms() - waiting_load_->since_ms;
    const bool up = page_shows(g);
    if (steady() && (up || waited >= settle_limit_ms_)) {
        if (log_)
            log_("career.live: the load goes on after " + std::to_string(waited) + " ms: " +
                 (up ? "the game's screen has settled"
                     : "the game's screen stands still, but it is neither the hub nor the race"));
        end_wait().run();
        return;
    }
    if (waited >= give_up_ms_) {
        cancel_wait("the game's screen does not settle");
        return;
    }
    if (waited >= settle_limit_ms_ && !waiting_load_->said) {
        waiting_load_->said = true;
        if (log_)
            log_("career.live: the load still waits after " + std::to_string(waited) +
                 " ms: the game's screen changes, or the game saves or loads");
    }
    if (waited >= notice_ms_ && waiting_load_->received && !waiting_load_->told) {
        waiting_load_->told = true;
        tell_waiting(true);
    }
}

void Live::log_memory(const char *when)
{
    const int64_t now = now_ms();
    const uint64_t bytes = p_ ? p_->committed() : 0;
    const int64_t mb = static_cast<int64_t>(bytes >> 20);
    if (log_ && bytes) {
        std::string line = "memory: the game has " + std::to_string(mb) + " MB committed (" + when;
        if (memory_mb_)
            line += "; " + std::string(mb >= memory_mb_ ? "+" : "") + std::to_string(mb - memory_mb_) + " MB and " +
                    std::to_string(ticks_ - memory_ticks_) + " ticks in " + std::to_string((now - memory_at_ms_ + 500) / 1000) +
                    " s";
        log_(line + ")");
    }
    memory_at_ms_ = now;
    memory_mb_ = mb;
    memory_ticks_ = ticks_;
}

void Live::load_import(Import in)
{
    auto &[bytes, done, as, asked] = in;
    GameState g = read_state(*p_, state_rows_, false);
    std::string slot = slot_for(RELOAD_SLOT), file;
    bool lost = false;
    uint8_t state = 0;
    if (g.save_handler)
        p_->get(g.save_handler + career::HANDLER_SAVE_STATE, &state);
    Status st = Status::good();
    if (state != 0)
        st = Status::busy(state > career::STATE_LAST_SAVE ? "the game is loading" : "the game is saving");
    else if (g.advancing.value_or(false) || advancing(event_manager()))
        st = Status::busy("days are advancing");
    else if (!sim_idle())
        st = Status::busy("the race is computing a second");
    else if (g.save_handler && g.screen != Screen::career && g.screen != Screen::race_weekend)
        st = Status::refused("no career is loaded");
    else
        st = back_up(g.save_handler, as.backup_for);
    if (st.ok())
        st = career_to_save(*p_, career_sites(), g.save_handler, bytes.data(), bytes.size(), &file, as.career, &lost);
    if (st.ok() && !as.career.empty()) {
        auto id = read_save_id(file);
        if (!id || id->career != as.career)
            st = Status::failed("the received career's save file did not take its CareerID");
    }
    if (st.ok())
        st = write_slot(saved_dir_ / "SaveGames", slot, file);
    bool copied = false;
    if (st.ok() && as.owned())
        st = autosave_copy().keep_old(as.career);
    else if (st.ok() && as.received()) {
        st = autosave_copy().take(file);
        copied = st.ok();
    }
    if (st.ok())
        st = start_load(*p_, slot_sites(), g.world, slot);
    if (log_)
        log_("career.live: loading a received career of " + std::to_string(bytes.size()) + " bytes from slot " + slot +
             (as.owned() ? ", the player's own" : "") + (st.ok() ? std::string() : ": " + text(st)));
    if (st.ok())
        note_weekend_load(g);
    if (!st.ok()) {
        if (copied)
            put_autosave_back(true);
        remove_slot(saved_dir_ / "SaveGames", slot);
        if (lost)
            lose_career(g.save_handler);
        else if (st.code == Code::failed && as.received() && !autosave_.foreign())
            tell_failed(true);
        career_busy_ = false;
        done(st, {});
        return;
    }
    {
        std::lock_guard<std::mutex> lock(m_);
        const int64_t now = now_ms();
        slot_job_ = SlotJob{true,
                            RELOAD_SLOT,
                            std::move(slot),
                            std::move(done),
                            now,
                            std::min(now + LOAD_TIMEOUT_MS, asked + job_ms_),
                            g.world,
                            g.save_handler,
                            as.owned(),
                            !as.backup_for.empty()};
    }
    log_memory("a load begins");
    lost_ = lost_ || lost;
    // An earlier hold lasts until the player's own career is in: what runs until then may be a received one.
    if (as.received() || lost)
        autosave_.received(*p_, current_save_handler(), true);
}

void Live::follow_autosave()
{
    GameState g = read_state(*p_, state_rows_, false);
    const uintptr_t handler = current_save_handler();
    const bool loads = loading(), stands = career_stands(g);
    if (autosave_.tick(*p_, handler, loads, g.screen == Screen::main_menu, stands))
        puppet_.left();
    if (!loads && stands && autosave_.confirm(*p_, handler) && log_)
        log_("career.live: autosave was still off after the hold ended; it is on again");
}

bool Live::career_stands(const GameState &g)
{
    return (g.screen == Screen::career || g.screen == Screen::race_weekend) && g.world == world_ && steady() && page_shows(g);
}

void Live::tell_hold()
{
    const bool held = autosave_.held();
    if (held == hold_told_ && !hold_flag_due_)
        return;
    if (!log_) {
        hold_told_ = held;
        return;
    }
    auto flag = [this]() -> std::string {
        uint8_t on = 0;
        const uintptr_t handler = current_save_handler();
        if (!handler || !p_->get(handler + career::HANDLER_AUTOSAVE, &on))
            return "not known, the game has no save handler now";
        return on ? "on" : "off";
    };
    if (held != hold_told_) {
        hold_told_ = held;
        hold_flag_due_ = !held;
        log_(held ? "career.live: a hold on autosave starts, " +
                        std::string(autosave_.foreign() ? "a received career" : "a session that shows the host's")
                  : "career.live: the hold on autosave ended; the game's autosave is " + flag());
        return;
    }
    if (loading() || !career_stands(read_state(*p_, state_rows_, false)))
        return;
    hold_flag_due_ = false;
    log_("career.live: the career after the hold stands still; the game's autosave is " + flag());
}

void Live::lose_career(uintptr_t handler)
{
    lost_ = true;
    autosave_.received(*p_, handler, false);
    if (log_)
        log_("career.live: the career from before did not come back; autosave stays off until a career is loaded");
    tell_failed(false);
}

void Live::tell_failed(bool restored)
{
    failed_told_ = page_conn_;
    if (emit_)
        emit_(LOAD_FAILED_EVENT, restored ? "{\"restored\":true}" : "{\"restored\":false}");
}

void Live::give_autosave()
{
    if (autosave_.owned(*p_, current_save_handler()))
        puppet_.left();
}

bool Live::loading()
{
    std::lock_guard<std::mutex> lock(m_);
    return slot_job_ && slot_job_->load;
}

Live &live()
{
    static Live *l = new Live;
    return *l;
}

} // namespace f1m

namespace f1m {

Status Live::debug_read(std::string_view json, std::string *result)
{
    if (!p_)
        return Status::unavailable("hooks");
    swofty::json::Error err;
    const swofty::json::Value v = swofty::json::parse(json, &err);
    if (!err.ok() || !v.is_object() || !v["what"].is_string() || !v["offset"].is_int() || !v["len"].is_int())
        return Status::refused("debug_read takes {\"what\": \"sim\" | \"car\", \"car\"?, \"offset\", \"len\"}");
    uintptr_t s = sim();
    if (!s)
        return Status::refused("no race session on this game");
    uintptr_t base = s, size = sim::OBJECT_SIZE;
    std::string what = std::string(v["what"].as_string());
    if (what == "car") {
        if (!v["car"].is_int() || v["car"].as_int() < 0 || v["car"].as_int() >= static_cast<int64_t>(sim::MAX_CARS))
            return Status::refused("a car block needs car 0..31");
        if (static_cast<unsigned>(v["car"].as_int()) >= car_count(*p_, s))
            return Status::refused("no such car in this session");
        base = car_block(s, static_cast<unsigned>(v["car"].as_int()));
        size = sim::CAR_STRIDE;
    } else if (what != "sim") {
        return Status::refused("what is sim or car");
    }
    int64_t off = v["offset"].as_int(), len = v["len"].as_int();
    if (off < 0 || len <= 0 || len > 0x4000 || static_cast<uintptr_t>(off) + static_cast<uintptr_t>(len) > size)
        return Status::refused("the range is outside the object (or over 16 KiB)");
    std::vector<uint8_t> buf(static_cast<size_t>(len));
    if (!p_->read(base + static_cast<uintptr_t>(off), buf.data(), buf.size()))
        return Status::failed("the range does not read");
    swofty::json::Object o;
    o["bytes"] = ws::base64(buf.data(), buf.size());
    o["len"] = len;
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

Status Live::apply(std::string frame, Done done, uint64_t conn)
{
    stays(conn);
    if (!p_)
        return Status::unavailable("hooks");
    if (!writes_ok_)
        return table_ ? table_->status("race.puppet.writes") : Status::unavailable("race.puppet.writes");
    if (!puppet_.on())
        return Status::refused("race.puppet.apply needs race.puppet begin first");
    return game_queue().post([this, frame = std::move(frame), done = std::move(done)] {
        if (!puppet_.on()) {
            done(Status::refused("the puppet ended before the apply ran"), {});
            return;
        }
        // The session may have failed its check since the call.
        if (!writes_ok_) {
            done(table_->status("race.puppet.writes"), {});
            return;
        }
        std::string why;
        auto t = puppet_.take(*p_, sim(), frame, &why);
        if (!t) {
            done(Status::refused(why), {});
            return;
        }
        if (t->seconds) {
            second_at_ms_ = now_ms();
            if (check_session(sim())) {
                // Until the host's session is on screen this one is the player's own, and so are its orders.
                if (t->attached)
                    echo_.show(*p_, sim(), frame);
                else
                    echo_.clear();
                take_practice(frame);
                show_practice(sim());
                old_laps_go();
                if (shares_laps())
                    pages_.take(*p_, sim(), frame);
                if (std::exchange(stints_pairing_, puppet_.pairing()) != puppet_.pairing())
                    stints_.forget();
                if (shares_stints())
                    stints_.take(frame);
            }
            take_events(frame, t->second);
        }
        swofty::json::Object o;
        o["cars"] = static_cast<int64_t>(t->cars);
        o["seconds"] = static_cast<int64_t>(t->seconds);
        o["buffered"] = static_cast<int64_t>(t->buffered);
        o["second"] = static_cast<int64_t>(t->second);
        o["attached"] = t->attached;
        done(Status::good(), swofty::json::dump(swofty::json::Value(std::move(o))));
    });
}

// A race takes its grid from the qualifying before it, whether or not this game could end that session itself.
void Live::keep_host_order(int64_t stage, const std::vector<recording::Puppet::Result> &cars)
{
    std::vector<uint8_t> order;
    if (recording::qualifying_stage(stage)) {
        order.resize(cars.size());
        for (size_t car = 0; car < cars.size(); car++)
            order[cars[car].place - 1] = static_cast<uint8_t>(car);
    }
    std::lock_guard<std::mutex> lock(m_);
    host_order_ = std::move(order);
}

Status Live::puppet_finish(std::string_view json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    if (!writes_ok_)
        return table_ ? table_->status("race.puppet.writes") : Status::unavailable("race.puppet.writes");
    const char *shape = "finish takes {\"stage\": n, \"cars\": [{\"car\": n, \"place\": n, \"best_lap\": seconds}, ...]}";
    swofty::json::Error err;
    const auto args = swofty::json::parse(json, &err);
    const auto *list = err.ok() && args.is_object() ? args.find("cars") : nullptr;
    if (!list || !list->if_array() || !args["stage"].is_int() || list->if_array()->size() > recording::SLOTS)
        return Status::refused(shape);
    std::vector<recording::Puppet::Result> cars(list->if_array()->size());
    for (const auto &c : *list->if_array()) {
        if (!c.is_object() || !c["car"].is_int() || !c["place"].is_int() || !c["best_lap"].is_number())
            return Status::refused(shape);
        int64_t car = c["car"].as_int(), place = c["place"].as_int();
        if (car < 0 || car >= int64_t(cars.size()) || place < 1 || place > int64_t(cars.size()) ||
            cars[static_cast<size_t>(car)].place)
            return Status::refused("the result's places are not one for each car");
        cars[static_cast<size_t>(car)] = {static_cast<unsigned>(place), static_cast<float>(c["best_lap"].as_double())};
    }
    keep_host_order(args["stage"].as_int(), cars);
    return game_queue().post([this, stage = args["stage"].as_int(), cars = std::move(cars), done = std::move(done)] {
        if (!writes_ok_) {
            done(table_->status("race.puppet.writes"), {});
            return;
        }
        GameState g = read_state(*p_, state_rows_, false);
        Status s = puppet_.finish(*p_, sim(), g.weekend, g.weekend_stage, stage, cars, now_ms());
        // The game may save as soon as the session ends.
        hold_guest_save();
        if (log_)
            log_("race.puppet: finish of stage " + std::to_string(stage) + ": " + (s.ok() ? "written" : text(s)));
        done(s, {});
    });
}

void Live::follow_host_rate()
{
    float rate = puppet_.rate_wanted();
    uintptr_t fn = row("race.cmd.set_playback_rate"), ret = 0;
    uintptr_t handlers = rate > 0 && fn ? command_handlers() : 0;
    if (!handlers)
        return;
    bool called = p_->call_float(fn, handlers, rate, &ret);
    puppet_.rate_set(rate);
    if (log_)
        log_("race.puppet: the host's playback rate " + std::to_string(rate) +
             (called ? "" : " could not be set: the call faulted"));
}

// What this game makes of the session it shows must not reach a save.
void Live::hold_guest_save()
{
    if (!p_ || !puppet_.attached())
        return;
    bool held = autosave_.live(*p_, current_save_handler());
    if (!held && !std::exchange(guest_save_logged_, true) && log_)
        log_("race.puppet: the game's autosave could not be held off: the save handler does not read");
    if (held)
        guest_save_logged_ = false;
}

Status Live::incident_rows_json(std::string *json)
{
    if (!p_)
        return Status::unavailable("hooks");
    uintptr_t s = sim();
    if (!s)
        return Status::refused("no race session on this game");
    *json = incidents_json(*p_, s, [this](uintptr_t o, std::string_view c) { return is_a(*p_, state_rows_, o, c); });
    return Status::good();
}

Status Live::incident_rows_apply(std::string json, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    if (!puppet_.on())
        return Status::refused("race.incidents apply needs race.puppet begin first");
    return game_queue().post([this, json = std::move(json), done = std::move(done)] {
        std::string why;
        auto n = apply_incidents(
            *p_, sim(), json, [this](uintptr_t o, std::string_view c) { return is_a(*p_, state_rows_, o, c); }, &why);
        if (!n) {
            done(Status::refused(why), {});
            return;
        }
        done(Status::good(), "{\"rows\":" + std::to_string(*n) + "}");
    });
}

} // namespace f1m
