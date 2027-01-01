# Career calendar tables

These tables hold the career calendar: the race dates, the season lengths and the activities between two races. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a calendar of your own use [Career](/std/systems/career). It adds the calendar for you.

## How the tables fit together

1. `schedule.all_track_events.fixed_event` holds every race weekend with its date.
2. `schedule.track_lists.track_event_list` groups them into calendars.
3. `schedule.dynamic_event_data` offers these calendars as a short, medium or long season.
4. `schedule.event_lists.event_list` holds the careers: their seasons, the first and last day, and fixed days such as the car reveal.
5. `schedule.activities` holds what can happen on a day.

## Race weekends

The dates of the two full calendars. A weekend starts on this day:

| Round | 2025 row | Date | 2026 row | Date |
|---|---|---|---|---|
| 1 | `rw_melbourne` | 13 March 2025 | `rw_melbourne_26` | 5 March 2026 |
| 2 | `rw_shanghai` | 20 March 2025 | `rw_shanghai_26` | 12 March 2026 |
| 3 | `rw_suzuka` | 3 April 2025 | `rw_suzuka_26` | 26 March 2026 |
| 4 | `rw_bahrain` | 10 April 2025 | `rw_bahrain_26` | 9 April 2026 |
| 5 | `rw_jeddah` | 17 April 2025 | `rw_jeddah_26` | 16 April 2026 |
| 6 | `rw_miami` | 1 May 2025 | `rw_miami_26` | 30 April 2026 |
| 7 | `rw_imola` | 15 May 2025 | `rw_montreal_26` | 21 May 2026 |
| 8 | `rw_monaco` | 22 May 2025 | `rw_monaco_26` | 4 June 2026 |
| 9 | `rw_catalunya` | 29 May 2025 | `rw_catalunya_26` | 11 June 2026 |
| 10 | `rw_montreal` | 12 June 2025 | `rw_austria_26` | 25 June 2026 |
| 11 | `rw_austria` | 26 June 2025 | `rw_silverstone_26` | 2 July 2026 |
| 12 | `rw_silverstone` | 3 July 2025 | `rw_spa_francorchamps_26` | 16 July 2026 |
| 13 | `rw_spa_francorchamps` | 24 July 2025 | `rw_hungaroring_26` | 23 July 2026 |
| 14 | `rw_hungaroring` | 31 July 2025 | `rw_zandvoort_26` | 20 August 2026 |
| 15 | `rw_zandvoort` | 28 August 2025 | `rw_monza_26` | 3 September 2026 |
| 16 | `rw_monza` | 4 September 2025 | `rw_madrid_26` | 10 September 2026 |
| 17 | `rw_baku` | 18 September 2025 | `rw_baku_26` | 23 September 2026 |
| 18 | `rw_singapore` | 2 October 2025 | `rw_singapore_26` | 7 October 2026 |
| 19 | `rw_texas` | 16 October 2025 | `rw_texas_26` | 22 October 2026 |
| 20 | `rw_mexico` | 23 October 2025 | `rw_mexico_26` | 29 October 2026 |
| 21 | `rw_brazil` | 6 November 2025 | `rw_brazil_26` | 5 November 2026 |
| 22 | `rw_las_vegas` | 19 November 2025 | `rw_las_vegas_26` | 18 November 2026 |
| 23 | `rw_losail` | 27 November 2025 | `rw_losail_26` | 26 November 2026 |
| 24 | `rw_abu_dhabi` | 4 December 2025 | `rw_abu_dhabi_26` | 3 December 2026 |

The date is split into `schedule.all_track_events.fixed_event.date_time.day`, `month` (the English name) and `year`. The time fields are 0 in every row.

::: warning
A row you add needs every `date_time` field, the year included. Without them the game [crashes when it reads the date](/reference/crash-causes).
:::

The table has 63 rows, some of them for tracks outside these calendars, such as `rw_styria`, `rw_portimao` and `rw_paul_ricard`.

## Calendars

A `track_event_list` has one `fixed_event_reference` per race, with the label of the race weekend in `event_name`. `sort_by_date` says whether the list is sorted by date. The lists of the current seasons:

| List | Races |
|---|---|
| `F1_2025_10` | 10 |
| `F1_2025_16` | 16 |
| `F1_2025_full` | 24 |
| `F1_2025_full_plus` | 27 |
| `F1_2026_10` | 10 |
| `F1_2026_16` | 16 |
| `F1_2026_full` | 24 |
| `F1_2026_full_plus` | 27 |
| `F2_2024_3` | 3 |
| `F2_2024_8` | 8 |
| `F2_2024_full` | 14 |

The table also has `F2_2025_full` and `F2_2026_full`, with 14 races each. None of the season lengths below names them.

::: warning
A career keeps its rounds and its race dates in its save. Keep every row, label and `stat_id` that an earlier version of your add-on added, activities included, and don't renumber them. A saved race date can be lost when its row is gone, and a career with fewer race dates than rounds gets stuck before its last round.
:::

The 2025 and 2026 lists whose name ends in `_full_plus` have three more races than the full ones: `rw_austria_reverse`, `rw_silverstone_reverse`, `rw_zandvoort_reverse` for 2025, and the matching `_26` rows for 2026. The short calendar for 2025 is: `rw_melbourne`, `rw_suzuka`, `rw_bahrain`, `rw_austria`, `rw_silverstone`, `rw_spa_francorchamps`, `rw_monza`, `rw_brazil`, `rw_las_vegas`, `rw_losail`.

## Season lengths

`schedule.dynamic_event_data.default_ui_track_list_data.custom_dynamic_available_track_list_data` connects a season length to a calendar:

| Row | `track_list_name` | `max_num_tracks` | `weekend_to_add_transfer_window` |
|---|---|---|---|
| `F1_2025_Long` | `F1_2025_full` | 24 | 11 |
| `F1_2025_Medium` | `F1_2025_16` | 16 | 8 |
| `F1_2025_Short` | `F1_2025_10` | 10 | -1 |
| `F2_2024_Long` | `F2_2024_full` | 14 | -1 |
| `F2_2024_Medium` | `F2_2024_8` | 8 | -1 |
| `F2_2024_Short` | `F2_2024_3` | 3 | -1 |
| `F1_2026_Long` | `F1_2026_full` | 24 | 11 |
| `F1_2026_Medium` | `F1_2026_16` | 16 | 8 |
| `F1_2026_Short` | `F1_2026_10` | 10 | -1 |

`weekend_to_add_transfer_window` is the weekend for the transfer window during the season, -1 for none. `game_setup_modes` and `seasons` say where a row counts.

## Seasons of a career

`schedule.event_lists.event_list` has one row per career, with ten seasons in the current F1 rows:

| Row | Seasons | First day | Last day |
|---|---|---|---|
| `F1_career_25` | 10 | 19 February 2025 | 21 December 2025 |
| `F1_career_26` | 10 | 11 February 2026 | 21 December 2026 |

All ten seasons have the dates of the first one, so the game probably moves the year on by itself.

The fixed days of the first season, from `schedule.events.fixed_event`:

| Event | `activity` | Date |
|---|---|---|
| `start_season_2025` | `activity_start_season` | 19 February 2025 |
| `end_season_2025` | `activity_end_season` | 21 December 2025 |
| `season_break_2025` | `activity_season_break` | 4 August 2025 |
| `grid_reveal_2025` | `grid_reveal` | 5 March 2025 |
| `car_reveal_2025` | `activity_cutscene_car_reveal` | 26 February 2025 |
| `sliding_scale_refresh` | `sliding_scale_refresh` | 25 June 2025 |
| `start_season_2026` | `activity_start_season` | 11 February 2026 |
| `end_season_2026` | `activity_end_season` | 21 December 2026 |
| `season_break_2026` | `activity_season_break` | 27 July 2026 |
| `grid_reveal_2026` | `grid_reveal` | 25 February 2026 |
| `car_reveal_2026` | `activity_cutscene_car_reveal` | 18 February 2026 |
| `sliding_scale_refresh_26` | `sliding_scale_refresh` | 23 June 2026 |

## Activities

`schedule.activities` has three main kinds of rows: `activity_race_weekend`, `activity_invitational` and `activity_free_time`. A race weekend takes 4 days, an invitational event 1.

The 169 rows of `activity_free_time` are My Team activities. They last 1 to 11 days. By `group`:

| Group | Rows |
|---|---|
| `Event` | 81 |
| `OwnerTraining` | 36 |
| `PreSeason` | 19 |
| `Meeting` | 17 |
| `Advertising` | 7 |
| `Visit` | 4 |
| (empty) | 2 |
| `Tour` | 2 |
| `Training` | 1 |

As an example, the recruitment drive for the corporate staff, `owner_start_recruitmentdrive_corporate`:

| Field | Value |
|---|---|
| `group` | `Advertising` |
| `duration` | `5` |
| `cost_in_my_team` | `25000` |
| `activity_tracks` | `1` |
| `available_at_start` | `True` |
| `repeatable` | `True` |
| `requirement` | `not_pre_season` |
| `in_progress_rewards` | `MediumCorporateGainRateMult` |

`rewards` holds what an activity gives at its end, and `in_progress_rewards` what counts while it runs. `activity_tracks` is probably a bit mask of the parts of the team an activity keeps busy. Going by the labels of the rows, 1 is the owner, 2 engineering, 4 personnel and 8 corporate. A race weekend has 15, so it would block all four.

## Outcomes

`schedule.activity_outcomes` holds results that an activity could name in `outcome`. That field is empty in every activity of the game, so these rows don't seem to be in use. For money, `schedule.activity_outcomes.activity_outcome_cash`:

| Row | `cash_facility_values` | `negative_cash_value` |
|---|---|---|
| `CASH_UP_SMALL` | 10,000 / 12,500 / 15,000 / 20,000 | 0 |
| `CASH_UP_MEDIUM` | 20,000 / 25,000 / 30,000 / 40,000 | 0 |
| `CASH_UP_LARGE` | 30,000 / 37,500 / 45,000 / 60,000 | 0 |
| `CASH_DOWN_LARGE` | 10,000 / 20,000 / 30,000 / 40,000 | -15,000 |
| `CASH_DOWN_SMALL` | 10,000 / 20,000 / 30,000 / 40,000 | -5,000 |
| `CASH_DOWN_SMALLEST` | 10,000 / 20,000 / 30,000 / 40,000 | -2,500 |
| `CASH_DOWN_LARGEST` | 10,000 / 20,000 / 30,000 / 40,000 | -20,000 |
| `CASH_DOWN_MEDIUM` | 10,000 / 20,000 / 30,000 / 40,000 | -10,000 |
| `CASH_DOWN_PRE_SMALL` | 10,000 / 20,000 / 30,000 / 40,000 | -30,000 |
| `CASH_DOWN_PRE_LARGE` | 10,000 / 20,000 / 30,000 / 40,000 | -50,000 |
| `CASH_UP_PRE_LARGE` | 500,000 / 1,000,000 / 1,500,000 / 2,000,000 | 0 |

`cash_facility_values` has four values, probably for the levels 0 to 3 of a facility.

## Example

The race weekend in Austria two days earlier, and an earlier transfer window in the long 2025 season:

```json
{
  "ops": [
    { "op": "set", "select": "schedule.all_track_events.fixed_event[_metadata_=rw_austria].date_time",
      "field": "day", "value": "24" },
    { "op": "set", "select": "schedule.dynamic_event_data.default_ui_track_list_data.custom_dynamic_available_track_list_data[_metadata_=F1_2025_Long]",
      "field": "weekend_to_add_transfer_window", "value": "8" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career](/std/systems/career) for a calendar in your own pack.
- [Driver market tables](/reference/gamedb/driver-market-tables) for the transfers.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
