---
title: Track packages
description: A community track package in the EGO GameDatabases Editor format, its manifest.json annotated, how the Simplified Importer turns it into a track addon, and how to check the build.
---

# Track packages

A **track package** is a community track in the zip format made for the EGO GameDatabases Editor. The Simplified Importer turns it into a track addon.

## A track zip in full

```text
testring.zip
├── manifest.json            the track code, name and activation, at the root of the zip
├── testring.erp             the track archive
├── mipmaps/                 optional textures
├── videos/                  optional Bink 2 circuit maps
└── ui/
    ├── images.json          track artwork
    └── minimap.json         minimap placement
```

```jsonc [manifest.json]
{
  "track_code": "testring",            // names the track everywhere: letters, digits, _ and -
  "track_name": "Test Ring",           // optional display fields
  "version": "0.1.0",
  "author_name": "tester",
  "erp": "testring.erp",               // the track archive, relative to the package
  "activation": {
    "copy_from_track": "melbourne",    // the base track whose TrackData rows are cloned in every dataset
    "copy_slot": "melbourne",          // the track whose Track row and resource row are cloned; defaults to copy_from_track
    "overrides": [                     // set path to value on the cloned TrackData rows; datasets limits which
      { "datasets": ["f1_2025"], "path": "TyreData_0.compound_harder", "value": "C3" }
    ],
    "track_overrides": [               // set path to value on the cloned Track row
      { "path": "allow_night_start", "value": "False" }
    ],
    "skip_tables": ["track_trivia"],   // per-track tables where the track gets no row cloned from its base
    "table_overrides": [               // set path to value on the track's own row in a per-track table
      { "table": "tyre_wear_scale_e1ca72", "path": "Softer", "value": "1.2" }
    ],
    "sprint": ["f1_2026"]              // the data sets in which the track's weekend is a sprint weekend; none by default
  },
  "career_only": false,                // true: no Grand Prix or Time Trial box offers the track
  "ers": { "HotLapDeployFactor": 0.7 }, // per-track ERS values written into every 2026 car handling file
  "trackinfo_tiles": "on",             // long tracks only: room for 256 height tiles instead of the game's 100
  "names": {                           // the track's own names in the menus; English where a language has none
    "title": "Test Ring",
    "city_name": "Test Town",
    "gp_long_name_multiline": "Test Ring Grand Prix",
    "gp_long_name": { "eng": "Test Ring Grand Prix", "ger": "Großer Preis von Testring" }
  },
  "video": {                           // optional race maps, relative to this manifest
    "f1": "videos/track_map/testring.bk2",
    "f1_2026": "videos/track_map/26/testring.bk2",
    "f2": "videos/track_map/f2/testring_f2.bk2"
  },
  "copy_directories": [                // source folders in the package and their destination in the game
    { "source": "mipmaps/", "destination": "asset_groups/environment_package/tracks/testring/mipmaps/" }
  ],
  "ui": { "schema_version": 1, "images_file": "ui/images.json", "minimap_file": "ui/minimap.json" }
}
```

See [circuit intro videos](/std/systems/tracks#track-packages) for season choices, naming the F2 venue and showing an opening without a map.

Import it and build:

```sh
swofty mods import testring.zip
swofty build
```

```text
Test Ring is now the addon Test Ring
testring: track data: testring cloned from melbourne in 19 dataset(s): f1, f2, classic, ...
```

The importer turns the zip into the addon `tester.testring` ([The addon's id](#the-addon-s-id)), installs it and turns it on in the active profile. You can also drop the zip on the launcher ([Tracks](/using/mods#tracks)). The addon holds the unpacked package and one op:

```text
$DATA/addons/tester.testring/
├── swofty.json          category Tracks, kind database and erp
├── track/               the unpacked package: manifest.json, testring.erp, mipmaps/, ui/
└── ops/track.json       { "op": "track.add", "source": "track" }
```

`swofty build` activates every `track.add` before the other operations run: activation clones a base track's database rows, installs your track's archive and adds its menu entries ([How tracks are installed](/reference/installing-tracks)).

## How the importer finds a track

- A zip is a track package when it holds `manifest.json` at its root, or holds exactly one zip and no `swofty.json`, `mod.serps` or `F1 25/` folder. A download zip that wraps one package is unwrapped.
- The `manifest.json` needs a `track_code` of letters, digits, `_` and `-`. Without one, the zip imports as an ordinary mod ([`.serps` packages](./serps)).
- The track code becomes the mod's id in the importer's library. When another mod in the library already has that id, the id is `<code>-track`, then `<code>-track-2`. Importing the same track code again reuses its id.
- A track package converts without the game's files.

## The addon's id

The importer asks for the id `mod.<mod id>`. The launcher installs the addon under the first of these ids that no addon other than an import has:

1. `<author>.<mod id>`, when `author_name` is set: `tester` and `testring` give `tester.testring`. The author is lowercased, accents are dropped (`José` gives `jose`), other letters with no plain spelling are left out, and each run of other characters becomes one `-` (`RM Designs` gives `rm-designs`). It is at most 32 characters. An author that gives nothing, or gives `swofty`, `mod`, `local`, `core`, `std`, `imported-mod` or `dbedit`, is skipped.
2. `imported-mod.<mod id>`: `testring` without an `author_name` gives `imported-mod.testring`.

The mod id keeps its library suffix: when another mod in the library has the id `testring`, the track by `tester` gives `tester.testring-track`.

- An import installed before these rules keeps its id, such as `mod.testring`, and importing it again replaces it in place.
- Importing a track again replaces the addon the last import made, under the same id.
- A zip with a `swofty.json` installs as an addon under that file's `id` ([Install an addon](/using/addons#install-an-addon)), not through the importer.
- Discover never updates an import, even when an addon in it has the same id. It doesn't install over one either: remove the import on the **Addons** page first. The import's row on the **Addons** page shows **Kept separate**, and the button in Discover reads **Your import v1.0.0 has this id**.
- An import and an addon from Discover that add the same track code can both be installed. A build with both on stops: `track testring is added by both imported-mod.testring and mod.testring; turn one of them off on the Addons page`.

## The manifest

- `activation` needs `copy_from_track`, `copy_slot` or both, each naming a stock track. Without `copy_from_track`, `copy_slot` is the base track.
- An override `path` is relative to the row. A segment of it can name a sub-row by number (`TyreData_0`), every sub-row (`TyreData_*`) or the one sub-row whose field matches (`Name[field=value]`, as in [Selecting rows](/reference/ops/database#selecting-rows)). A selector that matches more than one sub-row fails the build.
- An added track runs normal weekends: its `weekend_format` is `default` in every data set, also when its base is a sprint weekend (Zandvoort in `f1_2026`). `sprint` lists the data sets in which it is a sprint weekend instead. The 2023 to 2025 seasons read the `f1` data set and 2026 reads `f1_2026`; a data set where the base track has no weekend format takes its parent's (`f1_2026` from `f1`), and the build warns when `sprint` names one:

```text
mytrack: sprint f1_2025: mytrack has no weekend format in that data set, so it takes its parent data set's
```

- An override `value` is a string, such as `"1.55"` or `"64,64,64"`. A JSON number is also accepted and written as its text: `1.55` sets `"1.55"`.
- An added track gets a row cloned from its slot track, or its base track, in each per-track table ([How tracks are installed](/reference/installing-tracks#the-database)). So a track on the Spa slot shows Spa's trivia. `skip_tables` names the tables where it gets no row: `track_trivia` (trivia), `replay_hero_shots` (replay hero cameras), `specialist_track_data_91e0d1` and `specialist_track_data_ed5bc1` (specialist objectives), `tyre_wear_scale_e1ca72`, `tyre_wear_scale_070c09` and `tyre_wear_scale_2d566a`, `pp_tyre_wear_4c25f0` and `pp_tyre_wear_7b6f82` (practice tyre wear), `pp25_*` and `pp26_*` (practice programmes), `pit_spline_generation` and `pit_track_slide`. Leave a table out only when you know the game copes without the row: stock F1 25 has trivia for 32 tracks and per-race DNFs for 44, so some stock tracks run without trivia. `canned_dnfs` can't be left out, as the game reads it for every track without checking; the build clones it anyway and warns:

```text
mytrack: canned_dnfs: mytrack still gets a row cloned from spa; the game reads this table for every track without checking, so skip_tables can't leave it out
```

- `table_overrides` set a `path` on the track's own row in the per-track `table`, with the same path rules as `overrides`. Trivia rows are `TrackTriviaTrivia_<n>.trivia`, each holding a text key such as `lng_track_trivia_1_bahrain_1`; `TrackTriviaTrivia_*.trivia` sets them all. A table the track has no row in, or a path with no field, warns and changes nothing. A track code that already has a row (`bahrain24`) keeps it, and `table_overrides` apply to that row.
- Keep every path in the package inside the package.

A build leaves out a package with neither `copy_from_track` nor `copy_slot`, or with a `manifest.json` that doesn't read, and builds the rest of the profile. It warns:

```text
Portimao (imported-mod.portimao): track Portimao is left out; its manifest.json doesn't say which track it replaces or copies. Import a fixed version, or ask its author for one
```

A race weekend set to a track the build leaves out races at its stock track again, with a warning. Importing or installing such a package shows the same warning, and the **Addons** page marks its addon **Track left out**.

A build also checks every record that names a track by its code: race weekends, track settings, the content sets' track lists and the game modes' left-out tracks. A record an addon sets to a track the build doesn't hold, such as a DB Editor change made while a track addon was on, gets its stock track back, and a list drops the track. The build warns, naming the addon that set it and the track addon to turn on:

```text
My Calendar sets race weekend bahrain to istanbul_park, which is off: turn Istanbul Park on; until then this build puts back bahrain
```

A record the game doesn't ship, such as a race weekend an addon adds, keeps its track, and the warning says to change it in DB Editor.

For every table, archive and menu change made during activation, see [How tracks are installed](/reference/installing-tracks).

## The track's name

Menus read `TrackNameData_0.title` and the other `TrackNameData_0` fields on the cloned `TrackData` rows, so they show the base track's names until you override them. A track package carries no text, so point each field at a stock language key with an `activation.overrides` entry:

```json
{ "path": "TrackNameData_0.title", "value": "lng_track_jpn_gp_title_short" }
```

To give the track names of its own, list them under `names` in the manifest. Each key is a `TrackNameData_0` field: `title`, `country_name`, `circuit`, `city_name`, `city_name_short`, `gp_long_name`, `gp_long_name_multiline`, `gp_long_name_multiline_previous`, `gp_short_name` or `acronym_name`. Its value is one text for every language, or an object of texts by language code that holds `eng`:

```json
"names": {
  "title": "Test Ring",
  "country_name": { "eng": "Germany", "ger": "Deutschland", "fre": "Allemagne" }
}
```

- Each field gets a language key of the track's own, `lng_swofty_track_<code>_<field>` (`lng_swofty_track_testring_title`), and the cloned `TrackData` row in every dataset points that field at it, over an `activation.overrides` entry for the same field. Fields `names` leaves out keep the base track's names, or your overrides.
- The key gets a string in each of the game's languages (`bra`, `dut`, `eng`, `fre`, `ger`, `ita`, `jap`, `mex`, `pol`, `spa`, `zhs`) and in any other code you name. A language without a text of its own gets the English one.
- The strings are `lang.default`s: an addon's `lang.set` for the same key and language wins, whatever the load order.
- The build prints `testring: 2 own name(s) from its manifest in 22 language string(s)`.
- A field that is no `TrackNameData_0` field, a name without an English text, or a language code with anything but lowercase letters makes the manifest invalid, and the build leaves the track out.
- Without the in-game loader the strings can't reach the game: the build warns, and the track shows its base track's names.

A data addon with `track.add`, `lang.set` and `db.set` can still name the track itself ([A track with its own name](/reference/data/track-names)).

## Using the package elsewhere

The package is the EGO GameDatabases Editor format, so the same zip also installs with the editor. `copy_slot` needs editor 1.6.1 or later. Neither way replaces a stock track: `copy_slot` adds a new track id, and a package with the track code `bahrain24` fills the game's empty `bahrain24` slot.

The editor adds no text, so a new language key such as `lng_my_track_title` shows no name there. For a package that shows a name in both, set `TrackNameData_0.title` to a stock key, such as the base track's own, in `activation.overrides`, and the track's own name in `names`: the editor reads the override, and Swofty's `names` wins over it.

## Racing line and other binary XML

The track archive's AI racing line, AI brake settings and splines hold binary XML with string stats beside it ([Binary XML with stats](/reference/ops/erp#binary-xml-with-stats)). When those stats don't match the data, the build writes new stats into the track archive it installs and prints:

```text
testring: fixed the size headers of 1 AI racing line(s) in Test Ring so F1 25 reads them safely
```

When the data starts as binary XML but doesn't parse, the build stops, and Play doesn't start:

```text
Test Ring would crash F1 25: its testring_ai_track.aispline doesn't match the size header the game reads with it, and the launcher can't read the file to fix the header. Turn Test Ring off in this profile, and set any race weekend that uses it back to another track.
```

Export the archive from a tool that writes each resource's stats from its own data, so the package works with other tools too.

F1 25 crashes when an AI car drives a route of the racing line, often the pit lane, on which the passing space never changes from one gate to the next. The build moves one white line on such a route and prints:

```text
testring: fixed the AI pit lane of Test Ring so F1 25 doesn't crash when an AI car drives it
```

A pit lane whose white lines vary along its length, as at the stock tracks, needs no change.

When the racing line breaks one of the rules below, F1 25 can't load it and crashes as a session on the track loads or starts. The build stops on such a racing line, and Play doesn't start. Gates count in file order from 0.

- The racing line is a `<track>` with all seven lists: `gates`, `links`, `routes`, `brake_lines`, `corner_start_lines`, `corner_end_lines` and `retire_lines`. A list can be empty.
- Every link has an `id`, and its `from_gate` and `to_gate` are gates of the track: 0 to the number of gates minus 1.
- Every route has a `type`, `from_route` and `to_route` of `track` or `pit`, and a `from_link` and `to_link` with at least one link id between them.
- Every brake line, corner end and retire line has an `id` and a `gate_id` of 0 to the number of gates minus 1.
- Every corner start has an `id` and a `gate_id` of 1 to the number of gates minus 1, and so has its `pair_id` when it has one. Gate 0, the first gate of the lap, can't start a corner.
- Every retire line has `x`, `y`, `z` and `side`.
- Every gate's `position` and `normal` values and waypoint `length` values are usable numbers: not `nan` or `inf`, and no further from zero than 1,000,000. F1 25 never finishes loading a session on a line with one that isn't.

The build names the first line that breaks a rule and counts the rest:

```text
Test Ring would crash F1 25 when a session on it starts: the game can't load the AI data in its testring_ai_track.aispline, because corner start 12 starts at gate 0, the first gate of the lap, where no corner can start. Ask the track's author to fix it. Turn Test Ring off in this profile, and set any race weekend that uses it back to another track.
```

## Limits the build warns about

Some limits of F1 25 come from reading the game's code rather than from a crash seen in game, or matter only for some players. The build doesn't stop on them. It warns, names the track and says what to change, and builds the track as it is. A track within every limit gets no warning.

- **Waypoints per AI gate.** The game reads at most 9 waypoints per gate of the racing line, one of each type from `left_racing_limit` to `right_run_off`, with ids 0 to 8 in that order. Five or more are fine: the game fills in the missing ones. A gate with more waypoints, an id past 8, ids out of order or another type stops the game loading the AI data there:

  ```text
  testring: Test Ring's AI racing line has more waypoints than F1 25 reads: gate 3 has 10 waypoints. The game reads at most 9 waypoints per gate, one of each type from left_racing_limit to right_run_off, with ids 0 to 8 in that order, and stops loading the AI data at a gate with others, so a session on Test Ring can crash as it loads. Ask the track's author to fix it.
  ```
- **Fewest waypoints per AI gate.** A gate needs its first five waypoints, up to `racing_line`. With fewer, the game reads past the end of the gate's list:

  ```text
  testring: Test Ring's AI racing line has gates with fewer than 5 waypoints: gate 3 has 4. F1 25 fills in missing waypoints only after the first 5, so a session on Test Ring can hang or crash as it loads. Ask the track's author to fix it.
  ```
- **Detail of older collision tiles.** For collision tiles in the older format (version `0x20002`), the game builds the list of triangles per spot itself as it loads. It can use at most 131,072 bytes of that list per tile and 255 triangles per spot. Past the first limit it reads wrong data, so cars there can lose their position and the game can crash. Past the second, some ground or walls can be missing. The fix is to split the tile, or the spot, further.

  The launcher can mend such tiles in the copy it builds. That is off by default, as no mended tile was driven on in the game yet. To turn it on, set `SWOFTY_TRACK_TILES` to `1` under `"env"` in `"launch"` in `$DATA/config.json`, then build again. `SWOFTY_TRACK_TILES=1` in the launcher's own environment does the same when `config.json` doesn't set it. It joins neighbouring spots until the list fits and divides spots with too many triangles. The triangles and their materials don't change, and the track's own files stay as they are:

  ```text
  testring: mended 1 collision tile(s) of Test Ring that F1 25 would read wrong, without changing the ground or walls: qt_10.vcqtc
  ```

  The build warns about the tiles it doesn't mend, and about tiles past 90 % of the first limit, which still work:

  ```text
  testring: Test Ring has collision tiles too detailed for the older tile format they are in: qt_10.vcqtc (132480 bytes). F1 25 can use at most 131072 bytes per tile and reads wrong data past that, so cars there can lose their position and the game can crash. Ask the track's author to split these tiles into smaller ones.
  ```
- **Marshal light zones.** The game copies every `marshal_light_zone` of the track markup into a list of 21 in its UDP telemetry session data, so zones past 21 overwrite the session fields after that list, which telemetry apps then read wrong:

  ```text
  testring: Test Ring has 22 marshal light zones (marshal_light_zone in its track markup), and F1 25 copies them all into a list of 21 in its UDP telemetry session data, so the zones past 21 overwrite the session fields after that list. Ask the track's author to merge neighbouring zones into 21 or fewer.
  ```

The build measures the lap along the racing line's `track` route, from gate to gate, and compares it with the `length_metres` of the base track's `tracks.Track` row. Two values a track takes from its base don't scale with the lap:

- **ERS harvest limit.** A rule of thumb, not a game limit: a lap needs about 1.69 MJ of harvest per km, and never less than 7.5 MJ. The build warns when the manifest's `ers.HarvestLimitMGUK` is below that, or when the manifest gives none and the lap is at least 1.5 times the base track's, so the cars keep the base track's limit ([ERS](/reference/installing-tracks#ers)):

  ```text
  testring: Test Ring's lap is 25.38 km, 5.2 times imola's 4.91 km, and its manifest sets no ers.HarvestLimitMGUK, so the cars keep imola's harvest limit. A rule of thumb, not a game limit: a lap needs about 1.69 MJ of harvest per km, and never less than 7.5 MJ; set it to 42.89 MJ or more.
  ```
- **AI difficulty lap times.** The cloned track row keeps the `ai_track_difficulties` lap times of the track it is cloned from (`copy_slot`, else `copy_from_track`). When the lap is at least 1.5 times that track's and no `track_overrides` path sets an `ai_track_difficulties.<vehicle package>.time`, the build warns:

  ```text
  testring: Test Ring's lap is 25.38 km, 4.7 times bahrain's 5.41 km, but its manifest's track_overrides set no ai_track_difficulties times, so the AI difficulty levels are matched to bahrain's lap times. Set ai_track_difficulties.<vehicle package>.time in track_overrides to this track's lap times.
  ```

More than 256 AI markers on one channel of a lane, which a very long track can reach, no longer crash the game: the in-game core's AI marker cap guard handles them, so the build doesn't check for them.

## Check the build

```sh
python3 tools/map_check.py <overlay folder> --game <game folder> --maps "$DATA/addons"
```

Use the folder `swofty build` printed under `$DATA/cache/overlay/<profile>/<buildhash>/` for `<overlay folder>`. `map_check.py` reads that folder's `plan.json` and the track packages under `--maps`: each folder's `track/manifest.json` or `manifest.json`. `--maps` defaults to the Team Simplified library, which holds no track once it has converted, so point it at `$DATA/addons`, where each track addon keeps its package in `track/`. It checks that:

- Every key the game reads on a base row also exists on your track's new row.
- Each rewritten archive and database re-serialises correctly.
- Every ERS setting is present.
- The track's archive, at its own path or in an event slot, holds the package's resources.
- No other screen or HUD file is changed, and only the launcher's own resources and copies of the game's are added, so an addon that does either fails this check.

Changes to the screens the launcher itself rewrites are not judged, whoever made them: an addon that changes only those passes. The check prints their names on its `not judged` line.

See [Checking a build](/reference/installing-tracks#checking-a-build).
