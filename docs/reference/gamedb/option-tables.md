# Option and difficulty tables

These tables hold every setting of the game: the values it can have, its default, and when it is locked. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A default probably counts for a new save only, and a player who has changed an option keeps their own value.

To lock or preset options in your own content use [UI](/std/systems/ui).

## How an option is stored

`options_system.options` has 20 sections with 589 options, for example `game`, `career`, `audio`, `gfx` and `controls`. An option is a row of `options_system.options.<section>.options_folder.option`. The assists and the rules below are in the section `game`, the career options in `career`. An option with a value has one of these (headings, for example, have neither):

- a table `value` with one row per choice. `is_default` marks the default.
- a table `value_range` with `min_value`, `max_value` and `default_value`.

## Assists

| Option | Values | Default |
|---|---|---|
| `steering_assist` | `off`, `on` | `on` |
| `braking_assist` | `off`, `low`, `medium`, `high` | `high` |
| `abs` | `off`, `on` | `on` |
| `traction_control` | `off`, `medium`, `full` | `full` |
| `dynamic_racingline` | `off`, `corners_only`, `always_on` | `always_on` |
| `dynamic_racingline_type` | `two_d`, `three_d` | `three_d` |
| `gearbox` | `manual_and_clutch`, `manual`, `manual_and_suggested`, `automatic` | `automatic` |
| `pit_assist` | `off`, `on` | `on` |
| `pit_release_assist` | `off`, `on` | `on` |
| `ers_mode` | `manual`, `automatic` | `automatic` |
| `auto_drs_mode` | `manual`, `automatic` | `automatic` |
| `auto_fuel_mode` | `manual`, `automatic` | `manual` |

Most assists also have a row `restriction_…` with the same values.

## Simulation and rules

| Option | Values | Default |
|---|---|---|
| `ai_strength` | 0 to 110 | 31 |
| `adaptive_ai` | `off`, `normal`, `super_slow` | none |
| `car_performance` | `realistic`, `equal` | `equal` |
| `recovery_mode` | `none`, `flashback`, `auto_reset` | `flashback` |
| `flashbacks` | `low`, `medium`, `high`, `unlimited` | `unlimited` |
| `simulation_surface_type` | `casual`, `realistic` | `realistic` |
| `low_fuel_mode` | `easy`, `hard` | `easy` |
| `race_starts` | `off`, `on` | `off` |
| `tyre_carcass` | `off`, `on` | `on` |
| `tyre_temp_pit_sim` | `on`, `off` | `on` |
| `vehicle_damage` | `off`, `reduced`, `full`, `realistic` | `reduced` |
| `vehicle_damage_rate` | `slow`, `standard`, `simulation` | `standard` |
| `simulation_collisions_enabled` | `off`, `PlayersOnly`, `on` | `on` |
| `collisions_off_first_lap_only` | `off`, `on` | `off` |
| `rules_and_penalties_mode` | `off`, `corner_cutting_only`, `on` | `on` |
| `corner_cutting_mode` | `regular`, `strict` | `regular` |
| `parc_ferme_rules` | `off`, `on` | `on` |
| `pit_type` | `automatic`, `cinematic`, `immersive` | `immersive` |
| `safety_car_frequency` | `off`, `reduced`, `standard`, `increased` | `standard` |
| `red_flag_frequency` | `off`, `reduced`, `standard`, `increased` | `standard` |
| `formation_lap` | `off`, `on` | `off` |

## Career

| Option | Values | Default |
|---|---|---|
| `driver_moves` | `Off`, `On` | `On` |
| `driver_move_frequency` | `Off`, `Reduced`, `Balanced`, `Increased` | `Balanced` |
| `driver_retirements` | `off`, `on` | `on` |
| `rivalry_length` | `default`, `extended` | `default` |
| `department_event_frequency` | `reduced`, `default`, `increased` | `default` |
| `driver_contract_length` | `default`, `mid_season`, `full_season` | `default` |
| `player_resource_gain_rate` | `Reduced`, `Default`, `Increased` | `Default` |
| `ai_resource_gain_rate` | `Reduced`, `Default`, `Increased` | `Default` |
| `player_team_cash_rate` | `Reduced`, `Default`, `Increased` | `Default` |
| `ai_team_cash_rate` | `Reduced`, `Default`, `Increased` | `Default` |
| `faults_and_failures` | `off`, `low`, `standard` | `off` |
| `fault_severity` | `low`, `standard`, `high` | `low` |
| `ai_can_recruit_icon` | `off`, `sometimes`, `often` | `sometimes` |

`faults_and_failures` is off by default. More about breakdowns is in [Failures](/std/systems/failures).

## Presets

`options_system.presets.preset` fills several options at once. Each has rows in `options_system.presets.preset.settings.value_subset`, with the option and its value in the field `values`: `braking_assist,high`, for example. The five driver levels:

| Option | Beginner | Amateur | Experienced | Professional | Elite |
|---|---|---|---|---|---|
| `braking_assist` | `high` | `medium` | `off` | `off` | `off` |
| `abs` | `on` | - | `off` | `off` | `off` |
| `traction_control` | `full` | `full` | `full` | `medium` | `off` |
| `dynamic_racingline` | `always_on` | `always_on` | `corners_only` | `off` | `off` |
| `dynamic_racingline_type` | `three_d` | `three_d` | `three_d` | `three_d` | `three_d` |
| `gearbox` | `automatic` | `automatic` | `automatic` | `automatic` | `manual` |
| `pit_assist` | `on` | `on` | `on` | `off` | `off` |
| `pit_release_assist` | `on` | `on` | `on` | `off` | `off` |
| `ers_mode` | `automatic` | `automatic` | `manual` | `manual` | `manual` |
| `auto_drs_mode` | `automatic` | `automatic` | `manual` | `manual` | `manual` |
| `steering_assist` | `on` | `off` | `off` | `off` | `off` |

The three racing styles:

| Option | Casual | Standard | Expert |
|---|---|---|---|
| `steering_assist` | `on` | - | - |
| `braking_assist` | `high` | - | - |
| `recovery_mode` | `auto_reset` | - | - |
| `adaptive_ai` | `normal` | - | `off` |
| `pit_type` | `cinematic` | - | - |
| `press_interview_clock_speed` | `off` | `off` | `off` |
| `drift_assist` | `on` | - | - |

A dash means that the preset leaves the option alone.

## Defaults per mode

`options_system.game_mode_defaults` changes the defaults for a mode. Time Trial has these:

| Option | Value |
|---|---|
| `car_performance_state` | `equal` |

## When an option is locked

`options_system.restrictions` holds 64 rules between options. A rule has a value that sets it off, and the values it takes away from other options.

`options_system.context` does the same for a place in the game, mostly a mode or a setup mode. In its rows `value_subset` the field `values` starts with the option, and the rest are values. `session_length,3_laps` belongs to the option `session_length`, for example.

## Difficulty settings

The table `difficulty.settings` holds fixed sets for some modes: `featured_event`, `hardcore`, `career`, `career_f2_taster_restrictions`, `hardcore_f2_taster`, `sm`. `hardcore` sets most fields to the hardest value:

| Field | Value |
|---|---|
| `aiStrength` | `110` |
| `camera` | `cockpit_cam` |
| `cornerCuttingMode` | `strict` |
| `driver_proficiency` | `elite` |
| `formationLap` | `on` |
| `formationLapType` | `Immersive` |
| `osdAvailable` | `off` |
| `parcFermeRules` | `on` |
| `raceStarts` | `off` |
| `race_style` | `realistic` |
| `recovery_mode` | `none` |
| `rules_and_penalties` | `on` |
| `safetyCarFrequency` | `standard` |
| `safetyCarMode` | `Immersive` |
| `tyre_carcass` | `on` |
| `vehicleDamage` | `realistic` |

An `aiStrength` of -1, as `featured_event`, `career`, `career_f2_taster_restrictions` and `sm` have, probably means that the player's value stays.

## Example

Breakdowns on by default. That probably works for the racing style `expert` only, because a rule takes `low` and `standard` away in the other two:

```json
{
  "ops": [
    { "op": "set", "select": "options_system.options.career.options_folder[_metadata_=career].option[_metadata_=faults_and_failures].value[_metadata_=off]",
      "field": "is_default", "value": "False" },
    { "op": "set", "select": "options_system.options.career.options_folder[_metadata_=career].option[_metadata_=faults_and_failures].value[_metadata_=standard]",
      "field": "is_default", "value": "True" }
  ]
}
```

Move the default like this, in two steps: one value loses `is_default` and another gets it.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [UI](/std/systems/ui) for the options of your own content.
- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for what `ai_strength` does.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
