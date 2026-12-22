---
title: Profiles
description: Create, switch, rename, duplicate and delete profiles, each with its own addons, mods, tracks, settings and saves.
---

# Profiles

Use a profile to keep a whole setup together: which addons are on, their load order and every addon setting. When you want to swap setups, switch profiles. Each one keeps its own saves.

**Settings > General > Use profiles** hides everything on this page and keeps the active profile. See [Settings](/using/settings#general).

To play F1 25 exactly as shipped, choose `vanilla`, the built-in profile with nothing installed. You can't edit it. Every modded profile includes the [built-in addons](/using/addons#built-in-addons), SwoftyMod and the Simplified Importer.

## Create a profile

1. Open **Library**.
2. Select the profile picker at the left of the **Library** bar, then **New profile**.
3. Type a name using letters, digits, `-` and `_`. A name another profile has, in any capitals, is taken.
4. Select **Create**.

Your new profile lists [every installed addon](/using/addons#add-an-addon-to-a-profile), turned off, and the built-in addons. To fill out your setup, turn addons on on the [Addons](/using/addons) page, install more from the [Addon Browser](/using/addon-browser) and convert mods in the [Simplified Importer](/using/mods).

## Switch profile

Select the profile picker at the left of the **Library** bar and choose a profile. The picker shows the active profile's name and lists every profile. You can't pick another profile while F1 25 runs or starts.

When you press **Play**, the launcher uses your active profile.

## Rename or duplicate

To change a profile's name or make a copy of its setup, pick it, then open the profile picker in the **Library** bar again. The picker's actions work on the active profile:

- **Rename** followed by the profile's name renames it. Close F1 25 first: you can't rename a profile while the game is running.
- **Duplicate** followed by the profile's name copies it into a new profile with the same content.

The picker doesn't offer either on `vanilla`, because that profile cannot be changed.

## Delete a profile

1. Pick the profile in the profile picker of the **Library** bar.
2. Open the picker again and select **Delete** followed by the profile's name.
3. Read the confirmation, then select **Delete profile**.

Deleting a profile removes its choice of addons, their settings, its build cache and its saves. Installed addons stay in the **Addons** view, and other profiles don't change. You can't undo it.

- **The active profile:** the launcher switches to another profile first and names it in the confirmation. It picks `default` if that profile exists, otherwise the first remaining profile in alphabetical order.
- **Your only profile:** you can't delete it, so the picker doesn't offer **Delete**. Create another profile first.
- **`vanilla`:** it's built in, so the picker doesn't offer **Delete**.
- **While F1 25 runs:** close the game first. A profile that's still installed in the game folder after a crash or `swofty apply` can't be deleted until you [restore the game](/using/profiles-and-restoring).

From the command line, use `swofty profile delete <name>`. It asks before deleting; add `--yes` to skip the question. `swofty profile list` shows every profile and marks the active one.

## Next

- [Addons](/using/addons) and [Mods and tracks](/using/mods): fill out a profile.
- [In-game addon settings](/using/swofty-mod): change a profile's settings while you play.
- [Restoring the game](/using/profiles-and-restoring): put every game file back to stock.
