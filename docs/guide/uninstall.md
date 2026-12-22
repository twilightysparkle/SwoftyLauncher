---
title: Uninstalling
description: Remove Swofty Launcher, its changes to the game folder, its shortcuts and its data.
---

# Uninstalling

Steam's **Verify integrity of game files** and reinstalling a game from Steam or Epic leave the launcher's additions in place: F1 Manager 2024 keeps its addon paks in `%LOCALAPPDATA%\F1Manager24\Saved\Paks`, outside the game folder. Remove them with `swofty uninstall` before you delete the launcher or its data folder:

1. Close F1 25, F1 Manager 2024 and Overcooked 2.
2. Run `swofty uninstall`. It runs the restore for every game the launcher changed (F1 25, F1 Manager 2024 on Steam and Epic, Overcooked 2), removes the `zzzz_swofty_*` paks, the Swofty intro and the native files (`version.dll`, `swofty`) and leaves your saves. If it reports files it couldn't restore, resolve those before you continue. See [Restoring the game](/using/profiles-and-restoring).
3. On Linux, open F1 25 → **Properties** → **General** in Steam and clear F1 25's **Launch options**. If you played Overcooked 2 with the launcher, run `swofty --game overcooked_2 play --remove-steam-option`, or press **Remove** in **Settings → Advanced**, to take the launcher out of Overcooked 2's launch options. If the launcher is already gone, Overcooked 2's launch option still starts the game, without addons; clear it in Overcooked 2's **Properties** in Steam.
4. If you used the installer, delete its shortcuts: **Swofty Launcher** in the Start menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Swofty Launcher.lnk`) and on the desktop on Windows, or `~/.local/share/applications/net.swofty.ModLauncher.desktop` and the desktop copy on Linux.
5. Copy out anything you want to keep, then delete the [install folder](/guide/installation#the-install-folder) and the [data folder](/guide/installation#where-your-files-are-stored). Deleting the data folder removes your installed addons, mods, profiles, backups and any saves stored there.
