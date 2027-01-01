# Engine supplier tables

These tables hold how the engine suppliers get better over a career: the rating they start with, the upgrades they send, the dates of these upgrades and the rule changes that hit them. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Which career uses which system

There are four systems. A career names the one it reads, so change the system of the career you mean:

| Career | Row in `championships.Championship` | System | Named in |
|---|---|---|---|
| Driver career, 2025 cars | `F1_driver_career_25` | `2022` | `shared_driver_career_25_components` |
| Driver career, 2026 cars | `F1_driver_career_26` | `2026` | `shared_driver_career_26_components` |
| My Team, 2025 cars | `F1_myteam_career_25` | `myteam_2025` | its own row |
| My Team, 2026 cars | `F1_myteam_career_26` | `myteam_om_xm` | its own row |

`championships.Championship.ComUpgrades.upgrades_path` holds the path of the system, such as `upgrades.2022`. A driver career has no `ComUpgrades` of its own. It takes `championships.shared_components.SharedComponents.ComUpgrades.upgrades_path` from a row it lists in `championships.Championship.shared_components`. The older rows `F1_career_23` and `F1_myteam_career_24` also name `upgrades.2022`. So `2022` is not a car year, and `myteam_om_xm` is the My Team system of 2026. `om_xm` probably stands for overtake mode and X mode. The names of all supplier upgrades in the two 2026 systems start with it.

All four careers also have a `ComEngineSuppliers`, the driver careers again through a shared row. So the supplier tables probably count in a driver career too. The paths below show one system. The other three have the same tables, apart from the [effects on a department](#effects-on-a-department).

## How it fits together

1. A supplier starts with a rating for the engine and one for the durability.
2. It has a fixed list of upgrades. Each one names a place in a delivery plan, and the plan has the dates.
3. A rule change probably takes some of the upgrades away again.

## Suppliers

`upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades` has one row per supplier. `parent_engine` names its row in `entrants.engines.Engine`. `engines_linked_to` starts with the same row, and probably lists all the engines that the supplier's upgrades count for:

| Supplier | `engines_linked_to` in `2022` and `myteam_2025` | In `2026` and `myteam_om_xm` |
|---|---|---|
| `ferrari` | `Ferrari` | `Ferrari_2026` |
| `honda` | `Honda` | `Honda_2026` |
| `mercedes` | `Mercedes`, `BWT Mercedes` | `Mercedes_2026` |
| `renault` | `Renault` | - |
| `redbull_ford` | - | `RedBull_Ford_2026` |
| `audi` | - | `Audi_2026` |

There is one exception: `audi` in `myteam_om_xm` also lists `RedBull_Ford_2026`, the engine of another supplier. That looks like a slip in the game's data.

The share of the upgrades that survives a rule change is in `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.regulation_changes.min_percentage_of_upgrades_that_can_be_adapted` and `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.regulation_changes.max_percentage_of_upgrades_that_can_be_adapted`. A supplier has the same shares in every system. They are on the page of the [upgrade tables](/reference/gamedb/upgrade-tables#engine-suppliers).

## Ratings

A supplier has a single row in `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.engine.engine_supplier_department_data` and one in `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.durability.engine_supplier_department_data`. `initial_rating` is the rating at the start of the career. By their names, `min_rating` and `max_rating` are its limits, 0.75 and 1 for every supplier. `cost` is 1,000,000 for the engine and 500,000 for the durability, probably a price in money. Only `initial_rating` differs between the suppliers. The upgrade tables page has the values of `myteam_2025`. These are the others, with the engine first and the durability second:

| Supplier | `2022` | `2026` | `myteam_om_xm` |
|---|---|---|---|
| `ferrari` | 0.91, 0.85 | 0.91, 0.85 | 0.93, 0.91 |
| `honda` | 0.89, 0.82 | 0.89, 0.82 | 0.84, 0.75 |
| `mercedes` | 0.89, 0.95 | 0.89, 0.95 | 0.97, 0.97 |
| `renault` | 0.86, 0.94 | - | - |
| `redbull_ford` | - | 0.86, 0.94 | 0.92, 0.88 |
| `audi` | - | 0.88, 0.86 | 0.86, 0.78 |

A supplier that is in both `2022` and `2026` starts with the same ratings there. The My Team systems have their own.

## Upgrades of a supplier

`upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.engine.upgrade` and `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.durability.upgrade` hold what a supplier sends. The fields are those of a team's upgrade. The one that matters here is `supplier_delivery_date_index`, probably the place in the delivery plan, counted from 0. It is -1 in every upgrade of a team.

A `Minor` upgrade has a `weighting` of 1, a `Major` 2 and an `Ultimate` 3. The upgrades of a department always add up to 10. So the suppliers probably differ in when the gain comes. How much rating a point of `weighting` gives is not in these tables. The numbers in the next two tables are the `supplier_delivery_date_index` of each upgrade.

`2022` and `myteam_2025`:

| Supplier | Engine | Durability |
|---|---|---|
| `ferrari` | `Minor` 8, 9; `Major` 1, 2, 3, 4 | `Minor` 6, 8; `Major` 1, 2, 3, 4 |
| `honda` | `Minor` 0, 1, 2, 3, 5, 6; `Major` 8, 9 | `Minor` 0, 1, 2, 3, 4, 5; `Major` 7, 9 |
| `mercedes` | `Minor` 4, 5, 7, 9; `Ultimate` 1, 3 | `Minor` 2, 3, 6, 8; `Ultimate` 0, 1 |
| `renault` | `Minor` 2, 4, 5, 6; `Ultimate` 7, 9 | `Minor` 1, 2, 7, 8; `Ultimate` 4, 5 |

`2026` and `myteam_om_xm`:

| Supplier | Engine | Durability |
|---|---|---|
| `ferrari` | `Minor` 2, 3; `Major` 1, 4, 5, 7 | `Minor` 0, 8; `Major` 1, 3, 4, 6 |
| `honda` | `Minor` 0, 1, 2, 4, 5, 6; `Major` 3, 8 | `Minor` 0, 2, 3, 6, 7, 9; `Major` 1, 5 |
| `mercedes` | `Minor` 2, 4, 5, 7; `Ultimate` 1, 6 | `Minor` 2, 3, 6, 8; `Ultimate` 0, 5 |
| `redbull_ford` | `Minor` 1, 4, 6, 7; `Major` 0, 2, 9 | `Minor` 1, 4, 6, 8; `Major` 0, 3, 7 |
| `audi` | `Minor` 1, 2, 5, 7, 8; `Major` 6; `Ultimate` 3 | `Minor` 0, 1, 4, 5, 8; `Major` 7; `Ultimate` 2 |

In `myteam_om_xm` the engine upgrade of `audi` at 7 comes at 9 instead. Every upgrade of a supplier has 0 days in `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.engine.upgrade.fitting_times.num_days_to_research` and 25 in `upgrades.2022.engine_suppliers.trees.engine_supplier_upgrades.engine.upgrade.fitting_times.num_days_to_develop`. `cost_to_develop` is 1000, `unlock_at_facility_level` is 0 and `links` is empty. `upgrade_type` is `Engine Power` for the engine and `Upgrade All Durability` for the durability.

`cost` in `2022` and `myteam_2025` follows the size: 200,000 per point of `weighting` for the engine and 100,000 for the durability. In `2026` and `myteam_om_xm` 31 of 68 upgrades don't follow it, and some `Minor` upgrades cost more than a `Major`. All upgrades of a supplier together cost 2,000,000 for the engine and 1,000,000 for the durability. For `redbull_ford` and `audi` it is 2,600,000 and 1,100,000.

## Delivery plans

`upgrades.2022.engine_suppliers.delivery_schedules.engine_supplier_delivery_schedule` has 12 plans, `schedule_0` to `schedule_11`. No supplier names a plan, so the game probably picks one. A plan has 10 rows in `upgrades.2022.engine_suppliers.delivery_schedules.engine_supplier_delivery_schedule.date_time`, with `year`, `month` as a word and `day`. `schedule_1` of `myteam_2025`, for example, runs from 17 March 2025 to 1 September 2027.

This is how the dates of all 12 plans spread over the years:

| System | First year | Second year | Third year | First date | Last date |
|---|---|---|---|---|---|
| `2022` | 96 | 20 | 4 | 1 March 2025 | 1 October 2027 |
| `2026` | 96 | 20 | 4 | 3 March 2026 | 3 October 2028 |
| `myteam_2025` | 59 | 45 | 16 | 17 March 2025 | 16 November 2027 |
| `myteam_om_xm` | 59 | 45 | 16 | 17 March 2026 | 21 November 2028 |

So the My Team plans send more of the upgrades late. After the third year no system has a date left. The years are fixed. A career of your own that starts in another year probably needs its own dates. In `schedule_0` of `2022` the dates are out of order: index 3 is 1 June 2026, index 4 is 1 April 2026.

## Rule changes

The upgrade tables show [one plan of rule changes](/reference/gamedb/upgrade-tables#rule-changes) in full. This table counts the seasons in which a plan of `upgrades.2022.regulation_changes_schedules.regulation_changes_schedule` hits each department. The last two columns give the range of the weekends:

| Systems | Plans | Seasons with a change | Aerodynamics | Chassis | Durability | Engine | `2_rumour_weekend` | `3_confirmation_weekend` |
|---|---|---|---|---|---|---|---|---|
| `2022`, `2026` | 21 | 4 to 6 | 2 to 4 | 2 to 3 | 2 to 3 | 2 to 4 | 13 to 19 | 15 to 20 |
| `myteam_2025`, `myteam_om_xm` | 3 | 10 | 4 to 5 | 5 to 6 | 4 | 4 to 9 | 20 | 19 to 21 |

The My Team plans have a change in each of ten seasons. For an engine supplier the plan probably matters a lot, because the engine is hit in 4 of the ten seasons in `schedule_0`, 7 in `schedule_1`, 9 in `schedule_2`.

Before you copy a plan:

- `1_season` holds the season. The row names of the My Team plans don't match it in 27 of 30 rows: `season_2` is season 1, for example.
- In 15 of the 30 My Team rows the confirmation weekend is before the rumour weekend.
- In `schedule_3` of `2022` and `2026` the row `season_2` sits inside the row `season_0` instead of beside it. It hits no department, so no change is lost.

## Effects on a department

`upgrades.myteam_om_xm.attribute_modifiers.UpgradeDepartmentEntry` has a row per department: `ModifierAerodynamics`, `ModifierChassis`, `ModifierDurability`, `ModifierPowertrain`. `myteam_2025` has the same rows, `2022` and `2026` have none. Apart from `department` and `morale_effect_message`, each field names the [attribute](/reference/gamedb/effect-tables) that probably changes one part of the research and development:

| What it is probably for | Fields |
|---|---|
| Research | `research_cost_scale`, `research_time_scale`, `research_delay_chance`, `research_delay_scale`, `max_simultaneous_research` |
| Development | `development_cost_scale`, `development_time_scale`, `development_fail_rate`, `development_failure_time_percentage_name`, `development_speed_penalty_for_repair`, `max_simultaneous_development` |
| Rushing a part | `rush_available`, `rush_fail_rate` |
| Two copies at once | `dual_development_available`, `dual_development_cost_scale` |
| Saving an upgrade from a rule change | `adapting_cost_scale` |
| Morale and tier | `attribute`, `morale_effect_message`, `upgradeTierAttribute` |

In `ModifierPowertrain`, for example, `research_cost_scale` is `MyTeam_RND_ResearchCostScaleEngine`. One value stands out: its `attribute` is `MyTeam_MoraleMult_Durability`, the same as in `ModifierDurability`, although the game has a `MyTeam_MoraleMult_Powertrain`. Whether these attributes also count for the upgrades of a supplier is not known.

## Examples

An Audi engine that starts stronger, and a Ferrari engine that can't get past 0.96, both in My Team with the 2026 cars:

```json
{
  "ops": [
    { "op": "set", "select": "upgrades.myteam_om_xm.engine_suppliers.trees.engine_supplier_upgrades[_metadata_=audi].engine.engine_supplier_department_data[_metadata_=engine_supplier_department_data]",
      "field": "initial_rating", "value": "0.95" },
    { "op": "set", "select": "upgrades.myteam_om_xm.engine_suppliers.trees.engine_supplier_upgrades[_metadata_=ferrari].engine.engine_supplier_department_data[_metadata_=engine_supplier_department_data]",
      "field": "max_rating", "value": "0.96" }
  ]
}
```

A supplier of your own. `my_engine` stands for your row in `entrants.engines.Engine`. The copy brings the ratings and upgrades of its source along. That the game offers a supplier an addon has added is a guess:

```json
{
  "ops": [
    { "op": "add-row", "table": "upgrades.myteam_om_xm.engine_suppliers.trees",
      "from": "upgrades.myteam_om_xm.engine_suppliers.trees.engine_supplier_upgrades[_metadata_=honda]",
      "set": { "_metadata_": "my_supplier", "parent_engine": "my_engine", "engines_linked_to": "my_engine" } },
    { "op": "set", "select": "upgrades.myteam_om_xm.engine_suppliers.trees.engine_supplier_upgrades[_metadata_=my_supplier].engine.engine_supplier_department_data[_metadata_=engine_supplier_department_data]",
      "field": "initial_rating", "value": "0.92" }
  ]
}
```

A [condition](/reference/gamedb/condition-tables) can ask for the supplier with `game_value_conditions.game_values.game_value_engine_supplier`. It has rows for `Mercedes`, `Ferrari`, `Renault`, `Honda`, and none for the engines of 2026.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Upgrade tables](/reference/gamedb/upgrade-tables) for the upgrades of the teams.
- [Championship tables](/reference/gamedb/championship-tables) for the rows of the careers.
- [Attribute and effect tables](/reference/gamedb/effect-tables) for the start value and the limits of an attribute.
- [Power units](/std/systems/power-units) for the planned way to add an engine of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
