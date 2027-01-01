# Upgrade tables

These tables hold the research and development of the career: the upgrade tree of every team, what an upgrade costs and what it does to the car. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a tree of your own use [Career](/std/systems/career).

## Four systems

| System | Used by | Aerodynamics | Chassis | Durability | Engine |
|---|---|---|---|---|---|
| `upgrades.2022` | Driver career, 2025 rules | 24 | 23 | 21 | 16 |
| `upgrades.2026` | Driver career, 2026 rules | 25 | 23 | 18 | 17 |
| `upgrades.myteam_2025` | My Team, 2025 rules | 24 | 23 | 21 | 16 |
| `upgrades.myteam_om_xm` | My Team, 2026 rules | 25 | 23 | 18 | 17 |

A career names its system in `championships.Championship.ComUpgrades.upgrades_path`. A driver career takes it from a row of `championships.shared_components.SharedComponents`.

The numbers are the upgrades per department in the tree of one team. The tree `user_defined` of `upgrades.2022` and `upgrades.myteam_2025` has 17 engine upgrades instead of 16. Each system holds one tree per team, such as `upgrades.2022.trees.mclaren`, with one table of upgrades per department, such as `upgrades.2022.trees.mclaren.engine.upgrade`. `upgrades.2022.trees.mclaren.teams_linked_to` names the teams that use this tree, by season.

## Cost and time

In the trees of the teams the price of an upgrade depends on its size only. It is the same in all systems, teams and departments. These are fields of `upgrades.2022.trees.mclaren.engine.upgrade` and of every other table of upgrades in the trees:

| `upgrade_size` | `cost` | `cost_to_develop` | `fitting_times.num_days_to_research` | `fitting_times.num_days_to_develop` |
|---|---|---|---|---|
| `Minor` | 500 | 1000 | 20 | 25 |
| `Major` | 1000 | 1000 | 30 | 25 |
| `Ultimate` | 1500 | 1000 | 40 | 25 |

`cost` is in resource points and `cost_to_develop` probably in money.

More fields of `upgrades.2022.trees.mclaren.engine.upgrade`:

| Field | Value |
|---|---|
| `upgrade_type` | What it improves, see below |
| `weighting` | Its share of the full effect, next to the other upgrades of the same type |
| `links` | The upgrades that follow it in the tree |
| `grid_coordinates.x`, `grid_coordinates.y` | Its place on the screen |
| `unlock_at_facility_level` | The facility level it needs |

## Effect on the car

`upgrades.2022.trees.mclaren.upgrade_type_metadata.upgrade_type_metadata` holds one row per upgrade type, and every other tree has the same table. `affect_on_vehicle` is the full effect, once every upgrade of the type is on the car. The rating goes from `performance_rating_base` to `performance_rating_fully_upgraded`, here for McLaren:

| `upgrade_type` | `affect_on_vehicle` | Rating 2025 | Rating 2026 |
|---|---|---|---|
| `drs` | -10 % | 33 to 49 | 36 to 62 |
| `Engine Power` | 120 (power) | 110 to 230 | 112 to 209 |
| `Chassis Weight Reduction` | -24 (weight) | 60 to 86 | 35 to 87 |
| `Chassis Weight Redistribution` | 100 % | 27 to 72 | 23 to 87 |
| `Drag` | -12 % | 57.9 to 105.5 | 42.2 to 89.8 |
| `ers` | 30 (power) | 30 to 70 | 30 to 80 |
| `Front Downforce` | 13 % | 42.3 to 112.8 | 47.4 to 84 |
| `Rear Downforce` | 13 % | 57 to 147 | 49.9 to 86.4 |
| `Tyre Wear` | -20 % | 28 to 72.1 | 17 to 58.8 |
| `Fuel Consumption` | -15 % | 30 to 60 | 30 to 60 |
| `Brakes` | 50 % | 10 to 45 | 10 to 45 |

The durability types have 90 % each, and 67 % in the tree `user_defined`. `Upgrade All Durability` has 33 % in `mclaren` and `user_defined`.

Some effects differ between the teams. For 2025 and 2026 they are:

| Tree | Engine power | Weight | Drag (%) | Front downforce (%) | Rear downforce (%) |
|---|---|---|---|---|---|
| `ferrari` | 100 | -18 | -9 | 13 | 13 |
| `force_india` | 100 | -28 | -9 | 18 | 18 |
| `gm_cadillac` | 100 | -31 | -8 | 18 | 18 |
| `haas` | 100 | -32 | -10 | 18 | 18 |
| `mclaren` | 120 | -24 | -12 | 13 | 13 |
| `mercedes` | 100 | -18 | -9 | 13 | 13 |
| `redbull` | 120 | -18 | -10 | 12 | 12 |
| `renault` | 120 | -23 | -7 | 16 | 18 |
| `sauber` | 100 | -28 | -10 | 20 | 20 |
| `tororosso` | 120 | -28 | -12 | 19 | 19 |
| `user_defined` | 100 | -30 | -13 | 16 | 17 |
| `williams` | 100 | -31 | -8 | 18 | 18 |


The start value of the rating shows how good a team is without upgrades. For 2025:

| Tree | Engine power | ERS | Drag | Front downforce | Rear downforce | Weight | Tyre wear |
|---|---|---|---|---|---|---|---|
| `ferrari` | 112 | 30 | 65.6 | 34.2 | 34.2 | 54 | 24 |
| `force_india` | 110 | 30 | 40.4 | 37.2 | 53.7 | 38 | 16 |
| `haas` | 112 | 30 | 62.8 | 22.8 | 30 | 32 | 12 |
| `mclaren` | 110 | 30 | 57.9 | 42.3 | 57 | 60 | 28 |
| `mercedes` | 110 | 30 | 52.3 | 41.4 | 60.3 | 48 | 22 |
| `redbull` | 108 | 30 | 51.6 | 42.3 | 59.4 | 50 | 26 |
| `renault` | 106 | 30 | 55.8 | 28.5 | 42.6 | 42 | 20 |
| `sauber` | 112 | 30 | 43.2 | 18.9 | 30 | 30 | 10 |
| `tororosso` | 108 | 30 | 61.4 | 23.1 | 35.1 | 40 | 18 |
| `user_defined` | 110 | 30 | 60.7 | 14.7 | 25.8 | 24 | 20 |
| `williams` | 110 | 30 | 47.4 | 30.6 | 48 | 36 | 14 |

The trees keep older names: `force_india` is Aston Martin, `tororosso` is Racing Bulls and `renault` is Alpine.

## Settings of a tree

The settings of McLaren in 2025, as fields of `upgrades.2022.trees.mclaren.tweakables`:

| Field | Value |
|---|---|
| `cancelling_adaptation.refund_percentage` | 100 |
| `cancelling_development.refund_percentage` | 100 |
| `cancelling_research.refund_percentage` | 100 |
| `development_delay.days` | 0, 0, 0, 0 |
| `development_delay.thresholds` | 0, 0, 0, 0 |
| `development_delay.worst_case_cash_penalty` | 40000 |
| `difficulty_mass_adjustment_scalar` | 0.32 |
| `difficulty_mass_adjustment_scalar_enabled` | True |
| `recommended_upgrade.max_percentage_of_upgrades_that_can_be_adapted` | 89 |
| `recommended_upgrade.min_percentage_of_upgrades_that_can_be_adapted` | 39 |
| `recommended_upgrade.percentage_chance_of_picking_durability_upgrade` | 24 |
| `recommended_upgrade.percentage_chance_of_picking_vehicle_upgrade` | 72 |
| `target_mass_adjustment_at_max_upgrade` | -154.6 |

## Rule changes

`upgrades.2022.regulation_changes_schedules.regulation_changes_schedule` has 21 plans. The same table has 21 in `upgrades.2026` and 3 in each of the two My Team systems. A career probably gets one of them. A plan has a row per season with a rule change: when the rumour starts, when it is confirmed, and which departments it hits. The first plan of `upgrades.2022`, from `upgrades.2022.regulation_changes_schedules.regulation_changes_schedule.regulation_change_season`:

| Season | `2_rumour_weekend` | `3_confirmation_weekend` | Aerodynamics | Chassis | Durability | Engine |
|---|---|---|---|---|---|---|
| 0 | 14 | 17 |  |  | yes | yes |
| 2 | 17 | 19 |  | yes |  |  |
| 3 | 13 | 16 | yes |  | yes | yes |
| 5 | 16 | 18 | yes |  | yes |  |
| 6 | 18 | 19 |  | yes |  | yes |
| 8 | 19 | 20 | yes |  |  |  |

Season 0 is probably the first season of the career.

## Engine suppliers

`upgrades.myteam_2025.engine_suppliers.trees.engine_supplier_upgrades` holds the engines a My Team career can buy, with the rating they start with and the share of upgrades that survives a rule change. These are its values:

| Supplier | `engine` rating | `durability` rating | Least share kept (%) | Most share kept (%) |
|---|---|---|---|---|
| `ferrari` | 0.9 | 0.91 | 20 | 50 |
| `honda` | 0.86 | 0.84 | 0 | 70 |
| `mercedes` | 0.86 | 0.92 | 30 | 40 |
| `renault` | 0.81 | 0.75 | 10 | 60 |

The other systems have their own ratings. The 2026 systems have `redbull_ford` and `audi` in place of `renault`, both with 10 and 60 as the shares.

The upgrades of a supplier have prices of their own, from 100,000 to 600,000 in `cost`. Those for the engine are in `upgrades.myteam_2025.engine_suppliers.trees.engine_supplier_upgrades.engine.upgrade`. `upgrades.myteam_2025.engine_suppliers.delivery_schedules` holds the dates on which a supplier sends them.

## Challenges

`upgrades.2022.rnd_challenges.rnd_challenge_info` lists the development challenges of the career, with the season they can start in. The list is the same in all four systems:

| Row | `rnd_challenge` | `unlock_season` |
|---|---|---|
| `none` | `None` | 0 |
| `high_inflation` | `HighInflation` | 1 |
| `chip_shortage` | `ChipShortage` | 2 |
| `minor_upgrades_only` | `MinorUpgradesOnly` | 2 |
| `balancing_out_the_field` | `BalancingOutTheField` | 2 |
| `endless_resources` | `EndlessResources` | 2 |
| `powertrain_only` | `PowertrainOnly` | 1 |
| `aero_only` | `AeroOnly` | 1 |
| `chassis_only` | `ChassisOnly` | 1 |
| `durability_only` | `DurabilityOnly` | 1 |

## Example

A cheaper engine upgrade for McLaren, and a stronger power effect:

```json
{
  "ops": [
    { "op": "set", "select": "upgrades.2022.trees.mclaren.engine.upgrade[_metadata_=engine_power_minor_2]",
      "field": "cost", "value": "300" },
    { "op": "set", "select": "upgrades.2022.trees.mclaren.upgrade_type_metadata.upgrade_type_metadata[_metadata_=engine_power]",
      "field": "affect_on_vehicle", "value": "140" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career](/std/systems/career) for development in your own career.
- [Resource point tables](/reference/gamedb/resource-point-tables) for the points that pay for it.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
