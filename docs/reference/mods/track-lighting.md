---
title: The light of a track
description: Where the sun, sky, fog, lamps and night light of an F1 25 track are stored, with the values of the game's own tracks.
---

# The light of a track

The light of a track isn't stored in one place. The course of the sun is the same file for all tracks, the lamps and the fog are objects of the track, and the light on the road at night is a picture. This page shows what is where and which values the game's own tracks have. Use them when you build a track of your own.

::: warning Not tested in game
The values come from the archives of the game's own 29 tracks. What a value does is taken from its name, unless the row says "code".
:::

## What is where

All of it is in layers of `2025_asset_groups/environment_package/tracks/<track>/wep/<track>_common.erp`:

| Component | Usual layer | What it is | On how many tracks |
|---|---|---|---|
| `SkyLight` | `lights` | The sunlight with its shadows | All |
| `WorldLightMap` | `lights` | The light on the ground at night, as a picture | 8 |
| `SpotLight` | `objects_lights` | Lamps | 7 have many. The others have 2 to 4 |
| `PointLight` | `deferred_lights` | Lamps that shine to all sides | Only Bahrain |
| `Fog` | `fog` | Fog and the beams of light in it | All |
| `ImageBasedLight` | `lightprobes` | Places with their own reflections | All |
| `TimeOfDayComponent` | `timeofday` | Which files the time of day comes from | All |
| `SunOverrideComponent` | `podium` | Another sun for a scene | All |
| `PostProcess` | `postprocess`, `post_process` or `post` | Look of the picture | All |

A few tracks put their own name in front of the layer, such as `imola-fog`.

## Change a value

A layer is a `!pkg` resource, so [`patch-pkg`](/reference/ops/erp#editing-pkg-resources) can set a value. This makes the beams of the lamps in Singapore twice as strong:

```json
{
  "op": "patch-pkg",
  "erp": "2025_asset_groups/environment_package/tracks/singapore/wep/singapore_common.erp",
  "resource": "eaid://environment_package/tracks/singapore/wep/singapore-fog.layer",
  "edits": [
    {
      "op": "set-value",
      "path": "instances[name=Fog$Fog].overrides.Fog.volumetric_spotlight_intensity",
      "value": 0.3
    }
  ]
}
```

A value a track doesn't list keeps the default of the game. `set-value` changes only what is there.

## Sun and sky

Where the sun stands doesn't depend on the track's archive. All tracks name the same two files in `TimeOfDayComponent`: `sequence_data.tod` and `sequence_test.todconfig` in `eaid://environment_package/core_assets/sequence_data/`. Changing them changes every track. What a new track gives is its place on earth, see [Tracks](/std/systems/tracks).

`SkyLight` is almost the same everywhere:

| Value | What the name says | Stock value |
|---|---|---|
| `shadow_cascades` | Number of steps in which the shadow gets coarser | 5. Bahrain, Losail, Miami and Singapore have 4 |
| `cascade_1` to `cascade_4` | Where each step ends | 10, 50, 150, 400 |
| `cascade_blend` | How softly the steps join | 2 |
| `colour` | Colour of the light | 252, 243, 201 |
| `intensity` | Strength | 5. Baku and Monaco have 95,000, Abu Dhabi 0 |
| `ambient_top_intensity`, `ambient_bottom_intensity` | Extra light from above and below | 0 |

The big differences in `intensity` on tracks that look alike by day suggest that the time of day sets the real strength. That hasn't been checked.

## Night tracks

Eight tracks have a `WorldLightMap`: Abu Dhabi, Bahrain, Jeddah, Las Vegas, Losail, Madrid, Monaco and Singapore. It is a picture of the whole track from above that says how bright the ground is at each place.

| Value | What the name says | Stock values |
|---|---|---|
| `light map` | The picture, `world_space_light_map_d.dds` of the track. Monaco's is `ws_lightmap.dds` | Own picture per track |
| `min X`, `min Y`, `max X`, `max Y` | The area of the world the picture covers, in metres | For example -861, -583 to 792, 512 in Singapore |
| `illumination level` | Strength of the light | 1. Jeddah 1.5, Las Vegas 0.6 |
| `night light intensity` | Strength at night | 35 in Jeddah, Las Vegas and Madrid, 20 in Abu Dhabi, 0.5 in Singapore |
| `night light specular scale` | Strength of the highlights | 0.5. Las Vegas and Madrid 0.3, Abu Dhabi 0.1 |

**The lamps don't light the road.** In Abu Dhabi, Bahrain, Jeddah, Las Vegas, Losail and Singapore, 2,605 of the 2,653 spot lights have `enable_lighting` off and only `enable_diffuse_atmospherics` on: by the names, they draw the beam in the air and nothing else. So a new night track needs the picture first and the lamps second.

When you build on a night track, its picture stays at the old place. Replace it and set the four edges, or your road is lit where the old one was.

## Lamps

| Value of `SpotLight` | What the name says | Stock values |
|---|---|---|
| `intensity` | Strength | Mostly 50,000 on night tracks, up to 500,000 |
| `colour` | Colour | White on three of four lamps |
| `colour_temperature` | Warmth of the light | 5,750 in Monaco. The others don't use it |
| `cutoff` | Range in metres | Mostly 15, from 7 to 110 |
| `cutoff_angle` | Angle of the whole cone in degrees | Mostly 90 |
| `falloff_angle` | Angle from which the light gets weaker | Mostly 45, half of the first |
| `ies_profile` | A file with the shape of the light | Empty on every lamp |
| `colour_animation`, `colour_animation_video` | A changing colour | Empty on every lamp |
| `enable_lighting`, `enable_diffuse_static`, `enable_diffuse_dynamic`, `enable_specular_static`, `enable_specular_dynamic` | What the lamp lights | See above |

The number of lamps per track: Singapore 1,032, Jeddah 595, Las Vegas 461, Losail 240, Bahrain 194, Monaco 144, Abu Dhabi 131.

Two lamps are on every track, `key_light` with 13,800 and `fill_light` with 9,000, both with a range of 7 m. They belong to a scene and lie in the layer with the animations.

## Fog and beams

`Fog` holds the values of the beams. Only the night tracks set them, the others name little more than the sky picture `global_ambient_light_map`:

| Track | `volumetric_spotlight_intensity` | `volumetric_spotlight_max_angle` | `volumetric_spotlight_max_range` | `volumetric_ws_lightmap_intensity` | `volumetric_ws_lightmap_height_range` |
|---|---|---|---|---|---|
| Abu Dhabi | 0.3 | 1.1 | – | 0.7 | 70 |
| Bahrain | 2.5 | 1.2 | 60 | 0.65 | 70 |
| Jeddah | 0.45 | 1.3 | – | 0.8 | 35 |
| Las Vegas | 0.3 | 1.4 | 40 | 0.9 | 60 |
| Losail | – | 1.2 | 60 | 0.9 | 50 |
| Monaco | 0.3 | 1.5 | 25 | 0.8 | 150 |
| Singapore | 0.15 | 1.3 | 18.5 | 0.8 | 50 |

The first three are for the beams of the lamps, the last two for the glow above the night picture: its strength and its height. `enable_spot_lights` is on for all of them. A dash means that the track leaves the value out.

## Reflections

An `ImageBasedLight` is a place where the reflections are taken from. A track has 13 to 84 of them.

| Value | What the name says | Stock values |
|---|---|---|
| `radius` | Size of the area it counts for | 75 on more than half. Near garages 9 |
| `priority` | Which one counts where two overlap | 0 to 300 |
| `sizeOfBBox` | A box in place of a ball | For example 45, 45, 45 |
| `environment_map` | The picture | Empty everywhere |
| `diffuseWithLightmap`, `ignoreIfRadianceMap` | How it works together with the baked light | On where they are set |

When you move the garages, move their places too.

## Another sun for a scene

A `SunOverrideComponent` gives one scene its own sun. Every track has four of them in the podium layer, `DayTimeClear`, `DayTimeOvercast` and `NightTimeOvercast` for the podium and `GarageOvercast` for the garage.

| Value | What it does | Stock values |
|---|---|---|
| `scenario` | The scene it is for | `podium`, `garage` |
| `weather` | Only for this weather | `scenario_overcast`, or left out |
| `sun height angle` | Height of the sun in radians, from 0 to 3.14 (code) | 1.09. For the podium at night 3.14 |
| `sun azimuth` | Direction of the sun in radians | 1.94 and 2.15 in Melbourne |
| `apply transform to azimuth` | Turns the direction with the object | On for all four |
| `sun colour`, `sun intensity` | Colour and strength. They need `apply sun colour` and `apply sun intensity` | Only in Bahrain |

If you turn your podium, turn these objects with it.

## The look of the picture

All tracks have the same `PostProcess` values, for example `bloom.scale` 0.801, `bloom.threshold` 4.0001 and `tonemap.key_value` 0.1801. The odd last digits look like markers for "not changed". To change the picture for the player, use a [shader](/reference/addons/shaders) instead.

## See also

- [What's inside a track](/reference/mods/track-contents) for the other layers.
- [Known limits](/reference/known-limits#tracks) for the sizes of a track.
