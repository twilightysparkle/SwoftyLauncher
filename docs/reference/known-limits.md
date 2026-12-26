---
title: Known limits
description: The fixed limits of F1 25 a mod can reach, where each number comes from, what happens past it, and which can be raised.
---

# Known limits

F1 25 has fixed limits for what a track can hold and what it can draw. Past some of them the game crashes. Past others, objects are missing without a message. This page lists the limits known so far. [Add a track](/make/track#keep-the-object-count-below-24-000) has the advice for authors, and [What crashes the game](/reference/crash-causes) lists crashes by address.

**Source** says where a number comes from:

- **Code**: read from the game's code. What happens past it follows from the code and hasn't been tested, unless the row says so.
- **Config**: a value in the game's own settings file.
- **Test**: seen in game.
- **Estimate**: worked out from tests or other values.
- **Core**: the number stands in the launcher's source or its documentation, and wasn't read again in the game's code for this page.

**Checked with** is the Steam version of the game. "Not recorded" means that nobody wrote the version of the test down.

Where Swofty's core raises or guards a limit, that is the state of launcher 1.13.43.

## Watch out for

**More than 26 cars in a formation lap.** Read from the code, not tested. The addresses are from Steam 1.0.141.

- The game keeps 26 entries of `0x4c` bytes for the formation lap, from `+0x29c` of its object. `Sess_FormationLap_CacheVehicleOnMsg` (`0x140b81d40`) fills them.
- The branch at `0x140b81de1` doesn't check the number of the car. It passes the address of the entry on to `0x140b81a90` (`0x140b81e1a`). For the 27th car, number 26, that address is `+0xa54`, behind the last entry. An entry there would reach over the pointers at `+0xa70` and `+0xa80`, which the function uses itself.
- Inferred: `0x140b81a90` fills the entry and so overwrites the pointers. That function isn't used as evidence here. If it does, a crash is possible.
- The other branch checks the number before it uses the entry (`0x140b81dc0`, `0x140b81e76`). When its slot is empty, it first writes a pointer into a second table (`0x140b81e6e`). The size of that table isn't known.
- A guard could check the number in both branches before the entry or the second table is used, and skip 26 and above. Those cars would have no stored formation lap data. The save function (`0x140b82580`) writes only 26 entries as well.

## Tracks

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Collision tiles | 1,500, shared with other large collision objects | Config. The core reads the same number in game | The last tiles are missing without a message, and cars fall through the ground. A track with 1,663 tiles did this in a test | Yes. The core makes it 8,192 (#1533) | 1.0.145; test not recorded |
| AI markers of one kind on one route | 256 | Code and test | A crash as the track loads | Guarded by the core (#1530) | 1.0.141; test not recorded |
| TrackInfo height tiles | 99 | Code and test | A crash as the session ends | Yes. The core sizes it to the track (#1810) | 1.0.141; test not recorded |
| Marshal light zones | 21 | The launcher's own check (#1987) | Wrong values in the UDP telemetry | No. The launcher warns (#1987) | 1.0.141 |
| Track limit volumes | 65,535, about 21,800 sections | Code | The wrong volume is used | Not needed | 1.0.141 |

[Limits the build warns about](/reference/mods/tracks#limits-the-build-warns-about) explains the warnings.

## Rendering

### Objects placed on the track

F1 25 keeps two lists of objects, a **fixed list** and a **moving list**. The game looks up an object's name in the track's visibility data (the `PVSObjIDRes` resource). Which list an object without a matching name ends up in isn't known, because the code and a crash disagree. The code marks such an object for the moving list when it makes it. In the one crash looked at, the test package had switched off every name in that data, but the fixed list held about 28,000 objects and the moving list was empty. Something may move the objects later. That part wasn't read.

Both lists hold everything that is loaded, not only what the camera sees. World layers make no difference.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Fixed list, per camera check | 26,752 objects | Code | Objects after that number can go missing at random. A crash is possible: two ways were found in the code. One [crash report](/reference/crash-causes#native-addons) shows the first, with about 28,000 objects. There was no counter-test in game | No, judging from the code. It needs a change to the game's own function | 1.0.141 |
| Object numbers in the visibility data | 28,500 | Code | The number is used without a check, outside its table | No, judging from the code. Use lower numbers | 1.0.141 |
| Moving list | 32,767 objects | Code | Objects past it aren't removed cleanly, and a crash is possible. Not tested | Not tested | 1.0.141 |
| `Renderer.maxStaticInstances`, `Renderer.maxPVSRenderInstances` | 24,500 and 24,800 | Config | No problem seen. They set the size the lists start with, and the game's own Bahrain works with 26,968 objects | Not needed. A test with 60,000 crashed, on a track with too many objects in the fixed list. Whether the settings played a part isn't known | 1.0.141 |
| Moving parts with their own number (wheels, loose parts) | 16,384 | Code | A new part gets number 0, which many objects can share | Not needed | 1.0.141 |

The limit of 26,752 could explain what one track author saw: everything with 24,495 objects, and invisible walls that still stop a car with 30,602. That is a guess, because it isn't known how many of that track's objects were in the fixed list. The number of objects in the track's files is also not the number in the list, because not every placed object is a model. That's why the game's own Bahrain works with 26,968.

To check a track, count all its placed models, also hidden and parked ones, with or without a name in `PVSObjIDRes`. Keep the count below 26,752. Then this limit isn't the cause.

How the game reads this list was followed in the main function only. Two helper functions it can use instead weren't read.

### Trees

The exact number for one SpeedTree model, and what it counts, isn't known. The source is tests by two track authors, not the game's code, and their game version wasn't recorded:

- 5,868 of one model in one layer: everything was drawn.
- 7,477 in one layer: almost the whole track was missing. Split over two layers, part of it came back.
- 6,002 of one model, next to 4,131 of a second one: almost the whole track was missing. This was the other author's track.

So the limit is probably between 5,868 and 6,002, and it may count for each layer. Stay at 3,900, the number [the track guide](/make/track#place-each-tree-model-at-most-3-900-times) gives.

The game's list for moving objects starts with room for 6,000. That isn't the tree limit: it is only the size the list starts with.

### Drawing one frame

These depend on what the camera sees, so a track can look right in one place and lose objects in another.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Model parts of all loaded models | 94,208 | Test: the core logs it. The most in use at once in our logs was 71,338 | The game stops itself (`0xDEADDEAD`) | Not tested | 1.0.141; logs 1.0.145 |
| Objects in ray tracing | 26,624 or 49,152 | Code. Both numbers are there, but not which one is the limit | The rest is left out of ray tracing | Not tested | 1.0.141 |
| Messages to the renderer | 262,144 bytes per buffer | Test | The rest of the frame uses slower buffers, and the game logs `Message queue overflow!` | Not needed | 1.0.145 |

### Textures and materials

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Memory for the large levels of streamed textures | 256 to 2,048 MiB, set by the player's texture option | Config for the sizes, code for the rest | The texture stays at its small level and looks blurred. While memory is short, all streamed textures get less sharp step by step, the game's own too. They recover when there is room | Yes, with a higher texture option | 1.0.141 |
| Texture levels loaded in one step | The free part of the texture memory and of a temporary heap. The heap is probably `EGO_GFX_STREAM_TEMP` with 200 MiB | Code. The 200 MiB are from the config, and the link between the two is inferred | A smaller level is taken, so the texture is blurred. The game writes a message only with its log channel on | Not tested | 1.0.141 |
| Materials, copies included | 65,536 | Code | A slot in use is overwritten without a check. The result on screen isn't known | No. The number has 16 bits | 1.0.141 |
| Rendered images in menus and the HUD | 1,000 at the same time | Code | A name is used twice without a check. The result on screen isn't known | Not tested | 1.0.141 |

### Crowd, light and plants

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Spectators of one zone in one detail level | 65,535 | Code. Not all of it was read, and a check in the functions that call it isn't ruled out | The counter starts again at 0. What that does on screen isn't known | No. Split a large stand into several zones | 1.0.141 |
| Distance setting of flat spectators | 1,500, 1,500, 2,700 and 4,000, by quality | Config. The game reads the setting | Probably not drawn | Not tested | 1.0.141 |
| Night shadows | 4 | Code. That one entry is one light source is inferred | The loop has no check, and there is room for exactly 4 | No, judging from the code. The number is fixed there | 1.0.141 |
| Kinds of small 3D plants | 16 | Code. That it counts kinds is inferred | Not known | Not tested | 1.0.141 |

## Cars and races

[The grid](/std/systems/index#the-grid) has the limits for the number of cars: vehicle slots, the AI table and the slots of each track. These come on top:

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Cars remembered in the formation lap | 26 | Code | A crash is possible, see [Watch out for](#watch-out-for). Saving leaves out cars from the 27th on | Not tested | 1.0.141 |
| Laps kept for each car | 200 | Code | One place that stores lap times goes back to the first entry after 200 (`0x142f31d10`). What the game does from lap 201 on isn't known | Not tested | 1.0.141 |
| Grid slots | 32 | Code | Not known | No, judging from the code | 1.0.141 |
| Garage crews | 32 | Code | The game's loops stop at 32 | No, judging from the code | 1.0.141 |
| Stickers on one painted part | 128 | Code. The functions that call it weren't read, a check there isn't ruled out | The rest is left out without a message | Not tested | 1.0.141 |
| Areas of one sticker set | 32 | Code. The functions that call it weren't read, a check there isn't ruled out | The copy loop has no check. Memory behind it could be overwritten | Not tested | 1.0.141 |
| Points places | 26 | Core | Not known | Not known | Launcher 1.13.43 |

## Seasons and careers

[Limits the build warns about](/reference/ops/database#limits-the-build-warns-about) and [Stat ids](/reference/ops/database#stat-ids) have the limits of the database. [The career's limits](/std/systems/career#readiness-and-limits) has the ones of a career.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Save numbers (`mss_id_pool`), for the save made during a session | 64 | Code | When all are taken, number 0 is given again (`0x142d659c7`), so two saves can share the name `midsessions0`. That the older one is then overwritten is inferred | Not tested | 1.0.141 |

This is not a limit of 64 saves: the list of saves grows. The game also frees these numbers wrongly (`0x1429d28bf`, `0x1429d445f`): it builds the mask with 32 bits. Freeing a number from 32 to 62 leaves it taken and can free the number 32 below it instead. Freeing number 31 or 63 frees 31 to 63 together. So numbers can run out or be used twice before 64 are in use. This follows from the code and hasn't been seen in game.

No fixed limit was found for the races of a season, the parts of a car or the tyre compounds. That doesn't mean there is none.

## Menus

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Season boxes, all addons together | 255 | Core | The core refuses the box and writes the reason to the log | No. The game counts them in one byte | Launcher 1.13.43 |

[Limits of a menu](/reference/ui/editing-menus#limits) and [the limits of the UI system](/std/systems/ui#readiness-and-limits) have the rest.

### Text and pictures in one frame

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Characters of all 2D text | 5,000 (`Renderer.UI.max2dCharacterInstances`) | Config for the number, code for the rest | A text that doesn't fit is left out as a whole. Shorter ones after it can still fit | The game reads the setting. Not tested | 1.0.141 |

## Sound, cutscenes and replay

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Open sound files | 64 | Code | The file isn't opened and that sound is probably silent | Not tested | 1.0.141 |
| Reverb zones at the same time | 5, probably the listener's and 4 next to it | Code | The others probably wait. It doesn't limit the zones of a track | Not needed | 1.0.141 |
| Camera changes in a cutscene | One on and one off in a frame | Code | The first one counts, the rest is dropped | Not needed. Put the changes in different frames | 1.0.141 |
| Camera number of a cutscene | The number of its cameras | Code | A wrong number gives camera 0 | Not needed | 1.0.141 |
| Replay pages | Room for 20 in a ring. The number in use isn't known | Code | The oldest page is overwritten. That the race goes on is inferred | Not tested | 1.0.141 |

## Settings with an unknown effect

The game reads these settings. Whether they are hard limits, and what happens past them, isn't known:

- `Renderer.Gfx.hintMaxIds`, `hintMaxSRVs`, `hintMaxSurfaces` and `hintMaxBuffers`
- `Renderer.Gfx.CarDamage.maxCollisionsPerVehicle`
- `Audio.maxNumOccluders`
- `Renderer.UI.Draw.maxShapeInstanceCount`

## Memory

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| `GAME_DEFAULT` (AI tables) | 390 MiB | Code and test | The game stops itself | Yes. The core makes it 1,024 MiB, or 640 MiB on a PC with less than 12 GiB of memory. `SWOFTY_GAME_HEAP_MB` changes it | 1.0.141; test not recorded |
| `RACE` (driver heads, helmets, names) | 20 MiB | Code and test | The game stops itself | Yes. The core makes it 64 MiB. `SWOFTY_RACE_HEAP_MB` changes it (#1992) | 1.0.145 |
