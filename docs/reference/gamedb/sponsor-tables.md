# Sponsor loyalty tables

These tables hold how a sponsor of a My Team career gets more loyal, how many decals fit on each part of the car, and what a decal pays. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

How to add a brand is in [Adding a sponsor](/reference/data/sponsors), and the money of the goals in [Career money tables](/reference/gamedb/career-money-tables).

The tables are in `career.my_team_sponsors`. `career.my_team_sponsors.MyTeamSponsorsDataGroup` has one row for 2025 (`f1_career_2025`) and one for 2026 (`f1_career_2026`). The values below are the same in both, unless the text says otherwise.

## Places for decals

`career.my_team_sponsors.MyTeamSponsorsDataGroup.slot_unlocks.MyTeamSponsorsProjectionAreaSlotUnlocks` says how many decals fit on a part of the car. The ten numbers are ten levels, probably those of the team, from the first to the last:

| Row | `slots_per_level` |
|---|---|
| `left_side` | 2,4,5,6,7,8,9,10,10,10 |
| `right_side` | 2,4,5,6,7,8,9,10,10,10 |
| `left_nose` | 1,2,3,3,3,4,4,4,4,4 |
| `right_nose` | 1,2,3,3,3,4,4,4,4,4 |
| `top_nose` | 1,2,3,4,4,4,5,6,6,6 |
| `front_wing` | 2,2,4,4,4,4,5,5,6,6 |
| `front_wing_left_side` | 1,1,1,2,2,2,2,2,3,3 |
| `front_wing_right_side` | 1,1,1,2,2,2,2,2,3,3 |
| `rear_wing_top` | 1,2,2,4,5,5,6,6,6,6 |
| `rear_wing_underneath` | 0,1,1,2,3,3,3,3,3,4 |
| `rear_wing_left_side` | 1,1,1,1,3,3,3,3,3,4 |
| `rear_wing_right_side` | 1,1,1,1,3,3,3,3,3,4 |
| `halo_inside` | 0,1,1,2,3,3,3,3,3,4 |
| `halo_left_side` | 0,0,1,2,2,2,2,3,3,4 |
| `halo_right_side` | 0,0,1,2,2,2,2,3,3,4 |
| `halo_top` | 1,2,2,2,5,5,5,5,6,6 |
| `left_mirror` | 1,1,1,1,1,2,2,2,2,2 |
| `right_mirror` | 1,1,1,1,1,2,2,2,2,2 |

## Income per decal

`career.my_team_sponsors.weekly_income_per_decal_thresholds.MyTeamSponsorsWeeklyIncomePerDecalThreshold` pays less for each further decal:

| Decals | `income` per week |
|---|---|
| `1-20` | 25000 |
| `21-40` | 15000 |
| `41-70` | 10000 |
| `71-90` | 5000 |

The last row ends at 90 (`num_decals`). What a decal after that pays hasn't been looked at.

## Title sponsors

The rows are in `career.my_team_sponsors.MyTeamSponsorsDataGroup.my_team_sponsors.title_sponsor`:

| Row | `tier` | `core_belief` | `signing_bonus` | `lump_sum` |
|---|---|---|---|---|
| `xformig` | 0 | Performance | 8050000 | 450000 |
| `seren` | 0 | Engagement | 7950000 | 465000 |
| `xenon` | 0 | Innovation | 8070000 | 420000 |
| `rgb` | 1 | Innovation | 8085000 | 520000 |
| `duotone` | 1 | Innovation | 8089000 | 515000 |
| `quest` | 1 | Performance | 8082000 | 550000 |
| `moon` | 2 | Engagement | 7740000 | 620000 |
| `psd` | 2 | Engagement | 7800000 | 600000 |
| `xxy` | 2 | Performance | 7850000 | 680000 |
| `atlantic` | 3 | Engagement | 7700000 | 787000 |
| `pacifico` | 3 | Engagement | 7650000 | 790000 |
| `kompass` | 3 | Innovation | 7720000 | 787500 |
| `monnaie_paris` | 4 | Performance | 7095000 | 960000 |
| `dsboptics` | 4 | Innovation | 7105000 | 955000 |
| `butler_global` | 3 | Performance | 7550000 | 789000 |

`core_belief` says what matters to the sponsor. `sponsor_goals`, `sponsor_easier_goals` and `sponsor_harder_goals` name its season goals.

## Loyalty levels

A title sponsor has ten levels, in `career.my_team_sponsors.MyTeamSponsorsDataGroup.my_team_sponsors.title_sponsor.sponsor_loyalty_track.sponsor_loyalty_level`. `required_xp` is the loyalty it takes to reach one:

| `tier` | Sponsors | Level 1 | Level 2 | Level 3 | Level 4 | Level 5 | Level 6 | Level 7 | Level 8 | Level 9 | Level 10 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | 3 | 0 | 225 | 540 | 945 | 1395 | 1890 | 2430 | 3015 | 3645 | 4320 |
| 1 | 3 | 0 | 263 | 631 | 1104 | 1629 | 2207 | 2837 | 3520 | 4255 | 5043 |
| 2 | 3 | 0 | 356 | 855 | 1496 | 2209 | 2993 | 3848 | 4774 | 5772 | 6841 |
| 3 | 4 | 0 | 431 | 1035 | 1811 | 2674 | 3623 | 4658 | 5779 | 6987 | 8281 |
| 4 | 2 | 0 | 544 | 1305 | 2284 | 3372 | 4568 | 5873 | 7287 | 8810 | 10441 |

A level can bring a `decal`, a `livery` or `rewards`. The `livery` is at level 6, for every title sponsor except `butler_global`, and its label differs between 2025 and 2026. The other two for `xformig`, as an example:

| Level | `required_xp` | `decal` | `rewards` |
|---|---|---|---|
| 1 | 0 | `xformig_p` | - |
| 2 | 225 | - | `OXPReward_SponsorLoyalty_Small` |
| 3 | 540 | - | `ActivityReward_Per_StaffTraining` |
| 4 | 945 | - | `OXPReward_SponsorLoyalty_Small` |
| 5 | 1395 | `xformig_s1` | - |
| 6 | 1890 | - | - |
| 7 | 2430 | `xformig_s2` | - |
| 8 | 3015 | `xformig_s3` | - |
| 9 | 3645 | - | `Sponsors_PrimarySponsor_WeeklyIncome_Mult_Corporate_1_05` |
| 10 | 4320 | `xformig_s4` | `LargeCashReward` |

68 of the 72 secondary sponsors have the same five levels: 0, 356, 1995, 3633, 5556. They only unlock decals.

## What changes the loyalty and the income

The rows of `career.my_team_sponsors.loyalty_attributes.MyTeamSponsorsLoyaltyAttribute` and `career.my_team_sponsors.income_attributes.MyTeamSponsorsIncomeAttribute` name an [attribute](/reference/gamedb/schema) of My Team that multiplies the loyalty or the income:

| Row | `attribute` |
|---|---|
| `CompletedRaceWeekPrimary` | `MyTeam_PrimarySponsorLoyaltyMult_CompleteRaceWeekend` |
| `CompletedRaceWeekendSecondary` | `MyTeam_SecondarySponsorLoyaltyMult_CompleteRaceWeekend` |
| `SeasonalGoal` | `MyTeam_PrimarySponsorLoyaltyMult_SeasonalGoal` |
| `FacilityRequest` | `MyTeam_PrimarySponsorLoyaltyMult_FacilityRequest` |
| `DepartmentEventOutcome` | `MyTeam_PrimarySponsorLoyaltyMult_DepartmentEventOutcome` |
| `ActivityOutcome` | `MyTeam_PrimarySponsorLoyaltyMult_ActivityOutcome` |
| `WeeklyIncomePrimary` | `MyTeam_PrimarySponsor_WeeklyIncome_Mult` |
| `WeeklyIncomeSecondary` | `MyTeam_SecondarySponsor_WeeklyIncome_Mult` |
| `GoalIncomePrimary` | `MyTeam_PrimarySponsor_SeasonalGoalIncome_Mult` |

## Sponsors of the other teams

`career.my_team_sponsors.MyTeamSponsorsDataGroup.team_primary_sponsors.team_primary_sponsor` gives every team its main sponsor in the career. `career.my_team_sponsors.MyTeamSponsorsDataGroup.initial_secondary_sponsors` holds the 7 secondary sponsors a new My Team starts with in 2025: `avolo`, `venus`, `euterpe`, `af`, `slingshot_fuel`, `monomic`, `octonic`. In 2026 `azimuth` replaces `avolo`.

## Example

More money for the first 20 decals, and room for four decals on the nose from the start:

```json
{
  "ops": [
    { "op": "set", "select": "career.my_team_sponsors.weekly_income_per_decal_thresholds.MyTeamSponsorsWeeklyIncomePerDecalThreshold[_metadata_=1-20]",
      "field": "income", "value": "40000" },
    { "op": "set", "select": "career.my_team_sponsors.MyTeamSponsorsDataGroup[_metadata_=f1_career_2026].slot_unlocks.MyTeamSponsorsProjectionAreaSlotUnlocks[_metadata_=top_nose]",
      "field": "slots_per_level", "value": "4,4,4,4,4,4,5,6,6,6" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Sponsors](/std/systems/sponsors) for the brands of an addon.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
