---
title: car.wheels
description: A car.wheels record is the remap a season's wheels are made with, on the player's PC and from the player's own game.
---

# car.wheels

A `car.wheels` record lets a season addon fit the wheels of its years without shipping a wheel. Every car from 2008 to 2021 ran 13-inch wheels and the game's wheel is the 18-inch one. The record is only the radial remap. When the player presses Play, the build takes the player's own wheel meshes (four tyres and two blur cups), moves every vertex of every LOD by the remap and keeps the vertex count, the index buffers and the UVs, so the tyre keeps its compound colours, logos, wear and wet or inter textures. It copies the four wheel blueprints that use them and points the season's car data asset at the copies. Everything goes under `/Game/Swofty/Seasons/<year>/Cars/Wheels/` into the season's [`car.data`](/f1-manager-2024/registries/car-data) container, `zzzz_swofty_looks<year>_P`, so the game's own wheels, its car data asset and every other season stay as they are.

```json [registry/car-wheels.json]
{
  "records": [
    {
      "registry": "car.wheels",
      "key": "2021",
      "data": { "year": 2021 }
    }
  ]
}
```

| Field | | What it does |
|---|---|---|
| `year` | required | The season's year. The addon needs a `car.data` record of the same year |
| `rim` | optional | `{ "from": 24.70, "to": 18.85 }`: the rim radius in the game's mesh and the one it gets, in centimetres |
| `tread` | optional | `{ "from": 36.11, "to": 33.60 }`: the tyre radius in the game's mesh and the one it gets. The build checks the game's tyre against `from` |
| `band` | optional | `27.0`: the radius up to which the game's sidewall is stretched over the new, higher sidewall. The tyre beyond it moves in by the difference of the tread radii |

The defaults are the 13-inch wheel, so `{ "year": 2021 }` is a complete record.

The wheel sits on the car's hub joints, so the season's rigs and bodies (the addon's own meshes, in its own paks) must lower `def_{l,r}_{front,rear}Suspension_joint` by the difference of the tread radii (2.51 cm with the defaults) for the smaller tyre to stand on the ground.

The build refuses the season, and Play says so, when a stock wheel mesh or blueprint is missing, is not the one the table was written for (a different vertex count, tyre size or bounds after a game update) or when the game's car data asset does not ask for the stock wheel blueprints. Nothing is ever half reshaped, and the season never gets a wheel it did not check.

The set is made again only when the game's files, the addon's version or its files change. Otherwise Play places the last one.
