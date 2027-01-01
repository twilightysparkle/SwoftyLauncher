# Menu scene and showroom tables

These tables hold the rooms behind the menus: the main menu, the career headquarters, the showroom, and their cameras. They also hold the videos and the history of the teams. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The room itself is a file of the game. A row only says which room, camera and light a menu uses.

## The scenes

`frontend_scene.scenes.Scene` has a row per group of menus. `secondWorld` is the room, a row of `second_worlds.second_world`, and `sunOverride` its light:

| Row | `secondWorld` | `sunOverride` | Places | Cameras |
|---|---|---|---|---|
| `AbstractScene` | `main_front_end` | `NightTimeOvercast` | 4 | 7 |
| `Customisation` | `customisation` | `NightTimeOvercast` | 17 | 99 |
| `CareerHub` | `career_hub` | `DayTimeClear` | 3 | 0 |
| `RTTCharacter` | `rtt_character` | `NightTimeOvercast` | 1 | 0 |
| `StoryHubA` | `story_hub_a` | - | 1 | 1 |
| `StoryHubB` | `story_hub_b` | - | 1 | 1 |
| `PressTrucks` | `press_trucks` | - | 1 | 0 |
| `PressScrutineeringArea` | `press_scrutineering` | - | 1 | 0 |
| `PressF1Pitlane` | `press_f1_pitlane` | - | 1 | 0 |
| `PressF2Pitlane` | `press_f2_pitlane` | - | 1 | 0 |
| `Rewards` | `rewards` | `DayTimeClear` | 2 | 5 |
| `intros_f12022` | `f1_my_team_intro` | `DayTimeClear` | 1 | 0 |
| `reporter_storymode` | `press_storymode` | - | 1 | 0 |
| `RTTPodium` | `rtt_podium` | `NightTimeOvercast` | 1 | 0 |
| `StoryHubTeam` | `story_hub_team_room` | - | 1 | 0 |
| `StoryHubC` | `story_hub_c` | - | 1 | 1 |
| `DriverTestWorld` | `character_studio` | - | 1 | 0 |
| `DriverHQ` | `driver_hq` | `DayTimeClear` | 23 | 20 |
| `SillySeasonCutscene` | `press_f1_pitlane` | `DayTimeClear` | 1 | 0 |
| `TeamHQV2` | `team_hq` | `DayTimeClear` | 13 | 74 |
| `Story` | `story_drivers` | - | 4 | 4 |
| `VehicleTestWorld` | `vehicle_studio` | - | 1 | 0 |
| `RTTVehicle` | `rtt_vehicle` | `NightTimeOvercast` | 1 | 0 |
| `RTTTrophy` | `rtt_trophy` | `NightTimeOvercast` | 1 | 0 |

Scenes and places of other modes are left out on this page. A scene has places in `Subscene`, one per screen or corner of the room. 49 of the 83 places here have cameras of their own (`Camera`):

| Field | What it says |
|---|---|
| `sequenceName` | The camera sequence, a file of the game |
| `actorName` | The camera in that sequence |
| `cameraModifierMode` | Probably how the camera can move: `PointRotation` (187 cameras) or `Disabled` (25) |

`IBLCentreObject` and `exclusiveLightingLayer` of a place belong to its light. `Cutscene` holds what can play there, such as the cloth over a new car (`frontend_car_cloth`).

## The rooms

`second_worlds.second_world` has 39 rows. `wep` and `asset_group` are the files. 22 rooms have rows for their light in `sun_override`, most of them `DayTimeClear`. The rooms of the six scenes above with `NightTimeOvercast` have no row of that name.

These rooms are in no scene of the table: `f1_showroom_intro`, `career_hub_short`, `driver_test_world`, `autostage`, `cyclorama`, `exterior`, `marmoset`, `painter`, `photobox`, `studio`, `submission`, `videobox`, `vis_id_studio`, `rtt_suite`. By their names some of them are for pictures or videos, such as `photobox` and `videobox`.

## The places of a menu

`frontend_scene.scene_rooms_defines` gives the places a name and a number, by menu:

| Menu | Rows | Names |
|---|---|---|
| `frontend_scene.scene_rooms_defines.career_rooms.career_wizard` | 8 | `CareerRoom`, `SPResume`, `TeamSelect`, `ConfirmCareer`, `Academy`, `Generic`, `Drivertype`, `DriverSelect` |
| `frontend_scene.scene_rooms_defines.career_rooms.driver_career_hq` | 6 | `ContractsTeamSelect`, `Ratings`, `Rivalries`, `Accolades`, `Corporate`, `Overview` |
| `frontend_scene.scene_rooms_defines.career_rooms.my_team` | 8 | `TeamSetup`, `Foyer`, `Unused`, `Ratings`, `Rivalries`, `Accolades`, `Abstract`, `DriverMarket` |
| `frontend_scene.scene_rooms_defines.career_rooms.rewards_room` | 1 | `Rewards` |
| `frontend_scene.scene_rooms_defines.customisation_rooms` | 6 | `StdVehicleCustomisation`, `StdDriverCustomisation`, `MyTeamOverview`, `MyTeamVehicleCustomisation`, `MyTeamDriverCustomisation`, `DriverCareerOverview` |
| `frontend_scene.scene_rooms_defines.generic_rooms` | 8 | `Customisation`, `DriverSelect`, `FECustomisationOverview`, `RTT`, `GenericRoom`, `MainMenu`, `TeamSelect`, `TrackSelect` |
| `frontend_scene.scene_rooms_defines.story_rooms` | 1 | `DriverSelect` |

## Poses

`frontend_scene.driver.animations` holds how a driver stands in the menu:

| Table | Rows |
|---|---|
| `frontend_scene.driver.animations.DriverAnimation` | 106 |
| `frontend_scene.driver.animations.assetgroups.AnimationAssetgroup` | 2 |
| `frontend_scene.driver.animations.emotes.DriverAnimation` | 52 |
| `frontend_scene.driver.animations.extraScenes.ExtraScene` | 31 |
| `frontend_scene.driver.animations.poses.idle_versions.DriverAnimation` | 65 |
| `frontend_scene.driver.animations.sequences.emote_sequences.Sequence` | 52 |
| `frontend_scene.driver.animations.sequences.general_sequences.Sequence` | 97 |
| `frontend_scene.driver.animations.sequences.mannequin_sequences.Sequence` | 6 |
| `frontend_scene.driver.animations.sequences.pose_sequences.pose_idle_sequences.Sequence` | 75 |

A row names a sequence of the game. Which files a pose needs hasn't been looked at.

## The showroom

`showroom.scene_data.game_setup_mode_scene_data` says what the showroom of a mode can do:

| Field | `f1_scene_data` | `f2_scene_data` | `classic_scene_data` | `f1_26_scene_data` |
|---|---|---|---|---|
| `game_setup_mode` | `f1` | `f2` | `classic` | `f1_26` |
| `more_detail_audio_supported` | `True` | `True` | `True` | `True` |
| `more_detail_supported` | `True` | `True` | `True` | `True` |
| `scene_name` | `-` | `F2Showroom` | `-` | `-` |
| `should_play_video_wall` | `True` | `False` | `False` | `True` |
| `show_helmet` | `False` | `True` | `False` | `False` |
| `show_individual_drivers` | `False` | `True` | `False` | `False` |

| Table | Rows | What it holds |
|---|---|---|
| `showroom.teams_history.team_history` | 65 | The text about a team (`history`), for F1 the one about its drivers (`drivers`), and for some teams the voice line (`audio_vo_name`). `wins` and `poles` are empty in every row |
| `showroom.drivers_history.driver_history` | 110 | The text about a driver (`name`). `wins` and `poles` are empty in every row |
| `showroom.vehicle_offsets.vehicle_offset` | 10 | A height and a tilt per car |

A car of your own that floats or sinks in the showroom probably needs a row in the last one:

| Row | `height` | `tilt` |
|---|---|---|
| `mercedes` | -0.015 | 0 |
| `ferrari` | -0.015 | 0 |
| `renault` | -0.015 | 0 |
| `haas` | -0.015 | 0 |
| `toro_rosso` | -0.015 | 0 |
| `mclaren` | -0.015 | 0 |
| `alfa_romeo` | -0.015 | 0 |
| `racing_point` | -0.015 | 0 |
| `redbull` | -0.015 | 0 |
| `williams` | -0.015 | 0 |

A team without a row in `teams_history` probably has no text.

## Videos

`videos.Video` has 57 rows, each with a `file_path` (`.bk2`) and a `subtitles_path` (`.srt`). To play a video of your own at the start, see [Startup video](/make/startup-video).

## Example

Another height for a car in the showroom:

```json
{
  "ops": [
    { "op": "set", "select": "showroom.vehicle_offsets.vehicle_offset[_metadata_=mercedes]",
      "field": "height", "value": "0.05" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Cars](/std/systems/cars) for a car of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
