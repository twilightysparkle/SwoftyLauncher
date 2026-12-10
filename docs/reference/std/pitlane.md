---
title: Pit lane
description: Each car's garage and pit box from swofty/systems/pitlane.hpp, read from the live state.
---

# Pit lane

The pit lane library gives each car's garage and pit box. The core reads the garage index the game assigns when a session's pit lane is built, through the [live state](./live). A pit board or a garage HUD reads which box a car stops in without reading memory itself.

```cpp [native/src/pit_board.cpp]
#include <swofty/live.hpp>
#include <swofty/systems/pitlane.hpp>

namespace live = swofty::live;
namespace pit = swofty::pitlane;

void draw_pit_board()
{
    std::optional<live::Car> me = live::player();
    if (!me)
        return;
    if (auto box = pit::pit_box(*me))
        swofty::log("[pit-board] box %u, side %u", unsigned(*box), unsigned(pit::side(*me).value_or(0)));
    for (uint32_t v = 0; v < live::max_cars; v++)
        if (auto c = live::car(v); c && pit::safety_car(*c))
            swofty::log("[pit-board] safety car (vehicle %u) in box %u", v, unsigned(pit::safety_car_box));
}
```

```cpp
namespace swofty::pitlane {

inline constexpr uint8_t safety_car_garage = 99;
inline constexpr uint8_t safety_car_box = 12;

std::optional<uint8_t> garage(const live::Car &c);   // 2 x the team's garage slot + the car's side; 99 the safety car
std::optional<uint8_t> pit_box(const live::Car &c);  // garage / 2; 12 for the safety car
std::optional<uint8_t> side(const live::Car &c);     // 0 or 1, the lower bit of the garage; none for the safety car
bool safety_car(const live::Car &c);

}
```

## Send cars to their garages and hold the exit

```cpp
namespace pit = swofty::pitlane;

pit::hold_garage_exit(true);        // AI stay in, the player's leave commands are refused
pit::send_all_to_garage();          // every car to its garage, the player included
// later
pit::hold_garage_exit(false);       // open the exit; the AI leave one by one

swofty::events::on<pit::events::GarageLeave>().before([](pit::events::GarageLeave &e, const swofty::events::Context &) {
    if (e.refuse)
        std::snprintf(e.message, sizeof e.message, "Red flag\nThe pit exit is closed.");
});
```

```cpp
namespace swofty::pitlane {
using Result = sessions::Result;
Result send_to_garage(uint32_t vehicle);
Result send_all_to_garage();
Result hold_garage_exit(bool held);
bool garage_exit_held();

enum class Leave : uint8_t { go_to_track, drive_out, programme, flying_lap, pause_menu };
enum class Place : uint8_t { as_pressed, pit_exit, flying_lap };
namespace events {
struct GarageLeave {                  // "session.garage.leave", cancel, version 2
    uint32_t size, payload_version;
    uint32_t car;                     // the player's vehicle id, SWOFTY_LIVE_NO_CAR when not read
    uint32_t command;                 // djb2 of the command's name
    Leave action;
    uint8_t held, refuse;             // refuse starts as held
    Place place;                      // version 2; version 1 called this byte reserved
    char message[256];                // title, '\n', body; empty shows nothing
};
}
}
```

- **`send_to_garage`** calls `Game_Garage_ReturnVehicleToGarage(entry, vehicle, false)` with the car's entry in the session's `GarageSystem` (found under `k_Live_GarageSystemKey` in the game manager's system registry). The car is placed on its garage spot with pit status 9. With `virtualise` false the session time skip and the lap's fuel and wear that the pause menu's Return to Garage charges are skipped. For the player the screen snaps to black and comes back in the garage. `send_all_to_garage` does the same for every car in every entry.
- **Cars the game would not return:** the pause menu's Return to Garage (`Game_InGameMenuVM_OnReturnToGarage`) refuses a car whose pit lane record (`PitLaneSystem` +0x68, 0x10 per car, state +4, the value `live::Car::pit_state` reads) is 0 or 9 to 12, and a car whose return is already pending (`GarageSystem` +0x220). Returned anyway, a player already in the garage gets the black screen and PLEASE WAIT for good, because the fade comes back only when the car enters the garage. `send_to_garage` answers blocked for such a car, and for one whose record does not read, without calling the game: `[pitlane] send_to_garage: vehicle N not sent: <reason> (pit status S)`. `send_all_to_garage` skips them and names them (`N cars sent to their garages, M skipped (the game's Return to Garage refuses them): ...`); it answers blocked when it skipped every car. The record is read through `k_Live_PitLaneSystemKey`, so it does not need the live state.
- **`hold_garage_exit(true)`** writes `FLT_MAX` to `g_Sess_PitDecision_NextGarageReleaseTime`, so the AI garage release queue lets no car out. The game writes that value too (`Sess_PitDecision_Construct`, the session's per-car reset), so the core writes `FLT_MAX` again every frame while the exit is held and after `send_all_to_garage`. Releasing writes 0: the front car leaves at once and the game sets the next release 6 to 18 s later. The session end puts a held exit back to 0.
- **`session.garage.leave`** fires from the garage cockpit's command handler (`Game_GarageCockpitViewModel_OnCommandRaised`) for Go To Track, the two drive-outs, the programme leave and the fade-out leave, before the game acts. `refuse` starts as `held`; a handler can set it either way, and a replace handler refuses. A refused press returns before the game runs any of it, so the garage menu stays as it was, and the core shows `message` in the game's popup (the default: "Pit exit closed", "The pit exit is closed. Wait in the garage until it opens."). The pause menu's leave (`Leave::pause_menu`) does not fire yet.
- **A leave already under way** when the exit is held (the fade-out leave posts its exit request when the fade ends) still puts the player's car on the track. While the exit is held the core watches the player's pit state (the game's pit lane record, the value `live::Car::pit_state` reads), and a car that goes from a garage state (0, or 8 to 13 up to `LeavingGarage`) into the pit lane or onto the track goes back through `send_to_garage`. A car already out when the hold starts stays out.
- **The garage cockpit wrap** is the core mixin set `garage_exit`, off with `SWOFTY_GARAGE_EXIT=0`. Without it, or on a build where the handler does not resolve, the held exit holds the AI and sends the player back once out.
- **Thread:** the flow thread; calls from another thread are queued to the next frame. Session operations version 3.

## The player's own trips in practice and qualifying

```cpp
namespace pit = swofty::pitlane;

pit::lift_restriction(pit::Restriction::no_flying_lap, true);        // Flying Lap back in the garage's track options
pit::lift_restriction(pit::Restriction::no_return_to_garage, true);

swofty::events::on<pit::events::GarageLeave>().before([](pit::events::GarageLeave &e, const swofty::events::Context &) {
    if (e.action == pit::Leave::drive_out)
        e.place = pit::Place::pit_exit;                              // start just past the pit exit instead
});

pit::return_to_garage(player_vehicle);                               // the pause menu's Return to Garage, charged
```

```cpp
namespace swofty::pitlane {
Result return_to_garage(uint32_t vehicle);
enum class Restriction : uint32_t { no_flying_lap = 1, no_return_to_garage = 2 };
Result lift_restriction(Restriction r, bool lifted);
bool restriction_lifted(Restriction r);
}
```

- **`return_to_garage`** calls `Game_Garage_ReturnVehicleToGarage(entry, vehicle, true)`, which is what the pause menu's Return to Garage does once its fade ends. The game charges the fuel, tyre and power unit wear of the rest of the lap (`Game_Garage_ApplyVirtualisedLapFuelAndWear`) for the local player. It also skips the session clock by the rest of the lap (`Game_GarageReturn_ComputeTimeSkip`) unless the mode is an online career, where it never does. Only the player's car, in practice and qualifying (session types 1 to 8 and 10 to 13, so not the one-shot sessions or the time trial), and only a car `send_to_garage` would send: blocked otherwise, with a `[pitlane] return_to_garage: vehicle N not sent: <reason>` line.
- **`lift_restriction`** lifts one of the game mode's `optionRestrictions`. The online career modes carry `no_flying_lap` and `no_return_to_garage`: the first takes Flying Lap out of the garage's track options (`Game_GarageMonitorTyreSelectVM_ShowProgrammeConfirm` reads `flying_lap_allowed`), the second sets `return_to_garage_allowed` off. A restriction is a group in `g_Game_OptionsStore` (+0x360, looked up by the djb2 of its name) whose entries each restrict one option. Lifting runs the game's `Game_OptionBinding_Detach` on each entry the option still lists, and putting it back runs `Game_OptionRestriction_Register`: the same pair the game uses when it re-applies a network session's restrictions. Lifting is done for this game only, so it changes only this player's menus. ok once done, or when nothing was left to lift. late when the running mode applies neither restriction. The core puts a lifted restriction back when the session ends (`[pitlane] the session the restrictions were lifted in ended; putting the lifted restrictions back`), so an addon lifts it again at the next session start. Putting back skips a group the mode no longer applies.
- **`place`** on `session.garage.leave` (version 2): a before handler that lets a drive-out, a programme leave or a flying lap leave through can set where the car starts. `Place::flying_lap` runs a drive-out as the garage's flying lap leave (command `0x14fae5a9`: fade, exit request 1, `RollingStartMessage`). The game places the car at its rolling start zone at the lap model's speed and charges the fuel, tyre and power unit wear of the lap up to it (`Game_RollingStartSystem_PlaceVehicle` with charge set). `Place::pit_exit` does the same and moves the start just past the pit exit. The core's wrap of `Game_RollingStartSystem_PlaceVehicle` moves the player's rolling start record (start and end lap fractions, keeping the game's length) to the end of the track's `pitlane_exit_zone` markup zone, or of its `plr_pit_trgr` zone. The game then looks for a gap in traffic around that start and places the car. A track with neither zone keeps the game's flying lap start (`the track has no pit exit zone that reads`). The place applies to the player's car in practice and qualifying (not one-shot). A cockpit press is the cockpit's own car (the vehicle the game's exit request carries); away from the cockpit the player's car is the live session's, else the car the cockpit last pressed for in that session. A car whose pit lane record reads must be in its garage; one whose record does not read is placed. Elsewhere, or with the wrap off, the press runs as pressed with a `runs as pressed, not from ...` line. An armed pit exit start that the game has not used within 1800 frames, or by the session end, is dropped.
- **The rolling start wrap** is the core mixin set `rolling_start`, off with `SWOFTY_ROLLING_START=0`.
- **Builds:** `Game_OptionBinding_Detach`, `Game_OptionRestriction_Register` and `Game_RollingStartSystem_PlaceVehicle` export as experimental. On a build where `Game_RollingStartSystem_PlaceVehicle` does not resolve, `Place::pit_exit` runs as pressed. Their signatures match once each on Steam 1.0.145 too (`Game_RollingStartSystem_PlaceVehicle` 0x142f13110, `Game_OptionBinding_Detach` 0x142ac1ee0, `Game_OptionRestriction_Register` 0x142ac1520). On a build where they do not resolve the operations answer unavailable. Session operations version 4.

- **The garage index** is the one `Game_PitLane_AssignGarageIndices` writes when the pit lane is built: 2 x the team's garage slot plus the car's seat, or 2 x the slot + 1 - the seat on a track whose garage order runs the other way. The game puts a car in pit box garage / 2 (`Game_PitLane_PutVehicleInPitBox`), and the safety car in box 12. A car the game has not assigned (0x7fffffff) reads nothing.
- **Empty** when the live state is off (the experimental feature `telemetry`), on a build where its pit lane group is off, or on a game header that does not export `PitLaneVehicle.garage_index`. The fields are then 0 with `SWOFTY_LIVE_HAVE_GARAGE` clear.
- **The pit lane moments** are `session.pit` (a car's pit status changes) and `session.pit_stop` (a stop is counted) and `session.pit_stop.tyres` (the crew fitted the tyres) in [`swofty/systems/sessions.hpp`](/std/systems/sessions). A car's place now is `live::pit_status` and its stop count `live::pit_stops`.
- **Not yet:** the pit box pose and the distance to the box, which wait for the prototypes of `Game_PitLane_GetGaragePose_Thunk` and `Game_PitLane_GetDistanceToBox`.
- **Builds:** the garage offset is witnessed on the KB build and Steam 1.0.145 (`Game_PitLane_AssignGarageIndices`, 450 of 450 instructions equal). The read compiles in once the game header exports `PitLaneVehicle.garage_index`.
