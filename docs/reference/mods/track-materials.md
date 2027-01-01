---
title: Track materials
description: The values of asphalt, kerbs, grass, objects, trees, lamps, boards and water on the F1 25 tracks that an addon can change with set-material.
---

# Track materials

A material tells the game how a surface looks. For a track these are the colour of the asphalt, the racing line, the brightness of lamps, the waves on the water and much more. An addon changes the values with [`set-material`](/reference/ops/erp#materials). If you build your own track, take them as a starting point.

The numbers come from 9,363 materials with 122 shaders, in the archives of the game's own 29 tracks and `common_all_tracks.erp`. The page shows the shaders you need most.

::: warning Read from the files and the names
What a value does is taken from its name. The changes haven't been tested in game. Change one value at a time and look at the track.
:::

## Where a material is

Road, ground, trees and most objects are in `2025_asset_groups/environment_package/tracks/<track>/wep/<track>_common.erp`. Garages and what belongs to a series are in `<track>_common.erp` one folder up and in the season files, such as `wep/<track>_f1.erp`.

**A material can lie in several archives of one track.** In Melbourne that is the case for 465 of 1,248. Which copy the game takes hasn't been looked at, so change it in every archive that has it.

The shader decides which values a material has. `python3 tools/gfx_material.py dump <archive> <name>` prints the ones of one material.

## Asphalt

`track/ts_ribbon` is the road of 24 of the tracks (149 materials):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_baseMapTint` | Colour of the asphalt. It differs on almost every track | (1, 1, 1) | 0 to 2.7 |
| `me_baseMapUScale` | Size of the asphalt texture, across | 0.5 | 0.1 to 1 |
| `me_baseMapVScale` | Size of the asphalt texture, along | 0.5 | 0.1 to 1 |
| `me_detailStrength` | Strength of the fine grain | 1 | 0 to 1 |
| `me_roughTarmacTint` | Colour where the asphalt is rough | (0.5, 0.5, 0.5) | 0 to 1 |
| `me_smoothTarmacTint` | Colour where it is worn smooth | (0.5, 0.5, 0.5) | 0 to 1 |
| `me_racingLineDarkeningAmount` | How much darker the racing line is | 0.25 | 0 to 1 |
| `me_racingLineRoughness` | How dull the racing line is. Lower shines more | 0.25 | 0 to 0.5 |
| `me_skidsDarkeningAmount` | How dark the skid marks are | 0 | 0 to 0.85 |
| `me_skidsFalloff` | How softly the skid marks end | 0 | 0 to 1 |
| `me_dustColour` | Colour of the dust | (1, 0.7913, 0.3916) | 0 to 1 |
| `me_dustStrength` | Amount of dust | 0.25 | 0 to 0.5 |
| `me_wetRoughness` | How dull the wet road is | 0.5 | 0.2 to 1 |
| `me_wetnessLowerBound` | From which wetness the road looks wet | 0.5 | -0.99 to 1 |
| `me_puddleEdgeFalloff` | How softly the edge of a puddle ends | 0.5 | 0.01 to 1 |
| `me_puddleCentreFalloff` | How softly its middle ends | 0 | 0 to 0.5 |

`track/ts_painted_line` for lines and `track/ts_rumble` for kerbs have most of these values too. Lines add their own:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_paintLineColour` | Colour of the paint | (1, 1, 1) | 0 to 1 |
| `me_paintLineFalloff` | How softly its edge ends | 1 | 0 to 1 |
| `me_renderOrder` | Order of lines that lie on each other | 0 | 0 to 45 |
| `me_yBiasNearAmount` | Lifts the line near the camera, against flicker | 0 | 0 to 0.025 |
| `me_yBiasFarAmount` | Lifts it far away | 0 | 0 to 0.045 |
| `me_yBiasFalloff` | Distance between the two | 0 | 0 to 500 |

Kerbs can have a raised pattern. Most leave it off:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_parallaxDepth` | Depth of the pattern. 0 is flat | 0 | 0 to 0.07 |
| `me_minSamples` | Fewest steps the game takes to draw it | 1 | 0 to 1 |
| `me_maxSamples` | Most steps | 8 | 0 to 32 |

Some tracks use other shaders for the road, such as `lt/lt_ribbon` (6 tracks) and `track_surface/track_surface` (4 tracks). Their values have other names.

Skid marks and rubber on top of the road are `track_blend/track_blend`:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_opacityMultiplier` | How strongly the marks show | 0.5 | 0.2 to 1.3 |
| `me_diffuseTint` | Their colour | (0.15, 0.15, 0.08) | 0 to 1 |
| `me_renderOrder` | Order of layers that lie on each other | 2 | 1 to 12 |
| `me_useMaskR` | Use the red part of the mask. 1 is on. `me_useMaskG`, `me_useMaskB` and `me_useMaskA` do the same for the others | 1 | 0 to 1 |

## Ground

A plain ground without blending is `terrain_shader/terrain_single` (152 materials):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_diffuseTint` | Colour of the ground | (1, 1, 1) | 0 to 2.2 |
| `me_diffuseWSM` | 1 lays the texture by position in the world, 0 by the model | 0 | 0 to 1 |
| `me_diffuseWSMScale` | Its size in the first case | 0.1 | 0 to 1 |
| `me_macroScale` | Size of the large pattern that hides repeats | 1 | 0 to 1 |
| `me_translucencyAmt` | How much light comes through | 0.2 | 0.2 to 0.3 |
| `me_renderOrder` | Order of layers that lie on each other | 0 | 0 to 39 |

Grass and gravel with blending are mostly `terrain_shader/terrain_4way_blend_grass`. It mixes four grounds and has 160 values, too many for this page.

## Objects

Buildings, barriers, vehicles and signs use the shaders of `object_shader`. The common ones share these values. The numbers are those of `object_opaque` (3,599 materials):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_diffuseTint` | Colour the texture is multiplied with | (1, 1, 1) | 0 to 4.595 |
| `me_selfIlluminationLevel` | How bright the surface shines by itself | 0 | 0 to 5000 |
| `me_glowLevel` | Strength of the glow | 0 | 0 to 4990 |
| `me_glowColour` | Colour of the glow | (1, 1, 1) | 0 to 1 |
| `me_translucency` | How much light comes through from behind | 0 | 0 to 1 |
| `me_suppressSSAO` | 1 turns off the shadow in corners | 0 | 0 to 1 |
| `me_useCubemaps` | 1 uses a fixed picture for reflections | 0 | 0 to 1 |

Pick the shader by the kind of object:

| Shader | For | Its own values |
|---|---|---|
| `object_opaque` | Solid objects | None |
| `object_mask` | Holes with a hard edge, such as mesh and leaves | `me_alphaThreshold`: below it a pixel is left out |
| `object_alpha` | Half see-through objects | `me_alphaThreshold`, `me_energyConservingTransparency` |
| `object_glass` | Glass | `me_indexOfRefraction`, `me_roughness`, `me_metallic` |
| `object_opaque_variation` | Copies with different colours from one texture | `me_numVariantRows` |
| `object_opaque_flipbook` | One picture out of a sheet, such as brake markers | `me_flipbookColumns`, `me_flipbookRows`, `me_flipbookIndex` |
| `object_opaque_dirt` | Houses with dirt | `me_dirtStrength`, `me_dirtTile`, `me_dirtColourR` and more |
| `object_opaque_wsm` | Boards and signs that get light from the track's light map | `me_worldLightMapNDotLBias` |
| `object_opaque_wsm_ripple`, `object_flag` | Flags and cloth | The ripple values below |

`me_shadowAlphaThreshold` is the same limit as `me_alphaThreshold` for the shadow. Most materials with it have 0.5.

A flag moves by two waves, A and B. The values of `object_opaque_wsm_ripple`:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_rippleScaleA` | Height of the first wave | 0.2 | 0.02 to 0.5 |
| `me_rippleSpeedA` | Its speed. A minus turns the direction | -1.9 | -1.9 to 10 |
| `me_rippleWavelengthA` | Its length | 2 | 0.5 to 5 |
| `me_rippleScaleB` | Height of the second wave | 0.05 | 0 to 0.5 |
| `me_rippleSpeedB` | Its speed | -2.25 | -2.25 to 5 |
| `me_rippleWavelengthB` | Its length | 5 | 0 to 5 |

Windows that show a room behind them are `interior_mapping/interior_mapping`:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_interiorLightAmount` | Brightness of the light in the rooms | 50000 | 0 to 50000 |
| `me_interiorLightTint` | Its colour | (1, 1, 1) | 0.6413 to 1 |
| `me_interiorNumRooms` | Number of different rooms | 3 | 2 to 4 |
| `me_interiorDepthMultiplier` | Depth of the rooms | 0.75 | 0.5 to 1 |
| `me_glassOpacity` | How see-through the glass is | 0.5 | 0 to 0.9 |

## Trees and grass

Trees are drawn by the `speedtree` shaders: `speedtree_leaves_doublesided` and `speedtree_bark` near the camera, `speedtree_billboard_lod` as a flat picture further away. The picture has these values (271 materials):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_alphaThreshold` | Below it a pixel is left out. Lower makes the tree fuller | 0.3 | 0.1 to 0.7 |
| `me_numFrames` | Number of views of the tree | 8 | always the same |
| `me_variationStrength` | How much single trees differ in colour. 0 is off | 0 | 0 to 1 |
| `me_variationTint1` | First colour. There are three | (0.28, 0.37, 0) | 0 to 0.8879 |
| `me_translucentEffect` | How much light comes through the leaves | 0.4 | 0.1 to 1 |
| `me_albedoScale` | Brightness of the texture | 1 | 1 to 1.5 |

Leaves and bark move in the wind with `me_swayStrength` (0 to 0.5) and `me_rippleStrength` (0 to 0.2). Low plants (`speedtree_ground_cover`) take on some of the colour of the ground: `me_gcTerrainTintStrength`, mostly 0.4.

## Lamps and screens

These values make a surface bright. The light sources of a track are something else and not in the materials.

| Shader | For | Values and stock range |
|---|---|---|
| `bulb/bulb` | Small lamps | `me_outputLevel` 2 to 30,000, `me_colour`, `me_useTexture` |
| `bulb/bulb_area` | Lamps with an area, such as garage lights | `me_outputLevel` 0 to 750,000, the same others |
| `bulb/bulb_emissive` | Neon signs | `me_outputLevel` 200 to 6,000 |
| `lights_switchable/lights_switchable` | Lights the game switches, such as at the pit exit | `me_selfIlluminationLevel` 1,000 or 10,000 |
| `lights_animated/lights_animated` | Pictures that follow one another | `me_numFrames`, `me_playbackSpeed`, `me_selfIlluminationLevel` 5 to 100,000 |
| `lights_animated/lights_scrolling` | Moving text | `me_USpeed`, `me_VSpeed`, `me_selfIlluminationLevel` 250 to 40,000 |

## Sponsor boards

Boards (`sponsor/sponsor_board`) and stickers (`sponsor/sponsor_detail`) have `me_selfIlluminationLevelWSM`, by its name their own light: 4,000 on every board, 0 on most stickers. For the pictures on them see [Sponsor boards](/std/systems/sponsors).

Digital boards are `sponsor/sponsor_screen`:

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_numSponsors` | Number of pictures in turn | 9 | 1 to 16 |
| `me_delay` | Time per picture | 3 | 0.1 to 3 |
| `me_effectBrightness` | Brightness of the screen | 6000 | 3000 to 6000 |
| `me_effectStrength` | How much the single dots show | 0.7 | always the same |
| `me_effectTile` | Size of the dots | (6, 6) | 3 to 6 |

## Water

`water/water` lays two layers of waves over each other (22 tracks):

| Constant | What the name says | Most common value | Range |
|---|---|---|---|
| `me_normalLayer1USpeed` | Speed of the first layer, across | -0.01 | -0.02 to 0.0368 |
| `me_normalLayer1VSpeed` | Along | -0.005 | -0.05 to 0.025 |
| `me_normalLayer1WMSScale` | How often its waves repeat. Lower makes them larger | 0.05 | 0.0035 to 0.1 |
| `me_normalLayer2USpeed` | Speed of the second layer, across | 0.005 | -0.05 to 0.025 |
| `me_normalLayer2VSpeed` | Along | 0.01 | -0.012 to 0.04 |
| `me_normalLayer2WMSScale` | How often its waves repeat | 0.02 | 0.0005 to 0.25 |

Give the two layers different directions, as the stock tracks do. Otherwise you see the pattern repeat.

## Sky

All tracks share one sky, `eaid://environment_package/core_assets/sky/materials/sky_dome_tod.material` in `common_all_tracks.erp`. No track has a sky material of its own.

| Constant | What the name says | Stock value |
|---|---|---|
| `me_skyBrightness` | Brightness of the sky | 1 |
| `me_cloudTiling` | How often the clouds repeat | 1 |
| `me_skyFogDistance` | Distance of the fog in front of the sky | 100 |
| `me_skyFogDistanceHorizon` | The same at the horizon | 20,000 |
| `me_skyFogHeight` | Height of the fog | 20,000 |
| `me_cloudFogDistance`, `me_cloudFogDistanceHorizon` | Fog in front of the clouds | 20,000 |
