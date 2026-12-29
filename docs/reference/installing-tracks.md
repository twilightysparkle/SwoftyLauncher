---
title: How tracks are installed
description: What activating a community track changes in the archives, the game database, the menus and the ERS settings.
---

# How tracks are installed

A track is installed by a `track.add` operation: at each build, activation clones a base track's database rows, installs the track's archive and adds its menu entries.

## A track activation in full

```json [ops/track.json]
{
  "schema_version": 1,
  "ops": [
    { "op": "track.add", "source": "track" }
  ]
}
```

`source` is a folder in the addon that holds an unpacked [track package](/reference/mods/tracks): `manifest.json`, the track's `.erp`, `mipmaps/` and `ui/`. The Simplified Importer writes this file into every track addon it makes ([The addon's id](/reference/mods/tracks#the-addon-s-id)). A data addon can list `track.add` in an `assets` file too ([A track with its own name](/reference/data/track-names)).

```sh
swofty build
```

```text
okayama: track data: okayama cloned from melbourne in 19 dataset(s): f1, f2, classic, f1_2023, sprint_f1_2023, f1_2024, sprint_f1_2024, f2_2023, f1_2025, sprint_f1_2025, f2_2024, multiclass, sprint_multiclass, f2_2025_sprint, f2_2025, f1_2026, sprint_f1_2026, f2_2026_sprint, f2_2026
runtime: swofty/assets.json with 77 asset group(s), 0 resource(s), 0 database edit(s), 0 language table(s), 0 overlay file(s)
```

- Both `swofty build` and `swofty apply` activate every `track.add`, in load order, before the other database ops. Those ops can't remove the records activation adds; see [Removing stock records](/reference/ops/database#removing-stock-records).
- Two `track.add` ops with one track code fail the build and name both addons: `track okayama is added by both mod.okayama and mod.okayama-night; turn one of them off on the Addons page`.
- Mods in the importer's library that haven't converted yet get a `track.add` from the importer's build hook instead, with the source `library/<id>/track` in Team Simplified's `addon-data` folder.
- The code is in `packages/core/src/games/f1_25/activation/`.

For playing with tracks, see [Simplified Importer](/using/mods#tracks).

## The track archive

Putting a track's archive in place isn't enough: the game only loads an asset group when its asset manifest (`fileList.manifest`) lists it. A listed group `asset_groups/<path>.assetgroup` points to the file `2025_asset_groups/<path>.erp`. Your new track's own paths, such as `environment_package/tracks/okayama/wep/okayama_common.assetgroup`, aren't on that list.

How the build handles this depends on the in-game core. When its `features.json` has `group`, the package's `<code>.erp` is added at its natural path, `2025_asset_groups/environment_package/tracks/<code>/<code>.erp`. Then `swofty/assets.json` registers these groups for it at runtime:

- the main group, `asset_groups/environment_package/tracks/<code>/<code>.assetgroup`;
- `wep/<code>_<variant>` for every world in the archive, stand-ins included;
- the 2019 template groups `bake/<code>_ao.bake`, `bake/<code>_light_list.bake`, `bake/<code>_radiance.bake`, `probes/config.ddgi` and `probes/key_2019`;
- `probes/probes_garage_<nn>` for every garage probe set in the archive;
- `ai/<vehicle_package>/<team>/<team>` for every AI team folder in the archive, each listing a file of its own (below);
- the `worldAssetGroup` of every track layer row (`track_data.track_layers`) whose `[FILENAME]` world lies outside the game's own `environment_package` worlds, such as `<package>/tracks/<code>/wep/<code>_<variant>`, unless an addon registers that group itself.

Every `ai/<vehicle_package>/<team>/` folder, stand-ins included, is written to `2025_asset_groups/environment_package/tracks/<code>/ai/<vehicle_package>/<team>/<team>.erp`, as the game's own tracks have it, and left out of `<code>.erp`. The game then loads the AI data of the teams in the session, not of every folder the track has, which on a long track with several seasons on didn't fit in its `GAME_DEFAULT` heap. An addon still edits these resources through `<code>.erp`: when an archive operation changes `<code>.erp`, the build applies it to the whole archive first and takes the folders out afterwards, at the cost of writing that track once more and keeping the whole copy in the cache. A folder whose group another addon registers, or whose file another addon puts, stays in `<code>.erp`. A track in a stock track's place keeps its own AI data for every team it has a folder for and the game ships a file for. Archive operations and a `file.put` on that stock file describe the stock layout, so they are left out with a build warning, unless they come from the track's addon or from an addon that requires it. When `<code>.erp` is changed too, the operations on a team's file apply to it before the folders are taken out. A folder the addons' changes leave with no data gets no file, and its group loads `<code>.erp` instead. In an invitational slot everything stays in the one file. The build log says how many folders each track has:

```text
okayama: 12 team AI folder(s) go in archives of their own
```

On Steam 1.0.145, the core lifts the limit of the game's track lists, and a build holds 254 tracks. The game reads a track's `statId` as one byte, and every track row takes one: the 43 rows the game ships and each track that is added under a new code. That leaves 211 added tracks. Some builds hold 64 there too, and the **Too many tracks** warning then says why:

- A room or a co-op career. Its players match addons and stat ids, not the tracks a build left out, so every PC leaves out the same ones.
- `SWOFTY_TRACK_LIMIT_GUARD` is `0` or `off` in `launch.env` of `config.json` or in the launcher's environment.
- `loader.log` of the last start says the track limit guard was off or its hook failed. The guard tries again at every start, so once a start has it working, the next Play holds 254 again.

A track left out this way keeps its `statId` ([The database](#the-database)).

On every other version, the EA App's included, the game's track lists hold 64 tracks: the 35 stock tracks with a `TrackData` row in some dataset (`madrid` isn't listed) and 29 added ones. A track takes a place when its base track has `TrackData`; a track that replaces a listed stock track takes none. A 65th track stops F1 25 at a black screen after the EA logo. Either way, a build keeps the tracks in load order until the room is full and leaves out the rest:

```text
warning: Too many tracks: 7 track(s) are left out of this build because the game has room for 64 tracks, 35 of its own and 29 added ones, and more stop it at a black screen after the EA logo: Mugello, Okayama, ... Turn some track addons off to play them
warning: Mugello (mod.mugello): track Mugello is left out; the game has room for 64 tracks, 35 of its own and 29 added ones, and the track addons before it in the load order fill them. Turn some track addons off to make room for it
```

Tracks from track records take their places first: the core adds their rows in game.

Then come the tracks the build's season calendars race at: the track of every race weekend and calendar event that an on addon's database op files add (`add-row` into `schedule.activities` or `schedule.all_track_events`), whichever option gates the row. They take their places before the other tracks, wherever their addon is in the load order, so a season keeps its rounds while a track nobody's calendar uses is left out. The kept tracks stay in load order. Rounds an addon's program adds while the profile builds, and tracks a custom championship or career calendar was saved with, are not known to the check.

Play shows the same count and the first four names as a warning titled **Too many tracks**, and the Addons page marks each addon that loses a track with **Left out: the game holds 64 tracks**, or 254. The check runs when Play is pressed, so the marker follows the last Play.

The check fits the tracks of the on addons' op files and track records the way a build fits them, without building the profile or starting any addon's program. A track that an addon's program adds while the profile builds counts in the build's notice only.

On Steam 1.0.145 and EA App 1.0.145, `SWOFTY_TRACK_LIMIT_GUARD` set to `1` or `on`, in `launch.env` of `config.json` or in the launcher's environment, makes room for more. It is off by default, because a race on a track past the 64th hasn't been tested. With it on, the core lifts the limit of the lists and a build holds 254 tracks. The game reads a track's `statId` as one byte, and every track row takes one: the 43 rows the game ships and each track that is added under a new code. That leaves 211 added tracks. Some builds hold 64 even then, and the **Too many tracks** warning says why:

- A room or a co-op career. Its players match addons and stat ids, not the tracks a build left out, so every PC leaves out the same ones.
- `loader.log` of the last start says the track limit guard was off or its hook failed. The guard tries again at every start, so once a start has it working, the next Play holds 254 again.

The launch output of such a start has a `[tracks]` line with the number of tracks it holds and whether it was marked as a room's.

A track left out this way keeps its `statId` ([The database](#the-database)).

A change from any addon to a row of a left-out track is skipped, and the rest of the profile still loads:

```text
warning: Classic Career: change skipped: track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=anderst]: no row matches in track_data.game_setup.TrackDataSet_16.TrackData; it changes track Anderstorp, which is left out of this build because the game has room for 64 tracks. Turn some track addons off to make room for it
```

Otherwise, the build puts the package's whole `<code>.erp` into an existing invitational event slot, `2025_asset_groups/ui_package/texture_arrays/invitational_events/event_images/invitational_image_<n>.erp`, alongside the slot's own pictures. Your profile's tracks take `invitational_image_4`, `_10`, `_13` to `_18` in order. That leaves room for at most eight enabled tracks; a ninth fails the build with `at most 8 tracks can be enabled at once`.

The build also fills gaps in the archive:

- For each variant world the package lacks (`classic`, `f2_previous`, ...), it copies the nearest world the package has as a stand-in.
- For each such track layer world the archive lacks, it copies the archive's `f1_26_myteam` world (or the nearest world it has) under the layer's `worldEri` name, with `<code>` for `[FILENAME]`. An archive world of the same variant in the track's own `environment_package` folder comes first.
- For each AI team an addon adds by copying another team's row in `ai.asset_data.<vehicle_package>` (an `add-row`), when no addon supplies that team's group at the track, it copies the archive's `ai/<vehicle_package>/<donor>/` resources as `ai/<vehicle_package>/<team>/`, with the donor's name in them changed to the team's. Without them the game finds no AI data for the team at the track: every tyre lasts 0 laps in practice and qualifying, and no AI car leaves the garage. The build log names each stand-in:

  ```text
  delhi: AI data for f1_2025_vehicle_package/cater stands in with the track's f1_2025_vehicle_package/lotus
  ```

  A resource the build can't read as a `!pkg` document is copied as it is. A track with no AI data for the donor gets none for the team either, and the build notes it.
- For each team of an addon's own AI folder, when no addon supplies that team's group at the track, it copies the archive's stock `ai/f1_2025_vehicle_package/<team>/` resources as `ai/<folder>/<team>/`. An addon's own folder is an `ai_package_folder` that the built database's vehicle packages name and the game's own database doesn't, such as SWOFTY 2012's `sw_2012_vehicle_package`. Its teams are the rows of `ai.asset_data.<folder>`. A team whose row an `add-row` copies from another team takes that team's stock data, and a team with no stock folder at the track (SWOFTY 2012's `cater`, `marus` and `hrt12`) takes Lotus's, with `lotus` in them changed to the team's name. Without them the season's cars have no AI data at the track. The build log has one line per folder:

  ```text
  hockenheim: AI data for 12 teams of sw_2012_vehicle_package stands in with the track's f1_2025_vehicle_package data of the team of the same name; cater, hrt12, marus with lotus's
  ```
- For each team of an addon's own AI folder that the season's addon ships AI data for at some of the game's own tracks, it gives the stand-in data the season's pace instead of the 2025 pace. It takes the season's car tables (`acpd`, `brpd`, `crpd`, `thpd`) from a game track of the same downforce level, scales the added track's corner speeds (`copd`) and velocity profile (`vp_times`) by how the season's data at that game track differs from the game's own 2025 data there, and keeps the track's brake lines, tyre wear and ERS data. A season whose AI data is built from the game's 2026 cars doesn't line up with the 2025 data. When no 2025 original fits, the launcher does the same against the game's 2026 data: it compares with `f1_2026_vehicle_package` at the game track, where the brake line settings may differ only in corner modifiers by up to 5 %, and stands the team in with all of the added track's `f1_2026_vehicle_package` folder of the team of that name, else of another stock team whose data fits. An older track's corner tables with another number of radii are read at the season's radii. A track with no 2026 data keeps the 2025 stand-in. Without it a V8 car drives the 2025 corner speeds and leaves the track at the first corner. AI data in the coarse layout (18 corner tables, and laps at only the two ends of the difficulty range) keeps the 2025 pace: giving it the season's pace is off by default, as that was not timed or driven in the game yet. To turn it on, set `SWOFTY_COARSE_SEASON_PACE` to `1` under `"env"` in `"launch"` in `$DATA/config.json`, or in the launcher's own environment, then build again. The build log has one line per folder, and a team no game track fits keeps the 2025 pace with a warning:

  ```text
  hockenheim: AI data for 12 team(s) of sw_2012_vehicle_package takes the season's own pace, scaled from its abu_dhabi data
  ```
- It points texture mip paths at `environment_package/tracks/<code>/mipmaps/<file>` and adds the files from the package's `mipmaps/` there.
- It gives every route of the AI racing line (`<code>_ai_track.aispline`) a change of passing space. F1 25 sorts each gate of a route into space on the left, on the right or on both sides from its white lines and the stock `ai_track_config.space_lines` settings, and crashes when an AI car drives a route without a single change, such as a pit lane drawn at one width. On such a route the build moves one white line at a gate no other route uses.
- It makes room for the most cars the track can field if that is more than the `f1_26_myteam` world (with the common world) has grid slots, garages or pit boxes. The count is the larger of the built database's `f1_2026` grid list and the highest `max_entrants` among the entrant setup modes of the game setup modes of the track layer rows whose world the track's archive lacks (values below 1 are ignored). The layer holding the last grid slot gets copies of the last slot, garage, in-garage spot and pit box. Each copy goes one row or bay beyond the two before it. Without two slots, garages or boxes to work out the spacing from, the build warns you that a Grand Prix there with that many cars crashes.

  A track whose rows or bays aren't evenly spaced, or that has too few of them to space from, can say where the copies go with an optional `grid_extension` key in its manifest. All its fields are optional; positions are world `[x, y, z]` in metres:

  ```json
  "grid_extension": {
    "grid_step": [0.0, 0.0, -8.0],
    "garage_step": [15.0, 0.0, 0.0],
    "pit_box_step": [15.0, 0.0, 0.0],
    "positions": { "GridSlot25": [12.5, 0.4, -310.0], "PitBox13": [205.0, 0.0, 4.0] },
    "pit_limit": [230.0, 0.0, 6.0]
  }
  ```

  - `grid_step` moves each added grid slot from the slot one row ahead of it (slot n-2), `garage_step` each added garage and its two in-garage spots from the bay before it, `pit_box_step` each added pit box from the box before it (`garage_step` when left out). A copy with a step needs only that one placement before it, so one row and one bay are enough.
  - `positions` places an added `GridSlot<n>`, `F1Garage<n>`, `PitGarage<n>` or `PitBox<n>` exactly; it wins over the steps. A position for a placement the world already has is not used.
  - `pit_limit` is a point at the end of the pit lane the garage numbers run towards, such as the pit release line. The build warns about every added garage, in-garage spot or pit box beyond it, measured along the line from garage 1 to the world's last garage (or along `garage_step`):

    ```text
    warning: mytrack: PitGarage26, F1Garage14, PitBox14 land(s) up to 9.0 m past grid_extension.pit_limit; a car there may leave the pit lane or be retired
    ```

  A kind with no step and no position is still spaced from the two before it. A track without the key is extended as before. A `grid_extension` the build can't read, or that names a placement other than these four from 1 to 32, leaves the track out of the build. The key changes nothing when the world already has room for the cars.

## The database

- **`tracks.Track_<n>`**: for a new code, `copy_slot` clones the slot track's row with a new `statId`. If the code already has a row (`bahrain24`), it keeps it. Your `track_overrides` apply here. The row's `nationality` must name an `entrants.nationality` row (`usa`, `britain`, `uae`, `japan`...): F1 25 reads that row at boot without checking that it exists, so a label such as `united_states` crashes the game before the menu. The build sets such a label to `default` and warns:

  ```text
  nycsgp: nationality united_states is not an entrants.nationality row, default used
  ```

  The clone carries `ai_track_difficulties` for the game's own AI folders. For each addon's own AI folder the row lacks, the build copies the row's `f1_2025_vehicle_package` values:

  ```text
  hockenheim: AI difficulty for sw_2012_vehicle_package stands in with the track's f1_2025_vehicle_package
  ```
- **`tracks.track_resource.TrackResource_<n>`**: the track's resource row is cloned as `swofty_<code>`. On the natural route, its group fields use the 2019 template values with `[FILENAME]` = `<code>`: `iblAssetGroupsRoot` is `asset_groups/environment_package/tracks/<code>/probes/` and `iblKey` is `key_2019.assetgroup`. `trackMapAssetGroup` names the main group. On the slot route, every asset group points to the track's slot. The track row's `track_resource` names the cloned row.
- **Per-track tables** (per-race DNFs, pit lane splines and slide settings, practice programmes for 2025 and 2026, tyre wear and tyre wear scales, specialist objectives, track trivia, replay hero shots): if your code has no row, it gets a clone of the slot track's row, or the base track's when the slot has none. A new code always needs the per-race DNF row: the game reads it without checking that it exists. The manifest's `skip_tables` leaves the code out of the other tables, and `table_overrides` set fields on its row ([The manifest](/reference/mods/tracks#the-manifest)).
- **`<datasets>.TrackDataSet_<i>.TrackData_<j>`**: `copy_from_track`, or `copy_slot` when the package has no `copy_from_track`, clones the base track's row and its sub-tables in every dataset that has it; for a new code, the copy is the dataset's last row. The copy's `_metadata_`, `track` and `TrackNameData_0.file_name` become the code. `track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=<code>]` selects the copy in the `f1_2026` dataset. Your `overrides` apply here, limited to their `datasets`. Then each field of the manifest's `names` points the copy's `TrackNameData_0.<field>` at the track's own key `lng_swofty_track_<code>_<field>` in every dataset, over an override of the same field ([The track's name](/reference/mods/tracks#the-track-s-name)).
- **`TrackAuthenticWeekendData_<n>.weekend_format`** in those rows: `default`, a normal weekend, in every data set, whatever the base track has. A data set named in `activation.sprint` gets `sprint`. A code that already has a row in the data set keeps that row's format. A data set where the base has no such row gives your track none either, and the game takes the format from the data set's `parent_data_set` (`f1_2026` from `f1`).
- **Content sets' `available_tracks`**: the code is added wherever the base track is listed, putting your track in the Grand Prix track list.
- **`track_data.sorted_track_order`**: gets a `TrackRef` row for the code.

A new track row's `statId` is kept in `$DATA/registry/row-ids.json` under `<addon>/tracks.Track/<code>`, the file that keeps the ids of `add-row` copies ([Kept ids](/reference/ops/database#kept-ids)). A career's calendar stores that id, so the track keeps it whichever other tracks are on:

```text
$ swofty registry row-ids mod.sokol
mod.sokol: 1 added row(s) keep these stat ids
  tracks.Track/sokol   48  kept, seeded from a profile's last build or a game session from before 1.6.10
```

The game reads a track's `statId` as one byte, so at most 255 tracks (stock ones included) are on at once. More can be installed. Telemetry does not depend on the `statId`: an added track reports its [Swofty track id](/reference/std/telemetry#added-tracks-the-swofty-track-packet), the same on every PC.

- A track the file has no id for takes the id the profile's last build gave it (`older-tracks.json`), else the first free id above the table's highest, up to 254, the highest the game reads.
- A track that is off keeps its id while any id is free. No other track takes it, so a calendar that names it never lands on a different circuit.
- When every id up to 254 is kept for some track, a new track takes the lowest id kept for a track whose addon is off. A track whose addon is on never gives its id up. The build line names the track that lost its id:

  ```text
  stat id 37 (every id is kept; this one was tracks.Track/sokol of mod.sokol, whose addon is off)
  ```

  A saved calendar that named the track that is off shows the new track from then on. The track that is off takes a free id, or another off track's id, when it is turned on again. When every id belongs to a track that is on, the build fails with `tracks have no free statId up to 254`.
- A kept id that a row of the database now holds moves to the next free id.
- A career whose calendar holds a track stat id with no row still loads. Team HQ > Standings leaves that round out, Team HQ shows it without a track, and its weekend races Melbourne, which the save keeps for that round. Turn the track addon back on, or point the round at another track with **Replace track** in [Career Editor](/using/career-editor) before the career reaches it.
- To carry a career to another PC, install the same track addons there and copy `registry/row-ids.json` from the old PC's data folder before the first Play; it replaces the new PC's file, so ids that PC's own careers hold can change.
- **Play** in the launcher compares the current season's rounds to come of each career the save loads with the tracks this start has. When one is missing, it names the career, the round and the track before the game starts. **Play anyway** is kept, so the launcher asks about a career again only when another track is missing. A number that no addon on this PC has, and `row-ids.json` never had, usually means the career came from another PC or its track addon is gone: the question says so and that the round races Melbourne, which the save keeps. For the weekend the career is at, it is asked at every Play. It reads the career each mode loads, since the save holds no calendar of the others, and it doesn't ask in Vanilla or for a room.

Each clone copies all source-row keys listed in `track_tables.json`, plus any keys named by your manifest's overrides. The table's `_<row>_instancecount_` grows by one.

A database mod built from a whole game database sets the records it holds to its own copy's values. Where that is the game's own value of a record a track changes, the track's value stays, and a track list the mod rewrites keeps the tracks added to it.

Some sub-table names in `F1_25.exe` exist only as strings built on the stack. To collect every name the game-DB readers use, including those stack-built names, use `tools/track_keys.py`.

## Menus

- The build appends flags, previews and splines from `ui/images.json` as slices to the texture arrays named in `overrides.uidb`. Every UI archive carrying an array gets the same slices. Your track's `TrackTextures` rows then name `overrides.<list>.<code>`.
- The three track-select scenes and the session picture go into `invitational_image_2`. They're named in `ui_dynamic_texture_loading.uidta`.
- Your `ui/minimap.json` becomes an entry in `minimap.uidb`, in both `databases.erp` and `flow_race.erp`. Its textures load from the track's main group, or from its slot on the slot route.

## TrackInfo height tiles

F1 25 keeps the ground height under a track for wet effects, puddles, rubber and skid marks as tiles of 128 x 128 m. They come from the track's `tod/trackinfo_<code>.trackinfobin`, and the game holds at most 100 of them, tile 0 included. A file with more tiles writes past that block, and the game ends the session with `Ne heap error 0x16 in heap TRACK_INFO`. A long track, such as a 25 km Nordschleife, covers only about half its lap with the tiles that fit.

The in-game core can make the block larger. At each build the launcher counts the tiles of every `.trackinfobin` in your track's archive. When a track has more than 100, the build writes `trackinfo_tiles` to `swofty/assets.json`, and the core makes the block that many tiles for the whole session:

```text
nordschleife: its trackinfobin holds 210 height tiles, more than the game's 100; the core makes the height-tile block 256 tiles
```

```text [loader.log]
[trackinfo] height tiles: SWOFTY_TRACKINFO_TILES is not set; trackinfo_tiles in swofty/assets.json asks for 256 tiles (a track in this profile needs more than the game's 100)
[trackinfo] height tiles: block of 256 tiles (8.0 MiB) instead of the game's 100 (3.1 MiB); a trackinfobin with up to 256 tiles loads whole and the game adds tiles up to 256
```

- The block is 256 tiles, or 512 for a file with more than 256. With more than 512, the tiles past 512 are left out and the build warns.
- A track that ships fewer tiles can still ask for room, because the game adds a tile at run time for each part of the lap the file has none for. Set `"trackinfo_tiles"` in its `manifest.json` to `"on"` (256 tiles) or to a number of tiles above 100 and at most 512. Any other value fails the build and names the track.
- A profile whose tracks fit the game's block gets no `trackinfo_tiles`, and its sessions keep the game's 100 tiles.
- The block holds the same size for every session of that profile, whatever track is raced. 256 tiles take 8 MiB of the 52 MiB TRACK_INFO heap instead of 3.1 MiB, and 512 take 16 MiB.
- `SWOFTY_TRACKINFO_TILES` under `env` in `launch` in `$DATA/config.json` still wins: `0` or `off` keeps the game's block, and a number sets another size.
- Without the in-game core nothing can make room, so the build warns about a track with more than 100 tiles instead.
- The file's layout as the launcher reads it: big-endian, a version, a count of time-of-day records, a count of cell keys and the keys (8 bytes each), seven floats, then the tile count and the tiles of 0x8000 bytes. A file whose count doesn't fit that layout is counted by its size.

## ERS

You won't find your manifest's `ers` values in the database. They go into per-track `TrackSettings` entries in the car handling files: every 2026 handling file gets an entry for your code, cloned from the base track's and given your manifest's values. Without an entry, the track still loads, but the cars use their default ERS settings.

An addon that changes a 2026 handling file gets the same entry in its copy, and so does every handling file with `TrackSettings` in a car archive an addon puts whole, such as a Classic Seasons season's cars. The manifest's `OverrideDetectionLapProgress` and `OverrideActivationLapProgress` set where overtake mode is detected and where it can be used, as fractions of the lap.

The 2025 cars have no `TrackSettings`: their handling files carry one harvest limit for every track. A manifest that gives `HarvestLimitMGUK2025` (and, optionally, `HarvestLimitQualifyingMGUK2025`) gets a `TrackSettings` entry with only those limits in every 2025 handling file; without these keys the 2025 cars are left alone.

The game reads the energy a car may deploy per lap (`DeployLimitMGUK` in the handling file's `Common`: 13 MJ on the 2026 cars, 4 MJ on the 2025 cars) for every track alike, so no handling file can change it per track. A manifest that gives `DeployLimitMGUK` (the 2026 cars) or `DeployLimitMGUK2025` (the 2025 cars), in J per lap, gets a [`car.profile`](/std/systems/car-physics) record per key instead. The build writes it as a data file of the track's addon, `registry/swofty-track-ers-<code>.json`, and the in-game core sets the cars' live `ers.deploy_limit` from it:

```json [manifest.json]
"ers": { "HarvestLimitMGUK": 17000000, "DeployLimitMGUK": 26000000, "DeployLimitMGUK2025": 8000000 }
```

```json [swofty/addons/mod.ring/registry/swofty-track-ers-ring.json]
{
  "car.profile": {
    "track_ers_ring_f1_26": {
      "within": [{ "track": ["game/ring", "mod.ring/ring"] }, { "setup_mode": "f1_26" }],
      "ers.deploy_limit": 26000000.0
    },
    "track_ers_ring_f1": {
      "within": [{ "track": ["game/ring", "mod.ring/ring"] }, { "setup_mode": "f1" }],
      "ers.deploy_limit": 8000000.0
    }
  }
}
```

- A profile holds only while its track is raced and only in sessions of its setup mode (`f1_26` or `f1`), so other tracks and the cars of other setup modes keep their own limit. Without the keys nothing is written.
- A season's cars run their own setup mode, and the launcher can't tell which generation's values they use. To reach them, give a key an object of setup modes instead of a number: `"DeployLimitMGUK": { "f1_26": 64000000, "swofty_f1": 12000000 }` writes one profile per mode. A setup mode named twice, in one key and the other, fails the build.
- The keys need the in-game core; a build without it leaves the limit alone.
- A value that isn't an energy above 0 and at most 100 MJ fails the build and names the track and the key.
- The battery (`EnergyStoreCapacity`) is not changed, so a higher deploy limit only pays off when the track's harvest limit lets the car recover the energy within the lap.

## Checking a build

```sh
swofty build
python3 tools/map_check.py <overlay folder> --game <game folder> --maps "$DATA/addons"
```

To check for missing keys too, put `F1_25.exe` in the game folder (or use `--exe`) and install `numpy`, `pefile` and `capstone`. Then `map_check.py` also checks that your track's row has every key the game reads on the source row: the slot track's Track row, its track resource, per-track rows and TrackData rows.

You can also run `cargo test -p swofty-core --test main real_maps::` to activate the Sepang and Okayama packages in the database from `F1_25_DIR` and check the row counts and cloned rows.
