# Career start and form tables

These tables say what a career has on its first day: the upgrades of a new team, the renown and form of every team, and the order of last season. They also hold how form and renown change later. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

Start values are probably read when a career is created, so test with a new career. The money, the start renown and form of each team and the main form values are in [Career money tables](/reference/gamedb/career-money-tables). The questions about the owner are in [Team owner tables](/reference/gamedb/owner-tables#background), the facilities in [Facility tables](/reference/gamedb/facility-tables#start-of-a-my-team-career).

## Which tables a new team needs

| Table | What it sets | Rows |
|---|---|---|
| `career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup.initial_renown_and_form.InitialTeamRenownAndForm` | Start renown and form | One per team, in each data group |
| `bank.initial_team_cash.InitialTeamCash` | Start money | One per team, but none for a `_26` team |
| `entrants.standings.standings` | Order of last season | One list for the whole grid |
| `career.career_setup.CareerSetupDataGroup` | What the player's own team starts with | One per data group |

The data groups are `f1_career_2025` and `f1_career_2026`. `user_defined`, `konnersport` and `zenith_25` have no row for renown and form.

A team made with the [team library](/std/systems/teams) gets the rows of its donor, the game team it is copied from, for the first two. A career with a data group of its own needs its own row in each data group table, see [Career contents](/reference/std/career-content#data-your-addon-must-provide).

## Upgrades at the start

`career.career_setup.CareerSetupDataGroup.entry_status.StartingStatus` is the entry point of a My Team career, `career.career_setup.CareerSetupDataGroup.owner_background_outcomes.RNDBackgroundOutcome` the answer about the car. Both name upgrades of the [upgrade tree](/reference/gamedb/upgrade-tables), the first in `r_and_d_upgrades` and the second in `upgrades`. This is how many there are per area:

| Row | Aerodynamics | Chassis | Durability | Engine | All |
|---|---|---|---|---|---|
| `Medium` | 3 | 3 | 4, 3 in 2026 | 2 | 12, 11 in 2026 |
| `Easy` | 4 | 5 | 7, 6 in 2026 | 4 | 20, 19 in 2026 |
| `KeyDevelopment` | 4 | 5 | 3 | 4 | 16 |
| `CrucialDevelopment` | 5 | 7 | 6 | 6 | 24 |

`Hard` and `NoDevelopment` have none. The 2026 lists leave out `motor_generator_unit_heat_durability_1` and `motor_generator_unit_heat_durability_2`, and `CrucialDevelopment` has `turbo_charger_durability_1` in its place. In both car years `KeyDevelopment` and `CrucialDevelopment` name `engine_power_minor_1`, but the My Team trees of 2026 in `upgrades.myteam_om_xm` have no such upgrade. That looks like a slip in the game's data. A tree with other labels probably needs lists of its own. The outcomes also have the numbers in `num_aero`, `num_chassis`, `num_durability` and `num_engine`. `num_engine` is 2 higher than the list in both rows, 6 and 8. The others match.

`add_iconic_drivers_to_team_setup` is off for `Hard` and on for `Medium` and `Easy`. By its name it offers the icons as drivers. `title`, `sub_title` and `ui_id` are the texts and the picture of the entry point.

## Drivers and cars on show

By their names, these rows are the drivers and cars that stand in the scene while the player chooses:

| Table | For | Drivers | Cars |
|---|---|---|---|
| `career.career_setup.CareerSetupDataGroup.SpawnedF1` | the F1 drivers | `lewis_hamilton`, `oscar_piastri`, `carlos_sainz-jr`; in 2026 `lewis_hamilton`, `gabriel_bortoleto`, `valtteri_bottas` | `mclaren_2025`, `ferrari_2025`, `redbull_2025`; in 2026 `gm_cadillac_2026`, `ferrari_2026`, `sauber_2026` |
| `career.career_setup.CareerSetupDataGroup.SpawnedF2` | the F2 drivers | `gabriel_bortoleto`, `isack_hadjar`, `zane_maloney` | `f2_car_24` |
| `career.career_setup.CareerSetupDataGroup.SpawnedDrivers` | the icons, by the label of its row | `ayrton_senna`, `michael_schumacher`, `callie_mayer` | - |
| `career.career_setup.CareerSetupDataGroup.SpawnedDriversAndStoryCar` | the team Konnersport | `callie_mayer`, `aiden_jackson` | `fom_car_2025`; in 2026 `fom_car_2026` |
| `career.career_setup.CareerSetupDataGroup.SpawnedDriversAndZenithCar` | the team Zenith | `zenith_driverfirst`, `zenith_driversecond` | `fom_car_2025`; in 2026 `fom_car_2026` |

`career.career_setup.CareerSetupDataGroup.SpawnedCustom` does the same for an own driver, and `career.career_setup.CareerSetupDataGroup.TeamOwnerClothing` holds the first clothes of the owner.

## Order of last season

A line-up names its order of last season in `previous_season_driver_standings` and `previous_season_team_standings`. Each is a row of `entrants.standings.standings`, with a list `driver_reference` or `team_reference`. The rows hold no points, only the order. These are the line-ups of the current careers and the story, with the number of places:

| Line-up | Drivers | Teams |
|---|---|---|
| `f1_career_2025` | `f1_drivers_2024`, 20 | `f1_teams_2024`, 10 |
| `f1_career_2026` | `f1_drivers_2025`, 22 | `f1_teams_2025`, 11 |
| `career_f2_2024_for_f1_2025` | `f2_drivers_2023`, 22 | `f2_teams_2023`, 11 |
| `career_f2_2025_for_f1_2026` | `f2_drivers_2025`, 22 | `f2_teams_2025`, 11 |
| `f1_2025_story` | `f1_drivers_2024`, 20 | `f1_teams_2024_story`, 11 |

The orders of the two F1 careers, from first to last:

| Row | Order |
|---|---|
| `f1_teams_2024` | `mclaren`, `ferrari`, `redbull`, `mercedes`, `forceindia`, `renault`, `haas`, `tororosso`, `williams`, `sauber` |
| `f1_teams_2025` | `mclaren_26`, `mercedes_26`, `redbull_26`, `ferrari_26`, `williams_26`, `tororosso_26`, `forceindia_26`, `haas_26`, `sauber_26`, `renault_26`, `gm_cadillac_26` |
| `f1_drivers_2024` | `max_verstappen`, `lando_norris`, `charles_leclerc`, `oscar_piastri`, `carlos_sainz-jr`, `george_russell`, `lewis_hamilton`, `fernando_alonso`, `pierre_gasly`, `nico_hulkenberg`, `yuki_tsunoda`, `lance_stroll`, `esteban_ocon`, `alex_albon`, `oliver_bearman`, `liam_lawson`, `jack_doohan`, `andrea-kimi_antonelli`, `gabriel_bortoleto`, `isack_hadjar` |
| `f1_drivers_2025` | `lando_norris`, `max_verstappen`, `oscar_piastri`, `george_russell`, `charles_leclerc`, `lewis_hamilton`, `andrea-kimi_antonelli`, `alex_albon`, `carlos_sainz-jr`, `fernando_alonso`, `nico_hulkenberg`, `isack_hadjar`, `oliver_bearman`, `liam_lawson`, `esteban_ocon`, `lance_stroll`, `pierre_gasly`, `gabriel_bortoleto`, `franco_colapinto`, `arvid_lindblad`, `sergio_perez`, `valtteri_bottas` |

- Not every driver has a place. `franco_colapinto` is in the line-up `f1_2025` but not in `f1_drivers_2024`.
- `career_f2_2024_for_f1_2025` uses the order of the F2 teams of 2023, so none of its teams is in it. `f2_teams_2024` has them all.
- In `f2_drivers_2023` and `f2_drivers_2024` the row `zane_maloney` names the driver `clement_novalak`. So `zane_maloney` has no place in either, and `clement_novalak` has two in the first. That looks like a slip in the game's data.
- The label of a place isn't always the name of its driver or team, and a [selector](/reference/ops/database#selecting-rows) needs the label. In the four orders above the labels of the teams have no `_26`, and three are spelled differently: `torrorosso` for the team `tororosso`, `alexander_albon` for `alex_albon` and `isaac_hadjar` for `isack_hadjar`.
- The order of the garages comes from the team order too, see [Grid size](/reference/gamedb/recipes#grid-size).

A season made as a [content package](/std/systems/career#a-box-with-12-teams) gets its own team order from the core.

## How form is worked out

`career.my_team_renown_and_form.form_calculation.CalculationElement` has 24 elements, which count for both car years. By the names, an element takes the result in `type` and turns it into form with `constant` and `multiplier`. The elements for wins, podiums, a broken cost cap and similar results have the constant 0 and are in [Career money tables](/reference/gamedb/career-money-tables#team-renown-and-form). The rest:

| Elements | `constant` | `multiplier` |
|---|---|---|
| `CurrentSeasonQualifyingRelativeToPerformance`, `PreviousSeasonQualifyingRelativeToPerformance`, `CurrentSeasonRacePositionRelativeToPerformance`, `PreviousSeasonRacePositionRelativeToPerformance` | 2 | 0.5 |
| `CurrentSeasonConstructorsChampionship`, `PreviousSeasonConstructorsChampionship` | -5 | -0.5 |
| `PreviousSeasonPerformanceIndexChange` | 0 | 0.25 |

The database doesn't say in which order the game adds and multiplies, so what follows is a guess from the numbers. Read as (place + constant) x multiplier, the constructors' championship gives 2 for first place, 0 for fifth and -2.5 for tenth. Read as place x multiplier + constant, first place would already give -5.5 and every other place less, although the element has lines for good news too. So the first reading is more likely.

Each element has lines for the paddock gossip in `career.my_team_renown_and_form.form_calculation.CalculationElement.PaddockGossip`. `text` is the text key, and `positive` says whether it is good news. The 7 elements in the table above have two good and two bad lines. 10 others have two good lines, 7 have two bad ones.

[Triggers](/reference/gamedb/effect-tables#triggers) such as `On_Positive_Form` start effects from the form.

## How renown is earned

`career.my_team_stats.RenownPerStat` holds the renown for a result, the same for both car years:

| Row | `RaceWins` | `Podiums` | `Top10Finishes` | `FastestLaps` | `RacesFinished` | `PolePositions` | `Top10Qualifying` |
|---|---|---|---|---|---|---|---|
| `renown` | 10 | 7 | 5 | 2 | 5 | 5 | 3 |

A win is also a podium, a top 10 and a finished race. Whether the game adds those up isn't in the rows. The points a tier needs aren't in the tables of this page either. An addon can read them with [My Team economy](/reference/std/my-team-economy#snapshot).

## What a renown tier gives

`career.my_team_renown_and_form.renown_grants.RenownGrant` has a gift for each tier from 2 to 10:

| Tier | Gift |
|---|---|
| 2 | 100,000 cash, `CashReward_Renown_1` |
| 3 | 5 activities: 2 for `engineering`, 3 for `personnel` |
| 4 | 500 resource points, `ResourcePointsReward_Renown_1` |
| 5 | 13 activities: 3 for `owner`, 4 for `engineering`, 4 for `personnel`, 2 for `corporate` |
| 6 | 250,000 cash, `CashReward_Renown_2` |
| 7 | 12 activities: 8 for `engineering`, 2 for `personnel`, 2 for `corporate` |
| 8 | 2,000 resource points, `ResourcePointsReward_Renown_3` |
| 9 | 500,000 cash, `CashReward_Renown_3` |
| 10 | 2,000 resource points, `ResourcePointsReward_Renown_3` |

Tiers 8 and 10 both name `ResourcePointsReward_Renown_3`. `ResourcePointsReward_Renown_2` (1,000 points) exists, but no row uses it.

`career.my_team_renown_and_form.performance_bonuses.PerformanceBonusTier` has a lasting bonus for each of 13 tiers. Each changes an [attribute](/reference/gamedb/effect-tables#attributes):

| Tier | Reward | Attribute | Amount |
|---|---|---|---|
| 1 | `TeamStatRenown_Mult_Renown` | `MyTeam_TeamStatRenown_Mult` | 1.05 |
| 2 | `OXPMult_All_Renown` | `MyTeam_OXPMult_All` | 1.1 |
| 3 | `FacilityUpgradeMult_Phase_Renown_1` | `MyTeam_FacilityUpgradeMult_Phase` | 2 |
| 4 | `TitleSponsor_LoyaltyMult_All_Renown` | `MyTeam_TitleSponsor_LoyaltyMult_All` | 1.025 |
| 5 | `SecondarySponsor_IncomeMult_Renown` | `MyTeam_SecondarySponsor_IncomeMult` | 1.025 |
| 6 | `Leverage_Action_Base_Increase_Renown_1` | `MyTeam_Leverage_Action_Base_Increase` | 5 |
| 7 | `FacilityUpgradeMult_Phase_Renown_2` | `MyTeam_FacilityUpgradeMult_Phase` | 1 |
| 8 | `Corporate_WeeklyIncome_Mult_Renown_1` | `MyTeam_Corporate_WeeklyIncome_Mult` | 1.25 |
| 9 | `Engineering_ResourcePointGenerationMult_Renown` | `MyTeam_Engineering_ResourcePointGenerationMult` | 1.025 |
| 10 | `TitleSponsor_IncomeMult_Renown` | `MyTeam_TitleSponsor_IncomeMult` | 1.025 |
| 11 | `FacilityUpgradeMult_Phase_Renown_3` | `MyTeam_FacilityUpgradeMult_Phase` | 1 |
| 12 | `CashMult_Everything_Renown` | `MyTeam_CashMult_Everything` | 1.1 |
| 13 | `Leverage_Action_Base_Increase_Renown_2` | `MyTeam_Leverage_Action_Base_Increase` | 10 |

The rewards are rows of `career.my_team_rewards.reward_definitions.MyTeamModReward`, field `magnitude`. Change the amount there, or name another reward in `reward_set`.

## Example

The first two rows give a team of your own its start values, the renown and form for the 2026 career. The other three operations make an order of last season with this team first, and give it to a line-up. `my_team_a` and `my_season` stand for a team and a line-up your addon adds:

```json
{
  "ops": [
    { "op": "add-row", "table": "career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup[_metadata_=f1_career_2026].initial_renown_and_form",
      "from": "career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup[_metadata_=f1_career_2026].initial_renown_and_form.InitialTeamRenownAndForm[_metadata_=Haas]",
      "set": { "_metadata_": "My Team A", "team": "my_team_a", "renown_points": "3000", "form_points": "4" } },
    { "op": "add-row", "table": "bank.initial_team_cash",
      "from": "bank.initial_team_cash.InitialTeamCash[_metadata_=haas]",
      "set": { "_metadata_": "my_team_a", "team": "my_team_a", "cash": "2000000" } },
    { "op": "add-row", "table": "entrants.standings",
      "from": "entrants.standings.standings[_metadata_=f1_teams_2025]",
      "set": { "_metadata_": "my_season_teams" } },
    { "op": "set", "select": "entrants.standings.standings[_metadata_=my_season_teams].team_reference[_metadata_=mclaren]",
      "field": "team", "value": "my_team_a" },
    { "op": "set", "select": "entrants.entrant_lists.entrant_list[_metadata_=my_season]",
      "field": "previous_season_team_standings", "value": "my_season_teams" }
  ]
}
```

Your team takes the place of `mclaren_26`, and the new order keeps the other teams of `f1_teams_2025`. Set each of them to a team of your line-up in the same way, with the labels from the list above. The game's own `_26` teams have no row for money, so the second row may have no effect in a 2026 career. A team from the team library gets both rows from its donor, so leave the first two operations out there.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career money tables](/reference/gamedb/career-money-tables) for money, sponsors and the start values of each team.
- [Grid tables](/reference/gamedb/entrant-tables) for the line-ups.
- [Career](/std/systems/career) for a career with your own seasons.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
