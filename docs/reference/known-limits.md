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
| Tracks in one game | 64 with track data, 35 of them the game's own | Code and test | A black screen after the EA logo | Not by default: the launcher [leaves tracks out](/reference/installing-tracks). On Steam 1.0.145 and EA App 1.0.145 `SWOFTY_TRACK_LIMIT_GUARD=1` lifts it to 254, 43 of them the game's own, but not in rooms or co-op careers | 1.0.145, with 95 tracks |
| Marshal light zones | 21 | The launcher's own check (#1987) | Wrong values in the UDP telemetry | No. The launcher warns (#1987) | 1.0.141 |
| Track limit volumes | 65,535, about 21,800 sections | Code | The wrong volume is used | Not needed | 1.0.141 |

[Limits the build warns about](/reference/mods/tracks#limits-the-build-warns-about) explains the warnings.

## Rendering

### Objects placed on the track

F1 25 keeps two lists of objects, a **fixed list** and a **moving list**. The game looks up an object's name in the track's visibility data (the `PVSObjIDRes` resource). Which list an object without a matching name ends up in isn't known, because the code and a crash disagree. The code marks such an object for the moving list when it makes it. In the one crash looked at, the test package had switched off every name in that data, but the fixed list held about 28,000 objects and the moving list was empty. Something may move the objects later. That part wasn't read.

Both lists hold everything that is loaded, not only what the camera sees. World layers make no difference.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Fixed models that are drawn, per session | about 25,000 | Seen in game on two tracks, cause not found in the code | The models after that aren't drawn. No crash | Not known. Raising the two settings below is dangerous | not recorded |
| Fixed list, per camera check | 26,752 objects, reached only with raised settings as far as is known | Code | Objects after that number can go missing at random. A crash is possible: two ways were found in the code. One [crash report](/reference/crash-causes#native-addons) shows the first, with about 28,000 objects. There was no clean counter-test in game | No, judging from the code. It needs a change to the game's own function | 1.0.141 |
| Object numbers in the visibility data | 28,500 | Code | The number is used without a check, outside its table | No, judging from the code. Use lower numbers | 1.0.141 |
| Moving list | 32,767 objects | Code | Objects past it aren't removed cleanly, and a crash is possible. Not tested | Not tested | 1.0.141 |
| `Renderer.maxStaticInstances`, `Renderer.maxPVSRenderInstances` | 24,500 and 24,800 | Config | They set the size the lists start with. Models past about 25,000 aren't drawn, see below. Whether these settings cause that isn't known | Don't raise them. A test with 60,000 crashed, on a track with too many objects in the fixed list. Whether the settings played a part isn't known | 1.0.141 |
| Start of the last table in one layer file | 8,388,608 bytes (8 MiB), see [One layer file](#one-layer-file) | Code, confirmed in game | Every object of the layer is missing. No crash | Not tested. Split the layer into two | 1.0.141 (code), 1.0.145 (game) |
| Moving parts with their own number (wheels, loose parts) | 16,384 | Code | A new part gets number 0, which many objects can share | Not needed | 1.0.141 |

**Keep the fixed models of a track below 24,000.** Past about 25,000, the rest isn't drawn. Screenshots of two tracks show it, both with the game's own settings and with every name in `PVSObjIDRes` switched off. The place is a model's number when you count the fixed models in the order of the track's `World` resources, the common one first and then the one of the season:

| Fixed models per session | Fence without a gap up to place | The same fence model after that |
|---|---|---|
| 33,138 | about 24,990 | None of about 595 pieces in front of the camera, from place 27,505 on |
| 26,127 | at least 24,880 | Single pieces up to about 25,050, none from place 25,144 on |

Within each track, the pieces that were drawn and those that weren't are the same model in the same layer. Only their place differs. The game didn't crash.

Why it stops there isn't known. `Renderer.maxStaticInstances` is 24,500, close to it, but the code that was read lets the list grow, and part of the way to it wasn't read. With both settings raised to 60,000, about 28,000 objects got into the list, and the game crashed. So the 26,752 matters only with raised settings, as far as is known.

To check a track, count the fixed models of all layers that one session loads: the common ones and those of one season. Count hidden and parked models too. Leave out objects without a model and those with the template `PhysicsEntity`. The game's own Bahrain has 26,968 objects in its files by a track author's count, but only 21,742 fixed models per session at most. Spa has 20,688. The limit also fits what one track author saw: everything with 24,495 objects, and invisible walls that still stop a car with 30,602. Which of those objects were fixed models isn't known.

Remove models you don't need instead of parking them under the track. In a test in game, a track with 29,199 placed models, 20,433 of them parked, didn't show a flag of the game's own intro. With 17,846 parked models removed, the flag was there. That fits this limit but doesn't prove it, because the game was installed again between the two runs.

How the game reads this list was followed in the main function only. Two helper functions it can use instead weren't read.

### One layer file

Every file in the game's `!pkg` format, such as an object layer (`WOInstances`), is a set of tables. The game keeps only 23 bits of a table's address in the file. A table that starts at 8,388,608 bytes or later is looked for in the wrong place. The game doesn't find the table's tag there and refuses the whole file (`Vm_Open_Pkg` `0x143927510`, `Vm_Pkg_ResolveValueTables` `0x1439272e0`). For an object layer, that means all its objects are missing. The game doesn't crash.

What counts is where the last table starts, not the size of the file. If a layer gets too big, split it into two layers. A split of a layer this big wasn't tested.

A test in the game confirms it, on version 1.0.145.2472. Two packages had the same 18,800 trees in one layer and differed only in the number of unused names in it:

| Last table starts at | Size of the layer | What the game drew |
|---|---|---|
| 8,338,560 bytes, 50 KB before the limit | 9.10 MiB | All trees |
| 8,438,608 bytes, 50 KB past the limit | 9.20 MiB | Not a single tree. The rest of the track was there |

In the second package the last three tables start past the limit, so the test doesn't show which of them matters. The launcher's log had no line about the missing layer.

It also fits older tests of one track. The track was drawn when the last table of its tree layer started at 8,273,376 bytes. It was almost empty with about 8,397,260 bytes, a number worked out later because that package no longer exists. In 275 track files of the game, no table starts later than 6,979,232 bytes. The limit was already known for HUD files ([HUD files](/reference/ops/hud), #1359 and #2289).

### Trees

Whether the game has a fixed limit for SpeedTree trees, and what it counts, isn't known. The source is tests in the game by two track authors, not its code. The tests with 8,004, 10,204, 15,500 and 18,800 trees ran on one track, on game version 1.0.145.2472. For the others the version wasn't recorded. The game has older tree models, whose names start with `st_`, and newer ones with `spt_`:

| Author | Most placed tree model | Its type | Trees in total | What the game drew |
|---|---|---|---|---|
| First | 5,868 in one layer | not known | not known | Everything |
| First | 7,477 in one layer | not known | not known | Almost nothing of the track |
| First | 7,477, split over two layers | not known | not known | Part of the track |
| Second | 3,900, four models with that many each | `st_` | 15,600 | Everything |
| Second | 6,002, and 4,131 of a second model | `st_` | 16,142 | Almost nothing of the track |
| Second | 6,100, in one layer and in two | `spt_` | 10,204 | Everything |
| Second | 6,100 in one layer | `st_` | 10,204 | Everything |
| Second | 3,900 in one layer | `st_` | 8,004 | Everything |
| Second | 1,387 | `st_` | 15,500 | Everything |
| Second | 1,800 | `st_` | 18,800 | Everything |

So neither the number per model nor the total alone explains the empty tracks. For the track with 16,142 trees, the cause is most likely the tree layer's file: its last table started past 8 MiB, see [One layer file](#one-layer-file). For the first author's tests the file sizes aren't known. Many of one model and many in total weren't tested together.

One older case stays open. A track with 18,758 trees showed only their shadows, not the trees. The shadows mean that the layer was loaded, so the 8 MiB limit doesn't explain it. That track had about 46,800 objects or more, a number worked out later. That is far above the [about 25,000 fixed models](#objects-placed-on-the-track) the game draws, which could be the reason, but it wasn't tested.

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
