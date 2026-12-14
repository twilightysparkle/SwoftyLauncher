---
title: colour
description: A colour record sets the colours of one of F1 Manager 2024's team slots, such as the team colour in the standings, the timing tower and the team select tiles.
---

# colour

A `colour` record sets the colours of a stock team slot while it applies. Its key is `team.<TeamID>`, the stock TeamID 1-10.

```json [registry/colours.json]
{
  "records": [
    {
      "registry": "colour",
      "key": "team.10",
      "data": { "primary": "#F596C8", "fanfare1": "#F596C8", "fanfare2": "#FFFFFF", "when": { "career": "2020" } }
    }
  ]
}
```

- **`primary`**: the team's main colour, as `#RRGGBB`. Stripes, tiles, row gradients and indicators use it.
- **`fanfare1`**: the main colour of the fanfare, championship and new-season screens. It defaults to `primary`.
- **`fanfare2`**: the accent colour of those screens. It defaults to `fanfare1`.
- The std sets the game's own variables for the slot on every screen that shows teams, and puts the stock colours back when the record stops applying.
- **`when`**: `{ "option", "is" | "not" }` applies the record while one of the addon's own options matches, live as the player changes it.
- A record with `when.career` changes the colours only inside careers of that [career type](/f1-manager-2024/registries/career).
- A record whose key isn't `team.<TeamID>`, or whose `primary`, `fanfare1` or `fanfare2` isn't `#RRGGBB`, is left out and the core logs it.
- Two records on one key are a [conflict](/f1-manager-2024/std/conflicts), unless their careers can't both be active.
