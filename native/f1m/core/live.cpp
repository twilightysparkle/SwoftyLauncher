#include "live.hpp"

#include <algorithm>
#include <climits>

#include <swofty/json.hpp>

#include "career.hpp"
#include "queue.hpp"
#include "ue.hpp"

namespace f1m {

namespace {

// A session is running while the race tick came within this.
constexpr int64_t TICK_FRESH_MS = 2000;
// UGameEventManager, as the AdvanceToNextEvent handler's view holds it.
constexpr uintptr_t VIEW_EVENT_MANAGER = 0x38;

int64_t now_ms()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

struct Need {
    Hook hook;
    const char *row;
    // The capabilities that need the hook; empty for every one that needs the game (the engine tick, which every such
    // capability's @game has), so not those the loader applies.
    std::vector<const char *> caps;
};

const std::vector<Need> &needs()
{
    static const std::vector<Need> list = {
        {Hook::engine_tick, "ue.game_engine_tick", {}},
        {Hook::race_tick, "race.manager_tick", {"race.read", "race.control"}},
        {Hook::sim_step, "race.sim_step", {"race.puppet"}},
        {Hook::controller_for, "race.control.controller_for", {"race.control"}},
        {Hook::time_scale_push, "race.time_scale_push", {"race.control"}},
        {Hook::time_scale_pop, "race.time_scale_pop", {"race.control"}},
        {Hook::registrar, "race.cmd_registrar", {"race.control"}},
        {Hook::advance_handler, "career.flow.advance_handler", {"career.flow"}},
        {Hook::day_end, "career.humans.ai_teams_dayend", {"career.flow"}},
        {Hook::can_advance_day, "career.flow.can_advance_day", {"career.flow"}},
        {Hook::ai_team_filter, "career.humans.ai_team_filter_site", {"career.humans"}},
        {Hook::ai_setup, "race.ai_setup", {"track.ai_base"}},
    };
    return list;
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
    case Hook::controller_for:
        return "RaceSim_ControllerForCar";
    case Hook::time_scale_push:
        return "RaceSimManager::SetLayerTimeScale";
    case Hook::time_scale_pop:
        return "RaceSimManager::ClearLayerTimeScale";
    case Hook::registrar:
        return "RaceGUIEvents::RegisterEvents";
    case Hook::advance_handler:
        return "ManagementGUIEvents::OnAdvanceToNextEvent";
    case Hook::day_end:
        return "AITeamsManager::ProcessEvent_DayEnd";
    case Hook::can_advance_day:
        return "CanAdvanceDay";
    case Hook::ai_team_filter:
        return "BuildAITeamList's filter";
    case Hook::ai_setup:
        return "RaceAIStrategist::Setup";
    }
    return "?";
}

void Live::start(Platform *platform, const std::map<std::string, RowResult> &rows, CapabilityTable &table, Emit emit,
                 const std::function<void(const std::string &)> &log)
{
    p_ = platform;
    rows_ = rows;
    emit_ = std::move(emit);
    log_ = log;
    bool tick = false;
    for (const auto &n : needs()) {
        std::vector<std::string> caps;
        for (const auto &[name, s] : table.all())
            if (n.caps.empty() ? !loader_applied(name) : std::find_if(n.caps.begin(), n.caps.end(), [&](const char *c) {
                                                             return name == c;
                                                         }) != n.caps.end())
                caps.push_back(name);
        bool wanted = false;
        for (const auto &c : caps)
            wanted = wanted || table.status(c).ok();
        if (!wanted)
            continue;
        auto it = rows_.find(n.row);
        std::string why;
        if (!p_)
            why = "no game to hook";
        else if (it == rows_.end() || !it->second.why.empty())
            why = n.row;
        else if (n.hook == Hook::ai_team_filter && it->second.address != row("career.humans.ai_team_filter"))
            why = "the lea does not load career.humans.ai_team_filter";
        else if (n.hook == Hook::controller_for || n.hook == Hook::ai_team_filter)
            why = p_->hook(n.hook, it->second.site, it->second.address, it->second.thunk);
        else
            why = p_->hook(n.hook, it->second.address, 0, it->second.thunk);
        if (why.empty()) {
            log("hook " + std::string(hook_name(n.hook)) + ": in");
            tick = tick || n.hook == Hook::engine_tick;
            continue;
        }
        log("hook " + std::string(hook_name(n.hook)) + ": not in (" + why + "); off: the capabilities that need it");
        for (const auto &c : caps)
            if (table.status(c).ok())
                table.set_unavailable(c, "hook " + std::string(hook_name(n.hook)) + ": " + why);
    }
    race_read_ = table.status("race.read").ok();
    Status game = table.status("game");
    game_queue().set_available(tick && game.ok(), tick ? std::string() : game.reason);
}

void Live::on_engine_tick()
{
    game_queue().drain();
    bool on;
    {
        std::lock_guard<std::mutex> lock(m_);
        on = advance_.on && advance_.started;
    }
    if (on && !advancing(event_manager()))
        finish_advance(nullptr);
}

void Live::on_race_tick(uintptr_t sim)
{
    sim_ = sim;
    last_tick_ms_ = now_ms();
    if (!race_read_ || !p_ || !emit_)
        return;
    float second = 0;
    if (!p_->get(sim + sim::SECOND, &second) || second == last_second_)
        return;
    last_second_ = second;
    std::map<uint8_t, Controller> applied;
    {
        std::lock_guard<std::mutex> lock(m_);
        applied = applied_;
    }
    emit_(SWOFTY_F1M_EVENT_RACE_TICK, frame_json(*p_, sim, applied));
}

bool Live::on_sim_step(uintptr_t sim)
{
    sim_ = sim;
    return !puppet_;
}

uint8_t Live::on_controller_for(uint8_t car, bool, uint8_t game_value)
{
    std::lock_guard<std::mutex> lock(m_);
    if (car == 0)
        applied_.clear();
    auto it = controllers_.find(car);
    if (it == controllers_.end())
        return game_value;
    applied_[car] = it->second;
    return controller_value(it->second, car);
}

bool Live::on_time_scale_push(uint8_t layer, bool on, float scale) { return pause_.push(layer, on, scale); }

bool Live::on_time_scale_pop(uint8_t layer) { return pause_.pop(layer); }

void Live::on_registrar(uintptr_t handlers) { handlers_ = handlers; }

bool Live::on_advance_pressed(uintptr_t view)
{
    uintptr_t gem = 0;
    if (p_ && p_->get(view + VIEW_EVENT_MANAGER, &gem) && gem)
        event_manager_ = gem;
    if (!held_)
        return true;
    std::string reason;
    {
        std::lock_guard<std::mutex> lock(m_);
        reason = hold_reason_;
    }
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_CONTINUE_PRESSED,
              swofty::json::dump(swofty::json::Value(swofty::json::Object{{"reason", reason}})));
    return false;
}

void Live::on_day_end(int32_t day)
{
    last_day_ = day;
    if (emit_)
        emit_(SWOFTY_F1M_EVENT_DAY_ADVANCED, "{\"day\":" + std::to_string(day) + "}");
    bool stop = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        if (advance_.on && day >= advance_.target && advance_.stopped_by.empty()) {
            advance_.stopped_by = "day";
            stop = true;
        }
    }
    uintptr_t ret = 0;
    if (stop && p_)
        p_->call(row("career.flow.request_stop"), event_manager(), 0, 0, &ret);
}

void Live::on_can_advance_day(bool can)
{
    std::lock_guard<std::mutex> lock(m_);
    if (!can && advance_.on && advance_.stopped_by.empty())
        advance_.stopped_by = "blocker";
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

bool Live::on_ai_team_filter(int64_t team)
{
    std::lock_guard<std::mutex> lock(m_);
    if (!list_built_) {
        list_built_ = true;
        humans_applied_.clear();
    }
    if (!humans_.count(team))
        return true;
    humans_applied_.insert(team);
    return false;
}

uintptr_t Live::row(const char *id) const
{
    auto it = rows_.find(id);
    return it == rows_.end() || !it->second.why.empty() ? 0 : it->second.address;
}

bool Live::resolved(const char *id) const { return row(id) != 0; }

uintptr_t Live::sim()
{
    if (uintptr_t s = sim_)
        return s;
    if (!p_)
        return 0;
    uintptr_t s = 0;
    if (uintptr_t h = handlers_; h && p_->get(h + sim::HANDLER_SIM, &s) && s)
        return s;
    if (resolved("ue.guobjectarray") && resolved("ue.name_pool"))
        return Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")).find_by_class("RaceSimManager");
    return 0;
}

uintptr_t Live::save_handler()
{
    if (!p_ || !resolved("ue.guobjectarray") || !resolved("ue.name_pool"))
        return 0;
    Reflection r(*p_, row("ue.guobjectarray"), row("ue.name_pool"));
    uintptr_t h = save_handler_;
    if (h && r.class_name(h) == "SaveGameHandler")
        return h;
    h = r.find_by_class("SaveGameHandler");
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
    o["target"] = a.target;
    o["stopped_by"] = stopped_by;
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

Status Live::frame(std::string *json)
{
    if (!p_)
        return Status::unavailable("hooks");
    uintptr_t s = sim();
    if (!s)
        return Status::refused("no race session is loaded (the game has no race sim yet)");
    std::map<uint8_t, Controller> applied;
    {
        std::lock_guard<std::mutex> lock(m_);
        applied = applied_;
    }
    *json = frame_json(*p_, s, applied);
    return Status::good();
}

Status Live::set_controllers(std::string_view json, std::string *result)
{
    std::string why;
    auto map = parse_controllers(json, &why);
    if (!map)
        return Status::refused(why);
    size_t n = map->size();
    {
        std::lock_guard<std::mutex> lock(m_);
        controllers_ = std::move(*map);
    }
    swofty::json::Object o;
    o["applies"] = std::string(session_running() ? "next_session" : "session_load");
    o["cars"] = static_cast<int64_t>(n);
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

Status Live::command(int32_t car, std::string_view name, std::string_view args, Done done)
{
    const Command *c = f1m::command(name);
    if (!c)
        return Status::refused("unknown command " + std::string(name));
    if (c->args == CommandArgs::unmapped || !resolved(c->row))
        return Status::unavailable(c->row);
    std::string why;
    auto value = command_value(*c, args, &why);
    if (!value)
        return Status::refused(why);
    if (car < 0 || car >= static_cast<int32_t>(sim::MAX_CARS))
        return Status::refused("car " + std::to_string(car) + " is not a car index");
    if (!p_)
        return Status::unavailable("hooks");
    return game_queue().post([this, c, car, v = *value, done = std::move(done)] {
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
        uintptr_t ret = 0;
        uintptr_t handlers = handlers_;
        const char *via = nullptr;
        bool ran = false;
        if (handlers) {
            ran = p_->call(row(c->row), handlers, static_cast<uintptr_t>(car), v, &ret);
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
        done(Status::good(), std::string("{\"via\":\"") + via + "\"}");
    });
}

Status Live::no_pause_layers(std::string_view json)
{
    std::string why;
    auto layers = parse_layers(json, &why);
    if (!layers)
        return Status::refused(why);
    pause_.set(*layers);
    return Status::good();
}

Status Live::puppet(bool on)
{
    puppet_ = on;
    return Status::good();
}

Status Live::set_human_teams(std::string_view json, std::string *result)
{
    swofty::json::Error err;
    auto v = swofty::json::parse(json, &err);
    const auto *arr = err.ok() ? v.if_array() : nullptr;
    if (!arr)
        return Status::refused("set_human_teams takes [team_id, ...]");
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
        loaded = list_built_;
        list_built_ = false;
    }
    *result = std::string("{\"applies\":\"") + (loaded ? "next_load" : "career_load") + "\"}";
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

Status Live::flow_hold(std::string reason)
{
    {
        std::lock_guard<std::mutex> lock(m_);
        hold_reason_ = std::move(reason);
    }
    held_ = true;
    return Status::good();
}

Status Live::flow_release()
{
    held_ = false;
    return Status::good();
}

Status Live::flow_advance_to(int64_t day, Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    int64_t today = last_day_;
    if (today >= 0 && day <= today)
        return Status::refused("day " + std::to_string(day) + " is not ahead (the last day that ended is " +
                               std::to_string(today) + ")");
    {
        std::lock_guard<std::mutex> lock(m_);
        if (advance_.on)
            return Status::busy("an advance_to is running");
        advance_.on = true;
        advance_.target = day;
        advance_.done = std::move(done);
    }
    Status s = game_queue().post([this] {
        uintptr_t gem = event_manager();
        uintptr_t ret = 0;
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
        int64_t today = last_day_, target;
        {
            std::lock_guard<std::mutex> lock(m_);
            advance_.started = true;
            target = advance_.target;
        }
        uintptr_t days = today >= 0 ? static_cast<uintptr_t>(std::min<int64_t>(target - today, INT_MAX)) : INT_MAX;
        if (!p_->call(row("career.flow.advance_days"), gem, days, 1, &ret)) {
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

Looks *Live::looks()
{
    if (!looks_ && p_ && resolved("ue.guobjectarray") && resolved("ue.name_pool") && resolved("ue.process_event"))
        looks_ =
            std::make_unique<Looks>(*p_, Reflection(*p_, row("ue.guobjectarray"), row("ue.name_pool")), row("ue.process_event"));
    return looks_.get();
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

Status Live::career_export(Done done)
{
    if (!p_)
        return Status::unavailable("hooks");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post([this, done = std::move(done)] {
        CareerSites sites{row("career.export"), row("career.import_step1"), row("career.import_step2"),
                          row("career.import_restore"), row("career.import_step3")};
        std::string bytes;
        Status st =
            advancing(event_manager()) ? Status::busy("days are advancing") : export_career(*p_, sites, save_handler(), &bytes);
        career_busy_ = false;
        done(st, std::move(bytes));
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

Status Live::career_import(std::string bytes, int mode, Done done)
{
    if (mode == SWOFTY_F1M_IMPORT_RELOAD)
        return Status::unavailable("career.slots");
    if (mode != SWOFTY_F1M_IMPORT_LIVE)
        return Status::refused("an import's mode is live or reload");
    if (!p_)
        return Status::unavailable("hooks");
    if (career_busy_.exchange(true))
        return Status::busy("another career call is running");
    Status s = game_queue().post([this, bytes = std::move(bytes), done = std::move(done)] {
        CareerSites sites{row("career.export"), row("career.import_step1"), row("career.import_step2"),
                          row("career.import_restore"), row("career.import_step3")};
        std::string note;
        Status st = advancing(event_manager()) ? Status::busy("days are advancing")
                                               : import_career(*p_, sites, save_handler(), bytes.data(), bytes.size(), &note);
        career_busy_ = false;
        if (!note.empty() && log_)
            log_("career.live import: " + note);
        done(st, {});
    });
    if (!s.ok())
        career_busy_ = false;
    return s;
}

Live &live()
{
    static Live *l = new Live;
    return *l;
}

} // namespace f1m
