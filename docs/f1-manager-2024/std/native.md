---
title: Native capabilities
description: std.native is the F1 Manager 2024 API to the game's own code. Every addon has all of it, from JavaScript or from its own DLL.
---

# Native capabilities

::: warning Not switched on yet
The released launcher doesn't have the interface on this page switched on yet. Today an addon reaches only the capabilities it lists in [`native`](/f1-manager-2024/addons/manifest#fields) in `swofty.json`. Its own DLL isn't placed, careers aren't backed up before an import or a load, and the [room rule](#in-a-multiplayer-room) doesn't apply. Don't release an addon that depends on any of this. One part of the room rule does apply today: in a room, addons can't call the room's own launcher part.
:::

Records and JavaScript can't reach everything: the live career in memory, the day advance, the race simulation. **Swofty Std native** does that work in the game process. It is split into **capabilities**, and every addon reaches all of them through `std.native`. An addon lists nothing and asks for no permission.

```js [swofty/addons/yourname.mod/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";

    exports.load = async function (std) {
        if (!(await std.native.ready)) return;
        if (std.native.status("race.read") !== "ok") return;
        std.race.onTick((frame) => std.log.info(frame));
    };
});
```

The connection opens at the first use: `ready`, `call`, `on`, `release` or a typed wrapper. Await `ready` before you read `available`, `status` or `capabilities`.

A status of `ok` means a capability is ready to use, not that it is in use. The first call or `on` that needs it puts in its hooks, and may take a moment.

## std.native

| Member | What it is |
|---|---|
| `ready` | A promise of `available` |
| `available` | The view is connected to Swofty Std native |
| `capabilities`, `status(name)` | What is ready to use in this game: `{ name: "ok" \| "unavailable: <reason>" }` |
| `call(capability, method, args)` | A promise of `{ status, reason, result }`. It never rejects |
| `on(event, fn)`, `off(event, fn)` | Events. `connection` gives `{ available, state, reason }` |
| `release(capability)` | Gives back a [claim](#claims) |
| `plugin(name)` | `{ call(method, args), on(event, fn) }` for [a DLL](#your-own-dll) |
| `session`, `build`, `version` | The session grant (`{ state, capabilities }`), the game build, the native version |

A capability can be unavailable on a player's game: another game build, a conflicting mod, no native files. Read the status before you rely on it.

## Typed wrappers

The wrappers are `call` with names. They resolve to the result. They reject with an `Error` that has `status` and `reason` when the answer isn't `ok`.

```js
try {
    await std.flow.hold("choose a driver");
} catch (e) {
    if (e.status !== "busy") throw e;
    std.log.info(e.reason);
}
```

| Member | Capability |
|---|---|
| `std.career.export()`, `.import(bytes, mode)`, `.save(name)`, `.load(name)` | `career.live` |
| `std.career.setHumanTeams(ids)`, `.humanTeams()`, `.onDeadline(fn)` | `career.humans` |
| `std.flow.hold(reason)`, `.release()`, `.advanceTo(day)`, `.closeBlockers()`, `.onContinue(fn)`, `.onAdvanced(fn)` | `career.flow` |
| `std.race.frame()`, `.onTick(fn)`, `.onPose(fn)` | `race.read` |
| `std.race.command(car, command, args)`, `.setControllers(map)`, `.noPauseLayers(layers)`, `.onLocalCommand(fn)` | `race.control` |
| `std.race.puppet.begin()`, `.end()`, `.apply(frame, poses)`, `.incidents(on)` | `race.puppet` |
| `std.tracks.status`, `.added`, `.list`, `.allowed(id)` | [`track.slots`](#track-slots) |

`career.export()` gives the live career as `{ size, bytes }` in base64, and `import` takes the same. `mode` is `"live"` or `"reload"`. `save` and `load` use slots of your addon's own, which no other addon reaches and which are never the player's saves. A `name` is up to 32 of a-z, 0-9, `_` and `-`, and doesn't begin with `mp-`.

### The player's career is backed up first

Before an import or a load puts another career in, Swofty Std native copies the running career to the launcher's data folder, in `$DATA/games/f1_manager_24/career-backups/`, as `<date>-<time>-before-addon-<first, career or again>-<addon id>.sav` with the time in UTC. If the player's autosave is of another career, it is copied too, because the game autosaves the new career over it. When a copy fails, for example on a full disk, nothing is replaced: the call answers `unavailable` or `failed` with the reason, and the player sees a message. No addon can turn this off.

::: warning
Not tested during a race weekend yet. Replace careers between weekends.
:::

The player gets a career back [from the copies](/f1-manager-2024/guide/db-editor#a-career-an-addon-replaced). The game goes on autosaving after an import, into the career you put in.

`std.tracks.list` has one entry for each added track: `id`, `name`, and `key`, `addon`, `version` and `hash` where the game knows them. `key` names the track on every install. `id` can differ between two players.

## Events

| Events | Capability |
|---|---|
| `state_changed`, `career_loaded`, `career_unloaded`, `day_advanced`, `weekend_stage_changed`, `session_started`, `session_ended` | `game` |
| `continue_pressed`, `advanced` | `career.flow` |
| `deadline_handled` | `career.humans` |
| `race.tick`, `race.pose` | `race.read` |
| `race.local_command` | `race.control` |

`race.local_command` is every race order the player gives in this game, as `{ car, command, args, event }`. `car` is the sim's car index, `null` for `playback_rate` and `pause`. `command` and `args` are what `std.race.command` takes. An order with no name of its own gives the game's arguments as `{ values }`.

## Your own DLL

An addon can ship native code. List it in `swofty.json`:

```json [swofty.json]
{
  "id": "yourname.mod",
  "operations": {
    "native": [{ "dll": "native/mod.dll" }]
  }
}
```

The DLL serves methods under the addon's id and sends events. See [Native plugins](/f1-manager-2024/std/plugins) for the C++ side.

```js
const reply = await std.native.call("plugin:yourname.mod", "ping", { n: 1 });

const mod = std.native.plugin("yourname.mod");
mod.on("lap", (data) => std.log.info(data));
```

`plugin("yourname.mod").on("lap", fn)` hears the event `yourname.mod.lap`. Another addon can call your DLL the same way.

## Claims

Two addons can't drive the same part of the game. The first addon to change the game through one of these holds it:

| Capability | Claimed by |
|---|---|
| `career.live` | an import or a load |
| `career.flow`, `career.humans`, `race.control`, `race.puppet` | a method that changes the game |

Another addon's changing call answers `busy` with the reason `in use by <addon id>`. Reading never claims.

The claim ends when the holder releases it or its connection closes. A [plugin DLL](/f1-manager-2024/std/plugins) has no connection: its claim lasts until it calls `release` or the game closes.

```js
await std.native.release("career.flow");
```

`std.flow.release()` lets a held Continue go. It doesn't give up the claim.

## In a multiplayer room

When the launcher starts the game for a room, the career, the days and the race belong to the room, for the host and for every guest. An addon can still:

- call `std.race.frame()`
- listen to events
- apply the car looks and race rules of the season it brings

Every other call answers `refused` with a reason that starts with `not in a room`, such as `std.career.export()`, `std.career.import()`, `std.career.load()`, `std.flow.hold()` and `std.flow.advance()`. This lasts until the game closes, even after the player leaves the room: start the game again to use the whole API. Read the status and let your addon carry on without the call.

## Statuses

| Status | Meaning |
|---|---|
| `ok` | Done |
| `unavailable` | It can't run here: the game build, a conflicting mod, or no connection. `reason` says which |
| `busy` | Not now: a day is advancing, a save or loading screen is up, or another addon holds it. Try again later |
| `refused` | Not allowed: a bad argument, a room's rule, or an order the game would refuse |
| `failed` | It ran and failed. `reason` has the detail |

## Capabilities

| Capability | What it does |
|---|---|
| [`track.slots`](#track-slots) | Adds track ids past the game's own, for tracks with an id of their own |
| `track.ai_base` | Has the game's AI read a base track's tables for a track with an id of its own. Armed whenever `track.slots` adds a track |
| `track.guard` | Keeps the game from closing at startup when a track on the calendar has no data. Armed by Play on every modded copy, whether or not an addon asks for it |
| `heap.guard` | Keeps the game from closing on a damaged allocator list: a freed block whose link was overwritten with a small number (reads of `0x66` or `0x3`) is dropped instead of reused. Steam 1.11.0 only. Armed by Play on every modded copy |
| `track.entry` | Has the game's track data lookup return the Hungaroring's entry (an empty one if that is missing too) for a track it has no data for, so the race weekend card, the cinematics and the circuit pages show it with no data instead of closing the game. Steam 1.11.0 only. Armed by Play on every modded copy |
| `track.fallback` | Has the race sim's own track data lookups answer the Hungaroring's entry for a track id the data has no key for, so a race on such a track runs on the Hungaroring instead of closing the game. Steam 1.11.0 only. Armed by Play on every modded copy |
| `career.advance_lock` | Stops the silent Stop on the day a sponsor engagement period starts: when the game refuses to advance that day for want of the player team's row in `Sponsorship_EngagementActivities_Locks`, writes the row through the game's own writer and asks again. On both 1.11.0 builds. Armed by Play on every modded copy |
| `career.season_rollover` | Lets a career of a season before 2024 (a season pack's) change season on 1 January 2024, which the game takes for a new career's first season and skips. All three builds. Armed by Play on every modded copy |
| `career.board_objectives` | Gives a Create a Team player its board objectives when a career of a season before 2024 reaches 2024, which the game leaves out in a career's first season. All three builds. Armed by Play on every modded copy |
| `string.guard` | Keeps the game from closing when its string variant constructor is handed a dangling string (a negative length, seen at the end of a race weekend): an empty string is built instead. Steam 1.11.0 only. Armed by Play on every modded copy |
| `sql.guard` | Keeps the game from closing on a day or season advance when its save-table clear has no statement to run (a null read at `+146b2c0`); the clear is skipped. Steam 1.11.0 only. Armed by Play on every modded copy |
| [`career.looks`](/f1-manager-2024/registries/car-look) | Sets a car look on the game's objects |
| [`race.rules`](/f1-manager-2024/registries/race-rules) | Switches DRS and ERS off for every car while a career of a season runs, and puts them back after |
| `career.guard` | Keeps the game from crashing when an email asks for a team the career database has no row for (`GetTeamData`): the Blueprint reads an empty team. Armed by Play on every modded copy |

`career.looks`, `race.rules`, `track.slots` and the guards are set up by the launcher when the game starts. The others start with the first call or `on` that needs them. An event that can't fire is named in the log with the reason.

## Session start

`std.gate` holds the race weekend's session start. See [the std lib's README](https://github.com/Swofty-Developments/SwoftyLauncher/blob/main/games/f1_manager_24/std/README.md) for its members.

## race.control methods

`race.control` `no_pause_layers` takes a list of the modal screens that stop pausing the race while set, by name or by the game's pause layer id: `pit_options` (8), `strategy` (7 and 19), `notifications` (3) and `car_modals` (17 and 18). A number from 0 to 255 is taken as it is; any other name is refused with its name in the reason. The list is emptied when the connection that gave it closes. Only give a list to a core whose `hello` has `race.control.no_pause` as `ok`: an older core can leave the race paused after a red flag.

`race.control` `practice_drivers` takes `{ "teams": [team id, ...], "seed": "<text>" }` for a room whose games run the same career. The game gives a seat in the first practice to a young driver of any team but its own player's by chance, so each game would come to its own line-up. With this set, no team of `teams` gets one, and the other teams get the same in every game that was given the same `seed`; name the career and the race in it. `null` gives the choice back to the game, and so does the end of the connection that set it. Only for a core whose `hello` has `race.control.practice_drivers` as `ok`.

`race.control` `line_up` takes `{ "cars": [[car, driver id], ...] }` and puts those drivers into the cars, of any team, until the first practice starts. A car that has its driver already is left alone, and a driver the session doesn't know changes nothing. After the start it only answers. The answer is always `{ "cars": [[car, driver id], ...] }` with who sits in each car, -1 where that can't be read. The order `car_driver` with `{ "driver": <driver id> }` does it for one car and is refused after the start. A pick the player makes on the set-up screen arrives as a `race.local_command` with `car_driver`. `race.read` frames name each car's `driver`. Only for a core whose `hello` has `race.control.line_up` as `ok`.

`race.control` `session_setup` takes `{ "on": true | false }` in a game that shows another game's race. On lets the confirm of a car's set-up screen during practice and qualifying go out as a `race.local_command`; off, or once the connection that set it is gone, the confirm stays in this game. Turn it on only when the `hello` of the game that runs the race has `race.control.session_setup` as `ok`.

`race.control` `setup_answer` takes `{ "car": n, "args": <the args of its race.local_command>, "ok": true | false }` in the same game, once the game that runs the race answered such a confirm. A game that shows another's race never fits a confirmed set-up itself: `ok` puts it on the player's own car, and `false` puts the car's set-up screen back to what the car has. What the player changed since the confirm stays. A core that has `race.control.session_setup` has this method.

A car of another player starts a session on the tyre set its last `car_setup` before it gave. The `hello` of a game that can do this has `race.control.start_tyres`; without it, the game picks the set such a car starts on. With `"start_tyre": false` in its args, a `car_setup` leaves that choice to the game.

A car of another player keeps its set-up as a practice starts. The `hello` of a game that can do this has `race.control.practice_setups`; without it, the game's AI picks a set-up for such a car, which that player's game doesn't know of. `race.control` `practice_setups` takes `{ "on": true | false }`: off leaves the choice to the game's AI, until it is on again or the connection that set it is gone. This holds for a practice that is played: one that is simulated can still change the set-up of any car, the player's own included.

A car of another player sent out in practice or qualifying leaves the pit cards of this game's own cars alone. The `hello` of a game that can do this has `race.control.release_cards`; without it, the game takes such a car for its player's second one, whose "Send out" then stays off until its set-up changes. `SWOFTY_F1M_RELEASE_CARDS=0` in the environment turns it off.

With `SWOFTY_F1M_ROOM_START_FUEL=1` in the environment, a race or sprint starts another player's car with the fuel that player chose before it, where the game would put its own. It is off by default; either way the log says what each such car was ordered and starts with.

The answer to a `car_setup` order for another player's car has `setup` with what the car has now: `fuel`, `tyre`, `tyre_type`, `toe`, `camber`, `anti_roll`, `front_wing` and `rear_wing`.

`race.control` `frame_limit` takes `{ "on": true | false }`. On holds the game to 60 frames a second with the engine's own limit (`t.MaxFPS`), and leaves a lower limit as it is. It lasts 15 seconds unless asked again, and ends early when the page that asked or the launcher is gone; the limit from before is then back. `std.gate` asks for it while it keeps a session start, so an addon that holds the start gets it without asking.

## At Play

With an addon on that has JavaScript, ships a DLL or lists a capability, or with an added track, **Play** puts these files in the game's own folder, next to its exe in `F1Manager24/Binaries/Win64/`. They are the only files the launcher ever puts in the game folder:

```text
version.dll                     Swofty Std native
swofty/native/swofty_std.dll    Swofty Std native
swofty/native/arm.json          what the launcher turned on, and the exe it is for
swofty/native/plugins.json      the addons' DLLs and the added tracks
swofty/native/plugins/          the addons' DLLs
```

```text
native: track.slots armed for the exe 1198feb7b1f3 (yourname.tracks: track.slots)
native: track.slots adds Swofty31=31
```

The launcher ships them in `native/f1_manager_24/` in its [install folder](/guide/installation#the-install-folder), next to `bin/`, on Linux and Windows. An update brings the new ones. `SWOFTY_F1M_NATIVE_DIR` points the launcher at another copy, and a source checkout has them in `native/dist-f1m/` after `native/f1m/build.sh`. Without them, Play warns `addons on ask for native capabilities, but Swofty Std native for F1 Manager 2024 is not installed with this launcher (native/f1_manager_24 is missing; set SWOFTY_F1M_NATIVE_DIR to its folder); they will answer unavailable`.

When nothing on needs them, Play takes them out again, and so does [**Remove addon files**](/f1-manager-2024/guide/playing#remove-addon-files). Swofty Std native does nothing unless `arm.json` names the exe it runs in, so the files stay harmless between sessions, and the game started from Steam's library has the same capabilities.

- **Builds.** Swofty Std native knows each build of the game by its exe. A build is a store and a version, and each has its own capabilities, so an addon's capability is available on one build and not on another. On an exe it doesn't know, every capability is unavailable and the game starts as it is. Play never refuses a start for it, and says which:

```text
the game's exe (e1bee7f15ce2) is not a build Swofty Std native knows (Steam 1.11.0, Epic 1.10.0, Epic 1.11.0); every native capability will be unavailable: build
native on Epic 1.10.0: race.read will answer unavailable, its rows aren't all found on this build yet
```
- **Linux.** Proton and Wine load their own `version.dll` unless told otherwise. For a copy Steam installed, Play first sets the game's Steam launch option `WINEDLLOVERRIDES="version=n,b" %command%`. Steam restarts once if it is running. For a copy Heroic starts, Play adds `version=n,b` to the `WINEDLLOVERRIDES` environment variable in Heroic's settings for the game, `GamesConfig/<app name>.json` in `~/.config/heroic` or, for its Flatpak, `~/.var/app/com.heroicgameslauncher.hgl/config/heroic`. A value already there stays (`dxgi=n` becomes `dxgi=n;version=n,b`), and so does every other setting. Heroic reads a game's settings once and keeps them until it closes, so a change made while Heroic is open stops that start: `Heroic is open and keeps the game settings it read until it closes: quit Heroic, from its tray icon too, then press Play again`. A settings file the launcher can't read stays as it is, with a warning, and the game starts without the native layer. The launcher changes these settings only when an addon on ships a DLL or lists a capability, or for a track with an id of its own. An addon that has only JavaScript and needs `std.native` on Linux lists what it uses in its manifest, such as `"native": ["race.read"]`. Without that its calls can answer `unavailable: Swofty Std native is not running`.

```text
native: set WINEDLLOVERRIDES=version=n,b in Heroic's settings for F1 Manager 2024 (…/heroic/GamesConfig/<app name>.json), so Wine loads version.dll from the game folder
native: Heroic's settings for F1 Manager 2024 already have WINEDLLOVERRIDES with version=n,b (…/heroic/GamesConfig/<app name>.json)
```
- **Another mod's `version.dll`.** The launcher never replaces it: `warning: native capabilities are off: … in the game's exe folder belongs to another mod, and the launcher never replaces another mod's files`.
- **The community multiplayer mod.** While it is installed, every capability is unavailable.
- **UE4SS.** UE4SS and Swofty Std native both hook the game's engine tick, and whichever gets there first keeps it: when UE4SS does, `career.looks` is `unavailable: conflicting mod UE4SS` and the seasons' liveries and cars don't load. It happens on some starts and not others. When a dll loads UE4SS (`dwmapi.dll` or `xinput1_3.dll` beside the exe) and an addon on asks for `career.looks`, the F1 Manager 2024 page and Play warn: `UE4SS is installed and can stop season liveries and cars from loading. To fix it, close the game and move dwmapi.dll out of …\F1Manager24\Binaries\Win64. UE4SS mods don't run while it is out.` After a session it did stop, the line says `did stop … last time`. With UE4SS mods of your own on and a season that makes its wheels (a `car.wheels` record, the SWOFTY seasons 2008 to 2021), it also names those mods, which can hide the cars' wheels. Nothing is moved.

Swofty Std native writes `native.log` in the launcher's session folder for a start from Play, and in `Saved/Swofty/` otherwise. [Send Logs](/f1-manager-2024/guide/playing#send-logs) takes them.

Three switches keep a start safe when the game crashes with the native files on. A file beside `arm.json` or an environment variable turns a part off, and the core says so in `native.log`:

- `swofty/native/native.off` arms nothing: no hook goes in, no capability answers.
- `swofty/native/looks.off`, or `SWOFTY_F1M_LOOKS=off`, keeps `career.looks` from writing anything, so the cars keep the stock look.
- A season's car look pauses itself after a crash. If the game takes a hard fault within 90 seconds of a look apply, the next start skips the look (`career.looks: paused: …` in `native.log`) and tries again the start after, with a longer pause for each repeat. A crash the core never sees counts too: when the game ends with an error exit code within those 90 seconds, the launcher marks it for the next start. Quitting the game normally never counts. A fault the track guard answers (the game ran on) is taken back off the flag, and a fault at an instruction the track guard answers, reading the first page, is left off it, so a missing track entry is not blamed on a car look. `Saved/Swofty/looks-guard.json` holds the count, and Send Logs carries it.

## Builds

| Build | Available |
|---|---|
| Steam 1.11.0 | `game`, `career.live`, `career.humans`, `career.looks`, `race.rules`, `career.flow`, `race.read`, `race.control`, `race.puppet`, `track.slots`, `track.ai_base`, `career.guard`, `track.guard`, `heap.guard`, `sql.guard`, `track.entry`, `track.fallback`, `career.advance_lock`, `string.guard`, `career.season_rollover`, `career.board_objectives` |
| Epic 1.10.0 | `game`, `career.looks`, `track.slots`, `track.ai_base`, `career.guard`, `track.guard`, `career.season_rollover`, `career.board_objectives` |
| Epic 1.11.0 | `game`, `career.live`, `career.humans`, `career.looks`, `race.rules`, `career.flow`, `race.read`, `race.control`, `race.puppet`, `track.slots`, `track.ai_base`, `career.guard`, `track.guard`, `heap.guard`, `sql.guard`, `track.entry`, `track.fallback`, `career.advance_lock`, `string.guard`, `career.season_rollover`, `career.board_objectives` |

Steam 1.11.0 and Epic 1.11.0 have every capability a room needs, so a Multiplayer Career plays on either. `race.puppet` is not complete on any build: `puppet.apply` and `incidents` don't work yet and answer `unavailable`, so a guest can't watch the host's race. `track.slots` is on both Epic builds, so a track with an id of its own works on the Epic copy as on Steam (see [`track.slots`](#track-slots)). Epic 1.10.0 has no live capabilities: update the game to 1.11.0.

<!-- TODO(docs): from the core's games/f1_manager_24/native.rs (arm, arm_of, with_override, is_native; 35270b5b4), play.rs (needs_override, setup, heroic_override, the foreign version.dll line), games/heroic.rs (with_override, set_override; Heroic's src/backend/game_config.ts for the settings file and its in-memory copy), the launcher's addons/row.rs (Native game access, 00c6b27b9) and send_logs/f1_manager_24.rs (c19efb534). The Linux prompt reuses F1 25's text ("so Steam's overlay and invites work"). Packaging from mp's f1m/native-release (9969a4af7, 0def3c49f, check_dist.py in 18088c7ad): CI builds native/f1m, checks both DLLs and their exports, and packs them in native/f1_manager_24/ of the Linux and Windows archives; the self-updater copies every file of the release. Lookup order from native.rs find_dist_for: SWOFTY_F1M_NATIVE_DIR, BUNDLED, CHECKOUT. -->

## A copy of the exe with another hash

The core only touches a game it knows by the SHA-256 of its exe. A copy of Steam 1.11.0 that has been re-signed or patched has another hash but the same image (the same `SizeOfImage` and PE timestamp). On such an exe only `track.guard`, `heap.guard` and `sql.guard` may be on, which patch nothing and act only on a fault at a site: each row must match exactly once in its section, with its expected bytes and 32 bytes after the site inside the section, or its capability is refused (logged). Every other capability, including `track.entry` and `career.guard`, stays unavailable.

## track.guard

The game builds a circuit page for every track on the calendar when a career loads, and reads the track's data entry without checking that it exists. A calendar track the game has no entry for (a track mod switched off while the save still races it, or an edited calendar) therefore closed the game right after the Frontier screen. `track.guard` catches that one failed read and lets the game carry on with a blank entry, so the career loads and the circuit page shows default tyre compounds. It patches nothing in the game and needs no running game, so Play arms it by itself for every copy it places files into. On an exe Swofty Std native doesn't know, the guard is not placed and Play warns.

The same handler also answers a read, by any instruction of the game's own code, of a field of a missing entry that took the form null plus a small offset, through a base register or a base and an index register (a track's session times, cinematics or copy of its data, which read the miss as address 8 and then a field of it). The register it read through is pointed at an empty entry of that instruction's own and the read runs again. Each instruction has its own because the game writes through some of them: the pit stop results loaded at a race's end add a team's results to the array of an entry it did not find, and with one shared entry the next reader (the part design ratings, which sum each design stat's building and staff effects maps) walked those writes as a map and read past the entry, ending the game at `+1f0b4ae` reading `0x1004` or `0x1014`. At most 64 different instructions are answered per run, and each is logged once as `track.guard: the game read a missing entry's field at +<offset>`. Despite the name, the entry is not always a track's: any row or map entry the game did not find is answered the same way.

Some answers feed a loop instead of ending one: a map lookup that walks a chain of elements and reads each through a small address (a cleared or freed map, element array at `0x66`) faults again with the very registers it just had, whatever entry stands in. After 256 faults in a row at one instruction with the same registers inside half a second, the guard stops answering it and leaves the fault to the game, which ends at that instruction with the real access violation, so the crash report and `crash-context.log` name the site. The last line in `native.log` is `track.guard: fatal at +<offset>: the game faulted here 256 times in a row with the same registers, reading 0x<address> (code <bytes>); no stand-in entry ends it, so the fault is left to the game and it ends here`, followed for a `cmp [base], reg` chain walk by `; the walk compares a map element against key <reg>=0x<value>`.

## heap.guard

The game's memory allocator keeps a list of freed blocks per thread and trusts the link stored in each block. When something writes through a pointer to a block that was already freed, the link becomes a small number such as `0x66` or `0x3`, and the next allocation or free that touches it ends the game with an access violation inside the allocator (reads at `+23cd301`, `+23cddca` or `+23cc54e` in the Steam exe). `heap.guard` catches that access violation at those three instructions, drops the damaged list so the allocator takes its own empty-list path (or answers "not mine" to the owner query), and lets the game run on. Nothing is patched, and the first four catches are logged as `heap.guard:` lines in `native.log`. It hides the symptom, not the stray write itself.

## sql.guard

When a day or a season advances the game empties its save-weekend tables through 145 small `Clear*` functions, which share one loop that steps a prepared statement. The loop checks the statement but not the holder it is read from, so a clear with no holder (reported on race-weekend end with season addons) ended the game with a null read at `+146b2c0`. `sql.guard` catches that one access violation, points the holder at an empty stand-in so the loop sees no statement and returns as it does for an empty one, and the clear is skipped. A skipped clear can leave stale weekend rows; the first four catches are logged as `sql.guard:` lines in `native.log`.

## track.entry

Every reader of a track's data goes through one getter, which returns the address 8 (not null) for a track the data map has no key for; the reader then reads a field of it and ends the game (`+2121d4a` on the race weekend card, `+21f4455` in the cinematics). `track.entry` detours the getter and, for a miss, asks it again for the Hungaroring's key (28) and returns that entry, so the screens show a valid track; if the Hungaroring has none either, an empty stand-in is returned. A track the map has is returned untouched. The first four misses are logged as `track.entry:` lines.

`track.guard` also answers a store through a missing entry: the game's inlined map lookups return null for a track with no data and some then write a field (`movss [rax+4]` at `+1f520d8`, advancing a day with a track pack whose data was missing). A write through a null or near-null base at a game instruction is dropped by stepping over it, logged like the reads. Not verified in game.

## track.fallback

The race sim looks its track up twice, in the race track data and in the autogenerated estimates (lap time, pit and tyre figures), with two getters that read the sim's own track id and return the address 8 for an id the map has no key for. Between them they have 44 callers, and each reads a field of the answer. Filling the data maps covers the ids the launcher knows of; an id it does not know (a track added by a mod the launcher did not see, an edited save) still reached the getters empty and closed the game. `track.fallback` detours both getters and, for a miss, walks the same map for the Hungaroring's key (28) and answers that entry, so the race runs as the Hungaroring. A track the map has is returned untouched, and the sim's own track id is never changed. The first miss of each id is logged as `track.getter: id <n> has no data, using Hungaroring`. If the map has no Hungaroring entry either, an empty entry stands in, as for `track.entry` (logged once).

## career.advance_lock

On the day a sponsor engagement period starts (a type-16 deadline) the game's `CanAdvanceDay` answers false until the player team has a row in `Sponsorship_EngagementActivities_Locks`, which only the Sponsor Plan Review writes. Without it the Continue press ends in a Stop that lasts about a second and says nothing, and a new row is needed for every period, about every 39 days. `career.advance_lock` hooks `CanAdvanceDay` and acts only on a refusal that comes back to the day body's own call (the one that decides whether the day moves), on a day with a type-16 deadline, when the player team has no lock row: it calls the game's own `LockEngagementActivities` for the player team, the writer the AI teams use, and asks `CanAdvanceDay` again. Any other refusal, a team that has its row, and a day with no such deadline are answered as the game did. Each write is logged as `can_advance refused: engagement lock missing for player team <id>, day <day>: inserted` (the first four), or `inserted, still refused (another term)` when another condition still refuses. Nothing is patched; the writer is a function the game calls itself, and the player's engagement activities stay as they were, locked for the period as the AI's are.

## track.slots

The game's track ids end at 28: the 26 stock tracks, then 27 and 28. A track with `"slot": "new"` and an id from 29 to 127 exists in the game only through `track.slots`: Swofty Std's native files add extra track slots, each named `Swofty<id>`. See [Ids](/f1-manager-2024/registries/track#ids).

```json [registry/track.json]
{
  "records": [
    { "registry": "track", "key": "mycircuit", "data": { "slot": "new", "id": 31, "base": "suzuka", "name": "My Circuit" } }
  ]
}
```

In game, Swofty Std uses a track at id 27 or from 29 up only while `track.slots` is on, and one from 29 up only when `track.slots` added it. The log says which:

```text
INFO core: track.slots: ok; tracks 31 on
```

Otherwise the tracks stay out, and the **SWOFTY** menu's **Tracks** page says `new track, id 31 (off: needs Swofty Std native's track.slots)`.

On a build without `track.slots`, such as a game build the native loader doesn't know, Play leaves every track with an id of its own out of the build and writes one log line. It doesn't refuse or warn:

```text
tracks left out, not available on this game build: Jerez (pajko.f1m-jerez, id 36): track.slots isn't available on Steam 9.9.9 yet, and the game can't take a track id of its own without it
```

An addon needn't list `track.slots`: the launcher arms it for any build that has such a track. Two tracks with one id, or one name, leave the game's list stock: `track.slots is left stock: two tracks have the id 31`.

<!-- TODO(docs): track.slots is the re/mp lanes' native code (native/f1m, d83f73de5, the 29..=127 cap 3f7b9f48c) and the core's arm (Built.track_slots, track_slots_problem); the in-game gate is the uicore lane's std/tracks.js and core.js readTrackSlots (d5f1102c7). Proven in re's run 20261213-040524-re: id 29 raced 33 laps live at 16x with pit stops and a safety car (proof/re/armed-20261213-040524/). Id 27 has no proof of its own. The record example is made up in the port lanes' form (PORT.md ids 31-42). -->

## UI image batches

The game's UI renderer reads the next image's texture without the null check it makes for the current one, and ends the
game on an image whose texture did not resolve (`RenoirCore.WindowsDesktop.dll+0x122e6`, reading `0x14`). Wherever the
core is loaded it submits the batch at that point, as for a last image when no image with a texture follows, so the
renderer's own check skips the missing one. It is no capability and no addon asks for it; the log says `draw.guard` the first four
times it answers. Not verified in game.

## string.guard

The game builds a string variant by copying an `FString` (data pointer, then a signed 32-bit length) and checks only for a length of 0. A string freed or never filled has a garbage length; one read as `0xb121ab00` (negative) made the copy size about 4 GB and the `memmove` ended the game after a Sprint race (`VCRUNTIME140` read of a bad address, called from `+4ab4196`). `string.guard` detours the constructor at `+4ab4140` (prologue-checked, left disarmed if the bytes differ) and, for a length that is negative, over `0x100000`, or whose data cannot be read, builds the empty string variant itself, as the constructor does for length 0. A good string is copied by the game's own code. The first four repairs are logged as `string.guard:` lines in `native.log`. Not verified in game; it hides the symptom, and the owner of the dead string is not known. Steam 1.11.0 and Epic 1.11.0; Epic 1.10.0 has no row and the guard is `unavailable` there.

The guard that answers small reads of a missing entry now also covers an indexed read of an empty array (`[base+index*8+4]` with a null base and an index up to `0x3ff`, faulting below `0x1000`), which ended Epic 1.11.0 after a race in the Australian GP (`+1f6312e`, address `0xc64`). Not verified in game.

The base register of such a read may itself be small but not null: a career saved mid-race closed Steam 1.11.0 at `+268002a` (`mov rdi,[rcx]`, `rcx` = `0x106`, an array element address built from a null array), so the base limit is `0xfff`, the same as the fault limit. Not verified in game.

## career.season_rollover

The deadline that starts a pre-season (1 January) compares the year of the current date with the first season in the settings the game builds, which is always 2024. Equal, it takes the career for a new one: no season is added, so a career whose current season is 2023 stays on 1 January 2024 with no 2024 season. Every career a season pack starts reaches that day. The core hooks what runs for the deadline and the call in it that builds the settings, and for a career whose current season (the game's own `GetCurrentSeason`) is before 2024 sets the first season in them to 0, so the game changes the season as it does on every other 1 January. The same start then remakes the sponsor packages, and because the season is by then 2024 it would make none for a Create a Team player (the game makes them with a new career); for these careers the core clears that flag too, on the two calls that give it. A career that started in 2024 never has such a season, and a season that cannot be read changes nothing. The change is logged as one `career.season_rollover:` line in `native.log`. `SWOFTY_F1M_SEASON_ROLLOVER=0` (or `off`) turns it off. It acts only on the day the season changes: a save already past it is not repaired. Not verified in game.

## career.board_objectives

The pre-season start also makes each team's board objectives: the long-term ones and the season one. For the season it takes for a career's first, both generators leave team 32 (a Create a Team player) out, because a new career makes those itself. A career that reaches 2024 from an earlier season has none made, and with no 2024 season objective the game's target position reads as -1, so after every race the board counts the team as below target (confidence -6 in the stock table). The core hooks the two per-team generators, and for team 32 in a pre-season start where `career.season_rollover` let the season change through, calls the game's own generator as for every other team. Any other team, season or career is left as the game has it. Each is logged as one `career.board_objectives:` line in `native.log`. It is its own capability, so a build where it does not resolve keeps the season change, and `SWOFTY_F1M_SEASON_ROLLOVER=0` turns it off with it. It acts only on the day the season changes: a save already past it is not repaired. Not verified in game.
