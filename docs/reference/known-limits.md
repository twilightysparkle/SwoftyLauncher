---
title: Known limits
description: The fixed limits of F1 25 a track with a lot of scenery can reach, where each number comes from, what happens past it, and which can be raised.
---

# Known limits

F1 25 has fixed limits for what a track can hold and what it can draw. Past some of them the game crashes. Past others, objects are missing without a message. This page lists the limits known so far for tracks, rendering and memory. [Add a track](/make/track#keep-the-object-count-below-24-000) has the advice for authors, and [What crashes the game](/reference/crash-causes) lists crashes by address.

**Source** says where a number comes from:

- **Code**: read from the game's code. What happens past it follows from the code and hasn't been tested, unless the row says so.
- **Config**: a value in the game's own settings file.
- **Test**: seen in game.
- **Estimate**: worked out from tests or other values.

**Checked with** is the Steam version of the game. "Not recorded" means that nobody wrote the version of the test down.

Where Swofty's core raises or guards a limit, that is the state of launcher 1.13.43.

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

F1 25 keeps two lists of objects. An object is in the **fixed list** when its name is in the track's visibility data (the `PVSObjIDRes` resource). Every other object is in the **moving list**, also when it never moves. A track with no visibility data of its own has all its objects in the moving list.

Both lists hold everything that is loaded, not only what the camera sees. World layers make no difference.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Fixed list, per camera check | 26,752 objects | Code | Objects after that number can go missing at random. A crash is possible: two ways were found in the code. Not tested | No, judging from the code. It needs a change to the game's own function | 1.0.141 |
| Object numbers in the visibility data | 28,500 | Code | The number is used without a check, outside its table | No, judging from the code. Use lower numbers | 1.0.141 |
| Moving list | 32,767 objects | Code | Objects past it aren't removed cleanly, and a crash is possible. Not tested | Not tested | 1.0.141 |
| `Renderer.maxStaticInstances`, `Renderer.maxPVSRenderInstances` | 24,500 and 24,800 | Config | No problem seen. They set the size the lists start with, and the game's own Bahrain works with 26,968 objects | Not needed. A test with 60,000 crashed | 1.0.141 |
| Moving parts with their own number (wheels, loose parts) | 16,384 | Code | A new part gets number 0, which many objects can share | Not needed | 1.0.141 |

The limit of 26,752 could explain what one track author saw: everything with 24,495 objects, and invisible walls that still stop a car with 30,602. That is a guess. It applies only when that track has visibility data for its objects, which isn't known. The number of objects in the track's files is also not the number in the list, because not every placed object is a model. That's why the game's own Bahrain works with 26,968.

To check a track, count its placed models whose name is in its `PVSObjIDRes`. Below 26,752 this limit isn't the cause.

How the game reads this list was followed in the main function only. Two helper functions it can use instead weren't read.

### Trees

The exact number for one SpeedTree model, and what it counts, isn't known. The source is tests by two track authors, not the game's code, and their game version wasn't recorded:

- 5,868 of one model in one layer: everything was drawn.
- 7,477 in one layer: almost the whole track was missing. Split over two layers, part of it came back.
- 6,002 of one model, next to 4,131 of a second one: almost the whole track was missing. This was the other author's track.

So the limit is probably between 5,868 and 6,002, and it may count for each layer. Stay at 3,900, the number [the track guide](/make/track#place-each-tree-model-at-most-3-900-times) gives.

The game's list for moving objects starts with room for 6,000. That isn't the tree limit: the list counts all objects together.

### Drawing one frame

These depend on what the camera sees, so a track can look right in one place and lose objects in another.

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| Model parts of all loaded models | 94,208 | Test: the core logs it. The most in use at once in our logs was 71,338 | The game stops itself (`0xDEADDEAD`) | Not tested | 1.0.141; logs 1.0.145 |
| Objects in ray tracing | 26,624 or 49,152 | Code. Both numbers are there, but not which one is the limit | The rest is left out of ray tracing | Not tested | 1.0.141 |
| Messages to the renderer | 262,144 bytes per buffer | Test | The rest of the frame uses slower buffers, and the game logs `Message queue overflow!` | Not needed | 1.0.145 |

## Memory

| Limit | Number | Source | Past it | Can it be raised? | Checked with |
|---|---|---|---|---|---|
| `GAME_DEFAULT` (AI tables) | 390 MiB | Code and test | The game stops itself | Yes. The core makes it 1,024 MiB, or 640 MiB on a PC with less than 12 GiB of memory. `SWOFTY_GAME_HEAP_MB` changes it | 1.0.141; test not recorded |
| `RACE` (driver heads, helmets, names) | 20 MiB | Code and test | The game stops itself | Yes. The core makes it 64 MiB. `SWOFTY_RACE_HEAP_MB` changes it (#1992) | 1.0.145 |
