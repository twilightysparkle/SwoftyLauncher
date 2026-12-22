---
title: car.data
description: A car.data record is the table a season's car data assets are made from, on the player's PC and from the player's own game.
---

# car.data

A `car.data` record lets a season addon use the game's car data assets without shipping them. The game's car data asset, team materials and part assets name the 2024 rigs, bodies and liveries. They are the game's own files, so an addon never carries a copy. The record is only the table of which stock team becomes which season team. When the player presses Play, the build copies the player's own assets under the season's names (`/Game/Swofty/Seasons/<year>/Cars/...`) into a container of its own, `zzzz_swofty_looks<year>_P`. Only names change.

```json [registry/car-data.json]
{
  "records": [
    {
      "registry": "car.data",
      "key": "2022",
      "data": {
        "year": 2022,
        "hidden": ["NoseCone_A", "WingRear_A", "l_SuspensionFront_A", "r_SuspensionFront_A", "l_SuspensionRear_A", "r_SuspensionRear_A"],
        "teams": [
          { "stock": "Ferrari", "team": "Ferrari" },
          { "stock": "RacingBulls", "team": "AlphaTauri" }
        ]
      }
    }
  ]
}
```

| Field | | What it does |
|---|---|---|
| `year` | required | The season's year, as in `/Game/Swofty/Seasons/<year>/` |
| `teams` | required | Each team's folder in the game's `TeamCars2024` (`stock`) and the folder the season calls it (`team`) |
| `hidden` | required | The part assets each team gets a copy of: the `DA_<stock>2024_<part>` assets of the parts the season's body draws itself |
| `shared` | optional | `true` when every team uses one rig and body, `Cars/Shared/SK_Shared<year>` and its `_Body`. Default `false` |

The game's Create a Team car (TeamID 32) is the stock folder `MyTeam`. A table that maps it, such as `{ "stock": "MyTeam", "team": "Cadillac" }`, gives a season an eleventh car for an AI team on TeamID 32. Its livery is the game's shared `MI_CustomTeam_Base`, which the season's `MI_<team><year>_Livery` replaces in the copy. Each stock folder and each season folder may be on one team only.

The addon's own paks hold the season's meshes and materials at the paths the table names: `SK_<team><year>` and `SK_<team><year>_Body` per team (or the shared pair), `MI_<team><year>_Livery` per team, and `Empty/SK_Empty<year>_Body`. A [`car.look`](/f1-manager-2024/registries/car-look) record then points the cars at `DA_CarDataAsset` and the team materials of the season.

In a season before 2025, every team that sits on a 2024 team's folder gets the game's plain dark Create a Team wheel (`MI_Car_Wheel_Myteam`) in place of that team's 2024 rim. A season from 2025 on keeps the rims, and so does a career without a season.

A season's set is seven assets (the car data asset, five team materials, the cockpit materials) and the `hidden` parts of each team. The build refuses the season, and Play says so, when an asset is missing from the game, when the game's names are not what the table expects after a game update, or when a stock rig, model or livery name would survive in the copies. Nothing is ever half renamed.

The set is made again only when the game's files, the addon's version or its files change. Otherwise Play places the last one.
