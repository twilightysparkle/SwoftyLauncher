# Email and interview tables

These tables decide which emails a career sends, when they come, and what the interviewers ask. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## When an email comes

`emails.triggers.trigger_N` has nine rows, one per moment. Each holds `group_N` rows, 197 in all, and a group holds the `messages`:

| Moment | Groups |
|---|---|
| `practice_1` | 29 |
| `practice_2` | 1 |
| `practice_3` | 1 |
| `first_qualifying` | 32 |
| `race` | 5 |
| `post_race` | 60 |
| `new_contract` | 1 |
| `start_day` | 67 |
| `driver_moves_finalised` | 1 |

| Field of a group | Stock values |
|---|---|
| `conditions` | the row of `game_value_conditions.condition_groups.condition_group` that has to be true, such as `email_weather_dry_all` |
| `receiver` | `Driver` in 111 groups, `TeamOwner` in 86 |
| `num_days_cooldown` | 0 in 145 groups, 4000 in 35. The rest are between 14 and 290 |

4000 days are longer than ten years, so such an email should come only once in a career.

## What an email says

A message names texts and people. The 232 rows of `emails.triggers.trigger_N.group_N.messages.message_N` use these values:

| Field | Values |
|---|---|
| `subject`, `message_body` | text keys, such as `lng_email_weather_dry_all_subject` |
| `from_contact` | a row of `emails.contacts.contact_N`. Most used: `marc_priestley` 89, `engineering_facility_head` 52, `elena` 40, `corporate_facility_head` 25, `personnel_facility_head` 19 |
| `attachment` | `none`, or for example `weekend_preview`, `weather_forecast`, `accolade`, `rivalry`, `development_update`, `parts_fitted`, `development_comparison`, `performance_comparison`, `player_ratings`, `team_goals`, `fault_rnd_points_reward`, `failure_rnd_points_reward` |
| `extra2_button` | `none`, `Rivalries`, `DriverGoals`, `Contracts`. `extra1_button` is always `none` |
| `message_importance` | `eLow` 129, `eHigh` 69, `eMedium` 32, `eCritical` 2 |
| `message_deletion` | `onFinishWeekendAndStartSeason` 200, `onStartSeason` 30, `onFinishWeekend` 2 |

A group with several messages has several wordings of the same email.

## Interviews

`press_interviews` holds only the interviews of the story mode and the start of My Team:

| Table | Rows | Contents |
|---|---|---|
| `press_interviews.conversations.conversation_N` | 10 | `story_0` to `story_9`, with their `available_questions` |
| `press_interviews.questions.question_N` | 40 | the text key and the possible `answers` |
| `press_interviews.answers.answer_N` | 117 | the text key, `emotion`, `outcome`, `vo_name` and what locks the answer |
| `press_interviews.conversation_trigger_decisions.conversation_trigger_decision_N` | 10 | which decision starts which conversation |
| `press_interviews.settings.settings_N` | 2 | `career_intro_myTeam` and `story` |

The `outcome` of an answer moves the reputation, the performance or both: one or two entries with a comma between them, each `REPUTATION_` or `PERFORMANCE_`, then `UP_` or `DOWN_`, then `SMALL`, `MEDIUM` or `LARGE`. 39 answers have none. `ui_gated_reason` locks 23 answers until `ui_gated_value` is reached, 12 by `Performance` and 11 by `Reputation`.

| Setting | `career_intro_myTeam` | `story` |
|---|---|---|
| `interviewer` | `will_buxton` | `natalie_pinkham` |
| `question_duration_seconds` | 30 | 30 |
| `min_number_of_questions_in_interview` | 6 | 1 |
| `max_number_of_questions_in_interview` | 6 | 6 |
| `question_selection_method` | `eSequential` | `eSequential` |
| `conversation_occurs_at_track` | off | on |
| `min_percent_answers_refused_for_interviewer_negative_response` | 50 | 50 |

## Example

A minute per question in the story interviews, and the dry-weather email of the first practice for the team owner:

```json
{
  "ops": [
    { "op": "set", "select": "press_interviews.settings.settings[_metadata_=story]",
      "field": "question_duration_seconds", "value": "60" },
    { "op": "set", "select": "emails.triggers.trigger[_metadata_=practice_1].group[_metadata_=weather_dry_all]",
      "field": "receiver", "value": "TeamOwner" }
  ]
}
```

To change only the words, override the text key instead: see [Text](/reference/data/text). Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Contacts](/std/systems/contacts) for senders of your own.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
