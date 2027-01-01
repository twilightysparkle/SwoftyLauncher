# Driver and AI tables

These tables hold the driver ratings and what the AI makes of them: how a rating becomes driving, how an AI driver's pace moves through a race, and which laps the AI drives in practice and qualifying. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For a new driver's ratings use [`driver.stats`](/std/systems/drivers), for a career's ratings [`career.driver_ratings`](/std/systems/career).
:::

## Ratings

`driver_statistics.driver_statistics` has 117 `DriverStatisticsHolder_N` rows, one per driver. Each has one data set per season group, so a driver on the 2025 and the 2026 grid has two (`default` and `2026`). A data set has five ratings, and each rating is a curve, `evolution`: each point is a place from 0 to 1 on the horizontal axis and the rating there from 0 to 1.

This is Norris's pace of 2025, `0:0.94, 0.6:0.99, 1:0.9`: 94 at the start, 99 at his best and 90 at the end.

`driver_statistics.driver_statistics.driver_statistics_info.StatisticInfo_N` sets how much a rating counts in the overall rating, and its value for a driver without a row:

| Rating | Weight | Default |
|---|---|---|
| `experience` | 0.25 | 25 |
| `racecraft` | 1 | 25 |
| `awareness` | 0.25 | 25 |
| `pace` | 2 | 25 |
| `focus` | 0 | 80 |

There are two more sets of the ratings and of the tables below: `driver_statistics.live_driver_statistics`, probably for the ratings updates, and `driver_statistics.story_mode_driver_statistics` for Braking Point (48 drivers). In the live set only some of the ratings differ, the tables are the same. The story has values of its own in both.

## From rating to driving

`driver_statistics.driver_statistics.driver_characteristic_overrides.DriverCharacteristicOverride_N` turns three ratings into six AI characteristics, each with its own curve (`distribution`). The table reads the curves as straight lines between their points:

| Rating | Characteristic | Rating 50 gives | Rating 90 gives |
|---|---|---|---|
| `racecraft` | `aggression`, `reaction_speed` | 0.50 | 0.90 |
| `awareness` | `control` | 0.30 | 0.80 |
| `awareness` | `mistakes` | 0.20 | 0.80 |
| `pace` | `speed_in`, `speed_out` | 0.25 | 0.75 |

- Racecraft counts evenly. Awareness and pace fall off fast below 90, so ten points matter more at the top.
- `experience` and `focus` have no curve here.

## Focus

`driver_statistics.driver_statistics.dynamic_driver_statistics_info.DynamicStatisticInfo_0` changes `focus` with the results of a weekend:

| Field | Stock |
|---|---|
| `race_win_adjustment`, `podium_adjustment`, `top_10_race_adjustment` | 1, 1, 2 |
| `outside_top_10_race_adjustment`, `dnf_adjustment` | -2, -5 |
| `above_expected_race_position_adjustment`, `below_expected_race_position_adjustment` | 2, -2 |
| `pole_position_adjustment`, `fastest_lap_adjustment` | 0.5, 0.5 |
| `initial_level_lower_bound`, `initial_level_upper_bound` | 70, 80 |
| `resting_point_value`, `resting_point_tick` | 50, 1 |

## Form in a race

`ai.driver_variation.in_race.graphs.driver_variation_in_race_N` has 84 curves of an AI driver's form over a session, with 1 as normal. The names say what they are for: `gradual_rise_1`, `bad_race_day_1`, `mid_race_slump`, `great_start_then_drops_off_1`, `fuel_saving_1`, `almost_perfect_race_1`.

- Flags on each row say where the game may use it. 53 rows are free for a race (`available_for_random_race`), 5 for practice, 18 for one-shot qualifying and 7 for each of Q1, Q2 and Q3.
- `ai.driver_variation.in_race.game_modes.game_mode_N` turns the system on per session kind, with `single_player` for a game alone. It is off only in a time trial.
- `ai.driver_variation.in_race.lap_time_variations.lap_time_variations_0` has a `value` of 4.

To keep a curve out of races, set its `available_for_random_race` to `False`. Leave some rows on `True`: what the game does with none is unknown.

## Practice and qualifying runs

`strategy.free_run_types.free_run_N` has the 13 kinds of run an AI car makes:

| Run | Flying laps | Minutes before it starts | Fuel mix | ERS | Tyre |
|---|---|---|---|---|---|
| `installation_lap`, `_2` | 0 | 2 to 4 | lean | none | `Harder` |
| `practice_long`, `_2` | 6 to 7 | 10 to 13 | standard | medium | `Harder` |
| `practice_medium` | 4 to 5 | 9 to 12 | standard | medium | `Medium` |
| `practice_short` | 2 to 3 | 9 to 12 | standard | medium | `Softer` |
| `practice_hotlap` | 1 | 6 to 9 | standard | hotlap | `Softer` |
| `qualifying_1`, `_2`, `_3` | 1 | 6 to 10, 8 to 10, 4 to 8 | max | hotlap | `Softer` |
| `sprint_shootout_1`, `_2`, `_3` | 1 | 6 to 10, 8 to 10, 4 to 8 | max | hotlap | `Medium`, `Medium`, `Softer` |

- The delay is `min_release_delay` to `max_release_delay`. Minutes are a guess from the size of the numbers.
- `usable_in_p1` to `usable_in_q3` and `usable_in_ss1` to `_ss3` say in which session a run is allowed.
- `strategy.track_capacity_graphs.track_capacity_N` says how many cars are on track over a session. In practice the game has two curves, `quiet_start` and `higher_cap`.

## Assists and contact

| Group | Fields | Stock |
|---|---|---|
| `assists.braking_assist` | `low_factor`, `medium_factor` | 0.6, 0.9 |
| `assists.steering_assist` | `low_speed`, `high_speed` | 35, 75 |
| `collision_assistance` | `relTriggerSpeed`, `absTriggerSpeed` | 2, 7.5 |
| `collision_assistance` | `collisionMassModifier_human`, `collisionMassModifier_ai` | 50, 45 |

`assists.sms_steer.sms_steer_N` has 31 steering sets with 47 values each, probably for the gamepad steering. The first is `default`; most others keep older versions, such as `F1_24_Pre_July2023`.

## Example

Awareness counts evenly for mistakes, and the bad race day curve no longer comes up in a race:

```json
{
  "ops": [
    { "op": "set", "select": "driver_statistics.driver_statistics.driver_characteristic_overrides.DriverCharacteristicOverride[_metadata_=awareness_mistakes]",
      "field": "distribution", "value": "@v2@minx:0,maxx:1,miny:0,maxy:1,0:0,0:0,0.25:0.25,0.75:0.75,1:1,1:1,1:1" },
    { "op": "set", "select": "ai.driver_variation.in_race.graphs.driver_variation_in_race[_metadata_=bad_race_day_1]",
      "field": "available_for_random_race", "value": "False" }
  ]
}
```

The curve is the stock one of `racecraft_aggression`. `bad_race_day_2` is already off.

## See also

- [AI](/std/systems/ai) for the handling of the AI cars in code.
- [Key schema](/reference/gamedb/schema) for every field.
