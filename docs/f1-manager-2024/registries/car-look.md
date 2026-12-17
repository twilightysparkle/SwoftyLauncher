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

An object property (such as `CarActor.CarDataAsset`) is never written on an object the engine's garbage collector does not scan, such as the native class default `Default__CarActor`: the pointer would keep nothing alive and dangle. The game loads `CarDataAssetObject` itself whenever `CarDataAsset` is empty, so setting the soft path is enough.

A write whose asset is a team materials data asset (such as `BP_CarMaterialController_C.TeamMaterialData`) is not written as a pointer. The holders keep their stock data asset, and its `TeamsToMaterialsMap` gets the soft paths of the addon's asset for the teams that asset lists. Every car reads its materials from there, also after a career load. `"map_redirect": false` in the set writes the pointers instead.

On a game build where Swofty Std can hook the car setup (Steam 1.11.0), car writes are not written into class defaults at all. A `CarActor` write of `CarDataAssetObject` or `CarDataAsset` makes each car's setup load the record's car data asset in place of its own; if that asset does not load as a `CarDataAsset`, the car loads its stock one. An object pointer write on a component class that is not redirected, such as `BP_CarMaterialController_C.TeamMaterialData` with `"map_redirect": false`, is written into each new car's own component right after its setup. `"setup_relay": false` and `"setup_materials": false` in the set write the class defaults instead.

An addon that ships a `car.look` record lists `"native": ["career.looks"]` in its `swofty.json`. Without it the build warns and the looks don't apply.
