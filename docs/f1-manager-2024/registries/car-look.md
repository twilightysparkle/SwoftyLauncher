---
title: car.look
description: A car.look record sets how the cars look inside careers of one career type, by writing assets of the addon onto the game's car objects while a career of that type is active.
---

# car.look

A `car.look` record gives the cars their look inside careers of one [career type](/f1-manager-2024/registries/career). It is a runtime record: it applies in game while a career of that type is active, and switches off when the player goes back to the menu or loads another career. A stock career never sees it.

The key is the career type's key, and `when.career` names the type.

```json [registry/cars.json]
{
  "records": [
    {
      "registry": "car.look",
      "key": "2021",
      "when": { "career": "2021" },
      "data": {
        "writes": [
          {
            "class": "CarActor",
            "property": "CarDataAssetObject",
            "asset": "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset.DA_CarDataAsset"
          }
        ]
      }
    }
  ]
}
```

Each write sets `property` of the game's objects of `class` to `asset`.

| Field | | What it does |
|---|---|---|
| `class` | required | The class of the objects to write, a plain identifier such as `CarActor` |
| `property` | required | The property to set, a plain identifier |
| `asset` | required | The asset to set it to; its path starts with `/Game/Swofty/Seasons/`, so a look is always a new asset and never a replacement of one the game ships |
| `exact` | optional | `true` writes only objects of exactly this class, not its subclasses. Default `false` |
| `class_asset` | optional | A `/Game/` path of the class's own asset, when the class is found by it |

An addon that ships a `car.look` record lists `"native": ["career.looks"]` in its `swofty.json`. Without it the build warns and the looks don't apply.
