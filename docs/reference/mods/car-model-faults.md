---
title: Faults of a car model of your own
description: What goes wrong with your own car, helmet, driver or livery in F1 25, what it looks like in game, the probable cause and what to do.
---

# Faults of a car model of your own

Use this page when your own car, helmet, driver or livery loads but looks or behaves wrong. Find what you see in the table, then read its section for the probable cause and what to do.

::: warning How sure a section is
- **Seen in game**: we saw the fault, or the cure, in a running game. Most faults were seen on one or a few cars.
- **Measured in files**: read from the game's own files or from our own car, not seen in game.
- **Guess**: fits what we know, but nothing proves it.

Values of the game's own cars come from the 2025 Sauber unless a section says otherwise.
:::

| What you see | Probable cause | Section |
|---|---|---|
| The car is black at night and under clouds, fine in the sun | `w` of the normals is 0 | [Black car](#black-car) |
| The rims stand beside their tyres | Model and handling file have different axles | [Wheels beside their tyres](#wheels-beside-their-tyres) |
| Air between the suspension and the wheel | The arms were placed by the tyre, not by the rim | [Suspension ends too early](#suspension-ends-too-early) |
| A helmet looks like chrome or white and ignores its colour | Its triangles run the wrong way round | [Chrome or white helmet](#chrome-or-white-helmet) |
| No helmet at all, only a white hood | The record starts from the wrong kind of row | [Missing helmet shell](#missing-helmet-shell) |
| A hole under an open helmet, seen from behind | AI drivers have no head in the car | [No head under an open helmet](#no-head-under-an-open-helmet) |
| AI drivers are only a helmet and gloves | The game hides their bodies | [AI drivers without a body](#ai-drivers-without-a-body) |
| A white crown shows through the hair | The cap under the hair is still drawn | [White crown under the hair](#white-crown-under-the-hair) |
| Hair stands out or has holes at a distance | Vertex numbers without the base of the mesh | [Hair wrong at a distance](#hair-wrong-at-a-distance) |
| Patches of the old shirt, or a black band at the sleeve | Too few or too many body triangles hidden | [Old clothes show through](#old-clothes-show-through) |
| Scratches or old lettering smeared over your paint | The damage texture is still the donor's | [Old damage texture](#old-damage-texture) |
| Lettering is doubled and too bright | The decal texture wants colour times opacity | [Doubled lettering](#doubled-lettering) |
| The steering wheel fills the cockpit view, or is missing | The camera doesn't fit the new cockpit | [Cockpit camera](#cockpit-camera) |
| A dark shape hangs in an onboard view | The camera is inside the body | [Camera inside the body](#camera-inside-the-body) |
| The battery shows -2147483648 % | `MaxDeployPower` is 0 | [Battery display](#battery-display) |
| The AI pits for a front wing the car doesn't have | The game counts wing damage for every car | [Damage without a wing](#damage-without-a-wing) |

Change only your own car, with files and rows under names of its own. Many textures, the tyres and the driver's body are shared, so replacing the game's file changes them for everyone.

For a game that closes, see [What crashes the game](/reference/crash-causes). For rev lights, see [Rev lights](/std/systems/car-physics#rev-lights).

## Black car

- **What you see:** The car is almost black at night and under clouds. In the sun it looks right.
- **Why:** A normal in the vertex buffer (`GfxBufferRes`, name ending in `.idf?lod=all&vb=N`) has four 16-bit floats: `x`, `y`, `z` and `w`. In our first models `w` was 0. That `w` holds the light from the sky is a guess from the result.
- **What to do:** Write `w` on every detail level. On the Sauber's closest level the mean is 0.78 on `body` (0.86 on faces that look up, 0.47 on faces that look down), 0.66 on `detail` and 0.58 on `wheel`. For a body, `w = 0.74 + 0.18 * y` comes close. Leave `mirror_left`, `mirror_right` and `rainbeads` at 0, as the game does. Parts you add later, such as race numbers, need the value too.
- **How it is known:** Seen in game, before and after, under clouds. At night only the fault was seen. Black race numbers were seen as well, but not yet with the value set. The numbers are measured in files.

## Wheels beside their tyres

- **What you see:** The rims float in front of or behind the tyres.
- **Why:** The axles were 2.32 m apart in the model and 3.58 m in the handling file. The shared tyres stood at the places of the handling file, the car's own rims at those of the model.
- **What to do:** Change both together. In the model, the nodes `wheel_fl`, `wheel_fr`, `wheel_bl` and `wheel_br` set the place. In the handling file (`.vtf`) it is `SuspensionSystem/Suspension`, front and rear, with `LocalRestPositionX` and `LocalRestPositionZ`. On the Sauber the two agree to within 4 mm. For another tyre size, change `TyreRadius` in `SuspensionSystem/Tyre` too, 0.36 m on the Sauber.
- **How it is known:** The fault was seen in game. Later a car with its own wheelbase and tyre radius in both places drove in game with its wheels on the road.

## Suspension ends too early

- **What you see:** There is air between the arms and the wheel.
- **Why:** The outer ends were placed by the width of the tyre. They ended 22 to 42 mm short of the inner edge of the rim.
- **What to do:** Place the outer ends by the rim. Let them reach about 30 mm inside its edge, clear of the brake disc.
- **How it is known:** Seen in game, before and after. The distances are measured in files.

## Chrome or white helmet

- **What you see:** Your own shell shines like a mirror or is white. The colours of its record don't show.
- **Why:** The corners of its triangles ran the wrong way round. The game leaves out the side that faces away, so you look at the inner wall.
- **What to do:** For a triangle with the corners a, b and c, the cross product of `b - a` and `c - a` has to point the same way as its normals. If it doesn't, swap two corners. Check every detail level. A preview that draws both sides hides this fault.
- **How it is known:** Seen in game, before and after. On the Sauber, 99 to 100 % of the triangles of each part agree with their normals, measured in files.

## Missing helmet shell

- **What you see:** The helmet record applies without an error, but the driver wears only a white hood.
- **Why:** The record had its own archive, and its `from` row was one of the designs such as `tier01_livery85`. Their `asset_group` starts with `asset_groups/[LIVERY_PACKAGE]/`. Probably the materials of the new shell weren't found.
- **What to do:** Start a [helmet record](/std/systems/wearables) with its own archive from a row whose `asset_group` starts with `asset_groups/[CHARACTER_PACKAGE]/`, such as `2024-f2-artgp_zak_osullivan`. 214 of the 279 stock rows do, the other 65 don't. Put the materials and textures the shell names into the archive.
- **How it is known:** Seen in game, before and after. Both changes were made in one step, so we don't know if one alone is enough.

## No head under an open helmet

- **What you see:** From behind, an AI driver with an open helmet or a cap has no neck and no back of the head.
- **Why:** Probably the game draws no head for AI drivers in a car. A closed helmet hides that.
- **What to do:** Put a whole head with its neck into the helmet's archive, on every detail level, not only a face. Look at other cars from behind, because from the front you may not notice it.
- **How it is known:** The fault was seen in game. The cure is checked in files only.

## AI drivers without a body

- **What you see:** In an open cockpit, AI drivers are a helmet and two gloves.
- **Why:** The game hides the body, which a modern cockpit covers anyway.
- **What to do:** Give your vehicle package its own row with `able_to_hide_incar_bodies` set to `False`, as below. `vehicle_packages` holds the names of your packages. The other fields are the ones of the row we drove with. Set them as your car needs: `uses_tyre_warmers`, for example, is `False` here because our car was an old one. The rest stays as in `Classic`, such as its `trophy_overrides`. The stock values are in [Differences between car classes](/reference/gamedb/scene-tables#differences-between-car-classes).
- **How it is known:** Seen in game, before and after. A later build without the row had the fault again.

```json
{
  "ops": [
    { "op": "add-row", "table": "animation.vehicle_package_data",
      "from": "animation.vehicle_package_data.vehiclePackageData[_metadata_=Classic]",
      "set": { "_metadata_": "my_cars", "vehicle_packages": "my_vehicle_package",
               "able_to_hide_incar_bodies": "False", "adjust_leg_animations": "False",
               "allow_finish_line_animation": "True", "extra_wheel_based_adjustments": "False",
               "hide_crew02": "False", "show_front_jack": "False",
               "inhibit_camera_when_pushed_into_garage": "False",
               "use_front_wing_adjustment": "True", "uses_dual_garage_monitors": "True",
               "uses_tyre_warmers": "False" } }
  ]
}
```

## White crown under the hair

- **What you see:** A head you made from a stock head has a white, jagged crown.
- **Why:** Under the hair lies a white cap as a part of its own. If you cut the hair back, the cap shows. In a later build it was hidden on detail level 0 only, and the crown was back.
- **What to do:** Hide the cap on every detail level. Find it by the name of its node, which starts with `cap_x`, not by its place in the list of materials: on levels 1 to 4 that list has another order. Keep the number of indices and give the hidden triangles three equal corners, so the other parts stay in place.
- **How it is known:** Seen in game, before and after. The order of the lists is measured in files.

## Hair wrong at a distance

- **What you see:** The hair of your own head is right up close. Further away it stands out or has holes.
- **Why:** The file with the poses (`morph_poses/<label>.erp`, beside the folder `heads`) names vertices by number. The number counts from the base of its mesh, not from the start of the buffer. On level 0 the base is 0, so the fault only shows on levels 1 and 2.
- **What to do:** Add the base vertex of the mesh to each number when you look it up. For the files of a head, see [Driver heads](/reference/addons/runtime-assets#driver-heads).
- **How it is known:** Seen in game and measured in files.

## Old clothes show through

- **What you see:** White patches of the old shirt stick out of the new one, or there is a black band between the sleeve and the arm.
- **Why:** Triangles of the old shirt that stand outside the new cloth stay visible. If you hide too many, the arm is missing at the edge of the sleeve.
- **What to do:** Hide every triangle of the old shirt within about 10 cm of the new cloth, inside and outside. At the sleeve, keep the bare arm from 6 mm inside the hem outwards. Keep the number of indices, as with the [cap under the hair](#white-crown-under-the-hair).
- **Take care:** All drivers share the body model `driver_body_v2_male`, so don't change it under its own name or in the `generic_male` row. [Don't add a third body](/reference/crash-causes#drivers) either. Our own body came with such a row, and the game crashed in 6 of 15 loads, against 0 of 15 with the game's body. We know no safe way to ship a changed body yet.
- **How it is known:** Both faults and their cures were seen in game, in the driver selection. The crashes were counted in game, but the shirt and the row weren't tested apart.

## Old damage texture

- **What you see:** Dark stripes or smeared lettering of the donor car lie on your paint.
- **Why:** The damage texture uses the same coordinates as the paint. On a new body the donor's picture lands in the wrong places.
- **What to do:** Replace every picture that follows the coordinates of the body, not only the paint. On a 2025 car the damage texture is `<team>_damage.tif.image` (`GfxSurfaceRes`), on the safety car `2021_safetycar_damage_d`. Start with an even white one at full opacity, as most of the stock picture is white or close to it. Give each picture and its [mip file](/reference/ops/erp#mip-files) a name of your own car. Under the stock name you would change the game's car too.
- **How it is known:** The fault was seen in game on a safety car. The cause is probable, not proven: the same car also had the next fault. Later cars with a white texture drove in game, but we didn't note how their paint looked.

## Doubled lettering

- **What you see:** Lettering on the car looks doubled, and the paint around it is too bright.
- **Why:** The decal textures hold colour already multiplied by opacity, so their clear pixels are black. This is so in `<team>_decal_da` of the Sauber and in `2021_safetycar_decal_da`. Colour in clear pixels is added to the paint.
- **What to do:** Multiply the colour by the opacity on every level, and make the smaller levels from plain averages. Sharpening filters leave ghost lines beside the letters. [Sponsor pictures](/reference/data/sponsors#the-textures) follow rules of their own, so look at the stock texture first: are its clear pixels black?
- **How it is known:** The fault was seen in game on a safety car. The rule is measured in the stock textures. Later cars with the new texture drove in game, but we didn't note how their lettering looked.

## Cockpit camera

- **What you see:** The steering wheel fills the picture, or the wheel and the dials are missing.
- **Why:** The camera sits in the driver's eyes. In a short cockpit the rim was only 0.18 m away. In other cars the wheel lay below the edge of the picture, about 29 degrees under its middle.
- **What to do:** The camera is `Cockpit` in the layers `<team>-camscargame.layer` and `<team>-camscargame_ss.layer` (`WOInstances`) of the car's archive. Change both. Keep the top of the rim at least 0.30 m away. If the wheel is too low, tilt the camera down: put the angle in degrees into the first value of its `Rotation` and turn its `transform` matrix by the same angle, as the game does for `Nose_Alt`. Stay within 13 cm behind the eyes, because the game hides the head but not the neck. At 26 cm the neck filled the picture. The game tilts a little less than the file says: 17 degrees became 15.2. At 24 degrees the road ahead was cut off.
- **How it is known:** The faults were seen in game, and the angles measured in its pictures. After the tilt, wheel, dials and road were in the picture on three cars. Moving the camera back from a near rim wasn't seen in game yet.

## Camera inside the body

- **What you see:** A black rectangle, a rib or an arch hangs in an onboard view.
- **Why:** The camera is inside the nose or the airbox. From inside, most of the body is invisible, so only single edges show.
- **What to do:** In the same two layers, move the camera (`Nose`, `Nose_Alt`, `Wing`, `Pod` and their side and rear views) straight up until it is at least 8 cm from the body. In `Nose_Alt` the game draws nothing closer than about 22 cm, so the bonnet has to be further away there.
- **How it is known:** Seen in game on several cars, before and after the move for `Nose_Alt`. The 22 cm are measured in its pictures. For the airbox, the cause is measured in files only.

## Battery display

- **What you see:** The battery in the HUD shows -2147483648 %.
- **Why:** `EnergyRecoverySystem/Common/MaxDeployPower` in the handling file is 0. Probably the game divides by it.
- **What to do:** For a car without ERS, [remove the section](/std/systems/car-physics#removing-a-section) instead of writing 0. To keep the section, use a small value, such as 2 % of the stock 126.3 kW.
- **How it is known:** The fault was seen in game. A car without the section ran a full race. Its vehicle row had `hud_dial` set to `f2`, a dial without a battery. Whether the small value cures the display wasn't noted.

## Damage without a wing

- **What you see:** After contact, AI cars without a front wing drive to the pits for a new one.
- **Why:** The game keeps [front wing damage](/reference/data/handling-values#front-wing-damage) for every car, whatever its model has. In one race the three cars with the most of it, 85 to 100 %, came in, and no other.
- **What to do:** Try `F1WingDamage/DamageScale` 0 in the handling file of your own car (0.0001 on the Sauber). By its name it says how much a hit counts.
- **How it is known:** The fault was seen in game. That 0 keeps the AI on the track is a guess.

## See also

- [Textures and models](/reference/data/textures) and [ERP operations](/reference/ops/erp) for changing the files.
- [Handling values explained](/reference/data/handling-values) for the numbers of the handling file.
- [Cars](/std/systems/cars) and [Helmets, suits and gloves](/std/systems/wearables) for the records.
