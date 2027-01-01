# Checklist for your own content

Your addon brings something of its own: a driver, a team, a car, an engine, a track or a whole line-up. Which tables of the database have to know its name? This page counts where the game's own drivers, teams, cars and tracks stand, so you can see what a new one still lacks. An addon changes the tables with [database operations](/reference/ops/database).

::: warning Counted, not tested
The numbers say how many of the game's own rows stand in a table. A full count, such as 22 of 22, doesn't prove that the game crashes or fails without the row, and a low count doesn't prove that you can leave it out. Crashes with a known cause are in [What crashes the game](/reference/crash-causes#database-rows).
:::

## How to read the tables

- **F1 2025** and **F1 2026** count the line-ups `f1_2025` (20 drivers, 10 teams) and `f1_2026` (22 drivers, 11 teams). A count is how many of them the field names, alone or in a list. Where a table has a part per season or career, only the part of that year counts. The seats of a line-up are full by definition.
- **Row label** means that the label of the row itself, `_metadata_`, is the name.
- **All of them** in both years: the safe way is a row for yours. **Some of them**: the game itself has drivers or teams without one, so the row is probably optional. **None in 2026**: the newest teams or cars of the game have no row there.
- **Made for you** says yes where a page of the [standard library](/std/) says that one of its records writes the row. A dash means that no page says so.

The search finds exact names only. It can't see a name put together from parts, a number such as `stat_id`, or a field whose name nobody knows yet. Those are 19 percent of the database, and some of them hold such names too. The list isn't complete: story mode and some more tables are left out. One is `beta.team_colours.teamColours`, which has all 10 teams of 2025 under old row labels such as `racing_point`, and none of 2026.

## Let the tools do the work

| You add | Use | It writes |
|---|---|---|
| a driver | [`driver.identity`](/std/systems/drivers#readiness-and-limits), `driver.look`, `driver.head` | the driver, its statistics and wear rate, its look, its head |
| a team | [`team.identity`](/std/systems/teams#readiness-and-limits) | the team and many of its rows in other tables, copied from a donor |
| suits for a team | [`wearable.season_set`](/std/systems/wearables#readiness-and-limits) | the kit of the team for a season |
| a car | [`vehicle` and `vehicle.package`](/std/systems/cars#a-car-of-your-own) | the car, its package and the setups of the package |
| a special livery for a car | [`livery`](/std/systems/liveries) | the row of the livery |
| a track | [a track package or `track`](/std/systems/tracks) | the track, its data in every data set and [every table per track](/reference/gamedb/recipes#adding-a-track) |
| a line-up | [`content.package`](/std/content) | the line-up with its seats, the order of the teams, the scenario and the leaderboard |
| who retires, who is fired and the rating a team wants | [`career.market`](/std/systems/career#the-driver-market) | the rows of the driver market |

Don't add these rows by hand as well. If you use `add-row` instead, the build compares your copy with its source and lists what it lacks: see [What a copy does not bring along](/reference/ops/database#what-a-copy-does-not-bring-along). `swofty db deps` prints the same for a row of the game before you copy it.

## A driver

| Table | Field | F1 2025 | F1 2026 | Made for you | More |
|---|---|---|---|---|---|
| `entrants.drivers.driver` | row label | 20 of 20 | 22 of 22 | yes | [Key schema](/reference/gamedb/schema) |
| `entrants.entrant_lists.entrants.entrant` | `driver` | 20 of 20 | 22 of 22 | - | [A seat](/reference/gamedb/entrant-tables#a-seat) |
| `driver_statistics.driver_statistics.DriverStatisticsHolder` | `driver` | 20 of 20 | 22 of 22 | yes | [Ratings](/reference/gamedb/driver-ai-tables#ratings) |
| `driver_statistics.live_driver_statistics.DriverStatisticsHolder` | `driver` | 20 of 20 | 22 of 22 | - | [Ratings](/reference/gamedb/driver-ai-tables#ratings) |
| `entrants.driver_customisations.folder.preloaded_driver_customisation_properties` | `linked_driver_stat_id` | 20 of 20 | 22 of 22 | yes | [Helmets, suits and gloves](/std/systems/wearables) |
| `entrants.entrant_specialisation.specialisation_sets.specialisation_set.specialisation_team_reference.driver_reference` | `driver` | 20 of 20 | 22 of 22 | - | [Garage of a team](/reference/gamedb/vehicle-tables#garage-of-a-team-per-season) |
| `entrants.standings.standings.driver_reference` | `driver` | 19 of 20 | 22 of 22 | - | [Order of last season](/reference/gamedb/career-start-tables#order-of-last-season) |

A seat can also name the driver itself, in `entrants.entrant_lists.entrant_list.entrant.driver`. The looks of all 22 drivers of 2026 are in `official_driver_customisations` of a team's kit as well, and a missing one is a [suspected crash](/reference/crash-causes#drivers).

The driver's row names rows of other tables too, which have to exist: `head` in `entrants.animation.driver_heads.driver_head`, `audio_name` in `entrants.audio_names.audio_name`, `expression_label` in `entrants.expression_label.expression_label`, `nationality` in `entrants.nationality.nationality`. The values copied from a donor already do that. The [list of records](/std/systems/drivers#readiness-and-limits) of a new driver also has the accolade row and the row in `entrants.entrant_lists.entrants.entrant`, but the page doesn't say that `driver.identity` writes them.

For a career:

| Table | Field | F1 2025 | F1 2026 | Made for you | More |
|---|---|---|---|---|---|
| `accolades.AccoladeDataGroup.driver_data.AccoladeDriver` | `driver` | 20 of 20 | 22 of 22 | - | [Accolades of a driver](/reference/gamedb/objective-tables#accolades-of-a-driver) |
| `driver_market.driver_market.DataGroup.driver_firings.DriverFiredSchedule.DriverFired` | `driver` | 19 of 20 | 22 of 22 | yes | [Firings](/reference/gamedb/driver-market-tables#firings) |
| `recognition.RecognitionDataGroup.driver_modifiers.DriverModifier` | `driver` | 19 of 20 | 20 of 22 | - | [Driver recognition](/reference/gamedb/career-money-tables#driver-recognition) |
| `specialist_manager.dataGroup.AI_drivers.specialistAI` | `driver` | 18 of 20 | 19 of 22 | - | [Success of the AI drivers](/reference/gamedb/specialist-tables#success-of-the-ai-drivers) |
| `driver_market.driver_market.DataGroup.driver_retirements.DriverRetirementSchedule.DriverRetirement` | `driver` | 15 of 20 | 17 of 22 | yes | [Retirements](/reference/gamedb/driver-market-tables#retirements) |
| `engine_management.driver_wear_rates.driver_wear_rate` | `driver` | 13 of 20 | 14 of 22 | yes | [Component set](/std/systems/power-units#the-component-set-in-the-game-database) |
| `showroom.drivers_history.driver_history` | `driver` | 11 of 20 | 11 of 22 | - | [The showroom](/reference/gamedb/menu-scene-tables#the-showroom) |

In 2026 `arvid_lindblad` and `franco_colapinto` have a seat but no row in `recognition.RecognitionDataGroup.driver_modifiers.DriverModifier`. `isack_hadjar`, `arvid_lindblad` and `franco_colapinto` have none in `specialist_manager.dataGroup.AI_drivers.specialistAI`. A row in the tables of firings and retirements says by its name that a driver is fired or retires, so leave yours out if the driver should stay. The lists of a `career.market` record replace the game's whole lists, not one row.

## A team

| Table | Field | F1 2025 | F1 2026 | Made for you | More |
|---|---|---|---|---|---|
| `entrants.teams.team` | row label | 10 of 10 | 11 of 11 | yes | [Key schema](/reference/gamedb/schema) |
| `entrants.entrant_lists.entrant_list.entrant` | `team` | 10 of 10 | 11 of 11 | yes | [A seat](/reference/gamedb/entrant-tables#a-seat) |
| `entrants.standings.standings.team_reference` | `team` | 10 of 10 | 11 of 11 | yes | [Order of last season](/reference/gamedb/career-start-tables#order-of-last-season) |
| `entrants.team_customisation.team_customisation_for_year.team_customisation` | `linked_team` | 10 of 10 | 11 of 11 | yes | [Helmets, suits and gloves](/std/systems/wearables#readiness-and-limits) |
| `entrants.entrant_specialisation.specialisation_sets.specialisation_set.specialisation_team_reference` | `team` | 10 of 10 | 11 of 11 | - | [Garage of a team](/reference/gamedb/vehicle-tables#garage-of-a-team-per-season) |
| `animation.team_data.teamData` | row label | 10 of 10 | 11 of 11 | - | [Team bosses](/reference/gamedb/scene-tables#team-bosses) |
| `pit_lane.pit_times.team_pit_times` | `team` | 10 of 10 | 0 of 11 | yes | [Pit stops](/reference/gamedb/race-tables#pit-stops) |
| `showroom.teams_history.team_history` | `team` | 10 of 10 | 11 of 11 | yes | [The showroom](/reference/gamedb/menu-scene-tables#the-showroom) |

The label in `animation.team_data.teamData` is the team's label without `_26`, and the year: `mclaren_2026` for the team `mclaren_26`. For `gm_cadillac_26` it is `cadillac_2026`. A search for the team's label doesn't find it.

For a career:

| Table | Field | F1 2025 | F1 2026 | Made for you | More |
|---|---|---|---|---|---|
| `career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup.initial_renown_and_form.InitialTeamRenownAndForm` | `team` | 10 of 10 | 11 of 11 | yes | [Team renown and form](/reference/gamedb/career-money-tables#team-renown-and-form) |
| `recognition.RecognitionDataGroup.team_modifiers.TeamModifier` | `team` | 10 of 10 | 11 of 11 | yes | [Driver recognition](/reference/gamedb/career-money-tables#driver-recognition) |
| `driver_market.driver_market.DataGroup.team_driver_rating_range_requirements.TeamDriverRatingRangeRequirement` | `team` | 10 of 10 | 11 of 11 | yes | [The rating a team wants](/reference/gamedb/driver-market-tables#the-rating-a-team-wants) |
| `career.my_team_sponsors.MyTeamSponsorsDataGroup.team_primary_sponsors.team_primary_sponsor` | `team` | 10 of 10 | 11 of 11 | yes | [Sponsors of the other teams](/reference/gamedb/sponsor-tables#sponsors-of-the-other-teams) |
| `accolades.AccoladeDataGroup.team_data.AccoladeTeam` | `team` | 10 of 10 | 11 of 11 | - | [Accolades of a team](/reference/gamedb/objective-tables#accolades-of-a-team) |
| `resource_points.data_group.teams.team` | `teams_linked_to` | 10 of 10 | 11 of 11 | - | [Per team](/reference/gamedb/resource-point-tables#per-team) |
| `driver_academies.driver_academy_group.driver_academy` | `teams` | 10 of 10 | 11 of 11 | - | [Academies](/reference/gamedb/contract-tables#academies) |
| `bank.initial_team_cash.InitialTeamCash` | `team` | 10 of 10 | 0 of 11 | yes | [Money at the start](/reference/gamedb/career-money-tables#money-at-the-start) |
| `facilities.facilities.Facilities.team_developments.TeamDevelopment` | `team` | 10 of 10 | 0 of 11 | yes | [Three-level facilities](/reference/gamedb/facility-tables#three-level-facilities) |

Three tables have no row for a team of 2026, under any name: `pit_lane.pit_times.team_pit_times`, `bank.initial_team_cash.InitialTeamCash` and `facilities.facilities.Facilities.team_developments.TeamDevelopment`. `team.identity` copies the donor's rows, so a donor of 2026 has none to copy there. Without a row in the first one a team has [other pit stop times](/reference/ops/database#known-lookups).

Add the row in `recognition.RecognitionDataGroup.team_modifiers.TeamModifier` only for a team that has a place in the career. One too many [crashes the game](/reference/crash-causes#database-rows).

## A car

| Table | Field | F1 2025 | F1 2026 | Made for you | More |
|---|---|---|---|---|---|
| `entrants.vehicles.vehicle` | row label | 10 of 10 | 11 of 11 | yes | [Fields of a car](/reference/gamedb/vehicle-tables#fields-of-a-car) |
| `entrants.entrant_lists.entrant_list.entrant` | `vehicle` | 10 of 10 | 11 of 11 | yes | [A seat](/reference/gamedb/entrant-tables#a-seat) |
| `ai.asset_data.f1_2026_vehicle_package.asset_data` | row label = `asset_filename` | 10 of 10 | 11 of 11 | - | [What crashes the game](/reference/crash-causes#database-rows) |
| `upgrades.2026.trees.mclaren.teams_linked_to` | `links` | 10 of 10 | 11 of 11 | - | [Four systems](/reference/gamedb/upgrade-tables#four-systems) |
| `showroom.vehicles_history.vehicle_history` | `vehicle` | 10 of 10 | 11 of 11 | - | [What a copy lacks](/reference/ops/database#what-a-copy-does-not-bring-along) |
| `showroom.vehicle_offsets.vehicle_offset` | `vehicle` | 10 of 10 | 0 of 11 | - | [The showroom](/reference/gamedb/menu-scene-tables#the-showroom) |
| `customisation.custom_se_liveries.se_liveries.se_livery` | `compatible_vehicle` | 7 of 10 | 5 of 11 | yes | [Liveries](/std/systems/liveries) |

- The path of `ai.asset_data` has the folder of the car's package in it: `f1_2026_vehicle_package`, or `f1_2025_vehicle_package` for the cars of 2025. A package with a folder of its own and no such table [crashes the game](/reference/crash-causes#database-rows). Its setups are in [`car_setup.presets.vehicle_package_setups`](/reference/gamedb/setup-tables#setups-per-car-package), and the `vehicle.package` record writes them.
- The path of the upgrades has the team in it, one tree each. The cars of 2025 are in `upgrades.2022`, those of 2026 in `upgrades.2026`. My Team has trees of its own: `upgrades.myteam_2025` names all 10 cars of 2025, `upgrades.myteam_om_xm` the cars of both years.
- The sound isn't in the table: it is found by the switch name of the car's sound, not by the car's label. See [A car's audio data](/std/systems/sounds#a-car-s-audio-data).

## An engine

Each line-up has 5 engines:

| Table | Field | F1 2025 | F1 2026 |
|---|---|---|---|
| `entrants.engines.Engine` | row label | 5 of 5 | 5 of 5 |
| `entrants.vehicles.vehicle` | `engine` | 5 of 5 | 5 of 5 |
| `upgrades.2026.engine_suppliers.trees.engine_supplier_upgrades` | `engines_linked_to` | 5 of 5 | 5 of 5 |
| `upgrades.2026.engine_suppliers.trees.engine_supplier_upgrades` | `parent_engine` | 4 of 5 | 5 of 5 |

The engines of 2025 are in `upgrades.2022`, as the cars are, and the trees of My Team give the same counts. The engine of 2025 without `parent_engine` is `BWT Mercedes`, by its name a second Mercedes engine. More is in [Engines](/reference/gamedb/vehicle-tables#engines) and [Engine supplier tables](/reference/gamedb/engine-supplier-tables).

## A track

The 29 tracks of the data set `f1_2026` stand in every table that [Adding a track](/reference/gamedb/recipes#adding-a-track) lists, and the launcher adds those rows. That list leaves out calendars, events and trophies:

| Table | Field | Tracks | More |
|---|---|---|---|
| `schedule.activities.activity_race_weekend` | `track` | 29 of 29 | [Activities](/reference/gamedb/calendar-tables#activities) |
| `schedule.all_track_events.fixed_event` | `activity` | 29 of 29 | [Race weekends](/reference/gamedb/calendar-tables#race-weekends) |
| `trophies.trophy_definitions.TrophyDefinition` | `track_name` | 26 of 29 | [Trophies](/reference/gamedb/championship-tables#trophies) |
| `invitational_events.Invitationals.Rounds.Round` | `track` | 19 of 29 | [The events of the career](/reference/gamedb/invitational-tables#the-events-of-the-career) |
| `entrants.drivers.driver.driver_characteristics` | `preferred_tracks` | 19 of 29 | [Driver and AI tables](/reference/gamedb/driver-ai-tables) |

For a career weekend on your track, the first two belong together: an event names the row of the weekend in `activity`, and that row names the track. The tracks without a trophy are `silverstone_reverse`, `austria_reverse` and `zandvoort_reverse`.

## A line-up or season

Counted for the four line-ups `f1_2025`, `f1_2026`, `f2_2025` and `f2_2026`:

| Table | Field | Line-ups | Made for you |
|---|---|---|---|
| `entrants.entrant_lists.entrant_list` | row label | 4 of 4 | yes |
| `content_sets.content_set.available_entrant_lists` | `entrant_lists` | 4 of 4 | yes |
| `entrants.entrant_setup_modes.entrant_setup_mode` | `entrant_lists`, `selectable_entrant_lists` | 4 of 4 | yes |
| `game_setup.scenarios.scenario` | `entrant_list` | 4 of 4 | yes |
| `content_sets.content_set.official_entrant_list` | `entrant_list` | 2 of 4 | - |

- `content_sets.content_set.official_entrant_list` is for a career: its driver select looks there, see [Career contents](/reference/std/career-content#data-your-addon-must-provide).
- The same name often stands for other things. `f1_2026` is also a vehicle package, a data set of tracks and an animation set. Check which one a field means before you change it.
- A season of your own is a row of `game_setup.seasons.season`. These tables name all 4 seasons of the game, most of them in the field `seasons`: `entrants.drivers.seasonal_infos.seasonal_info`, `entrants.entrant_lists.entrant_list` (`season`), `entrants.entrant_specialisation.specialisation_sets.specialisation_set`, `entrants.team_customisation.team_customisation_for_year` (`f1_season`), `game_setup.branding.game_setup_branding`, `game_setup.branding.game_setup_branding.branding_videos`, `practice_programmes.practice_programme_folder`, `schedule.dynamic_event_data.default_ui_track_list_data.custom_dynamic_available_track_list_data`, `schedule.dynamic_event_data.default_ui_track_list_data.track_selections.tracks_selection`, `track_data.game_setup.TrackDataSet`, `track_data.track_layers.TrackLayer`, `tyres.compound_classes.CompoundClass`. A box with [its own world](/std/systems/tracks#a-box-s-own-world) gets a season in most of these lists by itself. Otherwise use a season of the game.

## Example

Two rows with a dash in the tables above, for a driver and a team of your own in a career of 2026. Both must already have their row in `entrants.drivers.driver` and `entrants.teams.team`:

```json
{
  "ops": [
    { "op": "add-row", "table": "specialist_manager.dataGroup[_metadata_=f1_career_2026].AI_drivers",
      "from": "specialist_manager.dataGroup[_metadata_=f1_career_2026].AI_drivers.specialistAI[_metadata_=Oliver Bearman]",
      "set": { "_metadata_": "my_driver", "driver": "my_driver" } },
    { "op": "add-row", "table": "resource_points.data_group[_metadata_=f1_career_2026].teams",
      "from": "resource_points.data_group[_metadata_=f1_career_2026].teams.team[_metadata_=gm_cadillac]",
      "set": { "_metadata_": "my_team_a", "teams_linked_to": "my_team_a" } }
  ]
}
```

A career with a data group of its own needs the rows in that group instead. Never remove a row: the game reads them all and [crashes on a missing key](/reference/gamedb/reading#missing-keys).

## See also

- [Modding recipes](/reference/gamedb/recipes#adding-a-row) for the keys a new row needs.
- [Seasons and GP/TT content](/std/content) for a whole season as records.
- [Key schema](/reference/gamedb/schema) for the fields of the main tables, and `re/db/db_keys.tsv` for the code that reads a key.
