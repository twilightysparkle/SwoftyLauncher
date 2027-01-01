# Team owner tables

These tables hold the owner of a My Team career: the experience they gain, their perks and their background. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Level and experience

`career.owner_perks.level_and_xp`:

| Field | Value |
|---|---|
| `gradient` | 20 |
| `level_cap` | 20 |
| `tp_per_level` | 1 |
| `y_intercept` | 100 |

The names suggest that the experience for the next level is a straight line: 100 plus 20 per level. Each level gives one training point, and level 20 is the highest.

`career.owner_perks.providers.OwnerXPProvider` holds what gives experience, and for which of the three branches:

| Row | Branches | `xp` |
|---|---|---|
| `ResearchComplete` | Engineering | 3 |
| `DevelopmentComplete` | Engineering | 3 |
| `EquipPartFirstTime` | Engineering | 5 |
| `OwnerActivityComplete` | Stewardship | 1 |
| `EngineerActivityComplete` | Engineering | 1 |
| `CorporateActivityComplete` | Corporate | 1 |
| `PersonnelActivityComplete` | Stewardship | 1 |
| `DepartmentEventComplete` | Stewardship | 5 |
| `FacilityPhaseUnlocked` | Stewardship | 35 |
| `FacilityUpgradeComplete` | Stewardship | 3 |
| `TeamAccoladeTierComplete` | Corporate, Engineering, Stewardship | 50 |
| `TeamAccoladeComplete` | Corporate, Engineering, Stewardship | 100 |
| `RenownTierIncrease` | Stewardship | 35 |
| `RaceWeekendFinish` | Corporate, Engineering, Stewardship | 5 |
| `DriverContractSigned` | Stewardship | 20 |
| `TitleSponsorLoyaltyIncreased` | Corporate | 10 |
| `SecondarySponsorLoyaltyIncreased` | Corporate | 3 |
| `TitleSponsorGoalComplete` | Corporate | 50 |
| `LeadSponsorContractSigned` | Corporate | 50 |
| `RivalryCompleteWin` | Stewardship | 50 |
| `RivalryCompleteLoss` | Stewardship | 20 |
| `RivalryIntensityUpdated` | Stewardship | 10 |

## Perks

`career.owner_perks.OwnerPerkTree` has three trees: `Stewardship`, `Engineering` and `Commercial`. The first perk of a tree is a row of `career.owner_perks.OwnerPerkTree.OwnerPerkNode`. Every later perk is a row `OwnerPerkNode` inside the perk before it, so perk 1.2.1 is found inside 1.2. The label has the tree in front: `Stewardship_1.2.1`. Every perk costs one training point. The field `activity` names a row of `schedule.activities.activity_free_time`, probably the activity in which the owner learns the perk.

The effect is a row of `career.my_team_rewards.reward_definitions`, named in `rewards`. A perk changes a value of the team by an amount.

### Stewardship

| Perk | `rewards` | Value it changes | Amount |
|---|---|---|---|
| `1` | `FacilityPerk_UpgradeTime_All_OP_Stewardship` | `MyTeam_FacilityPerk_UpgradeTime_All` | 0.9 |
| `1.1` | `Contracts_TalksProgressTick_Additive_OP_Stewardship` | `MyTeam_Contracts_TalksProgressTick_Additive` | 0.25 |
| `1.1.1` | `Contracts_Driver_OfferFailLeverageMult_Mult_OP_Stewardship` | `MyTeam_Contracts_Driver_OfferFailLeverageMult_Mult` | 0.8 |
| `1.1.1.1` | `Contracts_Driver_RiskySuccessChance_OP_Stewardship` | `MyTeam_Contracts_Driver_RiskySuccessChance_Modifier` | 0.1 |
| `1.1.1.1.1` | `DriverContract_ChanceOfSuccess_Counteroffer_Additive_OP_Stewardship` | `MyTeam_Contracts_Driver_CounterOfferSuccessChance_Additive` | 0.1 |
| `1.2` | `RenownReward_OnFacilityUpgradeComplete_OP_Stewardship` | `MyTeam_OnFacilityUpgradeComplete_RewardRenown` | 3 |
| `1.2.1` | `FacilityPerk_CostMult_All_OP_Stewardship` | `MyTeam_FacilityPerk_CostMult_All` | 0.85 |
| `1.2.1.1` | `ActivityReward_OP_Stewardship` | none, names the activity `corporate_OP_fanoutreach_ii` | - |
| `1.3` | `Personnel_WorkforceGainRate_OP_Stewardship` | `MyTeam_PersonnelWorkforce_GainRateMult_OP_Stewardship` | 1.1 |
| `1.3.1` | `Corporate_WorkforceGainRate_OP_Stewardship` | `MyTeam_CorporateWorkforce_GainRateMult_OP_Stewardship` | 1.1 |
| `1.3.1.1` | `Engineering_WorkforceGainRate_OP_Stewardship` | `MyTeam_EngineeringWorkforce_GainRateMult_OP_Stewardship` | 1.1 |
| `1.3.1.1.1` | `Workforce_RecentlyFiredStaffApathyRate_OP_Stewardship` | `MyTeam_Workforce_RecentlyFiredStaffApathyRate` | 1.25 |

### Engineering

| Perk | `rewards` | Value it changes | Amount |
|---|---|---|---|
| `1` | `ResourcePointsPerWeek_OP_Engineering` | `MyTeam_RND_ResourcePointsPerWeek` | 1.1 |
| `1.1` | `ResourcePointsReward_OnResearchDelay_OP_Engineering` | `MyTeam_OnResearchDelayed_RewardResourcePoints` | 20 |
| `1.1.1` | `RND_ResearchTimeScaleAll_Mult_OP_Engineering` | `MyTeam_RND_ResearchTimeScaleAll_Mult` | 0.85 |
| `1.1.1.1` | `CashReward_On_RaceFinish_WhileWiiningRivalry_RewardResourcePoints_OP_Engineering` | `MyTeam_On_RaceFinish_WhileWiiningRivalry_RewardResourcePoints` | 50 |
| `1.1.1.1.1` | `ResourcePointsReward_OnRaceWon_OP_Engineering` | `MyTeam_OnRaceWon_RewardResourcePoints` | 30 |
| `1.1.1.1.2` | `ResourcePointsReward_OnPolePosition_OP_Engineering` | `MyTeam_OnPolePosition_RewardResourcePoints` | 20 |
| `1.2` | `ResourcePointsReward_OnDevelopmentFailed_OP_Engineering` | `MyTeam_OnDevelopmentFailed_RewardResourcePoints` | 20 |
| `1.2.1` | `RND_DevelopmentTimeScaleAll_Mult_OP_Engineering` | `MyTeam_RND_DevelopmentTimeScaleAll_Mult` | 0.85 |
| `1.2.1.1` | `ActivityReward_OP_Engineering` | none, names the activity `owner_OP_teambuilding` | - |
| `1.3` | `MoraleMult_OP_Engineering` | `MyTeam_MoraleMult_All` | 1.05 |
| `1.3.1` | `Leverage_ActionChange_Mult_EngWorkforce_OP_Engineering` | `MyTeam_Leverage_ActionChange_Mult_EngWorkforce` | 1.5 |
| `1.3.1.1` | `ResourePointsReward_OnCareerDay_WhileWorkforceIsAt90_OP_Engineering` | `MyTeam_OnCareerDay_WhileWorkforceIsAt90_RewardResourcPoints` | 5 |

### Commercial

| Perk | `rewards` | Value it changes | Amount |
|---|---|---|---|
| `1` | `CorporateIncome_OP_Commercial` | `MyTeam_CorporateIncome_Mult` | 1.1 |
| `1.1` | `Sponsors_PrimarySponsorLoyaltyMult_AllSources_OP_Commercial` | `MyTeam_PrimarySponsorLoyaltyMult_AllSources` | 1.15 |
| `1.1.1` | `SponsorContract_FailedCounterofferPenalty_Mult_OP_Commercial` | `MyTeam_SponsorContract_FailedCounterofferPenalty_Mult` | 0.5 |
| `1.1.1.1` | `SponsorContract_ChanceOfSuccess_Counteroffer_Additive_OP_Commercial` | `MyTeam_Contracts_SponsorChanceOfSuccess_Counteroffer_Additive` | 0.1 |
| `1.2` | `ResourcePointsPerWeek_OP_Commercial` | `MyTeam_RND_ResourcePointsPerWeek_CostCap` | 1.25 |
| `1.2.1` | `CostCapSpending_Mult_OP_Commercial` | `MyTeam_CostCapSpending_Mult` | 0.9 |
| `1.2.1.1` | `ActivityReward_OP_Commercial` | none, names the activity `owner_OP_financialreviews` | - |
| `1.3` | `RenownReward_OnCareerDay_WhileWorkforceIsAt90_OP_Commercial` | `MyTeam_OnCareerDay_WhileWorkforceIsAt90_RewardRenown` | 1.1 |
| `1.3.1` | `CashReward_On_CareerDay_CorWorkforceCapacityGreaterEqual90_RewardCash_OP_Commercial` | `MyTeam_OnCareerDay_CorWorkforceCapacityGreaterEqual90_RewardCash` | 5000 |
| `1.3.1.1` | `CashReward_OnRaceWonWhileWinningRivalry_OP_Commercial` | `MyTeam_On_RaceWon_WhileWiningRivalry_RewardCash` | 100000 |
| `1.3.1.1.1` | `SponsorLoyaltyReward_OnRaceWon_OP_Commercial` | `MyTeam_OnRaceWon_RewardTitleSponsorLoyalty` | 15 |
| `1.3.1.1.2` | `SponsorLoyaltyReward_OnPolePositionAny_OP_Commercial` | `MyTeam_OnPolePositionAny_RewardTitleSponsorLoyalty` | 10 |

## Specialisations

`career.owner_perks.specialisations.OwnerPerkSpecialisation` holds the specialisations, probably for an owner who spends their points in one or two branches. The three numbers would then be the share of the points a branch needs. The amounts are for tiers 1 to 5:

| Row | Stewardship | Engineering | Commercial | Value it changes | Amounts |
|---|---|---|---|---|---|
| `GreatSteward` | 0.6 | 0 | 0 | `MyTeam_Leverage_Action_Base_Increase` | 2 / 4 / 6 / 8 / 10 |
| `GreatEngineer` | 0 | 0.6 | 0 | `MyTeam_Engineering_ResourcePointGenerationMult` | 1.02 / 1.04 / 1.06 / 1.08 / 1.1 |
| `GreatCommerce` | 0 | 0 | 0.6 | `MyTeam_Corporate_WeeklyIncome_Mult` | 1.02 / 1.04 / 1.06 / 1.08 / 1.1 |
| `LeadEngineer` | 0.4 | 0.4 | 0 | `MyTeam_OnCareerDay_RewardResourcePoints` | 1 / 2 / 3 / 4 / 5 |
| `LeadCommerce` | 0.4 | 0 | 0.4 | `MyTeam_OnCareerDay_RewardCash` | 10000 / 20000 / 30000 / 40000 / 50000 |
| `CommerceEngineer` | 0 | 0.4 | 0.4 | `MyTeam_OnCareerDay_RewardTitleSponsorLoyalty` | 0.2 / 0.2 / 0.2 / 0.2 / 0.2 |
| `JackOfAllTrades` | 0 | 0 | 0 | `MyTeam_CashMult_Everything` | 1.01 / 1.02 / 1.03 / 1.04 / 1.05 |

`JackOfAllTrades` needs no share, so it is probably the one for all other owners.

## Background

At the start of a My Team career the player answers four questions. `career.my_team_background.questions.BackgroundQuestion` holds them. The result of an answer is the field `outcomes` of `career.my_team_background.questions.BackgroundQuestion.BackgroundAnswer`:

| Question | Outcomes of the answers |
|---|---|
| `ProfessionalBackground` | `ProfessionalManager`, `ProfessionalEngineer`, `ProfessionalAccountant` |
| `FacilityInvestment` | `BasicFacility`, `AdvancedFacility`, `StateOfTheArtFacility` |
| `VehicleDevelopment` | `NoDevelopment`, `KeyDevelopment`, `CrucialDevelopment` |
| `CashReserves` | `NoInitialCash`, `SomeInitialCash`, `SignificantInitialCash` |

The teams Konnersport and Zenith have their own set of the same questions. The outcome of the first question names a tree of the perks, in `career.owner_perks.background_outcomes.OwnerPerkBackgroundOutcome`:

| Outcome | Tree | `training_points` |
|---|---|---|
| `ProfessionalManager` | `Stewardship` | 0 |
| `ProfessionalEngineer` | `Engineering` | 0 |
| `ProfessionalAccountant` | `Commercial` | 0 |
| `ProfessionalAllTrades` | - | 3 |

The answers on the facilities and the cash lead to `career.my_team_facilities.background_outcomes`.

## Rewards

`career.my_team_rewards.reward_definitions` has 755 rewards. Perks, sponsors, renown and free time activities all name them by label, so a change here counts in every place that uses the reward:

| Table | Rows |
|---|---|
| `MyTeamModReward` | 336 |
| `MyTeamActivityReward` | 88 |
| `MyTeamSponsorUnlockReward` | 88 |
| `MyTeamModOneShotReward` | 80 |
| `MyTeamMoraleReward` | 40 |
| `MyTeamResourcePointsReward` | 21 |
| `MyTeamRndDiscountReward` | 20 |
| `MyTeamCashReward` | 18 |
| `MyTeamDriverFocusReward` | 18 |
| `MyTeamLeverageReward` | 18 |
| `MyTeamOxpReward` | 9 |
| `MyTeamPrimarySponsorLoyaltyReward` | 6 |
| `MyTeamRenownReward` | 6 |
| `MyTeamTimedGoalSelectReward` | 6 |
| `MyTeamSponsorDiscoveryDepartmentEventReward` | 1 |

By the names, `MyTeamModReward` changes a value for as long as the reward counts, and `MyTeamModOneShotReward` gives its amount each time something happens, such as a race win.

## Example

More experience for a race weekend, and a higher level cap:

```json
{
  "ops": [
    { "op": "set", "select": "career.owner_perks.providers.OwnerXPProvider[_metadata_=RaceWeekendFinish]",
      "field": "xp", "value": "10" },
    { "op": "set", "select": "career.owner_perks.level_and_xp",
      "field": "level_cap", "value": "30" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career money tables](/reference/gamedb/career-money-tables) for renown, sponsors and the money at the start.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
