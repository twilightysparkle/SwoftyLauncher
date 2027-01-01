# Career hub tables

These tables hold small parts of a career outside the car: the practice the player skips, the activities and the questions of a My Team career, and the buttons of the calendar. An addon changes them with [database operations](/reference/ops/database). The calendar itself is in [Calendar tables](/reference/gamedb/calendar-tables), what an activity gives is in [Team owner tables](/reference/gamedb/owner-tables#rewards).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Results of a skipped practice

`career.quick_practice.QuickPracticeConfig` decides a practice the player doesn't drive. The chance of each choice is in [Contract tables](/reference/gamedb/contract-tables#quick-practice). What a success can bring is in `career.quick_practice.QuickPracticeConfig.Category.Outcome`, with one row per result:

| Choice | Possible results |
|---|---|
| `guaranteed` | `Complete` |
| `low` | `Perfect`; 1 secondary |
| `medium` | `Perfect`; 1 secondary; `Perfect` and 1 secondary; 2 secondary |
| `high` | `Perfect`; 1 secondary; `Perfect` and 1 secondary; 2 secondary |

`main_objective` is how far the programme itself gets, and `num_secondary` the number of secondary objectives. So the sure choice never brings a perfect programme, and only the two riskier ones can bring two secondary objectives. How the game picks one of the rows isn't known. `priority` probably has a part in it: it is 1 for the row of `guaranteed` and 0 for all others.

`career.quick_practice.QuickPracticeConfig.PracticeProgrammeEntry` has the time of a programme, probably in minutes. `time_to_complete` and `time_to_perfect` are equal in every row:

| Time | Programmes |
|---|---|
| 5 | `track_acclimatisation`, `tyre_wear_management`, `qualifying_pace_evaluation`, `fuel_management`, `ers_management` |
| 10 | `race_pace_evaluation` |
| 0 | `free` |

What a programme asks for when the player drives it is in [Practice programme tables](/reference/gamedb/practice-tables).

## Activities of the team

`schedule.activities.activity_free_time` holds the 169 activities of a My Team career. `activity_tracks` is probably a bit mask of the parts of the team that are busy. The labels of the rows suggest what each number stands for:

| `activity_tracks` | Labels start with | Rows |
|---|---|---|
| 1 | `owner_…`, `op_…` | 64 |
| 2 | `engineering_…` | 43 |
| 4 | `personnel_…` | 34 |
| 8 | `corporate_…` | 28 |

No row combines two of them. A race weekend has 15, all four together, and an invitational event has 0. The groups differ in how long an activity lasts and what it costs:

| `group` | `duration` in days | `cost_in_my_team` | `available_at_start` | `repeatable` |
|---|---|---|---|---|
| `Event` | 1 to 10 | 0 to 30,000 | 23 of 81 | 45 of 81 |
| `OwnerTraining` | 2 to 6 | 0 | 0 of 36 | 0 of 36 |
| `PreSeason` | 3 to 11 | 0 to 30,000 | 18 of 19 | 19 of 19 |
| `Meeting` | 3 to 8 | 0 to 25,000 | 1 of 17 | 14 of 17 |
| `Advertising` | 2 to 6 | 0 to 25,000 | 4 of 7 | 6 of 7 |
| `Visit` | 3 | 0 | 0 of 4 | 0 of 4 |
| (empty) | 6 to 10 | 15,000 | 1 of 2 | 2 of 2 |
| `Tour` | 4 | 0 | 0 of 2 | 0 of 2 |
| `Training` | 7 | 0 | 0 of 1 | 0 of 1 |

`requirement` names a [condition](/reference/gamedb/condition-tables#conditions) of `game_value_conditions.conditions`. 88 rows have none. The others:

| `requirement` | Rows |
|---|---|
| `not_pre_season` | 59 |
| `pre_season` | 17 |
| `Not_Konnersport_or_Zenith` | 2 |
| `Pre_Season_And_Custom_Team` | 1 |
| `PODIUM_FINISH_NOT_FIRST` | 1 |
| `WIN` | 1 |

By the labels of the rows, `WIN` belongs to the party after a win and `PODIUM_FINISH_NOT_FIRST` to the one after a second or third place.

`research_boost_departments` and `development_boost_departments` probably say which departments an activity speeds up: 1 for aero, 2 for chassis, 4 for durability, 8 for powertrain and 15 for all four. The amount is in the rewards the row names in `in_progress_rewards`, which are rows of `career.my_team_rewards.reward_definitions.MyTeamModReward`. For the research and development blitzes the field `magnitude` is the same in all four departments:

| Activities | `magnitude` for the time | `magnitude` for the chance of a delay or a failure |
|---|---|---|
| `engineering_start_researchblitz_…_short` | 0.85 | 1.1 |
| `engineering_r7_researchblitz_…_long` | 0.8 | 1.1 |
| `engineering_start_developmentblitz_…_short` | 0.85 | 1.1 |
| `engineering_r7_developmentblitz_…_long` | 0.8 | 1.1 |

These are probably factors: a short one takes 15 % off the time and raises the risk by 10 %.

`outcome` is empty in every activity of the game, and no other table names a row of `schedule.activity_outcomes`. So neither the money there nor the driver statistics in `schedule.activity_outcomes.activity_outcome_driver_stats` seem to be in use. For an activity of your own use `rewards` and `in_progress_rewards`. Whether `outcome` still works isn't known.

## Buttons of the calendar

`schedule.advance_buttons.advance_button` has 39 buttons. `command` is what the button does and `language_string` its text. An activity names its buttons in `main_button` and `additional_buttons`:

| Table | `main_button` | `additional_buttons` |
|---|---|---|
| `schedule.activities.activity_race_weekend` | `enter_race_weekend` | `skip`, `goto_tyre_allocation` |
| `schedule.activities.activity_invitational` | `enter_invitational` | `enter_invitational_2`, `skip` |
| `schedule.activities.activity_free_time` | - | - |

All rows of a table have the same buttons. No other table names a button, so the game probably picks the rest by itself, such as `end_season`, `goto_workforce` or `delay_meeting`. In most rows the label and the command are the same. The exceptions:

| Row | `command` |
|---|---|
| `select_other_team` | `goto_team_select` |
| `renew_sponsor` | `renew_sponsors` |
| `renegotiate_with_driver` | `goto_negotiations` |
| `skip` | `skip_and_advance` |
| `goto_research_area` | `goto_sliding_scale_refresh` |
| `goto_sponsor_negotiation` | `goto_sponsor_contract_negotiation` |
| `goto_sponsor_outcome` | `goto_contract_final_offer` |
| `continue` | `skip_and_advance` |

The commands are probably fixed in the game, so give a new row a `command` that another row already has.

## Questions at the start of My Team

[Team owner tables](/reference/gamedb/owner-tables#background) lists the four questions and their answers. `career.my_team_background.per_team_questions.PerTeamBackgroundQuestions` says which team gets which set: the row `Default` has no `team`, `Konnersport` is for `konnersport` and `Zenith` for `zenith_25`. The questions of these two teams have the same labels with `_Konnersport` or `_Zenith` at the end. All three sets lead to the same outcomes. Only Konnersport has some descriptions of its own, the answers for Zenith are the same as the default ones.

An answer is a row `BackgroundAnswer` inside its question, with a text in `display_name` and `description` and the result in `outcomes`. Other tables look for that result in their field `outcome`:

| Outcome | Table |
|---|---|
| `Professional…` | `career.owner_perks.background_outcomes.OwnerPerkBackgroundOutcome` |
| `…Facility` | `career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcome` |
| `…Development` | `career.career_setup.CareerSetupDataGroup.owner_background_outcomes.RNDBackgroundOutcome` |
| `…InitialCash` | `career.career_setup.CareerSetupDataGroup.owner_background_outcomes.InitialCashBackgroundOutcome`, `career.my_team_facilities.background_outcomes.FacilitiesBackgroundOutcomeCorporateIncome` |

No answer leads to `ProfessionalAllTrades`, although `career.owner_perks.background_outcomes.OwnerPerkBackgroundOutcome` has a row for it. To offer it, an answer would have to name it in `outcomes`.

## Example

In a skipped practice the choice `medium` succeeds as often as `low`, and `guaranteed` brings a perfect programme:

```json
{
  "ops": [
    { "op": "set", "select": "career.quick_practice.QuickPracticeConfig[_metadata_=QuickPracticeConfig].Category[_metadata_=medium]",
      "field": "min_chance", "value": "0.7" },
    { "op": "set", "select": "career.quick_practice.QuickPracticeConfig[_metadata_=QuickPracticeConfig].Category[_metadata_=medium]",
      "field": "max_chance", "value": "0.9" },
    { "op": "set", "select": "career.quick_practice.QuickPracticeConfig[_metadata_=QuickPracticeConfig].Category[_metadata_=guaranteed].Outcome[_metadata_=Outcome]",
      "field": "main_objective", "value": "Perfect" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Calendar tables](/reference/gamedb/calendar-tables) for the days of a season.
- [Resource point tables](/reference/gamedb/resource-point-tables) for the points a practice pays.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
