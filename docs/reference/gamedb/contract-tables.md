# Contract tables

These tables hold how a contract is made in a My Team career: what a counteroffer changes and what a driver asks for. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

What a sponsor pays and what a missed performance clause costs is in [Career money tables](/reference/gamedb/career-money-tables), and which driver moves to which team is in [Driver market tables](/reference/gamedb/driver-market-tables).

## The offer

`career.generic_contracts.ContractProvider` has a row for drivers and a row for sponsors. By the names, the first offer varies between `default_min` and `default_max`, as a share of the value. For drivers:

| `ContractStat` | `default_min` | `default_max` |
|---|---|---|
| `DriverSigningBonus` | 0 | 0 |
| `DriverSalary` | -0.05 | 0.05 |
| `DriverChanceOfSuccess` | 0 | 0 |
| `TeamPerformanceClauseLevel` | 0 | 0 |
| `TeamPerformanceClausePenalty` | -0.05 | 0.05 |
| `TeamPerformanceClauseActive` | 0 | 0 |

For sponsors:

| `ContractStat` | `default_min` | `default_max` |
|---|---|---|
| `SponsorSeasonalGoal` | 0 | 0 |
| `SponsorSigningBonus` | 0 | 0 |
| `SponsorWeeklyIncome` | 0 | 0 |
| `SponsorChanceOfSuccess` | 0 | 0 |

## Counteroffers

In `career.generic_contracts.ContractProvider.CounterofferDefinition`, a counteroffer makes some parts better and others worse. The amounts look like shares, so 0.6 would be 60 %. The clause level and the season goal have whole numbers, probably steps. For drivers:

| Row | `MakeBetter` | `MakeWorse` |
|---|---|---|
| `BetterSalary` | `DriverSalary` 0.6 | 2 of `DriverSigningBonus` -0.4, `DriverChanceOfSuccess` -0.5, `TeamPerformanceClauseLevel` -1, `TeamPerformanceClausePenalty` -0.7 |
| `BetterSigningBonus` | `DriverSigningBonus` 0.6 | 2 of `DriverSalary` -0.4, `DriverChanceOfSuccess` -0.6, `TeamPerformanceClauseLevel` -1, `TeamPerformanceClausePenalty` -0.6 |
| `BetterPerformanceClause` | `TeamPerformanceClauseLevel` 1 | 2 of `DriverSigningBonus` -0.7, `DriverSalary` -0.6, `DriverChanceOfSuccess` -0.4, `TeamPerformanceClausePenalty` -0.5 |
| `BetterPerformanceClausePenalty` | `TeamPerformanceClausePenalty` 0.6 | 2 of `DriverSigningBonus` -0.6, `DriverSalary` -0.5, `DriverChanceOfSuccess` -0.7, `TeamPerformanceClauseLevel` -1 |
| `BetterChance` | `DriverChanceOfSuccess` 0.6 | 2 of `DriverSigningBonus` -0.5, `DriverSalary` -0.7, `TeamPerformanceClauseLevel` -1, `TeamPerformanceClausePenalty` -0.4 |
| `RiskyOffer` | 2 of `DriverSalary` 0.8, `DriverSigningBonus` 0.8, `TeamPerformanceClauseLevel` 1, `TeamPerformanceClausePenalty` 0.8 | `DriverChanceOfSuccess` -0.8 |

For sponsors:

| Row | `MakeBetter` | `MakeWorse` |
|---|---|---|
| `EasierSeasonalGoal` | `SponsorSeasonalGoal` 1 | 2 of `SponsorSigningBonus` -0.2, `SponsorWeeklyIncome` -0.2 |
| `HigherSigningPayout` | `SponsorSigningBonus` 0.2 | 2 of `SponsorSeasonalGoal` -1, `SponsorWeeklyIncome` -0.2 |
| `HigherIncome` | `SponsorWeeklyIncome` 0.2 | 2 of `SponsorSeasonalGoal` -1, `SponsorSigningBonus` -0.2 |
| `Risky` | 2 of `SponsorSeasonalGoal` 1, `SponsorSigningBonus` 0.2, `SponsorWeeklyIncome` 0.2 | `SponsorChanceOfSuccess` -0.65 |

"2 of" means that the game picks two of the parts that follow (`number_to_select`). The row `TestContractProvider` is probably left over from development.

## What a driver asks for

`career.leverage` holds what a driver expects of a team. The ratings of the driver decide, between a minimum and a maximum:

| What | From the ratings | `min` | `max` |
|---|---|---|---|
| The team performance a driver wants | 0.7 x `racecraft` + 0.3 x `pace` | 0 | 11 |
| The renown a driver wants | 0.2 x `experience` | 1 | 10 |
| The staff in Engineering a driver wants | 1 x `experience` | 160 | 700 |

The tables are `career.leverage.performance_index`, `career.leverage.preferred_renown` and `career.leverage.preferred_max_eng_workforce`, in this order. The first two have an `age_baseline` of 25, probably the age the values count for.

The leverage itself, the strength of the team in the talks, changes with what happens in the career. The amounts are in [Career money tables](/reference/gamedb/career-money-tables), together with the performance clauses.

Two curves use the leverage, by their names one for the chance of success and one for the penalty of a clause: `career.my_team_driver_contracts.contract_values.success_chance.driver_leverage_to_success_modifier_map` and `career.my_team_driver_contracts.contract_values.penalty_clause.driver_leverage_to_clause_penalty_modifier_map`. The format of a curve is in [File format](/reference/gamedb/format).

## Quick practice

`career.quick_practice.QuickPracticeConfig` is probably the practice that the game simulates for the player. A riskier choice takes less time:

| Choice | `min_chance` | `max_chance` | `time_modifier` |
|---|---|---|---|
| `guaranteed` | 1 | 1 | 1.5 |
| `low` | 0.7 | 0.9 | 1.3 |
| `medium` | 0.5 | 0.7 | 1 |
| `high` | 0.25 | 0.5 | 0.75 |

| Field | Stock |
|---|---|
| `minimum_laps_to_start` | 18 |
| `time_per_resource_point` | 8 |
| `time_variance` | 0.4 |
| `effect_of_success_on_time` | 0.5 |
| `max_categories` | 3 |
| `max_rewards` | 5 |

## Academies

`driver_academies.driver_academy_group` has a row per season, and in it the academies with their teams:

| Academy | Teams 2025 | Teams 2026 |
|---|---|---|
| `mercedes_driver_academy` | `mercedes`, `forceindia` | `mercedes_26`, `forceindia_26` |
| `ferrari_driver_academy` | `ferrari`, `haas` | `ferrari_26`, `haas_26` |
| `red_bull_driver_academy` | `redbull`, `tororosso` | `redbull_26`, `tororosso_26` |
| `renault_driver_academy` | `renault` | `renault_26` |
| `mclaren_driver_academy` | `mclaren` | `mclaren_26` |
| `williams_driver_academy` | `williams` | `williams_26` |
| `sauber_driver_academy` | `sauber` | `sauber_26` |
| `gm_cadillac_driver_academy` | - | `gm_cadillac_26` |

`career.f1_entry_requirements.matching_teams.MatchingTeams` joins an F1 team to an F2 team, probably for a career that starts in F2:

| `f1_team` | `f2_teams` |
|---|---|
| `ferrari` | `prema_24` |
| `renault` | `mpmotorsport_24` |

## Example

Success in a clause is worth more, and a missed one costs less:

```json
{
  "ops": [
    { "op": "set", "select": "career.leverage.message_providers.ProviderListener[_metadata_=MessagePerformanceClauseSuccess]",
      "field": "reward", "value": "15" },
    { "op": "set", "select": "career.leverage.message_providers.ProviderListener[_metadata_=MessagePerformanceClauseFailed]",
      "field": "reward", "value": "-5" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career](/std/systems/career) for the contract switches of your own career.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
