# Livery and decal tables

These tables hold the paint of the cars a player can design: ready-made looks with colours and race numbers, the places where decals fit, and the designs the game picks at random. You need them for a team with its own colours, or to give decals more room. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A car with a model of its own gets its paint and its stickers from its textures: see [Make a livery](/make/livery). A new brand for the decal editor is in [Adding a sponsor](/reference/data/sponsors), and the decals a career unlocks are in [Sponsor loyalty tables](/reference/gamedb/sponsor-tables).

## Colours as numbers

Every colour here is one signed number, as in the [Driving display tables](/reference/gamedb/display-tables#colours-of-the-racing-line). To turn `#RRGGBB` into it, put `FF` in front, read that as a hexadecimal number and take away 4,294,967,296:

| Colour | Number in the database |
|---|---|
| #FFFFFF | `-1` |
| #000000 | `-16777216` |
| #FF0000 | `-65536` |
| #00573F | `-16754881` |

All colours in the tables below have full opacity. An empty value means that the row doesn't set one.

## Ready-made looks

A row of `entrants.vehicles.vehicle_customisations.vehicle_customisation` is a complete look for a customisable car. A seat in a line-up names it in `entrants.entrant_lists.entrant_list.entrant.vehicle_customisation`, see [Entrant tables](/reference/gamedb/entrant-tables#a-seat).

| Field | What it says |
|---|---|
| `customisation_vehicle` | The year of the car, `2025` or `2026` |
| `default_livery` | The pattern of the paint, a row of `customisation.custom_liveries.liveries.Livery` |
| `livery_colour_1` to `livery_colour_4` | The four colours of the pattern |
| `livery_finish_1` to `livery_finish_3` | The paint finish. There is no fourth field |
| `decal_placement_file` | The decals on the car, see [Decal layouts](#decal-layouts) |
| `driver_number_front`, `driver_number_back` | The style of the race number, see [Race numbers](#race-numbers) |
| `driver_number_front_colour_1` to `…_3`, `driver_number_back_colour_1` to `…_3` | The colours of the number |

The first ten rows with the name of a driver, and the two of a team:

| Row | `decal_placement_file` | Colour 1 | Colour 2 | Colour 3 | Colour 4 | Finish 1, 2, 3 |
|---|---|---|---|---|---|---|
| `arron_barnes` | `seren` | #F2F2F2 | #FF3737 | #3F0071 | #E215FF | satin, gloss, metallic |
| `martin_giles` | `kompass` | #FFFFFF | #39B798 | #FFFFFF | #FFFFFF | gloss, metallic, gloss |
| `naota_izumi` | `rgb` | #000000 | #4F4F4F | #A8A8A8 | #FFFFFF | satin, satin, satin |
| `lars_kaufmann` | `quest` | #393939 | #FEBF01 | #E72323 | #000000 | gloss, matte, matte |
| `marie_laursen` | `limelight` | #000000 | #0000A0 | #FF0000 | #690DE6 | metallic, metallic, satin |
| `flavio_nieves` | `neonfusion2` | #FF0000 | #FFFFFF | #FFFFFF | #FF0000 | satin, gloss, gloss |
| `klimek_michalski` | `x-formig` | #FFFFFF | #000000 | #2E96EB | #FFFFFF | gloss, satin, gloss |
| `santiago_moreno` | `xenon_1` | #313131 | #C8006D | #002CF7 | #4F4F4F | matte, metallic, metallic |
| `benjamin_coppens` | `asiaticdynamics` | #5A5A5A | #CC0000 | #FFF03C | #1250AB | metallic, gloss, gloss |
| `alex_murray` | `atlantic1` | #1365DF | #88F3F9 | #0B3391 | #FFFFFF | metallic, gloss, gloss |
| `konnersport_vehicle_customisation` | - | #5500AA | #000055 | #BFC426 | #FFF700 | gloss, gloss, gloss |
| `zenith_vehicle_customisation` | - | #5500AA | #000055 | #1642D6 | #FFF700 | gloss, gloss, gloss |

The other 10 drivers are `lucas_roth`, `igor_correia`, `sophie_levasseur`, `jonas_schiffer`, `alain_forest`, `jay_letourneau`, `esto_saari`, `yaser_atiyeh`, `callisto_calabresi` and `howard_clarke`. All 20 come a second time for 2026, with `_2026` at the end. Their colours and finishes are the same, except for `marie_laursen_2026`, `flavio_nieves_2026` and `benjamin_coppens_2026`. `rashid_nair_2026` and `jack_tremblay_2026` only exist for 2026. The two rows of a team have no number style and no decals of their own. Leave the rows alone whose names start with `beta`, `test`, `decal_test` or `ce`: they look like leftovers.

## Paint finishes

The names in `livery_finish_1` to `livery_finish_3` are rows of `customisation.custom_paint_finishes.paint_finish`:

| Row | `base_colour_roughness` | `metallic` | First byte of `metallic` |
|---|---|---|---|
| `matte` | 255 | 33554431 | 1 |
| `gloss` | 1 | 33554431 | 1 |
| `metallic` | 40 | -922746881 | 200 |
| `satin` | 90 | -1761607681 | 150 |

`metallic` is stored like a colour. The last three bytes are white in every row, so only the first one differs. It is probably the strength of the metal effect.

## Race numbers

A number style is a row of `customisation.custom_driver_numbers.driver_numbers.DriverNumber`. It says how the digits look, not which number the car has: that is `car_number` of the seat. These are the styles in the looks above and in the random designs below:

| Row | `material_path` | `nb_colours` |
|---|---|---|
| `DriverNumber01` | `ansu02` | 2 |
| `DriverNumber04` | `hago02` | 4 |
| `DriverNumber10` | `mono01` | 1 |

`nb_colours` says how many colours the style uses. `colour_1_default` to `colour_4_default` hold its own colours.

## Decal layouts

`customisation.decal_customisation_system.decal_placement_files.DecalPlacementFile` has 53 rows, 24 of them for 2026. Each names a file with the decals of a whole car in `file_path`, such as `decal_editor/azure_player.json` for `azure_player`. The database has no positions of single decals: those are in the files. The row and the file don't always have the same name: `kompass1` loads `decal_editor/exotiger2.json`. Look up `file_path` before you replace a file.

## Areas for decals

`customisation.decal_customisation_system.projection_areas.ProjectionArea` has one row per part of the car and year: 18 for 2025 (`fom_car_2025_left_side`) and the same 18 for 2026 (`fom_car_2026_left_side`). The table leaves out the first part of the name:

| Area | `max_slots_count` | `default_xz_scale` | `min_xz_scale` | `max_xz_scale` | `default_y_scale` |
|---|---|---|---|---|---|
| `left_side`, `right_side` | 10 | 0.3 | 0.126 | 1.2 | 1 |
| `left_nose`, `right_nose` | 4 | 0.2 | 0.15 | 1 | 0.3 |
| `top_nose` | 6 | 0.3 | 0.126 | 2 | 0.8 |
| `front_wing` | 6 | 0.21 (2026: 0.6) | 0.2 | 2 | 0.8 |
| `front_wing_left_side`, `front_wing_right_side` | 3 | 0.2 | 0.126 | 1 | 0.3 |
| `rear_wing_top` | 6 | 0.5 | 0.126 | 1.2 | 0.3 |
| `rear_wing_underneath` | 4 | 0.165 | 0.126 | 0.66 | 0.3 |
| `rear_wing_left_side`, `rear_wing_right_side` | 4 | 0.375 | 0.126 | 0.66 | 0.3 |
| `halo_inside` | 4 | 0.11 | 0.08 | 0.66 | 0.3 |
| `halo_left_side` | 4 | 0.15 | 0.08 | 0.26 | 0.3 |
| `halo_right_side` | 4 | 0.15 | 0.05 | 0.26 | 0.3 |
| `halo_top` | 6 | 0.25 | 0.1 | 1 | 0.3 |
| `left_mirror`, `right_mirror` | 2 | 0.22 (2026: 0.12) | 0.12 | 0.35 | 0.3 |

`max_slots_count` is the largest number of decals. In a My Team career the number grows with the level, up to the same value: see [Places for decals](/reference/gamedb/sponsor-tables#places-for-decals). For more decals you probably have to raise both. `left_side` and `right_side` have a `reserved_slots_count` of 1, the other areas 0.

The xz numbers are probably the size of a decal on the surface, and `default_y_scale` how deep it reaches into the car. The two sides of the halo differ in the smallest size, although they mirror each other.

More fields of the table:

| Field | What it says |
|---|---|
| `compatible_vehicle_group` | The cars it belongs to, `2025` or `2026` |
| `decal_origin_point` | Where a new decal starts on the car |
| `top_left_corner`, `bottom_right_corner` | The corners of the area, probably the limits for moving a decal |
| `input_right`, `input_up` | Directions on the car for a move to the right and up |
| `matching_mirrored_side` | The area on the other side that a mirrored decal goes to |
| `rendering_model_part_index` | Number of the car part it is drawn on |

`decal_origin_point` has three numbers. By the stock values they are sideways, up and forward: `front_wing` starts at 0, 0, 2.985 and `rear_wing_top` at 0, 0.5, -2.1. The left side of the car has positive sideways numbers. The corners don't use these directions: their first two numbers are probably the way to the right and up on the area itself.

9 of the 18 areas have another starting point for 2026, and all 18 another place on the texture (`indirect_mapping_uv`). The areas belong to the shape of these two cars, so they probably don't fit a model with another shape.

## Mirrored decals

12 of the 18 areas have a partner in `matching_mirrored_side`. Two fields of `customisation.custom_decal_sets.decal_sets.DecalSet` say what happens to a decal there:

- `allows_flipping`: whether the picture can be flipped. 60 of the 746 decals allow it. A flipped picture probably reads backwards, so `False` is the safe choice for a logo with text.
- `rotation_offset_on_mirror`: an angle that is added on the other side, probably in degrees. 11 decals have one, such as `loop_s3` with 180.

## Random designs

By its name, `customisation.decal_customisation_system.randomisation_livery_designs.LiveryDesignList` holds the designs the game picks from when it paints a car at random. The list `2025` has 10 designs, 6 for the car of 2025 and 4 for the car of 2026. The other list, `beta`, looks like a leftover. These are the ones for 2025:

| `LiveryDesign` | `decal_placement_file` | Colour 0 | Colour 1 | Colour 2 | Colour 3 | Number style |
|---|---|---|---|---|---|---|
| `azure_player` | `azure_player` | #3C5C9F | #FFFFFF | #000000 | #ED31F2 | `DriverNumber04` |
| `futurepop_player` | `futurepop_player` | #FFFFFF | #CC0000 | #0DCEFF | #0DCEFF | `DriverNumber10` |
| `visid_default` | `visid_default_player` | #EA3650 | #01020F | #60C7F8 | #EF6448 | `DriverNumber01` |
| `visid_red` | `visid_red_player` | #000000 | #D20D0D | #BF0000 | #000000 | `DriverNumber10` |
| `neonfusion_player` | `neonfusion_player` | #FFFFFF | #133C09 | #A82020 | #FFFFFF | `DriverNumber10` |
| `visid_white` | `visid_white_player` | #FFFFFF | #000000 | #FFFFFF | #FC9538 | `DriverNumber10` |

`azure_player` and `futurepop_player` have the same colours in their row for 2026 (`azure_player_2026`). In `neonfusion_player` and `visid_white` the first two colours change places there.

The colours count from 0 here (`livery_colour_0` to `livery_colour_3`), and from 1 in the ready-made looks. The finishes do the same, and there are four of them. `visid_white` and `visid_white_2026` share the `id` 5.

`customisation.decal_customisation_system.decal_animations.DecalAnimation` probably holds how a decal can blink. It has a single row, `PULSE`. `loop_duration` is 3, probably seconds. `pulse_graph` is a curve over that time with 8 points, and its highest value is 0.85 at 0.75 of the loop.

## Example

A look of your own for the car of 2026 in green, gold and white, copied from a stock row, and a higher limit for the size of decals on its front wing (2 in the stock row):

```json
{
  "ops": [
    { "op": "add-row", "table": "entrants.vehicles.vehicle_customisations",
      "from": "entrants.vehicles.vehicle_customisations.vehicle_customisation[_metadata_=alex_murray_2026]",
      "set": { "_metadata_": "my_team_look",
               "livery_colour_1": "-16754881", "livery_colour_2": "-867792", "livery_colour_3": "-1",
               "livery_finish_1": "gloss" } },
    { "op": "set", "select": "customisation.decal_customisation_system.projection_areas.ProjectionArea[_metadata_=fom_car_2026_front_wing]",
      "field": "max_xz_scale", "value": "2.5" }
  ]
}
```

The copy has every field of the source row, so the new row is complete. What you don't set stays as in `alex_murray_2026`: the pattern, the race number, white as the fourth colour and the decals of `atlantic1_2026`. Leave out `stat_id`: the launcher gives the copy [a free one](/reference/ops/database#stat-ids).

Then write `my_team_look` into `entrants.entrant_lists.entrant_list.entrant.vehicle_customisation` of your own seats. In the stock line-ups, every seat with a look for 2026 has the car `fom_car_2026`.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Liveries](/std/systems/liveries) for liveries as records of an addon.
- [Adding a livery](/reference/data/livery) for an extra choice in the livery picker.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
