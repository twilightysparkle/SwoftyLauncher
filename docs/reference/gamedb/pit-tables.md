# Pit lane and pit crew tables

These tables hold how the cars drive in to their pit box and out again on each track, and how the pit crew works. You need them for a track of your own or for another pit crew. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

These numbers are on other pages:

- [Race tables](/reference/gamedb/race-tables#pit-stops) has the stop times and mistakes by training level, and the seconds a mistake costs.
- [Limit tables](/reference/gamedb/limit-tables) has the longest normal stop per team, from `pit_lane.pit_times.team_pit_times`. A new team needs a row of its own there, see [Teams](/std/systems/teams).
- [Track setting tables](/reference/gamedb/track-setting-tables#laps-fuel-and-pit-stop) has the speed limit in the pit lane.

## Way in and out of the box

`pit_lane.spline_generation.track_spline_generation` has 45 rows, each named after a track. `styria` is the only track of `tracks.Track` without a row, and `hockenheim`, `nurburgring` and `sepang` have a row here but none in `tracks.Track`. By the names, the game builds the line of a car between the pit lane and its box from them. *Normal* is probably a car that has to steer around another box, and *pull through* a car that has room to drive straight.

| Field | Lowest | Middle | Highest | What it probably says |
|---|---|---|---|---|
| `box_entry_distance_multiplier` | 2.15 (`mexico`) | 3.5 | 5.3 (`spa_francorchamps`) | Factor for the distance at which a car turns in to its box |
| `box_entry_normal_multiplier` | 5 (`hockenheim`, `montreal`) | 12 | 20 (`austria`, `austria_reverse`) | Factor for the curve of a normal turn-in |
| `box_entry_normal_interpolatation_first` | 0.145 (`bahrain_pad`) | 0.6 | 0.811 (3 tracks) | Shape of the normal turn-in, first part |
| `box_entry_normal_interpolatation_second` | 0.07 (`hockenheim`) | 0.265 | 0.814 (`sochi`) | The same, second part |
| `box_entry_normal_interpolatation_third` | 0 (31 tracks) | 0 | 0.4 (`sepang`) | The same, third part |
| `box_entry_pull_through_proportion_first` | 0.091 (`portimao`) | 0.25 | 0.479 (`hungaroring`) | Shape of the way in when the car pulls through, first part |
| `box_entry_pull_through_proportion_second` | 0.148 (`baku`) | 0.268 | 0.423 (`shanghai`) | The same, second part |
| `box_exit_normal_hold_line_distance_multiplier` | 1.29 (`mexico`) | 2.05 | 5.46 (3 tracks) | Factor for how long a car holds its line on a normal way out |
| `box_exit_normal_max_hold_distance` | 16.1 (3 tracks) | 40 | 69.7 (`monza`) | Longest distance it holds that line |
| `box_exit_normal_intermediate_spline_knot_proportion` | 0.136 (`spa_francorchamps`) | 0.202 | 0.331 (`monza`) | Place of the point between box and lane on a normal way out |
| `box_exit_pull_through_hold_line_distance_multiplier` | 2.24 (3 tracks) | 3.4 | 5.55 (`suzuka_east`, `suzuka24`) | The hold factor when the car pulls through |
| `box_exit_pull_through_max_hold_distance` | 20 (`spa_francorchamps`) | 40 | 50.8 (`baku`, `brazil`) | Longest distance when the car pulls through |
| `box_exit_pull_through_intermediate_spline_knot_proportion` | 0.129 (3 tracks) | 0.2 | 0.312 (`jeddah`) | Place of that point when the car pulls through |

The distances are probably in metres. `interpolatation` is the spelling of the game, so write it that way.

Three fields are the same on nearly every track:

| Field | Stock | Other value | What it probably says |
|---|---|---|---|
| `box_exit_max_box_id_that_can_pull_through` | 10 | 9 on `baku`, `monaco` | Highest box number from which a car can pull through on the way out |
| `garage_order_reversed` | `False` | `True` on `suzuka` | The garages stand in the opposite order along the pit lane |
| `queue_distance` | 8.96 | 7.518 on `singapore` | Distance between a waiting car and the box, when both cars of a team stop together |

`suzuka24` and `suzuka_east` have `False` there. Some tracks share all their values: `austria` = `austria_reverse`; `catalunya` = `madrid`; `melbourne` = `melbourne24`; `texas` = `texas_nat`; `imola` = `imola_prototype` = `imola24`; `las_vegas` = `losail` = `miami24`. So the game itself uses the same values on different circuits, such as `catalunya` and `madrid`.

## Sliding in the pit lane

`pit_lane.track_slide_settings` has 43 rows, for the same tracks except two: `hockenheim` and `nurburgring` have a row in the table above and none here. By the names, a car slides a little as it stops or pulls away:

| Field | Stock | What it probably says |
|---|---|---|
| `chance` | 0 | Chance of a slide |
| `min_degrees` | 0.01 | Smallest angle |
| `max_degrees` | 10 | Largest angle |
| `begin_slide` | 0.75 | Start of the slide |
| `peak_slide` | 0.92 | Moment of the largest angle |
| `end_slide` | 1.4 | End of the slide |

`chance` is 0 on every track, so by the name the slide never happens in the stock game. The angles above are those of 35 tracks. Both are 0 on the others: `baku`, `monaco`, `silverstone`, `singapore`, `spa_francorchamps`, `suzuka`, `zandvoort`, `zandvoort_reverse`.

## A track of your own

In both tables an added track gets a copy of the row of its slot track (`copy_slot` in the track's `manifest.json`), or of its base track (`copy_from_track`) when the slot has none, such as `styria`. See [How tracks are installed](/reference/installing-tracks#the-database). A track code that already has a row, such as `bahrain24`, keeps its own. A table named in `skip_tables` gives the track no row. Look at the row your track gets first:

- A track on the slot of `suzuka` also takes over `garage_order_reversed` `True`.
- A track on the slot of `baku` or `monaco` takes over the 9 in `box_exit_max_box_id_that_can_pull_through`, and one on `singapore` the shorter `queue_distance`.
- `spa_francorchamps` has the highest `box_entry_distance_multiplier`, 5.3. The middle of all tracks is 3.5.

Change the copy with `table_overrides` in the `activation` part of the `manifest.json`. The tables are called `pit_spline_generation` and `pit_track_slide` there. This sets the middle value for the turn-in and the usual garage order:

```json
{
  "activation": {
    "table_overrides": [
      { "table": "pit_spline_generation", "path": "box_entry_distance_multiplier", "value": "3.5" },
      { "table": "pit_spline_generation", "path": "garage_order_reversed", "value": "False" }
    ]
  }
}
```

[Track packages](/reference/mods/tracks#the-manifest) has the rules for `table_overrides`. A database operation works too: the build adds the tracks before it runs the operations.

## Which crew a mode uses

`pit_crew_training.probabilities.probability_set` has 4 sets. A set has one row `probability` per training level, and `max_training_level_percent` is the level up to which the row counts.

| Set | Rows | Stop time | New front wing | Largest chance of a mistake |
|---|---|---|---|---|
| `f1` | 5 | 2.24 to 2.54 | 5.2 | 30% |
| `f2` | 5 | 4 to 4.3 | 9.3 | none |
| `f1_equal_performance` | 1 | 2.24 | 5.2 | none |
| `f2_equal_performance` | 1 | 4 | 9.3 | none |

Times are in seconds, over all rows of the set. A setup mode names its set in two fields of `game_setup.game_setup_modes.game_setup_mode`:

| Modes | `pit_crew_training_probability_set` | `pit_crew_training_probability_set_equal_performance` |
|---|---|---|
| `f1_26`, `f1`, `classic` | `f1` | `f1_equal_performance` |
| `f2` | `f2` | `f2_equal_performance` |

So a season with a mode of its own can have a crew of its own: add a set and name it in the mode. By its name, `enable_pitstops` of the same row switches the pit stops on. More about the modes is in [Game mode and session tables](/reference/gamedb/game-mode-tables#setup-modes).

The database doesn't say when a set counts and when `pit_lane.pit_times.team_pit_times` does. For slower or faster stops change both.

`pit_crew_training.settings.settings` probably holds the training level a crew starts with, `default_pit_crew_training_level_percent`: 0 in `my_team_career`, 0 in `non_career`, 50 in `driver_career`.

The crew's animation probably comes from the vehicle package of the car: `entrants.vehicles.vehicle_packages.vehicle_package.pit_stop_asset_group` names its files, such as `[ANIMATION_PACKAGE]/scenes/pitstops/f1/pitstop_25` for `f1_2025` and `[ANIMATION_PACKAGE]/scenes/pitstops/1980/pitstop` for `f1_classic`.

## Mistakes

`pit_crew_training.mistakes.mistake_info` has a row for each of the ten mistakes:

| Row | `type` | `animation_name` | `event_node_name` | `stat_id` |
|---|---|---|---|---|
| `slow_front_left_wheel_removal` | Wheel | `FLOFF` | `flw_removal` | 0 |
| `slow_front_right_wheel_removal` | Wheel | `FROFF` | `frw_removal` | 1 |
| `slow_back_left_wheel_removal` | Wheel | `RLOFF` | `blw_removal` | 2 |
| `slow_back_right_wheel_removal` | Wheel | `RROFF` | `brw_removal` | 3 |
| `slow_front_left_wheel_attachment` | Wheel | `FLON` | `flw_attach` | 4 |
| `slow_front_right_wheel_attachment` | Wheel | `FRON` | `frw_attach` | 5 |
| `slow_back_left_wheel_attachment` | Wheel | `RLON` | `blw_attach` | 6 |
| `slow_back_right_wheel_attachment` | Wheel | `RRON` | `brw_attach` | 7 |
| `slow_front_wing_removal` | Wing | `MOFF` | `fwing_removal` | 8 |
| `slow_front_wing_attachment` | Wing | `MON` | `fwing_attach` | 9 |

`animation_name` is probably the part of the crew animation that runs slowly, and `event_node_name` the step of the stop it belongs to. Leave both as they are, unless your own animation has other names.

`cinematic_vo_name` and `immersive_vo_name` probably name the voice line for the two ways to watch a stop, such as `PitStopCinematic_FrontLeftWheel_Removal` and `PitStopImmersive_FrontLeftWheel_Removal`.

`pit_crew_training.pitstop_results.pitstop_result` only has the names `Bad`, `Good`, `Perfect`, without any limits in seconds.

## Pit stop mini game

`pit_crew_training.mini_game` probably belongs to the stop the player drives into the box by hand. It has one row for all tracks:

| Path | Stock | What it probably says |
|---|---|---|
| `pit_crew_training.mini_game.parking_box` | 2.1 x 4.5 x 2 | Size of the area to stop in: width x depth x height |
| `pit_crew_training.mini_game.AR_objects.visual_box`, `pit_crew_training.mini_game.AR_objects.visual_gate` | 1 x 1 x 1 | Size of the box and the gate drawn on the ground, probably as a factor |
| `pit_crew_training.mini_game.AR_objects.colour_alpha` | 200 | Opacity of the drawing, probably out of 255 |
| `pit_crew_training.mini_game.AR_objects.fade_enabled` | `False` | Fades the drawing out close to the car |
| `pit_crew_training.mini_game.AR_objects.near_fade_start_distance`, `pit_crew_training.mini_game.AR_objects.near_fade_end_distance` | 0, 5 | Distances of that fade |

## Example

A crew that needs 20 to 30 seconds for a stop and 60 for a new front wing, and makes no mistakes, for a season that has already added its own setup mode `my_season`. The copied set has a single row, so the training level doesn't matter:

```json
{
  "ops": [
    { "op": "add-row", "table": "pit_crew_training.probabilities",
      "from": "pit_crew_training.probabilities.probability_set[_metadata_=f1_equal_performance]",
      "set": { "_metadata_": "slow_crew" } },
    { "op": "set", "select": "pit_crew_training.probabilities.probability_set[_metadata_=slow_crew].probability[_metadata_=probability]",
      "field": "min_routine_pit_stop_time", "value": "20" },
    { "op": "set", "select": "pit_crew_training.probabilities.probability_set[_metadata_=slow_crew].probability[_metadata_=probability]",
      "field": "max_routine_pit_stop_time", "value": "30" },
    { "op": "set", "select": "pit_crew_training.probabilities.probability_set[_metadata_=slow_crew].probability[_metadata_=probability]",
      "field": "estimated_front_wing_change_time", "value": "60" },
    { "op": "set", "select": "game_setup.game_setup_modes.game_setup_mode[_metadata_=my_season]",
      "field": "pit_crew_training_probability_set", "value": "slow_crew" },
    { "op": "set", "select": "game_setup.game_setup_modes.game_setup_mode[_metadata_=my_season]",
      "field": "pit_crew_training_probability_set_equal_performance", "value": "slow_crew" }
  ]
}
```

This changes the crew's set only. The times in `pit_lane.pit_times.team_pit_times` stay as they are, so change those of the season's teams too if the stops don't get slower.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).
The two track tables are an exception: there the game checks whether a track has a row, see [Adding a track](/reference/gamedb/recipes#adding-a-track).

## See also

- [Pit stops](/reference/std/pit-stops) to hold a car in its box from a plugin.
- [Pit lane](/reference/std/pitlane) for the garage and the pit box of each car.
- [Contents of a track](/reference/mods/track-contents) for the pit line and the triggers in the pit lane.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
