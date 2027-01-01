# Game database (GVDB)

`game_package/gamedatabases/gamedatabases.2025.bin` holds the game's values: tracks, teams, drivers, cars, grids, career data, AI tuning, menus and rules. The game loads it whole at startup. It is one flat list of 742,857 records in the shipping game, each a hashed key, a type tag and a text value.

| Page | Contents |
|---|---|
| [File format](/reference/gamedb/format) | Header, records, key hashing, value masking, value types, path naming, row counts, datasets |
| [How the game reads it](/reference/gamedb/reading) | The lookup API in `F1_25.exe`, row counts, label lookups, missing-key crashes |
| [Tools](/reference/gamedb/tools) | The formats crate, the launcher's database stage, the Python tools |
| [Modding recipes](/reference/gamedb/recipes) | Editing values, adding rows, grid size, adding a track, checking a build |
| [Checklist for your own content](/reference/gamedb/checklist-tables) | Which tables name a driver, team, car, engine, track or line-up, how many of the game's own rows stand there, and what the standard library already writes for you |
| [Limits you can change](/reference/gamedb/limit-tables) | Limits of the game that are plain values in the database, with the stock values and what else a higher limit needs |
| [Table catalogue](/reference/gamedb/catalogue) | Every table family with row counts and scope (generated) |
| [Key schema](/reference/gamedb/schema) | Fields, types and examples for the main tables (generated) |

## Career

| Page | Contents |
|---|---|
| [Career calendar tables](/reference/gamedb/calendar-tables) | Race dates, season lengths, career seasons and activities, with the stock values |
| [Career hub tables](/reference/gamedb/career-hub-tables) | Skipped practice, My Team activities, calendar buttons and the questions at the start of a career |
| [Career money tables](/reference/gamedb/career-money-tables) | Start money, budgets, sponsor and contract money, team renown and driver recognition, with the stock values |
| [Career start and form tables](/reference/gamedb/career-start-tables) | What a career has on its first day: start upgrades, last season's order, and how form and renown are worked out |
| [Contract tables](/reference/gamedb/contract-tables) | Offers and counteroffers for drivers and sponsors, what a driver expects of a team, and quick practice, with the stock values |
| [Driver market tables](/reference/gamedb/driver-market-tables) | Retirements, firings, free drivers, team ratings and secret meetings, with the stock values |
| [Negotiation and transfer tables](/reference/gamedb/negotiation-tables) | What a driver expects of a team, what the leverage does in the talks, clause penalties, and the firings and retirements of a career from 2026 |
| [Email and interview tables](/reference/gamedb/email-interview-tables) | Career emails, their moments and conditions, and the interview settings, with the stock values |
| [Condition tables](/reference/gamedb/condition-tables) | The conditions behind emails, interviews and events, and every kind of game value they can ask for |
| [Attribute and effect tables](/reference/gamedb/effect-tables) | The attributes a career keeps, and the triggers, mods and effects that change them |
| [Objective and accolade tables](/reference/gamedb/objective-tables) | Objectives per race length and the career accolades of drivers and teams, with the stock values |
| [Accolade and recognition tables](/reference/gamedb/accolade-tables) | Milestones of drivers and teams, how a team values its drivers, and the rows a new driver or team needs |
| [Rivalry tables](/reference/gamedb/rivalry-tables) | When a career rivalry starts, how it grows and when it is won, with the stock values |
| [Invitational event tables](/reference/gamedb/invitational-tables) | The invitational events of the career: kinds, tracks, time limits and settings, with the stock values |

## My Team

| Page | Contents |
|---|---|
| [Team owner tables](/reference/gamedb/owner-tables) | The team owner of My Team: experience, perks, specialisations and background, with the stock values |
| [Facility tables](/reference/gamedb/facility-tables) | My Team facilities, their workforce, and the prices and running costs of the three-level facilities, with the stock values |
| [Upgrade tables](/reference/gamedb/upgrade-tables) | Research and development: the cost, time and effect of upgrades per team, rule changes and engine suppliers, with the stock values |
| [Engine supplier tables](/reference/gamedb/engine-supplier-tables) | How the engine suppliers get better over a career: start ratings, upgrades, delivery dates and rule changes |
| [Resource point tables](/reference/gamedb/resource-point-tables) | Start points per team, points per practice programme and driver perks, with the stock values |
| [Department event tables](/reference/gamedb/department-event-tables) | The events of a career team's departments: how often they come, their outcomes and follow-ups |
| [Specialist tables](/reference/gamedb/specialist-tables) | The six specialists of the career: perks, relationship and the success of the AI drivers, with the stock values |
| [Sponsor loyalty tables](/reference/gamedb/sponsor-tables) | Places for decals per level, income per decal, and the loyalty levels of the sponsors in My Team |

## Race weekend

| Page | Contents |
|---|---|
| [Game mode and session tables](/reference/gamedb/game-mode-tables) | The setup modes and their switches, session lengths and points, with the stock values |
| [Weekend format tables](/reference/gamedb/weekend-tables) | Which sessions a race weekend has per mode, which of them each length drives, and how the grid of each race forms |
| [Race tables](/reference/gamedb/race-tables) | Penalties, safety car, red flag, damage, breakdowns, pit stops and tyre wear, with the stock values |
| [Rule profile tables](/reference/gamedb/rule-profile-tables) | Which rules count in practice, qualifying, a race and a formation lap, and the names of all infringements and penalties |
| [Track setting tables](/reference/gamedb/track-setting-tables) | Laps, fuel, pit stop, tyres and ERS per track, and how the data sets build on each other, with the stock values |
| [Track facts and history tables](/reference/gamedb/fact-tables) | The facts, lap records, famous corners and times of day of a track, and the texts about teams, drivers and cars in the showroom |
| [Tyre tables](/reference/gamedb/tyre-tables) | Tyre ranges, compounds per track, sets per session, required tyres and stops, with the stock values |
| [Pit lane and pit crew tables](/reference/gamedb/pit-tables) | How cars drive in and out of their pit box on each track, and how the pit crew works, with the stock values |
| [Damage and mistake tables](/reference/gamedb/damage-tables) | Damage levels, garage repairs, and the spins, lock-ups and faults of the AI per track, with the stock values |
| [Practice programme tables](/reference/gamedb/practice-tables) | Targets of the practice programmes per track and season, and the passive objectives, with the stock values |

## Grids, drivers and setups

| Page | Contents |
|---|---|
| [Grid tables](/reference/gamedb/entrant-tables) | The line-ups of the game: how many cars, which drivers, and which line-up belongs to which mode |
| [Driver gear and garage tables](/reference/gamedb/driver-gear-tables) | What a driver in a line-up wears, which kit the team has, the garage order, and the body and animations that go with it |
| [Vehicle and engine tables](/reference/gamedb/vehicle-tables) | The cars of the game as rows: class, tier, engine, package and equal performance car, the F2 teams, and the rev lights of every engine |
| [Driver and AI tables](/reference/gamedb/driver-ai-tables) | Ratings, how they become driving, AI form in a race, practice runs and assists, with the stock values |
| [AI behaviour tables](/reference/gamedb/ai-behaviour-tables) | How an AI car overtakes, defends, uses its battery, starts a race and makes mistakes |
| [Car setup tables](/reference/gamedb/setup-tables) | Slider ranges and steps, and the setups per car package for the player and the AI, with the stock values |
| [Livery and decal tables](/reference/gamedb/livery-tables) | Ready-made car looks with colours and race numbers, the places where decals fit, and the random designs |
| [Championship and trophy tables](/reference/gamedb/championship-tables) | The championships and careers of the game, their calendars, and the trophies |

## Menus, options and story

| Page | Contents |
|---|---|
| [Option and difficulty tables](/reference/gamedb/option-tables) | The settings of the game: values, defaults, presets and when an option is locked |
| [Option menu tables](/reference/gamedb/option-menu-tables) | Where an option stands in the settings menu, and which option or mode locks another |
| [Hint and tutorial tables](/reference/gamedb/help-tables) | Hints, tutorials, help pages and track facts: how many there are and where they show |
| [Driving display tables](/reference/gamedb/display-tables) | Proximity arrows, warnings, colours of the racing line, the rear light and the reset to the track, with the stock values |
| [Race highlight tables](/reference/gamedb/highlight-tables) | Which moments the game picks for the highlights after a race, and the beauty shots per track, with the stock values |
| [Menu scene and showroom tables](/reference/gamedb/menu-scene-tables) | The rooms, cameras and lights behind the menus, the poses, the showroom and the videos |
| [Picture and portrait tables](/reference/gamedb/picture-tables) | Which picture a menu shows for a driver, team, car, tyre, track or class, and how the game takes its own portraits |
| [Scene and team boss tables](/reference/gamedb/scene-tables) | The team boss per team and season, the scenes the game picks at random, and what a scene loads |
| [Video and speech tables](/reference/gamedb/media-tables) | Which video plays on a menu screen, and which voice line belongs to a person, a tutorial or a driver's name |
| [Story mode tables](/reference/gamedb/story-tables) | The chapters, races, objectives and modifiers of the story mode |

To change the database from an addon, follow [Game database](/reference/data/database); [Database operations](/reference/ops/database) lists every operation.

## In short

- A key is `fnv1a64(path)`, where `path` is a dotted name such as `tracks.Track_3.numberOfCorners`. The file stores only the hash. Names come from the game's code and from dictionaries.
- Tables are rows named `<container>.<Row>_<i>`. The row count is a separate key, `<container>._<Row>_instancecount_`. The game reads rows `0` to count−1 and ignores the rest.
- Every row has a `_metadata_` field holding its label (`bahrain`, `mclaren_26`, `f1_2026`). The game finds rows by label with a scan bounded by the row count.
- A key the game reads must exist. A missing key does not read as zero: the lookup returns a garbage pointer and the game crashes.
- Adding a row means adding every key a stock row of that table has, then raising the count.

## Glossary

| Term | Meaning |
|---|---|
| Record | One entry in the file: a key, a type tag and a text value |
| Key | `fnv1a64(path)`, the 64-bit FNV-1a hash of the record's dotted path. The file stores only the hash |
| `key_hi`, `key_lo` | The high and low 32 bits of the key. The file is sorted by `key_hi` |
| Value mask | Each value byte is stored plus a byte of the 30-character key `tG5MYmBZEZZnrH7yg2qTC4qj42Jcq9`, at a position that runs on through the whole file |
| Type tag | The byte that says how the game parses the value text: int, float, bool, list, curve and others |
| Path | The dotted name a key is hashed from, such as `tracks.Track_3.numberOfCorners` |
| Container | The part of a path that holds tables or settings: `tracks`, `entrants.teams`, `rules.stop_go_penalty` |
| Table | Numbered rows under one container: `entrants.teams.team_0` … `team_357`. Written `entrants.teams.team_N` in these docs |
| Row word | The name before a row's number: `team` in `team_5` |
| Row | One numbered entry of a table, with fields under it |
| Field | A value under a row: `entrants.teams.team_5.display_name_code` |
| Sub-object | A group of fields under a row without a number: `ai_vehicle_config.drafting` |
| Sub-table | A table nested under a row: `entrants.entrant_lists.entrant_list_34.entrant_N`, or a one-row table such as `Daylight_0` |
| Table family | All instances of a nested table, such as the `entrant_N` table of each of the 68 entrant lists |
| `_metadata_` | The field holding a row's label |
| Label | The name of a row (`bahrain`, `mclaren_26`). Rows in other tables refer to a row by its label |
| `_instancecount_` | The key `<container>._<Row>_instancecount_` holding a table's row count. The game reads rows 0 to count−1 |
| Stat id | `stat_id` or `statId`: a numeric id unique in its table |
| Dataset | A row of `track_data.game_setup.TrackDataSet_N` (`f1_2025`, `sprint_f1_2026` …) holding per-season track settings, with a parent to fall back to |
| Content set | A row of `content_sets.content_set_N` listing the tracks, grids and modes an edition offers |
| Entrant list | A grid: a row of `entrants.entrant_lists.entrant_list_N` with one `entrant_N` row per seat |
| Entrant setup mode | How a mode builds its grid from entrant lists (`max_entrants`, `max_teams`) |
| World variant | A row of `track_data.track_layers.TrackLayer_N` naming the world archive a mode loads on every track |
| Per-track table | A table with one row per track, labelled with the track id (`canned_events.Per-race DNFs.Per-race DNF_N`). Adding a track needs a row in each |
| Per-team, per-driver, per-vehicle table | A table whose rows are labelled with team, driver or car labels (kits, showroom, accolades). New teams and cars have no rows there |
| Per-season table | A table whose rows are labelled by season or dataset (`f1_2026`, `season_2026`) |
| Stack-built name | A name the exe writes to the stack in pieces, so it never appears whole in the exe's strings (`CareerHubFirstVi` + `sit`) |
| Placeholder `{hash}` | A path part whose name is unknown, written as its FNV-1a hash |
| Missing-key sentinel | The garbage pointer `0x08000f000800000e` a lookup of an absent key returns. Dereferencing it crashes the game |

## Table catalogue

`tools/gamedb/catalog.py` builds the catalogue from a game folder. It walks the database from the names `F1_25.exe` reads (8,286, stack-built ones included) plus `tools/gamedb/names.txt`, and writes:

| File | Contents |
|---|---|
| `tools/gamedb/catalog/tables.tsv` | One line per table family: path, row word, prefix hash, instances, rows, `_instancecount_`, field count, scope, label examples, meaning, evidence, source |
| `tools/gamedb/catalog/keys.tsv.gz` | One line per schema key (`Table_N.field`): type, rows holding it, whether the exe reads it, value range, unit, examples, meaning, evidence, source. Exe names with no match in the database are listed with `in_db = no` |
| `tools/gamedb/catalog/exe_names.tsv` | Every name the exe's database readers use, and whether the database has it |
| `tools/gamedb/catalog/summary.json` | The totals below |

Totals for the shipping database (game build `d873a1c8…`):

| | |
|---|---|
| Records | 742,857 |
| Records with a known name | 603,931 (81%) |
| Table families | 2,027 (1,584 with a full path) |
| Table instances / rows | 11,214 / 60,936 |
| Schema keys (`Table_N.field` form) | 16,946 |
| Schema keys whose dotted path a reader uses | 1,878 |
| Names the exe's database readers use | 8,286 |
| Exe names found in the database | 4,482 |
| Exe names not found among the named keys | 3,804 |
| Full key hashes held as 64-bit immediates in the exe | 1,098 (98 named) |
| Table meanings: proven / inferred / unknown | 51 / 1,680 / 296 |
| Key meanings: proven / inferred / unknown | 4,235 / 12,711 / 0 |

The 138,926 unnamed records sit under paths no known name reaches. The 3,804 unmatched exe names include format strings, prefixes, keys of other databases the same API reads (such as `.uidb` overrides) and keys that are absent from the shipping database.

A family groups the tables that share a path once row numbers are replaced by `N`: the 68 entrant lists each have an `entrant_N` table, and all 68 form `entrants.entrant_lists.entrant_list_N.entrant_N`.

Facts in the catalogue come from the data (rows, fields, types, counts, ranges) or the exe (names, key hashes). The `scope` column (per track, team, driver, vehicle or season) is inferred from row labels.

Every table and key has a `meaning`, an `evidence` tag and a `source`:

| Evidence | Meaning came from |
|---|---|
| `proven` | How the exe uses the key (a named reader in `re/db/functions.tsv`) or an in-game test |
| `inferred` | The research notes, the name, or the values (for example, values that are all labels of `entrants.teams.team_N`) |
| `unknown` | Nothing: the table's row word is not known |

Curated meanings live in `tools/gamedb/meanings.tsv` as glob patterns over table and key paths (`entrants.vehicles.vehicle_N.ai_vehicle_config.*`); the most specific pattern wins. Keys no pattern covers get a meaning from their name, unit suffix and values. Add a line to `meanings.tsv` and rerun the generator to record a new finding.

Regenerate it after a game update:

```sh
nix-shell -p 'python3.withPackages(ps: [ps.numpy ps.pefile ps.capstone])' --run \
  'python3 tools/gamedb/catalog.py --game "/path/to/F1 25" --docs docs/reference/gamedb'
```

A new `F1_25.exe` build needs its database API and reader addresses in `tools/track_keys.py` (`BUILDS`). `--db` and `--exe` take the two files directly; `--no-immediates` skips the scan for key hashes in the exe.

## Test

```sh
F1_25_DIR="/path/to/F1 25" cargo test -p swofty-formats
```

This reads and rewrites the real database when `F1_25_DIR` is set. An unchanged database writes back byte for byte.
