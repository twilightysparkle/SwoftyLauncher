# Scene and team boss tables

These tables hold the scenes around a race: which team boss a team has, which podium scenes the game picks from, and which people a scene needs. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

The files of a scene are in the game's packages. A row here only names them, so a new scene also needs its files.

## Team bosses

`animation.team_data.teamData` has a row per team and season. `team_boss` names a row of `animation.team_data.principal_characters.character`:

| Row | `team_boss` |
|---|---|
| `ferrari_2024` | `fred_vasseur` |
| `mercedes_2024` | `toto_wolff` |
| `williams_2024` | `james_vowles` |
| `redbull_2024` | `christian_horner` |
| `forceindia_2024` | `mike_krack` |
| `tororosso_2024` | `laurent_mekies` |
| `sauber_2024` | `alessandroalluni_bravi` |
| `mclaren_2024` | `andrea_stella` |
| `haas_2024` | `ayao_komatsu` |
| `renault_2024` | `bruno_famin` |
| `user_defined` | `noyear-custom-myteam` |
| `f1_custom_team` | `noyear-custom-myteam` |
| `konnersport_2025` | `devon_butler` |
| `konnersport_2024` | `casper_akkerman` |
| `zenith_2025` | - |
| `ferrari_2025` | `fred_vasseur` |
| `mercedes_2025` | `toto_wolff` |
| `williams_2025` | `james_vowles` |
| `redbull_2025` | `christian_horner` |
| `forceindia_2025` | `andy_cowell` |
| `tororosso_2025` | `laurent_mekies` |
| `sauber_2025` | `male_187` |
| `mclaren_2025` | `andrea_stella` |
| `haas_2025` | `ayao_komatsu` |
| `renault_2025` | `male_204` |
| `konnersport_2026` | `devon_butler` |
| `ferrari_2026` | `fred_vasseur` |
| `mercedes_2026` | `toto_wolff` |
| `williams_2026` | `james_vowles` |
| `redbull_2026` | `laurent_mekies` |
| `forceindia_2026` | `adrian_newey` |
| `tororosso_2026` | `alan_permane` |
| `sauber_2026` | `mattia_binotto` |
| `mclaren_2026` | `andrea_stella` |
| `haas_2026` | `ayao_komatsu` |
| `renault_2026` | `steve_nielsen` |
| `cadillac_2026` | `male_187` |

The game has a model for these people: `adrian_newey`, `alan_permane`, `alessandroalluni_bravi`, `andrea_stella`, `andreas_seidl`, `andreo_konner`, `andy_cowell`, `ayao_komatsu`, `bruno_famin`, `casper_akkerman`, `christian_horner`, `devon_butler`, `franz_tost`, `fred_vasseur`, `graeme_lowdon`, `guenther_steiner`, `james_vowles`, `laurent_mekies`, `male_173`, `male_187`, `male_204`, `mattia_binotto`, `mike_krack`, `noyear-custom-myteam`, `otmar_szafnauer`, `steve_nielsen`, `toto_wolff`, `zenith_principal`.

Every other person needs a model of their own. Not every scene has to show the boss of the row, that hasn't been looked at.

## Scenes picked at random

`animation.random_asset_group_logic.randomAssetGroupLogic` lists the versions of a scene. The game picks one of them:

| Row | `selections` |
|---|---|
| `trophy` | `trophy_01`, `trophy_02`, `trophy_03`, `trophy_04`, `trophy_05` |
| `podium_runon` | `runon_seq01`, `runon_seq02`, `runon_seq03`, `runon_seq04`, `runon_seq05` |
| `trophy_crowd_Seq` | `trophy_crowd_seq01`, `trophy_crowd_seq02` |
| `champagne_Seq` | `champagne_seq01`, `champagne_seq02` |
| `flyover_Seq` | `flyover_seq01`, `flyover_seq02` |

A selection is a row of `animation.random_asset_group_selections.randomAssetGroupSelection`. `animation.track_specific_asset_groups.trackSpecificAssetGroups` can give a track a scene of its own. The stock game does that for Monaco only.

## What a scene loads

`animation.scripts.script` has 114 scenes, such as the grid, the garage and the podium. A switch says whether a scene needs a person:

| Field | Scenes with `True` |
|---|---|
| `load_driver_body` | 15 |
| `load_driver_head` | 58 |
| `load_driver_head_model` | 13 |
| `load_lead_engineer` | 4 |
| `load_manager` | 24 |
| `load_team_owner_head` | 4 |
| `load_teammate_body` | 12 |
| `load_teammate_head` | 14 |
| `load_teammate_head_model` | 12 |

`asset_groups` names the packages of a scene, by rows of `animation.asset_groups.assetGroup`.

## Differences between car classes

`animation.vehicle_package_data.vehiclePackageData` has switches for a class of cars that differs from the F1 car:

| Field | `F2` | `Classic` |
|---|---|---|
| `able_to_hide_incar_bodies` | `True` | `False` |
| `adjust_leg_animations` | `False` | `True` |
| `allow_finish_line_animation` | `True` | `False` |
| `extra_wheel_based_adjustments` | `False` | `True` |
| `has_boots` | `False` | `False` |
| `has_wet_weather_suits` | `False` | `True` |
| `hide_crew02` | `False` | `True` |
| `inhibit_camera_when_pushed_into_garage` | `False` | `True` |
| `show_front_jack` | `False` | `True` |
| `trophy_overrides` | `trophy_f2_a,trophy_f2_b,trophy_f2_c` | `trophy_classic_a` |
| `use_front_wing_adjustment` | `True` | `False` |
| `uses_dual_garage_monitors` | `True` | `False` |
| `uses_f2_livery` | `True` | `False` |
| `uses_hans_device` | `True` | `False` |
| `uses_tyre_warmers` | `False` | `True` |
| `vehicle_packages` | `f2_2024,f2_2025,f2_2023` | `f1_classic` |

The F1 cars have no row here. For a car of your own with an open cockpit, add a row with your package in `vehicle_packages` and `able_to_hide_incar_bodies` set to `False`. Without it, AI drivers were only a helmet and gloves, and with it they had a body (seen in game). [AI drivers without a body](/reference/mods/car-model-faults#ai-drivers-without-a-body) has the operation.

## Example

Another team boss for one team:

```json
{
  "ops": [
    { "op": "set", "select": "animation.team_data.teamData[_metadata_=cadillac_2026]",
      "field": "team_boss", "value": "andrea_stella" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Drivers](/std/systems/drivers) for the driver in the car.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
