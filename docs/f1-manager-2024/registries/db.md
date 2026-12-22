---
title: db
description: A db record changes F1 Manager 2024's own database for new careers, with SQL, a set or an insert. Each record runs on its own and a failing one is left out with a warning.
---

# db

A `db` record changes the game's own database, `Volta`: drivers, teams, tracks, weather, anything the game keeps there. New careers copy it. A career that already exists keeps its own database, see [Scopes](/f1-manager-2024/std/scopes).

```json [registry/db.json]
{
  "records": [
    {
      "registry": "db",
      "key": "monaco-laps",
      "data": { "set": { "table": "Races_Tracks", "where": { "TrackID": 6 }, "values": { "Laps": 80, "SafetyCarChance": 0.95 } } }
    },
    {
      "registry": "db",
      "key": "wet-monaco",
      "data": {
        "sql": [
          "UPDATE Races_Templates SET RainMin = 0.4, RainMax = 0.9 WHERE TrackID = 6",
          "UPDATE Races_Templates SET TemperatureMax = 21 WHERE TrackID = 6"
        ]
      }
    },
    {
      "registry": "db",
      "key": "sochi-template",
      "data": {
        "insert": {
          "table": "Races_Templates",
          "rows": [
            {
              "TrackID": 16, "RainMin": 0.05, "RainMax": 0.3, "TemperatureMin": 16, "TemperatureMax": 24,
              "WeekOfYear": 38, "TemperatureSkew": 0, "WeekendType": 0, "StartingWeekDay": 4, "Disabled": 1
            }
          ],
          "or": "ignore"
        }
      }
    },
    {
      "registry": "db",
      "key": "names",
      "data": { "sql": "db/names.sql" }
    }
  ]
}
```

```sql [db/names.sql]
UPDATE Staff_BasicData SET FirstName = '[STRING_LITERAL:Value=|Lando|]', LastName = '[STRING_LITERAL:Value=|Norris Jr|]' WHERE StaffID = 12;
```

A record has exactly one of `set`, `sql` and `insert`.

- **`set`**: `table`, `where` (the columns and values that pick the rows) and `values` (what to set). Every row that matches changes. A `set` that matches no row fails.
- **`sql`**: a list of SQL texts, or the path of a `.sql` file from the addon's folder. Every statement runs in turn.
- **`insert`**: `table` and `rows`, a list of new rows. `or` is `replace` or `ignore` for a row whose key is taken; without it, such a row fails the record.

`Races_Templates` holds the calendar new careers start with: 24 rows with `Disabled` at `0`. A 25th one crashes a new career. A new row keeps `"Disabled": 1`.

A JSON `true` or `false` is `1` or `0`. Names in the game's tables are localisation keys, such as `[StaffName_Surname_Norris]`. A name of your own is `[STRING_LITERAL:Value=|Text|]`, as the game writes the names of drivers you create.

A record with `when.track: "<track key>"` (or a list) is used only while an enabled addon registers that track; otherwise it is left out without a warning.

A record with `when.career` goes into that [career type](/f1-manager-2024/registries/career)'s database instead, and never into the stock one.

An addon's `database/*.sql` files and the `db.set` changes in its `database/*.json` files are `db` records too, keyed `database/<file>`.

<!-- TODO(docs): from the build lane's schema (games/f1_manager_24/std/schemas/db.json) and build/database.rs, volta.rs (cdd295669). The 25th-race crash is from one box run (notes/track.md, run 20261212-105002-track); update if the track lane finds the cause. -->

A `set` of `Laps` to `33` on `Races_Tracks` where `TrackID` is `2` gives a new career's Bahrain 33 laps:

![The circuit page of Bahrain in a new career: Laps 33, Race Distance 178.350 km](/screenshots/f1-manager-2024/db-bahrain-33-laps.png)

## When a record fails

Each record runs on its own, in a savepoint. A record that fails is undone and left out with a warning, and every other record still applies:

```text
yourname.monaco-tweaks/wet-monaco: its database change is left out: registry/db.json: sql[1]: statement 1: no such column: TemperatureMaximum
yourname.monaco-tweaks/monaco-laps: its database change is left out: registry/db.json: the set on Races_Tracks matches no row where {"TrackID":60}
```

The build's summary counts the rest: `database: 3 change(s) from yourname.monaco-tweaks`.

<!-- TODO(docs): the warning text is built from build/database.rs and volta.rs; replace both lines with real ones from a build on the box. -->

Records run in load order, and within an addon in the order of its record files and records. Two records that change the same value both run, and the later value stays.

## What SQL may do

SQL from an addon reads and changes the database's tables, nothing else. The launcher refuses:

- `ATTACH`, `DETACH` and `VACUUM INTO`;
- `BEGIN`, `COMMIT`, `SAVEPOINT` and the like: each record already has its own;
- every pragma but the ones that describe the schema, such as `table_info`, `index_list` and `foreign_key_check`;
- virtual tables;
- any function that isn't SQLite's own.

The game reads the database with SQLite 3.40.1. A record whose trigger, view, table or index has syntax from a newer version, such as `DELETE FROM t AS x` inside a trigger, would make a career the game can't open. The launcher then leaves out every database change of the addon, and of the addons that [require](/f1-manager-2024/addons/manifest) it, and offers no new career of their [career types](/f1-manager-2024/registries/career). Careers already saved still load. Play still starts, and the launcher tells the player to update the addon.

A refused statement fails its record.

## Size

A record can add rows freely. The launcher runs `VACUUM` after the records, and writes the changed database into the game's package at any size.

## Finding tables

`Volta` has 317 tables, such as `Races_Tracks`, `Races_Templates`, `Teams`, `Staff_BasicData` and `Staff_DriverData`. A career's database has the same tables, and the [DB Editor](/f1-manager-2024/guide/db-editor)'s **All tables** shows them with their columns.
