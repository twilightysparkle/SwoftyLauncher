# Driver gear and garage tables

These tables hold what a driver in a line-up wears, which body and animations go with it and which garage the team stands in. You need them when you give drivers of your own season their own helmet and suit. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
What these values do has not been tested in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

A driver in code has a [look record](/std/systems/drivers), and [Helmets, suits and gloves](/std/systems/wearables) adds the items themselves. This page is about the rows behind them. A player's own clothes are not on this page.

## Looks

A look is a row of `entrants.driver_customisations.folder.preloaded_driver_customisation_properties`. One row of each kind:

| Field | `2026-mclaren_lando_norris` | `classic-senna01` | `arron_barnes` | What it says |
|---|---|---|---|---|
| `helmet` | `2026-mclaren_lando_norris` | `classic-senna01_ayrton_senna` | `unassigned_livery18` | A row of `customisation.custom_avatar.helmets.Helmet` |
| `suit` | `2026-mclaren_lando_norris` | - | `titlesponsor_livery15` | A row of `customisation.custom_avatar.suits.Suit` |
| `gloves` | `2026-mclaren_lando_norris` | - | `titlesponsor_livery15` | A row of `customisation.custom_avatar.gloves.Gloves` |
| `pose` | - | - | `Pose03` | The pose in the menu, a row of `customisation.custom_avatar.poses.Pose` |
| `podium_emote` | - | - | `Emote01` | The gesture on the podium, a row of `customisation.custom_avatar.podium_emotes.PodiumEmote` |
| `badge` | - | - | `Basic Badge` | The badge |
| `car_livery` | - | - | `livery_titlesponsor_livery15` | A general car design |
| `linked_driver_stat_id` | `lando_norris` | `ayrton_senna` | - | The driver it belongs to. It holds the label of that driver, not a number |

There are two folders:

- `official_driver_customisations`, 211 rows. 187 of them are for one driver in one team and season, some for a special livery, and all of those use their own label for helmet, suit and gloves. The other 24 start with `classic-`, are for drivers such as Ayrton Senna or Jamie Chadwick, and have a helmet only. The suit then probably comes from the team.
- `ai_driver_customisations`, 28 rows, nearly all for drivers who seem to be made up. They wear general designs and are the only ones with a `pose` and a `podium_emote`. `official_driver_customisation_for_driver_pool` is the look of both seats in `f1_custom_team`, for example.

`victory_vo`, by its name a voice line after a win, is empty in every row. The official looks have no `pose` either, so a look works without one.

A driver has a look per team and season, not one for good. Liam Lawson has `2025-redbull_liam_lawson`, `2025-tororosso_liam_lawson`, `2026-tororosso_liam_lawson`, for example.

## How a seat gets its look

`entrants.entrant_lists.entrant_list.entrant.driver_customisation` names the look. If it is empty, the look comes from the row of `entrants.entrant_lists.entrants.entrant` that `entrant_reference` names. The driver is the same in all three seats here:

| Line-up | Seat | `driver_customisation` of the seat | `entrant_reference` | Look of that row | Look in the end |
|---|---|---|---|---|---|
| `f1_2025` | `mclaren_driver_02` | - | `lando_norris` | `2025-mclaren_lando_norris` | `2025-mclaren_lando_norris` |
| `f1_2026` | `mclaren_driver_01` | - | `f1_2026-lando_norris` | `2026-mclaren_lando_norris` | `2026-mclaren_lando_norris` |
| `f1_2024_story` | `mclaren_driver_02` | `2024-mclaren_lando_norris` | `lando_norris` | `2025-mclaren_lando_norris` | `2024-mclaren_lando_norris` |

- The rows of 2026 have a label of their own, `f1_2026-…`, because the plain label mostly has the look of 2025, for 19 of 22 drivers. If you copy a seat, check which of the two it names.
- In the story of 2024 the seat names the look itself, and that is probably the one that counts.
- With both empty there is no look, and [the session hangs](/std/systems/drivers#readiness-and-limits). In the stock game only the single seat of `classic` is like that.

## Looks that don't fit

The line-up `f1_2025_equal_performance` still has 18 looks of 2024 in its 20 seats. Nine drivers even have the look of another driver:

| Driver | Look in the seat |
|---|---|
| `lewis_hamilton` | `2024-ferrari_carlos_sainz-jr` |
| `andrea-kimi_antonelli` | `2024-mercedes_lewis_hamilton` |
| `jack_doohan` | `2024-renault_esteban_ocon` |
| `oliver_bearman` | `2024-haas_kevin_magnussen` |
| `esteban_ocon` | `2024-haas_nico_hulkenberg` |
| `isack_hadjar` | `2024-tororosso_daniel_ricciardo` |
| `carlos_sainz-jr` | `2024-williams_logan_sargeant` |
| `nico_hulkenberg` | `2024-sauber_valtteri_bottas` |
| `gabriel_bortoleto` | `2024-sauber_guanyu_zhou` |

The rows that their `entrant_reference` names all have the right look of 2025, but those 18 seats name one themselves. In `f1_2026_equal_performance` 19 of 22 seats have a look of 2025. Whether a player sees any of this isn't known. Don't take these two as the pattern for a line-up of your own.

## Kit of a team

`entrants.team_customisation.team_customisation_for_year.team_customisation` has the kit per year and team:

| Field | `2026-mclaren` | What it says |
|---|---|---|
| `linked_team` | `mclaren_26` | The team |
| `suit` | `2026-mclaren` | The suit of the team, probably for a driver without one of their own |
| `gloves` | `2026-mclaren` | The same for the gloves |
| `official_driver_customisations` | `2026-mclaren_lando_norris`, `2026-mclaren_oscar_piastri` | The looks that belong to this kit |

- Each of the 187 team looks is in exactly one kit. A look of your own that is in no kit is a [suspected cause of a crash](/reference/crash-causes#drivers) in the driver list of a new career, so add it to the kit of its team.
- Each of the 4 years has a row with `isDefaultForYear`, such as `2026-default_team_customisation`. It has no team and the general suit `unassigned_livery18`.
- 12 more kits have no `linked_team`. They belong to [special liveries](/reference/ops/database#team-kit-of-a-special-livery).

## Garage order

`entrants.entrant_lists.entrant_list.fixed_garage_assignments` names a row of `entrants.standings.standings`, by its name the order of the garages. Eight line-ups have one:

| Line-up | `fixed_garage_assignments` | `previous_season_team_standings` |
|---|---|---|
| `f2_2023` | `f2_teams_2023` | `f2_teams_2023` |
| `f1_custom_team` | `f1_teams_2023` | `f1_teams_2024` |
| `f2_2026` | `f2_teams_2026` | `f2_teams_2026` |
| `f2_2025` | `f2_teams_2025` | `f2_teams_2025` |
| `f2_2024` | `f2_teams_2024` | `f2_teams_2024` |
| `f1_custom_team_2024_equal_performance` | `f1_teams_2023` | `f1_teams_2023` |
| `f1_custom_team_2025_equal_performance` | `f1_teams_2024` | `f1_teams_2024` |
| `f1_custom_team_2026` | `f1_teams_2024` | `f1_teams_2025` |

`f1_2025` and `f1_2026` have none, so there the order probably comes from last season. The value of `f1_custom_team_2026` doesn't fit: `f1_teams_2024` lists teams such as `mclaren`, while the teams of `f1_2026` have labels such as `mclaren_26`. None of the 11 teams is in that list. For a line-up of your own, leave the field empty or name a list with your own teams.

`entrants.drivers.driver.garage_slot_preference` is 0 or 1, probably the side of the garage. It isn't the same as `team_position`: the two differ for 13 of 20 drivers in `f1_2025` and 16 of 22 in `f1_2026`. Two drivers of a team have different values in both line-ups, except at `tororosso` in 2025, where both have 0.

The art in the garage goes by driver too. `entrants.entrant_specialisation.specialisation_sets.specialisation_set.specialisation_team_reference.driver_reference` lists the drivers of a team, for the seasons in `seasons` of the set. A driver of your own isn't in it until you add a row for them. Its field `driver_customisation` is empty in all 93 rows, so a look is never set there. `devon_butler` and `noah_bell` are listed without any art.

## Body and animations

`entrants.animation.driver_body_types.driver_body_type` has two bodies:

| Row | Heads that use it | `scale_factor` | `body_model` |
|---|---|---|---|
| `generic_male` | 187 | 1 | `…/driver_body_v2_male` |
| `generic_female` | 21 | 0.9925 | `…/driver_body_v2_female` |

The body goes with the head, in `entrants.animation.driver_heads.driver_head.body_type`, not with the suit. [Don't add a third body](/reference/crash-causes#drivers). Files for a new head are on [Driver heads](/reference/addons/runtime-assets#driver-heads).

`entrants.animation.driver_animation_sets.driver_animation_set` says where the animations are. A car package names its row in `entrants.vehicles.vehicle_packages.vehicle_package.driver_animation_set`, and a team in `entrants.teams.team.animation_set`. The ten rows `f1_2022` to `f1_2026` and `f2_2022` to `f2_2026` are built the same way. Here are the two of 2026 and the rows that differ:

| Row | `scene_prefix` | `year_prefix` | `team_livery_format` | `in_car_asset_group` |
|---|---|---|---|---|
| `custom_drivers` | `custom` | `invalid_year` | `default` | - |
| `f1_myteam` | `f1` | `2024` | `[LIVERY]` | `…/2025/incardriver_f1` |
| `f1_beta` | `f1` | `2023` | `noyear-custom-myteam` | `…/2023/incardriver_f1_beta` |
| `f1_2026` | `f1` | `2026` | `[YEAR]-[LIVERY]` | `…/2026/incardriver_f1` |
| `f1_myteam_2026` | `f1` | `2026` | `[LIVERY]` | `…/2025/incardriver_f1` |
| `f2_2026` | `f2` | `2026` | `[YEAR]-f2-[LIVERY]` | `…/2026/incardriver_f2` |

- `[YEAR]-[LIVERY]` probably gives names like `2026-mclaren`, the form of the kit labels above. A team with a new name probably needs files under that name.
- `f1_myteam_2026` still takes the animations of 2025.
- Only teams name `f1_myteam` and `f1_myteam_2026`, no car package does. Neither of them names `custom_drivers`, `f1_2022`, `f2_2022`, `f1_beta`. `f1_beta` is in `content_sets.content_set.driver_animation_set_override`, in place of `f1_2024`.

`entrants.animation.driver_animation_scene_setups.driver_animation_scene_setup` has the scene for each place where a driver is shown:

| Row | `body_scene_name` | `head_scene_name` |
|---|---|---|
| `fe` | `fe_driver_body` | `fe_driver_head` |
| `incar` | `[PREFIX]_incar_driver_body_[STEERINGANIM]` | `incar_driver_head` |
| `cinematic` | `[PREFIX]_cinematic_driver_body` | `[PREFIX]_cinematic_driver_head` |
| `careerhub` | `[PREFIX]_careerhub_driver_body` | `careerhub_driver_head` |
| `fe_casual` | `fe_driver_body_casual` | `fe_driver_head_casual` |
| `careerhub2` | `[PREFIX]_careerhub_driver_body_[GENDER]` | `careerhub_driver_head` |
| `fe_npfa` | `fe_driver_body` | `fe_npfa_driver_head` |

`incar` is the only one with `requires_vehicle`. `[PREFIX]` is probably the `scene_prefix` from above, and `[STEERINGANIM]` the field `steering_animation_name` of `entrants.vehicles.vehicle`.

`animation.driver_data.driverData` has one field, `introvert`. It is `True` only in `driverData06`. The numbers run from 00 to 23 without 18, and no driver has the `stat_id` 18, so the number is probably the `stat_id` of the driver. That of `kimi_raikkonen` is 6. Drivers with a higher number have no row.

## Example

A line-up of your own in which Lando Norris wears the helmet of 2025 with the suit of 2026:

```json
{
  "ops": [
    { "op": "add-row", "table": "entrants.driver_customisations.folder[_metadata_=official_driver_customisations]",
      "from": "entrants.driver_customisations.folder[_metadata_=official_driver_customisations].preloaded_driver_customisation_properties[_metadata_=2026-mclaren_lando_norris]",
      "set": { "_metadata_": "my_norris_look", "helmet": "2025-mclaren_lando_norris" },
      "stat_id": "fresh" },
    { "op": "add-row", "table": "entrants.entrant_lists",
      "from": "entrants.entrant_lists.entrant_list[_metadata_=f1_2026]",
      "set": { "_metadata_": "my_lineup" } },
    { "op": "set", "select": "entrants.entrant_lists.entrant_list[_metadata_=my_lineup].entrant[_metadata_=mclaren_driver_01]",
      "field": "driver_customisation", "value": "my_norris_look" },
    { "op": "list-append", "select": "entrants.team_customisation.team_customisation_for_year[_metadata_=2026].team_customisation[_metadata_=2026-mclaren]",
      "field": "official_driver_customisations", "value": "my_norris_look" }
  ]
}
```

The first operation copies the look of 2026 and changes the helmet, the second copies the line-up with all its seats. The seat then names the new look, and the last one adds it to the kit of the team. That one only makes the list of a stock row longer. A mode has to use `my_lineup` as well, see [Grid tables](/reference/gamedb/entrant-tables#setup-modes).

The table of the looks sits inside a folder, and there a copy [keeps the `stat_id` of its source](/reference/ops/database#add-row) unless the operation says `"stat_id": "fresh"`. The copied line-up gets an id of its own without it. The ids of both folders together are all different. Put a new look into `official_driver_customisations`, which holds the highest id, 365. In the other folder the next id, 228, would already belong to a look.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Drivers](/std/systems/drivers) and [Helmets, suits and gloves](/std/systems/wearables) for the same in code.
- [Grid tables](/reference/gamedb/entrant-tables) for line-ups and seats.
- [Colour defaults of customisation items](/reference/ops/database#colour-defaults-of-customisation-items) if you copy a helmet or suit row.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
