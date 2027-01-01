---
title: AI behaviour tables
description: "How the AI drives in F1 25, as values: overtaking, defending, slipstream, battery, race starts, mistakes and the safety car, with the stock numbers."
---

# AI behaviour tables

These values say how the AI drives: when it defends, how it uses the battery, how it starts a race and when it makes a mistake. An addon changes them with [database operations](/reference/ops/database).

They belong to a **car**, not to a driver or to the difficulty. Every one of the 413 rows of `entrants.vehicles.vehicle` has its own set in `ai_vehicle_config`, 220 values in 30 groups. Almost all are the same for every car of the game. How a driver's rating changes his driving is in [Driver and AI tables](/reference/gamedb/driver-ai-tables).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise. Distances are probably in metres and times in seconds. Speeds don't all have the same unit: 111.76 is 250 mph in metres per second, while the 160 for swerving is probably in km/h.

Fields are written as an addon needs them in `"field"`, from `ai_vehicle_config` on.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts wherever its car drives, so an edit to a car of the game changes your other modes too. For your own season change the rows of its own cars.
:::

## The groups

| Group in `ai_vehicle_config` | What the AI does with it |
|---|---|
| `allow_to_pass` | Lets a faster car by |
| `blocking` | Defends its place |
| `buffer_space_settings` | Space to other cars and to the edge of the track |
| `damage_settings` | Drives more slowly with damage or a puncture |
| `downforce_loss` | Expects less downforce behind another car |
| `drafting` | Drives in a slipstream, with other values behind the player than behind the AI |
| `ers_use` | Uses the battery |
| `exit_fallibility` | Makes mistakes with the throttle at the exit of a corner |
| `gearbox_controller` | Shifts down |
| `lost_control` | Notices a spin and catches the car |
| `merge_rates`, `merge_to_racing_line` | Moves across the track and back to its line |
| `overtake` | Chooses a side and dives into a corner |
| `pedal_controller`, `throttle_pid_settings` | Works the pedals |
| `steering_controller`, `steering_pid_settings` | Turns the wheel |
| `race_start` | Launches the car |
| `retire`, `spinning_out` | Parks a broken car, and ends a spin |
| `speed_limit_settings` | Drives slowly after the race, with a puncture or before it retires |
| `swerve` | Warms its tyres |
| `traction_control`, `trailbraking` | Limits the wheelspin and brakes into the corner |
| `under_safety_car` | Drives behind the safety car |
| `yielding` | Gives way in the pit lane and to a faster car |
| `celebration`, `doughnut` | Celebrates after the race |
| `formation_lap`, `physics_settings` | Parks on the grid, and one value for tight turns |

All fields are in the [Key schema](/reference/gamedb/schema). The tables below hold those that change a race the most.

## Battery

Most of the values that differ between the cars of 2025 and those of 2026 are here. The `…_2026_equal_performance` cars have the values of 2025, and the `…_story` cars have three of their own. A battery of 1 is full:

| Field | 2025 | 2026 | What it says |
|---|---|---|---|
| `ai_vehicle_config.ers_use.push_to_overtake_battery_level` | 0.25 | 0.25 | Battery from which it pushes to overtake |
| `ai_vehicle_config.ers_use.push_to_close_gap_battery_level` | 0.6 | 0.5 | Battery from which it pushes to close a gap |
| `ai_vehicle_config.ers_use.push_to_close_gap_time_to_car_ahead` | 0.6 | 0.8 | Seconds to the car ahead for that |
| `ai_vehicle_config.ers_use.push_to_build_gap_battery_level` | 0.7 | 0.75 | Battery from which it pushes to get away |
| `ai_vehicle_config.ers_use.push_to_build_gap_time_to_car_behind` | 2 | 1 | Seconds to the car behind for that |
| `ai_vehicle_config.ers_use.push_to_defend_battery_level` | 1 | 0.75 | Battery from which it pushes to defend |
| `ai_vehicle_config.ers_use.push_to_defend_speed_differential` | 2 | 5 | Difference in speed for that |
| `ai_vehicle_config.ers_use.push_on_in_or_out_lap_battery_level` | 0.47 | 0.5 | Battery from which it pushes on a lap into or out of the pits |
| `ai_vehicle_config.ers_use.switch_from_none_to_medium_in_race_battery_level` | 0.45 | 0.2 | Battery from which it deploys again in a race |
| `ai_vehicle_config.ers_use.switch_from_medium_to_none_in_race_battery_level` | 0.1 | 0.01 | Battery at which it stops to charge |

The groups `ai_vehicle_config.ers_use.xmode_enabled` and `ai_vehicle_config.ers_use.xmode_passive` hold battery levels of their own for the straight mode.

## Slipstream

The AI has one set of these values for the player, in `ai_vehicle_config.drafting.drafting_a_human`, and one for another AI car, in `ai_vehicle_config.drafting.drafting_an_ai`. Put one of the two in front of a field, as in `ai_vehicle_config.drafting.drafting_a_human.draft_start_time`:

| Field | Behind the player | Behind the AI | What it says |
|---|---|---|---|
| `draft_start_time` | 0.51 | 0.36 | Gap at which it goes into the slipstream |
| `draft_end_time` | 0.56 | 0.46 | Gap at which it leaves it |
| `draft_approach_speed_needed` | -3.25 | -0.8 | How much faster it has to be |
| `draft_potential_speed_gain_needed` | 5 | 5 | Speed it has to gain from it |
| `draft_max_correction` | 0.095 | 0.075 | How far it steers for it |

From 3.5 seconds before a braking zone it no longer starts a slipstream (`ai_vehicle_config.drafting.time_to_braking_zone_to_start_drafting`), and 2.5 seconds before it leaves one (`ai_vehicle_config.drafting.time_to_braking_zone_to_stop_drafting`).

## Defending and space

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.blocking.safe_blocking_distance` | 1.75 | Distance at which it may still move in front of a car |
| `ai_vehicle_config.blocking.safe_blocking_distance_at_race_start` | 1.5 | The same just after the start |
| `ai_vehicle_config.blocking.block_pulled_out_factor` | 0.33 | Factor when the other car has already pulled out |
| `ai_vehicle_config.blocking.radius_for_sharp_corner_blocking` | 105 | Radius up to which a corner counts as tight |
| `ai_vehicle_config.blocking.need_to_leave_space_offset` | 2 | Room it leaves for a car beside it |

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.buffer_space_settings.follow_buffer_min_distance` | 0.5 | Smallest distance to the car ahead |
| `ai_vehicle_config.buffer_space_settings.follow_buffer_max_distance` | 10 | Largest distance |
| `ai_vehicle_config.buffer_space_settings.follow_buffer_speed_percentage` | 0.05 | Share of the speed it adds to that distance |

## Letting a faster car by

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.allow_to_pass.allow_to_pass_gap` | 2 | Gap at which it lets the car by |
| `ai_vehicle_config.allow_to_pass.min_look_ahead_dist` | 50 | Shortest distance at which it looks for a place |
| `ai_vehicle_config.allow_to_pass.max_look_ahead_dist` | 200 | Longest distance |
| `ai_vehicle_config.allow_to_pass.yield_pullout_dist` | 100 | Distance it takes to move aside |
| `ai_vehicle_config.allow_to_pass.dist_needed_after_racing_line_yield` | 100 | Free distance it needs after that |

## Race start

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.race_start.race_start_time` | 4 | Seconds that count as the start |
| `ai_vehicle_config.race_start.rev_time_min` | 0.2 | Shortest time for which it revs |
| `ai_vehicle_config.race_start.rev_time_max` | 3.7 | Longest time |
| `ai_vehicle_config.race_start.poor_traction_max_speed` | 92 | Speed up to which a bad start can slow it down |

The engine speed on the grid is `ai_vehicle_config.race_start.min_rpm` and `ai_vehicle_config.race_start.max_rpm`: 8200 to 13500 for the F1 cars of 2026 and 3800 to 17200 for all others. The curves `ai_vehicle_config.race_start.random_to_traction_scalar_mod` and `ai_vehicle_config.race_start.random_to_traction_scalar_mod_wet` turn a random number into a better or a worse start.

For a season with old engines set the two rpm values to fit the engine.

## Mistakes and spins

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.exit_fallibility.max_yaw_angle_deg` | 23 | Largest angle of the car it lets a mistake reach, in degrees |

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.lost_control.spin_initiate_angle` | 0.3 | Angle at which a spin begins |
| `ai_vehicle_config.lost_control.spin_continue_angle` | 0.2 | Angle at which it goes on |
| `ai_vehicle_config.lost_control.recovery_time` | 2 | Seconds it needs to catch the car |

How large a mistake with the throttle can be is in three curves: `ai_vehicle_config.exit_fallibility.max_throttle_error_by_grip_dry`, `ai_vehicle_config.exit_fallibility.max_throttle_error_by_grip_wet` and `ai_vehicle_config.exit_fallibility.max_throttle_error_by_mass`.

## Damage

A damaged AI car drives more slowly by itself:

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.damage_settings.aero_speed_reduction_factor` | 0.12 | Speed it takes off with a broken wing |
| `ai_vehicle_config.damage_settings.aero_brake_distance_increase_factor` | 0.1 | How much earlier it brakes with a broken wing |
| `ai_vehicle_config.damage_settings.burst_speed_reduction_factor` | 0.325 | Speed it takes off with a burst tyre |
| `ai_vehicle_config.damage_settings.burst_brake_distance_increase_factor` | 0.25 | How much earlier it brakes with a burst tyre |

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.speed_limit_settings.puncture_speed_limit` | 40 | Highest speed with a puncture |
| `ai_vehicle_config.speed_limit_settings.pre_retirement_speed_limit` | 30 | Highest speed before it parks the car |
| `ai_vehicle_config.speed_limit_settings.post_race_speed_limit` | 111.76 | Highest speed after the race |

## Behind the safety car and in the formation lap

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.under_safety_car.delta_pace_time_adjustment` | 0.5 | Seconds by which it corrects its pace |

The gaps to the car ahead are the curves `ai_vehicle_config.under_safety_car.small_follow_gap` and `ai_vehicle_config.under_safety_car.large_follow_gap`, by speed.

| Field | Stock | What it says |
|---|---|---|
| `ai_vehicle_config.swerve.min_num_swerves` | 4 | Fewest swerves in a row |
| `ai_vehicle_config.swerve.max_num_swerves` | 6 | Most swerves in a row |
| `ai_vehicle_config.swerve.min_time_between_swerves` | 3 | Shortest pause |
| `ai_vehicle_config.swerve.max_time_between_swerves` | 8 | Longest pause |
| `ai_vehicle_config.swerve.swerve_width` | 0.6 | Width of a swerve |
| `ai_vehicle_config.swerve.swerve_speed_cap_dry` | 160 | Speed up to which it swerves in the dry |
| `ai_vehicle_config.swerve.swerve_speed_cap_wet` | 0 | The same in the wet: 0 means it doesn't |

## Example

The Ferrari of 2025 gets two battery values of the 2026 cars, so it pushes earlier to defend and to close a gap:

```json
{
  "ops": [
    { "op": "set", "select": "entrants.vehicles.vehicle[_metadata_=ferrari_2025]",
      "field": "ai_vehicle_config.ers_use.push_to_defend_battery_level", "value": "0.75" },
    { "op": "set", "select": "entrants.vehicles.vehicle[_metadata_=ferrari_2025]",
      "field": "ai_vehicle_config.ers_use.push_to_close_gap_battery_level", "value": "0.5" }
  ]
}
```

For a whole grid write one such line per car.

## See also

- [AI](/std/systems/ai) to change these values from code, also live and for one car.
- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for the ratings and the form of a driver.
- [Car physics and handling](/std/systems/car-physics) for the car the AI drives.
