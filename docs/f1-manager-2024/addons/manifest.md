---
title: swofty.json
description: The manifest of an F1 Manager 2024 addon. Its id, name and version, compat.game "f1_manager_24" and the Swofty Std it needs, and the entry module Swofty Std starts. Records go in registry/.
---

# swofty.json

::: warning Some fields aren't switched on yet
The released launcher passes over `operations`, `load_after` and `launcher`: an addon that has them installs, and they do nothing. [`conflicts`](#conflicts-and-load-order) works. An addon can't yet count on having the API without a [`native`](#fields) list.
:::

An F1 Manager 2024 addon is a folder or a zip with `swofty.json` at its root, its records in `registry/`, its entry module and assets in `ui/`, and prebuilt paks in `paks/`. Each folder is optional.

```text
yourname.race-pack/
├── swofty.json
├── icon.png
├── registry/                 records: see Records and registries
│   ├── tracks.json
│   └── elements.json
├── ui/                       laid over the game's UIGameface/
│   └── swofty/addons/yourname.race-pack/
│       ├── main.js
│       ├── main.css
│       └── img/logo.svg
└── paks/                     prebuilt Unreal pak files
    ├── RacePack_P.pak
    ├── RacePack_P.utoc
    └── RacePack_P.ucas
```

```jsonc [swofty.json]
{
  "id": "yourname.race-pack",                        // letters, digits, '.', '-' and '_'
  "name": "Race Pack",
  "version": "1.2.0",
  "author": "Your Name",
  "description": "A broadcast tower, a reversed Bahrain and a livery pack.",
  "license": "MIT",
  "compat": { "game": "f1_manager_24", "std": "^1" },
  "entry": "swofty/addons/yourname.race-pack/main.js",
  "icon": "icon.png",
  "requires": [{ "id": "yourname.fonts", "version": ">=1.0.0" }]
}
```

The comments are for this page; `swofty.json` is plain JSON.

## Fields

- **`id`**: the addon's id. It is its folder name under `$DATA/games/f1_manager_24/addons/`, its folder under `ui/swofty/addons/`, the first half of its records' ids and its tag in the log.
- **`name`**, **`version`**, **`author`**, **`description`**: shown in the Library, Discover and the **SWOFTY** menu. `version` is semver.
- **`compat.game`**: `"f1_manager_24"`. The launcher refuses an addon without it, and an addon for another game: `compat.game f1_25 is not f1_manager_24`.
- **`compat.std`**: the semver range of Swofty Std the addon needs, such as `"^1"`.
- **`entry`**: the entry module, as a path under `UIGameface/`, which is the same as its path under `ui/`. It must be under `swofty/`. Without it, Swofty Std starts `swofty/addons/<id>/main.js` when the addon has that file. An addon with no entry has no JavaScript. See [load(std)](/f1-manager-2024/runtime/).
- **`options`**: still read. Each entry becomes an [`option`](/f1-manager-2024/registries/option) record with its `id` as the key.
- **`icon`**: a png in the addon folder. Optional.
- **`category`**: what the addon is for, one of F1 25's [categories](/reference/addons/manifest#category): `seasons`, `tracks`, `cars`, `helmets`, `shaders`, `career`, `ai`, `performance` or `utility`. The Library groups and filters by it. Discover for F1 Manager 2024 lists **Seasons**, **Tracks**, **Cars**, **Helmets**, **Career** and **Utility**, and hides a category with no addons. Without one, a `track` addon is under Tracks, a `database` one under Career and a `ui` one under Utility. Optional.
- **`native`**: [native capabilities](/f1-manager-2024/std/native) to set up as the game starts, such as `["career.looks"]`. Leave it out: every addon has the whole native API without it, and the launcher adds what a record needs.
- **`requires`**: other addons that must be installed, as `[{ "id", "version" }]`, the same as [F1 25's `requires`](/reference/addons/manifest#requires-conflicts-load-after). Optional.
- **`operations.native`**, **`conflicts`**, **`load_after`**, **`launcher`**: see below. Optional.

## DLLs

```json
{ "operations": { "native": [{ "dll": "native/race_pack.dll" }] } }
```

The launcher places up to eight DLLs with Swofty Std's native core while the addon is on. `dll` is a path inside the addon, and the file must be there. F1 25's `early` and `files` are refused. A DLL is code, so multiplayer rooms need everyone to have the addon.

## Conflicts and load order

```json
{
  "conflicts": [{ "id": "other.race-pack" }, { "id": "other.broadcast-*" }],
  "load_after": ["yourname.fonts"]
}
```

`conflicts` names addons that cannot be on with this one, by id or `*` pattern. Play stops while both are on, and turning one off is enough. F1 25's `touches` is refused.

`load_after` builds this addon after the ones it names, whatever the Library's order says. Addons it does not name keep their places.

## Launcher plugin

```json
{
  "launcher": {
    "program": { "windows": "bin/tool.exe", "linux": "bin/tool" },
    "sections": [{ "id": "items", "title": "Race Pack", "icon": "package" }],
    "imports": ["zip"]
  }
}
```

A program that runs beside the launcher and adds pages to the Library's **My tools**, an importer for dropped files and a `startup` event. It is F1 25's [launcher plugin](/reference/addons/launcher-api), with the same protocol, pages and host calls. [What differs for F1 Manager 2024](/reference/addons/launcher-api#f1-manager-2024) is listed there. `build` is refused.

An addon with `launcher` is installed turned off, since turning it on runs its program.

<!-- TODO(docs): STD.md moves the addon to registry/ records and compat.std; the launcher today still reads kind (ui, pak, database, track: "skin is not a kind of F1 Manager 2024 addon: use ui, pak, database, track"), database/ and track.json, and compat.core. Check what the launch and build lanes keep (kind, compat.core) and drop or restore those fields here. Also where the Library shows an addon's options. -->

The player's option values are in `$DATA/games/f1_manager_24/addon-data/<id>/options.json`.

## Load order

The Library's order is the load order. [Layers](/f1-manager-2024/std/layers) apply in it, it settles [conflicts](/f1-manager-2024/std/conflicts) between records of equal priority, and Swofty Std starts the entry modules in it.
