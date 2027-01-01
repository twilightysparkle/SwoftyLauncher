---
title: What crashes the game
description: Crashes an addon's own data or code causes in F1 25, each traced to one rule it broke, with the fault address, the fix and how sure the cause is.
---

# What crashes the game

Each row is a crash seen in game with a track, season or native addon. When the launcher recognises a crash, it shows the cause and the fix after the session. Use this page when you build an addon and the game closes without a message.

The addresses are offsets from the start of `F1_25.exe`, as the crash report writes them: first Steam 1.0.145 (build 26566308), then Steam 1.0.141. The EA app's builds have other addresses: where a third one is listed, it is the EA app's 1.0.145.

**How sure** says what the cause rests on:

- **Fixed** — the crash was gone after this one change.
- **Read** — the cause comes from the game's code and the addon's data. No run has confirmed the fix yet.
- **Suspected** — the likely cause. It may be wrong.

## Database rows

The game looks a row or one of its keys up by name. It checks that it got a result, but not that the result is a good value, so a missing row or key most likely faults on the spot, usually reading `0xffffffffffffffff`. A bad reference in the one field read there fails the same way.

| Fault | Where | Cause | Fix | How sure |
|---|---|---|---|---|
| `+0x1062e36`, `+0x1062176`, `+0x105d086` | `Team_Load_Recognition` | A `team_modifiers` row in `recognition.RecognitionDataGroup` for a team without a place in the career | Add these rows only for the teams of the career's own list | Fixed |
| `+0x24e0016`, `+0x24de416`, `+0x24d9396` | `Sess_Parse_EntrantTemplateRef` | A driver pool or entrant list with an `entrant_reference` to an entrant no row has | Add a row for every entrant the pools and lists refer to | Fixed |
| `+0x611d12`, `+0x611cd2`, `+0x612722` | `Ai_Build_DataFileNamesFromRow`, as the session loads its cars | A vehicle package folder of your own without the table `ai.asset_data.<folder>` | Add the table, with one row for every car in the folder | Fixed |
| `+0x12797c0`, `+0x1279180`, `+0x1273a10` | `Career_ActivityOnTrackCutscene_BuildFromGdb` | A copied `schedule.activities.activity_on_track_cutscene` row without all keys of its source | Copy every key, nested ones included | Fixed |
| `+0x24679d2`, `+0x2465dd2`, `+0x2460d52` | `Ent_EntrantsSystem_LoadDriverRecordsFromGdb` | A copied `entrants.drivers` row without all keys of its source, such as `rev_lights_configuration` | List the keys the copy lacks in the op file's [`fields`](/reference/ops/database#key-names) under `entrants.drivers.driver`, such as `rev_lights_configuration.*` and `date_of_birth.*`, each by its full name. `add-row` does not copy these on its own | Read |
| `+0x45a65e2`, `+0x45a3d72` | `Gdb_Read_DateTimeRowAsTm` | An own `schedule.all_track_events.fixed_event` row without all of its `date_time` fields, the year included | Give every event row a full `date_time` | Fixed |

Four more season crashes the launcher names, which come later than the boot:

| Fault | Where | Cause | Fix | How sure |
|---|---|---|---|---|
| `+0xa7b6674`, `+0xaafc834` | `Game_GameModule_OnSessionEnter` | Cars with a setup mode of the addon's own | Use the shared `swofty_f1` mode | Fixed |
| `+0xa7c41eb`, `+0xa7c4225`, `+0xab01ec5` | Team HQ's standings tab | A `session_standing_preset` row whose `stat_id` isn't its row number | Give every row you add a `stat_id` equal to its index | Read |
| `+0xc1577b`, `+0xc14cbb`, `+0xc140cb` | `Game_CarSetupVm_BuildSetupGroupList` | A setup layout with a tab that has no rows | Give every tab a row | Read |
| `Ne heap error 0xc in heap 'RACE'` | As the session loads | Drivers' own heads, helmets and name textures fill the race heap | Use fewer, or raise `SWOFTY_RACE_HEAP_MB` | Read |
| `Ne heap error 0xc in heap 'ACTOR_MISC_POOL'` | In a multiplayer lobby, as the drivers of the front end scene are made | The actors of scenes, garages and pit stops fill 24 MiB; what filled it is not known | swofty.core gives it 64 MiB; raise `SWOFTY_ACTOR_MISC_MB` for more | Suspected |

To find a reference without a row, compare the built database with the stock one: every id value your addon adds needs a row with that `_metadata_` label.

## Drivers

| Fault | Where | Cause | Fix | How sure |
|---|---|---|---|---|
| `+0x3a3deb2`, `+0x3a3b8e2`, `+0x3a2aed2`, writing `0x12f0` | The animation sampler, as the grid loads | A driver with a suit made for one body model and a head made for another, such as a stock head in a season's own suit | Give every driver a head with the suit's body, placeholders and reserves included | Fixed |
| `+0x1f71f5` on both builds, reading `0x2` | `Game_PitCrewActor_EvaluatePose`, in a new career's driver list | A driver whose look isn't in the kit of the team he drives for (`official_driver_customisations` of its `team_customisation` row), so the game dresses him in the team's stock suit, which lacks the season's body. A driver of a team with no `team_customisation` row was shown without a crash | List every driver's look in the kit of his own team. The next build with that change passed the driver list in game; it also had a newer base | Suspected |
| `+0x3967676`, `+0x3964707` (Steam 1.0.145), both the heap code, with `ACTOR_BULK` in the report. Not on every load | As a race loads, or only as it closes | A `driver_body_types` row of the addon's own that the drivers' heads use. The game has shared buffers for two body types and takes the head's body type as the index without a check. A third type overwrites a buffer's address, and the game then clears past the buffer's end | Give every head `generic_male` or `generic_female` in `body_type`. The build [warns](/reference/ops/database#limits-the-build-warns-about) about a third row | Read |

## Tracks

| Fault | Where | Cause | Fix | How sure |
|---|---|---|---|---|
| `+0x6406de`, `+0x64069e`, reading `0xb8` | `Ai_Job_UpdateCarsParallel` | A corner of the AI line without a brake line, or corners that are empty, repeated or overlap | One brake line in every corner, at most one on a gate. [The core guards this](/make/track) | Fixed |
| `+0x45f661a`, `+0x45f3daa`, reading `0x60` | `Game_GameModule_OnSessionEnter` | A point of the racing line or the pit line outside every track limits volume | Keep both lines inside the legal area over the whole lap | Fixed |
| `+0x649859`, `+0x649819`, reading `0x10` | `Ai_Ers_DecidePushReasons` | An AI ERS table (`ERSBoost`) with the corner ids of another track | Give the track its own table, or none | Fixed |
| `+0x45f160f`, `+0x45eed9f` | `Game_TrackSpace_LoadXml`, as the track loads | A pit lane volume list whose end lies outside every main volume, left over from a longer lap | Let both ends of the pit lane's volumes lie inside a main volume | Suspected |
| `Ne heap error 0x16 in heap 'TRACK_INFO'`, as the session ends | The TrackInfo destructor | More than 100 TrackInfo height tiles | Ship at most 99, or set `SWOFTY_TRACKINFO_TILES=on` | Fixed |
| Graphics device removed, or the graphics card hangs, as the track or the pit crew loads | `Render_Check_GfxResult` | A model made smaller, whose **draw table** still has an old entry. A model lists its parts twice: in the part records, and in a table with the first index and the count of each part. A tool that leaves out the last row of the table lets it point past the end of the index list | Write every row of the draw table again, the last one too: first index + count can't be larger than the index list. Or keep the stock model and move or hide its instances | Fixed on a track. Read on a pit crew model |
| Graphics device removed, a few seconds after the track starts to load | The buffers of the baked light list | A `BakedLightList` with an empty list in it. The game then asks for a buffer of 0 bytes | At least one entry in each of its seven lists, see [Empty light list](/reference/mods/track-faults#empty-light-list) | Fixed |
| A crash as the track loads, after a texture's format was changed | The texture and its view | A texture (`GfxSurfaceRes`) and its view (`GfxSRVResource`) with different formats, such as BC3 and BC7 | Write the same format into both, see [Texture and its view](/reference/mods/track-faults#texture-and-its-view) | Suspected |
| A black screen while the AI already drives, then the game closes | Not known | Objects of the base track's animation layer (`<code>-animations`) hidden together with its scenery. Seen on two tracks. Another track with such objects hidden ran in Time Trial | Keep the layers for animations, intro, cutscenes, safety car, podium and cameras, see [Black picture, then a crash](/reference/mods/track-faults#black-picture-then-a-crash) | Suspected |

## Native addons

| Fault | Cause | Fix | How sure |
|---|---|---|---|
| `0xDEADDEAD` in `Ne_FatalAbort`, as the weather changes | Render flags of models near the car (the rain mask) changed while the game switched to rain | Don't change a model's render flags around a weather change | Suspected |
| A write with the box index `0x7fffffff`, right after a car wants to leave the garage | A car without a garage box, the third of a team, sent through the garage drive-out | Leave a car whose box is -1 on the grid | Read |
| `+0x3c385b1`, `+0x3c35fe1` in `Render_View_CullInstancesFrustum`, reading `0x8e`, 0.3 seconds into a session | About 28,000 objects in the fixed list, more than the 26,752 the visibility check has room for. The check overwrote its own data and picked object number 28,002, which didn't exist. `maxStaticInstances` and `maxPVSRenderInstances` were raised to 60,000 in that test. Whether that played a part isn't known | Keep all fixed models of a session together below 24,000, with or without visibility data, and leave both settings alone. [Known limits](/reference/known-limits#rendering) says how to count | Read |

## Handled by Swofty's core

These crashed the game too. The in-game core now steps in, so they only matter when you turn a guard off:

| Cause | Without the guard |
|---|---|
| More than 256 AI markers on one channel of a lane (a very long track) | `+0x677b5c` or `+0x67fabc` (on 1.0.141, `+0x677b1c` or `+0x67fa7c`) as the session loads |
| A career with a 13th team at the season's grid reveal | `+0x23f96a` |
| A car just retired, with no tyre object, in a lap time estimate, such as at the end of the race | `+0x2e83270`, `+0x2e80ce0` |
| A race strategy without stints | `+0x369b70e`, `+0x1d61cfc` |
| More than 255 elements directly under one element of a UI screen, such as an add-on's wheel screen | `+0x133db6e2` or `+0x43700c6` (`+0x11b3d2eb` on the EA app) as a session ends |

## Not the addon

`Out of physical memory` or a failed `TryAllocTempSection` while a track loads means Windows had no memory left to promise, often because of other programs. Close them or restart the PC, and test the same addon again.
