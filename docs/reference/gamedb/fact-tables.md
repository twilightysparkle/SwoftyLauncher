# Track facts and history tables

These tables hold what the game says about its tracks, teams, drivers and cars: the facts of a track, its famous corners, and the texts of the showroom. You need them for a track, a team or a car of your own, because a copied row still shows the texts of its source. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

Most values here are not the text itself but a key such as `lng_stat_aus_corners`. The text stands in the language files, and [In-game text](/reference/data/text) shows how an addon adds one.

## Facts of a track

`tracks.Track.TrackStats.SingleTrackStat` has the same six rows for each of the 43 tracks. The values are those of `melbourne`:

| Row | `display_name` | `value` | What it says |
|---|---|---|---|
| `DifficultyNew` | `lng_stat_difficulty_new` | `lng_stat_aus_difficulty` | How hard the track is |
| `NumLaps` | `lng_stat_num_laps` | `lng_stat_aus_num_laps` | Laps of a race |
| `Corners` | `lng_stat_corners` | `lng_stat_aus_corners` | Number of corners |
| `CircuitLength_kilometers` | `lng_stat_circuitlength` | `lng_stat_aus_circuit_length` | Length, in kilometres by its name |
| `LapRecord` | `lng_stat_lap_record` | `lng_stat_aus_lap_record` | The lap record |
| `LapRecordHolder` | `lng_stat_lap_record_holder` | `lng_track_aus_lap_record_holder` | Who holds it |

`display_name` is the title of the fact, `value` the key of the text and `texture` the icon. Title and icon are the same on every track, so only `value` needs a change.

On every track the keys are built like those of `melbourne`, with another code in place of `aus`. Some tracks share a code, so a new text for one also shows on the others: `aus` for `melbourne`, `melbourne24`; `jpn` for `suzuka`, `suzuka24`; `bhr` for `bahrain`, `bahrain24`; `mia` for `miami`, `miami24`; `imo` for `imola`, `imola_prototype`, `imola24`; `aut` for `austria`, `styria`, `austria_reverse`; `gbr` for `silverstone`, `silverstone_reverse`; `nld` for `zandvoort`, `zandvoort_reverse`. `NumLaps` has no value on `texas_nat`, `suzuka_east`, `bahrain_pad`, `silverstone_int`.

The length and the corners are kept twice: as the texts behind these keys, and as numbers in `tracks.Track.length_metres` and `tracks.Track.numberOfCorners`, see [Track setting tables](/reference/gamedb/track-setting-tables#facts-and-ers-per-track). The laps are in `track_data.game_setup.TrackDataSet.TrackData.TrackGeneralData.number_of_laps`. If you change one of these numbers, change its text as well.

## Lap records per class

`track_data.game_setup.TrackDataSet.TrackData.TrackStats.SingleTrackStat` has the same fields, but only the rows `LapRecord` and `LapRecordHolder`. Three data sets have them: `f1` and `f2` for 31 tracks each and `short` for 4. Apart from `lng_na`, the keys of `f2` end in `_f2`, such as `lng_stat_aus_lap_record_f2`.

So F2 has lap records of its own. In `short` the keys of `suzuka_east`, `bahrain_pad` end in `_f2` as well. The other sets have no such rows and probably take those of their parent, see [Data sets](/reference/gamedb/track-setting-tables#data-sets). The value of the set probably wins over the one in `tracks.Track.TrackStats.SingleTrackStat`. In `f1` and `f2` the tracks `silverstone_reverse`, `austria_reverse`, `zandvoort_reverse` have `lng_na` in both rows, probably the text for "not available". `hanoi` has the lap record of `silverstone` in both sets, although its row in `tracks.Track.TrackStats.SingleTrackStat` has keys of its own. So check these rows after you copy a track.

## Famous corners

`tracks.Track.TrackHighlights.TrackHighlight` names a famous place of the track, by its fields probably for the TV display. `ui_title` is the name of the place:

| Row | `ui_title` | Tracks |
|---|---|---|
| `lake` | `Albert Park Lake` | `melbourne`, `melbourne24` |
| `clark_chicane` | `Clark Chicane` | `melbourne`, `melbourne24` |
| `130r` | `lng_track_highlight_04` | `suzuka`, `suzuka_east`, `suzuka24` |
| `grand_hotel_hairpin` | `lng_track_highlight_05` | `monaco` |
| `piscine` | `Piscine` | `monaco` |
| `wall_of_champions` | `lng_track_highlight_07` | `montreal`, `paul_ricard` |
| `maggots` | `lng_track_highlight_03` | `silverstone`, `silverstone_int`, `hanoi`, `silverstone_reverse` |
| `eau_rouge` | `lng_track_highlight_01` | `spa_francorchamps` |
| `variante` | `lng_track_highlight_02` | `monza` |
| `senna_s` | `lng_track_highlight_06` | `brazil` |

The other 28 of the 46 rows are called `temp_highlight` and have an empty `ui_title`. `Albert Park Lake`, `Clark Chicane` and `Piscine` are plain text, the others are keys. The name of the row `grand_hotel_hairpin` ends with a space in the database. The icon is in `ui_broadcast_icon`. Two tracks have the place of another circuit: `paul_ricard` the one of `montreal`, and `hanoi` the one of `silverstone`. So check this row as well after you copy a track.

## Time of day

A track has three small tables with a time, written as `HH,MM` with a comma:

- `tracks.Track.Daylight` has `start` and `end`, when it gets light and dark.
- `tracks.Track.CareerHubFirstVisit.timeofday` is the time of day of the career scene on the first visit.
- `tracks.Track.CareerHubLastVisit.timeofday` is the same for the last visit, by its name.

| Track | `start` | `end` | First visit | Last visit |
|---|---|---|---|---|
| `melbourne` | 6:45 | 17:30 | 7:20 | 18:00 |
| `bahrain` | 6:15 | 18:00 | 7:30 | 20:00 |
| `monaco` | 5:00 | 19:00 | 7:00 | 18:45 |
| `silverstone` | 4:45 | 19:15 | 7:00 | 19:45 |
| `spa_francorchamps` | 5:45 | 17:40 | 6:20 | 18:45 |
| `singapore` | 6:20 | 17:35 | 18:00 | 23:00 |
| `las_vegas` | 6:45 | 16:30 | 20:30 | 17:00 |
| `abu_dhabi` | 6:45 | 16:45 | 8:00 | 20:00 |

Over all tracks `start` lies between 4:45 and 6:45 and `end` between 16:30 and 19:15. The table shows the times with a colon. In the database `7,20` is 7:20 and `18,0` is 18:00. `las_vegas` is the only track where the first visit is later in the day than the last one. A track without one of these tables [crashes the game at startup](/reference/gamedb/reading#missing-keys).

## Sections of a track

`track_sections.track_section_track` splits a track into corners and straights. Only 4 tracks have a row:

| `track` | Corners | Straights | `section_name` |
|---|---|---|---|
| `bahrain` | 15 | 0 | `lng_track_section_numbered` |
| `silverstone` | 18 | 4 | `lng_britain_straight_<n>`, `lng_britain_turn_<n>` |
| `austria` | 10 | 0 | `lng_track_section_numbered` |
| `spa_francorchamps` | 1 | 0 | `lng_track_section_numbered` |

Each row of `track_sections.track_section_track.track_section` is one section. Four of the 22 rows of `silverstone`:

| `section_name` | `section_type` | `section_index` | `start_delta` | `end_delta` |
|---|---|---|---|---|
| `lng_britain_turn_1` | Corner | 1 | 0.063 | 0.09 |
| `lng_britain_straight_2` | Straight | 2 | 0.233 | 0.317 |
| `lng_britain_turn_6` | Corner | 6 | 0.323 | 0.355 |
| `lng_britain_straight_1` | Straight | 1 | 0.991 | 0.061 |

- `start_delta` and `end_delta` are probably shares of the lap, from 0 at the line to 1. With 5891 metres, turn 1 runs from about 371 to 530 metres.
- `lng_britain_straight_1` starts at the end of the lap and ends at the start of the next one.
- `section_index` counts corners and straights on their own. Where `section_name` is `lng_track_section_numbered`, the game probably shows this number.
- `spa_francorchamps` has a single section from 0 to 0.013 with the index 0, so it looks unfinished.

Which screen uses the sections isn't known. As most tracks have none, a track of your own probably doesn't need them.

## Teams in the showroom

`showroom.teams_history.team_history` has 65 rows, one per team, and the row has the same name as the team. The season is the ending of the row name, and rows without an ending are probably those of 2025. The first row of each season:

| Season | Rows | `camera_sequence` | `history` | `drivers` |
|---|---|---|---|---|
| F1 2025 | 10 | `F1ShowroomInfo` | `lng_showroom_history_mercedes` | `lng_showroom_drivers_f1_mercedes` |
| F2 2023 | 11 | `F2ShowroomInfo` | `lng_subtitle_showroom_history_f2_prema` | empty |
| F2 2024 | 11 | `F2ShowroomInfo` | `lng_subtitle_showroom_history_f2_24_art` | empty |
| F2 2025 | 11 | `F2ShowroomInfo` | `lng_subtitle_showroom_history_f2_25_aixracing` | empty |
| F1 2026 | 11 | `F1ShowroomInfo` | `lng_showroom_history_f1_26_mercedes` | `lng_showroom_drivers_f1_26_mercedes` |
| F2 2026 | 11 | `F2ShowroomInfo` | `lng_showroom_history_f2_26_invicta` | empty |

`history` is the text about the team and `drivers` by its name the one about its drivers. `audio_vo_name` is the voice line, which 21 of the rows have, those of F1 2025 and F2 2023. Four texts of F2 2023 are used again for F2 2024, so a new text there shows in both seasons.

`wins`, `poles` and `team_name` are empty in all 65 rows. So the showroom may not show them at all, or only if they have a value.

## Drivers in the showroom

`showroom.drivers_history.driver_history` has 110 rows. `driver` is the driver and `name` the key of the text, which for 99 of them has `f2` in its name. `wins` and `poles` are empty in every row here as well.

`showroom.scene_data.game_setup_mode_scene_data.show_individual_drivers` is `True` only for F2, so this table probably counts there. The other switches are in [Menu scene and showroom tables](/reference/gamedb/menu-scene-tables#the-showroom).

## Cars in the showroom

`showroom.vehicles_history.vehicle_history` has 25 rows, and `vehicle` names the car. `engine`, `transmission` and `year` are the keys of the texts. All F2 cars share `lng_showroom_engine_f2_all` and `lng_showroom_transmission_f2_all`. The F1 cars of 2026 use general keys such as `lng_engine_supplier_redbull_ford`, and `year` has a value only for the F1 cars of 2025.

`has_audio` is `True` in every row, and `history` and `audio` are empty in every row. The row `force_india` has a space in two of its keys, `lng_showroom_engine_f1_ racing_point` and `lng_showroom_transmission_f1_ racing_point`. Copy another row for a car of your own.

## Example: the facts of your own track

For a track `my_track` that your [data addon adds from a track package](/reference/data/track-names):

```json
{
  "ops": [
    { "op": "set", "select": "tracks.Track[_metadata_=my_track].TrackStats[_metadata_=stats].SingleTrackStat[_metadata_=Corners]",
      "field": "value", "value": "lng_my_track_corners" },
    { "op": "set", "select": "tracks.Track[_metadata_=my_track].TrackStats[_metadata_=stats].SingleTrackStat[_metadata_=CircuitLength_kilometers]",
      "field": "value", "value": "lng_my_track_length" }
  ]
}
```

Add the two texts, here `17` and `4.574`, in an [assets file](/reference/data/text). Set `tracks.Track.numberOfCorners` and `tracks.Track.length_metres` as well, and the lap record in the data sets, or the track keeps those of the track it was copied from.

## Example: your own team and car in the showroom

For a team and a car that you add with `add-row`. Add the texts of the new keys in the same way:

```json
{
  "ops": [
    { "op": "add-row", "table": "showroom.teams_history",
      "from": "showroom.teams_history.team_history[_metadata_=haas]",
      "set": { "_metadata_": "my_team", "team": "my_team",
               "history": "lng_my_team_history", "drivers": "lng_my_team_drivers", "audio_vo_name": "",
               "wins": "3", "poles": "1" } },
    { "op": "add-row", "table": "showroom.vehicles_history",
      "from": "showroom.vehicles_history.vehicle_history[_metadata_=haas]",
      "set": { "_metadata_": "my_car", "vehicle": "my_car",
               "engine": "lng_my_car_engine", "transmission": "lng_my_car_transmission", "year": "lng_my_car_year" } }
  ]
}
```

Whether the wins and poles come up isn't tested, as no stock row has a value. Both fields hold text, so they may also expect a key. A team from a [team record](/std/systems/teams) already gets a copy of its base team's row, so don't add a second one.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Tracks](/std/systems/tracks) for a track of your own, with its length and corners in the record.
- [Track setting tables](/reference/gamedb/track-setting-tables) for the laps, the fuel and the tyres.
- [Menu scene and showroom tables](/reference/gamedb/menu-scene-tables) for the scenes of the showroom and the height of a car.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
