# Resource point tables

These tables decide how many resource points a team starts with, what a practice session pays, and what the two driver perks cost. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Per team

`resource_points.data_group_N` has two rows, `f1_career_2025` and `f1_career_2026`. The teams are rows of `resource_points.data_group_N.teams.team_N`. A team has a start value of its own and a second set under `resource_points.data_group_N.teams.team_N.per_driver_mode`:

| Team | `num_initial_spendable_resource_points` | `per_driver_mode.num_initial_spendable_resource_points` | `per_driver_mode.num_spendable_resource_points_awarded_per_week` |
|---|---|---|---|
| `mercedes` | 1750 | 1000 | 300 |
| `ferrari` | 1750 | 900 | 300 |
| `rebull` | 1500 | 1000 | 300 |
| `force_india` | 1200 | 800 | 250 |
| `williams` | 1000 | 750 | 200 |
| `renault` | 1400 | 850 | 250 |
| `tororosso` | 1000 | 750 | 200 |
| `haas` | 1000 | 700 | 200 |
| `mclaren` | 1400 | 850 | 250 |
| `sauber` | 1200 | 800 | 200 |
| `user_defined` | 1150 | 1000 | 200 |
| `gm_cadillac` (2026 only) | 1400 | 850 | 250 |

Both seasons have the same numbers. The first column is probably for modes where the team shares its points, the other two for modes where a driver has their own.

`teams_linked_to` names the teams a row counts for, such as `mercedes_26`. `user_defined` is the player's own team. The label of Red Bull is spelled `rebull` in both seasons, so select it by that name.

## What a session pays

`resource_points.resource_point_types.resource_point_N` has 15 rows with `addend`, `multiplier`, `min_cap` and `max_cap`:

| Rows | `multiplier` | `max_cap` |
|---|---|---|
| `track_acclimatisation_completed`, `tyre_wear_management_completed`, `race_pace_evaluation_completed`, `qualifying_pace_evaluation_completed`, `fuel_management_completed`, `ers_management_completed` | 1 | 150 |
| the same six with `_perfect` | 1 | 100 |
| `passive_rnd_objectives_completed` | 25 | 75 |
| `passive_objectives_completed` | 1 | 0 |
| `contract_perk_bonus` | 0 | 0 |

`addend` and `min_cap` are 0 everywhere. The caps fit a practice programme that pays at most 150 points for finishing and 100 more for a perfect run. A `max_cap` of 0 could mean no points or no limit. That has not been checked.

`resource_points.session_types.session_N` has the rows `practice_1`, `practice_2` and `practice_3`, with one switch per type. All of them are on.

## Faster and slower

`resource_points.settings.resource_gain_rate.ResourceRateModifiers_N`:

| Row | `increased_rate_modifier` | `reduced_rate_modifier` |
|---|---|---|
| `PlayerResourceRateModifiers` | 1.25 | 0.7 |
| `AiResourceRateModifiers` | 1.25 | 0.6 |

These fit the career settings for the player's and the AI's development pace.

## Driver perks

`personal_development.personal_development_limits.personal_development_limit_N` has two perks. Their levels 0 to 3 are rows of `personal_development.personal_development_limits.personal_development_limit_N.level_data_N`:

| Perk | Level 1 | Level 2 | Level 3 |
|---|---|---|---|
| `LessEngineWear` | 230,000, `modifier` 0.1 | 515,000, `modifier` 0.2 | 820,000, `modifier` 0.3 |
| `ResourcePointsBoost` | 250,000, `modifier` 0.1 | 540,000, `modifier` 0.25 | 850,000, `modifier` 0.5 |

The large number is `cost`. The modifiers fit 10 to 30 percent less engine wear and 10 to 50 percent more resource points.

## Example

A higher cap for a finished tyre programme, a higher increased rate for the AI, and more points at the start for your own team in 2026:

```json
{
  "ops": [
    { "op": "set", "select": "resource_points.resource_point_types.resource_point[_metadata_=tyre_wear_management_completed]",
      "field": "max_cap", "value": "200" },
    { "op": "set", "select": "resource_points.settings.resource_gain_rate.ResourceRateModifiers[_metadata_=AiResourceRateModifiers]",
      "field": "increased_rate_modifier", "value": "1.5" },
    { "op": "set", "select": "resource_points.data_group[_metadata_=f1_career_2026].teams.team[_metadata_=user_defined]",
      "field": "num_initial_spendable_resource_points", "value": "1500" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [My Team economy](/reference/std/my-team-economy) for reading and changing the points while the game runs.
- [Career R&D](/reference/std/career-rnd) for what the points buy.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
