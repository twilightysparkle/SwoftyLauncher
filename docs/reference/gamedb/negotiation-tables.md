# Negotiation and transfer tables

These tables hold what a driver expects of a team, how the talks for a contract go, and who leaves a team in a career that starts in 2026. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The offers, the counteroffers and what decides the leverage are in [Contract tables](/reference/gamedb/contract-tables). The careers that start in 2025, the free drivers and the secret meetings are in [Driver market tables](/reference/gamedb/driver-market-tables). This page has what those two leave out.

## What a driver expects of a team

Three tables in `driver_market.driver_market.DataGroup_N` say how good a team has to be for a driver. `DataGroup_N` has the two rows `2025` and `2026`, one per season a career can start in. Every row names a `driver` and two points. By the names, a driver with the recognition `driver_min_recognition` accepts the team value `team_min_…`, and with `driver_max_recognition` wants `team_max_…`. `lowered_expectation_when_not_on_team` is probably how much less a driver wants of a team they don't drive for.

For the two positions a lower number is a better team. The performance index seems to run the same way, because [the clauses](/reference/gamedb/career-money-tables#driver-contracts) of level 1 have the hardest targets. So in every row a driver with more recognition wants a better team. What the game does between the two points has not been checked. How recognition is worked out is in [Career money tables](/reference/gamedb/career-money-tables#driver-recognition).

The rows below are those of 2025. The rows of 2026 have the same numbers, with `arvid_lindblad` in the place of `yuki_tsunoda` and `franco_colapinto` in the place of `jack_doohan`.

| Table | Fields with the team's value |
|---|---|
| `driver_market.driver_market.DataGroup_N.performance_index_expectations.NCSPerformanceIndexExpectations_N` | `team_min_performance_index`, `team_max_performance_index` |
| `driver_market.driver_market.DataGroup_N.previous_best_finishing_position_expectations.NCSPreviousBestFinishingPositionExpectations_N` | `team_min_best_finishing_position`, `team_max_best_finishing_position` |
| `driver_market.driver_market.DataGroup_N.previous_constructors_championship_position_expectations.NCSPreviousConstructorsChampionshipPositionExpectations_N` | `team_min_prev_constructors_championship_position`, `team_max_prev_constructors_championship_position` |

In a cell below, "8 at 40, 4 at 80, 2" means: value 8 at a recognition of 40, value 4 at 80, and 2 for `lowered_expectation_when_not_on_team`:

| `driver` | Performance index | Best finishing position | Constructors' championship |
|---|---|---|---|
| `alex_albon` | 8 at 40, 4 at 80, 2 |  | 8 at 56, 5 at 88, 2 |
| `lewis_hamilton` | 5 at 64, 3 at 88, 2 |  |  |
| `pierre_gasly` | 8 at 40, 5 at 80, 2 |  |  |
| `oliver_bearman` | 9 at 40, 5 at 80, 2; 9 at 32, 7 at 64, 1 |  |  |
| `isack_hadjar` | 9 at 48, 6 at 80, 1 | 17 at 40, 9 at 72, 3 |  |
| `lance_stroll` | 10 at 28, 8 at 60, 1 | 12 at 56, 6 at 88, 4 |  |
| `yuki_tsunoda` | 8 at 35, 5 at 75, 1 |  |  |
| `andrea-kimi_antonelli` | 7 at 35, 3 at 75, 1 | 15 at 24, 10 at 56, 3 |  |
| `fernando_alonso` | 6 at 40, 3 at 80, 1 |  |  |
| `gabriel_bortoleto` | 10 at 28, 8 at 60, 1 | 15 at 28, 11 at 60, 3 |  |
| `jack_doohan` | 10 at 28, 8 at 60, 1 | 15 at 28, 11 at 60, 3 |  |
| `max_verstappen` |  | 6 at 60, 1 at 100, 3 |  |
| `carlos_sainz-jr` |  | 10 at 60, 6 at 100, 2 |  |
| `george_russell` |  | 6 at 48, 1 at 100, 3 | 5 at 60, 3 at 100, 2 |
| `lando_norris` |  | 10 at 40, 5 at 80, 5 |  |
| `liam_lawson` |  | 14 at 32, 10 at 64, 4 |  |
| `oscar_piastri` |  | 11 at 40, 3 at 80, 3 |  |
| `charles_leclerc` |  | 10 at 35, 3 at 75, 3 | 5 at 60, 3 at 100, 2 |
| `nico_hulkenberg` |  |  | 9 at 48, 6 at 80, 1 |

::: tip Look at the row names
Two drivers have a row with another name: `alex_albon` has `alexander_albon` and `isack_hadjar` has `isaac_hadjar`. A selection with `_metadata_` needs the name of the row. `oliver_bearman` has two rows with different numbers in the first table, so that name fits both.
:::

## What the leverage does

Two curves turn the leverage into a factor, on a scale from 0 to 120:

| Curve | Leverage and factor |
|---|---|
| `career.my_team_driver_contracts.contract_values.success_chance.driver_leverage_to_success_modifier_map` | 0: 0, 36: 0.25, 84: 0.5, 120: 0.7 |
| `career.my_team_driver_contracts.contract_values.penalty_clause.driver_leverage_to_clause_penalty_modifier_map` | 0: 1, 24: 1, 48: 0.95, 72: 0.8, 96: 0.6, 120: 0.5 |

By the names, more leverage gives a better chance of success and a smaller penalty in the clause. The curve holds the points as fractions of `maxx`: the leverage 36 is written as `0.3`.

Rewards of the career change the leverage too. `career.my_team_rewards.reward_definitions.MyTeamLeverageReward_N` has 18 rows, for both drivers (`LeverageReward_Both_…`), one of them (`LeverageReward_DriverA_…`) and the other (`LeverageReward_DriverB_…`). The `amount` is the same for all three: 2 for `…_Small` and -2 for `…_nSmall`, 3 for `…_Medium` and -3 for `…_nMedium`, 5 for `…_Large` and -5 for `…_nLarge`.

`career.leverage.LeverageDataGroup_N` joins the leverage to the two car years: `career.leverage.LeverageDataGroup_N.preferred_shared.f1_setup_mode` is `f1` in `f1_career_2025` and `f1_26` in `f1_career_2026`. `career.leverage.LeverageDataGroup_N.preferred_shared.max_overall` is 99 in both.

## More about counteroffers

The parts of each counteroffer and their amounts are in [Contract tables](/reference/gamedb/contract-tables#counteroffers). These are the fields around them:

| Field | What it says |
|---|---|
| `career.generic_contracts.ContractProvider_N.CounterofferDefinition_N.required` | Probably a counteroffer that is always in the choice. In the rows for drivers and sponsors, true only for `RiskyOffer` (drivers) and `Risky` (sponsors) |
| `career.generic_contracts.ContractProvider_N.CounterofferDefinition_N.risky` | Marks the risky offer. True for the same two rows |
| `career.generic_contracts.ContractProvider_N.CounterofferDefinition_N.title` | Id of a text, probably its name on the screen |
| `career.generic_contracts.ContractProvider_N.Fallback_N` | By its name, what the sponsor falls back to. `career.generic_contracts.ContractProvider_N.Fallback_N.CounterofferDefinition_N.CounterofferStatGroup_N.CounterofferStatDefinition_N` names all four parts of a sponsor contract, each with the `amount` -0.5. The row for drivers has no fallback |
| `career.generic_contracts.ContractProvider_N.ContractStat_N.counteroffer_modifier_attributes` | Attribute that changes this part in a counteroffer |
| `career.generic_contracts.ContractProvider_N.ContractStat_N.fallback_modifier_attributes` | The same for the fallback. Set for `SponsorSeasonalGoal`, `SponsorSigningBonus`, `SponsorWeeklyIncome` |

Drivers have 6 counteroffers and sponsors 4. The attributes follow one pattern, such as `MyTeam_Contracts_DriverSalary_Counteroffer_Modifier`. A declined offer also has one: `career.leverage.message_providers.ProviderListener_N.attribute_modifiers` is `MyTeam_Contracts_Offer_Fail_Leverage_Mult` in the row `MessageDriverContractDeclined`. How to change an attribute is in [Attribute and effect tables](/reference/gamedb/effect-tables).

## The money in a performance clause

[Career money tables](/reference/gamedb/career-money-tables#driver-contracts) has the targets of the clauses. This is the `penalty` of each, in `career.my_team_driver_contracts.contract_values.performance_clauses.PerformanceIndexLevel_N.TeamPerformanceClause_N`:

| Level | `constructor_position` | `constructor_points` | `wins` | `podiums` | `top10s` |
|---|---|---|---|---|---|
| 1 |  | 4,000,000 | 4,500,000 | 3,500,000 |  |
| 2 | 4,500,000 | 3,500,000 | 4,000,000 | 3,250,000 |  |
| 3 | 3,750,000 | 3,000,000 | 3,500,000 | 3,000,000 |  |
| 4 | 3,000,000 | 2,500,000 |  | 2,250,000 | 2,250,000 |
| 5 | 2,750,000 | 2,250,000 |  | 2,000,000 | 2,000,000 |
| 6 | 2,500,000 | 2,000,000 |  |  | 1,250,000 |
| 7 | 2,000,000 | 1,750,000 |  |  | 125,000 |
| 8 | 1,250,000 | 1,500,000 |  |  | 1,000,000 |
| 9 | 1,500,000 | 1,250,000 |  |  |  |
| 10 | 1,250,000 | 1,000,000 |  |  |  |
| 11 | 1,000,000 | 750,000 |  |  |  |

::: tip Two amounts out of line
The amounts fall from level to level, with two exceptions: `constructor_position` is lower at level 8 than at level 9, and `top10s` is lower at level 7 than at level 8. Both may be slips in the game's data.
:::

## Who leaves in a career from 2026

These are the values of the row `2026` of `driver_market.driver_market.DataGroup_N`. The firings are in `driver_market.driver_market.DataGroup_N.driver_firings.DriverFiredSchedule_N`. The number is `season_index`, and 0 is the first season. A career probably uses one of the four schedules, not all of them:

| Row | Fired |
|---|---|
| `DriverFiredSchedule` | `lance_stroll` 0, `franco_colapinto` 0, `esteban_ocon` 1, `arvid_lindblad` 1, `sergio_perez` 2, `george_russell` 3, `charles_leclerc` 4, `oliver_bearman` 5, `oscar_piastri` 7, `valtteri_bottas` 8 |
| `DriverFiredSchedule_1` | `lance_stroll` 0, `lewis_hamilton` 0, `fernando_alonso` 1, `esteban_ocon` 1, `nico_hulkenberg` 2, `pierre_gasly` 2, `andrea-kimi_antonelli` 3, `carlos_sainz-jr` 4, `gabriel_bortoleto` 6, `valtteri_bottas` 7, `lando_norris` 8 |
| `DriverFiredSchedule_2` | `oliver_bearman` 0, `liam_lawson` 0, `arvid_lindblad` 1, `isack_hadjar` 2, `valtteri_bottas` 2, `nico_hulkenberg` 4, `franco_colapinto` 4, `alex_albon` 5, `sergio_perez` 6, `max_verstappen` 8 |
| `DriverFiredSchedule_3` | `nico_hulkenberg` 0, `isack_hadjar` 0, `sergio_perez` 1, `gabriel_bortoleto` 2, `esteban_ocon` 2, `alex_albon` 4, `liam_lawson` 4, `george_russell` 5, `charles_leclerc` 6, `max_verstappen` 8 |

The retirements are in `driver_market.driver_market.DataGroup_N.driver_retirements.DriverRetirementSchedule_N`. The date is always 14 December, and every announcement comes earlier in the same year:

| Row | Retires |
|---|---|
| `DriverRetirementSchedule_0` | `fernando_alonso` 2026, `lewis_hamilton` 2027, `nico_hulkenberg` 2029, `carlos_sainz-jr` 2030, `valtteri_bottas` 2031, `esteban_ocon` 2033, `lance_stroll` 2034, `pierre_gasly` 2035 |
| `DriverRetirementSchedule_1` | `lewis_hamilton` 2026, `fernando_alonso` 2027, `max_verstappen` 2028, `sergio_perez` 2029, `carlos_sainz-jr` 2031, `alex_albon` 2033, `esteban_ocon` 2034, `george_russell` 2035 |
| `DriverRetirementSchedule_2` | `max_verstappen` 2026, `fernando_alonso` 2028, `nico_hulkenberg` 2028, `sergio_perez` 2029, `lance_stroll` 2030, `carlos_sainz-jr` 2031, `lando_norris` 2032, `charles_leclerc` 2033 |
| `DriverRetirementSchedule_3` | `fernando_alonso` 2026, `lewis_hamilton` 2027, `nico_hulkenberg` 2029, `carlos_sainz-jr` 2030, `charles_leclerc` 2031, `esteban_ocon` 2033, `lance_stroll` 2034, `oscar_piastri` 2035 |
| `DriverRetirementSchedule_4` | `lewis_hamilton` 2026, `fernando_alonso` 2027, `max_verstappen` 2028, `nico_hulkenberg` 2029, `carlos_sainz-jr` 2031, `sergio_perez` 2033, `oscar_piastri` 2034, `george_russell` 2035 |
| `DriverRetirementSchedule_5` | `nico_hulkenberg` 2026, `fernando_alonso` 2028, `valtteri_bottas` 2028, `lewis_hamilton` 2029, `pierre_gasly` 2030, `carlos_sainz-jr` 2031, `franco_colapinto` 2032, `oliver_bearman` 2033 |

The [free drivers](/reference/gamedb/driver-market-tables#free-drivers-at-the-start-of-my-team) of 2026 are in none of these schedules. To keep one of them away at the start of My Team, put another driver into that row there. A driver with a seat probably becomes free when the team fires them, so a higher `season_index` should make them available later. To write a whole list of your own from a native plugin, use [the driver market](/std/systems/career#the-driver-market) of the career system.

## Examples

More generous talks: asking for a better salary makes one part worse instead of two, the risky offer costs less chance, and a team without leverage still has some chance:

```json
{
  "ops": [
    { "op": "set", "select": "career.generic_contracts.ContractProvider[_metadata_=DriverContractProvider].CounterofferDefinition[_metadata_=BetterSalary].CounterofferStatGroup[_metadata_=MakeWorse]",
      "field": "number_to_select", "value": "1" },
    { "op": "set", "select": "career.generic_contracts.ContractProvider[_metadata_=DriverContractProvider].CounterofferDefinition[_metadata_=RiskyOffer].CounterofferStatGroup[_metadata_=MakeWorse].CounterofferStatDefinition[_metadata_=DriverChanceOfSuccess]",
      "field": "amount", "value": "-0.5" },
    { "op": "set", "select": "career.my_team_driver_contracts.contract_values.success_chance",
      "field": "driver_leverage_to_success_modifier_map", "value": "@v2@minx:0,maxx:120,miny:0,maxy:1,0:0.15,0.3:0.4,0.7:0.6,1:0.8" }
  ]
}
```

In a career from 2026, Stroll is fired in the third season instead of the first. Two of the four schedules fire Stroll, so both are changed:

```json
{
  "ops": [
    { "op": "set", "select": "driver_market.driver_market.DataGroup[_metadata_=2026].driver_firings.DriverFiredSchedule[_metadata_=DriverFiredSchedule].DriverFired[_metadata_=Season_1_DriverFired_1]",
      "field": "season_index", "value": "2" },
    { "op": "set", "select": "driver_market.driver_market.DataGroup[_metadata_=2026].driver_firings.DriverFiredSchedule[_metadata_=DriverFiredSchedule_1].DriverFired[_metadata_=Season_1_DriverFired_1]",
      "field": "season_index", "value": "2" }
  ]
}
```

For a career that starts in 2025, a performance index row for `franco_colapinto`, who has none there. It copies the numbers of `jack_doohan`:

```json
{
  "ops": [
    { "op": "add-row", "table": "driver_market.driver_market.DataGroup[_metadata_=2025].performance_index_expectations",
      "from": "driver_market.driver_market.DataGroup[_metadata_=2025].performance_index_expectations.NCSPerformanceIndexExpectations[_metadata_=jack_doohan]",
      "set": { "_metadata_": "franco_colapinto", "driver": "franco_colapinto" } }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Contract tables](/reference/gamedb/contract-tables) for the offers and counteroffers.
- [Driver market tables](/reference/gamedb/driver-market-tables) for the careers that start in 2025.
- [Career money tables](/reference/gamedb/career-money-tables) for the targets of the clauses and recognition.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
