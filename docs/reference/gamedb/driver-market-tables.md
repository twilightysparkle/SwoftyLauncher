# Driver market tables

These tables decide who retires, who is fired, which free drivers a team can sign and which rating a team wants. An addon changes them with [database operations](/reference/ops/database).

Every value below is the stock value of the shipping database. Meanings come from the field names, unless a row says otherwise.

::: warning Not tested in game
None of these values has been changed in game yet. A row counts for the whole game, so it also changes the modes your addon doesn't touch. For your own season add rows of its own, and leave the game's rows as they are.
:::

Almost everything is in `driver_market.driver_market.DataGroup_N`. It has two rows, `2025` and `2026`, one per season a career can start in.

## Retirements

`driver_market.driver_market.DataGroup_N.driver_retirements.DriverRetirementSchedule_N` has six schedules (`statId` 0 to 5). That looks like one of them being picked per career, which has not been checked. Each has eight drivers, and each driver has two dates: `Retirement`, always 14 December, and `Announcement`.

The years of the 2025 start:

| Schedule | Retirements |
|---|---|
| 0 | `fernando_alonso` 2025, `lewis_hamilton` 2026, `nico_hulkenberg` 2027, `carlos_sainz-jr` 2029, `max_verstappen` 2030, `esteban_ocon` 2032, `lance_stroll` 2033, `pierre_gasly` 2034 |
| 1 | `lewis_hamilton` 2025, `fernando_alonso` 2026, `max_verstappen` 2027, `nico_hulkenberg` 2028, `carlos_sainz-jr` 2030, `alex_albon` 2032, `esteban_ocon` 2033, `george_russell` 2034 |
| 2 | `max_verstappen` 2025, `fernando_alonso` 2027, `nico_hulkenberg` 2027, `lewis_hamilton` 2028, `lance_stroll` 2029, `carlos_sainz-jr` 2030, `lando_norris` 2031, `charles_leclerc` 2032 |
| 3 | `fernando_alonso` 2025, `lewis_hamilton` 2026, `nico_hulkenberg` 2027, `carlos_sainz-jr` 2029, `charles_leclerc` 2030, `esteban_ocon` 2032, `lance_stroll` 2033, `oscar_piastri` 2034 |
| 4 | `lewis_hamilton` 2025, `fernando_alonso` 2026, `max_verstappen` 2027, `nico_hulkenberg` 2028, `carlos_sainz-jr` 2030, `yuki_tsunoda` 2032, `oscar_piastri` 2033, `george_russell` 2034 |
| 5 | `yuki_tsunoda` 2025, `fernando_alonso` 2027, `nico_hulkenberg` 2027, `lewis_hamilton` 2028, `pierre_gasly` 2029, `carlos_sainz-jr` 2030, `jack_doohan` 2031, `oliver_bearman` 2032 |

::: tip Two dates in the wrong order
In schedules 0 and 3 of the 2025 start, `nico_hulkenberg` retires on 14 December 2027 but is announced on 22 October 2028. In every other row the announcement comes first. What the game does with it has not been checked.
:::

## Firings

`driver_market.driver_market.DataGroup_N.driver_firings.DriverFiredSchedule_N` has four schedules. A row names a `driver` and a `season_index`. The rows are labelled `Season_1_…` for index 0, so 0 is the first season.

The 2025 start:

| Schedule | Fired, with `season_index` |
|---|---|
| 0 | `lance_stroll` 0, `jack_doohan` 0, `esteban_ocon` 1, `yuki_tsunoda` 1, `max_verstappen` 2, `george_russell` 3, `charles_leclerc` 4, `oliver_bearman` 5, `oscar_piastri` 7, `alex_albon` 8 |
| 1 | `lance_stroll` 0, `lewis_hamilton` 0, `fernando_alonso` 1, `esteban_ocon` 1, `nico_hulkenberg` 2, `pierre_gasly` 2, `andrea-kimi_antonelli` 3, `carlos_sainz-jr` 4, `gabriel_bortoleto` 6, `max_verstappen` 7, `lando_norris` 8 |
| 2 | `max_verstappen` 0, `liam_lawson` 0, `yuki_tsunoda` 1, `isack_hadjar` 2, `lance_stroll` 2, `nico_hulkenberg` 4, `jack_doohan` 4, `alex_albon` 5, `esteban_ocon` 6, `oliver_bearman` 8 |
| 3 | `max_verstappen` 0, `isack_hadjar` 0, `lance_stroll` 1, `gabriel_bortoleto` 2, `esteban_ocon` 2, `alex_albon` 4, `liam_lawson` 4, `george_russell` 5, `charles_leclerc` 6, `oscar_piastri` 8 |

## Free drivers at the start of My Team

`driver_market.driver_market.DataGroup_N.drivers_available_from_team_setup.DriverAvailableFromTeamSetupGroup_N` has three groups with five or six drivers each:

| Group | 2025 | 2026 |
|---|---|---|
| `group_0` | `paul_aron`, `kush_maini`, `zak_osullivan`, `juan-manuel_correa`, `rafael_villagomez` | `leonardo_fornaroli`, `john_bennett`, `kush_maini`, `oliver_goethe`, `luke_browning`, `rafael_villagomez` |
| `group_1` | `jak_crawford`, `richard_verschoor`, `dennis_hauger`, `enzo_fittipaldi`, `amaury_cordeel`, `roman_stanek` | `jak_crawford`, `richard_verschoor`, `dino_beganovic`, `cian_shields`, `amaury_cordeel`, `roman_stanek` |
| `group_2` | `zane_maloney`, `victor_martins`, `joshua_duerksen`, `pepe_marti`, `ritomo_miyata`, `taylor_barnard` | `gabriele_mini`, `victor_martins`, `joshua_duerksen`, `pepe_marti`, `ritomo_miyata`, `alexander_dunne` |

## The rating a team wants

`driver_market.driver_market.DataGroup_N.team_driver_rating_range_requirements.TeamDriverRatingRangeRequirement_N` gives each team a `rating_range`:

| Team | 2025 | 2026 |
|---|---|---|
| `mclaren` | 99 | 99 |
| `ferrari` | 98 | 98 |
| `redbull` | 97 | 97 |
| `mercedes` | 92 | 92 |
| `forceindia` | 90 | 90 |
| `renault` | 86 | 86 |
| `tororosso` | 85 | 85 |
| `haas` | 84 | 84 |
| `williams` | 83 | 83 |
| `sauber` | 82 | 82 |
| `konnersport` | 87 | |
| `gm_cadillac_26` | | 87 |
| `zenith_25` | 87 | 82 |

The rows of 2026 name the 2026 teams, such as `mclaren_26`. Only `zenith_25` keeps its name.

`driver_contracts.NCS.rating_ranges.RatingRange_N` has 15 rows that turn such a number into a span. `minus_range_value` and `plus_range_value` look like the points below and above it:

| Rating | Minus | Plus | `recommended_rating` |
|---|---|---|---|
| 0 to 70 | 3 | 10 | 4 |
| 71 to 75 | 3 | 9 | 4 |
| 76 to 81 | 3 | 8 | 4 |
| 82 to 83 | 3 | 8 | 3 |
| 84 | 3 | 8 | 3 |
| 85 to 86 | 3 | 7 | 2 |
| 87 to 88 | 3 | 6 | 2 |
| 89 to 90 | 4 | 5 | 2 |
| 91 to 92 | 4 | 4 | 2 |
| 93 | 4 | 3 | 1 |
| 94 to 96 | 4 | 3 | 1 |
| 97 | 4 | 2 | 0 |
| 98 | 5 | 1 | -1 |
| 99 | 5 | 0 | -2 |
| 100 | 5 | 0 | -3 |

## Small tables

| Table | Stock value |
|---|---|
| `driver_market.driver_market.DataGroup_N.driver_minimum_influence_requirements.DriverMinimumInfluenceRequirement_N`, `influence_value` | 50 for `lewis_hamilton`, 0 for the row `default` |
| `driver_market.driver_perk_salary_bonus.PerkSalaryBonus_0`, `perk_level_bonus` | 0, 25,000, 250,000, 500,000, 500,000 |
| `driver_market.driver_icon_caps.DriverIconCap_N`, `cap_chance` | nine chances per row. `off`: all 0. `sometimes`: 0.25, 0.5, 0.25 for the third to fifth. `often`: the same for the sixth to eighth |

The last one belongs to the driver icons. The list position is probably the number of icons, counted from 0. That is a guess from the values.

## Secret meetings

`driver_contracts.NCS.secret_meetings.meetings.SecretMeeting_N` is a small tree of nine meetings. A meeting has a `tier`, a point in the season and the next meeting after a yes and after a no:

| Meeting | Tier | `event_percent_through_race_weekends` | After a yes | After a no |
|---|---|---|---|---|
| `secret_meeting_1_1` | `Tier1` | 10 | `secret_meeting_1_2` | `secret_meeting_2_1` |
| `secret_meeting_1_2` | `Tier2` | 30 | `secret_meeting_1_3` | `secret_meeting_3_1` |
| `secret_meeting_1_3` | `Tier3` | 60 | end | end |
| `secret_meeting_2_1` | `Tier1` | 20 | `secret_meeting_2_2` | `secret_meeting_3_1` |
| `secret_meeting_2_2` | `Tier2` | 40 | `secret_meeting_2_3` | `secret_meeting_3_1` |
| `secret_meeting_2_3` | `Tier3` | 70 | end | end |
| `secret_meeting_3_1` | `Tier1` | 50 | `secret_meeting_3_2` | end |
| `secret_meeting_3_2` | `Tier2` | 60 | `secret_meeting_3_3` | end |
| `secret_meeting_3_3` | `Tier3` | 80 | end | end |

## Example

For a career that starts in 2025: a later retirement for Alonso in schedule 0, and a lower rating for a Williams seat:

```json
{
  "ops": [
    { "op": "set", "select": "driver_market.driver_market.DataGroup[_metadata_=2025].driver_retirements.DriverRetirementSchedule[_metadata_=DriverRetirementSchedule_0].DriverRetirement[_metadata_=Alonso].date_time[_metadata_=Retirement]",
      "field": "year", "value": "2027" },
    { "op": "set", "select": "driver_market.driver_market.DataGroup[_metadata_=2025].driver_retirements.DriverRetirementSchedule[_metadata_=DriverRetirementSchedule_0].DriverRetirement[_metadata_=Alonso].date_time[_metadata_=Announcement]",
      "field": "year", "value": "2027" },
    { "op": "set", "select": "driver_market.driver_market.DataGroup[_metadata_=2025].team_driver_rating_range_requirements.TeamDriverRatingRangeRequirement[_metadata_=williams]",
      "field": "rating_range", "value": "80" }
  ]
}
```

Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Career money tables](/reference/gamedb/career-money-tables) for the performance clauses in a contract.
- [Driver and AI tables](/reference/gamedb/driver-ai-tables) for the ratings themselves.
- [Key schema](/reference/gamedb/schema) for every field, and `re/db/db_keys.tsv` for the code that reads a key.
