# Driving display tables

These tables hold small things around the driver: the proximity arrows, the warnings on the screen, the colours of the racing line, the rear light and the reset to the track. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

For a display of your own use [HUD operations](/reference/ops/hud).

## Proximity arrows

`proximity_arrows` is a single row. The arrows show a car beside or behind the player:

| Field | Stock | What it says |
|---|---|---|
| `distance_threshold` | 50 | Distance at which an arrow comes up |
| `inner_distance_threshold` | 25 | Second distance |
| `outer_distance_threshold` | 5 | Third distance |
| `red_arrow_distance` | 10 | Distance at which an arrow is red |
| `front_red_angle` | 15 | Angle of the red area in front |
| `back_red_angle` | 26 | Angle of the red area behind |
| `front_fade_angle` | 50 | Angle at which an arrow fades in front |
| `angle_position` | 0.3 | Place of the arrow on the circle |
| `bounding_circle_width` | 0.28 | Width of the circle on the screen |
| `bounding_circle_height` | 0.14 | Height of the circle on the screen |

The distances are probably in metres. All cars use the same row, so a longer or shorter car probably doesn't change the arrows.

## Warnings on the screen

| Path | Stock | What it says |
|---|---|---|
| `osd.drs_distance.min_distance` | 250 | Distance in front of a DRS zone at which the display shows it |
| `osd.x_mode_distance.min_distance` | 300 | The same for the straight mode of 2026 |
| `osd.ers_distance.min_distance` | 300 | The same for the overtake mode |
| `osd.car_temperature.cold` | 0.1 | Share of the scale that counts as cold |
| `osd.car_temperature.hot` | 0.9 | Share of the scale that counts as hot |
| `osd.car_damage.show_panel` | 0.1 | Damage at which the panel comes up |
| `osd.car_damage.warning_light` | 0.2 | Damage at which the warning light comes on |
| `osd.car_damage.early_warning_light` | 0.4 | Damage for the early warning |

`osd.practice_graph` has the colours and the line width of the graph in practice.

## Colours of the racing line

`drl.colour_blind_settings.drl_colour` has one row per setting for colour blindness. These are the main colours, as red, green and blue:

| Field | `off` | `protanopia` | `deuteranopia` | `tritanopia` |
|---|---|---|---|---|
| `normal` | #14C914 | #001BD5 | #5FAFFF | #121212 |
| `warn` | #DCDC00 | #0CD124 | #D700FF | #DCDC00 |
| `danger` | #DC0000 | #C600C6 | #BCBCBC | #DC0000 |
| `pit` | #0099D4 | #FFCC66 | #0099D4 | #0099D4 |

`normal` is probably where you accelerate, `warn` where you lift and `danger` where you brake. Each has a second colour in `…_highlight`, brighter in all but one case (`danger` of `deuteranopia`).

The database holds a colour as one signed number. `-65536` is `0xFFFF0000`, full red: the first byte is the opacity. `drl.ai_difficulty` is 0.95, probably the AI strength at which the line brakes.

## Rear light

`rear_lights.flash_settings` holds how the red light at the back flashes, in seconds:

| Row | `flash_period` | `time_light_on` |
|---|---|---|
| `raining` | 0.3 | 0.2 |
| `harvesting` | 0.5 | 0.5 |

## Reset to the track

`pause_menu.reset_to_track` holds when the player can ask for a reset: `max_speed` 4.5 and `timer` 3, the seconds below that speed.

## Driver of the day

`driver_of_the_day` holds the points for the vote after the race:

| Field | Stock |
|---|---|
| `points_for_clean_drive` | 4 |
| `points_for_fastest_lap` | 6 |
| `points_per_overtake` | 2 |
| `points_per_position_above_grid_pos` | 2 |

## Vehicle helpers

`vehicle_helpers`:

| Field | Stock | What it says |
|---|---|---|
| `critically_low_fuel_expected_speed_scalar_easy` | 0.8 | Speed the game expects of a car that is critically low on fuel, with the option `low_fuel_mode` on `easy` |
| `critically_low_fuel_expected_speed_scalar_hard` | 0.35 | The same on `hard` |
| `formation_lap_extra_time_to_get_up_to_speed` | 2 | Extra seconds to get up to speed on the formation lap |
| `frontWingDamageForYellow` | 1 | Front wing damage that brings a yellow flag |
| `safetyCarShortShift` | 0.9 | Factor for shifting early behind the safety car |

`vehicle_helpers.drift_settings` says what counts as a drift:

| Field | Stock | What it says |
|---|---|---|
| `max_drift_angle` | 65 | Largest angle that counts |
| `min_drift_time` | 0.2 | Shortest drift in seconds |
| `min_time_between_drifts` | 0.1 | Shortest pause |
| `min_time_on_track_before_drift_starts` | 0.1 | Time on the track before one counts |
| `recently_drifted_countdown` | 1 | Seconds for which a drift is remembered |

## Example

Arrows that come up earlier, and a reset that is ready after one second:

```json
{
  "ops": [
    { "op": "set", "select": "proximity_arrows",
      "field": "distance_threshold", "value": "70" },
    { "op": "set", "select": "pause_menu.reset_to_track",
      "field": "timer", "value": "1" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [HUD operations](/reference/ops/hud) for the race display.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
