# Option menu tables

These tables say where an option stands in the settings menu, and which option locks another. You need them to move an option to another category, to change the order, or to lock options in a mode of your own. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The options themselves, with their values and defaults, are in [Option and difficulty tables](/reference/gamedb/option-tables). An addon can't add an option to these tables that the game knows nothing about, see [Options and HUD widgets](/std/systems/ui#options-and-hud-widgets). For a setting of your own use [Addon settings](/reference/addons/settings), which has a page of its own in the menu.

Some goals have a ready way, so use that first. [UI](/std/systems/ui#options-and-hud-widgets) shows or hides an option in one setup mode. [Rules per box](/std/systems/sessions#rules-per-box) sets the safety car, the formation lap, the penalties and the corner cutting of a box. The number of flashbacks per race length is in [Limit tables](/reference/gamedb/limit-tables).

## Fields that place an option

An option is a row of `options_system.options.game.options_folder.option`, or of another section in place of `game`. These fields say where it shows:

| Field | What it says |
|---|---|
| `categories` | The categories it is in, with a comma between them |
| `filters` | The levels that show it, by their names: `filter_basic`, `filter_advanced`, `filter_expert` |
| `game_modes` | The modes that show it. Empty probably means all |
| `ex_type` | What kind of row it is: `None` for a normal option, `Header`, `Button`, `ActionBinding` for a key or `MessageDialog` |
| `vr_type` | `Both`, or `NonVr` for an option that VR leaves out |
| `title`, `description`, `disabled_description` | Text keys, the last one for the hint while the option is locked |

The tags in `options_system.options.game.options_folder.option.additional_tags` narrow it further, for example to the setup mode. [UI](/std/systems/ui#options-and-hud-widgets) explains them and changes them in code. 481 of the 589 options have all three filters. Only `adaptive_ai` is for `filter_basic` alone. The single-player options for `filter_expert` alone are `department_event_frequency`, `driver_retirements`, `driver_contract_length`, `player_resource_gain_rate`, `ai_resource_gain_rate`, `player_team_cash_rate`, `ai_team_cash_rate`, `faults_and_failures`, `fault_severity`, `flashbacks`, `tyre_carcass`, `tyre_temp_pit_sim`, `weather_editor`, `time_of_day`, `forecast_type`.

## Categories

`options_system.ui_layer.categories.category` has one row per category. These eight are about driving, the race and the career. Headings are left out:

| Category | Options |
|---|---|
| `cat_assists` | `colourblind_mode`, `driving_proficiency`, `steering_assist`, `braking_assist`, `abs`, `traction_control`, `dynamic_racingline`, `dynamic_racingline_type`, `dynamic_racingline_highvis`, `gearbox`, `pit_assist`, `pit_release_assist`, `ers_mode`, `auto_drs_mode`, `auto_fuel_mode`, `auto_accept_strategy`, `repeat_flashback_prompt` |
| `cat_difficulty` | `difficulty_offset`, `adaptive_ai`, `ai_strength` |
| `cat_weekend_structure` | `weekend_structure`, `practice_type`, `practice_length`, `qualifying_length`, `race_type`, `session_length`, `isolated_qualifying` |
| `cat_weather_and_time` | `quick_weather`, `weather_editor`, `quick_time_of_day`, `time_of_day`, `forecast_type` |
| `cat_career` | `driver_moves`, `driver_move_frequency`, `department_event_frequency`, `rnd_player_control`, `research_player_control`, `development_player_control`, `player_resource_gain_rate`, `ai_resource_gain_rate`, `player_team_cash_rate`, `ai_team_cash_rate`, `sliding_scale_research`, `faults_and_failures`, `fault_severity` |
| `cat_rules_and_flags` | `rules_and_penalties_mode`, `corner_cutting_mode`, `parc_ferme_rules`, `pit_type`, `safety_car_frequency`, `safety_car_mode`, `formation_lap`, `formation_lap_type`, `red_flag_frequency`, `tyre_allocation` |
| `cat_simulation_options` | `car_performance_state`, `recovery_mode`, `flashbacks`, `simulation_surface_type`, `low_fuel_mode`, `race_starts`, `tyre_carcass`, `tyre_temp_pit_sim`, `vehicle_damage`, `vehicle_damage_rate`, `simulation_collisions_enabled`, `collisions_off_first_lap_only` |
| `cat_osd` | `osd_available`, `osd_customisation`, `osd_cockpit_available`, `speed_unit`, `temperature_unit`, `track_map`, `map_rotation`, `delta_time`, `proximity_arrows`, `driver_tags`, `start_lights`, `virtual_rear_view_mirror`, `permanent_session_timer`, `permanent_secondary_objectives`, `permanent_story_objectives`, `heat_map`, `advanced_rewind_ui` |

Options, values and categories that only count for playing with others are left out on this page, like the category for debugging. An option can be in two categories: `colourblind_mode` is in `cat_assists` and `cat_accessibility`.

The fields of a category:

| Field | What it says | Stock |
|---|---|---|
| `hidden` | `True` keeps the category out of the menu, by its name | `cat_racestyle`, `cat_controls_generic`, `cat_controls_callibration`, `cat_controls_vff`, `cat_game_things`, `cat_graphics_benchmark`, `cat_graphics_display_mode` |
| `hidden_if_locked` | `True` hides the category when it is locked | `cat_difficulty`, `cat_story_options`, `cat_camera`, `cat_vr`, `cat_legal` |
| `ui_command` | Opens a page of its own | `cat_controls`: `settings_controls`, `cat_credits`: `open_credits` |

Some options have a title but no category, so the menu probably doesn't list them. `driver_retirements` and `driver_contract_length` are two of them, and the first example below builds on this guess.

## Order inside a category

`cat_audio` and `cat_accessibility` have a full list, `options_system.ui_layer.categories.category.option_order_category.option_order_category_item`. Each row names one option in the field `option`, probably from top to bottom. Every option of the two categories has its row. An option you move there probably needs a row too. `cat_assists` moves a single option with `options_system.ui_layer.categories.category.option_order_single`: `anchor` is `dynamic_racingline_type` and `item_to_move_after_anchor` is `colourblind_mode`. `item_to_move_before_anchor` is empty there. The other categories have neither list nor move. They probably follow the order of the rows in `options_system.options`.

## Rules between options

`options_system.restrictions.inter_value_restriction` holds 27 rules, and folders in `options_system.restrictions.inter_value_restrictions_folder` hold 37 more. Both have the same fields, here with the path of a rule in a folder:

| Field | What it says |
|---|---|
| `options_system.restrictions.inter_value_restrictions_folder.inter_value_restriction.definitions.value_subset` | The option and the values that set the rule off |
| `options_system.restrictions.inter_value_restrictions_folder.inter_value_restriction.restrictions.value_subset` | The option and the values it loses |
| `options_system.restrictions.inter_value_restrictions_folder.inter_value_restriction.restrictions.value_subrange` | For an option with numbers: `option`, `min_value` and `max_value`. Both numbers are the same in every row, so it is probably the value the option is held at |
| `options_system.restrictions.inter_value_restrictions_folder.inter_value_restriction.restrictions.disabled_description` | Text key for the hint |
| `threshold` | 1 in every rule, probably how many definitions have to match |
| `priority` | 100 in 56 rules, 95 in `steering_assist`, 50 in the 3 racing styles and 25 in the 4 story difficulties |

`values` starts with the option, and the rest are values. If no value follows, the row probably means the whole option: any value as the cause, or every value locked.

The rules of `options_system.restrictions.inter_value_restriction` that matter most for one player, and `safety_car_mode` from the folder `safety_car`:

| Rule | When | Takes away |
|---|---|---|
| `track_map` | `track_map`: `off`, `fullmap` | `map_rotation`: `on` |
| `lock_brakes` | `braking_assist`: `low`, `medium`, `high` | `abs`: `off` |
| `dynamic_racing_line` | `dynamic_racingline`: `off` | `dynamic_racingline_type`: `three_d`; `dynamic_racingline_highvis`: `on` |
| `flashbacks` | `recovery_mode`: `none`, `auto_reset` | `flashbacks`: `low`, `medium`, `high` |
| `corner_cutting` | `rules_and_penalties_mode`: `off` | `corner_cutting_mode`: `regular` |
| `steering_assist` | `steering_assist`: `on` | `braking_assist`: `off`, `low`, `medium`; `traction_control`: `off`, `medium` |
| `rules_and_flags` | `rules_and_penalties_mode`: `off`, `corner_cutting_only` | `safety_car_frequency`: `reduced`, `standard`, `increased`; `red_flag_frequency`: `reduced`, `standard`, `increased` |
| `pit_release_assist` | `pit_type`: `cinematic` | `pit_release_assist`: `off` |
| `vehicle_damage` | `vehicle_damage`: `off` | `vehicle_damage_rate`: `standard`, `simulation` |
| `adaptive_ai_difficulty` | `adaptive_ai`: `normal`, `super_slow` | `ai_strength`: only `25` |
| `formation_lap_type` | `formation_lap`: `off` | `formation_lap_type`: `Cinematic`, `Immersive` |
| `collisions_first_lap_only` | `simulation_collisions_enabled`: `on` | `collisions_off_first_lap_only`: `on` |
| `safety_car_mode` | `safety_car_frequency`: `off` | `safety_car_mode`: `Cinematic`, `Immersive` |

Two rules are longer. `osd` counts when `osd_available` is `off`, and takes `on` or the map away from 10 options: `track_map`, `delta_time`, `proximity_arrows`, `driver_tags`, `start_lights`, `virtual_rear_view_mirror`, `permanent_session_timer`, `driver_names`, `permanent_secondary_objectives`, `osd_cockpit_available`. `pro_mode` counts when `pro_mode` is `on`. It takes values away from 25 options, mostly the easier ones, and holds `ai_strength` at 110.

The other folders with rules for one player:

- **Practice length:** `session_lengths` takes `30_min` away from `practice_length` with a `race_length` of `100_percent` or a `feature_race_length` of `50_percent` or `100_percent`. It takes `45_min` and `60_min` away when one of the two is `3_laps`, `5_laps`, `25_percent` or `35_percent`. With the `practice_type` `none` only `none` is left, and with `short` or `full` it is taken away.
- **Race length:** 10 rules `session_length_…` in `session_lengths` tie `race_length`, `feature_race_length`, `sprint1_race_length` and `sprint2_race_length` to `session_length`. Each takes away the other lengths that `session_length` has. `session_length_5_laps` looks like a slip: for `sprint1_race_length` it takes away `5_laps` and leaves `3_laps`. Three rules `race_type_…` decide by `race_type` which sprint lengths can be `none`.
- **Story:** the folder `story_mode` holds `ai_strength` at 20 for `difficulty_easy`, 45 for `difficulty_medium`, 70 for `difficulty_hard`, 95 for `difficulty_expert`.
- **Racing style:** the folder `race_style` has the rules `casual_racestyle`, `standard_racestyle`, `expert_racestyle`. They take away the values that don't fit the style. The [presets](/reference/gamedb/option-tables#presets) only fill them.

## Sets that a mode names

`options_system.restrictions.restrictions_folder` holds named sets. A set has no cause of its own: a row somewhere else names it, or the game does. These folders matter for one player:

| Folder | Set | Takes away |
|---|---|---|
| `game_modes` | `no_flying_lap` | `flying_lap_allowed`: `on` |
| `game_modes` | `no_return_to_garage` | `return_to_garage_allowed`: `on` |
| `game_modes` | `no_simulation` | `simulation_allowed`: `on` |
| `game_modes` | `gm_collisions_off_first_lap_only` | `collisions_off_first_lap_only`: `off` |
| `invitationals` | `ac_restrictions` | `steering_assist`: `on`; `braking_assist`: `low`, `medium`, `high`; `dynamic_racingline`: `corners_only`, `always_on`; `recovery_mode`: `flashback`, `auto_reset`; `drift_assist`: `off`, `on`; the whole of `abs`, `traction_control`, `gearbox`, `pit_assist`, `pit_release_assist`, `ers_mode`, `auto_drs_mode`, `auto_fuel_mode` |
| `invitationals` | `drf_restrictions` | `traction_control`: `medium`, `full`; `steering_assist`: `on` |
| `invitationals` | `rival_duel_restrictions` | `drift_assist`: `off`, `on`; `adaptive_ai`: `normal`, `super_slow` |
| `invitationals` | `average_speed_restrictions`, `checkpoint_restrictions`, `time_attack_restrictions` | `drift_assist`: `off`, `on` |
| `practice_events` | `ers_management_restrictions` | `ers_mode`: `automatic` |
| `session_lengths` | `short_race_f1`, `short_race_f2` | `formation_lap`: `on`; `safety_car_frequency`: `reduced`, `standard`, `increased`; `red_flag_frequency`: `reduced`, `standard`, `increased` |
| `session_states` | `garage_restrictions` | `customisation_camera`: `wing`, `nose_cam`, `nose_cam_alt`, `near_chase`, `far_chase` |

These fields name a set, among others. Several sets have a comma between them:

- `game_modes.ModeChampionship.optionRestrictions` for a championship or career. `grand_prix_23` has `no_simulation`, and it is empty in `driver_career_26` and `my_team_career_26`. [Pit lane](/reference/std/pitlane) can lift two of these sets in code.
- `content_sets.content_set.option_restrictions.restriction` for a content set: `2025` and `2026` have the set `2025` from the folder `product`, which takes `automatic` away from `pit_type`.
- `practice_programmes_26.programmes.practice_programme.restrictions` for a [practice programme](/reference/gamedb/practice-tables): `ers_management` has `ers_management_restrictions`.
- `restrictions` in the settings of an [invitational event](/reference/gamedb/invitational-tables), such as `invitational_events.Invitationals.Rounds.Round.Drift_Settings.restrictions`.

No other table names the sets in `session_lengths` and `session_states`, so the game itself probably picks them. `options_system.restrictions.restrictions` has three sets outside a folder. By its name `always` counts everywhere. It takes `manual_and_clutch` away from `gearbox`.

## Locks of a mode

`options_system.context.tag_folder.game_mode_tag.restrictions` locks options for a whole mode, with the same `value_subset` rows. These are the main modes for one player. `sm` is probably the story mode, by its text key:

| Mode | Options it locks | The first ones |
|---|---|---|
| `career` | 4 | `qualifying_length`: `none`; `session_length`: `3_laps`; `weekend_structure`: `standard`, `sprint`; the whole of `rules_and_penalties_mode` |
| `sm` | 16 | `parc_ferme_rules`: `on`; `rules_and_penalties_mode`: `corner_cutting_only`; `formation_lap`: `on`; `tyre_carcass`: `on` |

`options_system.context.tag_folder.game_setup_mode_tag.restrictions` does the same for a setup mode. A setup mode tag you copy for your own mode brings the locks of its source along.

## Examples

A career option that has no category, put with the others. That the menu leaves out an option without a category, and lists it once it has one, is a guess. `driver_retirements` is for `filter_expert` alone, so look for it on that level:

```json
{
  "ops": [
    { "op": "set", "select": "options_system.options.career.options_folder[_metadata_=career].option[_metadata_=driver_retirements]",
      "field": "categories", "value": "cat_career" }
  ]
}
```

A career without flashbacks. The first operation copies a set, the second changes what it takes away, and the third names it in the row of your career. `my_career` stands for [your own row](/std/systems/career). That the game finds a set an addon has added is a guess too:

```json
{
  "ops": [
    { "op": "add-row", "table": "options_system.restrictions.restrictions_folder[_metadata_=game_modes]",
      "from": "options_system.restrictions.restrictions_folder[_metadata_=game_modes].restrictions[_metadata_=no_simulation]",
      "set": { "_metadata_": "my_no_flashbacks" } },
    { "op": "set", "select": "options_system.restrictions.restrictions_folder[_metadata_=game_modes].restrictions[_metadata_=my_no_flashbacks].value_subset[_metadata_=simulation_allowed]",
      "field": "values", "value": "recovery_mode,flashback" },
    { "op": "set", "select": "game_modes.ModeChampionship[_metadata_=my_career]",
      "field": "optionRestrictions", "value": "my_no_flashbacks" }
  ]
}
```

A set of your own like this leaves the modes alone that don't name it. A change to a rule between options or to a lock of a mode counts everywhere.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Option and difficulty tables](/reference/gamedb/option-tables) for values, defaults and presets.
- [Addon settings](/reference/addons/settings) for settings of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
