# Damage and mistake tables

These tables hold when a damaged car should pit or retire, what a repair costs in time, and how often AI cars spin, lock up or have a fault. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

How a car breaks down in code, and how to retire a car, is in [Failures](/std/systems/failures).

## Damage levels

`damage.damage_levels` has one row per part. Damage goes from 0 to 1, and -1 switches a level off:

| Part | `damage_rate_multiplier` | `minimal_damage` | `repairable_damage` | `should_pit` | `retirement_damage` | `terminal_damage` |
|---|---|---|---|---|---|---|
| `front_wing` | 0.5 / 1 / 2 | 0.01 | 0.085 | 0.3 | -1 | -1 |
| `gearbox` | 0.5 / 1 / 2 | 0.01 | -1 | -1 | 0.8 | 1 |
| `engine` | 0.5 / 1 / 2 | 0.01 | -1 | -1 | 0.8 | 1 |
| `wheel` | 0.5 / 1 / 2 | 0.01 | 0.2 | -1 | 0.8 | 1 |
| `tyre` | 0.5 / 1 / 2 | 0.01 | 0.2 | 0.75 | -1 | -1 |
| `brake` | 0.5 / 1 / 2 | 0.01 | 0.2 | -1 | -1 | -1 |
| `engine_component` | 0.5 / 1 / 2 | 0.01 | -1 | -1 | 0.8 | 1 |
| `body` | 0 / 0.5 / 1.0 | 0 | -1 | -1 | -1 | -1 |
| `underbody` | 0 / 0.5 / 1.0 | 0 | -1 | -1 | -1 | -1 |
| `rear_wing` | 0.1 / 0.45 / 0.8 | 0 | -1 | -1 | -1 | -1 |
| `rear_diffuser` | 0.1 / 0.25 / 0.5 | 0 | -1 | -1 | -1 | -1 |

The three numbers of `damage_rate_multiplier` probably belong to the three values of the option `vehicle_damage_rate`: `slow`, `standard` and `simulation`.

`osd.car_damage` says when the damage display on the screen comes up: `show_panel` 0.1, `warning_light` 0.2 and `early_warning_light` 0.4.

## Repairs in the garage

`repair_times.faults.RepairTime` holds what a repair needs. The two times are factors, probably a share of the session length:

| Row | `cost` | `min_time_multiplier` | `max_time_multiplier` |
|---|---|---|---|
| `openDRS` | 0 | 0.008333 | 0.0167 |
| `closedDRS` | 0 | 0.0334 | 0.0667 |
| `frontWing` | 10,000 | 0.016667 | 0.0333 |
| `brakes` | 5,000 | 0.066667 | 0.133333 |
| `electrical` | 750 | 0.0667 | 0.2 |
| `fuelSystem` | 2,000 | 0.1 | 0.25 |
| `coolingSystem` | 1,000 | 0.094444 | 0.114815 |
| `lubricationSystem` | 2,000 | 0.06666666 | 0.1 |
| `sensor` | 500 | 0.03333334 | 0.05 |
| `ICEReplacement` | 25,000 | 0.4 | 0.5 |
| `MGUKReplacement` | 5,000 | 0.2666666 | 0.3333333 |
| `MGUHReplacement` | 5,000 | 0.2667 | 0.3333 |
| `energyStoreReplacement` | 7,500 | 0.13333 | 0.2 |
| `turboReplacement` | 10,000 | 0.333333 | 0.4 |
| `controlElectronicsReplacement` | 2,500 | 0.133333 | 0.2 |
| `gearboxReplacement` | 10,000 | 0.266666 | 0.3333333 |
| `detachedWheel` | 20,000 | 0.2 | 0.2666666 |
| `body` | 10,000 | 0.016667 | 0.03333333 |
| `underbody` | 10,000 | 0.133333 | 0.2 |
| `rearWing` | 10,000 | 0.1 | 0.2 |
| `rearDiffuser` | 10,000 | 0.133333 | 0.2 |

## Mistakes and faults of the AI

`canned_events.Per-race DNFs.Per-race DNF` has one row per track. Most values are the same on every track. A range here is the range over the tracks.

`Accidents.SpinOut` is the number of spins in a race: `minimum` 0 to 1, `maximum` 6 to 7. It counts at a grip between `min_grip_threshold` 0.81 and `max_grip_threshold` 0.99. `Accidents.SideSwipe` is 0 everywhere. `Failures`, the breakdowns, go from `minimum` 0 to 2 to `maximum` 3.

`Faults` holds the short faults, with their number and their length in seconds:

| Fault | `minimum` | `maximum` | `generationChance` | `minimumDuration` | `maximumDuration` |
|---|---|---|---|---|---|
| `Engine` | 0 to 1 | 0 to 3 | 1 | 1.8 | 8 to 10.5 |
| `Tyre` | 0 to 1 | 0 to 3 | 0 to 1 | 3 | 3 |
| `DRS` | 0 | 0 | 1 | 1 | 3 |
| `ERS` | 0 | 0 | 1 | 1 | 3 |
| `Gearbox` | 0 | 0 | 1 | 1 | 3 |
| `GearJammed` | 0 | 0 | 1 | 1 | 3 |
| `MissingGear` | 0 | 0 | 1 | 1 | 3 |

So the stock game only uses engine and tyre faults here. The others are at 0.

`LockUps` holds the chance that an AI car locks a wheel, by the state of the track:

| Field | `Dry` | `Intermediate` | `Wet` |
|---|---|---|---|
| `Pressure.Chance` | 0.001 to 0.005 | 0 to 0.007 | 0.0015 to 0.0075 |
| `Pressure.Distance` | 16 | 16 | 16 |
| `Pressure.FirstLapChance` | 0.001 | 0.001 | 0.001 |
| `Random.PracticeChance` | 0.001 to 0.002 | 0.0012 to 0.004 | 0.0013 to 0.005 |
| `Random.QualifyingChance` | 0.0005 to 0.001 | 0.0007 to 0.0025 | 0.0008 to 0.003 |
| `Random.RaceChance` | 0 to 0.035 | 0 to 0.045 | 0 to 0.045 |
| `MinDuration` | 0.5 | 0.5 | 0.5 |
| `MaxDuration` | 1.3 | 1.3 | 1.3 |

By the names `Pressure` is probably for a car under pressure from another one, and `Random` for all others. `can_lock_up_in_pits` is `True` on 20 of 44 tracks.

`canned_events.Accidents.RaceLengthPercentages`, `canned_events.Failures.RaceLengthPercentages` and `canned_events.Faults.RaceLengthPercentages` probably make these rarer in a short race:

| Race length | `Accidents` | `Failures` | `Faults` |
|---|---|---|---|
| 9 laps | 0.4 | 0.4 | 0.4 |
| 10 laps | 0.4 | 0.4 | 0.4 |
| 15 laps | 0.4 | 0.4 | 0.4 |
| 20 laps | 0.5 | 0.6 | 0.4 |

## Other

| Path | Stock | What it says |
|---|---|---|
| `terminal_damage.red_slowmo.time_multiplier` | 0.4 | Speed of the time in the red slow motion after a big crash |
| `terminal_damage.red_slowmo.max_duration` | 6 | Longest slow motion in seconds |
| `damage.damage_limits[_metadata_=puncture_limit].maximum` | 10 | Most punctures |

## Example

More spins at Monza, and a front wing that sends the AI to the pits earlier:

```json
{
  "ops": [
    { "op": "set", "select": "canned_events.Per-race DNFs.Per-race DNF[_metadata_=monza]",
      "field": "Accidents.SpinOut.maximum", "value": "10" },
    { "op": "set", "select": "damage.damage_levels[_metadata_=front_wing]",
      "field": "should_pit", "value": "0.2" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Failures](/std/systems/failures) for breakdowns, retiring and repairs in code.
- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for the mistakes that come from a driver's rating.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
