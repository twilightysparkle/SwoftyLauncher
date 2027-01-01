# Championship and trophy tables

These tables hold the championships the game knows, the careers behind them, and the trophies in the player's cabinet. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a championship of your own use [Career](/std/systems/career).

## Championships

`championship_events.Championships.Championship` has the championships of the Grand Prix mode. `track_list` is the calendar:

| Row | `track_list` | `statId` |
|---|---|---|
| `F1_Championship_Season` | `F1_2025_full` | 100 |
| `F1_Sprint_Championship` | `F1_2025_full` | 117 |
| `F2_2023_Championship_Season` | `F2_2024_full` | 122 |
| `F2_2024_Championship_Season` | `F2_2024_full` | 123 |
| `F2_2025_Championship_Season` | `F2_2025_full` | 124 |
| `F1_2026_Championship_Season` | `F1_2026_full` | 101 |
| `F2_2026_Championship_Season` | `F2_2026_full` | 125 |

`championship_events.Rewards.Medals.Medal` holds the points for a medal:

| Medal | `points` |
|---|---|
| `Gold` | 3 |
| `Silver` | 2 |
| `Bronze` | 1 |

## Careers

`championships.Championship` has a row per career and story. `event_list` is its calendar, `game_setup_modes` the setup modes it can use. Rows for other modes are left out here:

| Row | `statId` | `event_list` | `game_setup_modes` |
|---|---|---|---|
| `SM_prologue` | 5 | `default_season` | `f1` |
| `SM_f1_24` | 6 | `default_season` | `f1` |
| `SM_f1_25` | 7 | `default_season` | `f1` |
| `F1_career_23` | 15 | `F1_career_22` | `f1` |
| `F1_driver_career_24` | 20 | `F1_career_24` | `f1` |
| `F2_career_23` | 22 | `F2_career_23` | `f2` |
| `F1_myteam_career_24` | 24 | `F1_career_24` | `f1` |
| `F1_myteam_career_25` | 26 | `F1_career_25` | `f1` |
| `F1_driver_career_25` | 27 | `F1_career_25` | `f1` |
| `SM_zenith_24_prologue` | 32 | `default_season` | `f1` |
| `SM_zenith_24_a_1` | 30 | `default_season` | `f1` |
| `SM_zenith_24_b` | 33 | `default_season` | `f1` |
| `SM_zenith_24_a_2` | 34 | `default_season` | `f1` |
| `F2_2024_career` | 31 | `F2_2024_career` | `f2` |
| `F1_myteam_career_26` | 26 | `F1_career_26` | `f1_26` |
| `F1_driver_career_26` | 27 | `F1_career_26` | `f1_26` |

`statId` probably names the row in a save. Never change it, and give a row of your own a number that no other row has.

A career has a table `ComCareerSetup` inside its row, with the drivers, the cars and the team it offers:

| Row | `entrant_list` | `custom_vehicles` |
|---|---|---|
| `F1_career_23` | - | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F1_driver_career_24` | `f1_career_2024` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F2_career_23` | `f2_2023` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F1_myteam_career_24` | `f1_career_2024` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F1_myteam_career_25` | `f1_career_2025` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F1_driver_career_25` | `f1_career_2025` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F2_2024_career` | `f2_2024` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |
| `F1_myteam_career_26` | `f1_career_2026` | `myteam_ferrari_2026`, `myteam_mercedes_2026`, `myteam_honda_2026`, `myteam_audi_2026`, `myteam_redbull_ford_2026` |
| `F1_driver_career_26` | `f1_career_2026` | `myteam_ferrari`, `myteam_mercedes`, `myteam_honda`, `myteam_renault` |

## Trophies

`trophies.trophy_definitions.TrophyDefinition` has 114 trophies. A trophy has a model (`model`), a picture (`image`) and a name (`list_name`). `statId` is probably its number in the save.

`trophies.championship_trophies.ChampionshipTrophy` says which trophy a champion gets:

| Championship | Medal | Trophy |
|---|---|---|
| `F2_2023_Championship_Season` | `Gold` | `F2GPChampionPrevious` |
| `F1_Championship_Season` | `Gold` | `F1GPChampion` |
| `F2_2024_Championship_Season` | `Gold` | `F2GPChampionCurrent` |
| `F2_2025_Championship_Season` | `Gold` | `F2GPChampion2025` |
| `F1_2026_Championship_Season` | `Gold` | `F1GPChampion2026` |
| `F2_2026_Championship_Season` | `Gold` | `F2GPChampion2026` |

The trophies of the races are in `trophies.trophy_definitions.TrophyDefinition` too: 27 rows such as `CareerBahrain` have their track in `track_name`. `trophyType` in `track_data.game_setup.TrackDataSet.TrackData.TrackGeneralData` names none of these rows. Its values, such as `trophy_open_e`, are probably a kind of trophy for the podium.

`trophies.favourite_trophy_count_new` is 15, by its name the number of trophies a player can pick as favourites. `favourite_trophy_count_old` is 6.

## Example

Another trophy for the champion of the 2025 season, the one of 2026:

```json
{
  "ops": [
    { "op": "set", "select": "trophies.championship_trophies.ChampionshipTrophy[_metadata_=F1GPChampionTrophy]",
      "field": "trophy", "value": "F1GPChampion2026" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career](/std/systems/career) for a career of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
