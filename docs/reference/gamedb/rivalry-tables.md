# Rivalry tables

These tables decide when a career rivalry starts, how it grows and when it is won. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

`rivals.RivalryType.RivalryType_N` lists the four kinds. The values are in three tables under `rivals.RivalryTypeData`:

| Kind | Table |
|---|---|
| `eTeammate` | `RivalryTypeData_0` |
| `eChampionship` | `CompletionRivalryTypeData_0` |
| `eConstructor` (probably My Team) | `CompletionRivalryTypeData_1` |
| `eDriverRating` | `DriverRatingRivalryTypeData_0` |

## When a rivalry starts and ends

| Field | `eTeammate` | `eChampionship` | `eConstructor` | `eDriverRating` |
|---|---|---|---|---|
| `num_rivalries` | 1 | 1 | 1 | 1 |
| `initial_trigger_delay` | 0 | 30 | 20 | 20 |
| `weekend_percentage_cooldown` | 0 | 25 | 15 | 15 |
| `close_to_winning_percent` |  | 4 | 5 | 2 |
| `close_to_losing_percent` |  | 4 | 5 | 2 |

`initial_trigger_delay` is probably a share of the season in percent, like the cooldown next to it.

## Intensity

A rivalry has three levels, `Regular`, `Heated` and `CareerDefining`, as `IntensityData_N` rows of its kind:

| Field | Kind | `Regular` | `Heated` | `CareerDefining` |
|---|---|---|---|---|
| `challenge_score_multiplier` | all but `eConstructor` | 1.2 | 1.4 | 1.8 |
| `challenge_score_multiplier` | `eConstructor` | 1 | 1.5 | 2 |
| `multiplier` | all | 1 | 2 | 3 |
| `level_increase_weekend_percentage` | all but `eConstructor` | 50 | 50 | 50 |
| `level_increase_weekend_percentage` | `eConstructor` | 15 | 30 | 0 |

Each level also has its colours, text and panel pictures in `ui_data`.

## Winning a rivalry

Points rivalries (`eChampionship`, `eConstructor`) have a data row for each level, `ChampionshipData_0` or `ConstructorData_0`:

| Field | Kind | `Regular` | `Heated` | `CareerDefining` |
|---|---|---|---|---|
| `points_for_victory` | `eChampionship` | 15 | 15 | 20 |
| `percentage_for_victory` | `eChampionship` | 1.2 | 1.3 | 1.5 |
| `trigger_points_value` | `eChampionship` | 5 | 5 | 5 |
| `trigger_points_factor` | `eChampionship` | 1.2 | 1.2 | 1.2 |
| `amount_of_weekends_weighting` | `eChampionship` | 75 | 75 | 75 |
| `rival_championship_position_weighting` | `eChampionship` | 75 | 75 | 75 |
| `points_for_victory` | `eConstructor` | 15 | 15 | 20 |
| `percentage_for_victory` | `eConstructor` | 1 | 1.25 | 1.5 |
| `trigger_points_value` | `eConstructor` | 5 | 5 | 5 |
| `trigger_points_factor` | `eConstructor` | 1.2 | 1.2 | 1.2 |
| `trigger_performance_index_diff` | `eConstructor` | 50 | 50 | 50 |
| `amount_of_weekends_weighting` | `eConstructor` | 10 | 10 | 10 |
| `rival_championship_position_weighting` | `eConstructor` | 10 | 10 | 10 |

`percentage_for_victory` is probably a factor, not a percentage: 1.2 fits 120 percent. How it works together with `points_for_victory` has not been checked. `CompletionRivalryTypeData_0` has one more `ChampionshipData_0` outside the levels, with 0 in both fields.

`eDriverRating` compares the driver ratings, in `rivals.RivalryTypeData.DriverRatingRivalryTypeData_0.IntensityData_N.DriverRatingData_0`:

| Field | `Regular` | `Heated` | `CareerDefining` |
|---|---|---|---|
| `victory_threshold` | 2 | 3 | 4 |
| `trigger_difference_value` | 1 | 1 | 1 |
| `end_rating_weighting` | 60 | 60 | 60 |
| `weekend_weighting` | 150 | 150 | 150 |

Its kind row also has `rating_to_minus_from_rivals`, 50.

## Teammates

The teammate rivalry has no victory fields. It has weights for comparing the two drivers, in `rivals.RivalryTypeData.RivalryTypeData_0.TeammateWeightings_0`:

| Field | Weight |
|---|---|
| `race_result` | 5 |
| `qualifying_result` | 5 |
| `best_race_result` | 3 |
| `best_qualifying_position` | 3 |
| `podiums` | 10 |
| `championship_points` | 1 |
| `rating_percentage_weighting` | 250 |
| `rating_original_weighting` | 0.25 |

## Example

Championship rivalries that can start earlier, and 10 `points_for_victory` instead of 15 for a regular one:

```json
{
  "ops": [
    { "op": "set", "select": "rivals.RivalryTypeData.CompletionRivalryTypeData[_metadata_=eChampionship]",
      "field": "initial_trigger_delay", "value": "15" },
    { "op": "set", "select": "rivals.RivalryTypeData.CompletionRivalryTypeData[_metadata_=eChampionship].IntensityData[_metadata_=Regular].ChampionshipData[_metadata_=ChampionshipData]",
      "field": "points_for_victory", "value": "10" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for the driver ratings.
- [Career money tables](/reference/gamedb/career-money-tables) for recognition and renown.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
