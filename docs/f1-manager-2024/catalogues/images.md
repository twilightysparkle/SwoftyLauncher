---
title: Image keys
description: The images of F1 Manager 2024 that an image record can replace, by key, such as a track's thumbnail or a team's logo.
---

# Image keys

An [`image`](/f1-manager-2024/registries/image) record names a game image by its key. `<track>` is a [TrackID](/f1-manager-2024/registries/track#ids), 1 to 26 or an id of a track's own, and `<team>` a team's id.

| Key | What it is |
|---|---|
| `track.<track>.minimap.<variant>` | a minimap of the track, an SVG |
| `track.<track>.banner` | the circuit banner, also in the race info panel |
| `track.<track>.background` | the large background of the circuit screens and Create a Season |
| `track.<track>.flag` | the track's country flag. A [`track`](/f1-manager-2024/registries/track) record's slot without one shows the stock flag of its `country`, else its `base` track's |
| `track.<track>.scenario` | the track's scenario image |
| `track.<track>.scenario-deluxe` | the track's scenario image, deluxe edition |
| `team.<team>.logo-small` | the team's small logo |
| `team.<team>.logo` | the team's logo |
| `team.<team>.logo-large` | the team's large logo |
| `staff.<staff>.face` | the face photo of the staff member with that StaffID, wherever the game draws it |
| `staff.<staff>.body` | the body photo of the staff member with that StaffID |

The minimap variants: `small-light`, `small-dark`, `medium`, `large`, `large-dark`, `minimap`, `sectors`, `speed` and `background`.

A record can name a game image by its path instead of a file, for example `{ "game": "TeamLogos/Standard/Ferrari" }` for the game's own emblem; nothing is copied into the addon.

<!-- TODO(docs): from the uicore lane's games/f1_manager_24/core/std/images.js (51356a712: TrackUtil and TeamLogoConfig wrapped by key); the descriptions from notes/TRACKDATA.md. Check the sizes, and regenerate when images.js changes. -->

The game's teams, by id:

```text
1 Ferrari    2 McLaren    3 Red Bull Racing    4 Mercedes AMG Petronas F1    5 Alpine
6 Williams Racing    7 Haas F1    8 AlphaTauri    9 Alfa Romeo Racing    10 Aston Martin
```

These are the names in the game's database, `Teams.TeamName`.

<!-- TODO(docs): confirm the team keys take Teams.TeamID (TeamLogoConfig's ids), and check the names the game shows for 8 and 9 against Teams.TeamNameLocKey. -->
