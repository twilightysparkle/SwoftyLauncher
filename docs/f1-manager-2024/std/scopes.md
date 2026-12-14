---
title: Scopes
description: Records change the game, never a player's saves. db and track records reach new careers; existing careers keep their own database until the player changes it in the DB Editor.
---

# Scopes

Records change the game, never a player's saves. This is the standard library's isolation: turning an addon on or off never changes a career the player already has.

- **`db` records** change the game's own database. A new career copies that database when it starts, with the changes. A career that already exists keeps its own copy, in its save.
- **`track` records** fill a slot in the game. Their database rows, such as laps and length, reach new careers the same way.
- **The runtime registries**, such as `string`, `image` and `ui.element`, apply in game while the addon is on, in every career.
- **`when.career`** scopes a record to [career types](/f1-manager-2024/registries/career): a `db` record goes into that type's database only, and a runtime record applies only while a career of that type is active. `track` records take none and reach the stock database and every type's.

- **`when.track`** on a `db` record uses it only while an enabled addon registers a `track` record with that key (or its full `<addon id>/<key>`), or one of a list, so an addon can add a round for a custom track without depending on the addon that provides it. Without such an addon the record is left out silently. It combines with `when.career`: both must hold.

## The invariant

A career type only adds. With every career type on, the stock database that stock careers copy is byte for byte the one built without them, and a stock career started with them on matches one started with them off. A test in the build proves the first half.

To change a career in progress, the player uses the [DB Editor](/f1-manager-2024/guide/db-editor).

<!-- TODO(docs): STD.md plans a save scope (an opt-in for records that change saves) after 1.0; add it here when it exists. Confirm on the box which game modes read the game's database live (Grand Prix mode, Create a Season). -->
