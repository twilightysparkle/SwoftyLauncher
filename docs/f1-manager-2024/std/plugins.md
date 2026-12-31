---
title: Native plugins
description: A native plugin is a DLL an F1 Manager 2024 addon ships with operations.native. It runs in the game on Swofty Std native, with tables for the career, the race, Unreal objects, native hooks, options, files and added tracks. A whole plugin first, then the build, each table and the threads.
---

# Native plugins

::: warning Not switched on yet
The released launcher doesn't have native plugins switched on yet. It doesn't place an addon's DLL, so nothing on this page works in a player's game today, including the example addon. Don't release an addon that depends on it.
:::

<a href="/f1m-addon-example.zip" download>Download the example addon</a>, with the headers its DLL needs.

A native plugin is your own code in the game: a 64-bit Windows DLL your addon names in `operations.native`. Swofty Std native loads it and hands it the whole API. There is nothing to list and nothing to ask for.

## A whole plugin

This is the example addon. It follows the race leader, hooks one of the engine's functions, and answers a call from the addon's page:

<<< @/../templates/f1m-native-addon/src/plugin.cpp{cpp} [src/plugin.cpp]

<<< @/../templates/f1m-native-addon/swofty.json{json} [swofty.json]

The page asks the plugin over [`std.native`](#calls-from-the-page):

<<< @/../templates/f1m-native-addon/ui/swofty/addons/example.pit-wall/main.js{js} [ui/swofty/addons/example.pit-wall/main.js]

## Build

Unpack the <a href="/f1m-addon-example.zip" download>example addon</a> and build it:

```sh
unzip f1m-addon-example.zip && cd f1m-addon-example
./build.sh
```

`build.sh` runs [zig](https://ziglang.org), which builds a Windows DLL on any system:

```sh
zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Iinclude -shared -s -o native/pit_wall.dll src/plugin.cpp
```

Visual Studio and clang build the same source: a 64-bit DLL, C++23 (`/std:c++latest`), with the example's `include` folder as an include path. The headers are `swofty_f1m/*.hpp`, or all of them with `swofty_f1m/std.hpp`. They stand on a C API, [`swofty_f1m_api.h`](https://github.com/Swofty-Developments/SwoftyLauncher/blob/main/packages/sdk/include/swofty_f1m_api.h), which any language that makes a DLL can use. Both are under the MIT licence. The core knows your plugin by the address a call returns to, so build plain C with `-fno-optimize-sibling-calls`; the C++ headers need no flag.

## Install

```sh
swofty --game f1_manager_24 addons install .
swofty --game f1_manager_24 addons enable example.pit-wall
```

Press **Play**. `native.log` tells whether the plugin loaded, and has its own lines under the addon's id:

```text
plugin 000-example.pit-wall-0.dll: loaded (example.pit-wall 0.1.0)
example.pit-wall: car 14 leads on lap 3
```

An addon ships up to 8 DLLs. Plugins load in the order of their addons. `load` runs once the core is up, on the loader's thread. Return `true`, or nothing, to stay loaded. A plugin that returns `false` or faults in `load` is unloaded, and what it had put in is taken out.

## What a call answers

Every call answers a `Status`, or a `Result` with a value in it. Both are true when the call went through:

```cpp
if (auto lap = object.get<int>("CurrentLap"))
    log("lap " + std::to_string(*lap));
else
    log(lap.status.reason);
```

| Code | What it means |
|---|---|
| `ok` | It worked, or it is queued and answers through its function |
| `unavailable` | This game can't do it: a build Swofty Std native doesn't know, a mod in the way, or a part it didn't find. The reason names it |
| `busy` | Not now: another addon has it (`in use by <addon id>`), the game is saving or loading, or the call is on the wrong thread |
| `refused` | A bad argument, or something the game itself would refuse |
| `failed` | It ran and failed |

## Taking and giving back

Reading never takes anything, so any number of addons read at once. The first call that changes the game through `career.live`, `career.flow`, `career.humans`, `race.control` or `race.puppet` takes that part for your addon. Another addon's call then answers `busy` until you give it back:

```cpp
race::command(car, "pace", swofty::json::Object{{"value", 3}},
              [](Status s, std::string_view) { log(s ? "sent" : s.reason); });
release(SWOFTY_F1M_CAP_RACE_CONTROL);
```

Keep a part only for as long as you need it.

### In a multiplayer room

In a multiplayer room a plugin can only read; hooks and changes are off. They answer `refused` with a reason that starts with `not in a room`, and your addon's own events must start with its addon id and a dot. Handle a refused hook at load and stay loaded, so your addon doesn't show an error in rooms.

## The game

```cpp
if (auto now = state())
    log((*now)["screen"].as_string());
post([] { log("on the game thread"); });
```

`state()` is `{ build, screen, career_loaded, team_id, day, advancing, saving, weekend_stage, in_session }`. `capability("race.control")` tells whether this game can do something, without taking it.

## Events

```cpp
events::on(SWOFTY_F1M_EVENT_DAY_ADVANCED, [](const swofty::json::Value &e) {
    log("day " + std::to_string(e["day"].as_int()));
})->keep();
```

`on` gives a token. The subscription ends with the token, and `keep()` leaves it in for as long as the game runs. Check the result first where the event may be unavailable, as the template does. The names are the `SWOFTY_F1M_EVENT_*` in `swofty_f1m_api.h`.

## The race

```cpp
if (auto frame = race::frame())
    for (const auto &car : *(*frame)["cars"].if_array())
        log(std::to_string(car["position"].as_int()) + ": driver " + std::to_string(car["driver"].as_int()));
```

A `race.tick` event has the same shape. `race::command` gives an order to a car and `race::set_controllers` says who drives it.

## The career

```cpp
career::export_live([](Status s, std::string_view database) {
    if (s)
        storage::write("career.db", database);
});
```

The bytes are the running career's SQLite database. `career::import_live` puts one back, `career::save_slot` and `load_slot` use saves of your addon's own, and `career::hold` keeps the player's Continue until `let_go`.

`import_live` and `load_slot` [back up the player's career first](/f1-manager-2024/std/native#the-players-career-is-backed-up-first). When that fails, nothing is replaced and your callback gets the reason.

::: warning
Not tested during a race weekend yet. Replace careers between weekends.
:::

## Unreal objects

```cpp
if (auto controller = ue::find("PlayerController")) {
    log(controller->path().value_or(""));
    auto pawn = controller->get<ue::Object>("Pawn");
    auto shows = controller->get<bool>("bShowMouseCursor");
    controller->set("bShowMouseCursor", true);
    controller->call("SetIgnoreMoveInput", swofty::json::Object{{"bNewMoveInput", true}});
}
```

Names are Unreal's own, without the `U` or `A` of a class. `"A.B"` is a member of a struct and `"A[2]"` an element of an array.

- **An object is a handle.** Once the engine has destroyed the object, every call on it is refused. Keep handles, not addresses.
- **`get`** reads numbers, bools, enums, names, texts (`FString`), objects, structs and arrays. A value of any other type is `{ "type": "MapProperty" }`.
- **`set`** writes a number, a bool, an enum by its name or number, a name the game already has, a text or an object. It checks the range and the class, and refuses what doesn't fit. Set the members of a struct or an array one at a time.
- **`call`** takes the parameters by name. The answer has `ReturnValue` and the out parameters. A function with a parameter the core can't pass safely, such as an `FText`, a map or a delegate, is refused.
- **`property`** gives the address of a property you read often. It is good until the game thread returns to the engine.

`ue::before` and `ue::after` run around a function:

```cpp
ue::before("/Script/Engine.PlayerController:ClientRestart", [](ue::Object self, const swofty::json::Value &args) {
    return true; // false keeps the function from running
})->keep();
```

They see calls that go through Unreal's `ProcessEvent`: events, Blueprint calls from C++ and network calls. C++ that calls C++ doesn't pass there, and a Blueprint class that overrides the function has a function of its own. For those use a native hook. A handler that reaches its own function again isn't called for that one. A handler that faults is taken out and `native.log` says so.

## Native hooks

```cpp
using GetDay = int (*)(void *self);
static GetDay original;

static int get_day(void *self)
{
    return original(self);
}

mixin::wrap("game.db.get_day", get_day, original)->keep();
mixin::wrap(mixin::sig("48 89 5C 24 08 57 48 83 EC 20 48 8B F9 E8"), handler, original_handler)->keep();
```

A target is a row of Swofty Std native's own database, or a byte pattern. A pattern has to match the game's code exactly once, at the first byte of a function, and `?` stands for any byte. Your handler needs the function's exact signature: nothing can check it for you, and a wrong one closes the game.

Several addons may wrap one function. The highest priority runs first, then the order the addons load in, and `original` goes on to the next. `original` stays good after a hook is out.

A function the core hooks itself is refused, and the reason names it: `the core itself hooks race.sim_step`. Use the event or the call that covers it. `ue.process_event` is refused too: use `ue::before` and `ue::after`.

A native hook runs on whatever thread the game calls the function from, and nothing catches a fault in it. Prefer an event or `ue::before` where one does the job.

## Options

```cpp
const bool on = settings::toggle("log_leader").value_or(true);
const double seconds = settings::number("seconds").value_or(4);
const std::string mode = settings::text("mode").value_or("short");
```

They are the addon's [`option`](/f1-manager-2024/registries/option) records as the player set them. A change in the launcher applies at the next start of the game.

## Files

```cpp
storage::write("laps/monza.json", swofty::json::dump(laps));
const auto text = storage::read("laps/monza.json");
```

The files are in the addon's own data folder, which updates and restores leave alone. A path that leaves the folder is refused. `addon_dir()` is where the addon is installed, to read from only.

## Added tracks

```cpp
for (const auto *t : tracks::all())
    log(std::string(t->key) + " is track " + std::to_string(t->id) + " here, " + t->hash);
```

Another addon's track may have another id in another player's game. For anything two games share, a multiplayer addon above all:

1. Send the track's `key` and `hash`, never its id.
2. In the other game, look it up with `tracks::by_key`. A null pointer means the player doesn't have the track.
3. Compare the `hash`. It covers the track's record and its files, so two games with one hash race the same track.
4. Use that game's own `id` from there on.

`tracks::by_id` gives a null pointer for the game's own tracks, whose ids are the same everywhere.

## Calls from the page

```cpp
bridge::serve([](std::string_view method, const swofty::json::Value &args, bridge::Reply reply) {
    reply.ok(swofty::json::Object{{"echo", args}});
});
bridge::emit("yourname.addon.ready");
```

```js
std.native.call("plugin:yourname.addon", "echo", { n: 1 }).then((a) => std.log.info(a.status, a.result));
std.native.plugin("yourname.addon").on("ready", () => std.log.info("ready"));
```

A plugin serves its addon's id, or a name that starts with it and a dot. A `Reply` can be moved away and answered later from any thread. One that is dropped answers `failed`.

## Threads

| What | Thread |
|---|---|
| `load` | The loader's |
| Events, `post` jobs, `ue` hooks, the functions that queued calls answer | The game's |
| `bridge::serve` handlers | The bridge's |
| `mixin` handlers | Whichever calls the function |

`ue::find`, `all` and every call on an object are for the game thread, and answer `busy` elsewhere. Get there with `post`. Everything else may be called from any thread.

The game draws nothing while your code is on its thread, so return quickly. Searching for an object looks through all of them: keep the handle. Never wait on the game thread for another thread of yours, and don't hold a lock a hook needs while you take that hook out: taking one out waits until it has run.
