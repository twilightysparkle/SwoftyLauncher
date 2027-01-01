#include "core/boxes/picker/picker.hpp"
#include "core/guards/guard.hpp"

#include "core/boxes/picker/career_season.hpp"
#include "core/boxes/picker/season_points_logic.hpp"
#include "core/runtime/runtime.hpp"

#include "core/apply/content/appliers.hpp"
#include "core/apply/facts.hpp"
#include "core/apply/scheduler.hpp"
#include "core/boxes/box_options.hpp"
#include "core/registry/table.hpp"

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <set>

// Career season rules (docs/std/systems/career.md#the-season-s-rules): a Driver Career or My Team session load, or one of
// an online career in a room whose addon set is known (season_rules_run), puts the box rules of the career's season
// (apply/content/career_rules.hpp) into the career's current game setup mode
// (EntrantsManager +0x2b0), through the same swaps a box press makes in swofty_f1: the DRS group, tyre warmers,
// mandatory tyre change, race time limit and race points, and the fuel, grid and qualifying tyre rules the session
// hooks read. The weekend helper exchange, the game options and the rev lights stay as the career has them (the safety
// car option only by default, see below).
// A load of the same career, season, box and setup mode keeps what the last load put in, unless a put back ran since
// (put_back_drs); any other load puts the last rules back first (leave_front_end), and the career's unload puts them
// back (put_back_career_rules), as does a standings rebuild that finds the career's season has no rules of its own. The
// swaps are dropped with the setup modes when Sess_Apply_ContentAvailability rebuilds them (drop_setup_pointers).
// SWOFTY_CAREER_RULES=0 turns it off.
// SWOFTY_CAREER_SAFETY_CAR=1 also runs the season box's rules.safety_car: the load sets the options store's
// safety_car_frequency (box_options.cpp, the option a box press sets and the safety car logic's deployment points
// condition reads every update), and the put back on unload or on another load gives the player's index back.

namespace era_picker {

namespace {

struct Plan {
    bool career = false, off = false, game_rules = false;
    int year = 0;
    uint8_t *mode = nullptr;
    std::string host, key, why;
    swofty_core::apply::content::CareerBox box;
};

career_rebuild::Rules<Plan> &rules()
{
    static career_rebuild::Rules<Plan> r;
    return r;
}

bool safety_car_on()
{
    char v[16];
    return swofty_core::guards::env_off("SWOFTY_CAREER_SAFETY_CAR", v, [](const char *s) { return s && !strcmp(s, "1"); });
}

// The season box's rules.safety_car into the options store, when the plan runs it.
void apply_career_safety_car(const RuleTarget &t, const swofty_core::apply::content::CareerBox &box)
{
    namespace content = swofty_core::apply::content;
    bool runs = false;
    for (auto &r : box.runs)
        runs = runs || r == "safety_car";
    if (!runs)
        return;
    const int rule = content::box_option_index("safety_car");
    auto pick = content::box_options_for_box(box.entrant_list);
    if (rule < 0 || !pick.settings[size_t(rule)]) {
        box_rules.box_options_log.say(t.prefix + "safety_car: the box holds no setting the option takes");
        return;
    }
    box_rules.box_options_log.say(t.prefix + "safety_car " + *pick.settings[size_t(rule)] + ": " +
                                  runtime::box_option_apply(size_t(rule), *pick.settings[size_t(rule)]));
}

uint8_t *current_setup_mode(uintptr_t ctx, std::string &name)
{
    uintptr_t holder = 0, setup = 0, gsm = 0, gsm_holder = 0, gsm_name = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + SETUP_GAME_SETUP_MODE, gsm) || !gsm)
        return nullptr;
    if (mem::read(gsm + SETUP_MODE_NAME, gsm_holder) && gsm_holder && mem::read(gsm_holder + 0x10, gsm_name))
        mem::c_string(gsm_name, name, 64);
    return reinterpret_cast<uint8_t *>(gsm);
}

}

namespace {

bool career_runs(uintptr_t ctx, bool room_set)
{
    return swofty_core::apply::content::season_rules_run(swofty_core::apply::facts::mode_of(mode_label(ctx)), room_set);
}

Plan plan_of(uintptr_t ctx, bool room_set)
{
    Plan p;
    p.career = career_runs(ctx, room_set);
    if (!p.career)
        return p;
    char off[16];
    p.off = swofty_core::guards::env_off("SWOFTY_CAREER_RULES", off);
    if (p.off) {
        p.box.line = std::string("off (SWOFTY_CAREER_RULES=") + off + "): the career keeps the game's rules";
        p.why = p.box.line;
        return p;
    }
    p.mode = current_setup_mode(ctx, p.host);
    if (p.host.empty())
        p.host = "the career's setup mode";
    swofty_core::registry::Context c = swofty_core::apply::scheduler().context();
    p.year = c.has_year ? c.year : 0;
    p.box = swofty_core::apply::content::career_box_now(c, safety_car_on());
    p.why = p.box.line;
    p.game_rules = swofty_core::apply::content::keeps_game_rules(c, p.box);
    if (!p.box.package.empty() && !p.mode)
        p.why += "; not applied (no game setup mode is current)";
    if (!p.box.package.empty() && !p.box.runs.empty() && p.mode) {
        char at[32];
        std::snprintf(at, sizeof at, "%p", static_cast<void *>(p.mode));
        p.key = p.box.line + "|" + p.host + "|" + at;
    }
    return p;
}

void put_back_season(const std::string &why)
{
    put_back_drs();
    clear_fuel();
    box_rules.career_log.say(why + ": the career season's rules put back");
}

// Whether the rules the last write() put in hold the season's points; read together with rules().in().
std::atomic<bool> wrote_points{false};

struct Game {
    uintptr_t ctx = 0;

    career_rebuild::Gate gate() const
    {
        char off[16];
        const bool career = ctx && career_runs(ctx, false);
        return {career, career && swofty_core::guards::env_off("SWOFTY_CAREER_RULES", off)};
    }

    career_rebuild::Season season() const
    {
        std::string host;
        return career_season_of(swofty_core::registry::store(), swofty_core::apply::scheduler().context(),
                                reinterpret_cast<uintptr_t>(current_setup_mode(ctx, host)), safety_car_on());
    }

    Plan look_up() const { return plan_of(ctx, false); }

    void say(const std::string &line) const { box_rules.career_log.say(line); }

    void nothing(const Plan &p) const { say(p.why); }

    void put_back() const { put_back_season("the career season has no rules of its own"); }

    void write(const Plan &p) const
    {
        RuleTarget t;
        t.modes.push_back(p.mode);
        t.host = p.host;
        t.prefix = "career season " + std::to_string(p.year) + ": ";
        t.weekend = false;
        box_rules.host = t.host;
        say(p.box.line + "; into " + p.host);
        const char *list = p.box.entrant_list.c_str();
        apply_drs(t, list);
        apply_warmers(t, list);
        apply_tyre_change(t, list);
        apply_fuel(t, list);
        apply_weekend(t, nullptr, list);
        apply_points(t, list);
        wrote_points = std::find(p.box.runs.begin(), p.box.runs.end(), "points") != p.box.runs.end();
        apply_grid(t, list);
        apply_quali_tyres(t, list);
        apply_career_safety_car(t, p.box);
    }
};

}

CareerSession career_session(uintptr_t ctx, bool room_set)
{
    Plan p = plan_of(ctx, room_set);
    const bool career = p.career;
    return {career, rules().hold(std::move(p))};
}

void apply_career_rules()
{
    Game game;
    rules().session_load(game);
}

namespace {

uintptr_t current_mode_context()
{
    uintptr_t slot = swofty::api ? swofty::api->resolve("g_Game_Manager") : 0, mgr = 0, ctx = 0;
    if (!slot || !mem::read(slot, mgr) || !mgr || !mem::read(mgr + offsetof(swofty::game::GameManager, mode_context), ctx))
        return 0;
    return ctx;
}

}

runtime::standings_recount::Rules career_rules_before_standings(const char *what, bool season_changed)
{
    std::unique_lock<std::mutex> g(hold.lock, std::try_to_lock);
    Game game{current_mode_context()};
    return career_rebuild::counted(rules().rebuild(game, g.owns_lock(), season_changed, what));
}

namespace {

std::set<std::string> &said_season_points()
{
    static std::set<std::string> said;
    return said;
}

void restore_season_points(void *held) { static_cast<season_points::Swaps *>(held)->restore(); }

// Puts season `season`'s own box points into the current setup mode's race sessions, when it has them and they differ.
void take_season_points(size_t season, size_t current, season_points::Swaps &held)
{
    namespace content = swofty_core::apply::content;
    std::unique_lock<std::mutex> g(hold.lock, std::try_to_lock);
    if (!g.owns_lock())
        return;
    const uintptr_t ctx = current_mode_context();
    const career_rebuild::Gate gate = Game{ctx}.gate();
    if (!gate.career || gate.off)
        return;
    const int past = season < current ? runtime::career_season_year(int(season)) : 0;
    std::string host;
    uint8_t *mode = past ? current_setup_mode(ctx, host) : nullptr;
    if (!mode)
        return;
    swofty_core::registry::Context c = swofty_core::apply::scheduler().context();
    c.year = past;
    c.has_year = true;
    const content::CareerBox box = content::career_box_now(c, false);
    if (box.package.empty() || std::find(box.runs.begin(), box.runs.end(), "points") == box.runs.end())
        return;
    const auto points = content::points_for_box(box.entrant_list, host.empty() ? "swofty_f1" : host);
    const uint8_t *preset = points.found ? parsed_points_preset(points) : nullptr;
    if (!preset)
        return;
    logic::Readable ok = [](const void *p, size_t n) { return mem::readable(p, n); };
    const bool sprint_weekends =
        logic::sprint_weekends_run(swofty_core::guards::env_on("SWOFTY_SPRINT_WEEKEND_POINTS"), runtime::online_career_in_room());
    for (uint64_t *s : logic::race_sessions(ok, mode, sprint_weekends))
        held.swap(s, reinterpret_cast<uint64_t>(preset));
    if (held.size() && said_season_points().insert(std::to_string(past) + " " + points.id).second)
        swofty::log("[career-rules] career season %d: its standings count with box %s's rules.points %s, not the current "
                    "season's; %zu race session(s), put back after",
                    past, box.entrant_list.c_str(), points.id.c_str(), held.size());
}

bool season_points_on()
{
    static const bool on = [] {
        char v[16];
        if (!swofty_core::guards::env_off("SWOFTY_SEASON_POINTS", v))
            return true;
        swofty::log("[career-rules] off (SWOFTY_SEASON_POINTS=%s): finished seasons count with the current season's points", v);
        return false;
    }();
    return on;
}

}

void career_season_points(size_t season, size_t current, void (*rebuild)(void *), void *arg)
{
    season_points::Swaps held;
    if (season < current && season_points_on())
        take_season_points(season, current, held);
    season_points::restoring(rebuild, arg, restore_season_points, &held);
}

bool career_points_in()
{
    std::unique_lock<std::mutex> g(hold.lock, std::try_to_lock);
    if (!g.owns_lock() || !rules().in() || !wrote_points)
        return false;
    const career_rebuild::Gate gate = Game{current_mode_context()}.gate();
    return gate.career && !gate.off;
}

void put_back_career_rules(const char *why)
{
    std::lock_guard<std::mutex> g(hold.lock);
    if (rules().unload())
        put_back_season(why);
    said_season_points().clear();
    wrote_points = false;
}

void forget_career_rules() { rules().dropped(); }

}

namespace runtime {

void era_career_unloaded() { era_picker::put_back_career_rules("the career unloaded"); }

standings_recount::Rules era_career_standings_rebuild(const char *what, bool season_changed)
{
    return era_picker::career_rules_before_standings(what, season_changed);
}

bool era_career_points_in() { return era_picker::career_points_in(); }

void era_career_season_points(size_t season, size_t current, void (*rebuild)(void *), void *arg)
{
    era_picker::career_season_points(season, current, rebuild, arg);
}

bool era_career_points_written() { return era_picker::wrote_points.load(std::memory_order_relaxed); }

}
