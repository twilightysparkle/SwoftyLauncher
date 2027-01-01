# Invitational event tables

These tables hold the invitational events: the short challenges that a career offers between two races, such as a drift event or a duel. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Three sets

| Table | What it holds | Events | Rounds |
|---|---|---|---|
| `invitational_events.Invitationals` | The career events | 40 | 120 |
| `invitational_events.ClassicInvitationals` | Older events with classic cars | 12 | 36 |
| `invitational_events.DeluxeInvitationals` | Older events with Prost and Senna | 8 | 24 |

`invitational_events.InvitationalGroup` names the set for the career: `Invitationals`. The career calendar names the events in `schedule.activities.activity_invitational`, in the field `invitational_events`.

An event is a row of `invitational_events.Invitationals.Championships.InvitationalEventChampionship`, with its picture, its texts and the player's driver. Its rounds are rows of `invitational_events.Invitationals.Rounds.Round`, one per difficulty. The other two sets are built the same way.

## Kinds of events

The field `race_ruleset` of a round is the kind of event. The numbers are rounds:

| `race_ruleset` | `Invitationals` | `ClassicInvitationals` | `DeluxeInvitationals` |
|---|---|---|---|
| `AutocrossChallenge` | 21 | 0 | 0 |
| `AverageSpeedChallenge` | 30 | 0 | 0 |
| `CheckpointChallenge` | 9 | 9 | 6 |
| `DriftChallenge` | 27 | 0 | 0 |
| `OvertakeChallenge` | 0 | 9 | 6 |
| `PursuitChallenge` | 0 | 9 | 6 |
| `RivalDuelChallenge` | 21 | 0 | 0 |
| `TimeAttack` | 12 | 9 | 6 |

## The events of the career

`time_limit` per difficulty. The names are those of the rounds. `32_time_attack_austra` and `44_average_speed_monza` are no events of their own: by track and kind they belong to `32_time_attack_austria` and `44_average_speed_melbourne`.

| Event | Track | `race_ruleset` | Easy | Medium | Hard |
|---|---|---|---|---|---|
| `02_checkpoint_netherlands` | `zandvoort` | `CheckpointChallenge` | 60 | 60 | 60 |
| `04_time_attack_japan` | `suzuka` | `TimeAttack` | 320 | 295 | 285 |
| `09_autocross_austria` | `austria` | `AutocrossChallenge` | 360 | 360 | 360 |
| `10_average_speed_silverstone` | `silverstone` | `AverageSpeedChallenge` | 65 | 58 | 53 |
| `13_average_speed_mexico` | `mexico` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `14_average_speed_hungary` | `hungaroring` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `15_autocross_singapore` | `singapore` | `AutocrossChallenge` | 360 | 360 | 360 |
| `16_rival_duel_baku` | `baku` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `17_rival_duel_zandvoort` | `zandvoort` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `18_rival_duel_abu_dhabi` | `abu_dhabi` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `19_rival_duel_monza` | `monza` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `20_rival_duel_paul_ricard` | `paul_ricard` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `21_drift_catalunya` | `catalunya` | `DriftChallenge` | 180 | 180 | 180 |
| `22_drift_singapore` | `singapore` | `DriftChallenge` | 180 | 180 | 180 |
| `23_drift_abu_dhabi` | `abu_dhabi` | `DriftChallenge` | 180 | 180 | 180 |
| `24_drift_brazil` | `brazil` | `DriftChallenge` | 180 | 180 | 180 |
| `25_drift_COTA` | `texas` | `DriftChallenge` | 180 | 180 | 180 |
| `26_drift_hungary` | `hungaroring` | `DriftChallenge` | 180 | 180 | 180 |
| `27_drift_suzuka` | `suzuka` | `DriftChallenge` | 180 | 180 | 180 |
| `31_rival_duel_canada` | `montreal` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `32_time_attack_austria` | `austria` | `TimeAttack` | 245 | 228 | - |
| `32_time_attack_austra` | `austria` | `TimeAttack` | - | - | 214 |
| `33_checkpoint_imola` | `imola` | `CheckpointChallenge` | 60 | 60 | 60 |
| `35_average_speed_brazil` | `brazil` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `36_average_speed_imola` | `imola` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `37_autocross_catalunya` | `catalunya` | `AutocrossChallenge` | 360 | 360 | 360 |
| `39_autocross_silverstone` | `silverstone` | `AutocrossChallenge` | 360 | 360 | 360 |
| `40_autocross_mexico` | `mexico` | `AutocrossChallenge` | 360 | 360 | 360 |
| `41_average_speed_spa` | `spa_francorchamps` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `42_average_speed_jeddah` | `jeddah` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `43_average_speed_monza` | `monza` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `44_average_speed_melbourne` | `melbourne` | `AverageSpeedChallenge` | 65 | - | - |
| `44_average_speed_monza` | `melbourne` | `AverageSpeedChallenge` | - | 65 | 65 |
| `45_average_speed_baku` | `baku` | `AverageSpeedChallenge` | 65 | 65 | 65 |
| `46_rival_duel_spa` | `spa_francorchamps` | `RivalDuelChallenge` | 7200 | 7200 | 7200 |
| `47_drift_jeddah` | `jeddah` | `DriftChallenge` | 180 | 180 | 180 |
| `48_drift_melbourne` | `melbourne` | `DriftChallenge` | 180 | 180 | 180 |
| `49_time_attack_COTA` | `texas` | `TimeAttack` | 345 | 322 | 305 |
| `50_checkpoint_paul_ricard` | `paul_ricard` | `CheckpointChallenge` | 60 | 60 | 60 |
| `51_autocross_canada` | `montreal` | `AutocrossChallenge` | 360 | 360 | 360 |
| `52_autocross_miami` | `miami` | `AutocrossChallenge` | 360 | 360 | 360 |
| `53_time_attack_miami` | `miami` | `TimeAttack` | 308 | 288 | 268 |

The limit is probably in seconds. What it does outside a time attack has not been checked.

A round also holds its `weather`, `time_of_day`, `race_length` and the settings it forces, such as `raceStarts` or `cornerCuttingMode`.

## Settings per kind

These tables are inside a round. The values are the range over all rounds of the career:

| Table | Field | Stock | What it says |
|---|---|---|---|
| `Autocross_Settings` | `num_laps` | 1 | Laps |
| `Autocross_Settings` | `hit_cone_time_added` | 5 | Seconds for a cone |
| `Autocross_Settings` | `missed_gate_time_added` | 10 | Seconds for a missed gate |
| `Autocross_Settings` | `num_gates_visible` | 4 | Gates in view |
| `AverageSpeed_Settings` | `num_laps` | 3 | Laps |
| `AverageSpeed_Settings` | `rolling_start_override_speed` | 10 to 50 | Speed at the start |
| `Drift_Settings` | `score_multiplier` | 0.2 | Factor on the score |
| `Drift_Settings` | `angle_score_weighting` | 1 | Weight of the angle |
| `Drift_Settings` | `speed_score_weighting` | 1.5 | Weight of the speed |
| `RivalDuelSettings` | `num_rounds_for_completion` | 3 | Rounds |

`CheckpointGenerator` places the gates of a checkpoint event:

| Field | Stock |
|---|---|
| `time_between_checkpoints` | 20 |
| `min_time` | -10 |
| `max_time` | 0 |
| `checkpoints_between_min_and_max_time` | 10 |

## Example

A longer time limit for the easy round of one event:

```json
{
  "ops": [
    { "op": "set", "select": "invitational_events.Invitationals.Rounds.Round[_metadata_=02_checkpoint_netherlands_easy]",
      "field": "time_limit", "value": "70" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Race tables](/reference/gamedb/race-tables) for the rules of a normal race.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
