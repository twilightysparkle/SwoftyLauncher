---
title: Faults of a track of your own
description: What goes wrong on a self-built F1 25 track, such as laps that don't count, invisible ground, one-sided walls or black models, with the likely cause and what to do.
---

# Faults of a track of your own

A track you built can load and still be wrong: no lap counts, the ground is missing, or a building is black. This page lists such faults by what you see, and says how sure each cause is.

::: warning How sure this is
- **Seen in game**: the fault or the fix was seen in a session. The text says on how many tracks.
- **Measured in files**: read from the game's own tracks or from the faulty track. No session has confirmed it.
- **Guess**: it fits what was seen, but nothing proves it.

Often the fault was seen in game and the cause only measured. The text says so each time.
:::

| What you see | Probable cause | Section |
|---|---|---|
| Laps don't count, no chequered flag | `sector1` doesn't start at 0 | [Laps](#laps-don-t-count) |
| Ground and road are invisible | Five shared textures are missing | [Ground](#invisible-ground) |
| Cars drive through a wall from one side | The triangles face the wrong way | [Walls](#one-sided-walls) |
| No collision anywhere | Perhaps tile names that don't fit the track's box | [Tiles](#no-collision-anywhere) |
| HUD panels, logos and minimap are missing | The terrain is one single cell | [HUD](#missing-hud) |
| Dark sky, or wrong pictures in it | The track reaches past the sky dome | [Sky](#dark-sky) |
| A car stands tilted on the grid | A gap in the collision under it | [Grid](#tilted-car-on-the-grid) |
| The track is mirrored | `z` has the wrong sign | [Axes](#mirrored-track) |
| Black picture, then a crash | Hidden animation layers | [Layers](#black-picture-then-a-crash) |
| White lines are invisible | A whole number written as a decimal | [Lines](#invisible-white-lines) |
| White lines look transparent | No solid surface under them | [Lines](#transparent-white-lines) |
| The road is green | World maps of the base track | [Road](#green-road) |
| Crash while the track loads | An empty light list, or a texture with two formats | [Light list](#empty-light-list), [Formats](#texture-and-its-view) |
| Models are black | Dark environment cubes, or cancelled normals | [Cubes](#dark-environment-cubes), [Normals](#black-or-beige-buildings) |
| Kerbs are missing | They lie below the road surface | [Kerbs](#hidden-kerbs) |
| Your own models are too bright | The variation map of a copied material | [Variation](#models-that-are-too-bright) |
| Wrong sectors on the minimap | Sector pictures edited like normal pictures | [Minimap](#minimap-sector-pictures) |

## Driving

### Laps don't count

- **What you see:** the lap number stays at 1, there is no last lap time, and no chequered flag comes.
- **Why:** in the track markup (`TM`), the zone `sector1` has to begin at exactly 0. Values such as 0.9996, 0.999998 or 1 come from a tool that places the start line by projection.
- **What to do:** set `Start` of `sector1` to `0` and `End` of `sector3` to `1`. Let `sector2` start where `sector1` ends, and `sector3` where `sector2` ends.
- **How it is known:** seen in game on three tracks without laps. One of them was corrected and then counted its laps and showed the flag. In that build the other zones that end at the line were set to exact values too. Measured in files: all 29 of the game's tracks have `sector1` at 0, `sector3` ending at 1 and no gap between the sectors.

### One-sided walls

- **What you see:** cars leave the road through a wall and can't get back in.
- **Why:** probably the wall faces away from the road. A collision wall seems to stop a car from one side only, and the order of a triangle's three corners decides which side.
- **What to do:** turn the walls so that they face the road: swap two corners of each triangle before you make the collision from them. A wall between two carriageways needs both sides, so give it a second set of triangles.
- **How it is known:** the fault was seen in game on one track. The cause is measured in files: 57 % of the wall area towards the road faced away there, against 3.5 to 13.3 % on 13 of the game's tracks. Turning the walls wasn't confirmed in game.

### No collision anywhere

- **What you see:** the track loads, but cars fall through the road, on every part of it.
- **Why:** the names of the collision tiles (`qt_...vcqtc` in the `TRN~` resource) describe cells of a box around all tiles: each pair of digits after `qt_` halves the box once more, first along `x`, then along `z`. If your track grows past the old box and the names stay, they point at the wrong cells.
- **What to do:** name the tiles again for the new box, or keep the track inside the box of the base track.
- **How it is known:** the fault was seen in game on two tracks, and the names as its cause are a guess. One track had collision everywhere after its tiles were renamed for the new box. On the other, renaming wasn't enough: cars on the grid were still far below the road, although the names fitted. The evidence is mixed in other ways too. Tiles 300 to 460 m away from their cell worked on other tracks. Use it as a first suspect, not as a rule.

If only the last tiles are missing, you may have too many, see [Known limits](/reference/known-limits#tracks).

### Tilted car on the grid

- **What you see:** a car stands askew on its grid slot, or starts on top of something instead of in its garage.
- **Why:** the ground under the slot has a gap, or another surface lies above it. On one track a strip 1 to 1.75 m wide had no collision, right under slot 1.
- **What to do:** check every grid slot, garage and pit box. There should be flat collision right under the whole car, and none hanging above it. Testing only the middle of a slot misses narrow gaps.
- **How it is known:** the tilted car was seen in game on one track, and the grid was straight after the ground there was repaired. The gap itself was measured in files. On a second track, cars landed on ground that hung above the garages, and removing it put them back into the garage.

### Mirrored track

- **What you see:** left corners are right corners.
- **Why:** in the game `x` points east and `z` points south. Map data usually counts north as plus.
- **What to do:** use `z = -north`. Check one corner you know before you build the rest.
- **How it is known:** seen in game.

## Ground, sky and HUD

### Invisible ground

- **What you see:** the track loads and the cars drive, but the ground and the road aren't drawn.
- **Why:** ground materials can use five shared textures that are in `common_all_tracks.erp` and not in your track's archive.
- **What to do:** put these into your own archive, each with its `.tif` and its `.tif.image` resource. They lie in `environment_package/core_assets/shared_textures/collision/textures/`:
  - `physics_tarmac`
  - `physics_ddtarmac`
  - `physics_rumble`
  - `physics_sign`
  - `sock_null`

  [`copy-resource`](/reference/ops/erp#copying-resources) can copy them. Don't change `common_all_tracks.erp` itself, as every track uses it.
- **How it is known:** seen in game on one track: with only these five added, the ground was there. That was in October 2026 with an earlier way of installing tracks. Whether today's launcher still needs it wasn't tested.

### Missing HUD

- **What you see:** the HUD has no panels, no team logos and no minimap. The track itself looks right.
- **Why:** the terrain (`TerrainRes`) was written as one single cell, in another format than the game's tracks use: the resource's version value was 65536 instead of 262144.
- **What to do:** split the terrain into cells and use the version value 262144, as the game's tracks do. The first 32-bit number of a `TerrainRes` is its number of cells. On ten of the game's tracks the main terrain has 145 (`singapore`) to 3,708 (`baku`).
- **How it is known:** seen in game on one track, before and after. The cell table was the change that brought the HUD back. Whether the single cell or the version value did it, and why, isn't known. Published tracks with one single cell exist, and their HUD wasn't checked.

### Dark sky

- **What you see:** far from the start, the sky turns dark or shows pictures that don't belong there, such as a crowd.
- **Why:** all tracks share [one sky](/reference/mods/track-materials#sky). Its dome `sky_dome_tod` is a model around the world's origin with a radius of about 1,975 m. The fault appeared where the track lies further out. What exactly goes wrong is a guess: probably the game leaves the dome out because its bounds aren't in view.
- **What to do:** keep the track closer to the origin, or make the dome bigger. Scale the vertices, and the bounding spheres and the box of the mesh and the model with them. Do that in a copy in your own archive, not in `common_all_tracks.erp`.
- **How it is known:** seen in game on two tracks. On one of them the dome was made 2.15 times bigger, and all 8 pictures checked showed a normal sky. Measured in files: no AI gate of the game's own tracks is further out than 1,527 m (`montreal`).

### Black picture, then a crash

- **What you see:** the screen stays black while the AI already drives, and then the game closes.
- **Why:** probably a layer the game needs for its scenes was hidden together with the base track's scenery. On both tracks it was the layer `<code>-animations`, with objects such as `intro_flag_b` and [the lamp `key_light`](/reference/mods/track-lighting#lamps).
- **What to do:** keep the layers for animations, intro, cutscenes, safety car, podium and cameras. Move their objects to your own start and pits instead of hiding them. [What's inside a track](/reference/mods/track-contents#cameras) lists the layers for cameras and scenes.
- **How it is known:** the crash was seen in game on two tracks. The cause is measured in files: earlier builds of both ran and had nothing hidden there. A test with only this put back is missing. Another track with such objects hidden ran in Time Trial.

## Road and lines

### Invisible white lines

- **What you see:** the white lines aren't there, although model and texture are.
- **Why:** `me_renderOrder` is a whole number (uint). Written as the decimal number 4.0, the game reads 1,082,130,432.
- **What to do:** write whole-number constants as whole numbers. [`set-material`](/reference/ops/erp#materials) does that for you. A material can lie in [several archives](/reference/mods/track-materials#where-a-material-is) of a track.
- **How it is known:** the lines were seen in game after the fix, on one track. The same build changed other material values too. Measured in files: all 1,003 materials with `me_renderOrder` on the game's 29 tracks store it as a whole number, from 0 to 60.

### Transparent white lines

- **What you see:** the lines look like gaps with the sky shining through.
- **Why:** lines are decals. They need a solid surface right under them.
- **What to do:** let the road or the run-off continue under every line, 0 to 5 cm lower.
- **How it is known:** the fault was seen in game on one track, where under 1 % of the line area had a surface below it. On the game's own tracks that were checked it is 94 to 99.9 %. The fix wasn't confirmed in game.

### Green road

- **What you see:** the asphalt has a green tint, or patches like moss and gravel.
- **Why:** road and ground take a part of their colour from maps laid over the whole world, whose names end in `_m`, `_g` and `_bm`. They still show the base track, so a new road over its forest turns green. The [values of the asphalt material](/reference/mods/track-materials#asphalt) are a second source of colour.
- **What to do:** make maps of your own for the new road, with their mip files.
- **How it is known:** seen in game on one track: green before, grey with its own maps. Which map has which effect was only measured in files.

### Hidden kerbs

- **What you see:** of a red and white kerb, only a thin line is left.
- **Why:** the kerb lies lower than the asphalt and the white lines that are drawn.
- **What to do:** measure how high the asphalt and the lines of the base track lie above its collision, and put the kerbs above that.
- **How it is known:** the fault was seen in game on one track. Measured in files: the kerbs lay 0.03 m above the ground, asphalt and lines 0.07 to 0.09 m. The fix wasn't confirmed in game.

## Crashes while loading

### Empty light list

- **What you see:** the game closes a few seconds after the track starts to load, and the graphics device is removed.
- **Why:** the `BakedLightList` holds seven lists: `TRIS`, `MESH`, `LTAT`, `MEAT`, `GRD0`, `GRD1` and `GRD2`. For an empty one the game asks for a buffer of 0 bytes.
- **What to do:** give every list at least one entry. One tiny triangle without light, far below the track, is enough.
- **How it is known:** seen in game on one track: four packages crashed, and the next one, where only this was changed, loaded and ran a race. The crash reports named a light list buffer of size 0. Measured in files: on the game's 29 tracks no list is empty.

### Texture and its view

- **What you see:** a crash while the track loads, after you changed a texture's format.
- **Why:** probably the two halves of the texture don't match. A texture is two resources, the picture (`GfxSurfaceRes`, `.image`) and its view (`GfxSRVResource`). Both name the format. On the track that crashed, one said BC3 and the other BC7.
- **What to do:** change the format in both. It is the 32-bit number at byte 8 of the picture's first fragment and at byte 4 of the view's.
- **How it is known:** seen in game on one track: it crashed with exactly this mismatch in its files, and the next build, with both formats the same, loaded. Whether anything else changed in that build wasn't written down. Measured in files: ten of the game's tracks have 661 to 1,174 such pairs each, and none differs.

## Models

### Dark environment cubes

- **What you see:** fixed models are black, while cars and people look normal.
- **Why:** the environment cubes, textures whose names end in `.diffuse` and `.specular`, hold absolute brightness and not values from 0 to 1. At noon the side towards the sky is in the thousands on an original.
- **What to do:** keep the scale of the game's own cubes when you make new ones. The places for reflections are in [The light of a track](/reference/mods/track-lighting#reflections).
- **How it is known:** seen in game on one track: the start lights were lit after the change. Road and ground stayed black, which had another cause.

### Black or beige buildings

- **What you see:** buildings are flat boxes, black or beige, without windows.
- **Why:** the back of each face used the same vertices as the front. The two normals then cancel each other out.
- **What to do:** give the back of a two-sided face its own vertices.
- **How it is known:** the fault was seen in game on one track. The cause was measured in files: 84 to 100 % of the triangles of these materials had a wrong normal or none. The fix wasn't confirmed in game.

### Models that are too bright

- **What you see:** dark red turns salmon, and blue turns pale.
- **Why:** materials with a shader of the `_variation` kind, such as [`object_opaque_variation`](/reference/mods/track-materials#objects), multiply the colour with a variation map. If you copy such a material, its map comes along.
- **What to do:** copy the map too and make it neutral, or paint your texture darker.
- **How it is known:** the fault was seen in game on one track. The factor, 1.6 to 2.7, and the fix were only calculated.

### Minimap sector pictures

- **What you see:** sectors that light up wrongly on the minimap. This is a guess, it wasn't tried.
- **Why:** the sector pictures hold codes, not colours. Red carries the sector (32, 64 or 128), and single bits in all three colours carry the small sectors. Alpha is 175, or 149 in a straight mode zone.
- **What to do:** draw them with exact values, without smooth edges and without colours of your own.
- **How it is known:** measured in files of one of the game's tracks.

## See also

- [What's inside a track](/reference/mods/track-contents) for the parts of a track.
- [Measures of the game's own tracks](/reference/mods/track-measures) for the numbers of the game's tracks, to compare yours with.
- [Track materials](/reference/mods/track-materials) for the values of asphalt, lines, ground and objects.
- [The light of a track](/reference/mods/track-lighting) for sun, fog, lamps and reflections.
- [What crashes the game](/reference/crash-causes#tracks) for crashes by address.
- [Known limits](/reference/known-limits#tracks) for the sizes of a track.
- [Track packages](/reference/mods/tracks) for the checks of the build.
