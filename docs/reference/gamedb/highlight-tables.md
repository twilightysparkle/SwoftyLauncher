# Race highlight tables

After a race the game shows the highlights. These tables hold which moments it picks, how long a shot is, and the beauty shots of each track. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## What the game looks for

`replay.highlights.ShotMonitors.HighlightShotMonitor_Event` has one row per kind of moment. The times are in seconds:

| Row | `type` | `importance` | `startPadding` | `endPadding` | `maxShotDuration` | `minCameraDuration` | `shotSeparatorDuration` |
|---|---|---|---|---|---|---|---|
| `CarDamageLight` | `LightCollision` | Low | 5 | 5 | 15 | 2 | 5 |
| `CarDamageMedium` | `MediumCollision` | Medium | 5 | 5 | 15 | 2 | 3 |
| `CarDamageHeavy` | `HeavyCollision` | High | 7 | 7 | 20 | 2 | 3 |
| `Overtake` | `Overtake` | Medium | 10 | 5 | 20 | 2 | 3 |
| `SpinOut` | `SpinOut` | High | 6 | 10 | 25 | 2 | 3 |
| `Chase` | `Chase` | Low | 5 | 5 | 15 | 1.75 | 3 |
| `SecondaryDamage` | `SecondaryFocus` | High | 2 | 1.94 | 9.36 | 0.75 | 3 |
| `SecondarySpinOut` | `SecondaryFocus` | High | 2 | 1.94 | 9.36 | 0.75 | 3 |

`startPadding` is the time before the moment, and `endPadding` the time after it. `HighlightShotMonitor_RaceFlow` does the same for the start, the finish and a red flag.

## How interesting a moment is

A moment has a value, and the highest values probably make it into the highlights. For damage it is in `replay.highlights.ShotMonitors.HighlightShotMonitor_Event.InterestValueDamage`:

| Row | `carToCarCollisionInterest` | `carToWorldCollisionInterest` | `rivalMultiplier` |
|---|---|---|---|
| `CarDamageLight` | 2 | 1.5 | 2 |
| `CarDamageMedium` | 2 | 1.8 | 2 |
| `CarDamageHeavy` | 2.1 | 1.95 | 2 |
| `SecondaryDamage` | 5 | 3 | 1 |

In `replay.highlights.ShotMonitors.HighlightShotMonitor_Event.InterestValueOvertake` an overtake by the player has 1 (`playerOvertakeInterestValue`), one against the player 0.5 (`overtakePlayerInterestValue`). In `replay.highlights.ShotMonitors.HighlightShotMonitor_Event.ChaseProperties` a chase needs a gap below `chaseDelta` 1 for `chaseDuration` 3 seconds.

`rivalMultiplier` counts for a moment with the player's rival. `raceProgressMultiplier` is a curve over the race. In the stock rows it is about 1 at the start and at the end, and at most about 1.2 in between. Its format is in [File format](/reference/gamedb/format).

## How many of a kind

`replay.highlights.ShotTypes.HighlightShotType` limits how often a kind comes up:

| Row | `occurenceLimit` |
|---|---|
| `LightCollision` | no limit |
| `MediumCollision` | 2 |
| `HeavyCollision` | 2 |
| `Overtake` | 2 |
| `RaceFlow` | 1 |
| `SpinOut` | 2 |
| `Chase` | 3 |
| `HeroShot` | 2 |
| `DefaultType` | no limit |
| `SecondaryFocus` | 3 |

The field `limitOccurences` switches the limit on.

## Beauty shots per track

`replay.highlights.HeroShots.TrackName` has 313 shots for 38 tracks. Such a shot shows the track, not a moment. A row names a camera of the track, such as `hero_cam_01`, with its `importance`, its `interestValue` and `speedFactor`, probably the speed of the replay, so that 0.2 is slow motion.

| `importance` | Shots |
|---|---|
| `Medium` | 263 |
| `Mandatory` | 38 |
| `High` | 8 |
| `Low` | 4 |

A track of your own has no row here, so by this table it gets no beauty shots. It probably needs a row with its code and cameras of the same names in the track's files.

## Example

More overtakes in the highlights:

```json
{
  "ops": [
    { "op": "set", "select": "replay.highlights.ShotTypes.HighlightShotType[_metadata_=Overtake]",
      "field": "occurenceLimit", "value": "5" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Tracks](/std/systems/tracks) for a track of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
