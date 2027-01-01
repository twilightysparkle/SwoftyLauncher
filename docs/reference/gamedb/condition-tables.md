# Condition tables

The career asks conditions all the time: was the last race wet, did the driver win, is this the first season? Emails, interviews and events only come when their conditions are true. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## How it fits together

1. A **game value** is something the game can measure, such as a race result.
2. A **condition** compares a game value with a fixed value.
3. A **condition group** joins several conditions. An email, an interview question or a department event names a group in a field such as `condition_group`.

All of them are in `game_value_conditions`.

## Conditions

`game_value_conditions.conditions` has one table per type of value:

| Table | Rows | What it compares |
|---|---|---|
| `condition_bool` | 571 | Yes or no |
| `condition_float` | 90 | A number |
| `condition_int` | 77 | A whole number |
| `condition_logical_operation` | 145 | Two other conditions |
| `condition_uint` | 265 | A whole number, never negative |

`Weather_Race_Is_Dry` is an example:

| Field | Value |
|---|---|
| `game_value` | `weather_race_dry` |
| `operator` | `Equal` |
| `parameter` | `True` |
| `remember_until` | `Weekend_Ended` |
| `systems` | `Emails` |

A `condition_logical_operation` joins two conditions by name. `FIRST_PRACTICE_SESSION_OF_CAREER`:

| Field | Value |
|---|---|
| `operand_a` | `Career_Weekend_0` |
| `operator` | `And` |
| `operand_b` | `FIRST_PRACTICE_SESSION` |
| `remember_until` | `Next_Session` |
| `systems` | `Press` |

The operators the game uses:

| `operator` | Conditions |
|---|---|
| `Equal` | 770 |
| `And` | 97 |
| `Greater Or Equal` | 74 |
| `Greater` | 60 |
| `Less or Equal` | 55 |
| `Or` | 42 |
| `Less` | 41 |
| `Not Equal` | 3 |
| `Not` | 3 |
| `Xor` | 3 |

`remember_until` says how long a condition stays true once it was:

| `remember_until` | Conditions |
|---|---|
| `Next_Session` | 683 |
| `Dont_Remember` | 295 |
| `Weekend_Ended` | 81 |
| `Season_Ended` | 33 |
| `Career_Ended` | 26 |
| `Qualifying_Ended` | 14 |
| `Race_Ended` | 12 |
| `Practice_Ended` | 4 |

`systems` says which part of the game asks it:

| `systems` | Conditions |
|---|---|
| `Press` | 737 |
| `Emails` | 181 |
| `Both` | 181 |
| (empty) | 49 |

## Condition groups

`game_value_conditions.condition_groups.condition_group` has 504 rows, and `game_value_conditions.condition_groups.story.condition_group` another 198 for the story mode. A group has four lists of condition names:

| Field | The group passes when |
|---|---|
| `pass_all_conditions` | all of these are true |
| `pass_any_conditions` | at least one of these is true |
| `fail_all_conditions` | not all of these are true |
| `fail_any_conditions` | none of these is true |

The table follows from the field names. An empty list asks nothing. `email_p1_tutorial_reminder`, for example:

| Field | Value |
|---|---|
| `pass_all_conditions` | `season_one` |
| `pass_any_conditions` | `Weekend_5`, `Weekend_0`, `Weekend_2` |
| `fail_all_conditions` | `watched_tutorials` |

## Decisions

`game_value_conditions.decisions.decision` weighs several conditions. Each `game_value_conditions.decisions.contributions.decision_contribution` adds a number when its condition is true (`when_true`) or false (`when_false`). The sum is compared with `positive_threshold` and `negative_threshold`. The game uses it to decide whether a press interview comes.

## Game values

A condition asks for a value by name, and the values are the rows of `game_value_conditions.game_values`. The table of a row is its kind, and its fields say what exactly it measures. This list has the 69 kinds whose names are known. 253 of the 1003 conditions that compare a value ask for one that isn't in it:

| Table | Rows | Fields |
|---|---|---|
| `game_value_accolade_completed` | 12 | `accolade_category` |
| `game_value_bank_balance` | 2 | `account_type` |
| `game_value_bonus_objective_status` | 12 | `bonus_objective_name`, `bonus_objective_status` |
| `game_value_bool` | 35 | - |
| `game_value_career_type` | 4 | `career_type` |
| `game_value_constructor_championship_points` | 2 | `remember_until` |
| `game_value_days_since_driver_status` | 29 | `check_type`, `driver_status`, `specific_driver`, `team_type` |
| `game_value_days_since_last_press_interview` | 2 | `character_name` |
| `game_value_days_since_upgrade_unlocked_by_facility` | 4 | `upgrade_department` |
| `game_value_department_event_outcome_chosen` | 164 | `event_id`, `outcome_id` |
| `game_value_department_morale` | 4 | `department` |
| `game_value_distance_driven` | 2 | `remember_until` |
| `game_value_driver_at_home_grand_prix` | 2 | `check_type` |
| `game_value_driver_market_ai_approaches` | 2 | `ai_approach`, `day_offset` |
| `game_value_driver_market_meeting_status` | 5 | `day_offset`, `driver_market_meeting_status`, `rumour_triggered` |
| `game_value_driver_on_team` | 2 | `time_frame` |
| `game_value_driver_standings_championship_secured` | 2 | `weekend_offset` |
| `game_value_driver_standings_position` | 2 | `check_type` |
| `game_value_engine_supplier` | 4 | `supplier` |
| `game_value_expected_finish_position_type` | 2 | `expected_finish_position_type` |
| `game_value_facilities_days_since_upgrade` | 4 | `facility`, `upgrade_type` |
| `game_value_facilities_number_of_upgrades_over_race_weekends` | 8 | `facility`, `upgrade_type` |
| `game_value_facility_development_level` | 4 | `facility` |
| `game_value_facility_workforce` | 6 | `calc_as_percent`, `facility` |
| `game_value_float` | 7 | - |
| `game_value_int` | 15 | - |
| `game_value_is_fastest_in_sector` | 3 | `sector` |
| `game_value_laps_driven_until` | 2 | `remember_until` |
| `game_value_max_simultaneous_upgrades_in_department` | 4 | `department` |
| `game_value_morale_change_since_weekend_began` | 4 | `department` |
| `game_value_my_team_background_outcome` | 9 | `background_outcome` |
| `game_value_my_team_entry_status` | 3 | `my_team_entry_status` |
| `game_value_my_team_facility_phase` | 3 | `facility_type` |
| `game_value_my_team_facility_workforce` | 2 | `facility_type`, `workforce_type` |
| `game_value_num_penalties` | 18 | `during`, `infringement_types`, `other_vehicle_types`, `penalty_types` |
| `game_value_overtakes` | 3 | `check_type`, `during`, `overtake_type` |
| `game_value_parts_base` | 3 | `during`, `upgrade_status` |
| `game_value_player_rating_performance` | 4 | `performance_type` |
| `game_value_podium_finishes` | 4 | `check_type`, `remember_until` |
| `game_value_pole_positions` | 2 | `remember_until` |
| `game_value_position_delta_to_expected_position` | 4 | `race_format`, `weekend_offset` |
| `game_value_practice_programmes_completed` | 3 | `min_score`, `value` |
| `game_value_press_interview_answer_given` | 161 | `answer_id`, `type` |
| `game_value_press_interview_question_answered` | 8 | `question_id`, `type` |
| `game_value_race_format` | 2 | `race_format` |
| `game_value_regulation_change_rumour_just_started` | 4 | `department` |
| `game_value_session_id` | 14 | `session_id` |
| `game_value_session_result_status` | 6 | `check_type`, `status_type` |
| `game_value_session_type` | 3 | `session_type` |
| `game_value_significant_damage` | 2 | `damage_taken` |
| `game_value_specialist_achieved_new_highest_relationship_level_in_weekend` | 3 | `specialistLevel` |
| `game_value_specialist_objectives_completed` | 7 | `specialist_type`, `use_cumulative_instead` |
| `game_value_specialist_unlocked_level` | 2 | `all_specialists` |
| `game_value_specific_driver_position` | 5 | `driver`, `weekend_offset` |
| `game_value_specific_team` | 7 | `team` |
| `game_value_sponsor_for_num_race_weekends` | 4 | `num_race_weekends`, `sponsor_type` |
| `game_value_sponsor_goal_completed` | 3 | `completed_type`, `goals` |
| `game_value_state_active` | 2 | `state_names`, `state_search_type` |
| `game_value_team_accolade_completed` | 5 | `accolade_category` |
| `game_value_team_breached_cost_cap` | 2 | `season_offset` |
| `game_value_title_sponsor_core_value` | 3 | `core_value` |
| `game_value_track_continent` | 3 | `continent` |
| `game_value_track_performance_type` | 3 | `performanceType` |
| `game_value_track_tyre_wear` | 3 | `tyre_wear` |
| `game_value_uint` | 38 | - |
| `game_value_upgrades_in_progress_in_department` | 4 | `department` |
| `game_value_vehicle_position` | 5 | `check_type`, `race_session`, `session_type` |
| `game_value_weekend_format` | 2 | `weekend_format`, `weekend_index` |
| `game_value_xp_decay_rate` | 5 | `decay_value`, `round_xp`, `statistic` |

A new row of a known kind can ask for something new, such as another driver. A new kind needs code in the game.

## Example

`Completed_Parts_Found` is true from one finished part on. This makes it two:

```json
{
  "ops": [
    { "op": "set", "select": "game_value_conditions.conditions.condition_uint[_metadata_=Completed_Parts_Found]",
      "field": "parameter", "value": "1" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Email and interview tables](/reference/gamedb/email-interview-tables) for the mails and questions that use them.
- [Career content](/reference/std/career-content) for your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
