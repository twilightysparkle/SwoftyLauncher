---
title: race.rules
description: A race.rules record changes the sporting rules the race sim runs under inside careers of one career type, such as no DRS and no ERS for a pre-2011 season.
---

# race.rules

A `race.rules` record sets the rules a race runs under inside careers of one [career type](/f1-manager-2024/registries/career). It is a runtime record: it applies in game while a career of that type is active, and is put back when the player goes back to the menu or loads another career. A stock career never sees it.

The key is the career type's key, and `when.career` names the type.

```json [registry/rules.json]
{
  "records": [
    {
      "registry": "race.rules",
      "key": "2008",
      "when": { "career": "2008" },
      "data": { "drs": false, "ers": false }
    }
  ]
}
```

| Field | | What it does |
|---|---|---|
| `drs` | optional | `false`: DRS never opens for any car, in any session |
| `ers` | optional | `false`: no car deploys or harvests ERS, the player's and the AI's alike |
| `when` | | `career` names the career type (a key of the same addon, a full `<addon id>/<key>`, or a list) |

A rule left out stays as the game has it. There is no setting for the player: the season simply races under its rules.

An addon that ships a `race.rules` record lists `"native": ["race.rules"]` in its `swofty.json`. Without it the build warns and the rules don't apply.

## How it works

`race.rules` is a [std-native capability](/f1-manager-2024/std/native). It writes through reflection on the race sim's own objects, on the engine tick, and keeps them while the rules are set:

- DRS: the track component's DRS detection, start and end arrays are emptied, and the race control data asset's wet-track DRS limit is put below zero.
- ERS: the sim data asset's ERS acceleration multiplier is made equal to the one without deployment, and the battery charge and deploy rates are zero. The ERS units don't wear in a race. In a session you let the game simulate they wear about 0.005 % a lap, which is almost nothing: the game needs some wear to work out how many laps a car can do. `SWOFTY_F1M_ERS_WEAR=off` in the game's environment leaves that wear to the game. ERS units count towards no season limit either, so a new unit brings no grid penalty and no warning of one before a session; engines and gearboxes keep their limits. The `hello` of a game that does this has `race.rules.ers_limit`; `SWOFTY_F1M_ERS_LIMIT=off` in the game's environment leaves the ERS penalties to the game.

A stock value is put back only into the object it was read from: an object the game has freed, or whose memory now holds something else, is left alone.

The restore writes the recorded stock bytes back. A game build whose object array is not known runs stock.
