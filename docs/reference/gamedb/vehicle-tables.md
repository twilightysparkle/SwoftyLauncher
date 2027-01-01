# Vehicle and engine tables

These tables hold the cars of the game: which files a car uses, which class and engine it has, and where its rev lights come on. Look here when you build a car of your own and want to know what the stock cars have in a field. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
Cars and packages that an addon adds do work: Classic Seasons has them. But what the single fields do has not been tested in game yet, apart from the [rev lights](/std/systems/car-physics#rev-lights). A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

To add a car, start with [Cars](/std/systems/cars): a `cars::Vehicle` record copies a whole stock row for you. How the car drives isn't in these tables but in its [handling file](/std/systems/car-physics).

## How it fits together

1. A **seat** in a [line-up](/reference/gamedb/entrant-tables#a-seat) names a car, a row of `entrants.vehicles.vehicle`.
2. The car names its **package** in `vehicle_package`, and its **engine** in `engine`.
3. The package holds the paths. In them, `[FILENAME]` stands for the `asset_filename` of the car.

`entrants.vehicles.vehicle` has 413 rows. This page covers the cars of the seasons, the careers, the story and the classic mode. Cars and packages of other modes are left out.

## Fields of a car

| Field | What it says |
|---|---|
| `vehicle_package` | The package, a row of `entrants.vehicles.vehicle_packages.vehicle_package` |
| `asset_filename` | The folder of the car. It goes into the paths of the package |
| `engine` | A row of `entrants.engines.Engine`: rev lights and the name of the supplier |
| `display_name`, `display_description`, `chassis_name`, `engine_name_override` | Texts for the menus. The last one probably replaces the supplier of the engine |
| `performance_class` | The class of the car in Grand Prix. 0 is the current F1 |
| `performance_tier` | Place in the pecking order: 0 front, 1 middle, 2 back, going by the cars that have it |
| `tyre_wear_scale` | Factor for the tyre wear of the car |
| `equal_performance_vehicle` | The car that stands in with equal performance |
| `drs_capable` | Whether the car has DRS |
| `hud_dial` | The dial on the screen: `modern`, `26` or `f2` |
| `steering_animation_name` | The movement of the hands on the wheel |
| `pitstop_tyre_set` | The tyres at a pit stop |
| `garage_offset_X`, `garage_offset_Y` | Moves the car in the garage, probably in metres |
| `safety_car_type`, `can_use_hero_shots` | The first is on for the two safety cars only, the second is off for them only |

These fields are the same in every row, so nothing shows what they do: `dial_min`, `dial_max`, `lcd_digit_name`, `lcd_template_name`, `vehicle_lock`. `available` is `False` in every row too, because the game sets it when it starts. `animation_set` is set for `f2_car_25` and `f2_car_26` only. `ai_vehicle_config` in the same row holds how the AI drives the car. It has [its own page](/reference/gamedb/ai-behaviour-tables).

## What each kind of car has

"One each" means that every car has a value of its own. F1 2025 and 2026 are the 10 and 11 team cars, My Team the 9 `myteam_…` cars with 2025 or 2026 in their name:

| Field | F1 2025 | F1 2026 | My Team | F2 | Classic | Safety car |
|---|---|---|---|---|---|---|
| `performance_class` | 0 | 0 | 0 | 0 | 1 | 0 |
| `performance_tier` | 0, 1, 2 | 0, 1, 2 | 1 | 0 | 0 | 0 |
| `tyre_wear_scale` | 0.95 to 1.04 | 0.94 to 1.02 | 1 | 1 | 1.3 | 1 |
| `engine` | by maker | by maker | one each | `Cosworth` | `classic_car` | `Mercedes` |
| `drs_capable` | `True` | `True` | `True` | `True` | `False` | `False` |
| `hud_dial` | `modern` | `26` | `modern`, `26` | `f2` | `modern` | `modern` |
| `pitstop_tyre_set` | `F1` | `F1` | `F1` | `F2` | `cls2` | `F1` |
| `steering_animation_name` | one each | one each | `fom` | `common`, `common24` | `c_classic_car` | - |
| `equal_performance_vehicle` | `fom_car_2025` | `fom_car_2026` | `fom_car_2025`, `fom_car_2026` | one each | - | - |
| `asset_filename` | one each | one each | by maker | `f2_car` | `c_classic_car` | `safety_car`, `safety_car_2` |

- `performance_class` is 0 for F2 and the safety cars too. It is 1 for the classic car, and other numbers occur only in the cars left out here.
- `drs_capable` is on for the 2026 cars as well. Their active aero comes from the package, with `is_26_aero_regulations`.
- `garage_offset_X` runs from -0.162 to 0.115 and `garage_offset_Y` from -0.033 to 0.162. A copy of a stock car keeps the numbers of that car, so look at yours in the garage.

## Team cars

The label is the folder with the year, such as `ferrari_2025`. Some folders have the name of an older team, and `display_name` says which team it is now:

| `asset_filename` | `display_name`, 2026 | `engine`, 2025 | Tier | Wear | `engine`, 2026 | Tier | Wear |
|---|---|---|---|---|---|---|---|
| `gm_cadillac` | `lng_team_gm_cadillac_title` | - | - | - | `Ferrari_2026` | 2 | 0.945 |
| `redbull` | `lng_team_rbr_title` | `Honda` | 0 | 1.03 | `RedBull_Ford_2026` | 0 | 1.01 |
| `ferrari` | `lng_team_fer_title` | `Ferrari` | 0 | 1.02 | `Ferrari_2026` | 0 | 0.98 |
| `mclaren` | `lng_team_mcl_title_26` | `Mercedes` | 0 | 1.04 | `Mercedes_2026` | 0 | 0.985 |
| `mercedes` | `lng_team_mer_title` | `Mercedes` | 0 | 1.01 | `Mercedes_2026` | 0 | 1.02 |
| `williams` | `lng_team_wil_title_26` | `Mercedes` | 1 | 0.97 | `Mercedes_2026` | 2 | 0.955 |
| `haas` | `lng_team_haas_title_26` | `Ferrari` | 2 | 0.96 | `Ferrari_2026` | 1 | 0.95 |
| `sauber` | `lng_team_audi_title` | `Ferrari` | 2 | 0.95 | `Audi_2026` | 1 | 0.99 |
| `lotus` | `lng_team_alp_title` | `Renault` | 2 | 1 | `Mercedes_2026` | 1 | 0.96 |
| `force_india` | `lng_team_ast_title` | `BWT Mercedes` | 1 | 0.98 | `Honda_2026` | 2 | 0.94 |
| `toro_rosso` | `lng_team_tor_title` | `Honda` | 1 | 0.99 | `RedBull_Ford_2026` | 1 | 0.965 |

"Tier" is `performance_tier` and "Wear" is `tyre_wear_scale`. In 2025 the four cars of tier 0 are above 1 and all others at 1 or below. It hasn't been checked whether a higher number means more wear, so try it before you copy one.

## Cars for equal performance

`equal_performance_vehicle` names the car that stands in for a car. An F2 car names itself. The packages `f1_2024_equal_performance`, `f1_2025_equal_performance` and `f1_2026_equal_performance` also have a copy of each team car, such as `ferrari_2025_equal_performance`. In all of them `tyre_wear_scale` is 1. The rest of the row is mostly that of the normal car, but the 2026 copies have ten other values in `entrants.vehicles.vehicle.ai_vehicle_config.ers_use`. What the option does to the handling is in [Equal performance](/std/systems/car-physics#equal-performance).

One seat in the line-ups for equal performance doesn't fit: in `f1_2025_equal_performance`, `aston_martin_driver_01` drives `force_india_2025_story`, while the second driver has `force_india_2025_equal_performance`. Its `equal_performance_vehicle` is `fom_car`, while the other cars there name `fom_car_2025_equal_performance`. Whether a player notices any of it isn't known. The game folder has no files for the three equal performance packages, but the content sets `2025` and `2026` name `f1_2025_equal_performance` as the replacement for `f1_2025`, in `content_sets.content_set.equal_performance_vehicle_package_override`.

## Packages

A package is a set of cars that share their folders, crew and rules. `entrants.vehicles.vehicle_packages.vehicle_package` in `f1_2025`:

| Field | `f1_2025` | What it says |
|---|---|---|
| `resource_path` | `f1_2025_vehicle_package/teams/[FILENAME]/wep/[FILENAME]` | The files of the car. `[FILENAME]` is the `asset_filename` of the car |
| `ai_package_folder` | `f1_2025_vehicle_package` | The folder of the AI data per track |
| `tyre_compounds_asset_group` | `f1_2025_vehicle_package/tyrecompounds/tyrecompounds` | The tyres |
| `blob_shadow_decal` | `eaid://f1_2025_vehicle_package/shared/ao/materials/blobshadowdecal.material` | The shadow under the car |
| `garage_asset_group` | `[ANIMATION_PACKAGE]/scenes/garagecrew/2025/garagecrew` | The crew in the garage. `crew_livery_asset_group` next to it has its clothes |
| `pit_stop_asset_group` | `[ANIMATION_PACKAGE]/scenes/pitstops/f1/pitstop_25` | The scene of the pit stop |
| `pit_wall_asset_group` | `[ANIMATION_PACKAGE]/scenes/pitwall/f1/pitwall_25` | The pit wall |
| `driver_animation_set` | `f1_2025` | A row of `entrants.animation.driver_animation_sets.driver_animation_set` |

The other packages mostly have their own folder in the same places. The classic car has the crew and the pit stop of 1980, and no value in `pit_wall_asset_group` and `driver_animation_set`. The safety car package has no value in `garage_asset_group`, `pit_stop_asset_group`, `pit_wall_asset_group`, `driver_animation_set`.

| Package | Cars | `has_cockpit_halo` | `is_26_aero_regulations` | `is_equal_performance_vehicle_package` | `is_story_vehicle_package` |
|---|---|---|---|---|---|
| `f1_classic` | 1 | no | no | no | no |
| `f1_safety_car` | 2 | no | no | no | no |
| `f1_2024` | 16 | yes | no | no | no |
| `f2_2023`, `f2_2024`, `f2_2025`, `f2_2026` | 1 each | yes | no | no | no |
| `f1_2024_story`, `f1_2025_story` | 12, 11 | yes | no | no | yes |
| `f1_2025` | 21 | yes | no | no | no |
| `f1_2024_equal_performance`, `f1_2025_equal_performance`, `f1_2026_equal_performance` | 11, 11, 12 | yes | `f1_2026_equal_performance` only | yes | no |
| `f1_2026` | 17 | yes | yes | no | no |

- "Cars" counts the cars of this page that name the package. 11 more, such as `haas_story_2023`, name no package at all, and no line-up uses them. No car names `f1_2024_beta` or `f1_2023`.
- The equal performance packages mix years: that of 2025 has the pit wall of 2023, and that of 2026 the garage crew and the pit wall of 2025.
- The car setups of a package are in [another table](/reference/gamedb/setup-tables#setups-per-car-package), and a package of your own [needs a row there](/reference/ops/database#car-setups-of-a-vehicle-package). `ai_vehicle_package_config` holds how the ratings of a driver change his driving in these cars. Its fields are in the [Key schema](/reference/gamedb/schema), and [Driver and AI tables](/reference/gamedb/driver-ai-tables) has the ratings.

## F2 teams and drivers

All F2 teams of a season share one car, such as `f2_car_26`. `entrants.vehicles.vehicle_specialisations.vehicle_specialisation_group` has one row per season, `f2_2023` to `f2_2026`, each with 44 `vehicle_specialisation` rows: one per driver, and one without a driver for each seat. `file_name` in it is the folder of the team. It probably takes the place of `[SPECIALISATION]` in `resource_path_specialisation`, a path that only the F2 packages have. Two rows of 2026:

| Field | `invicta_26 - driver_01` | `invicta_26_generic` | What it says |
|---|---|---|---|
| `team` | `invicta_26` | `invicta_26` | The team |
| `team_position` | 0 | 0 | The seat in the team, 0 or 1 |
| `driver` | `rafael_camara` | - | The driver, empty in a `generic` row |
| `file_name` | `virtuosiracing` | `virtuosiracing` | The folder of the team |
| `decal_nodes` | `driver_a_decal`, `driver_name_a_decal` | `driver_a_decal` | The stickers this row shows |

The row without a driver is probably for a driver who has no row, and shows no name. All four seasons use the same 11 folders. In 2026 three don't have the name of the team: `invicta_26` uses `virtuosiracing`, `rodinmotorsport_26` uses `carlin`, `aixracing_26` uses `charouz`.

## Engines

`entrants.engines.Engine` has 26 rows. A row has no field for the power, only the lights, the name of the `supplier` and its `nationality`. All numbers are revs per minute:

| Row | `revLightsStart` | `revLightsRedStart` | `revLightsPurpleStart` | `revLightWarning` | `revLightsEnd` |
|---|---|---|---|---|---|
| `Renault`, `Ferrari`, `Mercedes`, `Honda`, `GM`, `BWT Mercedes`, `Honda_2026`, `Mercedes_2026`, `Ferrari_2026`, `Audi_2026`, `RedBull_Ford_2026` | 9800 | 10500 | 11400 | 12000 | 12200 |
| `Cosworth` | 6800 | 8000 | 8400 | 8700 | 8650 |
| `classic_car` | 16600 | 17000 | 17400 | 17400 | 17800 |
| `Mercedes_F1_V8_2009-2013`, `Ferrari_F1_V8_2009-2013`, `Renault_F1_V8_2009-2013`, `Cosworth_F1_V8_2009-2013` | 13000 | 16000 | 17000 | 17800 | 18000 |
| `sup_…`, 9 rows | 5500 to 7000 | 6000 to 7500 | 6500 to 8000 | 6500 to 8000 | 7000 to 8500 |

- The cars on this page use none of the `sup_…` rows, `GM` or the four V8 rows of 2009 to 2013. The V8 rows suit a car of that time. `revDialEnd` and `revDialAnimEnd` are 0 except in the `sup_…` rows. `revDialStart` is 0 and `revFlashSpeed` 0.1 in every row.
- Go by `supplier`, not by the label: the F2 cars use `Cosworth`, and its `supplier` is `lng_engine_mecachrome`. `nationality` is odd in two rows, with `france` for `Audi_2026` and `japan` for `RedBull_Ford_2026`.
- With equal performance the lights come from [another row](/std/systems/car-physics#rev-lights). Power and the rev limit are in [Power units](/std/systems/power-units#where-an-engine-value-sits), and the sound in [Sounds](/std/systems/sounds).

## Garage of a team per season

`entrants.entrant_specialisation.specialisation_sets.specialisation_set` holds the art in the garage, per season, team and driver. `f1_2023` to `f1_2026` have 11 or 12 teams each. `f1_2024_beta` and `classics_2019`, the row of the classic mode, have none.

Almost every driver has a `material`. It ends in `garage_livery_current.emb?context=2025-ferrari`, for example, for both Ferrari drivers of 2025. The year and the team at the end probably pick the art. For art of your own see [Garage art](/std/systems/garage).

## Example

An engine row with the lights of a V10, for a car `my_car` that your addon has added with `add-row`:

```json
{
  "ops": [
    { "op": "add-row", "table": "entrants.engines",
      "from": "entrants.engines.Engine[_metadata_=Ferrari]",
      "set": { "_metadata_": "my_v10", "revLightsStart": "15000", "revLightsRedStart": "17000",
               "revLightsPurpleStart": "18000", "revLightWarning": "18600", "revLightsEnd": "19000" } },
    { "op": "set", "select": "entrants.vehicles.vehicle[_metadata_=my_car]",
      "field": "engine", "value": "my_v10" }
  ]
}
```

`my_car` stands for the label of your own row, and the operation that adds it has to come first. A `cars::Vehicle` record isn't a row yet when the build runs, so this can't find it. Such a car has an [`engine` field of its own](/std/systems/car-physics#vehicles). The rev numbers are only an example. Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Cars](/std/systems/cars) for a car in code, and [Car physics](/std/systems/car-physics) for the handling.
- [What a copy does not bring along](/reference/ops/database#what-a-copy-does-not-bring-along) for the other tables a new car or package needs.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
