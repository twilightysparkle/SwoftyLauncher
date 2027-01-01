# Picture and portrait tables

These tables say which picture a menu shows for a driver, a team, a tyre, a car, a track or a season, and how the game takes its own portraits. You need them when a driver, team or track of your own shows a wrong picture or none. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The tables are a selection, not every row of the database. For the pictures themselves see [Textures and models](/reference/data/textures).

## How a picture is found

Most pictures sit in lists, and a path such as `overrides.teams.badges_broadcast.[TEAM]` has two parts after the word overrides: the list, and at the end the name of the picture in it. A list is a [texture array](/reference/ops/erp#texture-arrays).

`entrants.ui.asset_templates` holds the patterns. The game puts a name in place of the word in brackets. For a team that is the label of its row, see [Logos per context](/std/systems/teams#logos-per-context). For a driver, a nationality and a car it is probably the label too.

So a new team or driver needs no change in these tables. It needs a picture with its own name in every list that a menu reads. The patterns count for all teams and drivers at once: change one, and all of them look in another list.

## Drivers and flags

`entrants.ui.asset_templates.driver.textures.ui_texture_path`:

| Row | `path` |
|---|---|
| `heads_256` | `overrides.drivers.f1_heads_256.[DRIVER]` |
| `heads_fullbody` | `overrides.drivers.f1_heads_fullbody.[DRIVER]` |
| `fe_world_driver` | `overrides.fe_world.drivers.[DRIVER]` |

The flag of a driver has four lists in `entrants.ui.asset_templates.nationality.textures.ui_texture_path`: `overrides.drivers.nationality_flags.[NATIONALITY]` (`icon`), `overrides.drivers.nationality_flags_broadcast.[NATIONALITY]` (`icon_broadcast`), `overrides.drivers.nationality_flags_details_banner.[NATIONALITY]` (`icon_details_banner`), `overrides.drivers.nationality_flags_large.[NATIONALITY]` (`icon_large`). The rows of the nationalities are in [Grid tables](/reference/gamedb/entrant-tables#nationalities).

## Teams and cars

`entrants.ui.asset_templates.team.textures.ui_texture_path`:

| Row | `path` |
|---|---|
| `broadcast_ui_team` | `overrides.broadcast_ui_generic.team.[TEAM]` |
| `team_select_bg` | `overrides.teams.team_select_bg.[TEAM]` |
| `career_team_select_logo_small` | `overrides.teams.career_team_select_logo_small.team_select_[TEAM]` |
| `career_laptop_header` | `overrides.teams.career_laptop_header.laptop_[TEAM]_logo` |
| `team_pill_bg_driver_details` | `overrides.teams.team_pill_bg_driver_details.[TEAM]` |
| `team_logo_popup_driver` | `overrides.teams.team_logo_popup_driver.team_[TEAM]_logo` |
| `driver_select_bg` | `overrides.teams.driver_select_bg.[TEAM]_bg` |
| `team_contract_logo` | `overrides.teams.team_contract_logo.[TEAM]` |
| `side_car_small` | `overrides.teams.side_car_small.[TEAM]` |
| `side_car_medium` | `overrides.teams.side_car_medium.[TEAM]` |
| `contract_logo_mid` | `overrides.team_hq.contract_logos_mid.[TEAM]` |
| `contract_logo_large` | `overrides.team_hq.contract_logos_large.[TEAM]` |
| `contract_negotiation_logo` | `overrides.team_hq.contract_negotiation_logos.[TEAM]` |
| `seeded_career` | `overrides.teams.career_cstm_start.cstm_[TEAM]` |
| `grid_rundown` | `overrides.broadcast_ui_generic.grid_team_logos.[TEAM]` |
| `broadcast_manufacturer` | `overrides.broadcast_ui_generic.manufacturer.[TEAM]` |
| `broadcast_badge` | `overrides.teams.badges_broadcast.[TEAM]` |

Some patterns add text around the name, such as `laptop_[TEAM]_logo`. A picture for that list needs the whole name. The badge on the timing tower isn't in this table. It comes from the field `timing_tower_texture_path` of `entrants.teams.team`. A logo record puts your logo in the main lists for you, see [Teams](/std/systems/teams#logos-per-context).

For a car, `entrants.ui.asset_templates.vehicle.textures.ui_texture_path` has the rows `side_car_small` and `side_car_medium` with the same lists as above and `[VEHICLE]` as the name, and `vehicle_select_bg` with `overrides.teams.classic_team_images.[VEHICLE]`.

## Tyres

`entrants.ui.asset_templates.tyre_compounds.textures.ui_texture_path`:

| Row | `path` |
|---|---|
| `small` | `#overrides.tyre_allocation.key_icons.[COMPOUND]` |
| `compound_icon` | `#overrides.tyre_allocation.compound_icons.[COMPOUND]` |
| `tyre_icon` | `#overrides.tyre_allocation.tyre_icons.[COMPOUND]` |
| `car_setting` | `#overrides.osd.car_settings_icons.[COMPOUND]` |
| `car_setting_worn` | `#overrides.osd.car_settings_icons.[COMPOUND]_worn` |

The name of the compound is probably the field `texture_name` of `tyres.visual_compounds.VisualCompound`. Its 28 rows use 21 names: `Soft` for the row `Soft`, `Soft_f2` for `F2_Soft` and `Soft_f1_26` for `Soft_f1_26`. A compound of your own can use a stock name, then it probably needs no new pictures.

`entrants.ui.asset_templates.tyre_compounds.icon_strings.ui_texture_path` is for icons inside a text. Its 2 rows, `osd` and `text_box`, both hold `{s:icons_within_strings}[COMPOUND]{/s}`. The name is probably the character in `icon_code` here. More about the compounds is in [Tyre tables](/reference/gamedb/tyre-tables).

## Tracks

`tracks.Track.TrackTextures.TrackTexture` has 8 rows for each of the 43 tracks. Here the database holds the finished path in `value`, so `[TRACK]` only stands for the name of the picture:

| Row | `value` | What it says |
|---|---|---|
| `tracks_bg` | `overrides.fe_world.tracks.[TRACK]` | Background in the menus |
| `tracks_bg_large` | `overrides.fe_world.tracks_bg.[TRACK]` | The same, large |
| `tracks_spline` | `overrides.fe_world.tracks_spline.[TRACK]` | Outline of the track |
| `tracks_spline_large` | `overrides.fe_world.tracks_spline_large.[TRACK]` | The same, large |
| `flag_circle` | `overrides.tracks.flags_circle.[TRACK]` | Round flag |
| `flag_rectangle` | `overrides.tracks.flags_rectangle.[TRACK]` | Flag |
| `flag_rectangle_small` | `overrides.tracks.flags_rectangle_small.[TRACK]` | Small flag |
| `broadcast_ui_track` | `overrides.broadcast_ui_generic.track.[TRACK]` | Card of the TV display |

Most tracks use their own label as the name. These 14 take some or all of their pictures under another name:

| Track | Flags and `broadcast_ui_track` | `tracks_bg` and both `tracks_spline` rows | `tracks_bg_large` |
|---|---|---|---|
| `texas_nat` | its own | texas_short | texas_short |
| `suzuka_east` | its own | suzuka_short | suzuka_short |
| `bahrain_pad` | its own | its own | bahrain_short |
| `silverstone_int` | its own | silverstone_short | silverstone_short |
| `styria` | austria | austria | its own |
| `imola_prototype`, `melbourne24`, `bahrain24`, `suzuka24`, `imola24`, `miami24` | the label without its ending | the label without its ending | the label without its ending |
| `silverstone_reverse`, `austria_reverse`, `zandvoort_reverse` | the label without `_reverse` | the label with a `d` at the end | the label with a `d` at the end |

The same eight pictures are fields of `track_data.game_setup.TrackDataSet.TrackData.TrackTextures`. The sets `f1`, `f2`, `short`, `f1_2026`, `f2_2026` have them, but `styria` and `sochi` have none in `f2_2026`. In `f1` and `f2` the two backgrounds come from the same lists as above, in the others from `overrides.fe_world.tracks_26.[TRACK]` and `overrides.fe_world.tracks_26_bg.[TRACK]`.

The other sets probably take the pictures of their parent, see [Data sets](/reference/gamedb/track-setting-tables#data-sets). Which of the two tables a screen reads isn't in the database, so set both. Two traps when you copy a row: in `short` all 4 tracks point at the pictures of `bahrain`. And `f2_2026_sprint` has no pictures of its own and its parent is `f2`, so it probably shows the older backgrounds, while `f2_2026` has the new ones.

`tracks.Track.TrackHighlights.TrackHighlight.ui_broadcast_icon` is the icon of a famous corner in the TV display. 33 of the 46 rows use the general icon `#overrides.broadcast_ui_generic.icons.track_highlight`. A [track package](/reference/installing-tracks#menus) adds your pictures to the lists and fills the rows. For the videos of a track see [Circuit intro video](/std/systems/tracks#circuit-intro-video).

## Look of a class

`game_setup.branding.game_setup_branding` holds the logos and pictures that belong to a class and not to a team. By the field names, `game_setup_modes` and `seasons` pick the row: `f1` is for 2023 to 2025, `f1_26` for 2026, and F2 has `f2_24`, `f2_25` and `f2_26`. Three more F2 rows, `f2`, `f2_22` and `f2_23`, name no mode and no season. `parent_branding` names the row that `classic`, `multiclass` and `f1_preview` build on, which is `f1`. The main fields for pictures, with the rows of 2025 and 2026:

| Field | `f1` | `f1_26` | `f2_25` | `f2_26` | What it says |
|---|---|---|---|---|---|
| `timing_tower_logo_texture_path` | lc_f1_logo | lc_f1_logo | lc_f2_logo | lc_f2_26_logo | Logo on the timing tower |
| `logo_name` | f1_logo | f1_logo | f2_logo | f2_logo | Logo of the class |
| `grid_background` | bc_starting_grid_background_f1 | bc_starting_grid_background_f1 | bc_starting_grid_background_f2 | bc_starting_grid_background_f2 | Background of the starting grid |
| `loading_textures_path` | fe_world.track_select | fe_world.track_select_26 | fe_world.track_select_f2 | fe_world.track_select_26_f2 | List of track pictures for loading |
| `session_manager_track_texture_path` | session_manager.track_images | session_manager.track_images_26 | session_manager.track_images | session_manager.track_images_26 | List of track pictures for the session |
| `options_texture_path` | options.o_category | options.o_category | options.o_category_f2 | options.o_category_f2 | Start of the picture names in the options |
| `event_vehicle_texture` | f1 | f1_26 | f2_25 | f2_26 | Car picture of an event |
| `video_folder` | - | 26/ | - | 26/ | Subfolder for videos |
| `ui_override_colour` | #FF0700 | #FF0700 | #3EBEF7 | #3EBEF7 | Colour of the class |

The database holds `ui_override_colour` as a [signed number](/reference/gamedb/format#value-types), `-63744` for `#FF0700`. Write it that way in an operation.

The switches `broadcast_show_f1_logo`, `show_aws_elements` and `show_car_performance_icon` are `True` in the two F1 rows and `False` in the two F2 rows. `car_setup_images` and `divider_name` hold only the class, `f1` or `f2`. A box can bring a branding row of its own with another tower logo, see [A world the box names](/std/systems/tracks#a-world-the-box-names). `video_folder` is explained under [Track selection videos](/std/systems/tracks#track-selection-videos).

`game_setup.branding.game_setup_branding.textures.texture_override` swaps a picture for one class only. The label of a row is the picture that a menu asks for, and `texture` is probably the one it gets. The 6 F2 rows have 19 swaps each, the other rows have none: 9 icons of the sessions, 9 career cards and the logo of the TV feed on the car monitor. In `f2_25`, for example, `#overrides.weekend_structure.session_icons.practice_full` becomes `#overrides.weekend_structure.session_icons.f2_practice_full`. For a season of your own this is probably the way to other session icons that leaves the stock icons alone.

`game_setup.branding.game_setup_branding.branding_videos` has the swipes and stings between two shots, see [Video and speech tables](/reference/gamedb/media-tables#swipes-and-stings).

## Portraits taken by the game

By the field names, the game places the driver or the car in a small scene for these pictures and takes them itself. `thumbnails.thumbnails.ThumbnailSet` has a row per kind of picture, with the `scene`, the `subscene` and the `spawn_point`. Below it, `thumbnails.thumbnails.ThumbnailSet.Thumbnail` has the pictures. `Driver` has four of them: head, shoulders, waist and full body. These are 12 of the 62 sets:

| `camera_name` | Width x height | Sets |
|---|---|---|
| `rtt_Driver_Default_Head` | 1024 x 1024 | `Driver` |
| `rtt_Driver_Default` | 1024 x 1024 | `Driver` |
| `rtt_Driver_Default_Full` | 1024 x 1024 | `Driver` |
| `rtt_Driver_Default_Head` | 512 x 512 | `DriverHead`, `DriverShoulders` |
| `rtt_Driver_Default` | 600 x 800 | `DriverWaist`, `DriverRivalry`, `GridRundownLeft`, `GridRundownRight` |
| `rtt_Driver_Default_Full` | 450 x 600 | `DriverFull` |
| `rtt_Driver_Default_Head` | 400 x 400 | `Broadcast` |
| `rtt_podium_Driver_Default_Full` | 1024 x 1024 | `PodiumTunnelWall` |
| `rtt_Vehicle_Default` | 512 x 512 | `Car` |
| `rtt_Vehicle_Side` | 512 x 256 | `HUDVehicle` |

The size is in `image_width` and `image_height`, probably in pixels. The pose of the driver is in `driver_animation`: `DriverRTTPoseHelmetBySide` in `DriverWaist`, `DriverRTTPoseGenericLookForwards` in the other driver sets of the table. `override_video_SRV_texture` is `True` only in `PodiumTunnelWall`, probably for the video wall. These portraits probably show the model of the driver, so a head of your own needs no picture for them. A plugin can read the ones of the grid rundown, see [Driver portraits](/reference/std/live#driver-portraits). Which menu uses a portrait and which one a picture from a list isn't in the database.

`thumbnails.overrideSets.RTTOverrideSet` probably moves the camera for models that don't fit the picture. A thumbnail names its set in `override_set`, and `HUDVehicle` uses `TemplateVehicles`. Its rows in `thumbnails.overrideSets.RTTOverrideSet.VehicleRTTOverride` move the camera with `positionOffset`, `rotationOffset` and `fovOffset`, and the car with `subjectTranslation` and `subjectRotation`.

The field `vehicles` names the car. 8 of the 28 rows fill it, and 7 of these name a car that the game has: `c_classic_car`, `fom_car`, `myteam_ferrari`, `myteam_honda`, `myteam_renault`, `safety_car_aml`, `safety_car_mercedes`. They all have the `positionOffset` `0,0,-0.6`. No row names a car of 2025 or 2026. `thumbnails.overrideSets.RTTOverrideSet.PoseRTTOverride` does the same for the poses of a driver, with `poses` in place of `vehicles`.

## Example

This should give Monza the backgrounds of 2025 in the F1 menus of 2026. It probably counts for a sprint weekend too, because `f1_2026` is the parent of `sprint_f1_2026`. The row `monza` of `tracks.Track` already has these two paths, so it needs no change:

```json
{
  "ops": [
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=monza].TrackTextures[_metadata_=TrackTextures]",
      "field": "tracks_bg", "value": "overrides.fe_world.tracks.monza" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=monza].TrackTextures[_metadata_=TrackTextures]",
      "field": "tracks_bg_large", "value": "overrides.fe_world.tracks_bg.monza" }
  ]
}
```

For a picture of your own, add it to the list first and then name it here.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Drivers](/std/systems/drivers) and [Teams](/std/systems/teams) for people and teams of your own.
- [Menu scene and showroom tables](/reference/gamedb/menu-scene-tables) for the rooms and cameras behind the menus.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
