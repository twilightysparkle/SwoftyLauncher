# Race objective and accolade tables

These tables decide how many objectives a race gives you and which milestones a driver or a team collects over a career. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Objectives in a race

`objectives.dynamic_objectives.settings.race_length_scaling` has the tables `F1` and `F2`, each with one `objective_duration_N` row per race length:

| Row | Series | `objectives_to_trigger` | `trigger_laps` | `min_duration` to `max_duration` | `min_gap_duration` | `disruption_buffer` |
|---|---|---|---|---|---|---|
| `5laps_race` | F1 | 1 | 40,0,0 | 1 to 2 | 0 | 0 |
| `25%_race` | F1 | 2 | 35,65,0 | 2 to 3 | 1 | 1 |
| `35%_race` | F1 | 2 | 35,65,0 | 3 to 4 | 1 | 1 |
| `50%_race` | F1 | 3 | 15,40,65 | 3 to 5 | 2 | 2 |
| `100%_race` | F1 | 3 | 15,40,65 | 5 to 8 | 3 | 3 |
| `5laps_race` | F2 | 1 | 40,0,0 | 1 to 2 | 0 | 0 |
| `25%_race` | F2 | 1 | 35,0,0 | 1 to 2 | 1 | 1 |
| `35%_race` | F2 | 1 | 35,0,0 | 2 to 3 | 1 | 1 |
| `50%_race` | F2 | 2 | 30,65,0 | 2 to 3 | 2 | 2 |
| `100%_race` | F2 | 2 | 30,65,0 | 2 to 3 | 4 | 3 |

The durations are probably laps. `trigger_laps` holds three values, with 0 for an unused one. A five-lap race has 40 there, so the values are more likely a share of the race in percent than a lap number. `end_buffer` is 1 in every row. `min_proportion_around_lap` and `max_proportion_around_lap` are 20 and 40, or 3 and 20 in both five-lap rows and in the `25%_race` row of F2.

`objectives.dynamic_objectives.relevance_criteria.invalidating_assists.invalidating_assist_N` names four settings that rule out objectives:

| `option` | `option_value` |
|---|---|
| `ers_mode` | `automatic` |
| `recovery_mode` | `auto_reset` |
| `vehicle_damage` | `off` |
| `gearbox` | `automatic` |

The table doesn't say which objective each one rules out. Automatic ERS and an ERS objective would fit.

## Accolades of a driver

`accolades.accolade_types.AccoladeType_N` has 12 kinds. `condition` names the row of `game_value_conditions` that counts it, `reward` the rating it belongs to:

| `reward` | Accolades |
|---|---|
| `experience` | `race_starts`, `championship_points` |
| `awareness` | `top_10_finishes`, `top_5_finishes` |
| `racecraft` | `podium_finishes`, `race_wins` |
| `pace` | `fastest_laps`, `pole_positions`, `top_5_qualifying` |
| `focus` | `championship_wins`, `top_3_championship`, `top_5_championship` |

`accolades.AccoladeDataGroup_N` has the rows `f1_career_2025` and `f1_career_2026`. Each row of `accolades.AccoladeDataGroup_N.driver_data.AccoladeDriver_N` is a driver. Five rows of `accolades.AccoladeDataGroup_N.driver_data.AccoladeDriver_N.AccoladeDriverGoal_N` give them their accolades, with the number they start with and three tiers. The row `user_defined` is for a driver of your own. Two rows of `f1_career_2025`:

| Driver | Accolade | `initial_value` | `first_tier` | `second_tier` | `third_tier` |
|---|---|---|---|---|---|
| `user_defined` | `race_starts` | 0 | 1 | 3 | 5 |
| `user_defined` | `top_5_qualifying` | 0 | 1 | 3 | 5 |
| `user_defined` | `top_10_finishes` | 0 | 1 | 3 | 5 |
| `user_defined` | `podium_finishes` | 0 | 1 | 3 | 4 |
| `user_defined` | `championship_points` | 0 | 1 | 3 | 6 |
| `max_verstappen` | `pole_positions` | 40 | 5 | 7 | 9 |
| `max_verstappen` | `podium_finishes` | 112 | 6 | 8 | 10 |
| `max_verstappen` | `race_wins` | 63 | 6 | 8 | 10 |
| `max_verstappen` | `fastest_laps` | 33 | 5 | 7 | 9 |
| `max_verstappen` | `championship_wins` | 4 | 5 | 6 | 8 |

For most accolades the tiers are levels, not counts: a driver with 63 wins has the tiers 6, 8 and 10. Where the count behind a level is stored hasn't been found. `championship_wins`, `top_3_championship` and `top_5_championship` are different: their `first_tier` is always one above `initial_value`, so these tiers are probably counts. With 4 titles Verstappen has 5, 6 and 8.

For a season of your own, `initial_value` is the field that gives a real driver the wins and poles they had at that time.

## Accolades of a team

`accolades.accolade_types.AccoladeTypeTeam_N` has five kinds. The player's own team (`user_defined` in `accolades.AccoladeDataGroup_N.team_data.AccoladeTeam_N`) has a set for each answer at the start of My Team. The answer is named in `accolades.AccoladeDataGroup_N.team_data.AccoladeTeam_N.AccoladeTeamGoal_N.background_outcomes`:

| Accolade | `background_outcomes` | Tiers |
|---|---|---|
| `PassiveSponsorIncome` | `NoInitialCash` | 1, 4, 7 |
| `PassiveSponsorIncome` | `SomeInitialCash` | 2, 5, 8 |
| `PassiveSponsorIncome` | `SignificantInitialCash` | 3, 6, 9 |
| `TotalMaximumWorkforce` | `BasicFacility` | 1, 4, 7 |
| `TotalMaximumWorkforce` | `AdvancedFacility` | 4, 6, 8 |
| `TotalMaximumWorkforce` | `StateOfTheArtFacility` | 6, 8, 10 |
| `ConstructorsPoints` | `NoDevelopment` | 1, 4, 7 |
| `ConstructorsPoints` | `KeyDevelopment` | 2, 5, 8 |
| `ConstructorsPoints` | `CrucialDevelopment` | 3, 6, 9 |
| `Top3Constructors` | `NoDevelopment` | 1, 2, 3 |
| `Top3Constructors` | `KeyDevelopment` | 1, 2, 4 |
| `Top3Constructors` | `CrucialDevelopment` | 1, 3, 5 |
| `SeasonsCompleted` | always | 1, 3, 5 |

## Example

Three objectives in a 25 percent race, and 71 wins at the start for Verstappen:

```json
{
  "ops": [
    { "op": "set", "select": "objectives.dynamic_objectives.settings.race_length_scaling.F1.objective_duration[_metadata_=25%_race]",
      "field": "objectives_to_trigger", "value": "3" },
    { "op": "set", "select": "objectives.dynamic_objectives.settings.race_length_scaling.F1.objective_duration[_metadata_=25%_race]",
      "field": "trigger_laps", "value": "15,40,65" },
    { "op": "set", "select": "accolades.AccoladeDataGroup[_metadata_=f1_career_2025].driver_data.AccoladeDriver[_metadata_=max_verstappen].AccoladeDriverGoal[_metadata_=accolade_2]",
      "field": "initial_value", "value": "71" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for the ratings an accolade belongs to.
- [Career money tables](/reference/gamedb/career-money-tables) for sponsor goals.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
