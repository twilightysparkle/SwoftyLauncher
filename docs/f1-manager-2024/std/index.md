---
title: Records and registries
description: Swofty Std for F1 Manager 2024 is built on records. An addon declares records in registries, such as a track, a database change, a string or a stock element to replace, and the standard library applies them. Most addons need no JavaScript.
---

# Records and registries

**Swofty Std for F1 Manager 2024** (`std 1.0.0`) is built on one idea: an addon **declares records in registries**, and the standard library applies them. A record is a piece of data with a key: a custom track, a change to the game's database, a string, an image, a stock element to hide or replace. The standard library knows how each registry reaches the game. An addon never touches selectors, the game's modules, its live data paths, its paks or its database tables by hand.

## The registry in one example

Monaco Classic makes Monaco 100 laps for new careers, renames the race, gives the track a new banner and hides the team radio in the race view. It is four records and no code.

```text
yourname.monaco-classic/
├── swofty.json
├── registry/
│   └── monaco.json
└── ui/swofty/addons/yourname.monaco-classic/
    └── monaco.png
```

```json [swofty.json]
{
  "id": "yourname.monaco-classic",
  "name": "Monaco Classic",
  "version": "1.0.0",
  "author": "Your Name",
  "description": "A 100-lap Monaco Grand Prix with no team radio.",
  "compat": { "game": "f1_manager_24", "std": "^1" }
}
```

```json [registry/monaco.json]
{
  "records": [
    {
      "registry": "db",
      "key": "monaco-laps",
      "data": { "set": { "table": "Races_Tracks", "where": { "TrackID": 6 }, "values": { "Laps": 100 } } }
    },
    {
      "registry": "string",
      "key": "RACE_NAME_6",
      "data": { "en": "Monaco Classic Grand Prix", "fr": "Grand Prix de Monaco Classique" }
    },
    {
      "registry": "image",
      "key": "track.6.banner",
      "data": { "file": "monaco.png" }
    },
    {
      "registry": "ui.element",
      "key": "race.team_radio",
      "data": { "mode": "hide" }
    }
  ]
}
```

<!-- TODO(docs): the records follow the uicore lane's schemas and the build lane's db schema. Also whether swofty.json keeps "kind". -->

At **Play**, the launcher reads every addon's records, checks them, layers them and writes the result into the game. In game, Swofty Std applies the runtime ones.

## Records

A record file is any `registry/*.json` in the addon, with a `records` list. The files are read in name order. Each record names its `registry`, its `key` and its `data`, an object, and may give a `priority`:

```json
{ "registry": "string", "key": "TRACK_NAME_16", "data": { "en": "Bahrain Reverse" } }
```

- A record's full id is `<addon id>/<key>`, such as `yourname.monaco-classic/monaco-laps`. An addon creates records under its own id only.
- Some registries are keyed by the game: a `string` record's key is the game's localisation key, an `image` record's key an [image key](/f1-manager-2024/catalogues/images) and a `ui.element` record's key an [element key](/f1-manager-2024/catalogues/elements).
- Another addon changes a record with a [layer](./layers). When two records want the same thing, one rule decides: see [Conflicts](./conflicts).
- What only native code can do, such as a track id past the game's own, is a [native capability](./native) the addon lists in `swofty.json`.

## Registries

| Registry | What a record does | Applied |
|---|---|---|
| [`track`](/f1-manager-2024/registries/track) | A custom track in a slot | at Play and in game |
| [`db`](/f1-manager-2024/registries/db) | A change to the game's database, for new careers | at Play |
| [`career`](/f1-manager-2024/registries/career) | A career type, such as a season, with its own database | at Play and in game |
| [`car.look`](/f1-manager-2024/registries/car-look) | How the cars look inside one career type | in game |
| [`race.rules`](/f1-manager-2024/registries/race-rules) | The DRS and ERS rules a race runs under inside one career type | in game |
| [`car.data`](/f1-manager-2024/registries/car-data) | A season's car data assets, made from the player's own game | at Play |
| [`car.wheels`](/f1-manager-2024/registries/car-wheels) | A season's wheels, the game's own meshes reshaped in place | at Play |
| [`movie`](/f1-manager-2024/registries/movie) | Replaces one of the game's videos | at Play |
| [`string`](/f1-manager-2024/registries/string) | Replaces a game string, per language | in game |
| [`image`](/f1-manager-2024/registries/image) | Replaces a game image | in game |
| [`font`](/f1-manager-2024/registries/font) | Adds a font for the addon's CSS | in game |
| [`ui.element`](/f1-manager-2024/registries/ui-element) | Hides or replaces a stock element | in game |
| [`menu.page`](/f1-manager-2024/registries/menu-page) | A page in the SWOFTY menu | in game |
| [`menu.entry`](/f1-manager-2024/registries/menu-entry) | A button in the game's main menu | in game |
| [`option`](/f1-manager-2024/registries/option) | An option the player sets in the launcher | in the launcher and in game |

Every registry has a JSON schema, `games/f1_manager_24/std/schemas/<registry>.json` in the repository. The build checks each record against it. An invalid record is left out with a warning that names the file and the field, and the rest of the build goes on:

```text
yourname.monaco-classic: registry/monaco.json: string RACE_NAME_6 is left out: en is missing
yourname.monaco-classic: registry/monaco.json: db monaco-laps is left out: set.values has 0 fields, fewer than 1
```

A record for a registry this launcher doesn't know is left out the same way, and the rest of the addon applies. New registries come in later 1.x versions:

```text
yourname.monaco-classic: registry/monaco.json: weather RAIN_6 is left out: this launcher doesn't know the weather registry
```

<!-- TODO(docs): the warning text is from the build lane's build/records.rs and build/schema.rs (cdd295669); replace with lines from a build on the box. -->

## Conditions

A runtime record applies only while one of the addon's own options matches, with `when` in its data:

```json [registry/tower.json]
{
  "records": [
    { "registry": "option", "key": "tower", "data": { "type": "toggle", "label": "Broadcast tower", "default": true } },
    {
      "registry": "ui.element",
      "key": "race.timing_tower",
      "data": { "mode": "overlay", "component": "BroadcastTower", "when": { "option": "tower", "is": true } }
    },
    {
      "registry": "ui.element",
      "key": "race.lap_counter",
      "data": { "mode": "hide", "when": { "option": "tower", "not": false } }
    }
  ]
}
```

- **`option`**: an option key of the same addon.
- **`is`**: the record applies while the option equals this value. **`not`**: while it differs from it. A `when` has one of the two.
- `when` can also sit beside `data`, like `priority`. The build moves it into `data`.
- An option changed in game, on the **SWOFTY** menu's **Addons** tab or with `std.setOption`, switches its records at once. One changed in the launcher does at the game's next start. See [Changing an option](/f1-manager-2024/registries/option#changing-an-option).
- A `ui.element` record that switches off brings the stock element back on the game's next draw. A `string`, `image` or `font` record brings back the game's own text, picture or font.
- `string`, `image`, `font`, `ui.element`, `menu.page` and `menu.entry` records take `when`.
- A [`movie`](/f1-manager-2024/registries/movie) record takes `when` too. The launcher reads it at **Play**, and an option changed in game doesn't switch it.

<!-- TODO(docs): from the uicore lane's schemas (d892fc7f3, STD.md line 44) and core/core.js (holds, bind, setOption; 6dd5c3ece). Prove it in game. -->

## Code

Records cover what most addons do. An addon that draws its own interface or reacts to the race adds an entry module with `load(std)`, and its records name the components it exports. See [load(std)](/f1-manager-2024/runtime/).

## Versions

An addon asks for the standard library in `compat.std`, such as `"^1"`. A 1.x version only adds: new registries, new fields, new runtime services. Nothing an addon made for `std 1.0.0` uses goes away in 1.x.
