# Game mode and session tables

These tables hold the setup modes of the game, the length of each session and the points it gives. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a mode of your own use [Sessions](/std/systems/sessions). It adds the rows and gives them free ids.

## Setup modes

A setup mode is the set of rules a weekend runs under. `game_setup.game_setup_modes.game_setup_mode` has 14 rows: `f1_26`, `f1`, `classic`, `f2`, `f1_generic`, `f1_beta`, `f1_esports`, `f1_world`, `f1_elimination`, `multiclass`, `f1_tr`, `solo_battle`, `f1a_mp`, `f1_generic_26`.

Many of the fields are switches. This table shows where the stock value differs between the modes:

| Field | What it says | Stock |
|---|---|---|
| `free_for_all` | Every driver for themselves, no teams | on in `classic`, `f1_generic`, `f1_world`, `f1_elimination`, `f1_tr`, `f1_generic_26` |
| `enable_pitstops` | Pit stops | off in `f1_elimination`, `f1_tr` |
| `always_drive_through_pit_lanes` | The player always drives through the pit lane | on in `f1_elimination`, `f1_tr`, `f1a_mp` |
| `has_tyre_warmers` | Tyre blankets | off in `classic`, `f2` |
| `tyre_regulations.tyre_setup_enabled` | Tyre choice | off in `f1_elimination`, `f1_tr` |
| `use_session_strategy_system` | Race strategy | off in `f1_elimination`, `f1_tr` |
| `reduce_penalty_severity` | Milder penalties | on in `f2` |
| `use_f2_trophy` | F2 trophy | on in `f2` |
| `podium_tunnel_enabled` | Tunnel before the podium | off in `classic`, `f2`, `f1_elimination`, `f1_tr` |
| `podium_video_wall_enabled` | Video wall at the podium | off in `classic`, `f2`, `f1_elimination`, `f1_tr` |
| `use_garage_heads` | Faces in the garage | on in `f1_26`, `f1`, `f1_beta`, `f1_esports`, `multiclass`, `solo_battle`, `f1a_mp` |
| `use_gamertag_for_ai` | AI drivers have player names | on in `f1_generic`, `f1_world`, `f1_elimination`, `f1_tr`, `f1_generic_26` |
| `team_derived_car_numbers` | Car numbers come from the team | on in `f2` |
| `grid_rundown_enabled` | Grid order before the start | on everywhere |
| `night_starts_enabled` | Night starts | on everywhere |
| `hide_pit_timer` | Hides the pit stop time | off everywhere |

Two fields hold time limits in seconds:

| Modes | `race_time_limit_in_seconds` | `sprint_time_limit_in_seconds` |
|---|---|---|
| All other modes | 7200 | 3600 |
| `f2` | 3600 | 2700 |

Each field holds the same number three times, separated by commas. Which case each of the three is for isn't known, so change all three.

More fields that a new mode has to get right:

| Field | Value |
|---|---|
| `entrant_setup_modes` | The entrant lists of the mode |
| `restricted_tracks` | Tracks the mode doesn't offer: `madrid` in most modes, `imola` in `f1a_mp`, none in `f1_26`, `f2` and `f1_generic_26` |
| `performance_types` | `realistic`, `equal` or both |
| `available_grid_types` | How the grid can be set: `weightedRandom`, `weightedRandomReverse`, `random`, `custom` |
| `drs_allowed_lap_group` | The DRS rule set, see [Race tables](/reference/gamedb/race-tables) |
| `race_length_for_strategy` | A race length for the strategy: `35_percent` in `f2`, `25_percent` in all others |
| `stat_id` | The number of the mode. At most 31, see [Database operations](/reference/ops/database) |

`tyre_regulations` holds a list of race lengths per race of the weekend. By the names these are the races with the rule on two dry compounds. In `f1` they are:

| Field | Value |
|---|---|
| `tyre_regulations.race0_length_requirement` | `9_laps`, `25_percent`, `35_percent`, `50_percent`, `100_percent` |
| `tyre_regulations.race1_length_requirement` | `9_laps`, `25_percent`, `35_percent`, `50_percent`, `100_percent` |
| `tyre_regulations.race2_length_requirement` | `9_laps`, `25_percent`, `35_percent`, `50_percent`, `100_percent` |

By the same reading the field is empty where a race never has the rule, for example in `f1_elimination`.

## Practice

`game_setup.weekend_options.practice_lengths.practice_length_option`:

| Row | `time_minutes` | `flashback_limits` | `repair_multiplier_time_minutes` | `weather_slots` | `fallback_option` |
|---|---|---|---|---|---|
| `none` | -1 | 0 / 0 / 0 | 0 | 0 | - |
| `short_30` | 30 | 2 / 4 / 6 | 30 | 2 | full_25 |
| `short_45` | 45 | 3 / 6 / 9 | 45 | 2 | full_50 |
| `short_90` | 60 | 6 / 9 / 12 | 90 | 4 | full_100 |
| `full_25` | 30 | 2 / 4 / 6 | 30 | 2 | short_30 |
| `full_50` | 45 | 3 / 6 / 9 | 45 | 2 | short_45 |
| `full_100` | 60 | 6 / 9 / 12 | 60 | 4 | short_90 |

`short_90` lasts 60 minutes, not 90.

## Qualifying

`game_setup.weekend_options.qualifying_lengths.qualifying_length_option`. Rows without a time of their own have -1 in `time_override_minutes`:

| Row | `is_one_shot` | `time_override_minutes` | `flashback_limits` | `weather_slots` |
|---|---|---|---|---|
| `none` | False | -1 | 0 / 0 / 0 | 0 |
| `one_shot` | True | -1 | 1 / 2 / 3 | 1 |
| `short_esports` | False | 12 | 2 / 4 / 6 | 2 |
| `short` | False | -1 | 2 / 4 / 6 | 2 |
| `full` | False | -1 | 2 / 4 / 6 | 3 |
| `full_f2` | False | 30 | 2 / 4 / 6 | 3 |

## Race

`game_setup.weekend_options.race_lengths.race_length_option`. A race has either a share of the full distance (`laps_multiplier`) or a fixed number of laps (`laps_override`):

| Row | `laps_multiplier` | `laps_override` | `flashback_limits` | `weather_slots` |
|---|---|---|---|---|
| `none` | 0 | 0 | 0 / 0 / 0 | 0 |
| `1_laps` | 0 | 1 | 1 / 2 / 3 | 1 |
| `3_laps` | 0 | 3 | 1 / 2 / 3 | 1 |
| `5_laps` | 0 | 5 | 1 / 2 / 3 | 1 |
| `25_percent` | 0.25 | 0 | 2 / 4 / 6 | 2 |
| `35_percent` | 0.35 | 0 | 3 / 6 / 9 | 2 |
| `50_percent` | 0.5 | 0 | 3 / 6 / 9 | 3 |
| `100_percent` | 1 | 0 | 6 / 9 / 12 | 4 |
| `10_laps` | 0 | 10 | 1 / 2 / 3 | 1 |
| `15_laps` | 0 | 15 | 1 / 2 / 3 | 1 |
| `20_laps` | 0 | 20 | 1 / 2 / 3 | 2 |
| `2_laps` | 0 | 2 | 1 / 2 / 3 | 1 |
| `9_laps` | 0.25 | 0 | 2 / 4 / 6 | 2 |

`9_laps` has no lap count of its own: it has the same share as `25_percent`.

`flashback_limits` holds three numbers in every table. They are probably the three limits a player can choose.

## Points

`game_setup.session_standings.session_standing_preset` holds the points per place. The zeros at the end are left out here:

| Row | `points` | `fastest_lap_bonus` |
|---|---|---|
| `standard_race` | 25, 18, 15, 12, 10, 8, 6, 4, 2, 1 | 0 |
| `f2_qualifying` | 4 | 0 |
| `f2_feature_race` | 25, 18, 15, 12, 10, 8, 6, 4, 2, 1 | 2 |
| `f2_sprint_race` | 15, 12, 10, 8, 6, 4, 2, 1 | 2 |
| `standard_race_no_fastest_lap` | 25, 18, 15, 12, 10, 8, 6, 4, 2, 1 | 0 |
| `classic_race` | 10, 6, 4, 3, 2, 1 | 0 |
| `multi_class` | 10, 6, 4, 2, 1 | 0 |
| `event_standard_qualifying` | 20, 18, 16, 14, 12, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1 | 0 |
| `reduced` | 10, 8, 6, 5, 4, 3, 2, 1 | 0 |
| `pole_only` | 1 | 0 |
| `double_standard` | 50, 36, 30, 24, 20, 16, 12, 8, 4, 3, 2, 1 | 0 |
| `f1_sprint` | 8, 7, 6, 5, 4, 3, 2, 1 | 0 |
| `f2_sprint_race_22+` | 10, 8, 6, 5, 4, 3, 2, 1 | 1 |
| `f2_feature_race_22+` | 25, 18, 15, 12, 10, 8, 6, 4, 2, 1 | 1 |
| `f2_qualifying_22+` | 2 | 0 |

A bonus counts for the rule in `fastest_lap_rule`. In the table above only the F2 races have a bonus, with `BestOfTop10`. The `75_percent` row of `standard_race` in `reduced_points_data` has a bonus of 1, with `BestAndTop10`.

`reduced_points_data` gives fewer points when a race ends early. For `standard_race`:

| Row | `percentage_laps_completed_less_than_or_equal_to` | `points` |
|---|---|---|
| `75_percent` | 0.75 | 19, 14, 12, 10, 8, 6, 4, 3, 2, 1 |
| `50_percent` | 0.5 | 13, 10, 8, 6, 5, 4, 3, 2, 1 |
| `25_percent` | 0.25 | 6, 4, 3, 2, 1 |

::: warning
A row you add here needs a `stat_id` equal to its place in the table. Without that the game [crashes in the standings tab](/reference/crash-causes). [Sessions](/std/systems/sessions) does this for you.
:::

## Example

A one-shot qualifying with more flashbacks, and a point for the fastest lap of a normal race:

```json
{
  "ops": [
    { "op": "set", "select": "game_setup.weekend_options.qualifying_lengths.qualifying_length_option[_metadata_=one_shot]",
      "field": "flashback_limits", "value": "2,4,6" },
    { "op": "set", "select": "game_setup.session_standings.session_standing_preset[_metadata_=standard_race]",
      "field": "fastest_lap_bonus", "value": "1" },
    { "op": "set", "select": "game_setup.session_standings.session_standing_preset[_metadata_=standard_race]",
      "field": "fastest_lap_rule", "value": "BestOfTop10" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Sessions](/std/systems/sessions) for your own modes, points and race rules.
- [Race tables](/reference/gamedb/race-tables) for penalties, the safety car and DRS.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
