# Department event tables

These tables hold the events that a career team's departments bring to the player: a problem or an offer, up to four answers, and what follows. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Which events a career uses

`career.department_events.DepartmentEventsSelection` names the event sets and the random numbers of a career:

| Row | `department_events` | `random_parameters` |
|---|---|---|
| `current_department_events_selection` | `2022_Common`, `2022_MyTeam`, `2022_Driver` | - |
| `MyTeam` | `2022_Common`, `2022_MyTeam` | `2022_MyTeam` |
| `Driver` | `2022_Common`, `2022_Driver` | `2022_Driver` |
| `StoryMode` | `2023_Story` | - |

The sets themselves are rows of `career.department_events.DepartmentEvents`:

| Set | Events | `min_event_outcomes` | `max_event_outcomes` | `follow_up_events_allowed` | `exit_delay` |
|---|---|---|---|---|---|
| `2021` | 0 | 2 | 2 | false | 0.25 |
| `2022_Common` | 0 | 1 | 3 | true | 0.25 |
| `2022_MyTeam` | 345 | 1 | 3 | true | 0.25 |
| `2022_Driver` | 50 | 1 | 3 | true | 0.25 |
| `2023_Story` | 115 | 1 | 3 | true | 4 |

Career add-ons can bring new events without touching these rows, see [Career content](/reference/std/career-content).

## How often an event comes

`career.department_events.event_random_parameters.EventRandomParameters.CumulativeRandomParameters` holds the chance:

| Set | Row | `base_probability` | `probability_increment` | `min_cycles_between_procs` | `max_cycles_between_procs` |
|---|---|---|---|---|---|
| `2022_MyTeam` | `RareEventCumulativeRandomParameters` | 0.05 | 0.1 | 20 | 25 |
| `2022_MyTeam` | `ReducedEventTriggerCumulativeRandomParameters` | 0.025 | 0.005 | 25 | 40 |
| `2022_MyTeam` | `DefaultEventTriggerCumulativeRandomParameters` | 0.05 | 0.0005 | 20 | 25 |
| `2022_MyTeam` | `IncreasedEventTriggerCumulativeRandomParameters` | 0.1 | 0.05 | 5 | 10 |
| `2022_Driver` | `RareEventCumulativeRandomParameters` | 0.05 | 0.1 | 20 | 25 |
| `2022_Driver` | `ReducedEventTriggerCumulativeRandomParameters` | 0.01 | 0.005 | 25 | 40 |
| `2022_Driver` | `DefaultEventTriggerCumulativeRandomParameters` | 0.01 | 0.0005 | 20 | 25 |
| `2022_Driver` | `IncreasedEventTriggerCumulativeRandomParameters` | 0.01 | 0.0005 | 5 | 10 |

By the names a chance starts at `base_probability` and grows by `probability_increment` until an event comes. The minimum is probably the shortest pause, and after the maximum an event probably comes for sure.

The rows `Reduced…`, `Default…` and `Increased…` probably belong to the career option `department_event_frequency`. The row `RareEvent…` probably belongs to events with `rarity` `Rare`.

## Events

An event is a row of `career.department_events.DepartmentEvents.department_event_groups.DepartmentEventGroup.events.DepartmentEvent`. Most groups hold one story with all of its parts, but `MyTeamV2` alone has 192 events and `SponsorDiscovery` 83. This is `deptevent2_DataProtection`:

| Field | Value |
|---|---|
| `type` | `Standard` |
| `facility` | `Engineering` |
| `rarity` | `Rare` |
| `cooldown` | `200` |
| `trigger_after_days` | `0` |
| `only_once` | `False` |
| `outcomes` | `outcome_DataProtection_Path01`, `outcome_DataProtection_Path02` |

The 510 events by facility:

| `facility` | Events |
|---|---|
| `Engineering` | 278 |
| `Corporate` | 155 |
| `Personnel` | 77 |

By kind:

| `type` | Events |
|---|---|
| `Standard` | 264 |
| `BranchedContinuation` | 128 |
| `SponsorDiscovery` | 83 |
| `Milestone` | 13 |
| `Story` | 12 |
| `FacilityRequest` | 10 |

By rarity:

| `rarity` | Events |
|---|---|
| `Common` | 500 |
| `Rare` | 10 |

`cooldown` is 200 for most events, probably in days. `ui_view` is `NoButtons` for 299 events with one answer or none, such as the endings of a story, and `PressInterview` for questions from the press.

## Outcomes and follow-ups

A group has three more tables:

| Table | What it holds |
|---|---|
| `career.department_events.DepartmentEvents.department_event_groups.DepartmentEventGroup.outcomes.Outcome` | The answers the player can choose, with their text |
| `career.department_events.DepartmentEvents.department_event_groups.DepartmentEventGroup.follow_up_event_triggers.FollowUpEventTrigger` | The next event after an answer, its chance and the days until then |
| `career.department_events.DepartmentEvents.department_event_groups.DepartmentEventGroup.trigger_outcome_event_pairs.TriggerOutcomeEventPair` | Pairs of an answer and, in most rows, the follow-up from the table above that it belongs to |

The first follow-ups of `deptevent2_DataProtection`:

| Next event | After the answer | `percent_chance` | `target_days` |
|---|---|---|---|
| `deptevent2_DataProtection` | - | 100 | 1 |
| `deptevent2_DataProtection_Path01_end01` | `outcome_DataProtection_Path01` | 50 | 14 |
| `deptevent2_DataProtection_Path01_end02` | `outcome_DataProtection_Path01` | 50 | 14 |
| `deptevent2_DataProtection_Path02_end01` | `outcome_DataProtection_Path02` | 20 | 14 |

Two rows with the same answer and 50 % each are two possible endings.

## Example

A higher chance and a shorter pause in a My Team career with the default setting:

```json
{
  "ops": [
    { "op": "set", "select": "career.department_events.event_random_parameters.EventRandomParameters[_metadata_=2022_MyTeam].CumulativeRandomParameters[_metadata_=DefaultEventTriggerCumulativeRandomParameters]",
      "field": "base_probability", "value": "0.1" },
    { "op": "set", "select": "career.department_events.event_random_parameters.EventRandomParameters[_metadata_=2022_MyTeam].CumulativeRandomParameters[_metadata_=DefaultEventTriggerCumulativeRandomParameters]",
      "field": "min_cycles_between_procs", "value": "10" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career content](/reference/std/career-content) for events of your own.
- [Email and interview tables](/reference/gamedb/email-interview-tables) for the career's mails.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
