---
title: std.native
description: "The F1 Manager 2024 native API from JavaScript, its events, claims and statuses."
---

# Native capabilities

::: info
This comes with an upcoming launcher version. It isn't released yet, it hasn't been tried in the running game yet, and details can still change. For what works today, see the [current docs](/f1-manager-2024/addons/).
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
| `std.tracks.status`, `.added`, `.list`, `.allowed(id)` | [`track.slots`](/f1-manager-2024/std/native#track-slots) |

`career.export()` gives the live career as `{ size, bytes }` in base64, and `import` takes the same. `mode` is `"live"` or `"reload"`. `save` and `load` use slots of their own, never the player's saves (`name`: a-z, 0-9, `_`, `-`, up to 32).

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

The DLL serves methods under the addon's id and sends events. See [Native plugins](/f1-manager-2024/preview/native-plugins) for the C++ side.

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

The claim ends when the holder releases it or its connection closes.

```js
await std.native.release("career.flow");
```

`std.flow.release()` lets a held Continue go. It doesn't give up the claim.

In a multiplayer room, the capabilities the room covers belong to the room. Only the addons the room was started for and the launcher can change the game through them.

## Statuses

| Status | Meaning |
|---|---|
| `ok` | Done |
| `unavailable` | It can't run here: the game build, a conflicting mod, or no connection. `reason` says which |
| `busy` | Not now: a day is advancing, a save or loading screen is up, or another addon holds it. Try again later |
| `refused` | Not allowed: a bad argument, a room's rule, or an order the game would refuse |
| `failed` | It ran and failed. `reason` has the detail |
