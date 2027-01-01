---
title: Build the parts of a car
description: How a car of F1 25 is put together, from its archive, nodes and detail levels to wheels, suspension, steering wheel, dials, tyres and collision hulls, and what to check on a part of your own.
---

# Build the parts of a car

Use this page when you replace a part of a car or build a whole body of your own. It says where each part is, what it hangs on and what has to fit together. When something looks wrong afterwards, see [Faults of a car model of your own](/reference/mods/car-model-faults).

::: warning How sure a statement is
- **Seen in game**: we saw it in a running game, most of it on our own cars of the 1950s.
- **Measured in files**: read from the game's own files or from our own cars. Everything without a label on this page is measured in files.
- **Guess**: fits what we know, but nothing proves it.

The numbers come from the 2025 Sauber. Counts given as a range come from the 2025 Sauber, Mercedes and Haas.
:::

## The files of a car

A 2025 car is one archive, `2025_asset_groups/f1_2025_vehicle_package/teams/<team>/wep/<team>.erp`. These are the resources you need for its parts. All names start with `eaid://f1_2025_vehicle_package/teams/<team>/`:

| Resource | Type | What it holds |
|---|---|---|
| `idf/<team>.idf?model` | `GfxModelRes` | The main model: nodes, bones, detail levels and their distances |
| `idf/<team>.idf?render` | `ModelProxyRes` | A second copy of the nodes, bones and names |
| `idf/<team>.idf?lod=N&mesh` | `GfxMeshRes` | The whole car on detail level `N`, one piece per material |
| `idf/<team>.idf&<part>?model` | `GfxModelRes` | One part alone, such as `wheel_fl`. The Sauber has 70 of them |
| `idf/<team>.idf?lod=all&vb=N` | `GfxBufferRes` | The vertices |
| `idf/<team>.idf?lod=all&ib=0` | `GfxBufferRes` | The triangles, as 16-bit numbers |
| `idf/<team>.emb?context=N` | `GfxMatBindRes` | Which material each slot uses |
| `handling/<team>.vtf` | `VTF` | The [handling file](/reference/data/handling-values), with wheel places and collision hulls |
| `wep/<team>-carmodel.layer` | `WOInstances` | Puts the model, materials, handling file and sound together |
| `wep/<team>-carshowroommodel.layer` | `WOInstances` | Another layer with the car's model, by its name for the menus |

The tyres aren't in this archive. See [Tyres](#tyres).

**The car on the track is the main model.** The layer names only that one. The 70 part models hold copies of the same shapes. What the game uses them for isn't known, so change a part in both places.

## Directions and units

Everything is in metres, seen from the car:

- `+x` is left, `+y` is up, `+z` is forward.
- The front axle has a positive `z`, the rear axle a negative one.
- The place of a node is also its pivot, the point it turns around.
- The vertices of the main model are stored relative to their bone. Take the place of the bone off before you write them.

## Nodes and bones

The main model has 121 to 135 nodes, and 62 to 70 of them are bones. Most hang directly on `Scene Root`. The parts of the steering wheel and the driver's place hang under `steer_master`.

**Each vertex belongs to one bone.** There are no weights, so a part is always stiff. The vertex holds the place of its bone in the bone list of the model, not the number of the node.

| Part | Nodes |
|---|---|
| Body | `safetycell`, `nosecone`, `cockpit`, `driver_surround`, `topcanopy_bm` (engine cover), `sidepod_fl`, `sidepod_fr`, `windscreen`, `halo`, `camera_wing` |
| Floor | `floor_damage_l`, `floor_damage_r`, `diffuser_bm` |
| Front wing | `frontwing_fl_01`, `frontwing_fr_01`, `frontflap_fl`, `frontflap_fr`, `frontspoiler_fm` |
| Rear wing | `rearwing_top`, `rearwingmoving_top`, `rearwingmoving_top_2` |
| Wheels | `wheel_`, `disc_` and `hub_caliper_`, each with `fl`, `fr`, `bl`, `br` |
| Suspension | `suspension_…`, `suspension2_…` to `suspension5_…`, `suspension_spring_…`, `suspension_steeringarm_…` |
| Wheel tethers | `tether_fl`, `tether_fr`, `tether_bl`, `tether_br` |
| Mirrors | `wing_mirror_l`, `wing_mirror_r` |
| Steering wheel | `steering_wheel`, `left_paddle`, `right_paddle`, `mix_dial`, `tyre_dial` |
| Driver | `dummy_driver_position` |

`f` is front and `b` is back, `l` is left and `r` is right. The lists differ a little between the teams. The node `halo` holds only a small piece in the middle, so removing it doesn't remove the halo. Its arch is probably in `safetycell` (guess).

- **Keep the names.** The handling file names parts for its hulls and for damage. [Front wing damage](/reference/data/handling-values#front-wing-damage) lists the pieces that come off and when.
- **Keep the number and order of nodes and bones.** Our cars have the 135 nodes and 70 bones of the car they started from, and they race (seen in game). Whether the game takes another number hasn't been tried.
- **A new part goes on a bone your car doesn't need.** An old car has no `halo` and no `tether_bl`, for example. Move the node to the pivot of the new part and give its vertices that bone.
- **Write both copies.** A change to a node has to be in `?model` and in `?render`. In the game's files the nodes, bones and names of the two are the same, byte for byte.
- **`steering_wheel` is there twice.** One is a child of `steer_master` and is in the bone list. The other is its child and isn't in that list. Go through nodes by number, because a search by name can find the wrong one.

## Detail levels

A car has seven levels, 0 to 6. Each is a mesh of the whole car:

| Level | Triangles | Material pieces | Distance value |
|---|---|---|---|
| 0 | 239,000 to 248,000 | 17 to 19 | 3 |
| 1 | 157,000 to 160,000 | 17 to 19 | 6 |
| 2 | 114,000 to 115,000 | 15 to 18 | 10 |
| 3 | 31,000 to 33,000 | 12 | 25 |
| 4 | 12,000 to 12,600 | 7 to 8 | 50 |
| 5 | 5,900 to 6,200 | 5 to 7 | 80 |
| 6 | 6,900 to 7,200 | 3 | 2000 |

The distances are at the end of the model's header: twice for each of levels 0 to 5, then 2000 once for level 6. That they are metres is a guess.

- **Put your part on every level.** A part that is only on level 0 is gone a few metres away. The game's cars drop small parts on purpose: the halo has no triangles of its own from level 3 on, and level 6 has only 16 to 18 bones left.
- **A piece can have 65,536 vertices at most**, because the triangles are 16-bit numbers. Split a bigger one into two pieces with the same material. The biggest piece of the three cars has 61,289.
- **The list of materials differs from level to level.** Look a piece up by the name of its slot, not by its number.
- **Level 1 has an extra table** with the triangles of each part. Our own cars don't have it, and they race (seen in game). What the game needs it for isn't known.

## Write new shapes into the buffers

All levels and all 70 part models share the same vertex and triangle buffers, and some of them use the same stretch of it. So don't overwrite or empty the old stretch, because you would damage another part. Add the new vertices and triangles at the end and point the mesh there. The old ones stay as unused data: an otherwise unchanged Mercedes grew from 12.1 to 12.8 MB when one brake disc was written anew.

Each vertex needs all of these:

| Value | What to write |
|---|---|
| Position | Relative to the bone |
| Normal | Three numbers for the direction. The fourth isn't free: with 0 the car turns [black under clouds](/reference/mods/car-model-faults#black-car) |
| Tangent | From the texture coordinates |
| Texture coordinates | One or two sets, as the stock piece of that slot has |
| Bone | Number in the bone list, then three more values, see below |

On most pieces, three values follow the bone, and they have more than one use in the game's cars. On the steering wheel the last is 127 or 128, and on the brake discs the first is 0, 63, 127 or 191, one number per wheel. Keep them when you change a stock part. On a new part, write 0.

Two more values have to follow the new shape: the box and the sphere around the car in the header of the model. The box of the game's cars goes exactly around the stored positions of all levels, so around the numbers relative to the bones. It isn't the box of the finished car.

## Material slots

A mesh names a slot, such as `body`. The `GfxMatBindRes` says which material that slot is. The Sauber has 100 of these lists, `emb?context=default` and numbered ones. `emb?context=1` uses `sauber_number_1.material` for the slot `number`. A slot of your own has to be in every list.

| Slot | Used for |
|---|---|
| `body`, `detail`, `generic` | Painted body, small parts, parts that all cars share |
| `carbon_tile_1` to `carbon_tile_4` | Bare carbon |
| `wheel`, `disc` | Wheels, brake discs |
| `number` | Race number |
| `mirror_left`, `mirror_right`, `glass` | Mirror glass, windscreen |
| `rear light` | Rear light |
| `steering wheel`, `lcd`, `digi revs`, `flag` | Steering wheel, its display, rev lights, flag lights |
| `rainbeads` | Rain drops. A second skin over the body |

The names aren't the same on every car. The Mercedes writes `carbon tile 4` with spaces.

A car doesn't need all of them. Our cars of 1950 use five, `body`, `detail`, `glass`, `wheel` and `digi revs`, and they race (seen in game). What a material can do is in [Car materials](/reference/data/car-materials).

## Wheels and brakes

- **Each wheel has three nodes.** `wheel_fl` and `disc_fl` are at the same point, the middle of the wheel. `hub_caliper_fl` is about 10 cm further in and 5 cm further back. Put the turning parts on `wheel_` or `disc_` and the fixed ones on `hub_caliper_`.
- **The axles are in two files.** Move them in the model and in the handling file together. See [Wheels beside their tyres](/reference/mods/car-model-faults#wheels-beside-their-tyres).
- **Move the whole corner.** With `wheel_`, `disc_` and `hub_caliper_` go `suspension_fin_` (front only) and the fixed points at the wheel, `x0_suspension…_fixed_…` and `x0_tether_fixed_…`. The arms and tethers have their nodes at the body, so build them to the new length. Move the matching hulls too.
- **`UseModelPositions`** in `SuspensionSystem/Suspension` is `true` in all 139 handling files of the game that we read. Its name says that the wheels follow the model, but on a car of ours the tyres stood at the places of the handling file (seen in game). So don't rely on it, and write the same places into both files.
- **The sizes of the wheel** are in `SuspensionSystem/Tyre`, front and rear: `TyreRadius` 0.36 m, `TyreWidth` 0.361 m at the front and 0.456 m at the rear, `AlloyRadius` 0.2477 m. Build the rim to your own numbers there.

## Suspension

Each arm is a stiff part with its own bone, and its node sits at the inner end, at the body. At the wheel the model has a fixed point with a matching name: `suspension2_fl` starts at 0.161, 0.288, 1.763 and points to `x0_suspension2_fixed_fl` at 0.613, 0.192, 1.737. When you move an arm, move both. What the game does with the fixed point isn't known. Some arms have more than one.

Let the outer end reach about 30 mm inside the edge of the rim, or there is air between the arm and the wheel. See [Suspension ends too early](/reference/mods/car-model-faults#suspension-ends-too-early).

## Steering wheel

- **The column is the node `steer_master`.** On the Sauber it is at 0, 0.252, 0.688. `steering_wheel` is its child at 0, 0, 0.
- **The wheel turns around the local `z` axis of `steer_master`.** The clip `steering_steer` of the driver turns it. So tilt `steer_master` to the angle of your column and build the wheel flat around that axis. If you only tilt the shape, the wheel wobbles. The driver's place, `dummy_driver_position`, is a child of `steer_master` too and tilts with it, so correct it afterwards.
- **The hands belong to the same clip.** It also moves the hand points, such as `d_lhand_dummy`. Moving those nodes in the model alone doesn't move the hands.
- **Keep your distance from the camera.** See [Cockpit camera](/reference/mods/car-model-faults#cockpit-camera).

## Display, rev lights and dials

The display is a flat plate with the slot `lcd` on the bone `steering_wheel`, 96 x 55 mm on the Sauber. There is no picture in its material `generic_lcd.material`. The game draws the page into a screen texture, and the plate shows it through its texture coordinates: 0 to 1 across and about 0.21 to 0.79 down. A plate of your own needs the same coordinates.

The rev lights are in the slot `digi revs`, with the material `vehicle_revs_type2.material`. It has one picture for off and one for on. The opacity of the "off" picture says which of the 15 lights a pixel belongs to:

| Light | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Opacity (0 to 255) | 255 | 243 | 224 | 204 | 184 | 171 | 158 | 139 | 118 | 99 | 87 | 72 | 53 | 30 | 11 |

A pixel lights up only if its value is within about 2 of one of these. At which engine speed the lights come on is in [Rev lights](/std/systems/car-physics#rev-lights).

**Round dials** can use the slot `digi revs` too. Our cars of 1950 have theirs there, fixed to the body, with our own pictures in place of the stock ones. They show in the cockpit (seen in game). Three things to know:

- Each pixel changes once, from off to on. So a growing arc is possible with these lights, a turning needle isn't.
- The fourth number of the normals matters here as well. With about 0.38, a value that fits displays deep in a modern wheel, our dials were almost black when the car drove towards the sun (seen in game). A dial in an open cockpit should get the value of the body, about 0.8. That this is enough hasn't been seen in game.
- Keep the opacity of the "off" picture at 0 wherever nothing should light up, and check the smaller levels of the picture too. Averaging two values can hit the number of another light.

## Tyres

The tyres are shared by all cars of a package. They are in `teams/common.erp`, and for 2025 also in `teams/common_fom.erp`, under `eaid://f1_2025_vehicle_package/shared/tyres/idf/`: `tyres.idf` for dry tyres and `tyres_wet.idf` for wet ones, with eight detail levels. Their shape changes as they roll, so they are built differently from the rest of the car.

Changing them there changes them for every car that reads that archive, so change both. For tyres of your own, give your cars a package of their own with its own `teams/common.erp`. Then name the tyres in the `Tyres` overrides of both `-carmodel.layer` and `-carshowroommodel.layer`. It has four fields:

```text
tyre model      eaid://my_vehicle_package/shared/tyres/idf/tyres.idf?context=render
tyre wet model  eaid://my_vehicle_package/shared/tyres/idf/tyres_wet.idf?context=render
material        eaid://my_vehicle_package/shared/tyres/idf/tyres.emb
wet material    eaid://my_vehicle_package/shared/tyres/idf/tyres_wet.emb?context=wet
```

Our cars of 1950 do it this way and race on their own tyres (seen in game).

The size of the tyre that drives is in the handling file, not in this model. When `TyreRadius` gets smaller, the car sits lower. Raise the hulls by the same amount.

## Collision hulls

What the car hits other things with isn't the model. It is the section `ConvexHull` in the handling file, a list of simple closed shapes:

| Hull | For |
|---|---|
| `Chassis`, `Chassis_plank`, `Chassis_nose`, `Chassis_susp_fl`, `Chassis_susp_fr` | The body |
| `FrontWing`, `RearWing` | The wings |
| `x0_<node>`, such as `x0_sidepod_fl` or `x0_frontflap_fl` | One part of the model, by the name of its node |

- In the game's files a hull has 8 to 24 vertices, or 2, which mean the two corners of a box. 11 of the Sauber's 45 hulls are such boxes.
- F1 cars have 34 to 51 hulls. The safety cars have two.
- When you move an axle or change the body, move the hulls too. Otherwise the car hits walls with the shape of the old one.
- A [`vehicle.handling`](/std/systems/car-physics#what-isn-t-applied) record doesn't change the vertices of a hull. Put them into the handling file itself.

## Check a part before you drive

These checks need no game. They find most of the faults we had:

1. Every bone number is smaller than the number of bones, and every triangle points to a vertex that exists.
2. The part is on all levels where it should be seen.
3. The triangles face outwards: the cross product of two sides points the same way as the normals.
4. The fourth number of the normals isn't 0 throughout on the body, the small parts or the wheels.
5. `?model` and `?render` have the same nodes.
6. The wheel nodes and the handling file agree to within a few millimetres.
7. The outer ends of the suspension reach into the rim.
8. Every slot in a mesh is in every material list.
9. Resources you didn't want to change are the same, byte for byte.

Then look at the car in the game in this order: in the garage, from the cockpit, from outside in sun and under clouds, and from far away.

## See also

- [Faults of a car model of your own](/reference/mods/car-model-faults) for what goes wrong and what it looks like.
- [Textures and models](/reference/data/textures) and [ERP operations](/reference/ops/erp) for getting the files into the game.
- [Car materials](/reference/data/car-materials) and [Handling values explained](/reference/data/handling-values) for the numbers.
- [Cars](/std/systems/cars) for registering a car and [parts that come off](/std/systems/cars#parts-at-run-time).
