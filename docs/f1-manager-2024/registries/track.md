---
title: track
description: A track record adds a custom track at an id of its own, built from a stock level with its own layout, name, laps, minimaps and art. The standard library builds the level, the race data, the database rows, the strings and the images.
---

# track

A `track` record adds a custom track at an id of its own, next to the game's 26 tracks. A track never takes a stock track's place. The launcher builds everything the game needs from it at **Play**, from your own copy of the game: the level of its `base` track under the track's own name, the race line, the track's race data, its `Races_Tracks` and `Races_Templates` rows, its names in the game's own text and as `string` records, and the images for its art.

```json [registry/track.json]
{
  "records": [
    {
      "registry": "track",
      "key": "bahrain-reverse",
      "data": {
        "slot": "new",
        "id": 43,
        "base": "bahrain",
        "layout": "reverse",
        "name": "Bahrain Reverse",
        "race_name": "Bahrain Reverse Grand Prix",
        "country": "Bahrain",
        "city": "Sakhir",
        "translations": {
          "de": { "name": "Bahrain Rückwärts", "race_name": "Großer Preis von Bahrain Rückwärts" }
        },
        "laps": 57,
        "length_km": 5.412,
        "minimap": {
          "small_light": "art/minimap-small-light.svg",
          "small_dark": "art/minimap-small-dark.svg",
          "medium": "art/minimap-medium.svg",
          "large": "art/minimap-large.svg",
          "large_dark": "art/minimap-large-dark.svg",
          "minimap": "art/minimap.svg",
          "sectors": "art/minimap-sectors.svg",
          "speed": "art/minimap-speed.svg",
          "background": "art/minimap-background.svg"
        },
        "art": {
          "thumbnail": "art/thumbnail.png",
          "header": "art/header.png",
          "loading": "art/loading.png",
          "flag": "art/flag.svg"
        },
        "db": { "PitLaneTimeLoss": 22, "SafetyCarChance": 0.71 }
      }
    }
  ]
}
```

`slot`, `base` and `name` are required. Every other field left out takes the base track's value.

- **`slot`**: `new`, which gives the track an id of its own. A stock track's key (`sochi`, `paul_ricard`, `imola` and the rest) is refused: an addon that names one has to be updated. See [Ids](#ids).
- **`id`**: the id the track would like: 27, or 29 to 127. Optional. See [Ids](#ids). The game knows an id from 29 up only through Swofty Std native's [`track.slots`](/f1-manager-2024/std/native#track-slots), which the launcher arms for any build that has such a track: the addon needn't list it in `native`. Where the game's build can't take it, the track is [left out](#at-play) and **Play** goes on.
- **`base`**: the stock track whose level the track is built from: scenery, cameras, crowds and lighting. Its race data, database row, weather and art are the defaults. No game file ships in the addon.
- **`layout`**: the race line. `"base"`, the default, keeps the base track's. `"reverse"` drives it the other way round: start and finish, corners, braking, pit lane, DRS zones, sectors and grid. A path names a file in the addon: a `.json` [line file](#line-files), or a `RaceSimTrackComponent` export's bytes.
- **`cameras`**: a `.json` [cameras file](#cameras-files) in the addon placing the race view's cameras on the track. Left out, the base track's cameras stay where they are, each on its stretch of the slot's line.
- **`name`**: the track's name, wherever the game shows one (`TRACK_NAME_<id>`).
- **`race_name`**: the Grand Prix name (`RACE_NAME_<id>`), `<name> Grand Prix` unless given.
- **`country`**, **`city`**: shown with the track (`TRACK_COUNTRY_<id>`, `TRACK_CITY_<id>`). Left out, the base track's show.
- **`translations`**: the names in other languages, by the game's culture code: `de`, `es`, `es-MX`, `fr`, `it`, `ja`, `nl`, `pl`, `pt`, `ru`, `tr`, `zh-Hans` or `zh-Hant`. Each takes `name`, `race_name`, `country` and `city`. A language or a name left out shows the English one.
- **`laps`**: race laps, 1 to 200. **`length_km`**: the lap length the game shows.
- **`calendar`**: `{ "sprint": true }` makes the track's weekend a sprint weekend. The track is never in the calendar new careers start with: the player adds it to a career as a round with the [DB Editor](/f1-manager-2024/guide/db-editor)'s **Calendar**, or puts it on a round with **Put in**. See [Racing a custom track](/f1-manager-2024/guide/tracks#racing-a-custom-track). `replaces` is refused, since a track never takes a stock race off the calendar.
- **`minimap`**: SVGs for the game's track pictures, by variant. A variant left out uses the base track's when the layout keeps its shape. `minimap`, the race view's live map under the car dots, must be framed as the level's `MiniMapComponent` maps the world: with a `layout` line file, the track's level gets a square of its own, turned as the base's, the AI line's `lap` centred across it and 8 % of its side from its top and longer sides (`tools/f1m-ue/minimap.py` draws the picture that way); other layouts keep the base's square. A picture drawn in another frame is one log line at **Play**, and the track stays with the picture as drawn: the car dots then sit off the line.
- **`art`**: `thumbnail` for the track banners, `header` for the large circuit-screen backgrounds, `loading` for the screen shown while the track loads, `flag` for its flag. PNG or SVG; `loading` takes PNG, cropped from its middle to 16:9 (3840x2160). The track gets a loading picture of its own, and the generated pak carries the game's `DefaultGame.ini` with the loading screen's list grown to that id; the stock entries stay as they are. While it does, a `DefaultGame.ini` in another pak (one in `~mods`, say) doesn't apply. Left out, `loading` shows none of its own.
- The flag in game is `art.flag`. Without it, it is the stock flag of `country` when a stock track has one (`Bahrain`, `Japan`, `United States`, `USA`, `Great Britain`, `UK`, `UAE`, ...), else the `base` track's flag.
- The banner and background photos in game are `art.thumbnail` and `art.header`. Without them, they are the `base` track's stock photos. A track with `levels` shows no photo of its own. An outline with no `minimap` SVG is the `base` track's when the layout keeps its shape (a `base` or `reverse` layout without `levels`), else empty.
- A track shows the sun or the moon in its weather as its `base` track does, and the base track's country on Home's race preparation tile.
- The circuit card on **Race Targets** and the car performance screen shows the track's `name`, where the game names a track by its country.
- A track plays the `base` track's race intro and cinematics. With `levels` it plays none, since they are filmed in the base track's scenery, and goes from the weekend straight to the race.
- **`levels`**: scenery the addon brings as cooked levels (an F1 Manager 2024 / Unreal 5.1 IoStore cook) in its `paks/` folder, such as `{ "add": ["/Game/SwoftyTracks/Jerez/Lvl_Jerez"] }`. The track's level streams them in place of the base track's scenery. It keeps the base's lighting levels unless `keep` lists other parts of package names (`[]` keeps none); the base's full-screen map goes, since it draws the base track's outline. A package name is `/Game` followed by segments of letters, digits, `_` and `-` joined by single slashes. When no container in `paks/` holds an added level, the build warns and the slot keeps the base's scenery. A different circuit's scenery needs its own race line too: `layout` naming a `.json` line file. Only the bases built as a World Composition take `levels`: `bahrain`, `jeddah`, `marina_bay`, `yas_marina`, `vegas` and `qatar`. The other stock levels are World Partitions, and a track with `levels` on one of them is left out with a warning.
- **`level`**: a persistent level the addon brings in `paks/`, such as `/Game/Circuits/Sepang/Lvl_Imola`, which the track loads as its own level in place of a copy of the base's. Its scenery, race line and cameras are all in it, so `levels`, `layout` and `cameras` are left out with it, and it plays none of the base's race intro or cinematics. The `base` still gives the race data, database row and the AI's tables. A level no container of `paks/` holds leaves the track out. The launcher writes this for a [track pack it imports](/f1-manager-2024/addons/paks#importing-track-packs).
- **`time_of_day`**: when the track's sessions run. The sky follows their start times and the floodlights their night flags. `"day"` runs them all in daylight: a base raced at night gets Suzuka's start times (practice from 11:30, the race at 14:00), a base raced by day keeps its own. `"night"` keeps the base track's night sessions and times, and on a base raced by day it runs practice 2, qualifying and the race at night at Bahrain's times. Left out, the sessions run when the base track's do. Every World Composition base is raced at night, so a track with `levels` usually wants `"day"`.
- **`db`**: more `Races_Tracks` columns of the track's row, by name, over the base track's values.
- Paths are from the addon's folder.

<!-- TODO(docs): from the track lane's schema (games/f1_manager_24/std/schemas/track.json, 7b01fddf7; translations 647ef6404) and its build (tracks/mod.rs, 165ce988f; past races f33924298; FirstRace from the base 18f5a836d; game text tracks/strings.rs 647ef6404 and db9c51572, English and the player's language: Steam's, else GameUserSettings.ini [Internationalization] Culture or Language, bff17586d). Calendar rule from the lead (2026-12-12): the applier never adds a race (the 25th-race crash, notes/track.md). swofty's decision (2026-12-13): our track addons take their own slot with no `calendar`, and players swap tracks into a career with the DB Editor (Bahrain Reverse 0.1.4, Saudi Reverse 0.1.1). In game: track run 20261212-115811-track, proof/track/06-15 (a new career races Bahrain Reverse as round 1 on the reversed layout, from Saved/Paks). That run's leftovers have fixes in code, not yet proven: the calendar panel and mail's stock Sochi strings (Volta.locres), the bottom bar's flag and countdown (uicore b44bfb4c5 holds each view's app until the records apply), First Grand Prix 2014 (Sochi's; 18f5a836d). Flag order from uicore core/std/images.js (06aec5a48). The build lines are from the code: replace them with a box build's. -->

<!-- TODO(docs): the picture order (the record's own art, then the base's for a base or reverse layout without levels, then the slot's stock picture, or none at an id of its own: img/none.svg) is uicore ed6e65224 and 1edc1557d (images.customTrack, setNone; photoSourceOf, flagSourceOf in core.js) and the build's pictures() in tracks/mod.rs. 1edc1557d keeps a stock slot's own pictures, so a track in its base's own slot (a night Imola in the Imola slot) shows Imola's. Not proven in game yet. -->

<!-- TODO(docs): the circuit card's name is uicore 41dce2c88 (nameCircuitCards: CircuitSuitabilityInfoPanel's TRACK_COUNTRY_<id> swapped for TRACK_NAME_<id> during its render, for every track record's id the core allows; the 2 s early hold for the native hello and StageManager in internals.md is the same commit; its redraw count there is made up). Not proven in game yet. -->

<!-- TODO(docs): the base track's sun or moon and country are the uicore lane's std/tracks.js (d5f1102c7: takesBase, installStageManager for StageManager.isNightTimeSession, installTrackUtil for TrackUtil.getTrackName), green in the core harness (out16, out17), not proven in game yet (uicore run8 queued). The night check follows `time_of_day` (std/tracks.js nightBaseOf). Ids 27 and 29 up and the Tracks page's "(off: needs Swofty Std native's track.slots)" now apply, since tracks at an id of their own are built (tracks::NEW_SLOTS on). -->

## At Play

The build log names each track it builds, and the game's text it changes:

```text
track names in en; a language switch takes effect at the next Play
track: twilight.f1m-bahrain-reverse/bahrain-reverse "Bahrain Reverse" in the new_43 slot, built from bahrain (driven the other way)
files: F1Manager24/Content/Localization/Volta/en/Volta.locres
```

The names go into the game's own text in English and in the game's language: the one picked for it in Steam, else the one in the game's own settings. The inbox, the calendar and the screens drawn before Swofty Std starts read that text. After a language change, press **Play** again. When the game's text can't be changed, the build warns, and those places show the slot's stock names:

```text
track names: the game's own text keeps its names, so its mails and some screens show the stock names: <error>
```

A track that can't be built is left out with a warning, and the game keeps its own:

```text
yourname.tracks: registry/track.json: track imola-classic is left out: calendar.replaces would take a stock race off the calendar, which a track no longer does
yourname.tracks: registry/track.json: track sochi-night is left out: this track needs an update: it takes the game's own sochi slot, and a track only adds a track of its own id now
```

On a copy whose game build can't take an id of its own (Swofty Std native isn't installed, the build's `track.slots` isn't available, or the community multiplayer mod is in the game folder), the build leaves those tracks out with one log line and **Play** goes on:

```text
tracks left out, not available on this game build: Jerez (pajko.f1m-jerez, id 36): <why>
```

A track with `levels` gets a second line:

```text
track: pajko.f1m-jerez/jerez streams /Game/SwoftyTracks/Jerez/Lvl_Jerez in place of the bahrain scenery, keeping its levels named Lighting_High, Lighting_Mobile
```

When the game's cinematics can't be read, the build warns and the tracks still build:

```text
tracks with an id of their own go from the weekend to the race without the race intro: <error>
```

A track with `time_of_day` says so:

```text
track: pajko.f1m-jerez/jerez runs its sessions in daylight
```

A track with `art.loading` says so, and at an id of its own names its place in the loading screen's list:

```text
track: yourname.tracks/imola-night shows art/loading.png while it loads
track: swofty.f1m-hanoi/hanoi shows art/loading.png while it loads (the loading screen's picture 31)
```

## Line files

A line file is the race line for `layout`: an AI line in the level, for a track with scenery of its own. The build works the game's race line out from it and the base track's own line.

```json [layout/jerez.json]
{
  "lap": [[41250, -1830, 120], [43900, -1710, 118], [46200, -2950, 117]],
  "pit": [[38400, -2600, 121], [44100, -2550, 119]],
  "start": [40100, -1880, 120],
  "widths": [[6, 6], [6.5, 6], [7, 6]],
  "runoff": [[7.1, 8.3], [0, 12], [9, 4.5]],
  "corners": [{ "turn": 1, "at": 312.5 }],
  "from_shape": true
}
```

- Points are centimetres in the level. `lap` runs round the lap in driving order, `pit` from where the pit lane leaves the lap to where it joins it again. `start` is the start line, and the finish line too unless `finish` is given.
- Per lap point, each optional: `widths` (metres either side, inside then outside), `runoff` (inside then outside, metres from the track's edge to the first barrier or wall: 0 is a wall at the edge, at most 20), `offsets` (dynamic line offsets in metres) and `kerbs` (high risk kerb flags). A list has one entry per lap point.
- Marks, each optional: `finish`, `grid`, `garages`, `pit_stops`, `sectors` and `drs` (each zone's detection point, start and end). A mark left out goes where the base track has it, by share of the lap or the pit lane.
- `offsets` and `kerbs` left out come from the base track by share of the lap. `"from_shape": true` works them out from the line's own shape and widths instead.
- `"thinning": 2` picks the points a dense line keeps by the curve the game drives and the `widths`, so the car stays closer to `lap`, sideways and in height. It needs a launcher that knows it. Left out, the older rule applies.
- `runoff` left out is the stock tracks' usual away from the streets. The base track's barriers are left out, and a dense line is thinned to the stock lines' density.
- `corners` are the real circuit's turns in lap order from turn 1, with `at` in metres along `lap` from the finish line to the turn's apex. The line then has one corner per turn, numbered as the circuit numbers them, in place of one per bend worked out from its shape. Speeds, braking and corner types still come from the shape.

The game hangs loading a race line of more than 200 nodes, so the build leaves such a track out. A line file that doesn't add up does the same:

```text
yourname.tracks: registry/track.json: track jerez is left out: layout/jerez.json: the race line has 214 nodes (178 lap, 36 pit lane), and the game hangs loading a line with more than 200 (stock lines have at most 153)
yourname.tracks: registry/track.json: track jerez is left out: layout/jerez.json: the AI line has 2 runoffs for 3 lap points
yourname.tracks: registry/track.json: track jerez is left out: layout/jerez.json: the AI line's corners are turns 1, 2, 3 and on in lap order, and corner 4 is turn 5
```

The build line names the file:

```text
track: yourname.tracks/jerez "Jerez" in the new_60 slot, built from bahrain (the line in layout/jerez.json)
```

<!-- TODO(docs): from the track lane's generator (tracks/generate.rs: Splice, Cut, AiLine, from_ai, number_turns, fits) and schema (games/f1_manager_24/std/schemas/track.json layout), feat 3fa07fbff: runoff and the barriers left out 04d04eed0, from_shape 68922c3e9, corners cadac4e13 (port-prod-1). The Jerez gate (track run 055220, port-prod-2's Jerez line file with runoff from tools/f1m-ue walls.py, plain generator, cadac4e13's CLI) raced 33 laps at 16x with no DNF; the lead calls generated lines race-ready. from_shape and corners have no race of their own. The cuts form (`{ "cuts": [{ "from", "via", "to" }], "pit_exit" }`, a layout on the base's own roads; error `cut 2 overlaps another`) is held out of the page: two cut layouts of Bahrain (ids 29, 30) hung at weekend load (GameThread spin) in track's runs 061211 and 065227. The lead first suspected fewer corners than the base (a cut layout 10, Bahrain 15). The minimap bullet's framing covers a cuts file's line too (port-prod-1 a4a28c912: "the lap (an AI line's `lap`, or the line a file of `cuts` builds)"). Port-ue found the cause in ecb354b3e: the base's cameras pointed past the cut line's nodes (the cut layouts' hang), and the build now maps them onto the slot's line and refuses a level that still points past it. Put the cuts back in both places once a cut layout is proven in game with ecb354b3e. Coordinates in the examples are made up. tools/f1m-ue/line.py writes AI line files from a converted track (--walls for runoff): document it if it becomes an author tool. -->

<!-- TODO(docs): the race intro on a new id is track d0068b11c (assets::cinematics, tracks::cinematics: the base's PerTrackWeekendFlowCinematics and PerTrackReactionCinematics entries for every new-id track without levels), re-applied in feat as 76f92b687. Proven in track's run 20261213-065227: Bahrain Reverse at id 29 played the intro (the garage scene, the title card "RACE | BAHRAIN REVERSE 29 | BAHRAIN", SKIP), raced 33 laps and the career advanced. A new id with levels (no intro) has no run of its own. -->

## Cameras files

A cameras file places the base level's race view cameras on the track. The base's cameras take its shots in turn, group by group: main, optional, static, pit, start, wire, helicopter.

```json [cameras/jerez.cameras.json]
{
  "main": [
    { "name": "jer_rc_020", "at": [-7459.4, -8941.0, -2307.5], "look": [-9114.8, -8777.6, -2404.5], "from": [890.6, -13348.1, -2530.0], "to": [-19077.3, -4128.3, -2160.1] }
  ],
  "statics": [{ "at": [-6200.0, -10400.0, -1900.0], "look": [-9114.8, -8777.6, -2404.5], "from": [890.6, -13348.1, -2530.0], "to": [-19077.3, -4128.3, -2160.1] }],
  "start": { "at": [1500.0, -14200.0, -2300.0], "look": [890.6, -13348.1, -2530.0], "from": [-300.0, -13000.0, -2530.0], "to": [890.6, -13348.1, -2530.0] },
  "wire": { "from": [890.6, -13348.1, -2530.0], "to": [-7459.4, -8941.0, -2400.0] },
  "helicams": [{ "at": [-9000.0, -20000.0, 6000.0], "start": [890.6, -13348.1, -2530.0], "tangent": [-1.0, 0.4, 0.0] }]
}
```

Jerez's file has 17 `main`, 17 `optional`, 8 `statics`, 6 `pit` and 9 `helicams`.

- Points are centimetres in the level, the same frame as a [line file](#line-files).
- A shot stands at `at` and looks at `look` first. It covers the line from its point nearest `from` to its point nearest `to`. `name` is optional.
- `main`, required: shots in driving order that cover the lap between them.
- `optional`: second shots over stretches of the lap. `statics`: fixed shots, looking at `look` the whole time. `pit`: shots over stretches of the pit lane. `start`: the race start's shot.
- `wire`: the stretch of straight the base's wire camera runs along.
- `helicams`: where the helicopter flies to (`at`), from which point on the lap (`start`), and its direction there (`tangent`).
- A key the file doesn't know is refused, and so is an empty `main`.

`tools/f1m-ue/cameras.py <cameras export> <line.json> <out.json>` makes one from a port's F1 25 camera export.

Without a cameras file, each of the base's cameras keeps its place, and its stretch of the line moves onto the track's line: by place on the base's own scenery, by share of the lap under scenery of the addon's own (`levels.add`).

The game hangs loading a weekend whose cameras point past the race line's nodes, so the build checks every level it changes and leaves such a track out:

```text
yourname.tracks: registry/track.json: track jerez is left out: cameras/jerez.cameras.json: cameras.main is empty
yourname.tracks: registry/track.json: track cutdown is left out: the level's cameras point past its line's 72 lap and 17 pit nodes, which hangs the weekend load: C1 covers 106..1, …
```

The build line:

```text
track: yourname.tracks/jerez places its cameras from cameras/jerez.cameras.json
```

A track with `levels` has no map view yet: at 16x, and with the camera toggle, the race view's map view shows the cars over the sky. It uses a miniature level of the track, which ports don't have.

<!-- TODO(docs): from port-ue's ecb354b3e (tracks/cameras.rs: Cameras, Shot, Stretch, Helicam, problem, place, check, Rule::Position/Share; tracks/mod.rs cameras_file and level(); schema `cameras`), in feat at 3227bf06d. Proven in game on Jerez (port-ue). The map view note is port-ue's. The main shot jer_rc_020 and the counts are Jerez's real file (port-ue, cameras/jerez.cameras.json from cameras.py); the other shots in the example are made up. The refusal is what a cut layout of Bahrain (72 lap + 17 pit nodes) would print unmapped: stock Bahrain has 108 lap + 17 pit, C1 covers 106..1 through the finish line and the pit cameras sit on 109..123; the mapping makes it build. -->

## Ids

::: warning Not switched on yet
The released launcher doesn't give out ids yet. A track gets only the `id` it declares, and of two tracks with one id only one is built, chosen by the [conflict rule](/f1-manager-2024/std/conflicts).
:::

The launcher gives each installed track its id and remembers it by `<addon id>/<record key>`, so it stays the same whether the addon is on, off or uninstalled and installed again. No track is left out because another has its id.

- A track gets the `id` it declares when no other track has it. A career that already races that id is then repaired by installing the track.
- Else it gets the lowest free id from 45 up, never one a career save uses.
- Should no id be left, the track is left out with a warning.
- With the environment variable `SWOFTY_F1M_TRACK_IDS=off`, a track gets only the id it declares, and the second of two with one id is left out.

Careers keep their races by the id, so keep the record's key in every version of the addon, and keep an `id` you have published. Another computer can give a track another id when the one it declares is taken there. The published track addons have these, which no other track is given:

```text
29  Bahrain Short        30  Bahrain Shorter
31  Autopolis            32  Sokol               33  Delhi (Buddh)
34  Hanoi                35  Hockenheim          36  Jerez
37  Korea (Yeongam)      38  Nürburgring         39  Sepang
40  Fuji Speedway        41  Adelaide            42  Anderstorp
43  Bahrain Reverse      44  Saudi Arabia Reverse
```

A track races next to the full stock calendar and is in the track picker of **Create a Season**.

`base` is a stock track with a level, by key. Stock tracks have these ids:

| Track | TrackID | Track | TrackID |
|---|---|---|---|
| `albert_park` | 1 | `marina_bay` | 15 |
| `bahrain` | 2 | `suzuka` | 17 |
| `shanghai` | 3 | `hermanos_rodriguez` | 18 |
| `baku` | 4 | `circuit_of_the_americas` | 19 |
| `barcelona` | 5 | `interlagos` | 20 |
| `monaco` | 6 | `yas_marina` | 21 |
| `montreal` | 7 | `miami` | 22 |
| `red_bull_ring` | 9 | `zandvoort` | 23 |
| `silverstone` | 10 | `imola` | 24 |
| `jeddah` | 11 | `vegas` | 25 |
| `hungaroring` | 12 | `qatar` | 26 |
| `spa_francorchamps` | 13 | | |
| `monza` | 14 | | |

`sochi` (16) and `paul_ricard` (8) have a database row and no level: they can't be a `base`.

## Changing a track

Another addon changes a track with a [layer](/f1-manager-2024/std/layers):

```json
{ "registry": "track", "layer": "twilight.f1m-bahrain-reverse/bahrain-reverse", "data": { "laps": 50 } }
```
