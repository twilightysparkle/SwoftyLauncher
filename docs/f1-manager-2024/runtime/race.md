---
title: std.race
description: std.race is the live race in typed fields - the session, every car with its position, tyres, gaps and lap times, the drivers, the teams, and the player's two cars' telemetry. Swofty Std reads the game's data for it.
---

# std.race

`std.race` is the live race weekend in plain fields: the session, the cars, the drivers and the teams. Swofty Std reads them from the game. An addon never reads the game's data paths.

```js [ui/swofty/addons/yourname.gap-board/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function GapBoard(props) {
        const std = props.std;
        const h = std.h;
        const s = std.race.session;
        if (!s.inSession)
            return null;
        return h("div", { className: "gap-board" },
            h("div", { className: "gap-board-head" }, s.stageName + (s.totalLaps ? "  L" + s.lap + "/" + s.totalLaps : "")),
            std.race.cars.slice(0, 5).map((car) => h("div", { key: car.carId, className: "gap-board-row" },
                h("span", { className: "gap-board-team", style: { backgroundColor: car.team ? car.team.colour : undefined } }),
                h("span", null, car.position + " " + (car.driver ? car.driver.code : "")),
                h("span", null, car.tyre),
                h("span", null, car.interval === null ? "" : "+" + car.interval.toFixed(1)))),
            s.safetyCar ? h("div", { className: "gap-board-sc" }, "SAFETY CAR") : null);
    }

    exports.load = function (std) {
        std.css("main.css");
        std.ui.mount("weekend.left", GapBoard);
    };
});
```

<!-- TODO(docs): from the uicore lane's games/f1_manager_24/core/std/race.js (51356a712; carsFrom, follow and kept cars 6d8fbb878; raceTime, redFlag, cutoff, sprint, outLap, points and colourHex 6da78721c; translated names, label, acronym and the Key fields 3c7079140). Prove the example in game. -->

## The session

```js
std.race.session.stage          // the weekend's stage, a number
std.race.session.stageName      // "P1", "Q2", "Race", "SprintDayIntro", …
std.race.session.label          // the stage's name as the game shows it, from [WEEKEND_STAGE_<stage>]
std.race.session.acronym        // its short name, from [WEEKEND_STAGE_<stage>_ACRONYM]
std.race.session.kind           // "practice", "qualifying", "sprint-qualifying", "sprint", "race" or null
std.race.session.state          // "inactive", "active", "waiting-for-lights", "chequered", "finishing", "finished"
std.race.session.inWeekend      // in a race weekend at all
std.race.session.inSession      // in a practice, qualifying, sprint or race session
std.race.session.weekendType    // "normal", "sprint" or "rqf"
std.race.session.lap            // the session's lap
std.race.session.totalLaps      // the race distance, in laps
std.race.session.timeRemaining  // time left in a timed session
std.race.session.raceTime       // the session clock, in seconds
std.race.session.paused         // the race is paused
std.race.session.redFlag        // the session is stopped under a red flag
std.race.session.cutoff         // in qualifying and sprint qualifying, the last position that goes through; else null
std.race.session.sprint         // the session is sprint qualifying or the sprint
std.race.session.flag           // { type, name, sector }: the last flag notice
std.race.session.safetyCar      // the safety car is out
std.race.session.vsc            // the virtual safety car is on
std.race.session.fastestLap     // { driverId, carId, time, lap }, or null; kept after the session like the cars
std.race.session.focusedCar     // the car the camera follows
std.race.session.trackId        // the TrackID, 1 to 26
std.race.session.trackName, raceName, country
std.race.session.trackTemp, airTemp, wetness
std.race.session.playerTeamId
```

`std.race.session` is a copy, read every 250 ms. A field the game doesn't have yet is `null`.

Names and text come as the game shows them, in the player's language, [`string`](/f1-manager-2024/registries/string) records included. The game's own value, a localisation expression such as `[TRACK_NAME_2]` or `[STRING_LITERAL:Value=|LEC|]`, is on the field of the same name ending in `Key`: `labelKey`, `acronymKey`, `trackNameKey`, `raceNameKey`, `countryKey`.

Stage names: `WeekendIntro`, `P1`, `P2`, `SaturdayIntro`, `P3`, `Q1`, `Q2`, `Q3`, `SundayIntro`, `Race`, `PostRace`, `Exit`, `Sprint`, `SprintDayIntro`, `SQ1`, `SQ2`, `SQ3`, `SprintShootoutsIntro`.

Flag names: `none`, `session-start`, `session-end`, `chequered`, `red`, `red-ended`, `yellow`, `yellow-ended`, `safety-car`, `safety-car-ending`, `safety-car-ended`, `vsc`, `vsc-ending`, `vsc-ended`. A flag is a notice: `yellow` is followed by `yellow-ended`, `safety-car` by `safety-car-ended`. `safetyCar` and `vsc` say what is out now.

## The cars

```js
std.race.cars                   // every car, in position order
std.race.car(carId)             // one car, or null
std.race.carOfDriver(driverId)
std.race.leader()               // the car in first place
std.race.drivers                // the drivers of the cars, and std.race.teams their teams
std.race.carsFrom               // { stage, name, kind } of the session the cars are from, or null
std.race.follow(carId)          // points the race camera at the car; true when sent
```

After a session ends, through the chequered flag, the results and the screens after the race, the cars stay as they finished. They clear when the next session starts or the weekend ends. `follow` does what a click on the car in the timing tower does.

```js
{
    carId, driverId, teamId,
    driver,                     // the driver: see below
    team,                       // the team: see below
    position, startPosition,
    lap, lapsBehind,
    gap,                        // behind the leader
    interval,                   // behind the car ahead, on the same lap; else null
    lastLap, bestLap,           // lap times; null before the first
    sectors,                    // [s1, s2, s3] of this lap
    sectorStates,               // "open", "done", "session-best", "personal-best", "pit-out", "pit-in", …
    tyre,                       // "soft", "medium", "hard", "inter" or "wet"
    tyreAge,                    // laps on this set, counted from the race start or the car's last stop; null when unknown
    tyreWear, stops, penalty,
    inPit, inGarage,
    outLap,                     // on an out lap from the pits
    finished,
    points,                     // in the race and the sprint, the points this result gives; else null
    raceTime,                   // in the race and the sprint, the total race time once the car has finished; else null
    status,                     // "running", "finished", "lapped" or "dnf"
    isPlayer,
}
```

## Drivers and teams

```js
std.race.driver(driverId)       // { id, firstName, lastName, fullName, code, number, teamId, staffId,
                                //   firstNameKey, lastNameKey, fullNameKey, codeKey }
std.race.team(teamId)           // { id, name, nameKey, colour, colourHex, className, formula, driverIds, logo, logoSmall, logoLarge }
```

- The names are translated, as in the session. The `Key` fields hold the game's own values.
- `colour` is the team's colour as a CSS value, such as `var(--team3)`, `colourHex` the same colour as `#RRGGBB`, and `className` the game's class for it, `team3`.
- `logo`, `logoSmall` and `logoLarge` are the team's [image keys](/f1-manager-2024/catalogues/images) `team.<id>.logo`, `logo-small` and `logo-large`, as replaced by any [`image`](/f1-manager-2024/registries/image) record, or `null` for the game's own.

## The player's cars

```js
std.race.player                 // the player's two cars
{
    index, position, lap,
    speed, gear, rpm, drs,
    ersMode, ersCharge, ersDeploy, battery,
    fuel, fuelLaps,
    distanceToPit, finalLap,
}
```

The game has telemetry for the player's two cars only.
