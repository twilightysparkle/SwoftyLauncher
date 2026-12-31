---
title: Windows
description: Set up Swofty Launcher on Windows, point it at the game and launch your first modded session.
---

# Windows

## 1. Install the launcher

Follow [Installation](/guide/installation) to install the launcher with the installer or by hand.

## 2. Open it and find the game

1. Make sure you have F1 25 installed with Steam.
2. Open **Swofty Launcher** from the Start menu, or `bin\swofty-launcher.exe` in the install folder.

Watch the line under the game's name in the top bar: it reads **Looking…** while the launcher looks for the game, then **Steam**, **EA app** or **Folder** when it finds it. **Not found** means it didn't.

### If the game is not found

If the launcher can't find the game, you'll see **F1 25 not found** next to the cover art and a **Locate game** button. To point it to your installation:

1. Select **Locate game**.
2. Type the F1 25 folder's path, or select **Browse…** and choose it. It's the folder with `F1_25.exe`, usually `...\steamapps\common\F1 25` or `C:\Program Files\EA Games\F1 25`.
3. Select **Add and play this copy**.

With F1 25 on both Steam and the EA app, select the game name next to the cover art to pick the copy **Play** uses. See [Steam and EA app copies](/using/game-copies).

## 3. Play

1. [Install your addons](/using/addons) and [mods](/using/mods), then pick a [profile](/using/profiles).
2. Press **Play**.
3. On your first Play, the launcher opens a one-time setup. Say whether your game folder holds mods Swofty didn't add, then select **I understand**. If you said no on a Steam copy, the launcher checks the game files against Steam's own list at launch and goes straight on. Otherwise select **Verify game files in Steam**, wait for Steam to finish, then select **I've verified, continue**. On the EA app copy, repair the game in the EA app instead.
4. **Play** launches straight away, since you accepted the **Swofty Launcher EULA** when the launcher first opened. For why modded play runs offline, see [Offline play](/reference/safety).
5. The first launch after the setup can take 5 to 8 minutes. Don't press Play in Steam or the EA app while it runs.

You'll see **Launching…** on the button, then **Stop** while the game runs. While Swofty builds your mods or copies them into the game folder, the button shows **Building…** and the bar beside it shows how far it got. **Cancel** stops the build after the file it is on and puts the game files back; your profile and addons stay as they are, and the next Play builds again. Addons in a running build can't be updated or removed until it finishes. If Steam is closed, the launcher starts it and waits for it to sign in first; see [Steam](/reference/launch#steam). When you want to play vanilla, launch through Steam as usual.

To follow the logs as you play, select the arrow next to **Play** and choose **Play with console**, or run `swofty run` from a terminal.

If a launch stops because a drive is full, free up space on the drive it names and press **Play** again; **Settings > Storage** shows what takes the room.

## If the mods don't load

An antivirus such as Windows Defender can delete, quarantine or block the launcher's `version.dll` and its other DLLs, and F1 25 would then run without mods.

- Before the game starts, the launcher checks that the files it put in the game folder are still there. If one is missing or changed, F1 25 is not started: the game folder goes back to vanilla and a **Your antivirus removed mod files** dialog names the files.
- When a file the launcher built for the game folder, such as a rebuilt `pitstop_24.erp`, disappears from its data folder before it is put in the game folder, **Play** names that file, says an antivirus most likely removed it, and leaves the game folder unchanged. Allow the launcher's data folder in the antivirus, then press **Play** again. It does not ask you to verify the game files.
- When `swofty.exe` is gone from the launcher's `bin` folder, **Play** shows **Could not launch F1 25** with how to restore it from quarantine, which folder to exclude, and to reinstall the launcher if it isn't there.
- When `swofty.exe` crashes before it writes why, **Play** says **the swofty command crashed** with its exit code, such as `0xc0000005`, and to reinstall the launcher with the [installer](/guide/installation#install-with-the-installer). Your addons and settings are kept.
- On the EA app copy, the launcher checks offline play's `EAAntiCheat.GameServiceLauncher.exe` in the game folder 2 seconds after placing it, before it sends the EA app the launch link. If the file is gone, the EA app is not asked to start F1 25 and starts no repair: the game folder goes back to vanilla and a **Your antivirus blocked a Swofty program** dialog names the file and the folder to exclude. The same dialog ends the wait at once when the EA app logs that it can't find that file after the link.
- The launcher keeps checking that file every second until F1 25 starts. If it stays gone for 60 seconds, the wait ends, EA's file is put back and a **Your antivirus may have removed a Swofty program** dialog says what to do. An antivirus is the likely cause, not a certain one: an EA app repair or update, or a cleanup or security program, can remove the file too. When EA's file could not be put back, the dialog says to repair F1 25 in the EA app. Add an exclusion for the Swofty data folder too (`%LOCALAPPDATA%\Swofty`, or where you moved it). `state\wrapper-run.log` gives the time the file vanished.
- When `f1op_stub.exe` alone is gone from `%LOCALAPPDATA%\Swofty\extensions\offline-play`, **Play** downloads it again, and `state\wrapper-run.log` says an antivirus most likely removed it, what to restore and what to exclude.
- When `bin\simplified-helper.exe` is gone from Simplified for Swofty's folder, **Play** downloads and installs Simplified for Swofty again. When the helper program of another addon that adds database rows, such as drivers, is gone, F1 25 is not started: the message names the program and the addon's folder. Restore the program from the antivirus's quarantine and allow that folder, or turn the addon off. Without the helper of any other addon, the game is built without what that addon adds, and a warning names the program.
- When the launcher's own `loader` folder is gone from its install, F1 25 is not started and a **Swofty Launcher's loader folder is missing** dialog says to reinstall the launcher. Your addons and settings are kept.
- Once the game runs, the launcher checks that the mods loaded. If they did not, a **Mods did not load** dialog appears, and the game keeps running without mods.

To fix it:

1. Close F1 25 if it is running.
2. Open **Windows Security** > **Virus & threat protection** > **Protection history** and restore the files the dialog names. With another antivirus program, look in its own quarantine or security history, restore the files and exclude the launcher folder and `%LOCALAPPDATA%\Swofty`.
3. Add exclusions for the game folder and the launcher folder (`%LOCALAPPDATA%\Programs\SwoftyLauncher`). McAfee drops an exclusion when the file changes, so after a launcher update the block can come back: exclude the folder if McAfee lets you, or report the false alarm to McAfee.
4. Press **Play** again.

### If version.dll stays in the game folder but doesn't load

When the mods did not load and `version.dll` is still in the game folder, the launcher checks what kept it out of the game:

- which `version.dll` the running game loaded, and from which folder
- the DLL load policies on `F1_25.exe`, such as Exploit protection's Code integrity guard
- Exploit protection's program settings for `F1_25.exe` (`MitigationOptions`, `MitigationAuditOptions` or `EAFModules` under its Image File Execution Options)
- the compatibility settings on `F1_25.exe` (its **Compatibility** tab, for you and for all users), and the compatibility shims Windows loaded into the game (`AcLayers.dll` and the like)
- the compatibility settings on the programs that start the game (`EADesktop.exe`, `EALauncher.exe`, `swofty-launcher.exe` and the offline play stub), and the compatibility shims in the running EA app. When the game has shims and `F1_25.exe` has no setting, the advice names the program they came from
- whether `version.dll` is listed under KnownDLLs, and whether Smart App Control is on
- Code Integrity and Microsoft Defender events since the game started
- the antivirus registered with Windows, and programs that hook into games, such as Medal or RivaTuner, among the game's modules

When the loader runs but the game can't create its log in the game folder, the log is in `state\loader-fallback.log` in the data folder instead. The crash report and its minidump go to `state\` there too, as `crash-<time>.txt` and `crash-<time>.dmp`, and the `[crash] crash report` line in the log names the full path. The session then counts the mods as loaded, and its `[warning]` line in `state\wrapper-run.log` says what to do.

The **Mods did not load** dialog then names what it found and its fix, for example turning off Smart App Control, removing the Exploit protection settings for `F1_25.exe`, unticking its **Compatibility** tab, or the DLL protection of an antivirus other than Microsoft Defender, by name. When nothing it found explains it, the dialog says so, names any program hooked into the game to close first, and offers **Send Logs to Developers** and **Join the support Discord**. When Windows doesn't let the launcher look inside the game and no antivirus other than Microsoft Defender is on, the dialog says that instead of naming an antivirus. The details are under `[loader]` in `state\wrapper-run.log`, which [Send Logs](/using/send-logs) includes.

## If Windows blocks the launcher

Smart App Control on Windows 11, and app control policies on work or school PCs, block programs that aren't code-signed. The launcher's programs aren't code-signed. When Windows blocks one as you press **Play**, a **Could not launch F1 25** notification names the program, such as `swofty.exe`, and the error code. When it blocks one later in the launch, a **Windows blocked a Swofty program** dialog does the same, and F1 25 is not started.

| Error | Blocked by |
|---|---|
| 4551, 577 | Smart App Control or an app control policy |
| 4556 to 4559, 4580 to 4582 | Smart App Control |
| 1260, 786 | A Windows policy set by whoever manages the PC |
| 225, 226 | An antivirus, see [If the mods don't load](#if-the-mods-don-t-load) |

When Smart App Control blocks a Swofty file inside F1 25, Windows shows an **F1_25.exe - Bad Image** message that names the file, such as `swofty_core.dll`, with error status `0xc0e90002`. The fix is the same.

Smart App Control has no exceptions for single apps. To use the launcher, turn it off:

1. Open **Windows Security** > **App & browser control** > **Smart App Control settings**.
2. Select **Off**.
3. Press **Play** again.

On Windows 11 25H2 and 26H2, and 24H2 build 26100.8116 or later, with current updates, Smart App Control can be turned back on in the same **Smart App Control settings** page without resetting Windows. Older builds can only turn it back on by resetting Windows. Microsoft Defender Antivirus keeps protecting the PC with it off. To keep Smart App Control on, play F1 25 from Steam, without mods.

If Smart App Control is already off, a policy set by whoever manages the PC blocked the program. They can allow the launcher folder and the game folder.

## If your game files aren't the ones Steam installed

Before a modded session builds anything, the launcher checks the game against Steam's record of the files it installed. If a file was changed outside the launcher, for example by another mod tool or a manual install, F1 25 is not started and a **Your game files have been edited** modal says how many files changed, names the first six, and lists the fix. A DLL other than `steam_api64.dll` that differs from Steam's copy, such as an FSR 4, DLSS or VR runtime drop-in, doesn't stop the launch; a missing one does.

To fix it:

1. Select **Verify game files in Steam** in the modal. Steam checks F1 25 and puts its own copies back. In Steam, it's under right-click F1 25 → **Properties** → **Installed Files** → **Verify integrity of game files**.
2. When Steam has finished, press **Play** again.

The next launch checks the game again and continues once it matches Steam's copy.

## If an addon needs a newer F1 25

Addons are made for the latest F1 25 update. When an addon's changes don't apply to an older F1 25, F1 25 is not started and a strip across the top of the page names the addon, your F1 25 version and the version it needs. Update F1 25 in Steam or the EA app, then press **Play** again. The original error is in the launch log, under **View log**.

## If a program is set to run as administrator

On the EA app copy, **Play** stops with **A program is set to run as administrator** when `EALauncher.exe`, `EADesktop.exe`, `F1_25.exe` or `EAAntiCheat.GameServiceLauncher.exe` is set to **Run this program as an administrator**. The dialog names each file. Right-click it, open **Properties > Compatibility**, untick **Run this program as an administrator**, and untick it under **Change settings for all users** too. Then press **Play** again. For `F1_25.exe` and `EAAntiCheat.GameServiceLauncher.exe`, running Swofty Launcher as administrator doesn't help. See [Programs set to run as administrator](/using/game-copies#programs-set-to-run-as-administrator).

## If the game closes as it starts

F1 25 runs one copy at a time. A copy started while another runs closes itself before its window opens.

- If F1 25 is already running when you press **Play**, or is started from Steam or a shortcut while the launcher gets ready, the modded copy is not started and an **F1 25 is already running** dialog appears.
- If the modded copy closes itself as it starts, an **F1 25 was opened twice** dialog appears when another copy was running, and **F1 25 closed as it started** when none was.

To fix it:

1. Close F1 25, and check in Task Manager that no `F1_25.exe` is left.
2. Press **Play** in the launcher, and don't start F1 25 from Steam until the session ends.

## If the game crashes

When a session ends in a crash, the launcher opens an **F1 25 crashed** screen with the cause and its fix when it recognises one, or **Send Logs to Developers** and the support Discord when it doesn't. See [When F1 25 crashes](/using/send-logs#when-f1-25-crashes).

The session puts the game folder back to vanilla when the game exits, crash or not. If the launcher was closed first, it puts the folder back the next time it starts. See [Restoring the game](/using/profiles-and-restoring).

To read a summary of your last session, run `swofty logs`. You'll find the logs in `$DATA\sessions\<id>`.

## Next

- [Using the launcher](/using/): addons, mods, profiles and in-game settings.
- [Launching the game](/reference/launch): logs and what a session does.
