---
title: Car materials
description: The paint, carbon, tyre and light values of the F1 25 cars that an addon can change with set-material, with their stock values.
---

# Car materials

A material tells the game how a surface looks: how shiny the paint is, how rough the tyre, how bright the rear light. An addon changes its values with [`set-material`](/reference/ops/erp#materials), without a new texture. This page lists the values of the cars and what the game's own cars use.

The numbers come from all 15,728 materials in the archives of the 2025 and 2026 F1 cars (`f1_2025_vehicle_package`, `f1_2026_vehicle_package`).

::: warning Mostly read from the names
What a value does is taken from its name, unless the page says "seen in game". Change one value at a time and look at the car in a race.
:::

## Where a material is

Each team has its own materials in `2025_asset_groups/f1_2025_vehicle_package/teams/<team>/wep/<team>.erp`. For the 2026 cars it is `f1_2026_vehicle_package`. The resource is named `eaid://f1_2025_vehicle_package/teams/<team>/materials/<name>.material`:

| Name | Part | Shader |
|---|---|---|
| `<team>_paint` | Painted body | `vehicle_metallic_paint`, on some cars `vehicle_gloss_paint` |
| `<team>_carbon1` and so on | Bare carbon | `vehicle_carbon`, `vehicle_carbon_no_damage` |
| `<team>_number_1` and so on | Number stickers | `vehicle_floating_decal` |
| `<team>_mirror_left`, `<team>_mirror_right` | Mirror glass | `f1_car_mirror_left`, `f1_car_mirror_right` |
| `<team>_steeringwheel` | Steering wheel | `vehicle_steering` |
| `<team>_wheel_hub` | Wheel hub | `vehicle_wheel` |
| `<team>_detail` | Small parts | `vehicle_generic` |

A special livery has a file and materials of its own, such as `redbull_suzuka_25.erp`. A change to `redbull.erp` doesn't reach it.

Parts that all cars share, such as tyres, brake discs, glass and the rear light, are named `eaid://f1_2025_vehicle_package/shared/...`. **The same shared material can lie in many archives.** The 2025 brake disc `discs.material` is in `teams/common_fom.erp` and in 23 files of the teams. Which copy the game takes hasn't been looked at, so change it in every archive that has it.

The shader decides which values a material has. `python3 tools/gfx_material.py dump <archive> <name>` prints the ones of one material.

## Seen in game

These were changed in a race in Melbourne, on the 2025 Red Bull (`redbull_paint`) and the tyres:

| Change | Result |
|---|---|
| `me_lacquerColour` 0, 1, 0 with `me_flakesStrength` 1 and `me_flakesColourInfluence` 1, 0, 1 | The yellow paint turns green, the dark blue purple |
| `me_lacquerColour` 0.1, 1, 0.1 alone | Hardly visible |
| `me_uPaintOffset` 0.37, `me_vPaintOffset` 0.21 | Nothing changes. They don't move the livery |
| `me_logoColour` 0, 1, 0 on the sidewalls | The stripe on the tyre turns green |

## Paint

The body of most cars uses `vehicle_metallic_paint` (244 materials):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_lacquerColour` | Colour of the clear coat | (1, 1, 1) | 0 to 1 |
| `me_lacquerRoughness` | How dull the clear coat is | 0.9 | 0 to 0.9 |
| `me_lacquerThickness` | Thickness of the clear coat | 0.01 | 0.001 to 0.2 |
| `me_lacquerIor` | Refraction of the clear coat, which sets how strongly it reflects | 1.3 | 1.1 to 1.5 |
| `me_flakesStrength` | Strength of the metal flakes. 0 is none | 0 | 0 to 0.5 |
| `me_flakesColourInfluence` | Colour of the flakes | (0, 0, 0) | 0 to 0.1 |
| `me_flakesTile` | How often the flake pattern repeats | 1 | 1 to 10 |
| `me_metallicIor` | Refraction of the metal, per colour | (1, 1, 1) | 0 to 1 |
| `me_useMappedMetallicIor` | Take that from a texture. 1 is on | 1 | always the same |
| `me_carbonRippleAmount` | How much the weave of the carbon shows through | 0.3 | 0 to 0.3 |
| `me_normalTile` | How often the surface pattern repeats | 20 | 10 to 200 |
| `me_dirtAlbedo` | Colour of the dirt | (0.0999, 0.0999, 0.0999) | 0 to 0.6939 |
| `me_dirtRoughness` | How dull the dirt is | 0.98 | 0.98 to 1 |
| `me_nightSpecularIntensity` | Strength of the reflections at night | 2.5 | 2 to 2.5 |

`vehicle_gloss_paint` has the same values without the flakes and the metal. `vehicle_custom_paint` (130 materials, most of them liveries of the player's own car) adds `me_metallicOverdrive`, which is always 1. Its clear coat is smoother and thicker:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_lacquerRoughness` | How dull the clear coat is | 0 | 0 to 0.2 |
| `me_lacquerThickness` | Thickness of the clear coat | 0.1 | 0.01 to 0.1 |
| `me_lacquerIor` | Refraction of the clear coat | 1.5 | 1.3 to 1.5 |

One livery of 2026 uses `vehicle_multi_paint`. It paints up to four layers, `me_layer1_…` to `me_layer4_…`, each with a colour (`albedo`), `roughness`, `metallic` and a second colour for a flat viewing angle (`flip_albedo`, `flip_power`, switched on by `flip_enable`).

## Carbon

`vehicle_carbon` has 123 materials, `vehicle_carbon_no_damage` 255. They have the same constants. These are the values of `vehicle_carbon`:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_carbonTile` | How often the weave repeats | 200 | 0.5 to 700 |
| `me_carbonWidth` | Width of the threads | 0.076 | 0.012 to 0.076 |
| `me_carbonEffect` | Strength of the weave | 0.064 | 0.032 to 0.064 |
| `me_carbonAnisotropyX` | Stretch of the shine along one thread direction | 60 | 5 to 100 |
| `me_carbonAnisotropyY` | Stretch of the shine along the other | 5 | 0.1 to 60 |
| `me_carbonIor` | Refraction of the carbon | 1.5 | 1.3 to 1.5 |
| `me_lacquerLevel` | Amount of clear coat | 0.15 | 0.025 to 1 |
| `me_lacquerRoughness` | How dull the clear coat is | 0.4 | 0.09 to 0.7 |
| `me_lacquerIor` | Refraction of the clear coat | 1.5 | 1.3 to 1.5 |
| `me_logoRoughness` | How dull printed logos are | 0.5 | 0.1 to 0.5 |
| `me_logoIor` | Refraction of printed logos | 1.5 | 1.4 to 1.5 |
| `me_dirtColour` | Colour of the dirt | (0.3511, 0.3511, 0.3511) | 0.0345 to 0.3511 |
| `me_dirtRoughness` | How dull the dirt is | 0.98 | always the same |
| `me_nightSpecularIntensity` | Strength of the reflections at night | 2 | always the same |

## Stickers and race numbers

`vehicle_floating_decal` (4,634 materials), `vehicle_floating_decal_surface_map` (495) and `vehicle_floating_decal_driver_number` (9,504) lie on top of the paint:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_driverNumberFront` | 1 for a number at the front of the car. Only on driver numbers | 0 | 0 to 1 |
| `me_decalBias` | Lifts the sticker off the paint, against flicker | 0 | always the same |
| `me_normalTile` | How often the surface pattern repeats | 150 | always the same |
| `me_carbonRippleAmount` | How much the weave of the carbon shows through | 0.2 | always the same |
| `me_dirtAlbedo` | Colour of the dirt | (0.1, 0.1, 0.1) | always the same |

## Tyres

The tyres have one sidewall and one tread for each compound: `eaid://f1_2025_vehicle_package/shared/tyres/materials/sidewall_soft.material`, `tread_soft.material` and so on. They are in `teams/common.erp`, for 2025 also in `teams/common_fom.erp`.

`me_logoColour` is the colour of the stripe (seen in game). The stock colours are the same in 2025 and 2026:

| Material | Red | Green | Blue |
|---|---|---|---|
| `sidewall_super_hard` | 0.982 | 0.775 | 0.551 |
| `sidewall_hard` | 0 | 0.828 | 0.948 |
| `sidewall`, `sidewall_medium` | 0.972 | 0.972 | 0.963 |
| `sidewall_soft` | 0.995 | 0.909 | 0.123 |
| `sidewall_super_soft` | 0.948 | 0.351 | 0.396 |
| `sidewall_ultra_soft` | 0.787 | 0.587 | 0.762 |
| `sidewall_hyper_soft` | 0.982 | 0.85 | 0.883 |
| `sidewall_intermediate` | 0.459 | 0.839 | 0.57 |
| `sidewall_wet` | 0 | 0.696 | 0.839 |

`me_logoType` is 1 on `sidewall_intermediate` and `sidewall_wet`, and 0 on the others.

The other values of the sidewall:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_logoRoughness` | How dull the stripe is | 0.2 | 0.15 to 0.2 |
| `me_logoIOR` | Refraction of the stripe | 1.519 | always the same |
| `me_rubberIOR` | Refraction of the rubber | 1.4 | always the same |
| `me_dirtColour` | Colour of the dirt | (0, 0, 0) | always the same |
| `me_damageIntensity` | Strength of the damage | 0 | always the same |
| `me_nightSpecularIntensity` | Strength of the reflections at night | 3 | always the same |

And of the tread:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_wearScale` | Strength of the visible wear | 1 | 0.9879 to 1 |
| `me_wearRoughnessCurve` | How fast the surface gets dull with wear | 0.25 | 0.01 to 0.5 |
| `me_marblesRoughness` | How dull picked-up rubber is | 0.5 | always the same |
| `me_gravelRoughness` | How dull picked-up gravel is | 0.5 | always the same |
| `me_gravelIOR` | Refraction of picked-up gravel | 1.8 | always the same |
| `me_grassRoughness` | How dull picked-up grass is | 0.5 | always the same |
| `me_grassIOR` | Refraction of picked-up grass | 1.4 | always the same |
| `me_rubberIOR` | Refraction of the rubber | 1.4 | always the same |
| `me_damageIntensity` | Strength of the damage | 0 | always the same |
| `me_nightSpecularIntensity` | Strength of the reflections at night | 6 | always the same |

These values only change the look. For grip and wear see [Tyre tables](/reference/gamedb/tyre-tables).

## Lights, glass and small parts

Glass, lights, brake discs, hubs and small parts have these values in common: `me_cubeMapScale` (strength of the mirrored surroundings), `me_ssaoScale` and `me_ssaoBias` (strength of the shadow in corners), `me_uvTile` (how often the texture repeats), `me_vertexAo` and `me_nightSpecularIntensity`. The materials below are in `shared/generics/materials`, the hubs with the teams.

| Material | `me_nightSpecularIntensity` | Its own values |
|---|---|---|
| `glass` | 4 | None |
| `rear_light` | 4 | `me_rearLightIntensity` 1. A second one of 2026, `rear_light_2`, has 3 |
| `indicator_lights` | 4000 | None |
| `generic_lcd` | 0 | `me_screenSelfIllumination` 0.3, `me_useCarMonitor` 0 |
| `vehicle_revs_type1`, `vehicle_revs_type2` | 0 | None |
| `discs` | 2 | None |
| `<team>_wheel_hub` | 2.5, on one car 2 | None |

The mirrors have `me_aoLevel` 1, `me_gradientLevel` 0.8, `me_gradientPower` 1 and on most cars `me_uvScaleOffset` 1, 0.6, 0, 0.05: the size and position of the picture in the glass.

## Raindrops on the car

`rainbeads` in `shared/generics/materials` draws the drops and the streaks:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_beadsTileUV` | How often the drops repeat, across and along | (4, 4) | always the same |
| `me_beadsMinAngle` | How flat a surface has to be for drops | 0.8 | always the same |
| `me_beadsVibrationScale` | How much the drops shake | 0.18 | always the same |
| `me_streaksTileUV` | How often the streaks repeat, across and along | (128, 0.1) | always the same |
| `me_streaksMovementScale` | How fast the streaks run | 1.75 | always the same |

`me_recipOfOneMinusBeadsMinAngle` is a helper value: 1 / (1 - `me_beadsMinAngle`). Change it together with the angle. For 0.8 it is 5.

## Values to leave alone

- `me_gsaaScreenSpaceVariance` and `me_gsaaThreshold` smooth flickering highlights. Almost every material has 0.1592 and 0.5646.
- `me_uOffset`, `me_vOffset`, `me_uPaintOffset` and `me_vPaintOffset` move textures. The first two differ from car to car and fit the car's own textures.
- `me_…HeapIndex` is filled in by the game. `set-material` refuses it.
