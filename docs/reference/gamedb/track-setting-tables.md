# Track setting tables

These tables hold what a race weekend needs to know about a track: the laps, the fuel, the pit stop, the tyres. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a track of your own use [Tracks](/std/systems/tracks). The points and compounds of the tyres are in [Tyre tables](/reference/gamedb/tyre-tables).

## Data sets

`track_data.game_setup.TrackDataSet` has a set per season, class and weekend. A set only holds what differs, and takes the rest from its parent:

| Set | `parent_data_set` | Main `game_setup_modes` | `seasons` | `weekend_formats` |
|---|---|---|---|---|
| `f1` | `short` | - | - | - |
| `f2` | `short` | - | - | - |
| `classic` | `f1` | `classic` | `season_2023`, `season_2024`, `season_2025` | `default`, `sprint` |
| `short` | - | - | `season_2023`, `season_2024`, `season_2025` | `default`, `sprint` |
| `f1_2023` | `f1` | `f1` | `season_2023` | `default` |
| `sprint_f1_2023` | `f1` | `f1` | `season_2023` | `sprint` |
| `f1_2024` | `f1` | `f1` | `season_2024` | `default` |
| `sprint_f1_2024` | `f1` | `f1` | `season_2024` | `sprint` |
| `f2_2023` | `f2` | `f2` | `season_2023` | `default`, `sprint` |
| `f1_2025` | `f1` | `f1` | `season_2025` | `default` |
| `sprint_f1_2025` | `f1` | `f1` | `season_2025` | `sprint` |
| `f2_2024` | `f2` | `f2` | `season_2024` | `default`, `sprint` |
| `multiclass` | `f1` | `solo_battle`, `multiclass` | `season_2025` | `default` |
| `sprint_multiclass` | `f1` | `solo_battle`, `multiclass` | `season_2025` | `sprint` |
| `f2_2025_sprint` | `f2` | `f2` | `season_2025` | `sprint` |
| `f2_2025` | `f2` | `f2` | `season_2025` | `default` |
| `f1_2026` | `f1` | `f1_26` | `season_2026` | `default` |
| `sprint_f1_2026` | `f1_2026` | `f1_26` | `season_2026` | `sprint` |
| `f2_2026_sprint` | `f2` | `f2` | `season_2026` | `sprint` |
| `f2_2026` | `f2` | `f2` | `season_2026` | `default` |

The `sprint_…` sets are for a sprint weekend. A normal F1 weekend of 2025 has its tyres in `f1_2025`, and the laps, the fuel and the pit stop come from the parent `f1`.

So a change in `f1` counts for all F1 sets that don't have a row of their own. Change the set that matches your mode and season, or add one.

## Laps, fuel and pit stop

A track is a row `TrackData` of a set, with a table per topic. From the set `f1`:

| Track | Laps | Fuel per lap | Fuel 100 % | Fuel 50 % | Fuel 25 % | Fuel 5 laps | Pit speed limit | Stop, dry | Stop, wet |
|---|---|---|---|---|---|---|---|---|---|
| `bahrain` | 57 | 1.83 | 110 | 57.8 | 30.3 | 13.9 | 80 | 25 | 30 |
| `jeddah` | 50 | 2 | 110 | 55 | 31 | 15 | 80 | 25.5 | 30.5 |
| `melbourne` | 58 | 1.74 | 110 | 55 | 30.6 | 13.2 | 80 | 28 | 28 |
| `suzuka` | 53 | 1.9 | 110 | 56.1 | 29.5 | 14.3 | 80 | 23 | 28 |
| `miami` | 57 | 1.74 | 110 | 55 | 28.9 | 13.2 | 80 | 25.5 | 30.5 |
| `shanghai` | 56 | 1.8 | 110 | 55 | 29.8 | 13.6 | 80 | 32 | 32 |
| `imola` | 63 | 1.61 | 110 | 55.8 | 30 | 12.3 | 80 | 29 | 34 |
| `monaco` | 78 | 1.18 | 95.4 | 49.4 | 27 | 9.3 | 60 | 26 | 31 |
| `montreal` | 70 | 1.48 | 110 | 55.8 | 30.6 | 11.4 | 80 | 24 | 29 |
| `catalunya` | 66 | 1.62 | 110 | 57.7 | 31.8 | 12.4 | 80 | 29.5 | 34.5 |
| `austria` | 71 | 1.44 | 110 | 55.8 | 29.8 | 11.1 | 80 | 24 | 29 |
| `silverstone` | 52 | 1.88 | 110 | 53.7 | 29.2 | 14.2 | 60 | 24 | 29 |
| `hungaroring` | 70 | 1.51 | 110 | 56.9 | 31.2 | 11.6 | 80 | 34 | 39 |
| `spa_francorchamps` | 44 | 2.22 | 110 | 54.3 | 29.9 | 16.6 | 80 | 22 | 27 |
| `zandvoort` | 72 | 1.44 | 110 | 55.8 | 29.8 | 11.1 | 60 | 29 | 34 |
| `monza` | 53 | 1.8 | 110 | 53.2 | 28 | 13.6 | 80 | 24 | 29 |
| `baku` | 51 | 2 | 110 | 57 | 31 | 15 | 80 | 25 | 30 |
| `singapore` | 62 | 1.76 | 110 | 59.1 | 32.7 | 13.4 | 60 | 36 | 41 |
| `texas` | 56 | 1.9 | 110 | 58 | 31.4 | 14.3 | 80 | 24 | 29 |
| `mexico` | 71 | 1.51 | 110 | 58.4 | 31.2 | 11.6 | 80 | 27 | 32 |
| `brazil` | 71 | 1.44 | 110 | 55.8 | 29.8 | 11.1 | 80 | 29.5 | 34.5 |
| `las_vegas` | 50 | 2 | 110 | 55 | 31 | 15 | 80 | 23 | 28 |
| `losail` | 57 | 1.81 | 110 | 57.2 | 30 | 13.7 | 80 | 27.5 | 32.5 |
| `abu_dhabi` | 58 | 1.78 | 110 | 56.2 | 31.3 | 13.5 | 80 | 28 | 33 |
| `portimao` | 66 | 1.6 | 110 | 57.6 | 31.4 | 11.7 | 80 | 21 | 21 |
| `hanoi` | 52 | 1.93 | 106.1 | 54.1 | 28.1 | 11.9 | 60 | 25 | 25 |
| `sochi` | 53 | 1.935 | 109.8 | 57 | 30.5 | 11.9 | 60 | 24 | 24 |
| `silverstone_reverse` | 52 | 1.86 | 110 | 53.1 | 28.9 | 14.1 | 60 | 24 | 29 |
| `austria_reverse` | 71 | 1.44 | 110 | 55.8 | 29.8 | 11.1 | 80 | 24 | 29 |
| `zandvoort_reverse` | 72 | 1.44 | 110 | 55.8 | 29.8 | 11.1 | 60 | 29 | 34 |
| `madrid` | 57 | 1.62 | 110 | 57.7 | 31.8 | 12.4 | 80 | 19.3 | 20.2 |

| Column | Field |
|---|---|
| Laps | `TrackGeneralData.number_of_laps`, three numbers, all the same in this set. The sprint sets and the F2 sets have different ones |
| Fuel per lap | `TrackGeneralData.fuel_burn_per_lap`, in kg |
| Fuel | `TrackFuelSettings.RaceFuelSettings.percent_100` and so on, in kg |
| Pit speed limit | `TrackPitData.pitSpeedLimit`, in km/h |
| Stop | `TrackPitData.pitStopTime_Dry` and `pitStopTime_Wet`, probably the seconds a stop costs with the way through the pits |

`TrackFuelSettings` has the qualifying fuel in `Qualifying.full`, `Qualifying.short` and `Qualifying.one_shot`.

## Tyres in 2025

`TyreData` of the set `f1_2025`: the three compounds, and how often another preset is picked, probably by the AI and in percent:

| Track | Harder | Medium | Softer | `chance_of_using_harder_preset` | `chance_of_using_softer_preset` |
|---|---|---|---|---|---|
| `melbourne` | C3 | C4 | C5 | 55 | 10 |
| `bahrain` | C1 | C2 | C3 | 33 | 33 |
| `miami` | C3 | C4 | C5 | 50 | 10 |
| `shanghai` | C2 | C3 | C4 | 40 | 20 |
| `zandvoort` | C2 | C3 | C4 | 35 | 30 |
| `baku` | C4 | C5 | C6 | 55 | 10 |
| `catalunya` | C1 | C2 | C3 | 35 | 37 |
| `monaco` | C4 | C5 | C6 | 50 | 10 |
| `montreal` | C4 | C5 | C6 | 50 | 10 |
| `austria` | C3 | C4 | C5 | 45 | 10 |
| `silverstone` | C2 | C3 | C4 | 20 | 40 |
| `hungaroring` | C3 | C4 | C5 | 50 | 10 |
| `spa_francorchamps` | C1 | C3 | C4 | 25 | 40 |
| `monza` | C3 | C4 | C5 | 45 | 10 |
| `singapore` | C3 | C4 | C5 | 45 | 10 |
| `suzuka` | C1 | C2 | C3 | 40 | 20 |
| `texas` | C1 | C3 | C4 | 30 | 25 |
| `mexico` | C2 | C4 | C5 | 35 | 10 |
| `brazil` | C2 | C3 | C4 | 40 | 20 |
| `abu_dhabi` | C3 | C4 | C5 | 50 | 10 |
| `portimao` | C1 | C2 | C3 | 25 | 40 |
| `imola` | C4 | C5 | C6 | 50 | 15 |
| `jeddah` | C3 | C4 | C5 | 45 | 20 |
| `hanoi` | C1 | C2 | C3 | 10 | 45 |
| `sochi` | C3 | C4 | C5 | 10 | 45 |
| `las_vegas` | C3 | C4 | C5 | 40 | 15 |
| `losail` | C1 | C2 | C3 | 32 | 18 |
| `silverstone_reverse` | C2 | C3 | C4 | 20 | 40 |
| `austria_reverse` | C3 | C4 | C5 | 45 | 10 |
| `zandvoort_reverse` | C2 | C3 | C4 | 23 | 45 |
| `madrid` | C3 | C4 | C5 | 35 | 25 |

More fields are `mandatory_tyres`, `number_of_wet_tyres`, `number_of_intermediate_tyres` and `enforce_pitstops_in_wet_weather`. A table `MandatoryPitstopsOverride` inside the `TyreData` row sets a number of stops that a race needs (`required_pitstops`).

## Facts and ERS per track

`tracks.Track` has one row per track, with its facts and three factors for the ERS:

| Track | `length_metres` | `numberOfCorners` | `deployFactor` | `harvestFactor` | `hotlapFactor` |
|---|---|---|---|---|---|
| `melbourne` | 5278 | 16 | 1 | 1 | 1 |
| `suzuka` | 5807 | 18 | 1 | 0.95 | 1 |
| `shanghai` | 5451 | 16 | 1 | 0.85 | 1.1 |
| `bahrain` | 5412 | 15 | 1 | 0.8 | 1 |
| `jeddah` | 6174 | 27 | 1 | 1 | 1 |
| `miami` | 5412 | 19 | 1 | 0.8 | 1.1 |
| `imola` | 4909 | 16 | 1 | 0.85 | 1.1 |
| `monaco` | 3337 | 19 | 1 | 0.55 | 1.3 |
| `catalunya` | 4657 | 16 | 1 | 0.95 | 1.15 |
| `montreal` | 4361 | 14 | 1.1 | 0.9 | 1.2 |
| `austria` | 4318 | 10 | 0.95 | 0.943 | 1.1 |
| `silverstone` | 5891 | 18 | 1 | 0.986 | 1 |
| `spa_francorchamps` | 7004 | 19 | 1 | 1 | 1 |
| `hungaroring` | 4381 | 14 | 1.1 | 0.8 | 1.2 |
| `zandvoort` | 4259 | 14 | 1.1 | 0.9 | 1.2 |
| `monza` | 5793 | 11 | 1 | 0.983 | 1.1 |
| `baku` | 6003 | 20 | 1 | 0.8 | 1.1 |
| `singapore` | 4940 | 23 | 1.1 | 0.8 | 1.2 |
| `texas` | 5513 | 20 | 1 | 0.85 | 1.05 |
| `mexico` | 4304 | 17 | 1 | 0.829 | 1.2 |
| `brazil` | 4309 | 15 | 1 | 0.85 | 1.2 |
| `las_vegas` | 6201 | 19 | 1 | 0.921 | 1 |
| `losail` | 5419 | 19 | 1 | 1 | 1.05 |
| `abu_dhabi` | 5281 | 21 | 1 | 0.85 | 1 |
| `portimao` | 4653 | 16 | 1 | 0.992 | 1 |
| `paul_ricard` | 5842 | 14 | 1 | 0.964 | 1 |
| `texas_nat` | 5513 | 18 | 1 | 0.987 | 1 |
| `suzuka_east` | 5807 | 8 | 1 | 1 | 1 |
| `bahrain_pad` | 5412 | 10 | 1 | 1 | 1 |
| `silverstone_int` | 5891 | 9 | 1 | 0.986 | 1 |
| `sochi` | 5848 | 18 | 1 | 0.5019482 | 1 |
| `styria` | 4318 | 10 | 1 | 0.894132 | 1 |
| `hanoi` | 0 | 23 | 1 | 0.7539263 | 1 |
| `imola_prototype` | 4909 | 16 | 1 | 0.745875 | 1 |
| `melbourne24` | 5278 | 16 | 1 | 1 | 1 |
| `bahrain24` | 5412 | 15 | 1 | 0.8 | 1 |
| `suzuka24` | 5807 | 18 | 1 | 0.95 | 1 |
| `imola24` | 4909 | 16 | 1 | 0.85 | 1.1 |
| `miami24` | 5412 | 19 | 1 | 0.8 | 1.1 |
| `silverstone_reverse` | 5891 | 18 | 1 | 0.986 | 1 |
| `austria_reverse` | 4318 | 10 | 1 | 0.943 | 1.2 |
| `zandvoort_reverse` | 4259 | 14 | 1.1 | 0.9 | 1.2 |
| `madrid` | 5474 | 22 | 1 | 1 | 1 |

## Crowd

`TrackGeneralData` also holds how full the grandstands are: `practiceCrowdPercentage`, `qualifyingCrowdPercentage` and `raceCrowdPercentage`, mostly 0.6, 0.8 and 1.

## Example

A lower pit speed limit and more ERS harvest at Monza:

```json
{
  "ops": [
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1].TrackData[_metadata_=monza].TrackPitData[_metadata_=TrackPitData]",
      "field": "pitSpeedLimit", "value": "60" },
    { "op": "set", "select": "tracks.Track[_metadata_=monza]",
      "field": "ERSSettings.harvestFactor", "value": "1.2" }
  ]
}
```


Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Tracks](/std/systems/tracks) for the same values in a track of your own.
- [Race tables](/reference/gamedb/race-tables) for the rules of a race.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
