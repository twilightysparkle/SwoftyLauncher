---
title: What's inside a track
description: The lines, zones, cameras, sounds and layers of a track in F1 25, with the names the game uses for them.
---

# What's inside a track

A track in F1 25 is more than its road. This page lists what is in the archives of the game's own tracks, so you know what your own track needs and what it can leave out. For the package around it see [Track packages](/reference/mods/tracks). For asphalt, ground, objects and lamps see [Track materials](/reference/mods/track-materials).

::: warning Not tested in game
The lists come from the files of 14 of the game's own tracks. Rules marked "code" were read from the game's code (1.0.141).
:::

## Lines and limits

| Part | What it is | What it is for |
|---|---|---|
| TrackSpace line | The middle of the road as a row of points, one for the lap and one for the pit lane | How far a car is around the lap |
| AI line | Gates across the road with the racing line and the edges | The AI drives by it |
| Track limits | A row of volumes along the lap and the pit lane | Where a car may drive |

The volumes of the track limits (code):

- A volume lies between two gates with four points each. The game makes three strips of it, side by side.
- It cuts a volume that is longer than 100 m into pieces of up to 99.9 m. On straights you don't have to do that yourself. Right after a hairpin, use pieces of 20 m or less: on one track a volume of 159 to 178 m there stopped the whole field (seen in game). See [Long volumes after a hairpin](/reference/mods/track-ai-limits#long-volumes-after-a-hairpin).
- The racing line and the pit line have to stay inside, see [What crashes the game](/reference/crash-causes#tracks).

A gate of the AI line has up to nine points across the road, always in this order:

| Id | Name |
|---|---|
| 0 | `left_racing_limit` |
| 1 | `right_racing_limit` |
| 2 | `left_track_limit` |
| 3 | `right_track_limit` |
| 4 | `racing_line` |
| 5 | `left_white_line` |
| 6 | `right_white_line` |
| 7 | `left_run_off` |
| 8 | `right_run_off` |

## Zones along the lap

The **track markup** marks stretches of the lap and the pit lane. The game has names for 49 types (code). Some of its own tracks also carry types that aren't among them, for example `ers_over_det`, `grid_park_osd` and `pit_ent`. Leave those out of a new track.

The meanings come from the names. Rows with "code" were read from the game's code.

| Type | What it marks |
|---|---|
| `sector` | The sectors |
| `drs_det`, `drs_act` | Where DRS is measured and where it opens. The id is a number from 1 to 12 (code) |
| `x_mode` | A zone for the straight mode of 2026, with an id from 1 to 12 and the type `Full` or `Partial` (code) |
| `marshal_light_zone` | The stretch of one marshal light. Use [at most 21](/reference/known-limits#tracks) |
| `spd_trp` | The speed trap |
| `first_corner_zone` | The first corner |
| `suggested_gear` | The gear the game suggests |
| `drl` | The driving line |
| `illegal_overtake_distance`, `tt_invalidate_lap` | Rules for overtaking and for an invalid lap |
| `rolling_start_zone` | A rolling start |
| `safety_car_main` | The main place of the safety car |
| `safety_car_pit`, `pit_sc_exempt`, `safety_car_player_control_countdown` | More places for the safety car |
| `pit_lim_on` | Where the pit limiter goes on |
| `pit_control_release` | Where the driver gets the car back after a stop |
| `plr_pit_trgr`, `ai_pit_trigger` | Triggers in the pit lane for the player and for the AI |
| `show_pitstop_zone` | Where the pit stop is shown |
| `inside_pit`, `pitlane_exit_zone`, `pit_lane_entry_zone` | Parts of the pit lane |
| `pit_ent_osd`, `pit_ai_yield` | The pit entry on the display, and where AI cars give way |
| `ai_hint`, `ai_override`, `ai_flying_lap_trigger` | Hints for the AI, and where it starts a flying lap |
| `ai_celebration`, `ai_celebration_cancel` | Where the winner celebrates after the race |
| `canned_event_failure`, `canned_event_fault`, `canned_event_wheel_fault`, `canned_event_wheel_lockup`, `canned_event_aquaplane_zone` | Where a planned breakdown, fault, lock-up or aquaplaning can happen, see [Failures](/std/systems/failures) |
| `crowd_excitement_zone` | Where the crowd gets louder |
| `aud_env_zone`, `audio_passby`, `audio_left_woosh`, `audio_right_woosh`, `spch_vo_trig` | Sounds, and lines of the race engineer |
| `visually_impaired_turn_assist` | The spoken help for corners |
| `fog_scale`, `exposure_volume`, `env_map_overrides` | Fog, brightness and reflections on a stretch |
| `planar_reflection_overrides`, `planar_reflection_activation_zone` | Mirror images on a wet road |
| `screen_area_culling` | Leaves out small objects on a stretch |

## Cameras

The TV cameras are objects in layers of their own:

| Layer | What it holds |
|---|---|
| `cameras_replay_main` | The TV cameras of the replay, 105 to 149 objects per track |
| `cameras_replay_safety` | Only trigger zones |
| `cameras_replay_pitbox` | Cameras at the boxes. Not every track has it |
| `cameras_hero` | Cameras for special shots |
| `cameras_introplacement` | Cameras for the start of a session |
| `cameras_pitstop` | Cameras for the pit stop. Two tracks do without |
| `cameras_spectator` | 2 to 4 fixed cameras |
| `cutsceneplacement`, `cutsceneplacementcareer`, `podium` | Places for the scenes before and after a race |

A trigger zone doesn't know its camera. The track's event graph joins them: when a car enters the zone, the graph calls the camera **by its name**. So when you move a camera, move its trigger zone too, and when you rename one, change the name in the graph as well. A zone often calls the camera of the stretch that follows.

## Sounds

A track has no sound files of its own. It has places for sounds that the game already holds:

| Layer | What it holds |
|---|---|
| `audio_env` | Places a sound comes from, and zones that start one, such as the horn in the pit lane |
| `audio_crowd` | The crowd. Las Vegas, Losail and Miami do without this layer, the next one or both |
| `audio_occlusion_next_gen` | Rooms with an echo, such as each garage, and shapes that hold sound back: hills, stands, bridges and pit walls |

A sound is called by its name, such as `play_sfx_pit_horn`. The game turns the name into a number (code), so a spelling mistake most likely means silence.

When you build on another track, move these layers too. Otherwise its horn, its crowd and its echoes stay where they were.

## Which layers a session loads

A row in `track_data.track_layers` adds a layer for some modes, seasons and weekend formats. The game loads **every** row that fits, not only the best one (code), so two rows for the same place both appear. Add as few rows as you can: a game with 15 rows [crashed while loading a race](/reference/ops/database#limits-the-build-warns-about). The stat id of a setup mode or a season named in a row has to be below 32, or the game stops (code).

## See also

- [Track packages](/reference/mods/tracks) for the racing line's rules and the checks of the build.
- [Faults of a track of your own](/reference/mods/track-faults) for what goes wrong on a self-built track.
- [AI and track limits on a new layout](/reference/mods/track-ai-limits) for corner lines, pace tables and limits.
- [Known limits](/reference/known-limits#tracks) for the sizes of a track.
- [Measures of the game's own tracks](/reference/mods/track-measures) for the numbers of the game's tracks, to compare yours with.
- [Track setting tables](/reference/gamedb/track-setting-tables) for laps, tyres and fuel per track.
- [The light of a track](/reference/mods/track-lighting) for sun, fog, lamps and night light.
- [Weather](/std/systems/weather) for the weather of a session.
