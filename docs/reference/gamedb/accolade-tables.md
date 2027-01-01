# Accolade and recognition tables

These tables hold what a career knows about each driver and team beside the ratings: the milestones they collect and how a team values its drivers. Read this page to bring a driver or a team of your own into a career. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The kinds of accolades and the sets of the player's own team are in [Race objective and accolade tables](/reference/gamedb/objective-tables#accolades-of-a-driver).

## Which rows a new driver or team needs

The tables of accolades and recognition have a data group for each career, `f1_career_2025` and `f1_career_2026`. The academies call them `2025` and `2026`. In 2026 the names in the `team` and `teams` fields end in `_26`, as in `ferrari_26`. A career with a data group of its own needs a row of that name in both, see [Career contents](/reference/std/career-content#data-your-addon-must-provide).

| For | Table | Who has a row |
|---|---|---|
| driver | `accolades.AccoladeDataGroup.driver_data.AccoladeDriver` | 77 in 2025, 94 in 2026: `user_defined`, every driver with a seat in F1 or F2 and many without one, but none of the reserve drivers |
| driver | `recognition.RecognitionDataGroup.driver_modifiers.DriverModifier` | 24 in 2025, 26 in 2026: most drivers with a seat in F1, those of `konnersport` and `zenith_25`, and one or two without a seat |
| team | `accolades.AccoladeDataGroup.team_data.AccoladeTeam` | 13 in 2025, 12 in 2026, `user_defined` included |
| team | `recognition.RecognitionDataGroup.team_modifiers.TeamModifier` | 12 in 2025, 13 in 2026 |
| team | `driver_academies.driver_academy_group.driver_academy`, field `teams` | Every F1 team is in one academy, but not `konnersport` and `zenith_25` |

In many tables a missing row [crashes the game](/reference/crash-causes#database-rows). Here the game itself has drivers without one. `franco_colapinto` has a seat in both car years but no row in `recognition.RecognitionDataGroup.driver_modifiers.DriverModifier`, and neither has `arvid_lindblad` in 2026. The reserve drivers have no row in either driver table. So a missing row is probably no fault for a driver, but what the game uses in its place isn't in the database. The safe way is to add both. The accolade row is also among the [records of a new driver](/std/systems/drivers#readiness-and-limits).

For a team, a row too many is the danger. One in `recognition.RecognitionDataGroup.team_modifiers.TeamModifier` for a team without a place in the career [crashes the game](/reference/crash-causes#database-rows). Add it only for a team of that career's line-up. Every F1 team of the game has a row in all three team tables. The game's own group of 2026 does have `konnersport` and `zenith_25`, which have no seat in the line-up `f1_career_2026`. Why these two are no problem isn't in the database. A team made with the [team library](/std/systems/teams#readiness-and-limits) gets the recognition row of its donor. The list there names neither the accolades nor the academies.

In `accolades.AccoladeDataGroup.driver_data.AccoladeDriver`, the `driver` field holds the label from `entrants.drivers.driver`. The row label often differs, as in `carlos_sainz` for `carlos_sainz-jr`: that is so for 17 drivers of 2026. In a `select` use the row label. Teams have the same trap: `forceindia` is the row `aston_martin` in `accolades.AccoladeDataGroup.team_data.AccoladeTeam` and `force_india` in `recognition.RecognitionDataGroup.team_modifiers.TeamModifier`.

## Tiers for a driver of your own

Each driver has five accolades, the rows `accolade_0` to `accolade_4` in `accolades.AccoladeDataGroup.driver_data.AccoladeDriver.AccoladeDriverGoal`. The tiers grow with the start value, though the ranges overlap. This is the range of `initial_value` at each `first_tier`, over both car years. An empty cell means that no driver has this tier:

| Accolade | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Tier 5 | Tier 6 | Tier 7 | Tier 8 | Tier 9 |
|---|---|---|---|---|---|---|---|---|---|
| `race_starts` | 0 to 24 |  | 44 to 75 | 87 to 128 | 147 to 188 | 206 to 246 | 239 to 281 | 306 to 356 | 380 |
| `top_10_finishes` | 0 to 9 | 6 to 14 | 26 to 39 | 44 to 66 |  | 109 to 118 | 132 to 146 |  |  |
| `podium_finishes` | 0 to 3 | 5 to 23 | 23 to 44 | 41 to 67 | 62 | 106 to 112 | 127 |  |  |
| `race_wins` | 1 |  | 4 to 12 | 15 to 20 | 31 to 41 | 63 to 71 | 91 | 105 |  |
| `championship_points` | 0 to 48 | 0 to 150 | 76 to 389 | 436 to 799 | 1007 to 1797 |  |  |  |  |
| `fastest_laps` | 2 |  | 8 to 12 | 18 to 26 | 25 to 36 | 67 to 68 | 77 |  |  |
| `pole_positions` | 1 | 6 | 9 to 16 | 16 to 27 | 26 to 48 | 65 to 68 |  | 104 |  |
| `top_5_finishes` | 0 to 4 | 12 to 19 | 40 |  |  |  |  |  |  |
| `top_5_qualifying` | 0 to 8 | 14 | 35 |  |  |  |  |  |  |

Take the first tier from this table and the next two a little higher. Common steps are 1/2/4, 1/3/5, 1/2/3, 1/3/4. The tiers rise in every row.

The championship accolades (`championship_wins`, `top_3_championship`, `top_5_championship`) work another way: there `first_tier` is always one above `initial_value`. With 7 titles Hamilton has 8, 9 and 10. So these tiers are probably counts, and the next title or place reaches the first tier.

48 of the 94 rows of 2026 share one of 4 sets that start at 0. They are good sources for a newcomer, and the group of 2025 has the same four rows:

| Copy from | Drivers | Accolades with their tiers |
|---|---|---|
| `ritomo_miyata` | 20 | `race_starts` 1/3/5, `top_10_finishes` 1/2/4, `top_5_finishes` 1/2/3, `championship_points` 2/3/4, `top_5_championship` 1/2/4 |
| `amaury_cordeel` | 15 | `race_starts` 1/3/5, `top_10_finishes` 1/2/4, `top_5_finishes` 1/2/3, `championship_points` 1/3/4, `top_5_championship` 1/2/4 |
| `ayumu_iwasa` | 10 | `top_5_qualifying` 1/2/4, `top_10_finishes` 1/3/5, `podium_finishes` 1/2/3, `championship_points` 1/3/4, `top_3_championship` 1/2/4 |
| `zak_osullivan` | 3 | `top_10_finishes` 1/3/5, `podium_finishes` 1/2/3, `championship_points` 2/3/4, `top_5_qualifying` 1/2/4, `top_3_championship` 1/2/4 |

## What counts for an accolade

Each kind names a row of `game_value_conditions.condition_groups` in `condition`. All conditions of the row must hold. All 12 ask for `career_type_NCSDriver`, by its name the driver career, and 8 for `participated_in_f1_race_race_format`. The other 4 have these conditions beside the career:

| Accolade | Conditions |
|---|---|
| `podium_finishes` | `Session_Type_Race`, `finished_in_podium_position` |
| `championship_points` | `Session_Type_Race`, `session_result_finished`, `participated_in_f1_race_or_f1_sprint_race` |
| `fastest_laps` | `Session_Type_Race`, `driver_fastest_lap`, `race_driver_fastest_lap_f1_race_format` |
| `top_5_qualifying` | `Session_Type_Qualifying`, `Session_Finished_NODNF`, `vehicle_position_5th_or_better_qualifying` |

A place in the championship counts at `final_weekend_in_season`, a title in the weekend in which it is secured. `podium_finishes` and `top_5_qualifying` have no condition that names an F1 race, so they may count in F2 too. By the name of its condition, the sprint also counts for `championship_points`. How a row of conditions works is in [Condition tables](/reference/gamedb/condition-tables#condition-groups).

## Tiers of the teams

The AI teams have five accolades without a background answer. A team has the same tiers in both car years, all with `initial_value` 0:

| Teams | `ConstructorsPoints` | `Top3Constructors` | `TotalMaximumWorkforce` | `PassiveSponsorIncome` | `SeasonsCompleted` |
|---|---|---|---|---|---|
| `redbull`, `ferrari`, `mclaren`, `mercedes` | 3/6/9 | 1/3/5 | 6/8/10 | 3/6/9 | 1/3/5 |
| `forceindia`, `haas`, `renault` | 2/5/8 | 1/2/4 | 4/6/8 | 2/5/8 | 1/3/5 |
| `tororosso`, `williams`, `sauber` | 1/4/7 | 1/2/3 | 1/4/7 | 1/4/7 | 1/3/5 |
| `gm_cadillac_26` | 1/3/5 | 1/2/3 | 1/3/5 | 1/4/7 | 1/2/3 |

Cadillac has the lowest set, so it is a good source for a new team. For a strong team, copy one of the first row. `konnersport` and `zenith_25` have the same sets as `user_defined`, in the group of 2025 only.

## How a team values its drivers

`recognition.RecognitionDataGroup.team_modifiers.TeamModifier` has the same values in both car years. Only 2026 has Cadillac:

| Team | `weightings` | `ai_weighting` | `team_comparison_driver` |
|---|---|---|---|
| `mclaren` | 0.6, 0.75, 0.9, 1 | 1.1 | `lando_norris` |
| `ferrari` | 0.65, 0.8, 0.95, 1.05 | 1 | `charles_leclerc` |
| `redbull` | 0.6, 0.75, 0.9, 1 | 1.15 | `max_verstappen` |
| `mercedes` | 0.7, 0.85, 1, 1.1 | 1.1 | `george_russell` |
| `renault` | 0.85, 0.95, 1.1, 1.15 | 1.1 | `pierre_gasly` |
| `forceindia` | 0.75, 0.9, 1, 1.05 | 1.1 | `fernando_alonso` |
| `haas` | 1, 1.05, 1.1, 1.15 | 1 | `oliver_bearman` |
| `tororosso` | 1.05, 1.1, 1.15, 1.15 | 1.15 | `isack_hadjar` |
| `williams` | 1.15, 1.15, 1.15, 1.15 | 1.05 | `carlos_sainz-jr` |
| `sauber` | 1.25, 1.2, 1.15, 1.15 | 1.1 | `nico_hulkenberg` |
| `konnersport` | 1.1, 1.1, 1.05, 1.05 | 1 | `aiden_jackson` |
| `zenith_25` | 1.1, 1.1, 1.05, 1.05 | 1.05 | `zenith_driverfirst` |
| `gm_cadillac_26` | 1.1, 1.1, 1.05, 1.05 | 1 | `sergio_perez` |

What the four `weightings` stand for isn't in the names. From the first to the fourth they rise at eight teams, stay level at `williams` and fall at `sauber`, `konnersport`, `zenith_25` and `gm_cadillac_26`. The comparison driver has a seat in the team. The exception among the teams of `f1_2026` is `tororosso_26`: its driver is still `isack_hadjar`, who has a seat at `redbull_26`. That looks like a slip in the game's data.

`years_with_team` in `recognition.RecognitionDataGroup.driver_modifiers.DriverModifier` is 8 for `max_verstappen`; 6 for `lando_norris`, `charles_leclerc`, `lance_stroll`; 5 for `aiden_jackson`; 4 for `yuki_tsunoda`; 3 for `george_russell`, `alex_albon`, `callie_mayer`; 2 for `oscar_piastri`, `fernando_alonso`, `pierre_gasly`. All others have 0. The numbers of 2026 are the same as those of 2025, although a year has passed.

[Career money tables](/reference/gamedb/career-money-tables#driver-recognition) has the two bonus tables in short, here are all rows. The `bonus` for a rating, in `recognition.driver_rating_bonus_ranges.DriverRatingBonusRange`, is 0.5 for 51 to 60, 1 for 61 to 70, 2 for 71 to 80, 3 for 81 to 85, 4 for 86 to 90, 5 for 91 to 93, 6 for 94 to 96, 8 for 97 to 99. The `bonus` for the difference to the rating a contract asks for, in `recognition.contract_target_bonuses.ContractRatingTargetBonus`, is -9 at -3, -7 at -2, -5 at -1, 0 at 0, 4 at +1, 5 at +2, 7 at +3, 9 at +4, 10 at +5, 12 at +6, 14 at +7, 16 at +8, 18 at +9, 20 at +10.

## Academies

Which team is in which academy is in [Contract tables](/reference/gamedb/contract-tables#academies). A new team joins one with `list-append` on `teams`. An academy of your own is a new row in `driver_academies.driver_academy_group.driver_academy`, with a text key in `name` and a free `statId`: the game uses 0 to 7. The group of 2026 adds `gm_cadillac_driver_academy` and gives `sauber_driver_academy` the name `lng_audi_driver_academy`.

## Example

A driver with 20 starts and 30 points and a team, both of your own, for the 2026 career. The driver has been with the team for one year, and the team shares the academy of Ferrari. `my_driver` and `my_team_a` stand for the labels of a driver and a team your addon has already added to the [line-up](/reference/gamedb/entrant-tables) of this career:

```json
{
  "ops": [
    { "op": "add-row", "table": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].driver_data",
      "from": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].driver_data.AccoladeDriver[_metadata_=arvid_lindblad]",
      "set": { "_metadata_": "my_driver", "driver": "my_driver" } },
    { "op": "set", "select": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].driver_data.AccoladeDriver[_metadata_=my_driver].AccoladeDriverGoal[_metadata_=accolade_0]",
      "field": "initial_value", "value": "20" },
    { "op": "set", "select": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].driver_data.AccoladeDriver[_metadata_=my_driver].AccoladeDriverGoal[_metadata_=accolade_3]",
      "field": "initial_value", "value": "30" },
    { "op": "add-row", "table": "recognition.RecognitionDataGroup[_metadata_=f1_career_2026].driver_modifiers",
      "from": "recognition.RecognitionDataGroup[_metadata_=f1_career_2026].driver_modifiers.DriverModifier[_metadata_=Alex_Albon]",
      "set": { "_metadata_": "my_driver", "driver": "my_driver", "years_with_team": "1" } },
    { "op": "add-row", "table": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].team_data",
      "from": "accolades.AccoladeDataGroup[_metadata_=f1_career_2026].team_data.AccoladeTeam[_metadata_=gm_cadillac]",
      "set": { "_metadata_": "my_team_a", "team": "my_team_a" } },
    { "op": "add-row", "table": "recognition.RecognitionDataGroup[_metadata_=f1_career_2026].team_modifiers",
      "from": "recognition.RecognitionDataGroup[_metadata_=f1_career_2026].team_modifiers.TeamModifier[_metadata_=gm_cadillac]",
      "set": { "_metadata_": "my_team_a", "team": "my_team_a", "team_comparison_driver": "my_driver" } },
    { "op": "list-append", "select": "driver_academies.driver_academy_group[_metadata_=2026].driver_academy[_metadata_=ferrari_driver_academy]",
      "field": "teams", "value": "my_team_a" }
  ]
}
```

The copy has the five accolades of `arvid_lindblad`. Both start values belong to tier 1, so the tiers can stay. To give your driver another one, set `accolade` in that row. For a career that starts in 2025, do the same in `f1_career_2025` and the academy group `2025`, with sources this group has, such as `amaury_cordeel` and `sauber`. For a career of your own, use its data group.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Driver market tables](/reference/gamedb/driver-market-tables) for the drivers a career offers.
- [Drivers](/std/systems/drivers) for a driver of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
