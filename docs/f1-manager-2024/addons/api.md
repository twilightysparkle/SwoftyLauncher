---
title: What an addon can do
description: The four parts of the F1 Manager 2024 addon API - records, JavaScript in the game, a DLL and a launcher plugin - with what each is for and where to start.
---

# What an addon can do

::: warning Not switched on yet
The released launcher doesn't have this interface switched on yet. Records and JavaScript work today. A DLL, a launcher plugin and `std.native` without a [`native`](/f1-manager-2024/addons/manifest#fields) list don't, and neither does the example addon. The launcher doesn't give tracks ids or act on `conflicts` yet. Don't release an addon that depends on them.
:::

<a href="/f1m-addon-example.zip" download>Download the example addon</a>, with the headers its DLL needs.

An F1 Manager 2024 addon has four ways to change the game. One addon can use any of them together.

| You want to | Use | Start at |
|---|---|---|
| Add a track, change the database, replace text, images or parts of the interface | **Records** in JSON | [Records and registries](/f1-manager-2024/std/) |
| Draw your own interface, or react to the race and the career | **JavaScript** in the game | [load(std)](/f1-manager-2024/runtime/) |
| Reach the game's own code | **A DLL** | [Your own DLL](/f1-manager-2024/std/native#your-own-dll) |
| Add pages to the launcher, or import files | **A launcher plugin** | [Launcher plugins](/reference/addons/launcher-api) |

Start with records. They need no code, and the standard library keeps them working next to other addons.

## Nothing to ask for

The API is loaded for every addon. There is no permission to request and no list of capabilities to keep in `swofty.json`. This whole addon reads the live race:

```json [swofty.json]
{
  "id": "yourname.pace",
  "name": "Pace",
  "version": "1.0.0",
  "author": "Your Name",
  "description": "Writes the race to the log.",
  "compat": { "game": "f1_manager_24", "std": "^1" }
}
```

```js [ui/swofty/addons/yourname.pace/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";

    exports.load = async function (std) {
        if (!(await std.native.ready)) return;
        std.race.onTick((frame) => std.log.info(frame));
    };
});
```

A part of the API can still be unavailable on a player's game, for example on a build Swofty Std doesn't know. Check [its status](/f1-manager-2024/std/native#std-native) before you rely on it.

## Working next to other addons

- **Tracks** get an id each from the launcher, so two track addons never fight over one. See [Ids](/f1-manager-2024/registries/track#ids).
- **Records for the same thing**, such as one string, follow [one rule](/f1-manager-2024/std/conflicts) that picks the winner.
- **Driving the game** from two addons at once is stopped by [claims](/f1-manager-2024/std/native#claims). The second gets `busy` and the name of the addon that holds it.
- **Addons that can't work together** say so with [`conflicts`](/f1-manager-2024/addons/manifest#conflicts-and-load-order).

## Moving a mod of your own over

A mod that loads its own DLL into the game can become an addon:

1. List the DLL under [`operations.native`](/f1-manager-2024/addons/manifest#dlls). Swofty Std loads it, so the mod needs no loader of its own.
2. Use `std.native` for what it already covers, such as the career, the day advance and the race. Two sets of hooks on the same code break each other.
3. Give your tracks [records](/f1-manager-2024/registries/track) and refer to them by their key. Ids can differ between two players.
