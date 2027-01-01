# Specialist tables

The specialists are the six experts of the career. The player works for them during a race weekend, and a better relationship makes upgrades cheaper, faster or safer. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## What a specialist gives

`specialist_manager.specialists.specialist` has one row per specialist. The four numbers are for relationship levels 0 to 3, in percent:

| Specialist | Upgrade price | Upgrade time | Failure chance | Practice programmes |
|---|---|---|---|---|
| `ManufacturingExpert` | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 0 / -10 / -20 / -30 | 0 / 0 / 0 / 0 |
| `PowerUnitConsultant` | 0 / 0 / -15 / -30 | 0 / -15 / -15 / -30 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |
| `StrategyAnalyst` | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 0 / 30 / 60 / 100 |
| `WindTunnelEngineer` | 0 / 0 / -15 / -30 | 0 / -15 / -15 / -30 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |
| `MaterialFabricationPlanner` | 0 / 0 / -15 / -30 | 0 / -15 / -15 / -30 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |
| `QualityAssuranceTester` | 0 / 0 / -15 / -30 | 0 / -15 / -15 / -30 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |

The columns are these fields:

| Column | Field |
|---|---|
| Upgrade price | `specialist_manager.specialists.specialist.relationship.specialist_perk.upgradePercentageDiscount` |
| Upgrade time | `specialist_manager.specialists.specialist.relationship.specialist_perk.upgradeTimeDecrease` |
| Failure chance | `specialist_manager.specialists.specialist.relationship.specialist_perk.failureChanceDecrease` |
| Practice programmes | `specialist_manager.specialists.specialist.relationship.specialist_perk.practiceProgrammePercentageIncrease` |

## Relationship

A level needs experience. All six specialists have the same values:

| Field | Value |
|---|---|
| `specialist_manager.specialists.specialist.relationship.levelStart` | 0 |
| `specialist_manager.specialists.specialist.relationship.levelMin` | 0 |
| `specialist_manager.specialists.specialist.relationship.levelMax` | 3 |
| `specialist_manager.specialists.specialist.relationship.levelThresholds` | 1500, 1500, 1500, 1500 |

`specialist_manager.dataGroup.settings.rewards_and_punishment.levelScaling` holds what an objective is worth at each level. The values are the same for 2025 and 2026. A number in brackets says how often the value comes in the list:

| Level | `CompletionExperienceSeasonScalar` | `FailureExperienceSeasonScalar` |
|---|---|---|
| 0 | 400 (11x), 300 (6x), 200 (8x) | -80 (11x), -60 (6x), -40 (8x) |
| 1 | 400 (11x), 300 (6x), 200 (8x) | -120 (11x), -90 (6x), -60 (8x) |
| 2 | 400 (11x), 300 (6x), 200 (8x) | -160 (11x), -120 (6x), -80 (8x) |
| 3 | 400 (11x), 300 (6x), 200 (8x) | -200 (11x), -150 (6x), -75 (8x) |

Each field is a list of 25 numbers, probably one per race weekend. An objective would then be worth less towards the end of a season.

A specialist counts these objectives on the track, in `specialist_manager.specialists.specialist`:

| Specialist | `dynamic_objectives_counting_towards_progress` |
|---|---|
| `ManufacturingExpert` | `17_avoid_tyre_temperature_objective`, `18_avoid_engine_temperature_objective` |
| `PowerUnitConsultant` | `07_increase_fuel_usage_objective`, `08_use_ers_overtake_objective`, `09_drain_battery_objective` |
| `StrategyAnalyst` | `04_achieve_position_objective`, `05_maintain_tyre_wear_objective`, `06_ensure_fuel_load_objective`, `19_let_teammate_pass_objective` |
| `WindTunnelEngineer` | `01_achieve_lap_time_objective`, `02_average_lap_time_objective`, `03_overtake_driver_objective`, `03a_overtake_rival_objective` |
| `MaterialFabricationPlanner` | `11_avoid_going_offtrack_objective`, `12_spend_less_time_offtrack_objective` |
| `QualityAssuranceTester` | `10_charge_battery_objective`, `13_avoid_car_collisions_objective`, `14_avoid_frontwing_damage` |

How many objectives a race brings is in [Objective and accolade tables](/reference/gamedb/objective-tables).

## When a specialist is there

`specialist_manager.dataGroup.settings.cadences.cadence` has five plans per season set. A plan holds one list per specialist in `specialist_manager.dataGroup.settings.cadences.cadence.schedule.weekendsAvailable`, with a 1 for each race weekend on which they are there. The first plan of 2025:

| Specialist | Weekends |
|---|---|
| `Manufacturing Expert` | 0 0 1 1 0 0 1 1 1 1 1 1 1 1 0 0 1 1 1 0 1 0 1 0 0 |
| `Power Unit Consultant` | 1 1 0 0 1 1 1 1 0 0 1 1 1 0 1 1 1 1 0 1 0 1 1 0 0 |
| `Strategy Analyst` | 1 1 1 1 0 1 1 0 1 1 1 1 0 1 0 0 1 0 1 1 0 0 1 0 0 |
| `Wind Tunnel Engineer` | 0 0 1 1 1 1 0 1 1 1 0 0 1 1 1 1 0 0 1 1 1 1 0 0 0 |
| `Material Fabrication Planner` | 1 1 0 0 1 1 0 0 1 1 0 0 1 1 1 1 1 1 1 0 1 1 0 0 0 |
| `Quality Assurance Manager` | 1 1 1 1 1 0 1 1 0 0 1 1 0 0 1 1 0 1 0 1 1 1 1 0 0 |

## Success of the AI drivers

`specialist_manager.dataGroup.AI_drivers.specialistAI` holds a `success_rate` per driver, by its name the chance in percent that the driver completes an objective:

| `success_rate` | 2025 | 2026 |
|---|---|---|
| 85 | Lando Norris, Charles Leclerc, Max Verstappen | Lando Norris, Charles Leclerc, Max Verstappen |
| 80 | George Russell, Fernando Alonso | George Russell, Fernando Alonso |
| 75 | Oscar Piastri, Lewis Hamilton, Pierre Gasly, Alex Albon, Carlos Sainz, Yuki Tsunoda, Nico Hulkenberg, Aiden Jackson, Callie Mayer | Oscar Piastri, Lewis Hamilton, Pierre Gasly, Alex Albon, Carlos Sainz, Yuki Tsunoda, Nico Hulkenberg, Aiden Jackson, Callie Mayer |
| 70 | Liam Lawson, Kimi Antonelli, Esteban Ocon, Oliver Bearman, Zenith First, Zenith Second | Liam Lawson, Kimi Antonelli, Esteban Ocon, Oliver Bearman, Zenith First, Zenith Second, Valtteri Bottas |
| 65 | Gabriel Bortoleto | Gabriel Bortoleto, Sergio Perez |
| 60 | Lance Stroll, Jack Doohan, Isaac Hadjar | Lance Stroll, Jack Doohan, Isaac Hadjar |

## Example

A cheaper upgrade from the Wind Tunnel Engineer already at level 1:

```json
{
  "ops": [
    { "op": "set", "select": "specialist_manager.specialists.specialist[_metadata_=WindTunnelEngineer]",
      "field": "relationship.specialist_perk.upgradePercentageDiscount", "value": "0,-10,-20,-30" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Objective and accolade tables](/reference/gamedb/objective-tables) for the number of objectives in a race.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
