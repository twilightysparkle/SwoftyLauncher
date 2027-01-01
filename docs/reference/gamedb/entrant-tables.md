# Grid tables

These tables hold the line-ups of the game: which cars and drivers are on a grid, how many, and which line-up belongs to which mode. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

To build a grid of your own, start with [Teams](/std/systems/teams) and [Sessions](/std/systems/sessions). The fields of a driver and a team are in the [key schema](/reference/gamedb/schema).

## How it fits together

1. A **setup mode** of the grid says how many cars there are and which line-ups can be used.
2. A **line-up** is a row of `entrant_list`.
3. An **entrant** in it is one seat, with a driver, a team and a car.

## Setup modes

`entrants.entrant_setup_modes.entrant_setup_mode`. Don't mix it up with `game_setup.game_setup_modes`, which holds the rules of a mode:

| Row | `max_entrants` | `reuse_entrants` | `selectable_entrant_lists` | `stat_id` |
|---|---|---|---|---|
| `f1` | 20 | no | `f1_2025` | 0 |
| `classic` | 20 | yes | `classic` | 1 |
| `f2` | 22 | no | `f2_2026`, `f2_2025`, `f2_2024` | 2 |
| `f1_custom_team` | 22 | no | `f1_custom_team` | 5 |
| `f1_26` | 22 | no | `f1_2026` | 9 |
| `f1_custom_team_2026` | 24 | no | `f1_custom_team_2026` | 12 |

| Field | What it says |
|---|---|
| `max_entrants` | Most cars on the grid |
| `max_teams` | Most teams, `-1` for no limit, as in every stock row |
| `entrant_lists` | All line-ups the mode knows |
| `selectable_entrant_lists` | The line-ups a player can choose |
| `reuse_entrants` | Whether an entrant can be used twice |
| `remove_replaced_entrants` | Whether the driver that the player replaces leaves the grid |
| `selection_order`, `selection_domain` | How the menu asks for the driver, team and car |

The game keeps the `stat_id` of a setup mode in 0 to 31. More on that is in [Stat ids](/reference/ops/database#stat-ids).

## Line-ups

`entrants.entrant_lists.entrant_list`:

| Row | Seats | `season` | `stat_id` |
|---|---|---|---|
| `classic` | 1 | - | 1 |
| `f2_2023` | 22 | `season_2023` | 38 |
| `f1_2024_beta` | 20 | `season_2024` | 16 |
| `f1_2024` | 20 | `season_2024` | 40 |
| `f1_career_2024` | 0 | `season_2024` | 41 |
| `f1_career_2024_driver_pool` | 17 | `season_2023` | 42 |
| `f1_career_2024_reserve_drivers` | 21 | `season_2023` | 43 |
| `career_f2_2023_for_f1_2024` | 22 | `season_2023` | 44 |
| `f1_custom_team` | 2 | `season_2025` | 45 |
| `f1_2024_story_prologue` | 11 | `season_2024` | 55 |
| `f1_2024_story` | 22 | `season_2024` | 46 |
| `f1_2025_story` | 22 | `season_2025` | 47 |
| `f1_career_2025` | 0 | `season_2025` | 48 |
| `f1_2025` | 20 | `season_2025` | 49 |
| `f1_career_2025_driver_pool` | 2 | `season_2025` | 50 |
| `f1_career_2025_reserve_drivers` | 26 | `season_2025` | 51 |
| `f1_2025_with_konnersport` | 2 | `season_2025` | 54 |
| `f2_2026` | 22 | `season_2026` | 104 |
| `f2_2025` | 22 | `season_2025` | 95 |
| `f2_2024` | 22 | `season_2024` | 57 |
| `career_f2_2024_for_f1_2025` | 17 | `season_2025` | 52 |
| `f1_2024_story_zenith_prologue` | 1 | `season_2024` | 65 |
| `f1_2024_story_zenith_a` | 22 | `season_2024` | 58 |
| `f1_2024_story_zenith_b` | 22 | `season_2024` | 94 |
| `f1_2024_equal_performance` | 20 | `season_2024` | 60 |
| `f1_custom_team_2024_equal_performance` | 2 | `season_2024` | 61 |
| `f1_2025_equal_performance` | 20 | `season_2025` | 62 |
| `f1_custom_team_2025_equal_performance` | 2 | `season_2025` | 63 |
| `f1_2025_with_zenith` | 2 | `season_2025` | 64 |
| `f1_beta` | 20 | `season_2025` | 66 |
| `f1_2026` | 22 | `season_2026` | 67 |
| `f1_2026_equal_performance` | 22 | `season_2026` | 69 |
| `f1_2025_driver_pool` | 18 | `season_2025` | 96 |
| `f1_career_2026` | 0 | `season_2026` | 97 |
| `f1_career_2026_driver_pool` | 0 | `season_2026` | 98 |
| `f1_career_2026_reserve_drivers` | 24 | `season_2026` | 99 |
| `career_f2_2025_for_f1_2026` | 21 | `season_2025` | 100 |
| `f1_custom_team_2026` | 2 | `season_2026` | 102 |
| `f1_2026_driver_pool` | 17 | `season_2026` | 103 |

Setup modes and line-ups of other modes are left out here, in both tables.

A row with 0 seats takes them from the line-ups in `entrant_list_references`, as the careers do. `…_driver_pool` and `…_reserve_drivers` are drivers without a seat, apart from the two of `konnersport` in `f1_2025_driver_pool` and the two of `zenith_25` in `f1_career_2025_driver_pool`, who have a car.

| Field | What it says |
|---|---|
| `season` | The season it belongs to |
| `entrant_list_references` | Other line-ups it takes seats from |
| `previous_season_driver_standings`, `previous_season_team_standings` | The order of last season, a row of `entrants.standings` |
| `fixed_garage_assignments` | A row of `entrants.standings` that sets the order of the garages, in some rows |
| `restrict_custom_driver_numbers` | Whether the choice of a car number is limited |

## A seat

| Field | What it says |
|---|---|
| `driver`, `team`, `vehicle` | Rows of `entrants.drivers`, `entrants.teams` and `entrants.vehicles` |
| `car_number` | The number, 255 for none of its own |
| `team_position` | The place in the team: 0 or 1 in most rows, 2 or 3 for the reserve drivers, -1 in others |
| `driver_customisation` | Helmet, suit and gloves |
| `vehicle_customisation` | The livery |
| `entrant_reference` | A row of `entrants.entrant_lists.entrants` that fills the empty fields |

## Nationalities

`entrants.nationality.nationality` has 90 rows, each with a flag:

| Row | `stat_id` | `iso_code` |
|---|---|---|
| `default` | 0 | XX |
| `usa` | 1 | US |
| `algeria` | 88 | DZ |
| `argentina` | 2 | AR |
| `australia` | 3 | AU |
| `austria` | 4 | AT |
| `azerbaijan` | 5 | AZ |
| `bahrain` | 6 | BH |
| `barbados` | 85 | BB |
| `belgium` | 7 | BE |
| `bolivia` | 8 | BO |
| `bosnia` | 89 | BA |
| `brazil` | 9 | BR |
| `britain` | 10 | GB |
| `bulgaria` | 11 | BG |
| `cameroon` | 12 | CM |
| `canada` | 13 | CA |
| `chile` | 14 | CL |
| `china` | 15 | CN |
| `columbia` | 16 | CO |
| `costa_rica` | 17 | CR |
| `croatia` | 18 | HR |
| `cyprus` | 19 | CY |
| `czech_republic` | 20 | CZ |
| `denmark` | 21 | DK |
| `netherlands` | 22 | NL |
| `ecuador` | 23 | EC |
| `england` | 24 | GB |
| `uae` | 25 | AE |
| `estonia` | 26 | EE |
| `finland` | 27 | FI |
| `france` | 28 | FR |
| `germany` | 29 | DE |
| `ghana` | 30 | GH |
| `greece` | 31 | GR |
| `guatemala` | 32 | GT |
| `honduras` | 33 | HN |
| `hong_kong` | 34 | HK |
| `hungary` | 35 | HU |
| `iceland` | 36 | IS |
| `india` | 37 | IN |
| `indonesia` | 38 | ID |
| `ireland` | 39 | IE |
| `israel` | 40 | IL |
| `italy` | 41 | IT |
| `jamaica` | 42 | JM |
| `japan` | 43 | JP |
| `jordan` | 44 | JO |
| `kuwait` | 45 | KW |
| `latvia` | 46 | LV |
| `lebanon` | 47 | LB |
| `lithuania` | 48 | LT |
| `luxembourg` | 49 | LU |
| `malaysia` | 50 | MY |
| `malta` | 51 | MT |
| `mexico` | 52 | MX |
| `monaco` | 53 | MC |
| `new_zealand` | 54 | NZ |
| `nicaragua` | 55 | NI |
| `northern_ireland` | 56 | GB |
| `norway` | 57 | NO |
| `oman` | 58 | OM |
| `pakistan` | 59 | PK |
| `panama` | 60 | PA |
| `paraguay` | 61 | PY |
| `peru` | 62 | PE |
| `phillipines` | 90 | PH |
| `poland` | 63 | PL |
| `portugal` | 64 | PT |
| `qatar` | 65 | QA |
| `romania` | 66 | RO |
| `el_salvador` | 68 | SV |
| `saudi_arabia` | 69 | SA |
| `scotland` | 70 | GB |
| `serbia` | 71 | RS |
| `singapore` | 72 | SG |
| `slovakia` | 73 | SK |
| `slovenia` | 74 | SI |
| `south_korea` | 75 | KR |
| `south_africa` | 76 | ZA |
| `spain` | 77 | ES |
| `sweden` | 78 | SE |
| `switzerland` | 79 | CH |
| `thailand` | 80 | TH |
| `turkey` | 81 | TR |
| `uruguay` | 82 | UY |
| `ukraine` | 83 | UA |
| `venezuela` | 84 | VE |
| `vietnam` | 87 | VN |
| `wales` | 86 | GB |

## Example

A race with 24 cars allowed in the mode of 2026:

```json
{
  "ops": [
    { "op": "set", "select": "entrants.entrant_setup_modes.entrant_setup_mode[_metadata_=f1_26]",
      "field": "max_entrants", "value": "24" }
  ]
}
```

More cars also need seats in the line-up, and a track with enough places. [The grid](/std/systems/index#the-grid) has the limits.

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Drivers](/std/systems/drivers) for a driver of your own.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
