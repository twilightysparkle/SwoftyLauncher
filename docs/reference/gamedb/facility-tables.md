# Facility tables

These tables hold the buildings of a career team: what they cost, how long they take and what they give. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The game has two sets. `career.my_team_facilities` belongs to My Team as it is in this game. `facilities.facilities` holds three-level facilities. The rows of `facilities.facilities.Facilities` are labelled `base`, `2021` and `2022`, which suggests that the set is left over from earlier games. Whether a career still reads it isn't known, so change the first set first.

## My Team facilities

`career.my_team_facilities.Facility` has three rows:

| Field | `Engineering` | `Personnel` | `Corporate` |
|---|---|---|---|
| `base_workforce_capacity` | 160 | 110 | 60 |
| `minimum_workforce` | 150 | 100 | 50 |
| `max_firing_threshold` | 70 | 35 | 35 |
| `workforce_per_phase` | 0, 215, 405, 600 | 0, 145, 270, 400 | 0, 70, 135, 200 |
| `workforce_group_thresholds` | 0, 180, 280, 400, 490, 580, 640, 690, 740 | 0, 125, 190, 230, 290, 350, 410, 440, 470, 500 | 0, 80, 100, 120, 140, 160, 180, 210, 230, 250 |

`cost_conversion` is a curve, probably from a number of staff to money. The curve is written as `@v2@minx:…,maxx:…,miny:…,maxy:…` with the points behind it, as fractions of `maxx` and `maxy`:

| Facility | Staff (`maxx`) | Money (`maxy`) | Last point |
|---|---|---|---|
| `Engineering` | 1050 | 2,000,000 | 1,375,000 |
| `Personnel` | 700 | 1,000,000 | 917,500 |
| `Corporate` | 350 | 500,000 | 457,500 |

The fields of `career.my_team_facilities.Facility` that end in `_attribute` name rows of the My Team attributes, such as `MyTeam_FacilityPerk_CostMult_Engineering`. Only `running_cost_mult_attribute` of `Corporate` names another one, `SetupDataTokenBonus`. They probably connect a facility to the perks that change it.

## Start of a My Team career

The choice at the start of a career sets how developed the facilities are. `career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcome` holds three levels. The numbers are engineering, personnel and corporate:

| Row | `num_upgrades` | `phase` | `starting_workforce` | `workforce_capacity` |
|---|---|---|---|---|
| `BasicFacilitiesOutcome` | 0 / 0 / 0 | 1 / 1 / 1 | 160 / 110 / 60 | 160 / 110 / 60 |
| `AdvancedFacilitiesOutcome` | 9 / 4 / 4 | 2 / 2 / 2 | 234 / 148 / 80 | 234 / 148 / 80 |
| `StateOfArtFacilitiesOutcome` | 17 / 8 / 8 | 2 / 2 / 2 | 300 / 182 / 94 | 300 / 182 / 94 |

The numbers are in `career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcome.PerFacilityOutcomeUIData`. By that name they may only be what the screen shows.

The choice for the money has a multiplier on the corporate income, in `career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcomeCorporateIncome`:

| Row | `corporate_income_multiplier` |
|---|---|
| `NoInitialCash` | 1 |
| `SomeInitialCash` | 1.25 |
| `SignificantInitialCash` | 1.5 |

## Three-level facilities

`facilities.facilities.Facilities.Facility.groups.Group.areas.Area` holds the steps of the second set. `chassis`, `maintenance`, `marketing`, `engine` and `aero` are in the row `base` of `facilities.facilities.Facilities`, `personnel` is in the rows `2021` and `2022`, and only `2022` has the pit equipment. The label of an area is the name in the table plus `_spec_1`, `_spec_2` or `_spec_3` for its level. The four resource point areas also have a free `_spec_0`. The field `purchase_cost` is the price, and `install_duration` is 5, 10 and 15 for levels 1, 2 and 3 of every area:

| Facility | Area | Level 1 | Level 2 | Level 3 |
|---|---|---|---|---|
| `chassis` | `chassis_factory_fabrication` | 2,500,000 | 5,250,000 | 10,000,000 |
| `chassis` | `chassis_factory_build_time` | 1,000,000 | 4,000,000 | 11,000,000 |
| `chassis` | `chassis_factory_quality_control` | 1,200,000 | 4,500,000 | 12,000,000 |
| `chassis` | `chassis_factory_resource_points_generation` | 2,800,000 | 6,750,000 | 14,000,000 |
| `maintenance` | `durability_factory_fabrication` | 2,000,000 | 4,250,000 | 8,000,000 |
| `maintenance` | `durability_factory_build_time` | 800,000 | 3,250,000 | 9,000,000 |
| `maintenance` | `durability_factory_quality_control` | 1,000,000 | 3,500,000 | 9,500,000 |
| `maintenance` | `durability_factory_resource_points_generation` | 2,800,000 | 6,750,000 | 14,000,000 |
| `marketing` | `marketing_sponsor_relations` | 3,300,000 | 11,000,000 | 25,000,000 |
| `marketing` | `marketing_activities_management` | 1,000,000 | 4,000,000 | 12,500,000 |
| `engine` | `powertrain_factory_fabrication` | 2,500,000 | 5,250,000 | 10,000,000 |
| `engine` | `powertrain_factory_build_time` | 1,000,000 | 4,000,000 | 11,000,000 |
| `engine` | `powertrain_factory_quality_control` | 1,200,000 | 4,500,000 | 12,000,000 |
| `engine` | `powertrain_factory_resource_points_generationl` | 2,800,000 | 6,750,000 | 14,000,000 |
| `aero` | `wind_tunnel_fabrication` | 2,500,000 | 5,250,000 | 10,000,000 |
| `aero` | `wind_tunnel_build_time` | 1,000,000 | 4,000,000 | 11,000,000 |
| `aero` | `wind_tunnel_quality_control` | 1,200,000 | 4,500,000 | 12,000,000 |
| `aero` | `wind_tunnel_resource_points_generation` | 2,800,000 | 6,750,000 | 14,000,000 |
| `personnel` | `personnel_development_simulator` | 1,000,000 | 4,500,000 | 11,000,000 |
| `personnel` | `personnel_development_fitness_center` | 750,000 | 2,750,000 | 6,500,000 |
| `personnel` | `personnel_development_analysis_suite` | 600,000 | 2,000,000 | 5,500,000 |
| `personnel` | `personnel_development_pit_equipment` | 800,000 | 2,500,000 | 5,500,000 |

What an area gives is in `facilities.facilities.Facilities.Facility.groups.Group.areas.Area.outcomes`, a list of effect labels. Some of them are rows of the tables in `facilities.facilities.Facilities.outcomes`:

| Table | Effect |
|---|---|
| `SimultaneousDevelopments` | Upgrades at the same time in a department: 1, 2, and -1 for the large step |
| `ResourcePointsGeneration` | Resource points per week: 25 as the base, 50 for each step |
| `DriverStatisticAdjustment` | Percent on a driver statistic: 3, 3, 4 for the three steps |
| `UnlockRushMechanic` | Rushed upgrades in a department |
| `UnlockDualDevelopmentMechanic` | Double developments in a department, but no area names these rows |
| `UnlockSecretUpgrades` | Hidden upgrades of a department |

`facilities.facilities.Facilities.Facility.running_costs.RunningCost` holds the running costs per level:

| Facility | Level 0 | Level 1 | Level 2 | Level 3 |
|---|---|---|---|---|
| `chassis`, `engine`, `aero` | 13,000 | 28,000 | 57,500 | 125,000 |
| `maintenance` | 10,000 | 25,000 | 55,000 | 110,000 |
| `marketing`, `personnel` | 0 | 13,000 | 28,000 | 57,500 |

The facility `maintenance` is the durability department. `powertrain_factory_resource_points_generationl` is spelled like that in the game for levels 1 to 3.

## Example

Room for more engineers from the start, and more corporate income for the middle choice:

```json
{
  "ops": [
    { "op": "set", "select": "career.my_team_facilities.Facility[_metadata_=Engineering]",
      "field": "base_workforce_capacity", "value": "200" },
    { "op": "set", "select": "career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcomeCorporateIncome[_metadata_=SomeInitialCash]",
      "field": "corporate_income_multiplier", "value": "1.4" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career money tables](/reference/gamedb/career-money-tables) for the money at the start, the budgets and the sponsors.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
