#include "state.hpp"

#include <algorithm>
#include <swofty/json.hpp>

#include "race.hpp"
#include "ue.hpp"

namespace f1m {

namespace {

class Reader {
public:
    Reader(Platform &p, const StateRows &rows) : p_(p), r_(p, rows.objects, rows.names) {}

    uintptr_t ptr(uintptr_t at)
    {
        uintptr_t v = 0;
        return at && p_.get(at, &v) ? v : 0;
    }

    bool is_a(uintptr_t obj, std::string_view cls)
    {
        uintptr_t c = ptr(obj + ue::OBJ_CLASS);
        for (int i = 0; c && i < state::MAX_SUPERS; i++) {
            if (r_.object_name(c) == cls)
                return true;
            c = ptr(c + state::STRUCT_SUPER);
        }
        return false;
    }

    uintptr_t member(uintptr_t obj, uintptr_t offset, std::string_view cls)
    {
        uintptr_t v = obj ? ptr(obj + offset) : 0;
        return v && is_a(v, cls) ? v : 0;
    }

    std::string class_name(uintptr_t obj) { return r_.class_name(obj); }

private:
    Platform &p_;
    Reflection r_;
};

} // namespace

const char *screen_name(Screen s)
{
    switch (s) {
    case Screen::none:
        return "none";
    case Screen::main_menu:
        return "main_menu";
    case Screen::career:
        return "career";
    case Screen::race_weekend:
        return "race_weekend";
    case Screen::other:
        return "other";
    }
    return "other";
}

bool GameState::same(const GameState &o) const
{
    return screen == o.screen && mode == o.mode && team_id == o.team_id && weekend_stage == o.weekend_stage &&
           session_state == o.session_state && advancing == o.advancing && saving == o.saving && career_loaded == o.career_loaded;
}

bool is_a(Platform &p, const StateRows &rows, uintptr_t obj, std::string_view cls)
{
    return obj && rows.objects && rows.names && Reader(p, rows).is_a(obj, cls);
}

GameState read_state(Platform &p, const StateRows &rows, bool ask_day)
{
    GameState s;
    if (!rows.objects || !rows.names || !rows.gengine)
        return s;
    Reader r(p, rows);
    uintptr_t engine = r.ptr(rows.gengine);
    uintptr_t world = r.ptr(r.ptr(engine ? engine + state::ENGINE_VIEWPORT : 0) + state::VIEWPORT_WORLD);
    uintptr_t mode = world ? r.ptr(world + state::WORLD_GAME_MODE) : 0;
    if (!mode)
        return s;
    s.world = world;
    s.mode = r.class_name(mode);
    if (r.is_a(mode, "RaceSimGameMode")) {
        s.screen = Screen::race_weekend;
        s.comms = r.member(mode, state::SIM_MODE_COMMS, "RaceSimNotificationsManager");
    } else if (r.is_a(mode, "RaceManagementGameMode"))
        s.screen = Screen::career;
    else if (r.is_a(mode, "MainMenuGameMode"))
        s.screen = Screen::main_menu;
    else
        s.screen = Screen::other;

    uintptr_t handler = r.member(r.member(mode, state::MODE_CUSTOMISATION, "CustomisationManager"),
                                 state::CUSTOMISATION_SAVE_HANDLER, "SaveGameHandler");
    uintptr_t db = r.member(handler, state::SAVE_HANDLER_DB, "DatabaseManager");
    s.save_handler = handler;
    if (handler) {
        uintptr_t owner = 0;
        if (p.get(handler + state::SAVE_LOCK + state::LOCK_OWNER, &owner))
            s.saving = owner != 0;
    }

    uintptr_t events = 0, weekend = 0;
    if (s.screen == Screen::career) {
        events = r.member(r.member(mode, state::MANAGEMENT_AI_TEAMS, "AITeamsManager"), state::AI_TEAMS_EVENT_MANAGER,
                          "GameEventManager");
    } else if (s.screen == Screen::race_weekend) {
        weekend = s.weekend = r.member(mode, state::SIM_MODE_WEEKEND, "RaceWeekendManager");
        events = r.member(weekend, state::WEEKEND_EVENT_MANAGER, "GameEventManager");
        uintptr_t sim = s.sim = r.member(mode, state::SIM_MODE_SIM, "RaceSimManager");
        uint8_t session = 0;
        if (sim && p.get(sim + state::SIM_SESSION_STATE, &session))
            s.session_state = session;
    }
    if (events) {
        int32_t left = 0;
        if (p.get(events + state::EVENT_MANAGER_DAYS_LEFT, &left))
            s.advancing = left > 0;
    }
    if (weekend) {
        uintptr_t stages = weekend + state::WEEKEND_STAGES;
        uintptr_t list = r.ptr(stages + state::STAGES_ARRAY);
        int32_t current = -1;
        uint8_t value = 0;
        if (list && p.get(stages + state::STAGES_CURRENT, &current) && current >= 0 && current < 64) {
            uintptr_t stage = r.ptr(list + static_cast<uintptr_t>(current) * 8);
            if (stage && p.get(stage + state::STAGE_VALUE, &value))
                s.weekend_stage = value;
        }
    }

    if (db && s.screen != Screen::main_menu) {
        int64_t team = 0;
        uintptr_t cache = r.ptr(db + state::DB_CACHE);
        if (cache && p.get(cache + state::CACHE_PLAYER + state::PLAYER_TEAM, &team) && team > 0)
            s.team_id = team;
        uint32_t owner = 0;
        s.db_here = p.get(db + state::DB_OWNER_THREAD, &owner) && owner && owner == p.thread_id();
    }
    s.career_loaded = (s.screen == Screen::career || s.screen == Screen::race_weekend) && s.team_id.has_value();
    uintptr_t day = 0;
    if (ask_day && s.career_loaded && s.db_here && rows.get_day && p.call(rows.get_day, db, 0, 0, &day))
        s.day = static_cast<int32_t>(static_cast<uint32_t>(day));
    return s;
}

std::string state_json(const GameState &s, const std::string &build)
{
    using swofty::json::Value;
    auto opt = [](const auto &v) { return v ? Value(static_cast<int64_t>(*v)) : Value(); };
    swofty::json::Object o;
    o["build"] = build;
    o["screen"] = std::string(screen_name(s.screen));
    o["mode"] = s.mode.empty() ? Value() : Value(s.mode);
    o["career_loaded"] = s.career_loaded;
    o["team_id"] = opt(s.team_id);
    o["day"] = opt(s.day);
    o["advancing"] = s.advancing ? Value(*s.advancing) : Value();
    o["saving"] = s.saving ? Value(*s.saving) : Value();
    o["weekend_stage"] = opt(s.weekend_stage);
    o["session_state"] = opt(s.session_state);
    o["in_session"] = s.in_session();
    return swofty::json::dump(Value(std::move(o)));
}

std::string session_start_json(Platform &p, const GameState &s)
{
    using swofty::json::Value;
    if (!s.weekend)
        return {};
    auto byte = [&](uintptr_t at) {
        uint8_t v = 0;
        return p.get(at, &v) ? Value(static_cast<int64_t>(v)) : Value();
    };
    auto flag = [&](uintptr_t at) {
        uint8_t v = 0;
        return p.get(at, &v) ? Value(v != 0) : Value();
    };
    swofty::json::Object o;
    o["pressed"] = flag(s.weekend + state::WEEKEND_PRESSED);
    o["step"] = byte(s.weekend + state::WEEKEND_STEP);
    o["entered"] = flag(s.weekend + state::WEEKEND_ENTERED);
    o["session"] = byte(s.weekend + state::WEEKEND_SESSION);
    o["screen"] = byte(s.weekend + state::WEEKEND_SCREEN);
    o["phase"] = byte(s.weekend + state::WEEKEND_PHASE);
    o["weekend_stage"] = s.weekend_stage ? Value(*s.weekend_stage) : Value();
    o["session_state"] = s.session_state ? Value(*s.session_state) : Value();
    int32_t step = 0;
    o["stage_step"] = p.get(s.weekend + state::WEEKEND_STAGES + state::STAGES_STEP, &step) ? Value(int64_t{step}) : Value();

    uintptr_t events = 0, cinematics = 0, view = 0;
    int32_t days = 0;
    uint8_t busy = 0, playing = 0, next = 0;
    const bool counted = p.get(s.weekend + state::WEEKEND_EVENT_MANAGER, &events) && events &&
                         p.get(events + state::EVENT_MANAGER_DAYS_LEFT, &days) &&
                         p.get(events + state::EVENT_MANAGER_BUSY, &busy);
    o["days_left"] = counted ? Value(int64_t{days}) : Value();
    const bool seen = p.get(s.weekend + state::WEEKEND_CINEMATICS, &cinematics) && cinematics &&
                      p.get(cinematics + state::CINEMATICS_STATE, &playing);
    const bool plays = playing != 0 && playing != state::CINEMATIC_OVER;
    o["cinematic"] = seen ? Value(plays) : Value();
    const bool viewless = p.get(s.weekend + state::WEEKEND_VIEW, &view) && !view;
    p.get(s.weekend + state::WEEKEND_STEP, &next);

    swofty::json::Array loading;
    const unsigned cars = s.sim ? std::min(car_count(p, s.sim), cardata::MAX_ACTORS) : 0;
    for (unsigned i = 0; i < cars; i++) {
        uintptr_t actor = 0;
        uint8_t loaded = 0;
        if (p.get(s.sim + cardata::CAR_ACTORS + i * 8, &actor) && actor && p.get(actor + state::ACTOR_LOADED, &loaded) &&
            (loaded & state::ACTOR_ALL_LOADED) != state::ACTOR_ALL_LOADED)
            loading.push_back(int64_t{i});
    }
    uint8_t entered = 1;
    p.get(s.weekend + state::WEEKEND_ENTERED, &entered);
    o["waits_for"] = !entered                                       ? Value("not_entered")
                     : viewless                                     ? Value("no_view")
                     : days > 0 || busy                             ? Value("days")
                     : !loading.empty()                             ? Value("cars")
                     : plays && next == state::STEP_AFTER_CINEMATIC ? Value("cinematic")
                                                                    : Value();
    o["cars_loading"] = std::move(loading);
    return swofty::json::dump(Value(std::move(o)));
}

} // namespace f1m
