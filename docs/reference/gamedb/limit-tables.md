# Limits you can change

Many limits of the game are plain values in the database. This page lists the ones with a clear name. An addon changes them with [database operations](/reference/ops/database).

::: warning Not tested in game
None of these values was changed in game for this page. A limit in the database says what the game asks for, not what it can take: a list in the code or on the screen can be shorter than the new value. Raise one limit at a time and test it.
:::

Every value below is the stock value of the shipping database. The paths leave out the row numbers. Where a table has several rows, the value is the range over all of them. A row counts for the whole game, so it also changes the modes your addon doesn't touch.

## Race

| What it limits | Path | Stock |
|---|---|---|
| Speed below which the reset to the track is offered | `pause_menu.reset_to_track.max_speed` | 4.5 |
| Shortest virtual safety car in seconds | `rules.safety_car.logic.conditions.virtual_safety_car_return.min_duration` | 30 |
| Longest virtual safety car in seconds | `rules.safety_car.logic.conditions.virtual_safety_car_return.max_duration` | 90 |
| Race time in seconds | `game_setup.game_setup_modes.game_setup_mode.race_time_limit_in_seconds` | 3,600 to 7,200 |
| Sprint time in seconds | `game_setup.game_setup_modes.game_setup_mode.sprint_time_limit_in_seconds` | 2,700 to 3,600 |
| Speed limit in the pit lane per track | `track_data.game_setup.TrackDataSet.TrackData.TrackPitData.pitSpeedLimit` | 60 to 80 |
| Longest normal pit stop per team | `pit_lane.pit_times.team_pit_times.max_pit_time` | 2.5 to 3 |
| Time lost by a mistake at the pit stop | `pit_crew_training.mistakes.mistake_info.max_time_loss` | 1 to 3 |

The AI strength in the menu goes up to 110. That is `max_value` in the `value_range` of the option `ai_strength`, in `options_system.options.game`. A higher number only helps if the AI has values for it, see [Driver and AI tables](/reference/gamedb/driver-ai-tables).

`game_setup.weekend_options.race_lengths.race_length_option` holds the flashbacks per race length in `flashback_limits`, a list of three: `1,2,3` for 5 laps and `6,9,12` for a full race. The three numbers probably belong to the values `low`, `medium` and `high` of the option `flashbacks`.

The race and sprint times are lists of three equal numbers. The setup mode `f2` has the lower time.

## Practice

| What it limits | Path | Stock |
|---|---|---|
| Passive objectives at once | `practice_programmes_25.passive_objectives.numberOfActiveObjectives` | 3 |
| Discount of a passive objective in percent | `practice_programmes_25.passive_objectives.passive_objective.maximum_discount` | 60 |
| Rewards of a quick practice | `career.quick_practice.QuickPracticeConfig.max_rewards` | 5 |
| Categories of a quick practice | `career.quick_practice.QuickPracticeConfig.max_categories` | 3 |

## Career

| What it limits | Path | Stock |
|---|---|---|
| Level of the team owner | `career.owner_perks.level_and_xp.level_cap` | 20 |
| Level of the driver perks | `personal_development.personal_development_limits.personal_development_limit.max_level` | 3 |
| Relationship level of a specialist | `specialist_manager.specialists.specialist.relationship.levelMax` | 3 |
| Room for staff per facility, before upgrades | `career.my_team_facilities.Facility.base_workforce_capacity` | 60 to 160 |
| Upgrades at the same time, three-level facilities | `facilities.facilities.Facilities.outcomes.SimultaneousDevelopments.max` | -1 to 2 |
| Budget per kind of spending | `bank.budgets.Budget.BudgetPool.cap` | 0 to 100,000,000 |
| Rivalries of a kind at once | `rivals.RivalryTypeData.RivalryTypeData.num_rivalries` | 1 |
| Answers to a department event | `career.department_events.DepartmentEvents.max_event_outcomes` | 2 to 3 |
| Races in a season length | `schedule.dynamic_event_data.default_ui_track_list_data.custom_dynamic_available_track_list_data.max_num_tracks` | 3 to 24 |
| Trophies in the favourites | `trophies.favourite_trophy_count_new` | 15 |

A value of -1 probably means that there is no limit. `bank.budgets.Budget.BudgetPool` has a row per kind of spending, each with a `cap` and the switch `enforce_cap`: `ResearchAndDevelopment` 1,500,000, `Facilities` 4,000,000, `DriverContracts` 100,000,000, `ActivitiesAndDepartmentEvents` 500,000 and `Other` 0.

A higher level often needs more than the limit:

- A specialist has four numbers per perk, one for each of the levels 0 to 3, and four `levelThresholds`. A level 4 needs a fifth number in each list.
- A driver perk has one `level_data` row per level, with its price and its effect. A new level needs a new row.
- The team owner gets one training point per level, and there are 36 perks. With the stock limit of 20 levels an owner can't learn all of them.

## Limits that are not in the database

Some limits are fixed in the code of the game. More rows don't help there, and can crash the game. The known ones are the highest ids per table, 32 entrant lists per setup mode and 32 upgrade types per team. [Database operations](/reference/ops/database#limits-the-build-warns-about) lists them, and [Known limits](/reference/known-limits) has the ones for tracks, cars and memory.

## Example

An owner who can learn every perk, and four passive objectives in practice:

```json
{
  "ops": [
    { "op": "set", "select": "career.owner_perks.level_and_xp",
      "field": "level_cap", "value": "36" },
    { "op": "set", "select": "practice_programmes_25.passive_objectives",
      "field": "numberOfActiveObjectives", "value": "4" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Known limits](/reference/known-limits) for the limits in the code.
- [Career](/std/systems/career) for the switches of a career of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
