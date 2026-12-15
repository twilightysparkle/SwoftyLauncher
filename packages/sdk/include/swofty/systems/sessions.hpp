// SPDX-License-Identifier: MIT
#pragma once
#include <optional>
#include <string>
#include <vector>
#include <swofty/events.hpp>
#include <swofty/registry.hpp>
#include <swofty/systems/cars.hpp>
#include <swofty/systems/control.hpp>
#include <swofty/systems/forward.hpp>

// Sessions: in 1.6.0 the rules a Grand Prix or Time Trial box carries (content::Package::rules), applied
// when a session loads in that box, and who drives a car: set_control hands a car to the AI or back to its
// human, and session.player.control runs around the game's own switches; session.lap fires when a car
// crosses the line. The rest of the sessions system ships later.

namespace swofty::sessions {

// content.package 1.5 rules.grid: how a box's race grid forms from qualifying. best_lap is the game's own order;
// best_of ranks each driver's best lap over every qualifying-type session of the weekend; aggregate ranks the sum of
// the best laps of the two fastest sessions. rule_107 moves a car slower than 107 % of pole to the back of the grid.
// rows (cars per row, repeating from the front, e.g. {3, 2}) is design only in this version.
enum class GridQualifying { best_lap, best_of, aggregate };
SWOFTY_ENUM(GridQualifying, best_lap, best_of, aggregate)

struct GridRules {
    GridQualifying qualifying = GridQualifying::best_lap;
    std::vector<int> rows;
    bool rule_107 = false;
};
SWOFTY_RECORD(GridRules, qualifying, rows, rule_107)

// A points system (launcher 1.9.61): one game_setup.session_standings row the core adds at boot, a copy of the stock
// standard_race preset with these points. A box names it in content.package rules.points; the era picker points the
// race sessions of swofty_f1 at it when the box is pressed.
struct Points {
    static constexpr Version version{1, 0};
    std::vector<int> points;                   // per finishing position, from P1; padded with 0 to 26 places
    std::optional<int> fastest_lap;            // the fastest lap bonus (BestOfTop10); empty: none
    std::vector<std::vector<int>> reduced;     // races stopped at 75, 50 and 25 % distance; a missing entry: the full points
    json::Value extra;
};
SWOFTY_RECORD(Points, points, fastest_lap, reduced)
inline Registry<Points> points{"session.points", {.applies = Applies::boot}};

struct Rules {
    Ref<Mode> mode;
    Ref<Points> points;
    Ref<power::DrsRule> drs;
    Ref<tyres::Class> tyre_class;
    Ref<RulesProfile> rules_profile;
    Ref<cars::Profile> car_profile;
    bool refuelling = false;
    std::optional<float> race_fuel_kg;
    std::optional<bool> tyre_warmers;   // content.package 1.4: the box's races with or without tyre warmers; empty = the mode's
    std::optional<float> refuel_stint_kg;   // content.package 1.5: a pit stop fills to this; empty = race_fuel_kg, else a full tank
    std::optional<float> quali_fuel_kg;     // content.package 1.5: the fuel each car starts qualifying with; empty = the game's
    bool race_start_fuel_from_quali = false; // content.package 1.5: parc ferme, the race starts with the fuel left after qualifying
    bool race_tyre_change = true;           // content.package 1.5: false keeps unpunctured tyres at race pit stops
    std::optional<int> race_time_limit_s;   // content.package 1.5: the race time limit in seconds (60..86400); empty = the mode's
    std::string weekend_mode;           // content.package 1.5: a game_setup_modes row whose weekend the box runs; empty = the mode's
    std::optional<std::string> safety_car;   // content.package 1.5: off, reduced, standard or increased; empty = the player's
    std::optional<bool> formation_lap;       // content.package 1.5: the game's formation lap option; empty = the player's
    std::optional<std::string> penalties;    // content.package 1.5: off, corner_cutting_only, esports or on; empty = the player's
    std::optional<std::string> corner_cutting;   // content.package 1.5: regular or strict; empty = the player's
    std::optional<GridRules> grid;      // content.package 1.5: how the box's race grid forms; empty = the game's grid
    std::vector<std::string> qualifying_tyres;   // content.package 1.5: "softer" / "medium" / "harder" used only in qualifying
    std::optional<bool> mandatory_tyre_change;   // content.package 1.6: two dry compounds required or not; empty = the mode's
    std::vector<std::string> setup_locked;   // content.package 1.8: setup sliders the box locks (SWOFTY_BOX_SETUP=1)
};
SWOFTY_RECORD(Rules, mode, points, drs, tyre_class, rules_profile, car_profile, refuelling, race_fuel_kg, tyre_warmers, refuel_stint_kg, quali_fuel_kg, race_start_fuel_from_quali, race_tyre_change, race_time_limit_s, weekend_mode, safety_car, formation_lap, penalties, corner_cutting, grid, qualifying_tyres,
              mandatory_tyre_change, setup_locked)

inline Result set_control(cars::live::Car car, Control mode)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || !t->set_control)
        return Result::unavailable;
    return swofty::detail::session_result(t->set_control(car.index(), mode == Control::ai ? 1u : 0u));
}

// Disqualifies a car through the game's own rules (standard library 1.8, experimental): the car goes to the AI
// with the DISQUALIFIED reason and the session result marks it disqualified. late before the session has a rule
// manager or while the car has no controller set, unavailable on a core without session operations version 2 or
// when the game call does not resolve. Called while the game swaps controllers it is queued to the next frame.
inline Result disqualify(cars::live::Car car)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 2 || !t->disqualify)
        return Result::unavailable;
    return swofty::detail::session_result(t->disqualify(car.index()));
}

// The session clock (standard library 1.10, session operations version 3). pause() stops it with the game's red flag
// pause reason (Sess_SessionTimeSystem_AddPauseReason, reason 4), the same one the race red flag adds: the HUD timer,
// the time left, the AI garage queue and the session end all stop with it, and the game's own pause cannot restart
// it. resume() removes the reason. paused() is true while the core holds it; the core removes it when the session
// ends. ok once done (or queued to the next frame from another thread); late with no live session; unavailable on a
// core without session operations version 3, a build where the clock calls do not resolve, or a remote clock (a
// network client's), which the game does not pause.
// The seconds of time penalty in the car's race result (session operations version 5): the game adds them to the car's race
// time. Empty before the session has a rule manager or a result for the car, and on a core without session
// operations version 5.
inline std::optional<double> time_penalty(cars::live::Car car)
{
    auto t = swofty::detail::live_session_ops();
    double s = 0;
    if (!t || t->version < 5 || !t->time_penalty || t->time_penalty(car.index(), &s) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return s;
}

// Replaces the car's time penalty (0 to 3600 s). Only the machine that runs the car's race writes the result that
// counts: offline the player's own game, online the car's own game.
inline Result set_time_penalty(cars::live::Car car, double seconds)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 5 || !t->set_time_penalty)
        return Result::unavailable;
    return swofty::detail::session_result(t->set_time_penalty(car.index(), seconds));
}

enum class PitCrew { none, stretch, freeze };

struct PitHold {
    float armed;     // seconds the next stop holds on top of the crew's work and any stop-go
    float holding;   // seconds the stop in the box now holds; 0 outside the box
    float served;    // extra seconds of the last stop that held the car to the end
    uint32_t serves; // stops this session that held the car to the end
    PitCrew crew;    // how the crew waited at that stop
};

// Arms the car's next pit stop with seconds it stays in the box (0 to 600, 0 disarms). The core fixes the number when
// the car enters the pit lane; the crew waits through it, then works.
inline Result set_pit_hold(cars::live::Car car, float seconds)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 5 || !t->set_pit_hold)
        return Result::unavailable;
    return swofty::detail::session_result(t->set_pit_hold(car.index(), seconds));
}

inline std::optional<PitHold> pit_hold(cars::live::Car car)
{
    auto t = swofty::detail::live_session_ops();
    SwoftyPitHold h{};
    h.version = 1;
    h.size = sizeof h;
    if (!t || t->version < 5 || !t->pit_hold || t->pit_hold(car.index(), &h) != SWOFTY_ASSET_OK)
        return std::nullopt;
    PitCrew crew = h.crew == SWOFTY_PIT_CREW_STRETCH ? PitCrew::stretch
                   : h.crew == SWOFTY_PIT_CREW_FREEZE ? PitCrew::freeze
                                                      : PitCrew::none;
    return PitHold{h.armed, h.holding, h.served, h.serves, crew};
}

namespace clock {

inline Result pause()
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 3 || !t->clock_pause)
        return Result::unavailable;
    return swofty::detail::session_result(t->clock_pause());
}

inline Result resume()
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 3 || !t->clock_resume)
        return Result::unavailable;
    return swofty::detail::session_result(t->clock_resume());
}

inline bool paused()
{
    auto t = swofty::detail::live_session_ops();
    return t && t->version >= 3 && t->clock_paused && t->clock_paused() == 1;
}

}

namespace events {

struct PlayerControl {
    static constexpr const char *point = "session.player.control";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    cars::live::Car car;
    Control from, to;
    int32_t reason;
};

// A car crosses the line and its lap counter changes (notify). It fires once per crossing for each car the
// session's ERS system tracks, on the game thread, inside the game's per-car progress update: a handler
// that wants to change the session queues the work for a later frame. The counter also changes when a car
// crosses the line backwards, and a crossing in the pit lane fires too.
struct Lap {
    static constexpr const char *point = "session.lap";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    cars::live::Car car;
};

// A car's pit status changes (notify): inside Game_Pitlane_SetVehicleStatus, on the game thread, after the game has
// stored the new status. status is the game's pit status number (0 to 16) and previous the one it replaced.
struct Pit {
    static constexpr const char *point = "session.pit";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t car;
    uint32_t previous;
    uint32_t status;
};

// A car's pit stop is counted (notify), on the status change where the game adds one to the car's stop count.
// stops is the count after it.
struct PitStop {
    static constexpr const char *point = "session.pit_stop";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t car;
    uint32_t stops;
};

// A car's pit crew has fitted its tyres at a pit stop (notify), after the game's change (Game_PitLane_ApplyPitstopTyres).
// kept is 1 when the box rule race_tyre_change false kept the fitted set for this stop.
struct PitStopTyres {
    static constexpr const char *point = "session.pit_stop.tyres";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t car;
    uint8_t kept;
    uint8_t reserved[3];
};

}

}
