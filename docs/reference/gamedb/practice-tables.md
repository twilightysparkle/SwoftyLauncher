# Practice programme tables

These tables set the targets of the practice programmes in a race weekend. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Two folders

The game has two copies of every table: `practice_programmes_25` for the seasons 2023 to 2025, and `practice_programmes_26` for 2026. `practice_programmes.practice_programme_folder` says which season uses which folder, in the field `seasons`. The paths below name the folder of 2025. With `practice_programmes_26` at the front they work for 2026.

`practice_programmes_25.programmes.practice_programme` lists the programmes: `track_acclimatisation`, `tyre_wear_management`, `qualifying_pace_evaluation`, `fuel_management`, `race_pace_evaluation`, `ers_management`, `free`.

## Target times per track

Five of the programmes have one row per track. The target is probably a factor on a reference lap time, so a smaller number is a harder target. Baku and Monaco have their own values, all other tracks are equal:

| Programme | Field | 2025 | 2025, Baku and Monaco | 2026 | 2026, Baku and Monaco |
|---|---|---|---|---|---|
| ERS management | `lap_time_multiplier` | 1.0275 | 1.0325 | 1.0325 | 1.0375 |
| Fuel management | `lap_time_multiplier` | 1.0375 | 1.0425 | 1.04 | 1.045 |
| Race pace | `target_time_mult` | 1.03 | 1.035 | 1.045 | 1.05 / 1.045 |
| Tyre wear, dry tyres | `time_multipliers.Medium` | 1.045 | 1.05 | 1.055 | 1.06 |
| Tyre wear, intermediate | `time_multipliers.Intermediate` | 1.05 | 1.055 | 1.06 | 1.065 |
| Tyre wear, wet | `time_multipliers.Wet` | 1.05 | 1.055 / 1.06 | 1.06 | 1.065 / 1.07 |

Where two numbers are given, the first is for Baku and the second for Monaco. The dry tyres have a field each: `time_multipliers.Softer`, `time_multipliers.Medium` and `time_multipliers.Harder`.

The tables:

| Programme | Table |
|---|---|
| ERS management | `practice_programmes_25.ers_management.per_track_settings.ers_management_track_settings` |
| Fuel management | `practice_programmes_25.fuel_management.per_track_settings.fuel_management_track_settings` |
| Qualifying pace | `practice_programmes_25.quali_pace.per_track_settings.quali_pace_track_settings` |
| Race pace | `practice_programmes_25.race_pace_evaluation.per_track_settings.race_pace_track_settings` |
| Tyre wear | `practice_programmes_25.tyre_wear_track_settings` |

A new track has no rows here, so give it its own. What the game does with a programme that finds none isn't known. `sepang` has two rows in the race pace table, so a selector by its label is not unique there.

## Pass and excellent

These values are the same for every track and in both folders:

| Programme | Field | Value |
|---|---|---|
| ERS management | `pass_battery_delta` | 0 |
| ERS management | `excellent_battery_delta` | 0.2 |
| Fuel management | `pass_multiplier` | 1 |
| Fuel management | `excellent_multiplier` | 0.94 |
| Fuel management | `fuel_to_save_multiplier` | 1 |
| Qualifying pace | `pass_multiplier` | 1 |
| Qualifying pace | `excellent_multiplier` | 0.99 |
| Qualifying pace | `progress_tyre_wear` | 2 |
| Tyre wear | `passMultiplier` | 1 |
| Tyre wear | `excellentMultiplier` | 0.82 |
| Tyre wear | `usableTyreWearRange` | 0.5 |
| Tyre wear | `shortRaceMediumLength` | 3 |

## Passive objectives

Passive objectives run next to the programme. By their fields they pay with a discount on an upgrade. `practice_programmes_25.passive_objectives.passive_objective` holds them, with the programmes they can appear in:

| Objective | `enabled` | Programmes |
|---|---|---|
| `fast_sector_1` | true | track, qualifying, free |
| `fast_sector_2` | true | track, qualifying, free |
| `fast_sector_3` | true | track, qualifying, free |
| `clean_laps` | true | all seven |
| `top_speed` | true | track, qualifying, race pace, ERS, free |
| `consistant` | false | none |
| `low_fuel` | true | fuel |
| `drs` | true | track, tyre, qualifying, fuel, race pace, free |
| `track_acclimatisation` | true | track |
| `fuel_consumption` | true | race pace |
| `downforce` | true | race pace, ERS |
| `weight_distribution` | true | track, qualifying |
| `tyre_wear` | true | tyre, race pace |
| `clean_sector` | true | all seven |
| `tyre_temperature` | true | tyre |
| `racing_line` | true | all seven |

The table shows 2025. In 2026 `drs` is off and lists no programme, the other rows have the same programmes. Each row has `minimum_discount` 40 and `maximum_discount` 60, and the upgrades it can pay for in `upgrade_categories`. In 2026 those lists no longer have `MotorGeneratorUnitHeatDurability`.

`practice_programmes_25.passive_objectives` itself holds the limits, the same in both folders:

| Field | Value |
|---|---|
| `downforceCorneringSpeedMult` | 0.97 |
| `drsTopSpeedMult` | 1 |
| `drsTopSpeedVolumeDistance` | 0.9 |
| `engineTopSpeedMult` | 1 |
| `fuelBurnMultiplier` | 1 |
| `fuelConsumptionFuelBurnMult` | 1 |
| `green_tick` | 0.59 |
| `lapTimeMultiplier` | 1.03 |
| `numberOfActiveObjectives` | 3 |
| `numberOfCleanLapsNeeded` | 1 |
| `numberOfConsistentLapsNeeded` | 3 |
| `racePaceResultCountNeeded` | 2 |
| `speedTrapMultiplier` | 1 |
| `trackAcclimComboNeeded` | 5 |
| `tyreWearMultiplier` | 0.95 |
| `weightDistCorneringSpeedMult` | 0.97 |
| `weightReductionLapTimeMult` | 1.03 |
| `weightReductionLapsNeeded` | 1 |

The tyre temperature objective has its own limits in `practice_programmes_25.passive_objectives.passive_objective.pp_tyre_temperature_data`, and the racing line objective in `practice_programmes_25.passive_objectives.passive_objective.pp_racing_line_data` (`distance_limit` 2, `grace_period` 2):

| Tyre | Limit in 2025 |
|---|---|
| `compound_soft_temp` | 120 |
| `compound_medium_temp` | 119 |
| `compound_hard_temp` | 118 |
| `compound_intermediate_temp` | 100 |
| `compound_wet_temp` | 100 |

`practice_programmes_25.passive_objectives.passive_objective.pp_tyre_temperature_track_offset` adds an offset per track. The game has one, Monaco with 2.

## Example

An easier race pace target in Monaco, and three passive objectives that become two:

```json
{
  "ops": [
    { "op": "set", "select": "practice_programmes_25.race_pace_evaluation.per_track_settings.race_pace_track_settings[_metadata_=monaco]",
      "field": "target_time_mult", "value": "1.05" },
    { "op": "set", "select": "practice_programmes_25.passive_objectives",
      "field": "numberOfActiveObjectives", "value": "2" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Resource point tables](/reference/gamedb/resource-point-tables) for the points a programme pays.
- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for what the AI does in practice.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
