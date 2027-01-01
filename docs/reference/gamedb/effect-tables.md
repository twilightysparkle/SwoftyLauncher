# Attribute and effect tables

The game keeps many numbers of a career as attributes: the staff of a department, the resource points of a week, the renown. These tables hold the attributes, and what changes them. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A `mod` here is the game's own word for a bonus. It has nothing to do with an addon.

## How it fits together

1. An **attribute** is a number, with a start value and limits.
2. An **effect** changes an attribute.
3. A **trigger** is something that happens, such as a race win.
4. A **mod** starts its effects. 60 of the 222 mods of My Team name a trigger for it, the others have none.

One chain of My Team, as an example:

| Table | Row | What it says |
|---|---|---|
| `mods.Mods[_metadata_=MyTeam].action_triggers.ActionTrigger` | `OnCareerDay` | What happens |
| `mods.Mods[_metadata_=MyTeam].mod_definitions.ModDefinitionOneShot` | `MyTeam_EngineeringWorkforce_DailyIncrease` | `trigger` is `OnCareerDay`, `effects` is `MyTeam_EngineeringWorkforce_DailyIncrease` |
| `attributes.Attributes[_metadata_=MyTeam].effect_definitions.EffectDefinition` | `MyTeam_EngineeringWorkforce_DailyIncrease` | `attribute` is `MyTeam_EngineeringWorkforce_Fractional`, `effect_type` is `additive` |

## The sets

| Set | Attributes | Effects | Triggers | Mods |
|---|---|---|---|---|
| `StoryMode` | 4 | 0 | 0 | 0 |
| `DriverCareer` | 6 | 0 | 10 | 10 |
| `MyTeam` | 180 | 222 | 41 | 222 |

A set counts for one part of the game. The table has only the sets of the story mode and the careers.

## Attributes

`attributes.Attributes.attribute_definitions.AttributeDefinition` has these fields:

| Field | What it says |
|---|---|
| `default_value` | The value at the start |
| `min_value`, `max_value` | The limits |
| `use_clamp_min`, `use_clamp_max` | Whether a limit counts |
| `upgrade_type` | The upgrade type it belongs to. Empty in all the sets above |
| `statId` | Its number in the save. Never change it |

All 180 attributes of My Team:

| Attribute | `default_value` | `min_value` | `max_value` |
|---|---|---|---|
| `MyTeamDriverWorth` | 0 | 0 | 100 |
| `MyTeamDriverRating` | 0 | 0 | 100 |
| `MyTeamDriverForm` | 0 | -100 | 100 |
| `MyTeamTeamRenown` | 0 | -100000 | 100000 |
| `MyTeam_EngineeringWorkforce_Fractional` | 20 | 0 | 500 |
| `MyTeam_EngineeringWorkforce_Effective` | 0 | 0 | 1000 |
| `MyTeam_EngineeringWorkforce_GainRate` | 0.25 | 0 | 10 |
| `MyTeam_PersonnelWorkforce_Fractional` | 10 | 0 | 500 |
| `MyTeam_PersonnelWorkforce_Effective` | 0 | 0 | 1000 |
| `MyTeam_PersonnelWorkforce_GainRate` | 0.25 | 0 | 10 |
| `MyTeam_CorporateWorkforce_Fractional` | 10 | -100000 | 100000 |
| `MyTeam_CorporateWorkforce_Effective` | 0 | 0 | 1000 |
| `MyTeam_CorporateWorkforce_GainRate` | 0.25 | 0 | 10 |
| `MyTeam_RND_ResearchTimeReduction` | 1.17 | 0.1 | 2 |
| `MyTeam_RND_DevelopmentTimeReduction` | 1.18 | 0.1 | 2 |
| `MyTeam_RND_ResourcePointsPerWeekFromWorkforce` | -100 | -100 | 1500 |
| `MyTeam_RND_ResourcePointsPerWeek` | 0 | 0 | 3000 |
| `MyTeam_Facilities_CostReduction` | 1.08 | 0.1 | 2 |
| `MyTeam_Facilities_UpgradeTimeReduction` | 1.17 | 0.1 | 2 |
| `MyTeam_Contracts_CostReduction` | 1.08 | 0.1 | 2 |
| `MyTeam_Sponsors_LoyaltyGainRate` | 0.67 | 0.1 | 5 |
| `MyTeam_CorporateIncomeFromWorkforce` | 933333.3 | 0 | 1E+07 |
| `MyTeam_CorporateIncome` | 0 | 0 | 3000000 |
| `MyTeam_SimultaneousUpgrades_Increase` | 0 | 0 | 5 |
| `MyTeam_RearchDelay_Chance_Change` | 0 | -100 | 100 |
| `MyTeam_DevelopmentCost_Change` | 0 | -100 | 100 |
| `MyTeam_ResearchTime_Change` | 0 | 0 | 500 |
| `MyTeam_AdaptingPartsCost_Change` | 0 | -100 | 100 |
| `MyTeam_SimultaneousDevelopments_Increase` | 0 | 0 | 5 |
| `MyTeam_DevelopmentFailureRate_Change` | 0 | -100 | 100 |
| `MyTeam_RushEnabled` | 0 | 0 | 1 |
| `MyTeam_DevelopTime_Change` | 0 | 0 | 500 |
| `MyTeam_DevelopSpeedPenalty_Decrease` | 0 | 0 | 100 |
| `MyTeam_DuoDevelopmentCost_Decrease` | 0 | 0 | 100 |
| `MyTeam_RushFailureChance_Decrease` | 0 | 0 | 100 |
| `MyTeam_UpgradeResearchCost_Decrease` | 0 | 0 | 100 |
| `MyTeam_UpgradeResearchTime_Decrease` | 0 | 0 | 100 |
| `MyTeam_AdaptPartTime_Decrease` | 0 | 0 | 100 |
| `MyTeam_SecondarySponsorDiscovery_BaseChance` | 0.25 | 0 | 1 |
| `MyTeam_SecondarySponsorDiscovery_CurrentChance` | 0 | 0 | 1 |
| `MyTeam_SecondarySponsorDiscovery_CurrentChanceIncrease` | 0.4 | 0 | 1 |
| `MyTeam_OXPMult_Corporate` | 1 | 0 | 10 |
| `MyTeam_OXPMult_Engineering` | 1 | 0 | 10 |
| `MyTeam_OXPMult_Stewardship` | 1 | 0 | 10 |
| `MyTeam_Cash_Income_Mult` | 1 | 0 | 10 |
| `MyTeam_MoraleMult_Aero` | 1 | 0 | 10 |
| `MyTeam_MoraleMult_Chassis` | 1 | 0 | 10 |
| `MyTeam_MoraleMult_Powertrain` | 1 | 0 | 10 |
| `MyTeam_MoraleMult_Durability` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_CostMult_Engineering` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_CostMult_Personnel` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_CostMult_Corporate` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_UpgradeTimeMult_Engineering` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_UpgradeTimeMult_Personnel` | 1 | 0 | 10 |
| `MyTeam_FacilityPerk_UpgradeTimeMult_Corporate` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_CompleteRaceWeekend` | 1 | 0 | 10 |
| `MyTeam_SecondarySponsorLoyaltyMult_CompleteRaceWeekend` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_SeasonalGoal` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_FacilityRequest` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_DepartmentEventOutcome` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_ActivityOutcome` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsorLoyaltyMult_AllSources` | 1 | 0 | 10 |
| `MyTeam_DriverStat_Experience_Modifier` | 1 | 0 | 5 |
| `MyTeam_DriverStat_Racecraft_Modifier` | 1 | 0 | 5 |
| `MyTeam_DriverStat_Awareness_Modifier` | 1 | 0 | 5 |
| `MyTeam_DriverStat_Pace_Modifier` | 1 | 0 | 10 |
| `MyTeam_DriverStat_Focus_Modifier` | 1 | 0 | 10 |
| `MyTeam_SecondarySponsor_WeeklyIncome_Mult` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsor_WeeklyIncome_Mult` | 1 | 0 | 10 |
| `MyTeam_PrimarySponsor_SeasonalGoalIncome_Mult` | 1 | 0 | 10 |
| `MyTeam_UpgradeTier_Aerodynamics` | 0 | 0 | 10 |
| `MyTeam_UpgradeTier_Chassis` | 0 | 0 | 10 |
| `MyTeam_UpgradeTier_Durability` | 0 | 0 | 10 |
| `MyTeam_UpgradeTier_Powertrain` | 0 | 0 | 10 |
| `MyTeam_PassiveObjectiveReward_Mult` | 1 | 0 | 10 |
| `MyTeam_FacilityUpgradeMult_Phase` | 0 | 0 | 10 |
| `MyTeam_FacilityUpgradeMult_Value` | 1.05 | 0 | 10 |
| `MyTeam_TeamStatRenown_Mult` | 1 | 0 | 5 |
| `MyTeam_CostCapSpending_Mult` | 1 | 0 | 10 |
| `MyTeam_Workforce_RecentStaffFired` | 0 | 0 | 1000 |
| `MyTeam_Workforce_FiredStaffHiringReduction` | 1 | 0.75 | 1 |
| `MyTeam_Workforce_RecentlyFiredStaffApathyRate` | -0.3333333 | -10 | 0 |
| `MyTeam_Leverage_Action_Base` | 0 | -100 | 100 |
| `MyTeam_Leverage_Action_Apathy_Mult` | 1 | 0 | 1 |
| `MyTeam_Leverage_Action_Recovery_Mult` | 1 | 0 | 1 |
| `MyTeam_SponsorContract_FailedCounterofferPenalty_Mult` | 1 | 0 | 1 |
| `MyTeam_Contracts_SponsorSeasonalGoal_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorSigningBonus_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorWeeklyIncome_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorChanceOfSuccess_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorSeasonalGoal_Fallback_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorSigningBonus_Fallback_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_SponsorWeeklyIncome_Fallback_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_DriverChanceOfSuccess_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_GainRateMultiplier_DueToNegativeFunds` | 1 | 0 | 1 |
| `MyTeam_LeverageActionChange_Mult` | 1 | 0 | 10 |
| `MyTeam_Contracts_MaxApproachDrivers` | 2 | 0 | 10 |
| `MyTeam_Contracts_MaxSecretDrivers` | 1 | 0 | 10 |
| `MyTeam_Contracts_SalaryExpectation_Mult` | 1 | 0 | 10 |
| `MyTeam_Contracts_TalksProgressTick` | 0.3 | 0 | 10 |
| `MyTeam_Contracts_Offer_Fail_Leverage_Mult` | 1 | 0 | 10 |
| `PitStopSpeed` | 0 | 0 | 100 |
| `MyTeam_RND_ResearchDelayChanceChangeEngine` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchDelayChanceChangeDurability` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchDelayChanceChangeChassis` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchDelayChanceChangeAero` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentTimeScaleAero` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentSpeedPenaltyForRepairEngine` | 1 | -100 | 100 |
| `MyTeam_RND_DevelopmentSpeedPenaltyForRepairAero` | 1 | -100 | 100 |
| `MyTeam_RND_DevelopmentSpeedPenaltyForRepairChassis` | 1 | -100 | 100 |
| `MyTeam_RND_DevelopmentTimeScaleChassis` | 1 | 0 | 100 |
| `MyTeam_RND_DualDevelopmentCostScaleEngine` | 1 | 0 | 100 |
| `MyTeam_RND_DualDevelopmentCostScaleDurability` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentSpeedPenaltyForRepairDurability` | 1 | -100 | 100 |
| `MyTeam_RND_DevelopmentTimeScaleDurability` | 1 | 0 | 100 |
| `MyTeam_RND_RushAvailableChassis` | 0 | -100 | 100 |
| `MyTeam_RND_RushAvailableAero` | 0 | -100 | 100 |
| `MyTeam_RND_DualDevelopmentCostScaleChassis` | 1 | 0 | 100 |
| `MyTeam_RND_RushAvailableDurability` | 0 | -100 | 100 |
| `MyTeam_RND_RushAvailableEngine` | 0 | -100 | 100 |
| `MyTeam_RND_DevelopmentFailRateAero` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailRateChassis` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailRateDurability` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailRateEngine` | 1 | 0 | 100 |
| `MyTeam_RND_MaxSimultaneousDevelopmentAero` | 0 | -100 | 100 |
| `MyTeam_RND_MaxSimultaneousDevelopmentChassis` | 0 | -100 | 100 |
| `MyTeam_RND_DevelopmentTimeScaleEngine` | 1 | 0 | 100 |
| `MyTeam_RND_DualDevelopmentCostScaleAero` | 1 | 0 | 100 |
| `MyTeam_RND_RushFailRateChassis` | 1 | 0 | 100 |
| `MyTeam_RND_RushFailRateDurability` | 1 | 0 | 100 |
| `MyTeam_RND_MaxSimultaneousResearchEngine` | 0 | -100 | 100 |
| `MyTeam_RND_MaxSimultaneousResearchDurability` | 0 | -100 | 100 |
| `MyTeam_RND_MaxSimultaneousResearchChassis` | 0 | -100 | 100 |
| `MyTeam_RND_MaxSimultaneousResearchAero` | 0 | -100 | 100 |
| `MyTeam_RND_DevelopmentCostScaleEngine` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentCostScaleDurability` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentCostScaleChassis` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentCostScaleAero` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchTimeScaleEngine` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchTimeScaleDurability` | 1 | 0 | 100 |
| `MyTeam_RND_RushFailRateEngine` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchTimeScaleChassis` | 1 | 0 | 100 |
| `MyTeam_RND_AdaptingCostScaleEngine` | 1 | 0 | 500 |
| `MyTeam_RND_AdaptingCostScaleDurability` | 1 | 0 | 500 |
| `MyTeam_RND_AdaptingCostScaleChassis` | 1 | 0 | 500 |
| `MyTeam_RND_AdaptingCostScaleAero` | 1 | 0 | 500 |
| `MyTeam_RND_ResearchCostScaleAero` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchCostScaleChassis` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchCostScaleDurability` | 1 | 0 | 100 |
| `MyTeam_RND_ResearchCostScaleEngine` | 1 | 0 | 100 |
| `MyTeam_RND_RushFailRateAero` | 1 | 0 | 100 |
| `MyTeam_RND_MaxSimultaneousDevelopmentEngine` | 0 | -100 | 100 |
| `MyTeam_RND_ResearchTimeScaleAero` | 1 | 0 | 100 |
| `MyTeam_RND_MaxSimultaneousDevelopmentDurability` | 0 | -100 | 100 |
| `MyTeam_Contracts_Driver_RiskySuccessChance_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_Driver_CounterOfferSuccessChance_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_DriverSigningBonus_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_DriverSalary_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_TeamPerformanceClauseLevel_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_TeamPerformanceClausePenalty_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Contracts_TeamPerformanceClauseActive_Counteroffer_Modifier` | 0 | -1 | 1 |
| `MyTeam_Facility_Engineering_RunningCost_Mult` | 1 | 0 | 10 |
| `MyTeam_Facility_Personnel_RunningCost_Mult` | 1 | 0 | 10 |
| `MyTeam_Facility_Corporate_RunningCost_Mult` | 1 | 0 | 10 |
| `MyTeam_RND_DualDevelopmentUnlockedAero` | 0 | -1 | 1 |
| `MyTeam_RND_DualDevelopmentUnlockedChassis` | 0 | -1 | 1 |
| `MyTeam_RND_DualDevelopmentUnlockedEngine` | 0 | -1 | 1 |
| `MyTeam_RND_DualDevelopmentUnlockedDurability` | 0 | -1 | 1 |
| `MyTeam_RND_ResearchDelayScaleAero` | 1 | 0 | 200 |
| `MyTeam_RND_ResearchDelayScaleChassis` | 1 | 0 | 200 |
| `MyTeam_RND_ResearchDelayScaleEngine` | 1 | 0 | 200 |
| `MyTeam_RND_ResearchDelayScaleDurability` | 1 | 0 | 200 |
| `MyTeam_RND_DevelopmentFailureTimePercentageAero` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailureTimePercentageChassis` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailureTimePercentageEngine` | 1 | 0 | 100 |
| `MyTeam_RND_DevelopmentFailureTimePercentageDurability` | 1 | 0 | 100 |
| `MyTeam_BackgroundCorporateIncomeMultiplier` | 1 | 1 | 100 |
| `MyTeam_Facilities_Engineering_SimultaneousUpgrades` | 1 | 1 | 10 |
| `MyTeam_Facilities_Personnel_SimultaneousUpgrades` | 1 | 1 | 10 |
| `MyTeam_Facilities_Corporate_SimultaneousUpgrades` | 1 | 1 | 10 |

## Effects

`attributes.Attributes.effect_definitions.EffectDefinition` names an `attribute`, an `effect_type` and a `default_value`. An `EffectTimer` inside it has a `duration`, but no effect of My Team has one. The types:

| `effect_type` | Effects | What it does |
|---|---|---|
| `stackablemultiplicative` | 127 | By its name it multiplies, and several of them stack |
| `additive` | 72 | Adds its value |
| `multiplicative` | 15 | Multiplies by its value |
| `message` | 8 | Sends a message |

## Triggers

The triggers of My Team: `OnCareerDay`, `OnRaceWon`, `OnRaceFinish`, `OnRacePodiumAny`, `OnRaceScorePoints`, `OnAccoladeFinished`, `OnAccoladeTierFinished`, `OnResearchCompleted`, `OnResearchDelayed`, `OnDevelopmentCompleted`, `OnDevelopmentFailed`, `OnPolePositionAny`, `On_CostCap_Under50`, `Off_CostCap_Under50`, `On_EngWorkforce_CapacityGreater50`, `Off_EngWorkforce_CapacityGreater50`, `OnDevelopedWithoutFail`, `OnTeamMorale`, `OffTeamMorale`, `On_RaceFinish_WhileWiiningRivalry`, `On_CorWorkforce_CapacityGreaterEqual90`, `OnResearchedWithoutDelay`, `OnPracticeEventCompletedThisWeekend`, `OnFacilityUpgradeComplete`, `On_CareerDay_WhileWiiningRivalry`, `Off_CareerDay_WhileWiiningRivalry`, `On_CareerDay_WhileWorkforceAbove90_Engineering`, `Off_CareerDay_WhileWorkforceBelow90_Engineering`, `On_CareerDay_WhileWorkforceAbove90_Personnel`, `Off_CareerDay_WhileWorkforceBelow90_Personnel`, `On_CareerDay_WhileWorkforceAbove90_Corporate`, `Off_CareerDay_WhileWorkforceBelow90_Corporate`, `OnTitleSponsorLoyaltyUp`, `On_RaceFinish_WhileInContention`, `Off_RaceFinish_WhileInContention`, `OnSecSponsorLoyaltyUp`, `On_CostCap_Higher85`, `Off_CostCap_Higher85`, `On_RaceWon_WhileWiiningRivalry`, `On_Positive_Form`, `Off_Positive_Form`.

The triggers of the driver career: `Common_Practice_Post_Last_Session_Finished`, `F1_Qualifying_Post_Last_Session_Finished`, `F2_Qualifying_Post_Last_Session_Finished`, `Common_Race_Post_Last_Session_Finished`, `Common_Sprint_Race_Post_Last_Session_Finished`, `F1_Race_Post_Last_Session_Finished`, `F1_Sprint_Race_Post_Last_Session_Finished`, `F2_Feature_Race_Post_Last_Session_Finished`, `F2_Sprint_Race_Post_Last_Session_Finished`, `F1_On_Post_Weekend_Finished`.

A trigger can have `conditions` of its own.

## Example

An attribute of My Team with another upper limit:

```json
{
  "ops": [
    { "op": "set", "select": "attributes.Attributes[_metadata_=MyTeam].attribute_definitions.AttributeDefinition[_metadata_=MyTeamDriverWorth]",
      "field": "max_value", "value": "200" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career money tables](/reference/gamedb/career-money-tables) for renown and rewards.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
