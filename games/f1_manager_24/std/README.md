# Swofty Std for F1 Manager 2024

Swofty Std is the standard library F1 Manager 2024 addons are written against. An addon declares **records**
(data) in **registries**, and the launcher and the game apply them; an addon that draws UI or reacts to the race also
has an entry module that gets a `std` object. Addons never write CSS selectors against the game's UI and never read
the game's DataStore paths: the std lib names the stock elements, images and data for them.

Version **1.2.0**. Manifests ask for it with `"compat": { "game": "f1_manager_24", "std": "^1" }`, or `"^1.1"` for
the native capabilities (below). Later 1.x versions only add registries, fields, element ids and API members.

## An addon

```
swofty.json                              the manifest
registry/*.json                          record files (any names)
ui/swofty/addons/<id>/main.js            the entry module (only for an addon with UI or race logic)
ui/swofty/addons/<id>/...                its CSS, images, fonts
paks/                                    extra paks (optional)
```

A record file:

```json
{
  "records": [
    { "registry": "string", "key": "TRACK_NAME_16", "data": { "en": "Sepang", "de": "Sepang" } },
    { "registry": "image", "key": "track.16.minimap.medium", "data": { "file": "img/sepang.svg" } },
    { "registry": "ui.element", "key": "race.lap_counter", "data": { "mode": "replace", "component": "LapCounter" } },
    { "registry": "menu.page", "key": "hello", "data": { "title": "Hello", "component": "HelloPage" } },
    { "registry": "menu.entry", "key": "hello", "data": { "label": "Hello", "opens": "hello" } },
    { "registry": "option", "key": "big_tower", "data": { "type": "toggle", "label": "Big tower", "default": false } },
    { "registry": "ui.element", "key": "race.timing_tower",
      "data": { "mode": "replace", "component": "BigTower", "when": { "option": "big_tower", "is": true } } }
  ]
}
```

* A record's id is `<addon id>/<key>`. Files in `data` are relative to the addon's `ui/swofty/addons/<id>/` folder.
* `component` names an export of the entry module.
* Registries with one target per key (one `ui.element` replace or overlay per element, one `track` per slot) resolve a clash
  by the player's pick in the launcher, else the higher `priority` (record field, default 0), else the later addon
  in load order. Every clash is shown in the launcher. Any number of addons can hide the same element.
* A record for a registry the launcher doesn't know is a warning, not an error.
* Each registry's `data` has a JSON schema in [`schemas/`](schemas). The build leaves an invalid record out with a
  warning naming the file and the field.

## Runtime registries

These are applied in the game by the runtime half of the std lib (the launcher's build registries `track`, `db`
and loading art are documented with the build).

| Registry | Key | `data` | What it does |
|---|---|---|---|
| `string` | a localisation key (`TRACK_NAME_16`, `SWOFTY_MENU`, ...) | `{ "en": "...", "<culture>": "..." }`, `en` required | Replaces the game's text for that key in every view, also where the game nests it in another key (`[RACE_NAME_YEAR:Race=[RACE_NAME_16]:...]`). Texts are keyed by Unreal culture name (below); the player's culture is used, then its parent (`es-MX` -> `es`), then `en` |
| `image` | an image key (below) | `{ "file": "img/x.png" }` (PNG, SVG, JPG or WebP), or `{ "game": "TeamLogos/Standard/Ferrari" }` for an image the game already loads | Replaces a game image |
| `font` | a font family | `{ "file", "weight", "style" }` or `{ "files": [ ... ] }` | Registers the family for the addon's CSS |
| `ui.element` | a stock element id (below) | `{ "mode": "replace" \| "overlay", "component", "props", "live" }` or `{ "mode": "hide" }` | `replace` draws the addon's component in place of a stock element when the game draws it, `overlay` hides the stock element and keeps the component drawn in that element's area (below) for the whole view, also when the game wouldn't show the element, `hide` hides it |
| `menu.page` | a page key | `{ "title", "component", "order" }` | A page in the SWOFTY menu |
| `menu.entry` | an entry key | `{ "label", "opens", "icon" }` | A button on the game's main menu, after the SWOFTY button; `opens` is a page key of the addon, a full `<addon id>/<page key>`, or `"swofty"` |
| `option` | an option key | `{ "type", "label", "description", "default", "values", "min", "max", "step", "hidden" }` | An addon option the player sets in the launcher or in the SWOFTY menu (below); `std.option(key)` reads it. `type` is `toggle`, `choice`, `slider` or `text` (a free string, read-only in the menu). `options` in `swofty.json` stay valid and mean the same |
| `track` | a track key | `{ "slot", "name", "country", ... }` | Built by the launcher (the track lane's docs). In the game the std lib lists it in the SWOFTY menu, and a track is added to Create a Season's track picker under its own id. Without `art.flag` the slot shows the stock flag of its `country`, else of its `base` track; without `art.thumbnail` or `art.header` it shows the `base` track's photos, unless it has `levels` |

A label that is a whole localisation token (`"[MY_KEY]"`) is translated; any other label is shown as written.

### Conditions

Every runtime record (`string`, `image`, `font`, `ui.element`, `menu.page`, `menu.entry`) can carry a condition on
one of the addon's options in its `data`:

```json
"when": { "option": "big_tower", "is": true }
"when": { "option": "style", "not": "classic" }
```

The record applies only while the condition holds, and follows the option live: when the player changes it in the
SWOFTY menu, the record comes and goes at once. A switched-off `ui.element` gives the game's own element back, and a
switched-off `string`, `image` or `font` gives the game's text, picture or font back. A `when` written on the record
itself, next to `key`, is moved into `data` by the build.

### Options

An option has one value per player, read with `std.option(key)` and `std.options`:

* **In the launcher**, the player sets it on the addon's page. That change applies at the next start of the game,
  because Play builds the values into the pak.
* **In the game**, the SWOFTY page's Addons tab lists each addon's options under its name (not the `hidden` ones),
  with the game's own Settings controls: a toggle is a check box, a choice a stepper and a slider a slider. They work
  as in the game's Settings: click, or with a controller up/down to select and left/right or A to change; the focused
  option's description shows under the list. That change applies **live**:
  `std.option` returns the new value at once, the `option` event fires, and every record with a `when` on it follows
  at once. When the game was started from Swofty Launcher's Play, the change also goes to the launcher, which saves
  it as the addon's option, and the main menu, team management and the race weekend each pick it up within a second
  with the same `option` event. Without the launcher's bridge, a change applies only in the screen where it was made
  and lasts until the game closes; the Addons tab then says so under the options.

`std.setOption(key, value)` makes the same live change from the addon's own code, such as its menu page.

### Stock elements

| Id | Screen | What it is |
|---|---|---|
| `race.timing_tower` | race weekend | The live standings tower, with the lap counter at its top |
| `race.lap_counter` | race weekend | LAP n / N above the timing tower in the race and the sprint, with the flag strip under it |
| `race.session_timer` | race weekend | The time left above the timing tower in practice and qualifying (the same stock element as `race.lap_counter`, which it is in the race) |
| `race.flag_banner` | race weekend | The safety car, virtual safety car and red flag pop-ups; `std.race.session.flag` says which flag it is |
| `race.safety_car_banner` | race weekend | The safety car and virtual safety car pop-up alone (wins over `race.flag_banner`) |
| `race.red_flag_banner` | race weekend | The red flag pop-up alone (wins over `race.flag_banner`) |
| `race.drs_banner` | race weekend | The DRS enabled / disabled pop-up |
| `race.track_banner` | race weekend | The track conditions pop-up |
| `race.fastest_lap` | race weekend | The fastest lap pop-up, which the game shows only when one of the player's drivers sets the session's fastest lap; for every new fastest lap use `overlay` and the `fastest-lap` event |
| `race.penalty_banner` | race weekend | The penalty pop-up |
| `race.chequered_banner` | race weekend | The chequered flag pop-up |
| `race.winner_banner` | race weekend | The pop-up for the winner as the session ends |
| `race.last_lap_banner` | race weekend | The last lap pop-up |
| `race.start_banner` | race weekend | The lights-out pop-up |
| `race.pit_card` | race weekend | The pit stop time card in the left column |
| `race.team_radio` | race weekend | The team radio message box (also on the strategy screens); dilemma choices stay with the game's own panel |
| `race.results` | race weekend | The results table after practice, qualifying, sprint and race, and in the session overview |
| `race.starting_grid` | race weekend | The starting grid table in the session overview |
| `race.intro_banner` | race weekend | The round and circuit banner in the weekend cinematics |
| `race.weather` | race weekend | Time of day, air temperature and weather in the race view panel |
| `race.track_conditions` | race weekend | Track temperature, water, rubber and grip in the race view panel |
| `race.minimap` | race weekend | The live track map in the race view panel |
| `race.sim_speed` | race weekend | The pause / speed indicator shown when the sim speed changes |
| `menu.news` | main menu | The news / DLC carousel on the right of the main menu |

A replacing or overlaying component gets these props:

| Prop | What it is |
|---|---|
| `std` | The addon's `std` object |
| `data` | The record's `props` (`{}` when there are none) |
| `element` | The element id |
| `stock` | The props the game passed to its own element (unsupported: they change between game versions); `null` for an overlay |
| `tick` | A number that goes up at every redraw |

With `live` (the default) the component redraws four times a second, so it can read `std.race` in `render`. A
replacing component that throws is logged and the game's own element is drawn instead.

An overlay is drawn in the area of the element's place: `race.timing_tower`, `race.pit_card` in `weekend.left`;
`race.lap_counter`, `race.session_timer` in `weekend.top-left`; the pop-ups (`*_banner`, `race.fastest_lap`,
`race.sim_speed`) in `weekend.top`; `race.team_radio` in `weekend.bottom`; `race.results`, `race.starting_grid` in
`weekend.center`; `race.weather`, `race.track_conditions`, `race.minimap` in `weekend.right`; `menu.news` in
`menu.right`. `std.game.elements()` lists every id with its place.

### String languages

A `string` record keys its texts by Unreal culture name, the names of the game's `Localization/Volta/<culture>`
folders: `en`, `de`, `es`, `es-MX`, `fr`, `it`, `ja`, `nl`, `pl`, `pt`, `ru`, `tr`, `zh-Hans` and `zh-Hant` have
game text, and `ko`, `fi`, `sv`, `nb`, `da`, `th`, `hu` and `cs` are the game's other menu languages. The std lib
reads the player's language from the game (`System.getLanguage()`, which tells Simplified from Traditional Chinese;
the game's own short codes, `cz` for Czech and `zh` for both Chinese, are not used) and looks for that culture, then
its parent (`es-MX` -> `es`), then `en`. The game reports Latin American Spanish as Spanish, so `es-MX` is picked
when the game's locale is a Latin American country (the game's locale list has Mexico, Argentina, Chile and
Colombia; any other Spanish-speaking Latin American country is matched too if the game ever reports one).

### Image keys

`<id>` is the game's track id (16 is the Sochi slot, 8 the Paul Ricard slot) or team id.

| Key | What it is |
|---|---|
| `track.<id>.minimap.<variant>` | The track map; `<variant>` is `small-light`, `small-dark`, `medium`, `large`, `large-dark`, `minimap`, `sectors`, `speed` or `background` |
| `track.<id>.banner` | The track banner texture |
| `track.<id>.background` | The large track background texture |
| `track.<id>.flag` | The country flag |
| `track.<id>.scenario`, `track.<id>.scenario-deluxe` | The scenario mode artwork |
| `team.<id>.logo-small`, `team.<id>.logo`, `team.<id>.logo-large` | The team logo at its three sizes |
| `staff.<StaffID>.face`, `staff.<StaffID>.body` | The face or body photo of one staff member, in every component that draws it (driver cards, standings, the inbox) |

### Fonts

The game's own families are `F1Font`, `DisplayFont` and `ParagraphFont`. Name your own after the addon
(`HelloWeekendMono`) so they never clash; a record for one of the game's families replaces the game's font.

## The entry module

An addon with UI or race logic has `ui/swofty/addons/<id>/main.js` (or the module `entry` in `swofty.json` names),
an AMD module. Its exports are the components the records name, and an optional `load(std)` the std lib calls once
in every Gameface view the module loads in (the main menu, the race weekend and team management are separate pages,
each with its own JavaScript).

```js
define(["require", "exports"], function (require, exports) {
    "use strict";
    exports.LapCounter = function (props) {
        const std = props.std;
        const s = std.race.session;
        return std.h("div", { className: "my-lap" }, "LAP " + s.lap + " / " + s.totalLaps);
    };
    exports.load = function (std) {
        std.css("main.css");
        std.events.on("flag", (e) => std.log.info("flag " + e.name));
    };
});
```

Returning an object from the module (`define([], () => ({ load, LapCounter }))`) works too.

**Isolation.** If `load` throws or its promise rejects, or an export a record names is missing, the addon fails:
its mounts, element replacements, hides, menu pages and entries, styles, listeners and timers are removed, the game
draws its own elements again, and the SWOFTY menu and the launcher show the error. Its strings, images and fonts
stay. A component that throws while drawing renders nothing (or, for a replaced element, the game's own) and the
error is logged; it never freezes the view or touches other addons.

**Gameface** is not a browser. Layout is flexbox only (no `display: block` or `grid`). The game's colours are CSS
variables (`--whiteColor`, `--f1Red`, `--accent`, `--team1` ... `--team10`). Build every element with `std.h`: the
game's Preact has no error boundaries, and only components made with `std.h` are guarded.

**Redraws.** The game's Preact skips redrawing a component whose props and state are unchanged (a shallow compare),
unlike stock Preact. Function components made with `std.h` always redraw with their parent, as in stock Preact, so
a component can read `std.race` in `render`. A class component keeps the game's rule unless it has its own
`shouldComponentUpdate`; live mounts, live elements and menu pages pass it a changing `tick` prop, so it redraws
with them.

## The std object

Every handle a call returns has `remove()`; the std lib removes them all if the addon fails.

### Identity, options and log

| Member | What it is |
|---|---|
| `std.version` | `"1.0.0"` |
| `std.addon` | `{ id, name, version, author, base }`; `base` is the URL of the addon's folder |
| `std.options` | A copy of the option values: the player's, else each option's `default` |
| `std.option(key, fallback)` | One option value, or `fallback` when unset; it follows in-game changes live |
| `std.setOption(key, value)` | Changes one of the addon's options live, as the SWOFTY menu does (above) |
| `std.log.info/warn/error/debug(...)` | Log lines tagged with the addon id, shown on the SWOFTY menu's Log tab and in the launcher's session log |

### Drawing

| Member | What it is |
|---|---|
| `std.h`, `std.preact` | The game's Preact, guarded for this addon |
| `std.css(path)` | Adds a stylesheet from the addon's folder (its `url()`s resolve next to it) |
| `std.url(path)` | The absolute URL of a file in the addon's folder |
| `std.ui.mount(area, Component, props, { live, every, keep })` | Draws a component in a named area above the game's UI, for things that are not a stock element. The component gets `props.std`, `props` and `props.tick`. `live` (default true) redraws it four times a second, `every: ms` at that rate instead, `live: false` never. A mount is taken down while its area's screen is not showing, unless `keep: true` |
| `std.ui.areas` | The area names |

Areas: `<screen>` or `<screen>.<corner>`, where `<screen>` is `screen` (every screen), `weekend` (the race weekend
session view: the race or practice screen with the timing tower; a full-screen game page such as the strategy
editor, the pit options or a cinematic covers it, see `std.screen.covered`), `menu` (the main menu) or `hub` (team
management), and `<corner>` is `top-left`, `top`, `top-right`,
`left`, `center`, `right`, `bottom-left`, `bottom` or `bottom-right`. `raceweekend` and `raceweekend.<corner>` cover
the whole race weekend view instead, on every screen in it (the session view, the strategy and pit pages, the
results and the cinematics), so their mounts stay up across those screens. Mounts in an area stack in a column from
its corner. The layer lets the mouse through: give interactive elements `pointer-events: auto`.

### Race state: `std.race`

Live and read-only, updated four times a second. Missing values are `null`. Times are seconds.

| Member | What it is |
|---|---|
| `std.race.session` | The weekend and the session (below) |
| `std.race.cars` | One car per entry, sorted by position (below). After a session ends (chequered flag, results, the post-race screens) the cars stay as they finished until the next session starts or the weekend ends |
| `std.race.carsFrom` | Which session `cars` is from: `{ stage, name, kind }`, or `null` outside a weekend |
| `std.race.car(carId)`, `std.race.carOfDriver(driverId)`, `std.race.leader()` | One car, or `null` |
| `std.race.drivers`, `std.race.teams` | The drivers and teams of the cars on track |
| `std.race.driver(id)` | `{ id, firstName, lastName, fullName, code, number, teamId, staffId }`, plus `firstNameKey`, `lastNameKey`, `fullNameKey`, `codeKey` |
| `std.race.team(id)` | `{ id, name, nameKey, colour, colourHex, className, formula, driverIds, logo, logoSmall, logoLarge }`; `colour` is the CSS value `var(--team<id>)`, `colourHex` the same colour as `#RRGGBB` (`null` when the game has none for the team), `className` the game's `team<id>` class, the logos follow the image registry |
| `std.race.player` | The player's two cars: `{ index, position, lap, speed, gear, rpm, drs, ersMode, ersCharge, ersDeploy, battery, fuel, fuelLaps, distanceToPit, finalLap }` |
| `std.race.follow(carId)` | Points the race camera at a car, as clicking it in the timing tower does; `true` when sent |

Names and other text (drivers, teams, the circuit, the stage, team radio lines) come as the game shows them: the
game's data holds loc expressions such as `[STRING_LITERAL:Value=|LEC|]` or `[TRACK_NAME_2]`, and the std lib runs
them through the game's own `translate`, `string` records included. The raw value is on the field of the same name
ending in `Key` (`codeKey`, `nameKey`, ...).

`session`:

| Field | What it is |
|---|---|
| `stage`, `stageName` | The weekend stage and its id (`WeekendIntro`, `P1`-`P3`, `SaturdayIntro`, `Q1`-`Q3`, `SundayIntro`, `Race`, `PostRace`, `Sprint`, `SprintDayIntro`, `SQ1`-`SQ3`, ...) |
| `label`, `acronym` | The stage's name and short name as the game shows them (`labelKey`, `acronymKey`: `[WEEKEND_STAGE_<stage>]`, `[WEEKEND_STAGE_<stage>_ACRONYM]`) |
| `kind` | `"practice"`, `"qualifying"`, `"sprint-qualifying"`, `"sprint"`, `"race"` or `null` |
| `inWeekend`, `inSession` | In a race weekend at all; in one of those sessions |
| `state` | `"inactive"`, `"active"`, `"waiting-for-lights"`, `"chequered"`, `"finishing"`, `"finished"` |
| `weekendType` | `"normal"`, `"sprint"` or `"rqf"` |
| `lap`, `totalLaps`, `timeRemaining`, `paused` | The leader's lap, the race distance, the time left, whether the sim is paused |
| `raceTime` | The session clock, in seconds |
| `redFlag` | Whether the session is stopped under a red flag |
| `cutoff` | In qualifying and sprint qualifying, the last position that goes through to the next part; else `null` |
| `sprint` | The session is sprint qualifying or the sprint |
| `flag` | `{ type, name, sector }`; `name` is `none`, `yellow`, `yellow-ended`, `safety-car`, `safety-car-ending`, `safety-car-ended`, `vsc`, `vsc-ending`, `vsc-ended`, `red`, `red-ended`, `chequered`, `session-start` or `session-end` |
| `safetyCar`, `vsc` | Whether the safety car or the virtual safety car is out |
| `fastestLap` | `{ driverId, carId, time, lap }`, kept after the session like `cars` |
| `focusedCar` | The car the camera follows |
| `trackId`, `trackName`, `raceName`, `country` | The circuit (`trackNameKey`, `raceNameKey`, `countryKey`) |
| `trackTemp`, `airTemp`, `wetness` | The conditions |
| `playerTeamId` | The player's team |

A car:

| Field | What it is |
|---|---|
| `carId`, `driverId`, `teamId`, `driver`, `team` | Who it is (`driver` and `team` as above) |
| `position`, `startPosition` | Now and at the start |
| `lap`, `lapsBehind`, `gap`, `interval` | Laps done, laps down on the leader, seconds to the leader and to the car ahead |
| `lastLap`, `bestLap`, `sectors`, `sectorStates` | Lap and sector times; a sector state is `open`, `done`, `session-best`, `personal-best`, `pit-out`, `pit-in`, `race-start` or `stopped` |
| `tyre`, `tyreWear`, `tyreAge` | `hard`, `medium`, `soft`, `inter` or `wet`; wear in percent; laps on this set (`null` until the std lib has seen the set fitted) |
| `stops`, `inPit`, `inGarage`, `penalty` | Pit stops made, in the pit lane, in the garage, penalty seconds |
| `finished`, `status` | `status` is `running`, `finished`, `lapped` or `dnf` (the game keeps no disqualification) |
| `outLap` | On an out lap from the pits |
| `points`, `raceTime` | In the race and the sprint, the points this result gives and, once the car has finished, its total race time; else `null` |
| `isPlayer` | One of the player's cars |

### Events: `std.events`

`std.events.on(name, callback)` and `std.events.once(name, callback)` return handles. A callback that throws is
logged and never stops the others.

| Event | Payload | When |
|---|---|---|
| `ready` | `{ loaded, failed }` | Every addon has loaded in this view |
| `screen` | `{ id, previous, view, weekend, previousWeekend, covered }` | The screen changes: `id` is `weekend`, `mainmenu`, `hub` or `other`; in the race weekend `weekend` is the game's screen name (`Race`, `Practice`, `PitOptions`, `DataView`, `StrategyViewEditor`, `PostRaceSummary`, ...) and `covered` says a full-screen page hides the session view; the event also fires when only `weekend` changes |
| `option` | `{ addon, key, value }` | An option changed in the game (any addon's: compare `addon` with `std.addon.id`) |
| `poll` | `{ time }` | Four times a second |
| `frame` | `{ time, dt }` | Every animation frame (only while someone listens) |
| `stage` | `{ stage, name, kind, previous, previousName }` | The weekend stage changes |
| `weekend:start`, `weekend:end` | `{ stage, name, trackId }` | A race weekend starts or ends |
| `session:start`, `session:end` | `{ stage, name, kind }` | A practice, qualifying, sprint or race session starts or ends |
| `lap` | `{ carId, driverId, lap, position, time }` | A car completes a lap |
| `flag` | `{ type, name, sector, previous }` | The flag changes |
| `pit:in` | `{ carId, driverId, lap }` | A car enters the pit lane |
| `pit:out` | `{ carId, driverId, lap, tyre, stops }` | A car leaves it |
| `pit-time` | `{ carId, driverId, seconds, fastest }` | The game shows a pit stop time card; `fastest` is `true` (the game only reports the fastest stop so far) |
| `fastest-lap` | `{ driverId, carId, time, lap }` | A new fastest lap of the session by any driver, the first lap time included (not one already set when the screen loaded) |
| `overtake` | `{ carId, driverId, position, passedCarId, passedDriverId }` | A car gains a place on track in the race or the sprint |
| `retirement` | `{ carId, driverId, lap }` | A car retires |
| `team-radio` | `{ carId, driverId, lines, needsAnswer, type, dilemma, paused, staffId, duration, voiced }` | The game shows a team radio message, once per car it is for. `lines` are `{ text, textKey, staffId, name, nameKey, driver, seconds, voiced }` in order (`driver` is true when the driver speaks, else the engineer); `needsAnswer` is true for a dilemma the player answers in the game's panel; `staffId`, `duration` and `voiced` sum up the lines |

### Screen and menu

| Member | What it is |
|---|---|
| `std.screen.current`, `std.screen.view`, `std.screen.is(id)` | The screen (`weekend`, `mainmenu`, `hub`, `other`) and the Gameface view (`Frontend`, `RaceWeekend`, `TeamManagement`) |
| `std.screen.weekend`, `std.screen.covered` | In the race weekend, the game's screen name and whether a full-screen page covers the session view (as in the `screen` event) |
| `std.menu.open(page)`, `std.menu.close()`, `std.menu.isOpen` | Opens the SWOFTY page on one of the addon's pages (its key), another addon's (`<addon id>/<key>`) or the first page |
| `std.every(ms, callback)`, `std.after(ms, callback)` | Timers removed with the addon |

The SWOFTY menu is a page in the style of the game's Settings, built from the game's own Settings components: a tab
per page along the top, the page in the panel below, and the back button in the header. It opens from the SWOFTY
button on the main menu (next to Options and Credits), from the SWOFTY button after Settings in the game's pause menu
(the cog in team management and the race weekend), or from an addon's `std.menu.open()` in any view. Navigation is the
game's: LB/RB (Q/E) or a click switch tabs, up/down move through the rows, left/right or A (Enter) change the focused
control, and B or Esc goes back (to the pause menu when it was opened from there). It has the addons (failed ones with
their error) with their options, the custom tracks, the addons' pages, the std version and the log. An addon page's
component renders inside the panel, so it should be rows and text rather than a full screen.

### Native capabilities: `std.native`, `std.career`, `std.flow`, `std.tracks` (std 1.1)

A few things need the game's own code: the live career in memory, the day advance, the race simulation. Swofty Std
native does them in the game process (STD-native.md has the contract).

The wider API is **not switched on yet**. It is on only when the launcher runs with `SWOFTY_F1M_API=1`. Without it an
addon reaches only the capabilities its manifest's `native` list names (`game` and plugins for an addon that lists any),
DLLs in `operations.native` are not loaded, `conflicts` and `load_after` are not read and a track keeps the id it
declares. The rest of this section, and every part of this document about DLLs and given track ids, is what it does
switched on.

Switched on, every addon has all of `std.native`: it lists
nothing, and a manifest's `native` list changes nothing in what it reaches.

The capabilities are `game` (state and events), `career.live`, `career.humans`, `career.flow`, `career.looks` (a season
career's car look: class defaults of the car data and material assets, and soft paths inside game objects such as the pit
crew kits, put back at unload), `race.read`, `race.control`, `race.puppet` and `track.slots`. In a multiplayer room the
capabilities the launcher's session grant covers belong to the room. Each one can be unavailable on a player's game
(another game build, a site the core didn't find, no Swofty Std native at all), so read the status before relying on it.

The one socket opens at the first use by any addon (`ready`, `call`, `on`, `release` or a typed member), or at the view's
boot when an addon's `native` list asks for more than `track.slots`.

| Member | What it is |
|---|---|
| `std.native.available` | The view is connected to Swofty Std native |
| `std.native.ready` | Opens the socket; a promise of `available` once the connection try is over |
| `std.native.capabilities`, `std.native.status(name)` | `{ name: "ok" \| "unavailable: <reason>" }`; `ok` is ready to use, not in use: the first call or `on` puts in its hooks and may take a moment |
| `std.native.session`, `std.native.build`, `std.native.version` | The session grant (`{ state, capabilities }`), the game build, the native version |
| `std.native.call(capability, method, args)` | A promise of `{ status, reason, result }`; `status` is `ok`, `unavailable`, `busy` (retry later), `refused` or `failed`. It never rejects |
| `std.native.on(event, fn)`, `std.native.off(event, fn)` | Native events (below). `connection` (`{ available, state, reason }`) is the std lib's own |
| `std.native.release(capability)` | Gives back what this addon holds of `career.live`, `career.flow`, `career.humans`, `race.control` or `race.puppet`; another addon's changing call answers `busy` "in use by <addon>" until then |
| `std.native.plugin(name)` | `{ call(method, args), on(event, fn) }` for a native plugin or service; its events are `<name>.<event>` |
| `std.career.export()`, `.import(bytes, mode)`, `.save(name)`, `.load(name)` | `career.live`: the live career as `{ size, bytes }` (base64); `import` takes the same, `mode` `"live"` or `"reload"`; save and load go to slots of the addon's own, never the player's saves (`name`: a-z, 0-9, `_`, `-`, up to 32, not beginning with `mp-`). An import or a load backs up the running career first, and answers `unavailable` or `failed` without replacing it when that fails |
| `std.career.id`, `.addon`, `.key`, `.name`, `.year`, `.stock`, `.pending`, `.types`; `.newCareer({ type, team, settings, show })`, `.loadGame(slot, { show, wanted })` | the career type the player is in (a season addon's `careers` record, or stock) and the driver that starts and loads careers without the picker. `newCareer` resolves to `{ slot }`: `type` is a career type id (omit for the stock career), `team` the stock TeamID (1 to 10), `settings` any of `firstName`, `lastName`, `guidance` (boolean), `carDevelopment` and `raceAI` (`"veryEasy"`, `"easy"`, `"medium"`, `"hard"`, `"veryHard"`), `show: false` draws no picker or overlay. `loadGame(slot)` loads a save by slot name (no slot continues the latest; `wanted` is a function asked right before the game is told to load, and `false` gives the load up), switching the season's car look first (`career.looks`) and putting it back for a stock career. Distinct from the native `.load(name)` above, which loads a std-owned slot into the live career. |
| `std.career.setHumanTeams(ids)`, `.humanTeams()`, `.onDeadline(fn)` | `career.humans`: teams the game's AI doesn't manage, and `deadline_handled` |
| `std.flow.hold(reason)`, `.release()`, `.advanceTo(day)`, `.closeBlockers()`, `.onContinue(fn)`, `.onAdvanced(fn)` | `career.flow`: while held, Continue is reported (`continue_pressed`) instead of advancing; `advanceTo` resolves to `{ day, target, stopped_by }` |
| `std.race.frame()`, `.onTick(fn)`, `.onPose(fn)` | `race.read`: a full frame, once per sim second, and car poses |
| `std.race.command(car, command, args)`, `.setControllers({ car: "player" \| "ai" \| "remote" })`, `.noPauseLayers(layers)`, `.onLocalCommand(fn)` | `race.control`: `layers` are names (`"pit_options"`, `"strategy"`, `"notifications"`, `"car_modals"`) or the game's pause layer ids; a screen on a listed layer no longer pauses the sim |
| `std.race.puppet.begin()`, `.end()`, `.apply(frame, poses)`, `.incidents(on)` | `race.puppet`: `frame` is a `std.race.frame()` result, `poses` `[{ car, at, position: [x, y, z], orientation: [x, y, z, w] }]` (cm, `at` in ms of the sender's session clock); `incidents(false)` stops local race control's own incidents |
| `std.tracks.status`, `.added`, `.list`, `.allowed(id)` | `track.slots`: its status, the ids from 29 up it added, one entry a track (`id`, `name`, `key`, `addon`, `version`, `hash`), and whether an id is on |

The typed members resolve to the result and reject with an `Error` carrying `status` and `reason` when the answer
isn't `ok`.

Events: `state_changed`, `career_loaded`, `career_unloaded`, `day_advanced`, `weekend_stage_changed`,
`session_started`, `session_ended` (`game`); `continue_pressed`, `advanced` (`career.flow`); `deadline_handled`
(`career.humans`); `race.tick`, `race.pose` (`race.read`); `race.local_command` (`race.control`).

`race.local_command` is every race order the player gives in this game, as `{ car, command, args, event }`: `car` is
the sim's car index, `command` the name `race.command` takes (`pace`, `ers`, `lift_coast`, `clear_air`, `kerbs`,
`defend`, `attack`, `ers_overtake`, `team_orders`, `strategy`, `delegation`, `pit_call_in`,
`pit_cancel`, `delay_pit`, `delay_pit_if_infront`, `pit_on_sc`, `retire`, `pit_release`, `pit_request`, `tyre_select`, `fuel_load`,
`setup_update`, `setup_submit`, `quali_replace_part`, `radio`), plus `playback_rate` and `pause` with `car: null`.
`args` is what `race.command` takes: `{ value }` for a single value, `pit_call_in` `{ value, reason }`, `pit_request`
`{ tyre?, parts?, penalty? }` (the set to fit, and only what the pit screen asked for), `fuel_load` `{ fuel, laps? }`,
`quali_replace_part` `{ part, replace }`, `radio` `{ accept, dilemma }`, `setup_submit` and `pit_cancel` `{}`, `pause` `{ value, layer }`
(as an order, `pause` takes `{ value }` alone, sets the pause of the player's own button, and is refused in a game that shows another's session. `{ value: false }` ends only a
pause the same connection ordered, which also ends when that connection closes. The result is `{ paused, own }`: whether the session
is paused, and whether by that order);
any other order (`setup_update`, for now) gives the game's own arguments as `{ values }`. The std lib also sends each
one to Swofty Std native on behalf of the first addon that uses `race.control`, which passes it to its other
connections (a launcher module, say) as the same event.

### The session start: `std.gate` (std 1.1)

`std.gate` holds the race weekend's session start on the JS side, until Swofty Std native can hold one itself.
While held, the pre-session screen's Continue (the engine event `PreSessionClosed`) is kept from the game and reported
once as `start_pressed`; further presses are dropped while one is kept. A flow that skips the pre-session screen
isn't held. While a start is kept, the game runs at no more than 60 frames a second (`race.control` `frame_limit`); the
limit from before is back once the start goes out or is dropped.

| Member | What it is |
|---|---|
| `std.gate.hold(reason)`, `.release()` | Hold the session start until `release`, which also forgets a kept start |
| `std.gate.start()` | Send the kept start to the game (the hold stays for the next session); rejects `refused` "no session start is held" when nothing is kept |
| `std.gate.drop(why)` | Forget a kept start and keep holding. `std.race.puppet.begin()` does this too, since it steps the game into another game's session |
| `std.gate.held`, `std.gate.kept`, `std.gate.needs()` | Whether it holds, whether a start is kept, and what the pre-session screen asks for now |
| `std.gate.onStartPressed(fn)` | `{ session_type, stage }`: the kept press, with `Weekend.currentStage` and its `EWeekendStage` name |
| `std.gate.onAlone(fn)` | the hold ended by itself: a press was kept and no launcher had been connected for a minute |
| `std.gate.onPreSession(fn)` | `{ needs: [{ car, player_car, part, why }] }` in the race weekend view: first what it asks for now, then each change. `car` is the sim's car index (`Weekend.PlayerDrivers.Driver<n>.driverSimID`, else `n`), `player_car` 1 or 2, `part` the `EPartType` name in snake case (`engine`, `ers`, `gearbox`, `body`, `front_wing`, ...), `why` `missing` (the car misses parts and has no item of that type fitted) or `destroyed` (a powertrain part fitted with `damageState` Destroyed). `needs` is `[]` when the screen asks for nothing or isn't open |
| `std.gate.page(event, fn)` | Keeps the event a page after a session or a film leaves with: `SkipCinematics`, `SkipCarReleaseCinematics`, `AdvanceToNextStage`, `PostRaceSummaryClosed` or `PostRacePitStopSummaryClosed`. `fn()` runs at each press, and only `true` keeps it from the game. Gives a handle: `kept`, `send()` (the kept press, or one the player didn't make), `drop()` (forget it) and `remove()`, which gives the game what is still kept. The newest `page` of an event counts |

`hold` resolves to `{ held: true, hooked }` (`hooked`: whether `engine.trigger` is wrapped yet; std keeps trying for
a minute), `release` to `{ held: false, dropped }`, `start` to `{ started: true, session_type, stage }` and `drop` to
`{ dropped }`.

### The escape hatch: `std.game`

Unsupported: what it reaches changes with game updates, and anything an addon needs from it twice should become a
std lib feature instead.

| Member | What it is |
|---|---|
| `std.game.require(id)`, `std.game.peek(id)`, `std.game.modules()` | Stock modules by RequireJS id (a promise, the loaded module or `null`, the ones the std lib loaded) |
| `std.game.engine.on(name, callback)`, `std.game.engine.send(name, ...args)` | Engine events |
| `std.game.data.get/getMany/children/watch/watchChildren` | The DataStore by path |
| `std.game.hide(selector, { screen, mode })`, `std.game.cssText(css)` | A raw hide rule or stylesheet |
| `std.game.elements()`, `std.game.registry()` | Which stock elements are replaced or hidden and by whom; a copy of the resolved registry |

The game's DataStore becomes ready a little after the screen loads: until then a read returns its fallback and
`children` an empty list, and the std lib subscribes again on a later read.

## Internals

**The game's Preact is pure by default.** `js/common/lib/preact.js` is a Preact 8 fork. A component with no
`shouldComponentUpdate` skips its render when every prop, state and context value is `==` to the previous one,
and function components count too. `forceUpdate()` redraws only the component it is called on: its children still
go through the compare. So a component that reads `std.race` or the DataStore in `render`, with nothing new in its
props, would stay as it first drew. The std lib makes `std.h` function components always redraw (a class whose
`shouldComponentUpdate` returns `true`). Its live wrappers (`std.ui.mount`, `ui.element`, menu pages) pass a `tick`
prop that changes at every redraw. A component made without `std.h`, such as one from `std.game.require` or a
class with no `shouldComponentUpdate`, still follows the game's rule. Give it a changing prop or call its
`forceUpdate()`. [`../core/README.md`](../core/README.md) has the loader's side.

**No `var()` fallbacks in CSS.** Gameface drops a declaration whose `var()` has a fallback value, such as
`border-top: 0.4vh solid var(--f1Red, #e10600)`, so the border is simply not drawn. Write `var(--f1Red)` (the game
defines its colours in `css/project/Shared.css`) or the colour itself.

**Each view's app waits for the records.** Some stock components work out a value once and keep it in their state,
such as the hub's status bar with the next race's flag and city, which is set when `Races.nextRaceID` changes. So
the core holds back each view's app module until `string`, `image` and `font` records are in place (4 s at most),
and those values come from the records from the first render.

## Files

The runtime is `games/f1_manager_24/core/std/` and `core/core.js` (packed with the core into the generated pak at
`UIGameface/swofty/`; the RequireJS module `swofty/std` gives an addon module `forAddon(id)`). This folder holds
this document and the schemas; nothing in it is packed. Native capabilities: `core/std/native.js` (the connection,
calls, events and race orders) and `core/std/wrappers.js` (the typed members).
