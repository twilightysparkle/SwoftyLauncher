# Race tables

These tables hold the numbers behind penalties, the safety car, red flags, damage, pit stops, tyre wear and breakdowns. An addon changes them with [database operations](/reference/ops/database), without native code.

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. Change one at a time and check it in a race. A row counts for the whole game, so it also changes the modes your addon doesn't touch.
:::

## Penalties

| Table | What it sets | Stock |
|---|---|---|
| `rules.stop_go_penalty` | `penalty_duration`: seconds a car stands still | 10 |
| `rules.speeding_in_the_pit_lane.penalty_level_N` | `level` for the first and each later time, in a race and (`_PQ`) in practice and qualifying | 4, 4, 2, 2 |
| `rules.crossing_pit_white_line.long_race.penalty_level_N`, `rules.crossing_pit_white_line.short_race.penalty_level_N` | `level` for the first and each later time | 2, 4 |
| `rules.illegal_blocking.regular_setting.penalty_level_N` | `level` for blocking, and for blocking under the safety car | 4, 7 |
| `rules.multiple_warnings` | `penalty_frequency`: warnings per penalty | 3 |
| `rules.formation_lap` | `maximum_duration`: seconds | 240 |

A `level` is a step on the game's own scale, not seconds. Which step gives which penalty isn't mapped.

### Penalties not served by the flag

`rules.rule_manager_settings.post_race_penalties` turns an open penalty into seconds. Each table has one row per race length.

| Table | 3 and 5 laps | 9 to 20 laps, 25%, 35% | 50%, 100% |
|---|---|---|---|
| `post_race_penalty_N` | 5 | 10 | 20 |
| `drive_through_penalties.post_race_penalty_N` | 20 | 20 | 20 |
| `stop_go_penalties.post_race_penalty_N` | no row | 5 for 10, 15 and 20 laps, otherwise 10 | 10 |

### Disqualification

`rules.disqualification.disqualification_row_N` has one row per race length: the penalty points, and the number of level 4 and level 5 incidents, that end a driver's race.

| Row | Points | Level 4 incidents | Level 5 incidents |
|---|---|---|---|
| `3_laps` | 200 | 3 | 2 |
| `5_laps` | 300 | 4 | 3 |
| `9_laps`, `10_laps`, `15_laps`, `20_laps`, `25_percent_laps`, `35_percent_laps` | 500 | 5 | 3 |
| `50_percent_laps` | 750 | 7 | 4 |
| `100_percent_laps` | 1000 | 10 | 5 |

### Contact between cars

`rules.car_to_car_collision.factors` gives a contact points from 1 to 10 for each factor and weights them:

| Factor | 1 point | 10 points | Weight |
|---|---|---|---|
| `impact_speed` | 20 | 60 | 0.6 |
| `angle_from_racing_line` | – | – | 1.2 |
| `time_lost_by_opposing_player` | 0.4 s | 2.5 s | 1 |

`rules.car_to_car_collision.regular_setting.grace_period_duration` is 4 seconds.

### Rules per session

`rules.rule_manager_settings.settings_profile_N` has a row per session kind and rules setting: `Practice`, `Qualifying`, `Race`, `Race_Rules_Off`, `Race_Corner_Cutting_Only`, `Race_Red_Flag`, `Formation_Lap` and others. A row turns each rule on or off:

| Field | `Race` | `Race_Rules_Off` |
|---|---|---|
| `car_to_car_collision` | `Regular` | `Off` |
| `corner_cutting` | `Default` | `Off` |
| `illegal_blocking` | `Regular` | `Off` |
| `blue_flags_enabled` | `True` | `False` |
| `jump_starts_enabled` | `True` | `False` |
| `drive_through_penalties_enabled` | `True` | `False` |
| `stop_go_penalties_enabled` | `True` | `False` |

Most `rules.<rule>` groups also have an `is_active` switch for every session at once.

## Safety car and red flag

The safety car works with points: stopped cars, debris and the wet track add up until a threshold is passed. The rows are in `rules.safety_car.logic.conditions.deployment_points.general_properties`.

| Field | Meaning | Stock |
|---|---|---|
| `per_vehicle_debris_points` | Points for the debris of one car | 350 |
| `wetness_thresholds`, `wetness_points` | Points for a wet track | `0.5,0.85` and `0,75,150,200` |
| `increased_frequency_multiplier`, `reduced_frequency_multiplier` | The player's safety car setting: the threshold is multiplied, so a lower number means more safety cars | 0.75, 1.25 |
| `red_flag_increased_frequency_multiplier`, `red_flag_reduced_frequency_multiplier` | The same for red flags | 0.5, 1.5 |
| `beginning_of_race_threshold_multiplier`, `red_flag_beginning_of_race_threshold_multiplier` | A higher threshold early in the race | 1.5, 1.25 |
| `consecutive_deployments_threshold_multiplier` | A higher threshold after a deployment | 1.25 |

| Table | Field | Stock |
|---|---|---|
| `rules.safety_car.logic.conditions.virtual_safety_car_return` | `min_duration`, `max_duration`: seconds | 30, 90 |
| `rules.safety_car.tether` | `inner_radius`, `outer_radius` | 20, 120 |
| `rules.red_flags` | `ers_recovery`: share of the battery given back | 0.25 |

`rules.red_flags.repairs.red_flag_repair_data_N` lists what the stop repairs after 0, 15, 20 and 25 minutes. The front wing is always repaired, the rear wing from 15 minutes, 10% of the body and underbody from 20 and 20% from 25. The diffuser never is.

## Damage

`damage.damage_levels_N` has one row per part. `-1` turns a threshold off.

| Part | `repairable_damage` | `should_pit` | `retirement_damage` | `terminal_damage` | `damage_rate_multiplier` |
|---|---|---|---|---|---|
| `front_wing` | 0.085 | 0.3 | -1 | -1 | `0.5,1,2` |
| `gearbox`, `engine`, `engine_component` | -1 | -1 | 0.8 | 1 | `0.5,1,2` |
| `wheel` | 0.2 | -1 | 0.8 | 1 | `0.5,1,2` |
| `tyre` | 0.2 | 0.75 | -1 | -1 | `0.5,1,2` |
| `brake` | 0.2 | -1 | -1 | -1 | `0.5,1,2` |
| `body`, `underbody` | -1 | -1 | -1 | -1 | `0,0.5,1.0` |
| `rear_wing` | -1 | -1 | -1 | -1 | `0.1,0.45,0.8` |
| `rear_diffuser` | -1 | -1 | -1 | -1 | `0.1,0.25,0.5` |

The three numbers of `damage_rate_multiplier` look like the three damage settings of the menu.

## Breakdowns

`canned_events.Per-race DNFs.Per-race DNF_N` has one row per track with the fewest and the most breakdowns of a race (`Failures.minimum`, `Failures.maximum`) and of each temporary fault (`Faults.<type>.minimum`, `Faults.<type>.maximum`). `Failures.maximum` is 3 on every track.

- `canned_events.Failures.RaceLengthPercentages` scales both numbers: 0.4 for 9, 10 and 15 laps, 0.6 for 20 laps. `canned_events.Faults.RaceLengthPercentages` has 0.4 for all four.
- `MinimumLapCount` is 10 in `canned_events.Failures`, `canned_events.Faults` and `canned_events.Accidents`.

## Pit stops

`pit_crew_training.probabilities.probability_set_N` sets the stop time in seconds by the crew's training level. The `f1` row:

| Training level up to | Time | Chance of a mistake |
|---|---|---|
| 20% | 2.50 to 2.54 | 21 to 30% |
| 40% | 2.45 to 2.50 | 11 to 20% |
| 60% | 2.40 to 2.45 | 6 to 10% |
| 80% | 2.30 to 2.40 | 1 to 5% |
| 100% | 2.24 to 2.30 | 0% |

- An F2 stop takes 4 to 4.3 seconds, without mistakes. A new front wing takes 5.2 seconds (F2: 9.3).
- `pit_crew_training.settings.settings_N` turns mistakes on (`pit_crew_mistakes_enabled`): on in `driver_career` and `my_team_career`, off in `non_career`.
- `pit_crew_training.mistakes.mistake_info_N` is the time each of ten mistakes costs: 0.5 to 1 second for a wheel that comes off slowly, up to 2 for one that goes on slowly, up to 3 for the front wing.
- `pit_lane.pit_times.team_pit_times_N` has the times of ten teams, with and without all upgrades. See [Teams](/std/systems/teams).

## Tyre wear per track

`tyres.tyre_wear_scales.TrackTyreWearScaleSet_N` has the rows `f1`, `f2` and `classic`, each with rows per track and a number per compound. In the `f1` set a softer compound has a lower number:

| Track (`f1`) | `Softer` | `Medium` | `Harder` |
|---|---|---|---|
| `monza` | 18 | 25 | 35 |
| `bahrain` | 22 | 25 | 33 |
| `silverstone` | 23 | 28 | 35 |
| `monaco` | 26 | 40 | 52 |

## Weather forecast and rear light

- `weather.session_weather_data.session_weather_data_N` sets the minutes at which a session has a weather sample, see the table below.
- `weather.drying_line_light_rain` and `weather.drying_line_heavy_rain` are both 0.55.
- `rear_lights.flash_settings_N` sets the flashing rear light in seconds: `raining` is on for 0.2 of every 0.3, `harvesting` for 0.5 with a period of 0.5.

The samples stand in two lists of each row, `weather.session_weather_data.session_weather_data_N.brief_weather_sample_list.session_weather_sample_data_N.minutes_offset` and `weather.session_weather_data.session_weather_data_N.full_weather_sample_list.session_weather_sample_data_N.minutes_offset`. In the stock game both lists are the same:

| Row of `weather.session_weather_data.session_weather_data_N` | `minutes_offset` |
|---|---|
| `short_practice` | 0, 5, 10, 15, 30 |
| `medium_practice` | 0, 5, 10, 15, 30, 45 |
| `full_practice` | 0, 5, 10, 15, 30, 45, 60 |
| `one_shot_qualifying` | 0, 5, 10 |
| `short_qualifying` | 0, 5, 10, 15 |
| `full_qualifying` | 0, 5, 10, 15, 20 |
| `laps_race` | 0, 5, 10 |
| `25%_race` | 0, 5, 10, 15, 30 |
| `50%_race` | 0, 5, 10, 15, 30, 45, 60 |
| `100%_race` | 0, 5, 10, 15, 30, 45, 60, 90, 120 |

For a scripted forecast in code, see [Weather](/std/systems/weather#a-scripted-forecast).

## HUD thresholds

| Row | Field | Stock |
|---|---|---|
| `osd.car_damage[_metadata_=damage]` | `show_panel`, `warning_light`, `early_warning_light` | 0.1, 0.2, 0.4 |
| `osd.car_temperature[_metadata_=temperature]` | `cold`, `hot` | 0.1, 0.9 |
| `osd.drs_distance[_metadata_=drs]` | `min_distance` | 250 |
| `osd.x_mode_distance[_metadata_=x_mode_distance]` | `min_distance` | 300 |
| `osd.ers_distance[_metadata_=ers_distance]` | `min_distance` | 300 |

## Example

A shorter stop-go penalty, a virtual safety car of at least 20 seconds, no slow pit stops in a driver career and softer tyres that last longer at Monza:

```json
{
  "ops": [
    { "op": "set", "select": "rules.stop_go_penalty", "field": "penalty_duration", "value": "5" },
    { "op": "set", "select": "rules.safety_car.logic.conditions.virtual_safety_car_return",
      "field": "min_duration", "value": "20" },
    { "op": "set", "select": "pit_crew_training.settings.settings[_metadata_=driver_career]",
      "field": "pit_crew_mistakes_enabled", "value": "False" },
    { "op": "set", "select": "tyres.tyre_wear_scales.TrackTyreWearScaleSet[_metadata_=f1].track_tyre_wear_scale[_metadata_=monza]",
      "field": "Softer", "value": "22" }
  ]
}
```

Use values in the stock range first, and never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Sessions](/std/systems/sessions) for rules an addon sets per box.
- [Failures, damage and retiring](/std/systems/failures) for what happens in the car.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
