---
title: Race control
description: React to flags, the safety car, the red flag, sectors, retirements, penalties, DRS, the start lights and the fastest lap with the race control events of swofty/systems/race_control.hpp.
---

# Race control

The race control library fires an event when the session's flag, the safety car, the red flag, a car's sector or a car's result status changes. The core reads them from the [live state](./live) once per frame, so an addon reacts to a yellow in sector 2, a virtual safety car or a retirement without reading memory or UDP itself.

```cpp [native/src/race_board.cpp]
#include <swofty/events.hpp>
#include <swofty/mixin.hpp>
#include <swofty/systems/race_control.hpp>

namespace rc = swofty::race_control;
namespace ev = swofty::events;

SWOFTY_ON_LOAD
{
    ev::on<rc::events::Flag>().after([](const rc::events::Flag &e, const ev::Context &) {
        if (e.flag == rc::Flag::yellow)
            swofty::log("[race-board] yellow in sectors 0x%x on lap %d", e.yellow_sectors, e.lap);
        else
            swofty::log("[race-board] %s flag (was %s)", rc::name(e.flag), rc::name(e.previous));
    });

    ev::on<rc::events::SafetyCar>().after([](const rc::events::SafetyCar &e, const ev::Context &) {
        if (e.deployment == rc::Deployment::virtual_safety_car)
            swofty::log("[race-board] VSC deployed on lap %d", e.lap);
        else if (e.deployment == rc::Deployment::none)
            swofty::log("[race-board] %s in", rc::name(e.previous));
    });

    ev::on<rc::events::RedFlag>().after([](const rc::events::RedFlag &e, const ev::Context &) {
        swofty::log("[race-board] red flag %s", rc::name(e.state));
    });

    ev::on<rc::events::CarStatus>().after([](const rc::events::CarStatus &e, const ev::Context &) {
        if (e.status == rc::Status::retired || e.status == rc::Status::did_not_finish)
            swofty::log("[race-board] vehicle %u out on lap %d", e.car, e.lap);
    });

    ev::on<rc::events::Sector>().after([](const rc::events::Sector &e, const ev::Context &) {
        if (e.sector == 1)
            swofty::log("[race-board] vehicle %u starts lap %d", e.car, e.lap);
    });
}

SWOFTY_ADDON()
```

```json [swofty.json]
{
  "schema_version": 1,
  "id": "author.race-board",
  "name": "Race Board",
  "version": "1.0.0",
  "author": "Your name",
  "kind": ["native"],
  "compat": { "game": "f1_25" },
  "requires": [{ "id": "swofty.core", "version": ">=0.1.0" }],
  "experimental_features": ["telemetry"],
  "operations": { "native": [{ "dll": "native/race_board.dll" }] }
}
```

`swofty/loader.log` during a race with a virtual safety car:

```text
[race-control] reading the live state: flag yes (marshal zones yes, red flag yes, classification yes), safety car yes, red flag yes, car status yes, sectors yes
[race-control] flag yellow, yellow sectors 0x2 (was green, 0x0), lap 14
[race-board] yellow in sectors 0x2 on lap 14
[race-control] safety car virtual safety car (was none), lap 14
[race-board] VSC deployed on lap 14
[race-control] vehicle 7 retired (was running), lap 14
[race-board] vehicle 7 out on lap 14
[race-control] safety car none (was virtual safety car), lap 16
[race-board] virtual safety car in
[race-control] flag green, yellow sectors 0x0 (was yellow, 0x2), lap 16
[race-board] green flag (was yellow)
```

- **Header:** `swofty/systems/race_control.hpp`, namespace `swofty::race_control`
- **Events:** `session.flag`, `session.safety_car.deploy`, `session.red_flag`, `session.sector` (hot), `session.car.status`, and the [race control messages](#race-control-messages) `session.penalty`, `session.penalty.served`, `session.drs`, `session.start_lights`, `session.safety_car.phase`, `session.fastest_lap`, `session.classification` and `session.start_reaction`; all notify, through the hooks table (`SwoftyApi` version 9, `events.hpp`)
- **Feature:** `events` (stable) and `telemetry` (experimental, the live state)
- **Thread:** the flow thread, once per frame after the live state's tick
- **Changes nothing in the game:** it reads the live state and fires events

## How a moment fires

Each frame the core compares the live snapshot with the one before and fires one event per change, in this order: red flag, safety car, flag, then for each car by vehicle id its result status and its sector.

- **The first read of a session fires nothing.** It sets the starting state, so a race that starts under green fires no green flag, and an addon that wants the state at the start reads `race_control::now()`.
- **A session starts again** when the live snapshot is not valid (no session), or the session type, the car set (`SwoftyLiveSession::generation`), the game mode or the track changes. Its first read fires nothing.
- **A value the live state cannot read is forgotten.** A frame with its `have` bit clear fires nothing, and the next frame that reads it sets the state again without an event. A build where a live group is off gives no event for what that group reads (see [Live state: groups and builds](./live)).

```cpp
// The state now, without waiting for an event: empty while no session is live or the live state is off.
if (auto st = rc::now()) {
    swofty::log("[race-board] %s, yellow 0x%x, %s, red flag %s, leader on lap %d", rc::name(st->flag), st->yellow_sectors,
                rc::name(st->safety_car), rc::name(st->red_flag), st->lap);
}

// The same reads on one live snapshot or car you already have.
if (auto s = swofty::live::session()) {
    rc::State st = rc::read(*s);                  // lap stays 0: pass the leader's lap as the second argument
}
if (auto car = swofty::live::car(7)) {
    std::optional<rc::Status> status = rc::status(*car); // empty without the classification bit
    std::optional<uint8_t> sector = rc::sector(*car);    // 1-based; empty without the sector bit
}
```

## The flag

```cpp
enum class Flag : uint8_t {
    unknown = SWOFTY_FLAG_NONE, // none of the marshal zones, red flag or classification is read
    green = SWOFTY_FLAG_GREEN,
    yellow = SWOFTY_FLAG_YELLOW, // a sector has a yellow zone
    red = SWOFTY_FLAG_RED,
    chequered = 5,               // the leader has finished
};

struct Flag {                   // race_control::events::Flag, "session.flag", version 1
    uint32_t size, payload_version;
    race_control::Flag flag;
    race_control::Flag previous;
    uint8_t yellow_sectors;          // bit i: sector i + 1 has a yellow zone
    uint8_t previous_yellow_sectors;
    int32_t lap;                     // the leader's lap, 0 while it is not read
};
```

The flag is red while the red flag is out, chequered once the leader has finished, yellow while any sector has a yellow zone and green otherwise. The event fires when the flag or the set of yellow sectors changes, so a second yellow sector fires yellow to yellow with both sets. A yellow after the chequered flag keeps the flag chequered and fires the new set. Blue flags are per car and not part of it.

Addons made for 1.5 that subscribe to `flag` (`SWOFTY_EVENT_FLAG`) get the same moment: `e->a` is the flag (the numbers above) and `e->b` the yellow sectors, with no `data`.

```cpp
static void on_flag(const SwoftyEvent *e, void *)
{
    if (e->a == SWOFTY_FLAG_YELLOW)
        swofty::log("[old-addon] yellow in sectors 0x%llx", (unsigned long long)e->b);
}
swofty::events::subscribe(SWOFTY_EVENT_FLAG, on_flag);
```

## The safety car and the red flag

```cpp
using Deployment = live::SafetyCar; // none, safety_car, virtual_safety_car, formation, unknown

struct SafetyCar {              // race_control::events::SafetyCar, "session.safety_car.deploy", version 1
    uint32_t size, payload_version;
    Deployment deployment;      // none: the safety car is in
    Deployment previous;
    int32_t lap;
};

enum class RedFlag : uint8_t { none = 0, deployed = 1, suspended = 2, unknown = 0xff };

struct RedFlag {                // race_control::events::RedFlag, "session.red_flag", version 1
    uint32_t size, payload_version;
    race_control::RedFlag state; // none: withdrawn
    race_control::RedFlag previous;
    int32_t lap;
};
```

`session.safety_car.deploy` fires when the safety car is deployed, when the virtual safety car becomes the safety car (or back), and when it comes in. The game never sets `formation`. Under a red flag the live state reads the safety car as none, so a red flag shown during a safety car fires the red flag, then the safety car in, then the flag red.

## Sectors and result status

```cpp
struct Sector {                 // race_control::events::Sector, "session.sector", version 1 (hot)
    uint32_t size, payload_version;
    uint32_t car;               // vehicle id
    uint8_t sector;             // 1-based
    uint8_t previous;
    int32_t lap;                // the car's lap
};

enum class Status : uint8_t { invalid, inactive, running, finished, did_not_finish, disqualified, not_classified, retired };

struct CarStatus {              // race_control::events::CarStatus, "session.car.status", version 1
    uint32_t size, payload_version;
    uint32_t car;
    Status status;
    Status previous;
    int32_t lap;
};
```

`session.sector` fires up to once per car per sector, so it is hot: the core logs only its first fire of a session. Crossing the line fires sector 1 with the new lap. A sector the live state reads as 0 fires nothing. `session.car.status` fires for each car whose result status changes: the leader finishing, a retirement, a disqualification, a car not classified at the end. Each status change is in `swofty/loader.log`.

## Race control messages

```cpp
ev::on<rc::events::Penalty>().after([](const rc::events::Penalty &e, const ev::Context &) {
    swofty::log("[race-board] vehicle %u: %s for %s, %u s, lap %d", e.car, rc::penalty_name(e.penalty_type),
                rc::infringement_name(e.infringement), e.seconds, e.lap);
});
ev::on<rc::events::Drs>().after([](const rc::events::Drs &e, const ev::Context &) {
    swofty::log("[race-board] DRS %s", e.enabled ? "enabled" : "disabled");
});
ev::on<rc::events::StartLights>().after([](const rc::events::StartLights &e, const ev::Context &) {
    if (e.out)
        swofty::log("[race-board] lights out");
});
ev::on<rc::events::SafetyCarPhase>().after([](const rc::events::SafetyCarPhase &e, const ev::Context &) {
    if (e.phase == SWOFTY_LIVE_SC_RETURNING)
        swofty::log("[race-board] %s in this lap", rc::name(e.deployment));
});
ev::on<rc::events::FastestLap>().after([](const rc::events::FastestLap &e, const ev::Context &) {
    swofty::log("[race-board] fastest lap: vehicle %u, %u ms", e.car, e.lap_ms);
});
```

```c
struct Penalty {                // "session.penalty", version 1: race control issues a penalty or a warning
    uint32_t size, payload_version;
    uint32_t car;               // vehicle id
    uint32_t other_car;         // vehicle id, SWOFTY_LIVE_NO_CAR (0xff) when none
    uint8_t penalty_type;       // 0-17, the game's: rc::penalty_name
    uint8_t infringement;       // 0-54, the game's: rc::infringement_name
    uint8_t seconds;            // time added
    uint8_t places_gained;
    int32_t lap;                // the lap it was given on
};
struct PenaltyServed {          // "session.penalty.served", version 1
    uint32_t size, payload_version;
    uint32_t car;
    Served kind;                // drive_through 1, stop_go 2
    uint8_t pad[3];
    float stop_s;               // time stationary in a stop and go (format 2025), else 0
    int32_t lap;                // the leader's lap
};
struct Drs {                    // "session.drs", version 1
    uint32_t size, payload_version;
    uint8_t enabled;            // 1 enabled, 0 disabled
    uint8_t reason;             // disabled: 0 wet, 1 safety car, 2 red flag, 3 minimum lap not reached, 0xff none
    uint8_t pad[2];
    int32_t lap;
};
struct StartLights {            // "session.start_lights", version 1
    uint32_t size, payload_version;
    uint8_t lights;             // 1 to 5, 0 at lights out
    uint8_t out;                // 1 at lights out
    uint8_t pad[2];
    int32_t lap;
};
struct SafetyCarPhase {         // "session.safety_car.phase", version 1
    uint32_t size, payload_version;
    Deployment deployment;      // the safety car the live state reads at the change
    uint8_t phase;              // SWOFTY_LIVE_SC_DEPLOYED 0, _RETURNING 1 (in this lap), _RETURNED 2, _RESUME 3
    uint8_t previous;           // 0xff for the session's first phase
    uint8_t pad;
    int32_t lap;
};
struct ClassifiedCar {
    uint32_t car;               // vehicle id
    uint8_t position, laps, grid, points;
    uint8_t pit_stops, status;  // status: the Status numbers
    uint8_t reason;             // the game's result reason (formats 2025 and 2026), else 0
    uint8_t penalties_s;
    uint32_t best_lap_ms;
    uint32_t race_ms;           // race time without penalties
};
struct Classification {         // "session.classification", version 1: the final classification
    uint32_t size, payload_version;
    uint32_t cars;
    ClassifiedCar entries[24];  // `cars` of them, by vehicle id
};
struct StartReaction {          // "session.start_reaction", version 1: a car moves off after lights out
    uint32_t size, payload_version;
    uint32_t car;               // vehicle id
    uint32_t reaction_ms;       // lights out to its move-off
    uint8_t jumped;             // 1 when it read over 0.5 m/s while the lights were lit
    uint8_t pad[3];
};
struct FastestLap {             // "session.fastest_lap", version 1
    uint32_t size, payload_version;
    uint32_t car;               // vehicle id
    uint32_t lap_ms;
    uint32_t previous_car;      // SWOFTY_LIVE_NO_CAR for the session's first
    uint32_t previous_ms;
    int32_t lap;                // the holder's lap
};
```

The messages come from the game's UDP Event packet (see [Live state: from the game's UDP packets](./live#from-the-game-s-udp-packets)), so they need its UDP telemetry output on, on Steam and EA alike:

| Event | UDP event codes | Fires |
|---|---|---|
| `session.penalty` | `PENA` | for each penalty, warning or lap invalidation race control issues, in the order the game sends them |
| `session.penalty.served` | `DTSV`, `SGSV` | when a car serves a drive through or a stop and go |
| `session.drs` | `DRSE`, `DRSD` | when the session's DRS state changes |
| `session.start_lights` | `STLG`, `LGOT` | each light, then lights out |
| `session.safety_car.phase` | `SCAR` | deployed, in this lap, returned, resume race |
| `session.fastest_lap` | `FTLP`, or memory's best laps (Steam) | when the session's fastest lap changes holder or time |
| `session.classification` | Final Classification (8), every format | once when the game sends the final classification, also after the live session has ended |
| `session.start_reaction` | the start lights above and each car's speed (`SWOFTY_LIVE_HAVE_SPEED`) | once per car and start, on its second speed reading over 0.5 m/s in the ten seconds after lights out |

`session.penalty`, `session.penalty.served` and `session.classification` fire as the game sends them. `session.start_reaction` takes lights out from the frame that reads it and each car's move-off from its speed: the live state reads the other cars' speed about every 100 ms, so the move-off is extrapolated back from the car's first two readings over 0.5 m/s at constant acceleration and clamped between lights out and the first reading (a reading that does not change for 500 ms counts as the move-off). A car that read over 0.5 m/s while the lights were lit has `jumped` set and a `reaction_ms` near 0 (the game's own jump start penalty is a `session.penalty`), and a new start sequence in the same session (a restart) times again. The other four follow the snapshot rules above, except that a value race control has not sent yet counts as a value: the first light, the first DRS message, the first safety car phase and the first fastest lap of a session fire once the session's first read is done. The chequered flag is `session.flag` with `Flag::chequered`, and retirements are `session.car.status` and `telemetry.retirement` (with the game's reason as `b`).

```text
[race-control] start lights 3, lap 0
[race-control] lights out, lap 0
[race-control] vehicle 5 moved off 234 ms after lights out
[race-control] drs enabled, reason 255, lap 3
[race-control] vehicle 4 time penalty for corner cutting gained time (other vehicle 255, 5 s, lap 6, places gained 0)
[race-control] fastest lap vehicle 2 91234 ms (was vehicle 255 0 ms), lap 7
```

## Show and withdraw the red flag

```cpp
namespace rc = swofty::race_control;

if (rc::red_flag_frequency().value_or(rc::Frequency::standard) != rc::Frequency::off && !rc::red_flag_held())
    rc::show_red_flag();          // practice or qualifying: the game's red flag, without the race suspension
// later
rc::withdraw_red_flag();
```

```cpp
namespace swofty::race_control {
enum class Frequency : uint8_t { off, reduced, standard, increased };
using Result = sessions::Result;              // ok, late, unavailable, invalid, blocked

Result show_red_flag();                       // blocked in a race session or while a red flag is out
Result withdraw_red_flag();                   // late when this library shows none
bool red_flag_held();
std::optional<Frequency> red_flag_frequency(); // the weekend's Red Flags option
}
```

- **Show** sets the session's `RedFlagSystem` to state 1 with its countdown held at 1e9 s, then posts the game's `RedFlagStatusChangedMessage {1}` and `RedFlagWaved {0}` on its message bus (`Ne_Post_BusMessage`). The marshal zones turn red, the live state and `session.red_flag` read deployed, and the game's own listeners (the HUD split box, the timing boards, the engineer's `RedFlag_Deploy` line) get the messages. The core keeps the countdown held every frame, so the state never reaches 2, the race suspension. It does not use `Sess_RedFlagSystem_Deploy`, which hands every car to the safety car controller.
- **The HUD:** with the marshal zones at red, the game's flag HUD shows its zone yellow message (`flags_yellow*`, CAUTION / SECTOR n). In a race, RED FLAG in the top-left panel is the UI message `flags_red`, which the engineer's safety car handler opens after `red_flag_deployed`. Show opens `flags_red` through the core's UI message system (`Game_UiMessage_DisplayMessage`), and while the flag is held the core refuses every `flags_yellow*` message the game constructs. The core keeps a registered copy (`Ne_ListenerHandle_Assign`) of each `flags_yellow*` message the game builds, so a yellow already open at show is closed then. `SWOFTY_RED_FLAG_YELLOW_HOLD=0` lets the yellow messages through. `swofty/loader.log` has `[race-control] red flag hud: flags_red open|not built, red_flag_deployed open|not built|off, open yellow messages closed: n`. Both are "not built" with the popup feature off or on a build where the message system does not resolve.
- **The banner:** `red_flag_deployed` (the top-centre banner, `hud_messages.uimsg`) is defined with an empty, unlocalised `message` and a `msg_duration` of 5 s, and the race opens it with that plain id and no attributes. Built from the core it shows only its flag and FIA icons, so the core leaves it out unless `SWOFTY_RED_FLAG_BANNER=1`.
- **Held messages:** the core builds each HUD message it keeps into a fixed handle, which the game registers on the message (`+0x90`). When the game destroys a message (the garage screen, the message's own duration, the session end) it zeroes every registered handle, so a held message counts as live only while its handle is set and the message still lists it. While the flag is out and the game has removed `flags_red`, the core opens it again once the player is out of the garage, at most once every 60 frames: `[race-control] the game removed flags_red (the HUD changed)` and `[race-control] flags_red opened again while the red flag is out`, each once per flag.
- **Withdraw** closes and releases the HUD messages that are still live (`Game_UiMessage_Close_Thunk`, `Ui_Message_ReleaseHandle`) and forgets the rest, then calls the system's own reset (vtable slot 11, `Sess_RedFlagSystem_Reset`): state 0, countdown 0, `RedFlagStatusChangedMessage {0}`. The zones and the cars' flags read red until their next update, so the yellow hold ends 10 frames after the reset. The same runs when the game resets the flag itself; at the session end the hold ends at once. `swofty/loader.log` has `[race-control] red flag hud closed: flags_red closed|already gone, red_flag_deployed closed|already gone|off`. A second withdraw answers late and touches nothing.
- **Race sessions** (types 15 to 17) are refused: the game owns that red flag.
- **The session end** forgets a held red flag; the next session's system starts at state 0.
- **The option** is `red_flag_frequency` in the game's options store, the Red Flags rule of the weekend.
- **Thread:** a call from the flow thread applies at once; from any other thread it is queued and applies on the next frame. Session operations version 3; a core without it answers unavailable, and so does a build where `vt_Sess_RedFlagStatusChangedMessage`, `vt_Sess_RedFlagWavedMessage` or `vt_Sess_RedFlagSystem` is not exported.

## Scope and selectors

The events carry the session's context like every other event: `in()` and `when()` narrow a handler to a box, a track or a career mode.

```cpp
ev::on<rc::events::SafetyCar>()
    .in(ev::track("game/spa"))
    .after([](const rc::events::SafetyCar &e, const ev::Context &) {
        swofty::log("[race-board] Spa safety car: %s", rc::name(e.deployment));
    });
```

## Testing with the fake live state

`race_control::now()`, `read()`, `status()` and `sector()` read through `swofty/live.hpp`, so the fake live state answers them on the host:

```cpp
#include <swofty/fake_live.hpp>
#include <swofty/systems/race_control.hpp>
#include <cassert>

int main()
{
    swofty::fake::Live fake;
    fake.session().have |= SWOFTY_LIVE_SHAVE_YELLOW | SWOFTY_LIVE_SHAVE_SAFETY_CAR;
    fake.session().yellow_sectors = 0x4;
    fake.session().safety_car = 2;
    SwoftyLiveCar &lead = fake.add_car(5, 1);
    lead.have |= SWOFTY_LIVE_HAVE_PROGRESS;
    lead.lap = 12;
    fake.set_order({5});
    fake.install();

    auto st = swofty::race_control::now();
    assert(st && st->flag == swofty::race_control::Flag::yellow && st->lap == 12);
    assert(st->safety_car == swofty::race_control::Deployment::virtual_safety_car);
}
```

## Builds

The library reads the live state's flags group (marshal zones, red flag, sector ends), timing (the safety car), classification (result status, the chequered flag) and progress (each car's sector and lap). On Steam 1.0.145 (build 26566308) and on EA every one of them is on; EA's live state turns off only the driver names and the rendered badges. A group that is off leaves the events that need it silent, and the `[race-control] reading the live state:` line at the first read of a session says which.

The five points are live only while the live state is on: with the `telemetry` feature off, or on a build without proven live layouts, `swofty::hooks::live<rc::events::Flag>()` is false and no race control event or 1.x `flag` fires.

```cpp
#include <swofty/hooks.hpp>

if (!swofty::hooks::live<rc::events::SafetyCar>())
    swofty::log("[race-board] no race control here: turn on telemetry, or read the UDP feed yourself");
```
