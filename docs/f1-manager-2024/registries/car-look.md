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

Each write sets `property` of the game's objects of `class` to `asset`, or is a [soft paths write](#soft-paths-writes).

| Field | | What it does |
|---|---|---|
| `class` | required | The class of the objects to write, a plain identifier such as `CarActor` |
| `property` | required | The property to set, a plain identifier |
| `asset` | required | The asset to set it to; its path starts with `/Game/Swofty/Seasons/`, so a look is always a new asset and never a replacement of one the game ships |
| `exact` | optional | `true` writes only objects of exactly this class, not its subclasses. Default `false` |
| `class_asset` | optional | A `/Game/` path of the class's own asset, when the class is found by it |

An object property (such as `CarActor.CarDataAsset`) is never written on an object the engine's garbage collector does not scan, such as the native class default `Default__CarActor`: the pointer would keep nothing alive and dangle. The game loads `CarDataAssetObject` itself whenever `CarDataAsset` is empty, so setting the soft path is enough.

A write whose asset is a team materials data asset (such as `BP_CarMaterialController_C.TeamMaterialData`) is not written as a pointer. The holders keep their stock data asset, and its `TeamsToMaterialsMap` gets the soft paths of the addon's asset for the teams that asset lists. Every car reads its materials from there, also after a career load. `"map_redirect": false` in the set writes the pointers instead.

A race car does not read that map for its livery the way the menu and cutscene cars do: its material controller looks for the body slot `Team_MaterialMask`, which a merged body mesh does not have, and makes the damageable material instances of its `Team_Livery_Twill` slots from the materials the body mesh carries. So while a look with a redirected team materials write is on, each live car's livery instances (in `Team_Livery_Twill` and the controller's `MaterialSlotNameCarBody` and `MaterialSlotNameCarCockpit` slots) get the parameters of the addon's material for the car's team (its `CarData.TeamName`), also after a part change makes new ones. A menu or headquarters car built before the look applied, whose slot still holds the stock material, gets the addon's material set in that slot. A season body may then carry any material in its livery slot, a shared placeholder or none at all; the car still shows the team's livery from the data asset. `native.log` names each change (`career.looks: livery: …`).

A race car also hides its wheels, steering wheel and driver whenever its merged parts mesh reaches its last LOD, which on a stock car is a proxy with those parts baked in. A season body has no such proxy, so while a look is on, each race car keeps those parts shown at every distance and view distance setting (`career.looks: parts: …`).

On a game build where Swofty Std can hook the car setup (Steam 1.11.0), car writes are not written into class defaults at all. A `CarActor` write of `CarDataAssetObject` or `CarDataAsset` makes each car's setup load the record's car data asset in place of its own; if that asset does not load as a `CarDataAsset`, the car loads its stock one. An object pointer write on a component class that is not redirected, such as `BP_CarMaterialController_C.TeamMaterialData` with `"map_redirect": false`, is written into each new car's own component right after its setup. `"setup_relay": false` and `"setup_materials": false` in the set write the class defaults instead.

An addon that ships a `car.look` record lists `"native": ["career.looks"]` in its `swofty.json`. Without it the build warns and the looks don't apply.

## Soft paths writes

A write can instead point soft references inside one game object at the addon's assets. This is how a season gives its pit crews and garage staff their own kits: their materials are soft references deep inside the game's character item lists, keyed by team, not properties of a class. These writes go in the same `writes` list as the class writes.

```json [registry/cars.json]
{
  "records": [
    {
      "registry": "car.look",
      "key": "2022",
      "when": { "career": "2022" },
      "data": {
        "writes": [
          {
            "object": "/Game/Characters/ModularCharacters/ModularCharactersData/Pitcrew.Pitcrew",
            "soft_paths": {
              "/Game/Characters/Staff/PitCrew/Team/Ferrari/Materials/MI_Pitcrew_Torso_Ferrari.MI_Pitcrew_Torso_Ferrari": "/Game/Swofty/Seasons/2022/Crew/MI_Crew2022_Ferrari_Torso.MI_Crew2022_Ferrari_Torso"
            }
          }
        ]
      }
    }
  ]
}
```

| Field | | What it does |
|---|---|---|
| `object` | required | The object path of the game object to write into, under `/Game/` |
| `soft_paths` | required | Each stock object path (the key) and the addon asset it is replaced with, under `/Game/Swofty/Seasons/`. 1 to 256 paths |

When the career loads, every soft object reference inside `object` (in its structs, arrays and map values, at any depth) whose path is one of the keys gets the addon's path, and the game loads the addon's asset wherever it would have loaded the stock one. When the career unloads, each reference that still holds the addon's path gets its stock path back, so a stock career sees the stock assets. A write whose object is not in the game, or whose stock paths the object never references (a game update moved them), is left out with a line in `native.log` (`career.looks pending: soft paths: …`) and the rest of the record applies. Map keys and set elements are never written.
