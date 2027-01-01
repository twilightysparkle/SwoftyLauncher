# Story mode tables

These tables hold the story mode: its chapters, the races with their objectives, and the rules that steer a race so that it fits the story. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A row can't bring a new scene, voice or screen: those are files of the game. The tables show how the game steers a scripted race.

## Stories and chapters

`story_mode.StoryModeSaga` has one row per story:

| Story | Chapters | Races |
|---|---|---|
| `BrakingPoint` | 16 | 21 |
| `Zenith` | 7 | 7 |

A chapter is a row `story_mode.StoryModeSaga.config.StoryModeContentConfig.chapters.ChapterContent`. It holds races (`EventContent`) and visits (`HubContent`), the parts between two races. `story_mode.StoryModeSaga.config.StoryModeWeekendSetup` has the entrant list and the setup mode of a story weekend.

## A race

| Field of `EventContent` | What it says |
|---|---|
| `race_start_time_of_day` | Time of the day, with `race_start_override_time_of_day` |
| `weather_filename` | File with the weather |
| `pre_event_cinematic` | Scene before the race |
| `mid_event_cinematic` | Scene in the race |
| `post_event_cinematic` | Scene after the race |
| `mid_race_cinematic_lap_progress` | When the scene in the race comes |
| `enable_safety_car` | Whether the safety car can come |
| `skip_podium` | No podium |
| `interview` | An interview after the race |

## Objectives

A race has a table per kind of objective. The counts include the bonus objectives, which are in `story_mode.StoryModeSaga.bonus_objectives`:

| Table | Rows | Fields of its own |
|---|---|---|
| `StoryModeObjectiveFinishPosition` | 23 | `min_finish_position`, `require_fastest_lap` |
| `StoryModeObjectiveDistanceToDriver` | 10 | `condition`, `direction`, `distance`, `driver`, `max_lap` |
| `StoryModeObjectiveReachProgress` | 7 | `lap`, `progress` |
| `StoryModeObjectiveAchieveLapTime` | 5 | `disable_when_pitting` |
| `StoryModeObjectivePitStop` | 5 | `should_pass_when_entering_pit_lane`, `should_serve_drivethrough_penalty`, `show_pit_lane_racing_line` |
| `StoryModeObjectiveAchievePosition` | 4 | - |
| `StoryModeObjectiveFinishAboveDrivers` | 4 | `drivers` |
| `StoryModeObjectiveFinishRace` | 3 | - |
| `StoryModeObjectiveHoldOnToPosition` | 1 | `driver`, `max_time`, `position`, `target_distance` |
| `StoryModeObjectivePreventOvertake` | 1 | `driver`, `max_time` |

They also share fields such as `order`, `hud_string` (the text on the screen), `display_delay` and `reward_attribute_value`. `triggers_mid_event_cutscene` starts the scene in the race when the objective is done.

## What steers a race

A modifier changes the race while its condition is true:

| Table | Rows | What it does | Fields |
|---|---|---|---|
| `EventModifierAIDifficulty` | 202 | Sets the AI strength of a driver | `ai_level`, `drivers`, `vehicle_mass` |
| `EventModifierDistanceBasedAIDifficulty` | 55 | AI strength by the distance to a driver | `difficulty_at_max_distance`, `difficulty_at_min_distance`, `driver`, `max_distance`, `min_distance`, `vehicle_mass_at_max_distance`, `vehicle_mass_at_min_distance` |
| `EventModifierVOLine` | 40 | Plays a voice line | `trigger_once`, `vo_line` |
| `EventModifierDisableDamage` | 13 | No damage | `drivers`, `restrict_damage_option` |
| `EventModifierDisableDisqualifications` | 11 | No disqualification | `drivers` |
| `EventModifierKeepInGarage` | 10 | Drivers stay in the garage | `drivers` |
| `EventModifierDisableRulesAndFlags` | 2 | No rules and flags | - |
| `EventModifierEnableImmersivePitstop` | 2 | Immersive pit stop | - |
| `EventModifierSimplifiedSurfaceType` | 2 | Simple surface off the track | - |
| `EventModifierEnableAutoReset` | 1 | Automatic reset | `drivers` |
| `EventModifierForceDrivethrough` | 1 | Forces a drive-through | - |
| `EventModifierWetnessGripScale` | 1 | Grip on a wet track | `drivers`, `wetness_grip_scale` |

`ai_level` is a list of four numbers, probably one per difficulty of the story.

The conditions are tables inside a modifier:

| Table | Rows | When | Fields |
|---|---|---|---|
| `EventModifierConditionObjectiveCompleted` | 113 | Before or after an objective is done, by `condition` | `condition`, `delay`, `objective_index` |
| `EventModifierConditionProgressReached` | 86 | Before or after a share of the race, by `condition` | `condition`, `progress` |
| `EventModifierConditionProximityToDriver` | 56 | A driver is close or far, by `condition` | `condition`, `direction`, `distance`, `driver` |
| `EventModifierConditionElapsedTime` | 23 | A time has passed | `time` |
| `EventModifierConditionAfterMidRaceCutscene` | 12 | After the scene in the race | `delay` |

A modifier without a condition probably counts for the whole race.

## Example

A weaker rival in one race:

```json
{
  "ops": [
    { "op": "set", "select": "story_mode.StoryModeSaga[_metadata_=BrakingPoint].config.StoryModeContentConfig[_metadata_=StoryModeContentConfig].chapters.ChapterContent[_metadata_=Chapter 1].EventContent[_metadata_=Event_Aiden].EventModifierAIDifficulty[_metadata_=EventModifierAIDifficulty - Sai after rolling start]",
      "field": "ai_level", "value": "20,30,50,80" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for what an AI strength does.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
