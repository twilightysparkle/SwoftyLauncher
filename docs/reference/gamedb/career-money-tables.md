# Career money and reputation tables

These tables decide how much money a career starts with, what sponsors and contracts pay, and how a team's or driver's reputation is worked out. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes careers your addon doesn't touch. Start values are probably read when a career is created, so test with a new career.
:::

Many tables exist twice, in the data groups `f1_career_2025` and `f1_career_2026`. Change both if the addon is for both car years.

## Money at the start

| Table | Row | Value |
|---|---|---|
| `career.career_setup.CareerSetupDataGroup_N.entry_status.StartingStatus_N` | `Hard` | `cash_balance` 0, `facility_upgrade_level` 0, no upgrades |
| | `Medium` | 5,000,000, facilities at level 1, 12 upgrades (11 in 2026) |
| | `Easy` | 10,000,000, facilities at level 2, 20 upgrades (19 in 2026) |
| `career.career_setup.CareerSetupDataGroup_N.owner_background_outcomes.InitialCashBackgroundOutcome_N` | `NoInitialCash` | `initial_cash` 0 |
| | `SomeInitialCash` | 2,500,000 |
| | `SignificantInitialCash` | 7,500,000 |
| `bank.initial_team_cash.InitialTeamCash_N` | `konnersport` | `cash` 5,000,000 |
| | `zenith` | 5,500,000 |
| | the ten 2025 teams and `user_defined` | 0 |
| `bank.initial_driver_cash.InitialDriverCash_N` | `user_defined` | 300,000 |
| | `lewis_hamilton` | 0 |

`entry_status` is the entry point of a My Team career. The background outcomes belong to the answers about the owner. `RNDBackgroundOutcome_N` next to them gives upgrades instead of money. `r_and_d_upgrades` and `upgrades` are comma lists of upgrade names.

`bank.initial_team_cash` has no row for a `_26` team.

## Budgets

`bank.budgets.Budget_N` has four splits. In each, the `ratio` of the five pools adds up to 100:

| Pool | `cap` | `Budget_0` | `Budget_1` | `Budget_2` | `Budget_3` |
|---|---|---|---|---|---|
| `ResearchAndDevelopment` | 1,500,000 | 50 | 45 | 40 | 50 |
| `Facilities` | 4,000,000 | 10 | 15 | 20 | 15 |
| `DriverContracts` | 100,000,000 | 35 | 35 | 35 | 30 |
| `ActivitiesAndDepartmentEvents` | 500,000 | 5 | 5 | 5 | 5 |
| `Other` | 0 | 0 | 0 | 0 | 0 |

`enforce_cap` is on for all. `bank.facility_budgets.FacilityBudget_N` splits the facility money the same way:

| Pool | `FacilityBudget_0` | `FacilityBudget_1` | `FacilityBudget_2` | `FacilityBudget_3` |
|---|---|---|---|---|
| `Engineering` | 50 | 60 | 50 | 50 |
| `Personnel` | 25 | 20 | 30 | 20 |
| `Corporate` | 25 | 20 | 20 | 30 |

Which teams use which split isn't in these rows. Each facility split also has `cost_cap_fraction_engineering_cutoff` (0.95) and `cost_cap_fraction_workforce_cutoff` (0.9), and lets the workforce grow or shrink by 0.05 (`workforce_increase_fraction`, `workforce_decrease_fraction`).

`bank.settings.cash_rate.CashRateModifiers_N` has the factors for a reduced and an increased cash rate:

| Row | `reduced_rate_modifier` | `increased_rate_modifier` |
|---|---|---|
| `PlayerTeamCashRateModifier` | 0.7 | 1.25 |
| `AiTeamCashRateModifier` | 0.6 | 1.25 |

## Sponsor money

To add a brand of your own, see [Adding a sponsor](/reference/data/sponsors). The money is here:

| Table | What it holds |
|---|---|
| `career.my_team_sponsors.MyTeamSponsorsDataGroup_N.my_team_sponsors.title_sponsor_N` | 15 title sponsors per data group. `signing_bonus` is 7,095,000 to 8,089,000, `lump_sum` 420,000 to 960,000. Each names a standard, an easier and a harder season goal |
| `career.my_team_sponsors.weekly_income_per_decal_thresholds.MyTeamSponsorsWeeklyIncomePerDecalThreshold_N` | Weekly income per decal, probably of the secondary sponsors, see below |
| `sponsors.sponsor_goals.sponsor_goal_N` | 116 goals with their condition, the time they count for (`remember_until`) and the name of their reward |
| `sponsors.sponsor_rewards.sponsor_reward_N` | 143 rewards: money (`sponsor_reward`) and loyalty points (`loyalty_xp`) |

The income falls with the number of decals on the car:

| Decals | `income` |
|---|---|
| 1 to 20 | 25,000 |
| 21 to 40 | 15,000 |
| 41 to 70 | 10,000 |
| 71 to 90 | 5,000 |

The rewards without loyalty points, by the time their goal runs:

| Goal for | `sponsor_reward` | Examples |
|---|---|---|
| a session | 35,000 to 250,000 | no retirement 35,000, pole position 250,000 |
| a weekend | 25,000 to 300,000 | 10 laps 25,000, 44 points 300,000 |
| a season | 2,200,000 to 6,000,000 | top 10 2,200,000, champion 6,000,000 |

The season goals of the title sponsors pay 4,180,000 to 16,957,500 and give 50 (easier), 100 (standard) or 150 (harder) loyalty points. The one exception is `monnaie_sgoalreward_standard`, which gives 150.

## Driver contracts

`career.my_team_driver_contracts.contract_values.performance_clauses.PerformanceIndexLevel_N` has the targets a driver can put into a contract, one set per performance index level. Level 1 has the hardest targets:

| Level | Constructors' position | Points | Wins | Podiums | Top 10s |
|---|---|---|---|---|---|
| 1 | | 100 | 5 | 5 | |
| 2 | 1 | 75 | 3 | 4 | |
| 3 | 2 | 50 | 1 | 3 | |
| 4 | 3 | 40 | | 2 | 10 |
| 5 | 4 | 35 | | 1 | 7 |
| 6 | 5 | 30 | | | 3 |
| 7 | 6 | 25 | | | 3 |
| 8 | 7 | 20 | | | 2 |
| 9 | 8 | 15 | | | |
| 10 | 9 | 10 | | | |
| 11 | 10 | 5 | | | |

`penalty` is the money at stake, from 4,500,000 at the top down to 750,000. The top 10 clause of level 7 has 125,000, a tenth of the 1,250,000 one level above. That may be a slip in the game's data.

`career.generic_contracts.ContractProvider_N.number_of_counteroffers` is 3 for drivers and for sponsors.

`career.leverage.message_providers.ProviderListener_N` moves the leverage in a negotiation: 5, 10 and 15 for early, advanced and final talks, -10 and -15 for the rumours, -5 for a declined offer, and 10 or -10 for a performance clause that was met or missed.

## Team renown and form

These tables are in `career.my_team_renown_and_form`.

`career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup_N.initial_renown_and_form.InitialTeamRenownAndForm_N` sets where each team starts. The 2026 rows have the same numbers and add Cadillac:

| Team | `renown_points` | `form_points` |
|---|---|---|
| Ferrari | 7500 | 6.11 |
| Mercedes | 5000 | 5.4 |
| McLaren | 3500 | 7.8 |
| Red Bull | 2000 | 6.3333 |
| Alpine | 500 | 0.77 |
| Aston Martin | 500 | -0.9895 |
| Williams | 500 | -2.59 |
| Racing Bulls | 250 | 0.1666 |
| Haas | 100 | 1.1 |
| Sauber, Cadillac | 100 | -1.6 |

`career.my_team_renown_and_form.form_calculation.CalculationElement_N` has 24 parts of the form value. The main `multiplier` values are the same for the current and the previous season:

| Result | `multiplier` |
|---|---|
| Win | 5 |
| Podium | 3 |
| Race in the top 10, below it | 1, -1 |
| Retirement | -3 |
| Pole position | 1 |
| Qualifying in the top 10, below it | 0.25, -0.25 |
| Cost cap broken in the previous season | -10 |

`PreviousSeasonDNFs` has the `type` `CurrentSeasonDNFs`, so it seems to count the current season's retirements a second time.

`career.my_team_renown_and_form.renown_grants.RenownGrant_N` lists what a team gets when it reaches a renown tier. `career.my_team_renown_and_form.performance_bonuses.PerformanceBonusTier_N` lists the bonus of each tier. Both name rows of `career.my_team_rewards.reward_definitions`. The money rows there are `MyTeamCashReward_N`:

| Row | `amount` |
|---|---|
| `CashReward_Renown_1`, `_2`, `_3` (tiers 2, 6 and 9) | 100,000, 250,000, 500,000 |
| `CashReward_Activity_VerySmall` to `_VeryLarge` | 5,000, 10,000, 25,000, 50,000, 75,000 |
| `CashReward_DeptEvent_VerySmall` to `_VeryLarge` | 10,000, 25,000, 50,000, 75,000, 100,000 |

The `CashReward_DeptEvent_n…` rows take the same amounts away.

## Driver recognition

`recognition` holds how a team values its drivers:

| Table | What it holds |
|---|---|
| `recognition.driver_rating_bonus_ranges.DriverRatingBonusRange_N` | Bonus by driver rating, from 0.5 (51 to 60) to 8 (97 to 99) |
| `recognition.contract_target_bonuses.ContractRatingTargetBonus_N` | Bonus by the difference to the contract's target: -9 at -3, 0 at 0, 4 at +1, 20 at +10 |
| `recognition.upgrades.secret_upgrades_N` | Three secret upgrades, at 35, 50 and 60 |
| `recognition.upgrades.simultaneous_upgrades_N` | Upgrades at the same time: 1 at 40, 2 at 55, 99 at 65 |
| `recognition.RecognitionDataGroup_N.team_modifiers.TeamModifier_N` | Per team: `weightings` (four numbers), `ai_weighting` and the driver the others are compared with |
| `recognition.RecognitionDataGroup_N.driver_modifiers.DriverModifier_N` | `years_with_team` per driver |

The first of the four `weightings` runs from 0.6 at McLaren and Red Bull to 1.25 at Sauber.

## Example

A new My Team career on the hardest entry point starts with 2,000,000 in both car years, and the player's career driver starts with 100,000:

```json
{
  "ops": [
    { "op": "set", "select": "career.career_setup.CareerSetupDataGroup[_metadata_=f1_career_2025].entry_status.StartingStatus[_metadata_=Hard]",
      "field": "cash_balance", "value": "2000000" },
    { "op": "set", "select": "career.career_setup.CareerSetupDataGroup[_metadata_=f1_career_2026].entry_status.StartingStatus[_metadata_=Hard]",
      "field": "cash_balance", "value": "2000000" },
    { "op": "set", "select": "bank.initial_driver_cash.InitialDriverCash[_metadata_=user_defined]",
      "field": "cash", "value": "100000" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Adding a sponsor](/reference/data/sponsors) for a brand of your own.
- [Career](/std/systems/career) for a career with your own calendar, teams and upgrades.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
