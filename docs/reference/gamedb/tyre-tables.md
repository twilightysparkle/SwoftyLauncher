# Tyre tables

These tables decide which compounds a race weekend has, how many sets a car gets, which sets it must keep or use, and how a compound looks. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

## How the tables fit together

1. `tyres.compound_classes.CompoundClass_N` picks the tyre range for a game mode, a season and a weekend format.
2. Its `CompoundOptions_N` rows are the range's slots, from softest to hardest, then the wet tyres. Each slot lists the physical compounds it may hold and one visual compound.
3. `track_data.game_setup` names the three compounds each track brings.
4. The physical compound sets the driving, the visual compound sets the colour, name and icon.

The two current F1 ranges:

| Row | Season | Format | Slots |
|---|---|---|---|
| `f1` | 2023 to 2025 | normal | `Softer`, `Medium`, `Harder`, `Intermediate`, `Wet` |
| `f1_sprint` | 2023 to 2025 | sprint | the same |
| `f1_26` | 2026 | normal | the same, with the 2026 tyre looks |
| `f1_sprint_26` | 2026 | sprint | the same, with the 2026 tyre looks |

`classic` has two slots, `Dry` and `Wet`, and no allocation screen (`show_allocation_screen`). The F2 rows have `SuperSoft`, `Soft`, `Medium`, `Hard` and `Wet`.

## Physical compounds

`tyres.physical_compounds.PhysicalCompound_N` has 23 rows. `physics_code` names the compound in the car's tyre files:

| Compound | `physics_code` | Older row with the same code |
|---|---|---|
| `C6` | `hso` | `HyperSoft` |
| `C5` | `uso` | `UltraSoft` |
| `C4` | `sup` | `SuperSoft`, `F2_SuperSoft` |
| `C3` | `sof` | `Soft`, `F2_Soft` |
| `C2` | `med` | `Medium`, `F2_Medium`, `ClassicDry` |
| `C1` | `har` | `Hard`, `F2_Hard` |
| `C0` | `sha` | `SuperHard` |
| `Intermediate` | `int` | |
| `Wet` | `wet` | `F2_Wet`, `ClassicWet` |

`is_slick` and `is_full_wet` sort them into slicks, full wets and, with both off, intermediates.

## Looks

`tyres.visual_compounds.VisualCompound_N` has 28 rows with the `colour` of the HUD, the `icon_code`, the `display_name` and the `material_context` of the tyre's side wall. The 2025 and the 2026 tyres have the same colours but another side wall:

| Slot | 2025 row, `material_context` | 2026 row, `material_context` |
|---|---|---|
| `Softer` | `Soft_2018`, `SuperSoft` | `Soft_f1_26`, `Soft` |
| `Medium` | `Medium_2018`, `Soft` | `Medium_f1_26`, `Medium` |
| `Harder` | `Hard_2018`, `Medium` | `Hard_f1_26`, `Hard` |

## Compounds per track

`track_data.game_setup.TrackDataSet_N` has 20 rows, most of them for one season and weekend format, such as `f1_2025` and `sprint_f1_2026`. They have rows per track, and the `TyreData` row of a track names the compounds:

| Field | Stock in `f1_2026` |
|---|---|
| `compound_softer`, `compound_medium`, `compound_harder` | C5, C4, C3 on more than half of the 29 tracks |
| `softer_preset`, `balanced_preset`, `harder_preset` | `softer`, `balanced`, `harder` |
| `chance_of_using_softer_preset`, `chance_of_using_harder_preset` | 10 to 40, 20 to 50 |
| `mandatory_tyres` | `TyresPerSessionPreset` |
| `number_of_intermediate_tyres`, `number_of_wet_tyres` | 4, 3 |
| `enforce_pitstops_in_wet_weather` | off |

Some tracks of the two seasons:

| Track | 2025 | 2026 |
|---|---|---|
| `monaco`, `montreal`, `baku`, `imola` | C6, C5, C4 | C5, C4, C3 |
| `silverstone` | C4, C3, C2 | C3, C2, C1 |
| `spa_francorchamps` | C4, C3, C1 | C4, C3, C2 |
| `texas` | C4, C3, C1 | C4, C3, C1 |
| `bahrain`, `suzuka`, `losail` | C3, C2, C1 | C3, C2, C1 |

## Two stops at Monaco

A `MandatoryPitstopsOverride` row under a track's `TyreData` sets `required_pitstops` for one `session`. Only Monaco rows have one. In 2025 it asks for 2 stops in `race` (`f1_2025`) and in `race_2`, the main race of a sprint weekend (`sprint_f1_2025`). Those two rows also turn on `enforce_pitstops_in_wet_weather` and give the cars 4 sets of wet tyres. The base data set `f1`, the `parent_data_set` of the 2025 and 2026 normal rows, has the `race` override too. The 2026 rows have none of their own, and whether `f1_2026` takes the parent's hasn't been checked.

## Sets per session

A preset has one list per session with five numbers: softer, medium, harder, intermediate and wet. `tyres.allocation_tyre_presets.TyresPerSessionPreset_N` has 12 rows of sets, for example:

| Session | `softer` | `balanced` | `harder` |
|---|---|---|---|
| `Practice1` | `0,1,1,0,0` | `1,0,1,0,0` | `1,1,0,0,0` |
| `Practice2` | `1,1,0,0,0` | `1,1,0,0,0` | `1,1,0,0,0` |
| `Practice3` | `2,0,0,0,0` | `2,0,0,0,0` | `2,0,0,0,0` |
| `Qualifying1` | `2,0,0,0,0` | `2,0,0,0,0` | `2,0,0,0,0` |
| `Qualifying2` | `2,0,0,0,0` | `1,1,0,0,0` | `1,0,1,0,0` |
| `Qualifying3` | `1,0,0,0,0` | `1,0,0,0,0` | `1,0,0,0,0` |
| `Race` | `0,1,1,0,0` | `0,1,1,0,0` | `0,1,1,0,0` |

The other nine are the `_sprint`, `_monaco` and `_sprint_monaco` versions. In a sprint weekend `Race` is the sprint and `Race2` the main race.

`tyres.mandatory_tyre_presets.TyresPerSessionPreset_N` holds the sets a session requires:

| Row | Required |
|---|---|
| `TyresPerSessionPreset` | Q3: 1 softer. Race: 1 medium and 1 harder |
| `TyresPerSessionSprintPreset` | Sprint qualifying: 1 medium, 1 medium, 1 softer. Q3: 1 softer. Main race: 1 medium and 1 harder |

## Grip and wear per track

- `tracks.Track_N.Tyres_0.tyre_grip_modifier` is the track's grip: 1 at `silverstone` and `losail`, 0.988 at `spa_francorchamps`, 0.95 at `monaco` and `montreal`. A row `tracks.Track_N.Tyres_N.track_grip_modifiers_N` can set another value per car package. Only `madrid` has one.
- `tracks.Track_N.tyre_wear` is `Low`, `Medium` or `High` (empty on four short layouts), a row of `tracks.attributes.TyreWear_N` with only a text. The numbers are in `tyres.tyre_wear_scales`.

## Example

One stop less at Monaco in 2025, harder tyres at Monza in 2026 and five sets of intermediates at Spa:

```json
{
  "ops": [
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2025].TrackData[_metadata_=monaco].TyreData[_metadata_=TyreData].MandatoryPitstopsOverride[_metadata_=MandatoryPitstopsOverride]",
      "field": "required_pitstops", "value": "1" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=monza].TyreData[_metadata_=TyreData]",
      "field": "compound_softer", "value": "C4" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=monza].TyreData[_metadata_=TyreData]",
      "field": "compound_medium", "value": "C3" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=monza].TyreData[_metadata_=TyreData]",
      "field": "compound_harder", "value": "C2" },
    { "op": "set", "select": "track_data.game_setup.TrackDataSet[_metadata_=f1_2026].TrackData[_metadata_=spa_francorchamps].TyreData[_metadata_=TyreData]",
      "field": "number_of_intermediate_tyres", "value": "5" }
  ]
}
```

A compound has to be in the slot's `physical_compounds` list, and `f1_sprint` and `f1_sprint_26` leave out C0. Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Car physics](/std/systems/car-physics) for the grip of a car's tyres.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
