# Video and speech tables

These tables say which video plays on a screen of the menus, and which voice line belongs to a person, a tutorial or a driver's name. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A row only names a file or a voice line. A new video needs its `.bk2` file, see [Startup video](/make/startup-video) for how to make one. A new voice line can't come from a table. To let the game say one of its lines, or to follow them, use [Voice lines](/reference/std/speech).

## Videos on the screens

`videos.resources.VideoResource` names the videos of the menus, the showroom and the podium. `file_name` is the path in the game folder. A few rows are left out on this page:

| Row | `file_name` |
|---|---|
| `showroom` | `videos/showroom/showroom.bk2` |
| `car_reveal` | `videos/car_reveal/generic_reveal.bk2` |
| `car_reveal_lights` | `videos/car_reveal/animated_lights/generic_lights.bk2` |
| `tunnel_screen_a_blur` | `videos/podium/test_lh_wall_blur.bk2` |
| `tunnel_screen_a` | `videos/podium/test_lh_wall_btm.bk2` |
| `tunnel_screen_b` | `videos/podium/test_lh_wall_top.bk2` |
| `tunnel_screen_b_blur` | `videos/podium/test_lh_wall_blur.bk2` |
| `tunnel_screen_c` | `videos/podium/Generic_wall_rh.bk2` |
| `tunnel_screen_c_blur` | `videos/podium/Generic_wall _rh_blur.bk2` |
| `my_team` | `videos/team_select/myteam/myteam.bk2` |
| `my_team_intro_video_screen` | `videos/my_team/my_team_intro/my_team_intro_video_screen.bk2` |
| `car_reveal_smoke_trails` | `videos/car_reveal/reveal_aero.bk2` |
| `car_reveal_projection` | `videos/car_reveal/reveal_aero_light.bk2` |
| `front_end_video_cloth` | `videos/textures/24_aero_material_da.bk2` |
| `main_menu` | `videos/ui_backgrounds/ui_bg_home_default.bk2` |
| `hosp_video_screen_a` | `videos/facilities/facilities_tv_loop.bk2` |
| `podium_smoke_a` | `videos/podium/tests/podium_smoke.bk2` |
| `podium_smoke_b` | `videos/podium/tests/flare_smoke.bk2` |
| `podium_screens_a` | `videos/podium/podium_screen.bk2` |
| `vegas_sphere` | `videos/vegas_sphere.bk2` |
| `podium_side_screens_a` | `videos/podium/podium_side_screens.bk2` |
| `loop_01` | `videos/ui_backgrounds/loop_01.bk2` |
| `loop_02` | `videos/ui_backgrounds/loop_02.bk2` |
| `main_menu_loop` | `videos/ui_backgrounds/main_menu_loop.bk2` |
| `loop_01_gray` | `videos/ui_backgrounds/loop_01_gray.bk2` |
| `loop_02_gray` | `videos/ui_backgrounds/loop_02_gray.bk2` |
| `car_reveal_fx` | `videos/car_reveal/car_reveal_fx.bk2` |

The path of `tunnel_screen_c_blur` has a space in it. The row `sting` is `videos/cm_f1_sting.bk2`, the video at the start of the game. To change it, see [Startup video](/make/startup-video). The six rows `facilities_aero_t1` to `facilities_simulator_t3` are probably the wind tunnel and the simulator, one row per level.

Four more rows have a part in brackets that the game fills in:

| Row | `file_name` | Changes with |
|---|---|---|
| `track_select` | `videos/track_select/[BRANDING][TRACK].bk2` | the track you pick |
| `showroom_teams` | `videos/showroom/[GAMESETUPMODE]/[TEAM].bk2` | the team in the showroom |
| `main_menu_ui_select` | `videos/ui_backgrounds/[UI_NAME].bk2` | an entry of the main menu |
| `career_video` | `videos/[CAREER].bk2` | the career |

`[BRANDING]` is `game_setup.branding.game_setup_branding.video_folder`, see [Track selection videos](/std/systems/tracks#track-selection-videos) for what is known about it and for the video of an added track. It is `26/` in `f1_26` and `f2_26` and empty in the other rows.

`valid_game_setup_modes` limits a row to some modes. `showroom` and `showroom_teams` have `f1,f1_26`, so a mode of your own probably has to be added there, with [`list-append`](/reference/ops/database#list-append-and-list-remove).

The podium scene `pod_2019_1st` in `animation.scripts.script` names its two screens in `video_to_sync_0` and `video_to_sync_1`: `podium_screens_a` and `podium_side_screens_a`.

## Swipes and stings

`game_setup.branding.game_setup_branding.branding_videos` holds short videos for each kind of racing. By their names they are the swipe and the sting of the broadcast:

| Rows of `game_setup_branding` | `full_swipe` | `short_swipe` | `short_swipe_opaque` | `sting` |
|---|---|---|---|---|
| `f1`, `classic`, `multiclass`, `f1_26` | - | `videos/f1_swipe_short.bk2` | - | - |
| `f1`, `multiclass`, `f1_26` | - | `videos/f1_swipe_short.bk2` | `videos/f1_swipe_short.bk2` | - |
| `f1` | - | `videos/f1_swipe_short_2024.bk2` | `videos/f1_swipe_short_2024.bk2` | - |
| `f2`, `f2_22`, `f2_23`, `f2_24`, `f2_25`, `f2_26` | `videos/f2_swipe_full.bk2` | `videos/f2_swipe_short.bk2` | - | `videos/f2_sting.bk2` |
| `f1_preview` | `videos/f1_swipe_full.bk2` | `videos/f1_swipe_short.bk2` | `videos/f1_swipe_short.bk2` | `videos/f1_sting.bk2` |

A row of `game_setup_branding` can have more than one set, because `seasons` and `race_format` limit a set. With `race_format` `eF1SprintRace` it is for the sprint, and `seasons` lists names such as `season_2025`. The sets of `f2` and `classic` name no season, so they are probably for every season. A season of your own probably needs its name in the list.

## Story videos

`videos.Video` has a `file_path` and a `subtitles_path` for each video. Nearly all of its rows are videos of the story. `story_mode.StoryModeSaga.cinematics.Cinematic` lists the 58 videos of the story, with an `image` and in 41 rows a `title`. Its `file_path` starts below `videos/`, the one in `videos.Video` starts with it. Three of them have no row in `videos.Video`, and so no subtitles there: `Zenith_cinematic_12`, `Zenith_cinematic_14`, `Zenith_cinematic_17`.

The map video of a track is in `tracks.Track.TrackVideo`. A changed value alone doesn't bring a new one, see [Circuit intro video](/std/systems/tracks#circuit-intro-video).

## People who speak in My Team

`animated_vo.animated_vo_definitions.AnimatedVO` has 37 rows. Each gives a line (`vo_line`) to one of three department heads, who speaks it with a moving face:

| `character` | `identifier` | Lines | Name of the line | Example |
|---|---|---|---|---|
| `FacilityHeadCorporate` | Corporate | 7 | `headcor_…` | `headcor_myteamsetup_question_cash_01` |
| `FacilityHeadEngineering` | Engineering | 2 | `headeng_…` | `headeng_myteamsetup_question_rnd_01` |
| `FacilityHeadPersonnel` | Personnel | 28 | `headper_…` | `headper_onboarding_decline_secmeet_01` |

`placement_marker` is the place where the person stands: `FoyerCharacter` in 27 rows, `TeamOwnerCorp` in 1, `TeamOwnerVeh` in 1 and empty in 8.

A step of a tutorial probably starts the line: `tutorial_steps.tutorialSteppedCollection.tutorialStepped.tutorialStep.audio_to_face` names the row. No step names `OBCompleteInitialTasks`.

## Where a voice line is named

These fields hold the name of a voice line too:

| Field | Said with | Example |
|---|---|---|
| `career.department_events.DepartmentEvents.department_event_groups.DepartmentEventGroup.events.DepartmentEvent.vo` | A question of a department in the career | `headeng_deptevent` |
| `press_interviews.answers.answer.vo_name` | An answer in an interview | `aid_story_chapter3_interview_01a` |
| `showroom.teams_history.team_history.audio_vo_name` | The history of a team in the showroom | `showroom_vo_mercedes` |
| `tutorial_steps.tutorialSteppedCollection.tutorialStepped.tutorialStep.voice_over` | A step of a guided tutorial | `headper_onboarding_advance_time_01` |
| `tutorials.tutorial.tutorialSlide.audio` | A slide of a help topic | `tutorial_tyre_selection` |
| `pit_crew_training.mistakes.mistake_info.cinematic_vo_name` | A mistake at a pit stop, seen from outside | `PitStopCinematic_FrontLeftWheel_Removal` |
| `pit_crew_training.mistakes.mistake_info.immersive_vo_name` | The same mistake, seen from the car | `PitStopImmersive_FrontLeftWheel_Removal` |
| `story_mode.StoryModeSaga.config.StoryModeContentConfig.chapters.ChapterContent.EventContent.EventModifierVOLine.vo_line` | A part of a story race | `chapter00_part1` |

The start of a name probably shows who speaks: `headcor_`, `headeng_` and `headper_` are the three department heads from above.

## Voice of the head of research

`career.rnd_heads.heads.RnDHead` has 9 people. `preferred_vo_group_id` probably picks one of the voices of a language:

| `preferred_vo_group_id` | Rows |
|---|---|
| 0 | `rnd_head_ollie`, `rnd_head_ethan`, `rnd_head_jamie` |
| 1 | `rnd_head_andrea`, `rnd_head_pierre`, `rnd_head_francisco` |
| 2 | `rnd_head_charlie`, `rnd_head_ben`, `rnd_head_chris` |

`career.rnd_heads.language_vo_data.LanguageVOData` holds how many voices a language has. German and English have 3. The other 8 languages have 1, so everyone probably sounds the same there.

## Names the commentators say

`entrants.audio_names.audio_name` has 475 names. A driver points to one with `entrants.drivers.driver.audio_name`, see [Drivers](/std/systems/drivers):

| `selection_type` | Rows | What it is |
|---|---|---|
| `reserved` | 199 | Names for the drivers of the game. 14 of them have no driver |
| `custom_standard` | 275 | Names the player can pick, with the text in `language_string` and a test line in `preview_message` |
| `custom_high_priority` | 1 | `DefaultName`, for the generic commentary without a name |

- Copy a label as it is. Some have a typing error, such as `fernano_alonso` and `danial_ricciardo`.
- 45 rows share their `audio_id` with another row, in 22 groups. In 18 of the groups the rows are for different people, such as `daniil_kvyat` and `robert_kubica`. Both rows probably play the same recording, so one of the two is probably called by the wrong name. Listen to a name before you use it.
- No driver of the game uses these names, and they share their `audio_id` with no other row, so they may help in a season of your own: `marcus_ericsson`, `stoffel_vandoorne`, `peter_belousov`, `sergey_sirotkin`, `brendon_hartley`, `juan_pablo_montoya`. Take care with the last one: the game's driver `juan_pablo-montoya` uses the row with the hyphen, which shares its `audio_id` with `robert_shwartzman`.

## Second commentator

`track_data.game_setup.TrackDataSet.TrackData.TrackAudioData.TrackAudioCommentatorOverride` probably picks the voice of the second commentator for a track. Only the data set `f1` has it, for 31 tracks. `override_commentator_name` is `commentator2_alt1` for `melbourne`, `montreal`, `catalunya`, `hungaroring`, `zandvoort`, `singapore`, `texas`, `portimao`, `zandvoort_reverse`, `madrid`, and `commentator2` for the other 21. `fallback_override_commentator_name` and `mapped_folder_name` are `commentator2` everywhere.

## Example

A video of your own in the row `main_menu`, by its name the one behind the main menu. The simple way is the one of [Startup video](/make/startup-video): put your file in the place of the game's file. That needs no database operation, only a [file operation](/reference/ops/files) in `swofty.json`:

```json
{
  "operations": {
    "files": [
      { "source": "files/videos/menu.bk2", "target": "videos/ui_backgrounds/ui_bg_home_default.bk2" }
    ]
  }
}
```

The other way keeps the game's file and points the row to a new one. Add your file with the `target` `videos/my-addon/menu.bk2`, then change the row:

```json
{
  "ops": [
    { "op": "set", "select": "videos.resources.VideoResource[_metadata_=main_menu]",
      "field": "file_name", "value": "videos/my-addon/menu.bk2" }
  ]
}
```

Use the second way when several rows share a file and only one of them should change, such as `tunnel_screen_a_blur` and `tunnel_screen_b_blur`.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Rendered videos](/reference/std/render) for a video made from a web page.
- [Menu scene tables](/reference/gamedb/menu-scene-tables) for the rooms behind the menus.
- [Story tables](/reference/gamedb/story-tables) for the races of the story.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
