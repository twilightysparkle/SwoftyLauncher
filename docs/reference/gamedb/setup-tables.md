# Car setup tables

These tables hold the sliders of the car setup screen and the setups the game offers and gives the AI. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## Sliders

`car_setup.sliders.slider_N` has 42 rows, one per slider. `min` and `max` are the ends of the slider, `steps` is the number of steps between them.

| Slider | `min` | `max` | `steps` |
|---|---|---|---|
| `front_wing`, `rear_wing` | 0 | 50 | 50 |
| `on_throttle`, `off_throttle`, `mid_corner` | 10 | 100 | 18 |
| `diff_high_speed` | 200 | 300 | 10 |
| `diff_preload` | 0 | 120 | 10 |
| `ramp_differential` | 20 | 80 | 3 |
| `engine_braking_fraction` | 0 | 100 | 10 |
| `front_camber` | -3.5 | -2.5 | 10 |
| `rear_camber` | -2 | -1 | 10 |
| `front_toe` | 0 | 0.2 | 20 |
| `rear_toe` | 0.1 | 0.25 | 15 |
| `front_suspension`, `rear_suspension` | 1 | 41 | 40 |
| `front_antiroll_bar`, `rear_antiroll_bar` | 1 | 21 | 20 |
| `front_suspension_height` | 15 | 35 | 20 |
| `rear_suspension_height` | 40 | 60 | 20 |
| `brake_pressure` | 80 | 100 | 20 |
| `brake_bias` | 50 | 70 | 20 |
| `brake_bm` | 0 | 10 | 10 |
| `brake_bm_input_start` | 0 | 40 | 8 |
| `brake_bm_input_end` | 60 | 100 | 8 |
| `brake_ch_front`, `brake_ch_rear` | 60 | 100 | 2 |
| `brake_bd_factor_front`, `brake_bd_factor_rear` | 0 | 100 | 5 |
| `ballast` | 1 | 11 | 10 |
| `fuel_load` | 5 | 110 | 105 |
| `front_left_tyre_pressure`, `front_right_tyre_pressure`, and both with `_inter` and `_wet` | 22.5 | 29.5 | 70 |
| `rear_left_tyre_pressure`, `rear_right_tyre_pressure`, and both with `_inter` and `_wet` | 20.5 | 26.5 | 60 |

`reverse_direction` is on for `brake_bias` only.

Two facts from [Setup screen layout](/reference/std/setup-layout) matter before you change a row:

- `min` and `max` set the number on the screen. The physics never reads them: it divides the step by `steps` and uses the range in the car's own files. A wider `min` to `max` therefore shows other numbers and leaves the car as it was.
- `steps` counts for both. A setup stores the step, so another `steps` value changes what every stored setup and every preset means.

For one season's own ranges use a `setup.layout` record. It swaps the numbers only while your content runs.

## Setups per car package

`car_setup.presets.vehicle_package_setups_N` has 43 rows, one per car package, such as `f1_2025_vehicle_package`, `f1_2026_vehicle_package` and `f2_2025_vehicle_package`. Each has the parts `player` and `ai`, and each part has five setups:

| Setup | Front and rear wing, `player`, 2025 | 2026 |
|---|---|---|
| `max_downforce` | 48 and 48 | 48 and 50 |
| `med_downforce` | 36 and 36 | 38 and 38 |
| `balanced` | 23 and 23 | 25 and 25 |
| `med_speed` | 12 and 12 | 12 and 12 |
| `max_speed` | 0 and 0 | 0 and 0 |

A setup has one value per slider, and the value is a **step**, not the number on the screen. The screen shows `min + (max - min) × step / steps`. The `balanced` setups, as steps and as screen numbers:

| Slider | 2025 `player` | 2025 `ai` | 2026 `player` | 2026 `ai` |
|---|---|---|---|---|
| `front_wing` | 23 (23) | 21 (21) | 25 (25) | 27 (27) |
| `rear_wing` | 23 (23) | 23 (23) | 25 (25) | 24 (24) |
| `on_throttle` | 4 (30) | 16 (90) | 10 (60) | 14 (80) |
| `off_throttle` | 9 (55) | 9 (55) | 8 (50) | 6 (40) |
| `mid_corner` | 8 (50) | 8 (50) | 3 (25) | 8 (50) |
| `front_camber` | 1 (-3.4) | 0 (-3.5) | 0 (-3.5) | 0 (-3.5) |
| `rear_camber` | 1 (-1.9) | 0 (-2) | 0 (-2) | 0 (-2) |
| `front_toe` | 8 (0.08) | 2 (0.02) | 4 (0.04) | 2 (0.02) |
| `rear_toe` | 8 (0.18) | 2 (0.12) | 5 (0.15) | 2 (0.12) |
| `front_suspension` | 36 (37) | 36 (37) | 36 (37) | 40 (41) |
| `rear_suspension` | 18 (19) | 10 (11) | 15 (16) | 2 (3) |
| `front_antiroll_bar` | 14 (15) | 14 (15) | 14 (15) | 10 (11) |
| `rear_antiroll_bar` | 8 (9) | 10 (11) | 7 (8) | 16 (17) |
| `front_suspension_height` | 10 (25) | 10 (25) | 10 (25) | 8 (23) |
| `rear_suspension_height` | 10 (50) | 7 (47) | 12 (52) | 9 (49) |
| `brake_pressure` | 17 (97) | 20 (100) | 17 (97) | 20 (100) |
| `front_left_tyre_pressure` | 17 (24.2) | 17 (24.2) | 17 (24.2) | 8 (23.3) |
| `rear_left_tyre_pressure` | 8 (21.3) | 8 (21.3) | 8 (21.3) | 14 (21.9) |

`brake_bias` is left out of the table, because what `reverse_direction` does to its number has not been checked.

The AI drives other setups than the player gets offered. In the `balanced` setup of 2026 it has a much stiffer rear anti-roll bar and nearly the softest rear springs. In both seasons it runs full brake pressure.

A car package of your own needs its own row with all 420 values. [Car setups of a vehicle package](/reference/ops/database#car-setups-of-a-vehicle-package) shows how, and what happens without one.

## Example

Less wing for the player's balanced setup of the 2026 cars, and a softer rear anti-roll bar for the AI's:

```json
{
  "ops": [
    { "op": "set", "select": "car_setup.presets.vehicle_package_setups[_metadata_=f1_2026_vehicle_package].player.balanced",
      "field": "front_wing", "value": "20" },
    { "op": "set", "select": "car_setup.presets.vehicle_package_setups[_metadata_=f1_2026_vehicle_package].player.balanced",
      "field": "rear_wing", "value": "20" },
    { "op": "set", "select": "car_setup.presets.vehicle_package_setups[_metadata_=f1_2026_vehicle_package].ai.balanced",
      "field": "rear_antiroll_bar", "value": "10" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Setup screen layout](/reference/std/setup-layout) for your own sliders, order and labels.
- [Car physics](/std/systems/car-physics) for the physics behind a slider.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
