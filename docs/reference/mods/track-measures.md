---
title: Measures of the game's own tracks
description: Lap length, road width, AI gates, track limits, collision, grid, pits, zones and height of F1 25's own tracks, to compare your track with.
---

# Measures of the game's own tracks

When you build a track, it helps to know what the game's own tracks look like in numbers: how far apart the AI gates are, how wide the road is, how big a collision tile gets. This page has those numbers and says how to measure each one on your own track. What the parts are for is in [What's inside a track](/reference/mods/track-contents).

::: warning Not tested in game
These are values of the game's own tracks, not limits of the game. A track outside a range can work, and a track inside all of them can still fail. The limits that are known are in [Known limits](/reference/known-limits#tracks).
:::

The numbers come from the common archive (`<code>_common.erp` in the track's `wep` folder) of 29 of the game's tracks, 3 of them reverse layouts. They were measured in the files only. Tracks are named by their code in the files.

- **Typical** is the middle value of all 29 tracks: half are below it, half above.
- Where a track has many values, such as one gap per gate, its own middle value is used. The text says so with "usual".
- All lengths are in metres. In positions, `x` and `z` are the ground plan and `y` is the height.
- `portimao_common.erp` also holds Imola's lines, track limits, markup and collision. Only the resources with `/tracks/portimao/` in their name count here.

## Where the numbers are

| What | Resource type | On Austria |
|---|---|---|
| AI line | `AISplineData` | `austria_ai_track.aispline` |
| TrackSpace line | `TrackSpace` | `austria_ai_track.trackspacespline` |
| Track limits | `TS` | `austria_common.trackspacedata` |
| Track markup | `TM` | `austria_common.trackmarkup` |
| Collision | `TRN~` | `austria_terrain.idf?context=physics_terrain` |
| Grid and pit boxes | `WOInstances` | `austria-vehicles.layer` |

The first four are binary XML, see [Racing line and other binary XML](/reference/mods/tracks#racing-line-and-other-binary-xml).

## Lap and AI line

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| Lap along the AI line | 3,261 m (`monaco`) | 5,224 m | 6,938 m (`spa_francorchamps`) |
| AI gates of the lap | 243 (`austria_reverse`) | 331 | 484 (`madrid`) |
| Usual gap between two gates | 9.1 m (`monaco`) | 11.6 m | 15.6 m (`spa_francorchamps`) |
| Largest gap on the track | 24 m (`monaco`) | 68 m | 139 m (`shanghai`) |
| Narrowest place between the white lines | 6.5 m (`brazil`) | 11.0 m | 13.2 m (`portimao`) |
| Usual width between the white lines | 9.4 m (`monaco`) | 12.0 m | 14.8 m (`silverstone`, `silverstone_reverse`) |
| Widest place between the white lines | 13.7 m (`monza`) | 17.1 m | 32.9 m (`bahrain`) |
| Corners | 7 (4 tracks) | 12 | 16 (`madrid`) |
| Brake lines | 7 (`austria`) | 14 | 20 (`madrid`) |
| Usual gap between two TrackSpace points | 2.0 m (`jeddah`, `miami`) | 6.3 m | 14.5 m (`melbourne`) |

How to measure:

- **Lap:** take only the gates of the `track` route, without the pit lane. On these tracks they come first in the file: when the `to_link` of that route is 243, they are the first 244 gates. Add up the distances from each gate's `position` to the next, and from the last gate back to the first. On these tracks the racing line runs through the positions: every `racing_line` length is 0.
- **Gap:** the same distances one by one. Sort them, and the one in the middle is the usual gap. The gates stand closer in corners than on straights, so look at the largest gap as well.
- **Width:** at each gate, `length` of `right_white_line` minus `length` of `left_white_line`. Keep the signs: the left one is mostly negative.
- **Corners and brake lines:** count the `corner_start_line` and `brake_line` entries whose `gate_id` is a gate of the lap. Every corner here has an end and at least one brake line between its start and its end, at most 6. No brake line lies outside a corner.

A corner runs from its start gate to the next end gate. Its usual length is 89 to 235 m per track, and the longest one has 596 m (`silverstone`).

The TrackSpace line in the middle of the road is 0.6 to 1.9 % longer than the AI line, mostly because the AI cuts the corners. So say which line you measured when you compare a lap length. Its points are the `Knot` entries of the spline `maintrack`.

## Track limits

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| Volumes along the lap | 100 (`austria`, `austria_reverse`) | 178 | 340 (`jeddah`) |
| Usual length of a volume | 10 m (`monaco`) | 23 m | 34 m (`austria`, `austria_reverse`) |
| Longest volume | 32 m (`monaco`) | 135 m | 287 m (`texas`) |
| Points 2 and 3, usual distance outside the white line | 0.0 m (`jeddah`, `melbourne`) | 0.5 m | 2.3 m (`portimao`) |
| Points 1 and 4, usual distance outside points 2 and 3 | 2 m (`las_vegas`, `monaco`) | 12 m | 44 m (`portimao`) |
| `track_limit` of the AI gates, usual distance outside the white line | -0.3 m (`monaco`) | 0.3 m | 1.4 m (`abu_dhabi`) |

- **Volumes:** count those in the `VolumeList` of the type `main`. The list of the type `pit` is the pit lane.
- **Length:** the distance between the middles of the volume's two gates. The middle lies halfway between `point2` and `point3`.
- **Distance to the white line:** draw both white lines through the AI gates (`position` plus `normal` times the `length` of the white line) as a smooth curve. Then take the shortest distance in the ground plan from point 2 to the right line and from point 3 to the left line, for the first gate of each volume. Straight pieces between the AI gates make the result less exact in corners.
- **Points 1 and 4:** the distance in the ground plan from point 1 to point 2, and from point 4 to point 3.
- **`track_limit`:** at each AI gate, `right_track_limit` minus `right_white_line`, and `left_white_line` minus `left_track_limit`.
- A minus means the point lies inside the white line.
- Each volume starts exactly where the one before it ends, on all 29 tracks.

## Collision

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| Tiles | 150 (`monaco`) | 565 | 1,294 (`imola`) |
| Triangles | 48,961 (`monaco`) | 174,963 | 412,256 (`silverstone`, `silverstone_reverse`) |
| Usual triangles per tile | 144 (`shanghai`) | 313 | 392 (`melbourne`) |
| Triangles of the biggest tile | 894 (`monaco`) | 1,029 | 1,140 (`losail`) |
| Most points in one tile | 535 (`montreal`) | 594 | 714 (`baku`) |

The `TRN~` resource is a package of `.vcqtc` files, one per tile. Each file holds its number of triangles at byte 28 and its number of points at byte 32, counted from 0, both as a 32-bit little-endian number. The counts include the sign tiles. Most tracks have one, `qtsign.vcqtc`. On `jeddah`, `losail`, `shanghai` and `singapore` it is split into 3 to 41 tiles whose names start with `qtsign_`. 7 tracks have more than 1,000 tiles: `imola`, `shanghai`, `silverstone`, `silverstone_reverse`, `spa_francorchamps`, `zandvoort` and `zandvoort_reverse`. [Known limits](/reference/known-limits#tracks) says what happens with too many.

## Grid and pits

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| Usual distance from one grid slot to the next, along the road | 7.9 m (`baku`, `zandvoort_reverse`) | 8.0 m | 8.1 m (`monza`, `zandvoort`) |
| Usual distance from one grid slot to the next, sideways | 4.9 m (`austria`, `austria_reverse`) | 6.8 m | 7.9 m (`singapore`) |
| Usual gap between two pit boxes | 13.0 m (3 tracks) | 14.1 m | 24.1 m (`spa_francorchamps`) |
| Largest gap between two pit boxes | 13.0 m (`zandvoort`, `zandvoort_reverse`) | 22.0 m | 131.2 m (`madrid`) |
| Length of the pit line `pit_1` | 771 m (`monaco`) | 1,415 m | 1,770 m (`austria`, `austria_reverse`) |
| Stretch with the pit limiter | 230 m (`brazil`) | 352 m | 556 m (`silverstone_reverse`) |

- **Slots and boxes:** they are `VehiclePlacement` objects of the groups `GridWheelMarker` and `Pit`. The number is their `Id`, and the one without an `Id` is number 1. In the `transform`, the last row is the position and the third row is the direction the car faces. Measure from one number to the next in the ground plan. Split the grid distance into a part along the direction the car faces and a part sideways.
- **Number:** the common archive has 22 slots, or 24 on `austria_reverse` and `madrid`, and 10 boxes on every track. The archives of a season add the rest. `<code>_f1_26.erp` adds box 11 on 28 tracks, and `<code>_f1_26_myteam.erp` adds slots 23 and 24 and boxes 11 and 12 on 26. On `austria_reverse` and `madrid` the second one adds only the two boxes, because the slots are already there. `portimao` gets nothing from the first and only box 11 from the second.
- **Order:** the box numbers rise in driving direction, except on `suzuka`, where they fall.
- **Limiter:** the length of `pit_1` times the difference between `End` and `Start` of `pit_limiter_on`.

The lap starts at the first point of the TrackSpace line `maintrack`, and the track markup counts from there. The first grid slot is mostly not behind that point. On 24 of the 29 tracks it lies past it, by 21 to 308 m. It lies before it on `austria_reverse`, `melbourne`, `monaco`, `montreal` and `zandvoort_reverse`. Probably the point is the finish line, and most tracks have a separate start line further on.

## Zones

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| DRS zones (`drs_activation_...`) | 1 (4 tracks) | 2 | 4 (`melbourne`, `singapore`) |
| DRS zone, length | 338 m (`melbourne`) | 614 m | 1,039 m (`mexico`) |
| Straight mode zones (`x_mode_...`) | 0 (`monaco`, `portimao`) | 4 | 5 (3 tracks) |
| `x_mode` zone, length | 195 m (`melbourne`) | 549 m | 1,748 m (`las_vegas`) |
| Marshal light zones | 10 (`zandvoort`, `zandvoort_reverse`) | 15 | 20 (3 tracks) |
| Marshal light zone, length | 73 m (`monaco`) | 312 m | 1,293 m (`miami`) |
| Start of sector 2, share of the lap | 23 % (`abu_dhabi`) | 33 % | 45 % (`mexico`) |
| Start of sector 3, share of the lap | 54 % (`las_vegas`) | 69 % | 81 % (`suzuka`) |

- **Length:** `End` minus `Start`, times the length of `maintrack`. `Start` and `End` are shares of the line, from 0 to 1. When `End` is smaller than `Start`, the zone runs over the start of the lap, so add 1 first. In the three rows with a length, "typical" is the middle value of all 65 DRS zones, all 92 `x_mode` zones and all 450 marshal light zones.
- Two DRS zones can share one place where DRS is measured (`drs_detection_...`). `hungaroring`, `madrid`, `melbourne`, `mexico`, `montreal` and `singapore` have fewer of these places than zones. On `hungaroring`, `madrid` and `melbourne` the two zones have the same number and a letter, such as `drs_activation_1a` and `drs_activation_1b`.
- Every track has 3 sectors, `sector1` to `sector3`. The marshal light zones (`marshal_light_placement_...`) cover the whole lap once, without a hole or an overlap.
- An `x_mode_..._partial` zone ends where the full zone of the same number ends, and starts 15 to 360 m later, usually 60 m. 14 of the 92 full zones have no partial one. Zones with `pit` in their name lie on the pit line and aren't counted here.

## Height

| Measure | Smallest | Typical | Largest |
|---|---|---|---|
| Highest minus lowest point of the AI line | 2 m (`melbourne`) | 16 m | 102 m (`spa_francorchamps`) |
| Steepest climb over 100 m | 0.6 % (`melbourne`, `mexico`) | 5.0 % | 14.7 % (`spa_francorchamps`) |
| Steepest descent over 100 m | 0.7 % (`mexico`) | 5.2 % | 12.0 % (`austria_reverse`) |

Take the height `y` of the AI line at a place and 100 m further on, measured in the ground plan. Between two gates, take the height in between. The difference in metres is the slope in percent. Do this for every metre of the lap and keep the largest value in each direction. Shorter pieces can be steeper.

## All tracks

Width is the usual width between the white lines. "Slot 1" is how far the first grid slot lies past the start of the lap along `maintrack`, with a minus when it lies before it. Slope is the steepest climb / descent over 100 m. Lengths are in metres.

| Track | Lap | Gates | Width | Corners | Volumes | Tiles | Triangles | Slot 1 | Pit line | DRS | `x_mode` | Marshal | Height | Slope (%) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `abu_dhabi` | 5,214 | 321 | 13.8 | 12 | 191 | 898 | 264,191 | 109 | 1,348 | 2 | 4 | 20 | 10 | 4.0 / 3.2 |
| `austria` | 4,292 | 244 | 12.1 | 7 | 100 | 459 | 165,005 | 134 | 1,770 | 3 | 4 | 13 | 63 | 11.9 / 8.3 |
| `austria_reverse` | 4,291 | 243 | 12.1 | 7 | 100 | 459 | 165,005 | -161 | 1,770 | 3 | 4 | 13 | 63 | 8.3 / 12.0 |
| `bahrain` | 5,350 | 328 | 13.7 | 9 | 149 | 813 | 308,082 | 246 | 1,149 | 3 | 4 | 17 | 17 | 3.6 / 5.0 |
| `baku` | 5,950 | 400 | 11.4 | 14 | 165 | 476 | 174,963 | 102 | 1,494 | 2 | 2 | 20 | 26 | 7.4 / 9.1 |
| `brazil` | 4,217 | 287 | 11.2 | 11 | 162 | 565 | 114,794 | 56 | 1,711 | 2 | 2 | 16 | 43 | 9.8 / 11.9 |
| `catalunya` | 4,619 | 301 | 10.9 | 10 | 124 | 661 | 185,529 | 155 | 1,494 | 2 | 2 | 15 | 30 | 6.3 / 5.8 |
| `hungaroring` | 4,322 | 331 | 10.1 | 13 | 110 | 454 | 118,900 | 21 | 1,236 | 2 | 4 | 17 | 35 | 5.8 / 7.3 |
| `imola` | 4,868 | 354 | 10.1 | 10 | 218 | 1,294 | 323,054 | 219 | 1,346 | 1 | 3 | 18 | 34 | 8.3 / 8.0 |
| `jeddah` | 6,096 | 383 | 12.0 | 12 | 340 | 265 | 113,281 | 248 | 1,249 | 3 | 4 | 14 | 3 | 1.6 / 1.5 |
| `las_vegas` | 6,155 | 351 | 11.9 | 9 | 243 | 254 | 102,811 | 36 | 1,595 | 2 | 3 | 16 | 16 | 1.3 / 2.6 |
| `losail` | 5,358 | 340 | 11.9 | 12 | 245 | 866 | 352,967 | 277 | 1,742 | 1 | 4 | 15 | 4 | 0.9 / 1.0 |
| `madrid` | 5,330 | 484 | 12.1 | 16 | 259 | 294 | 121,898 | 186 | 1,490 | 2 | 2 | 13 | 25 | 8.0 / 5.2 |
| `melbourne` | 5,224 | 386 | 12.1 | 13 | 154 | 461 | 191,661 | -2 | 1,202 | 4 | 5 | 20 | 2 | 0.6 / 0.8 |
| `mexico` | 4,456 | 273 | 12.2 | 10 | 116 | 279 | 115,446 | 240 | 1,527 | 3 | 3 | 13 | 3 | 0.6 / 0.7 |
| `miami` | 5,333 | 316 | 12.2 | 11 | 295 | 476 | 159,611 | 134 | 1,221 | 3 | 3 | 12 | 4 | 3.2 / 2.2 |
| `monaco` | 3,261 | 319 | 9.4 | 15 | 269 | 150 | 48,961 | -4 | 771 | 1 | 0 | 18 | 42 | 9.5 / 8.1 |
| `montreal` | 4,312 | 285 | 11.8 | 7 | 178 | 368 | 107,672 | -16 | 1,223 | 3 | 4 | 15 | 9 | 2.8 / 2.8 |
| `monza` | 5,766 | 299 | 10.2 | 7 | 193 | 435 | 117,983 | 308 | 1,415 | 2 | 4 | 17 | 13 | 1.7 / 2.5 |
| `portimao` | 4,588 | 332 | 13.7 | 14 | 194 | 600 | 220,981 | 265 | 1,523 | 2 | 0 | 16 | 29 | 8.6 / 11.8 |
| `shanghai` | 5,370 | 296 | 13.0 | 8 | 142 | 1,017 | 214,160 | 177 | 1,737 | 2 | 4 | 19 | 7 | 3.1 / 6.0 |
| `silverstone` | 5,813 | 341 | 14.8 | 12 | 151 | 1,043 | 412,256 | 132 | 1,549 | 2 | 4 | 14 | 11 | 1.8 / 3.4 |
| `silverstone_reverse` | 5,801 | 343 | 14.8 | 13 | 152 | 1,043 | 412,256 | 90 | 1,549 | 2 | 5 | 14 | 11 | 3.4 / 1.8 |
| `singapore` | 4,881 | 353 | 12.0 | 13 | 139 | 206 | 80,506 | 166 | 1,049 | 4 | 5 | 15 | 3 | 2.0 / 1.0 |
| `spa_francorchamps` | 6,938 | 401 | 9.7 | 14 | 186 | 1,239 | 349,887 | 120 | 1,201 | 2 | 4 | 18 | 102 | 14.7 / 7.6 |
| `suzuka` | 5,756 | 356 | 10.1 | 15 | 201 | 951 | 275,140 | 298 | 1,343 | 1 | 2 | 14 | 40 | 7.6 / 7.4 |
| `texas` | 5,418 | 344 | 14.1 | 13 | 127 | 571 | 126,400 | 280 | 1,150 | 2 | 3 | 18 | 30 | 12.2 / 10.5 |
| `zandvoort` | 4,194 | 290 | 11.9 | 12 | 230 | 1,015 | 341,464 | 60 | 1,599 | 2 | 2 | 10 | 9 | 5.9 / 5.0 |
| `zandvoort_reverse` | 4,192 | 302 | 11.9 | 13 | 230 | 1,015 | 341,464 | -93 | 924 | 2 | 2 | 10 | 9 | 5.0 / 6.3 |

## See also

- [What's inside a track](/reference/mods/track-contents) for the lines, zones and layers.
- [Track packages](/reference/mods/tracks) for the racing line's rules and the checks of the build.
- [Known limits](/reference/known-limits#tracks) and [What crashes the game](/reference/crash-causes#tracks).
- [Add a track](/make/track) for the whole way from the files to the game.
