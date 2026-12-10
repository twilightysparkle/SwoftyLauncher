// SPDX-License-Identifier: MIT
#pragma once
#include <cstdint>
#include <optional>
#include <swofty/events.hpp>
#include <swofty/live.hpp>
#include <swofty/systems/control.hpp>

// The pit lane: each car's garage and pit box, from the core's live state (swofty/live.hpp). The core reads the garage
// index Game_PitLane_AssignGarageIndices gives each car when a session's pit lane is built: 2 x the team's garage slot
// plus the car's seat (the reverse on tracks whose garage order runs the other way), 99 for the safety car. The pit
// box is the garage index / 2, box 12 for the safety car. Both need the live state (the experimental feature
// telemetry) on a build where its pit lane group is on, and a game header that exports the garage field; elsewhere
// they read nothing. A car's place in the pit lane and its stops are live::pit_status and live::pit_stops, and the
// moments it changes are session.pit and session.pit_stop (swofty/systems/sessions.hpp).
//
// The garage operations (standard library 1.10, session operations version 3) put cars in their garages and hold the
// garage exit: send_to_garage(), send_all_to_garage(), hold_garage_exit(), garage_exit_held(), and the player's leave
// commands fire session.garage.leave. Session operations version 4 adds the player's own trips in practice and
// qualifying: return_to_garage() with the game's lap charge, lift_restriction() for a mode's no_flying_lap and
// no_return_to_garage, and session.garage.leave's place, which starts a leave at the pit exit or the flying lap start.

namespace swofty::pitlane {

inline constexpr uint8_t safety_car_garage = SWOFTY_LIVE_GARAGE_SAFETY_CAR;
inline constexpr uint8_t safety_car_box = 12;

inline std::optional<uint8_t> garage(const live::Car &c)
{
    return live::has(c, SWOFTY_LIVE_HAVE_GARAGE) ? std::optional<uint8_t>(c.garage) : std::nullopt;
}

inline std::optional<uint8_t> pit_box(const live::Car &c)
{
    return live::has(c, SWOFTY_LIVE_HAVE_GARAGE) ? std::optional<uint8_t>(c.pit_box) : std::nullopt;
}

inline bool safety_car(const live::Car &c)
{
    return live::has(c, SWOFTY_LIVE_HAVE_GARAGE) && c.garage == safety_car_garage;
}

// The car's seat in its team's garage slot: 0 or 1, the lower bit of the garage index. On a track whose garage order
// runs the other way the game swaps the two seats, so this is the side of the slot, not the driver's number.
inline std::optional<uint8_t> side(const live::Car &c)
{
    if (!live::has(c, SWOFTY_LIVE_HAVE_GARAGE) || c.garage == safety_car_garage)
        return std::nullopt;
    return uint8_t(c.garage & 1);
}


using Result = sessions::Result;

// Puts the car with this vehicle id in its garage the way the game's Return to Garage does, without the session
// time skip and the lap's fuel and wear it charges: pit status 9 (in garage). Works on the player and the AI. The
// player's screen goes black and comes back in the garage menu. ok once done (or queued to the next frame from
// another thread); blocked, with no game call, for a car the game's Return to Garage refuses (pit status 0 or 9 to
// 12, a return already pending, or a pit lane record that does not read); invalid for a car that has no garage; late
// with no live session; unavailable on a core without session operations version 3 or a build where the garage call
// does not resolve.
inline Result send_to_garage(uint32_t vehicle)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 3 || !t->garage_send)
        return Result::unavailable;
    return swofty::detail::session_result(t->garage_send(vehicle));
}

// Puts every car of the session in its garage the same way, skipping the cars send_to_garage() would block. ok when
// at least one car was sent; blocked when every car was skipped; late when the garages hold no car.
inline Result send_all_to_garage()
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 3 || !t->garage_send_all)
        return Result::unavailable;
    return swofty::detail::session_result(t->garage_send_all());
}

// Holds (true) or releases (false) the garage exit. While held the AI's garage release waits and the player's leave
// commands are refused (session.garage.leave); a leave already under way when the hold began (a fade already
// started) is sent back to the garage once the car is out. On release the next AI car leaves at once and the
// others follow at the game's spacing, 6 to 18 s apart. The core releases a held exit when the session ends.
inline Result hold_garage_exit(bool held)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 3 || !t->garage_exit_hold)
        return Result::unavailable;
    return swofty::detail::session_result(t->garage_exit_hold(held ? 1 : 0));
}

inline bool garage_exit_held()
{
    auto t = swofty::detail::live_session_ops();
    return t && t->version >= 3 && t->garage_exit_held && t->garage_exit_held() == 1;
}

// Puts the player's car in its garage the way the pause menu's Return to Garage does: the game charges the fuel, tyre
// and power unit wear of the rest of the lap, and skips the session clock by the rest of the lap unless the mode is an
// online career, where the game never skips it. blocked for another car, outside practice and qualifying (one-shot
// qualifying and the time trial too) and for a car send_to_garage() blocks; late with no live session or player;
// unavailable on a core without session operations version 4.
inline Result return_to_garage(uint32_t vehicle)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 4 || !t->garage_return)
        return Result::unavailable;
    return swofty::detail::session_result(t->garage_return(vehicle));
}

// A game mode's option restrictions over the garage (its optionRestrictions).
enum class Restriction : uint32_t {
    no_flying_lap = SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP,             // no Flying Lap in the garage's track options
    no_return_to_garage = SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, // return_to_garage_allowed off
};

// Lifts (true) or puts back (false) one of the running mode's restrictions with the game's own option calls. ok once
// done or when the mode does not carry it; late when the mode carries neither restriction; unavailable on a core
// without session operations version 4 or a build where the option calls do not resolve. The core puts a lifted
// restriction back when the session ends, so lift it again in the next session.
inline Result lift_restriction(Restriction r, bool lifted)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 4 || !t->restriction_lift)
        return Result::unavailable;
    return swofty::detail::session_result(t->restriction_lift(uint32_t(r), lifted ? 1 : 0));
}

inline bool restriction_lifted(Restriction r)
{
    auto t = swofty::detail::live_session_ops();
    if (!t || t->version < 4 || !t->restrictions_lifted)
        return false;
    int bits = t->restrictions_lifted();
    return bits > 0 && (uint32_t(bits) & uint32_t(r)) != 0;
}

// Which garage command the player pressed.
enum class Leave : uint8_t {
    go_to_track = 0, // Go To Track: opens the track options (garage cockpit)
    drive_out = 1,   // a drive-out (garage cockpit, request 0)
    programme = 2,   // a practice programme's leave (request 1)
    flying_lap = 3,  // the fade-out leave (request 1 after the fade)
    pause_menu = 4,  // the pause menu's drive-out in the garage
};

// Where a leave puts the car (session.garage.leave version 2). pit_exit and flying_lap apply to the player's car in
// practice and qualifying (not one-shot qualifying): the press runs as the garage's flying lap leave, which places the
// car on the track at the lap model's speed and charges the fuel, tyre and power unit wear of the lap up to that point.
enum class Place : uint8_t {
    as_pressed = 0, // what the pressed command does
    pit_exit = 1,   // on the track just past the pit exit; as_pressed when the track or the build has no pit exit spot
    flying_lap = 2, // the game's own flying lap start
};

inline const char *name(Leave l)
{
    switch (l) {
    case Leave::go_to_track:
        return "go to track";
    case Leave::drive_out:
        return "drive out";
    case Leave::programme:
        return "programme";
    case Leave::flying_lap:
        return "flying lap";
    default:
        return "pause menu";
    }
}

namespace events {

// The player presses a garage command that leaves the garage (cancel), on the game thread inside the garage view
// model's command handler, before the game acts on it. refuse starts true while hold_garage_exit is on; a before
// handler may change it, and a replace handler returning true refuses the press. A refused press changes nothing in
// the garage menu. When it is refused and message is not empty the core shows it in the game's popup: the core's
// default says the pit exit is closed, and a before handler may write its own (UTF-8, title and body split by the
// first '\n') or clear it to show nothing. Version 2: a before handler may set place on a press it lets through, for
// a drive-out, a programme or a flying lap leave; version 1 handlers see it as their reserved byte.
struct GarageLeave {
    static constexpr const char *point = "session.garage.leave";
    static constexpr uint32_t version = 2;
    uint32_t size, payload_version;
    uint32_t car;        // the player's vehicle id, SWOFTY_LIVE_NO_CAR when it is not read
    uint32_t command;    // the command's hash (djb2 of its name)
    Leave action;
    uint8_t held;        // 1 while hold_garage_exit is on
    uint8_t refuse;
    Place place;         // as_pressed; see Place
    char message[256];
};

}

}
