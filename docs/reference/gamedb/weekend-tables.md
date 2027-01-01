# Weekend format tables

These tables hold which sessions a race weekend has, in which order, and how the grid of each race forms. You need them for a different weekend: a sprint, a single practice, or an older kind of qualifying. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a weekend of your own use [Sessions](/std/systems/sessions). It is made to add the rows for you, and says which parts of it are ready. It also covers `swofty_f1`, the setup mode that all Grand Prix boxes of the launcher share.

## How the levels fit together

1. A setup mode has one row `weekend_options`.
2. Below it is a `weekend_structure` per weekend format: `default` for a normal weekend, `sprint` for a sprint weekend.
3. `session_collection` lists every session the weekend can have. The rows stand in the order of a real weekend, from practice to the race.
4. `session_group_collection` puts the sessions into groups for practice, qualifying and race. For each length the player can choose, a group says which of the sessions are driven.

| Path | What a row is |
|---|---|
| `game_setup.weekend_options.weekend_formats.weekend_format` | A weekend format: `default` or `sprint` |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure` | The weekend of a mode in one format, named in `weekend_format` |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_collection.session` | A session |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.practice_session_group` | The practice sessions |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.practice_session_group.practice_session_length_grouping` | The sessions for some of the practice lengths |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.qualifying_session_group` | The qualifying or the sprint shootout |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.qualifying_session_group.qualifying_session_length_grouping` | The sessions for some of the qualifying lengths |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.race_session_group` | A race and its grid |
| `game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.race_session_group.race_session_length_grouping` | The session for some of the race lengths |

In `classic` and `f2` the `weekend_structure` level is missing. There the path of a session is `game_setup.game_setup_modes.game_setup_mode.weekend_options.session_collection.session`, and the groups are in `game_setup.game_setup_modes.game_setup_mode.weekend_options.session_group_collection`.

## Weekends per mode

This page covers four modes of the game:

| Mode | Weekends | How it differs from `f1` |
|---|---|---|
| `f1`, `f1_26` | `default`, `sprint` | The two modes have the same rows |
| `classic` | One, without a format | Every `session_to_apply_penalties_to` is `not_set` |
| `f2` | One, without a format | Two races, one qualifying session |

The other fields of a mode, and how long each session lasts, are in [Game mode tables](/reference/gamedb/game-mode-tables).

## Fields of a session

| Field | What it says |
|---|---|
| `session_id` | Which session it is, one of the names in `game_setup.weekend_options.session_ids.session_id` |
| `session_to_apply_penalties_to` | The race in which a penalty from this session counts, probably a grid penalty. `not_set` for none |
| `standings` | The points, a row of `game_setup.session_standings.session_standing_preset`, see [Game mode tables](/reference/gamedb/game-mode-tables#points) |

In the session ids `_s` stands for the short form and `_o` for one shot. The weekends on this page use every id except `race_3`, `time_trial` and the empty one, `not_set`. Rows that share the other two fields are on one line below, with the ids in the same order as the rows.

### Normal weekend

`default`, the same in `f1_26` and `f1`:

| Rows | `session_id` | `session_to_apply_penalties_to` | `standings` |
|---|---|---|---|
| `practice1`, `practice2`, `practice3`, `short_practice` | `practice_1`, `practice_2`, `practice_3`, `practice_s` | `race` | - |
| `qualifying1`, `qualifying2`, `qualifying3`, `short_qualifying`, `one_shot_qualifying` | `qualifying_1`, `qualifying_2`, `qualifying_3`, `qualifying_s`, `qualifying_o` | `race` | - |
| `race` | `race` | `not_set` | `standard_race` |

### Sprint weekend

`sprint`, the same in `f1_26` and `f1`:

| Rows | `session_id` | `session_to_apply_penalties_to` | `standings` |
|---|---|---|---|
| `practice1`, `short_practice` | `practice_1`, `practice_s` | `race_2` | - |
| `sprint_shootout1`, `sprint_shootout2`, `sprint_shootout3`, `one_shot_sprint_shootout`, `short_sprint_shootout` | `sprint_shootout_1`, `sprint_shootout_2`, `sprint_shootout_3`, `sprint_shootout_o`, `sprint_shootout_s` | `race` | - |
| `sprint` | `race` | `not_set` | `f1_sprint` |
| `one_shot_qualifying`, `short_qualifying`, `qualifying1`, `qualifying2`, `qualifying3` | `qualifying_o`, `qualifying_s`, `qualifying_1`, `qualifying_2`, `qualifying_3` | `race_2` | - |
| `race` | `race_2` | `not_set` | `standard_race` |

::: warning
On a sprint weekend `race` is the id of the sprint, and the main race is `race_2`. The row with the label `race` has the id `race_2`. F2 does the same: its feature race is `race_2`. `sessions` and `session_to_apply_penalties_to` hold the id, not the label.
:::

### F2 weekend

| Rows | `session_id` | `session_to_apply_penalties_to` | `standings` |
|---|---|---|---|
| `practice1`, `practice2`, `practice3`, `short_practice` | `practice_1`, `practice_2`, `practice_3`, `practice_s` | `race_2` | - |
| `qualifying1`, `qualifying2`, `qualifying3`, `short_qualifying`, `one_shot_qualifying` | `qualifying_1`, `qualifying_2`, `qualifying_3`, `qualifying_s`, `qualifying_o` | `race_2` | `f2_qualifying_22+` |
| `sprint` | `race` | `not_set` | `f2_sprint_race_22+` |
| `feature` | `race_2` | `not_set` | `f2_feature_race_22+` |

F2 never drives `practice_1`, `practice_2`, `practice_3`, `qualifying_1`, `qualifying_2` and `qualifying_3`: they are in the list, but no group names them.

## Sessions per length

In a length grouping, `available_in` lists the lengths the player can choose, and `sessions` the session ids that are driven then. A dash means that the weekend has no such row. `classic` has the rows of the normal weekend:

| `group` | `available_in` | F1 normal | F1 sprint | F2 |
|---|---|---|---|---|
| `Practice` | `short_30`, `short_45`, `short_90` | `practice_s` | `practice_s` | `practice_s` |
| `Practice` | `full_25`, `full_100` | `practice_1`, `practice_2`, `practice_3` | `practice_1` | - |
| `SprintShootout` | `one_shot` | - | `sprint_shootout_o` | - |
| `SprintShootout` | `short` | - | `sprint_shootout_s` | - |
| `SprintShootout` | `full` | - | `sprint_shootout_1`, `sprint_shootout_2`, `sprint_shootout_3` | - |
| `Sprint` | `3_laps`, `5_laps`, `25_percent`, `35_percent`, `50_percent`, `100_percent` | - | `race` | `race` |
| `Qualifying` | `one_shot` | `qualifying_o` | `qualifying_o` | `qualifying_o` |
| `Qualifying` | `short` | `qualifying_s` | `qualifying_s` | - |
| `Qualifying` | `full` | `qualifying_1`, `qualifying_2`, `qualifying_3` | `qualifying_1`, `qualifying_2`, `qualifying_3` | - |
| `Qualifying` | `full_f2` | - | - | `qualifying_s` |
| `Race` | `3_laps`, `5_laps`, `25_percent`, `35_percent`, `50_percent`, `100_percent` | `race` | `race_2` | `race_2` |

- Practice, shootout and qualifying also have a row `none` with an empty `sessions`, so the player can skip them. Of the races only the sprint of F2 has it.
- The practice length `full_50` is in no `available_in` of these modes. Its `fallback_option` is `short_45`, which probably takes its place. The race lengths `1_laps`, `10_laps`, `15_laps`, `20_laps`, `2_laps`, `9_laps` are in none either.
- Every id in `sessions` also has a row in `session_collection` of the same weekend. Keep it that way when you change the list.

## Race groups

`game_setup.game_setup_modes.game_setup_mode.weekend_options.weekend_structure.session_group_collection.race_session_group` says how the grid of a race forms:

| Mode | Row | `group` | `type` | `grid_type` | `grid_type_no_qualifying` |
|---|---|---|---|---|---|
| `f1_26`, `f1` (normal), `classic` | `race_session_group` | `Race` | `eRace` | `qualifying` | `weightedRandom` |
| `f1_26`, `f1` (sprint) | `sprint_session_group` | `Sprint` | `eF1SprintRace` | `sprintShootout` | `weightedRandom` |
| `f1_26`, `f1` (sprint) | `race_session_group` | `Race` | `eRace` | `qualifying` | `weightedRandom` |
| `f2` | `sprint_session_group` | `Sprint` | `eF2SprintRace1` | `qualifyingTop10Reverse` | `weightedRandom` |
| `f2` | `feature_session_group` | `Race` | `eFeatureRace` | `qualifying` | `weightedRandom` |

By the names, `grid_type` counts after a qualifying and `grid_type_no_qualifying` when the player skips it. `ruleset` is `Race` in all of them. Which rules count in a session is in [Rule profile tables](/reference/gamedb/rule-profile-tables).

## Which tracks have a sprint

The format is stored with the track, not in the calendar. `track_data.game_setup.TrackDataSet.TrackData.TrackAuthenticWeekendData.weekend_format` holds it:

| Set | Tracks with `sprint` |
|---|---|
| `f1` | `miami`, `shanghai`, `spa_francorchamps`, `texas`, `brazil`, `losail` |
| `f1_2026` | `montreal`, `silverstone`, `zandvoort`, `singapore` |
| `short` | `texas_nat`, `suzuka_east`, `bahrain_pad`, `silverstone_int` |

`f1_2026` takes the rest from `f1`, but sets `spa_francorchamps`, `texas`, `brazil`, `losail` back to `default`. So on the full circuits 2026 has its sprints at `miami`, `shanghai`, `montreal`, `silverstone`, `zandvoort`, `singapore`. In the set `f2` every track is `default`: the only weekend of F2 already has two races. A sprint weekend also has data sets of its own for the tyres, see [Track setting tables](/reference/gamedb/track-setting-tables#data-sets).

The tables in `schedule` hold no sessions. `schedule.event_lists.event_list.season.fixed_event_reference` only names events. The season lengths in `schedule.dynamic_event_data.default_ui_track_list_data.custom_dynamic_available_track_list_data` all allow both formats in `weekend_formats`. The dates are in [Career calendar tables](/reference/gamedb/calendar-tables).

## What to change

| You want | Change |
|---|---|
| A single practice | `sessions` of the row `full_practice` to `practice_1`, as on a sprint weekend |
| A single qualifying session | `sessions` of the row `full_qualifying` to `qualifying_s`, the session F2 uses |
| Two qualifying sessions on two days | A mode of your own, see [F1 1990's weekend](/std/systems/sessions#f1-1990-s-weekend) |
| A sprint at another track | `weekend_format` of the track to `sprint`, in the set `f1`. For 2026 in `f1_2026` when the track has a row there |
| A sprint grid with the first ten reversed | `grid_type` of the row `sprint_session_group` to `qualifyingTop10Reverse`, the value of F2. The meaning comes from the name |
| Other points for the sprint | `standings` of the row `sprint` in `session_collection` |

## Example

A normal weekend of the mode `f1`, the seasons 2023 to 2025, with one practice and one qualifying session when the player picks the full lengths, and a sprint weekend at Silverstone:

```json
{
  "ops": [
    { "op": "set", "select": "game_setup.game_setup_modes.game_setup_mode[_metadata_=f1].weekend_options[_metadata_=weekend_options].weekend_structure[_metadata_=default].session_group_collection[_metadata_=session_group_collection].practice_session_group[_metadata_=practice_session_group].practice_session_length_grouping[_metadata_=full_practice]",
      "field": "sessions", "value": "practice_1" },
    { "op": "set", "select": "game_setup.game_setup_modes.game_setup_mode[_metadata_=f1].weekend_options[_metadata_=weekend_options].weekend_structure[_metadata_=default].session_group_collection[_metadata_=session_group_collection].qualifying_session_group[_metadata_=qualifying_session_group].qualifying_session_length_grouping[_metadata_=full_qualifying]",
      "field": "sessions", "value": "qualifying_s" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1].TrackData[_metadata_=silverstone].TrackAuthenticWeekendData[_metadata_=TrackAuthenticWeekendData]",
      "field": "weekend_format", "value": "sprint" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Sessions](/std/systems/sessions) for your own weekend formats, modes and points.
- [Game mode tables](/reference/gamedb/game-mode-tables) for the length of a session and the points.
- [Tyre tables](/reference/gamedb/tyre-tables) for the tyre sets per session.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
