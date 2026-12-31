---
title: Send your logs to the developers
description: Send the launcher and game logs to the Swofty Launcher developers in one click, with your Discord username and what went wrong.
---

# Send your logs to the developers

When something goes wrong, you can send your logs to the developers straight from the launcher.

1. Select the **Send logs** icon in the top bar, to the right of **Play**. Its tooltip reads **Send Logs to Developers**.
2. Enter your Discord username. The developers use it to reply to you.
3. Under **What went wrong?**, describe what happened and what you were doing when it went wrong, in 10 to 1000 characters.
4. Select **Send**. Until both fields are filled in, **Send** is greyed out and a hint under each field says what's missing.

When your data folder has no launch log and no game session of F1 25 or Overcooked 2, the dialog warns: **We don't see a game launch in your logs yet. Press Play and reproduce the problem first, then send logs.** You can still send, and `summary.txt` then says that no game session was found.

The dialog shows the progress, then **Sent — thanks!**. If the logs could not be sent, it shows the reason, such as no connection to Discord or the HTTP status Discord returned, and **Try again**. The launcher remembers your username for next time.

## When F1 25 crashes

When a game session ends in a crash, the launcher opens a full-window **F1 25 crashed** screen. It reads what the game left behind: the session's `loader.log`, the crash report and the files in the game folder.

- When it recognises the crash, the screen names the cause and the steps to fix it, with **Send Logs to Developers** and **Got it**.
- When it doesn't, the screen says **We couldn't tell why it crashed**, with **Send Logs to Developers**, **Join the support Discord** and **Close**.

| Cause | What the launcher looks for |
|---|---|
| F1 25 needs more free space | F1 25's own **Insufficient Storage** dialog before it closed. The screen names the drive, the space F1 25 needs there and how much to free |
| Windows blocked Swofty's files from loading | Exit code `0xc0e90002`, from Smart App Control or an app control policy |
| F1 25's game memory filled up | `Ne heap error 0xc` in the `GAME_DEFAULT` heap. The screen names the imported tracks on in the profile, Sepang first, and the number of Classic Seasons years. The step to turn a track off says that a career whose next round is at that track needs the round changed with the Career Mode Editor first |
| F1 25's smoke, spray and spark memory filled up | `Ne heap error 0xc` in the `PARAMETER_STUDIO` heap. It comes seconds after a race restart or the second or third race start in one run of the game. The step is to leave to the main menu instead of restarting the session, and to restart F1 25 every few races. The launcher gives this heap 512 MiB (768 MiB in a multiplayer room), and F1 25's error text prints `HeapSize` as half of that |
| Windows ran out of memory | `Ne heap error 0x58` or `0x5`, or an `allocateAligned` / `useAddressSpace` failure: RAM and the page file are used up. Also a graphics heap the game was refused (`0x8007000e`) with less than 1 GB of the commit limit left, or with 90% or more of it in use, unless the log shows the graphics card over its budget. When the drive with the page file is too full for it to grow, the first step names that drive |
| F1 25 stopped responding | The game ended with `0xcfffffff` while Windows had 90% or more of its commit limit in use, and nothing else in the log explains the freeze. The screen says that memory may be the reason, not that it is |
| F1 25 froze in frame generation and closed itself | F1 25's own 30-second hang watchdog closed the game, and the crash report shows the thread that presents its frames waiting in AMD's frame generation (`amd_fidelityfx_dx12.dll`). The steps are to turn Frame Generation off and restart F1 25, and, only when the log shows a shortage, to lower Texture Quality or close other programs. After a graphics driver error just before the freeze, the steps for the driver are listed too. When F1 25 renders on an AMD graphics card, the screen says that turning Frame Generation off may not help |
| F1 25 froze and closed itself, probably because of NVIDIA Smooth Motion | F1 25's own hang watchdog closed the game. The crash report shows a thread of Smooth Motion (`nvp.pacer_0`) stopped while it changed the game's window, and another thread waiting in Smooth Motion's library (`NvPresent64.dll`) |
| F1 25 froze and closed itself | F1 25's own 30-second hang watchdog closed the game. The screen names an addon that kept the game busy while it froze, a graphics driver error just before it, and graphics mods in the game folder. It adds how full Windows' memory was when that was 90% or more |
| Manual Pit Lane crashed F1 25 in the pit lane | A crash in F1 25's code just as Manual Pit Lane (`kizi.pitlane`) kept control of the car or read a garbage control mode for it, as happens on Return to Garage or a flashback in the pit lane |
| F1 25 crashed right after Terminal Damage tore a wheel off your car | A crash in F1 25's code at one of its three tyre curve reads (`F1_25.exe+0x2e7e5ec`, `0x2e7e9f4` or `0x2e7ec21` on the current Steam build, `0x2e7c05c`, `0x2e7c464` or `0x2e7c691` on the KB build, `0x2e6fc5c`, `0x2e70064` or `0x2e70291` on EA 1.0.141, `0x2e721ec`, `0x2e725f4` or `0x2e72821` on EA 1.0.145), less than a second after Terminal Damage's `[td-probe] suspension: your car <wheel> wheel torn off` line. The screen says to turn off Terminal Damage's **Suspension damage from hits (experimental)** and **Suspension damage for AI cars (experimental)** options, or Terminal Damage itself, on the Addons page, then press Play |
| F1 25 crashed in its own tyre wear estimate | A crash at one of the same tyre curve reads with no Terminal Damage wheel line in the second before it: the game's tyre wear estimate for a car read a key that is not a number. The screen says it is a fault in the game that no setting fixes, and points to **Send Logs to Developers** |
| F1 25 crashed in its own animation code after Terminal Damage tore a wheel off your car | A crash at one of the keyframe sampler reads below less than 10 seconds after Terminal Damage's `[td-probe] suspension: your car <wheel> wheel torn off` line. The screen says the fault is in the game's code, points to **Send Logs to Developers**, and says to turn off Terminal Damage's **Suspension damage from hits (experimental)** and **Suspension damage for AI cars (experimental)** options on the Addons page if it happens again |
| F1 25 crashed in its own animation code | A crash at one of the game's keyframe sampler reads (`F1_25.exe+0x3a3d54b`, `0x3a3e1a2`, `0x3a3e5ff`, `0x3a3bfaa`, `0x3a3c5da` or `0x3a3cc48` on the current Steam build, `0x3a3af7b`, `0x3a3bbd2`, `0x3a3c02f`, `0x3a399da`, `0x3a3a00a` or `0x3a3a678` on the KB build, `0x3a27f9b`, `0x3a28bf2`, `0x3a2904f`, `0x3a269fa`, `0x3a2702a` or `0x3a27698` on EA 1.0.141, `0x3a2a56b`, `0x3a2b1c2`, `0x3a2b61f`, `0x3a28fca`, `0x3a295fa` or `0x3a29c68` on EA 1.0.145) with no Terminal Damage wheel line in the 10 seconds before it: an animation clip or animation packet was sampled at a time that is not a finite number. The screen says it is a fault in the game that no setting fixes, and points to **Send Logs to Developers** |
| A track's AI data crashed F1 25 as the session started | A crash in F1 25's code reading `0x88` at `F1_25.exe+0x679e34`, with `0x60cdeb` and `0x6015c0` the next two frames (`0x679df4`, `0x60cdab` and `0x601580` on the KB build): the game put the AI cars on a racing line it had not loaded. The screen names the track of the session from the core's `[apply] facts` line, says to turn it off, and lists the AI data rules for its author |
| A track's marshal lights crashed F1 25 as the session started | A crash in F1 25's code writing `0x34` at `F1_25.exe+0x2c794d2` on the current Steam build (`0x2c76f42` on the KB build, `0x2c6ac92` on EA 1.0.141, `0x2c6d222` on EA 1.0.145), at the start of the session after the first one on a track or at its restart: the game erased the track's first marshal light, which is in no marshal light zone, and read before its light list. The screen names the track of the session from the core's `[apply] facts` line, says to turn it off, and asks its author for a marshal light zone over every part of the lap that has marshal lights |
| F1 25 + 26 Aggressive AI (Alternate) 3.0.0 crashed F1 25 while a session loaded | Version 3.0.0 of F1 25 + 26 Aggressive AI (Alternate) (`kizi.f1-25-more-aggresive-ai-2`) on in the profile, and a crash in or called from one of the three game functions that load its track files. The screen says to uninstall the addon and install it again from Discover, or to turn it off |
| Skip Cutscenes (up to 1.9.4) crashed F1 25 version 1.0.145 | Skip Cutscenes (`dromodf.skip-cutscenes`) up to version 1.9.4 on in the profile, the game exe is the 1.0.145 build (size and PE timestamp), and the crash is in `skip_cutscenes.dll` or the loader log says `vtable not found`. The screen says to turn it off on the Addons page until its author releases an update |
| Your career uses a track or season that is off | A crash in F1 25's code whose nearest named function on the stack is `Sess_Loader_SetupTrackAssets`, at most 10 seconds after `career.loaded` with no `career.unloaded` between, while a track or season addon is installed but off in the profile. The screen names the addon when one is off, and lists them all when several are |
| F1 25 left the race weekend for Team HQ as it opened | The core's `[career] session ended <N> ms after start (StateSession exited; the career hub opened <M> ms after start)` line, then a crash in F1 25's code reading `0x9c58` at `Game_Read_OverridesCarMonitorMaximisedConfig_2+0xe6c` (`fn base+0x1f8aff0+0xe6c` on the current Steam build). The screen names the round and, when the `[career] hub opened` line names it, the calendar item the check put first, such as a season break over the race weekend |
| F1 25 crashed loading a texture, or made a graphics call Windows rejected, with an add-on texture named | The crash is in the game's texture upload or is `DXGI_ERROR_INVALID_CALL` (`0x887a0001`). An enabled add-on's texture with fewer bytes than its header needs is named as the very likely cause, and Play warns about it (on the first read of an add-on, possibly after the game has started). Play leaves such a texture out where another complete copy exists, another add-on's or the game's own, and says which one, with the car it is on; the rest of the add-on stays in. Arrays, cube maps, volumes and uncompressed textures are only warned about. A whole texture with an old stream descriptor is only a possible cause: it is logged, with no warning |
| F1 25 made a graphics call Windows rejected | `0x887a0001` with no incomplete texture found: the game or an addon made an invalid call, which is not a sign of a failing graphics card |
| Your graphics driver stopped responding | `DXGI_ERROR_DEVICE_REMOVED` (`0x887a0005`) in the crash. When Swofty's in-game overlay drew just before, the screen names the addons it drew for. It also names full car packs on at once that replace each other's cars, and frame generation when it is on |
| F1 25 ran out of graphics memory | `E_OUTOFMEMORY` (`0x8007000e`) in the crash |
| An addon stopped F1 25 from starting | A crash in F1 25's own code before its window opened and before the game made a DXGI factory or a D3D12 device, while an addon on in the profile puts its own `game.dat` or `game.daf`, the files that hold F1 25's packed game data. The screen names the addon and says to turn it off, and, for an addon made for another F1 game, such as one with a `2020_asset_groups` folder, to remove it |
| F1 25 probably crashed because two kinds of frame generation were on | A crash in NVIDIA's Streamline code (`sl.common.dll` and others) with `NvPresent64.dll` and `sl.dlss_g.dll` on the crashing stack, and frame generation on in F1 25's graphics settings |
| A program that hooks into games | The crash in RivaTuner Statistics Server, Windhawk, Medal, Discord's overlay, OBS Studio's game capture, the NVIDIA app's overlay, the Steam overlay, Special K, or Windows' force feedback driver for a wheel (`pid.dll`). With no unhandled exception and no crash report, the last exception the mod loader saw counts when the game's exit code matches it |
| Graphics mods in the game folder | ReShade, OptiScaler, Special K or an ASI loader in the game folder, and a crash in graphics code, or a crash before the game's window opened once the game made a DXGI factory or a D3D12 device, or on the thread where Swofty's core made its own. A crash before either doesn't name them |
| A crash in the graphics driver | The crash in an NVIDIA, AMD or Intel driver DLL |
| A crash in frame generation | The crash in DLSS Frame Generation or XeSS frame generation |

Under Wine or Proton, the graphics driver, graphics memory and Windows memory checks are skipped.

A session that ended without a crash opens the same screen for a known problem too. Among them:

| Cause | What the launcher looks for |
|---|---|
| Your addons' team logos were not built | `team.logo: the game can't create files in swofty/addons/swofty.logos/ (error N)`: F1 25 couldn't write the team logo archives, and the logos and badges addons add were missing. The screen names the folder and the Windows error, and says to run Swofty Launcher as administrator, or, when the launcher already runs as administrator, to move F1 25 to a folder outside Program Files. `state/wrapper-run.log` gets a `[warning] known problem logos_not_built: ...` line |
| F1 25 could not save your profile | `[saves] profile save: writing back the kept save containers failed with code N`: the game failed the save and showed its corrupted save prompt. With an older mod loader's `[saves] put back ReplayHighlights_ReplayHighlights` line in the same log, the race highlights had gone into the profile save and made it too big to write; the screen says to update Swofty Launcher. It also says that Continue Without Saving and Cancel on the prompt both leave the save file as it is, and that only the progress since the last save that worked is not kept. `state/wrapper-run.log` gets a `[warning] known problem profile_not_saved: ...` line |
| RivaTuner Statistics Server kept the overlay off | `[overlay] off: RTSSHooks64.dll ... overlay addons (on_paint is unavailable)` with an addon that draws over the game on: RivaTuner Statistics Server (it comes with MSI Afterburner) was running, so nothing drew over the game. The screen names the addons and says to exit RivaTuner Statistics Server and MSI Afterburner from the system tray, then press Play. `state/wrapper-run.log` gets a `[warning] known problem overlay_rtss: ...` line |
| Some of your addons can't run together | `[core] addon X.dll dropped: it conflicts with another addon`: two addons change the same place in F1 25's code, and the mod loader left out the code changes of both. The screen names the addons and says to keep only one of them on. With one addon named, its title is **X did not fully work in this session**. It shows once per set of addons, and again when the set changes. `state/wrapper-run.log` gets a `[warning] known problem addons_dropped: ...` line after each such session |
| Your career is stuck at the start of a race weekend | The session's last Team HQ weekend line is `[career] weekend already started, session never ran: round N/M, ...`, with no `StateLoadSession` after it: the career was saved inside a race weekend before any session of it ran. The screen names the round and the track and points to **Restore** on the Career saves page. A session that then hit F1 25's error on closing shows this instead of **F1 25 hit an error as it closed**. `state/wrapper-run.log` gets a `known problem stuck_weekend: ...` line |
| Your career has no race dates left | The same weekend line in round 2 or later, followed by a running `StartSeason` item in the core's `[career] Team HQ calendar` list: the season has rounds left but the game has no date for them. The screen says to keep the save and ask in the support forum, because an earlier save of the season will most likely not help. The `state/wrapper-run.log` line is `known problem stuck_weekend: ...` as above |

A game that stopped itself with exit code `0xc0000409`, `0xc0000602` or `0xc0000417` (a fast-fail) shows as a crash. The screen and the **Crash** section of `summary.txt` say it in one sentence, with the last lines of the session's `loader.log` when no crash report was written:

```text
Crash
No crash report was found (the game did not write one this session)
F1 25 stopped itself after detecting a corrupted stack or an invalid call (0xc0000409).
Last loader.log lines:
  [crash] crash log armed: fatal exceptions (first 16 in full, deduplicated by address), the top-level filter, ExitProcess hooked, TerminateProcess hooked
```

A session counts as a crash when it ended with a crash exit code, an exception the mod loader saw or F1 25's **Insufficient Storage** dialog, including a game the EA app started. A game that closes with another code, such as -1, shows as closed, not crashed. The screen opens by itself for a crash from the last 15 minutes. The strip across the top of the page and the game panel keep **Crashed** with the cause, and **What happened** opens the screen again. `state/wrapper-run.log` gets a `[crash] known problem <id>: <title>` line, or `[crash] no known problem matches this crash`.

### F1 25 freezes with a Thrustmaster wheel

If F1 25 freezes soon after a message that a device was unplugged, and you have a Thrustmaster wheel, the game is probably stuck in Thrustmaster's own software. We have seen this twice, both times in a multiplayer room. The launcher doesn't name this cause on its crash screen.

- Don't unplug the wheel or switch its mode while the game runs.
- Check the wheel's USB cable, and that its driver is up to date.

We don't know yet why Thrustmaster's software stops answering, so these steps may not prevent it. If it happens, [send your logs](#send-your-logs-to-the-developers) and say which wheel you have and whether it disconnected.

The report `game/stall-<time>.txt` of such a freeze has a line that starts with `thread N waits in Thrustmaster's own library (tm_api_lib_x64.dll)`.

### F1 25 freezes or crashes with NVIDIA Smooth Motion

Smooth Motion is a setting in the NVIDIA app that adds frames to a game. We have seen two problems with it:

- **F1 25 crashes as it starts.** This happened in every start we have logs of with both Smooth Motion and F1 25's own Frame Generation on. Turn off one of the two.
- **F1 25 freezes, then closes.** This happened with Frame Generation off in F1 25's settings. One of these freezes began as the game was minimised. Turn off Smooth Motion for F1 25 in the NVIDIA app.

Smooth Motion is the probable cause, not a proven one. If F1 25 still freezes with it off, [send your logs](#send-your-logs-to-the-developers).

The report `game/stall-<time>.txt` of such a freeze has a line that says a thread `presents for NVIDIA Smooth Motion`.

## Send the zip yourself

The launcher keeps a copy of the zip in `$DATA/logs/`, the newest 10. To send it to someone else, such as the author of a track or a mod:

1. Send your logs as above. The zip is kept whether or not they were sent.
2. Under the result, select **Click here to open them in File Explorer** (on Linux, **in your file manager**). The folder opens with the zip selected.
3. Drag the zip into Discord or a message.

On Linux, the launcher asks your file manager to select the zip over D-Bus (`org.freedesktop.FileManager1`). Without one that answers, it opens the `logs` folder.

## What gets sent

The logs go to the developers' Discord as one zip file, `swofty-logs-<username>-<time>.zip`. A large zip goes in several parts.

| In the zip | Contents |
|---|---|
| `summary.txt` | Your username and message, the launcher version, your operating system, CPU and memory (on Windows also the page file and the commit limit), the game's version and folder, where Overcooked 2 and F1 Manager 2024 are and when the launcher last started each, a line when no launch log or game session was found, an **Overcooked 2** section and an **F1 Manager 2024** section when the launcher ever kept anything for that game (see below), the addons on in the profile that draw over the game and, for each session, whether the overlay drew and which addons drew, a **Graphics and memory** section (each GPU's name, driver version and dedicated video memory, the PC's RAM and commit limit, and the newest per-minute line with RAM, commit, the game's working set and private memory, and video memory used against its budget, all from `loader.log`), a **Smoothness** section (for each loader log, how many minutes got each frame pacing verdict, the newest minute's pacing, presents, GPU, CPU, other processes and verdict lines, the roughest minute's pacing line and the newest display line; see [Frame pacing](/reference/std/logging#frame-pacing)), a summary of the latest crash report, the game files Windows keeps for you in `%LOCALAPPDATA%\VirtualStore` instead of the game folder, the summary and the per-minute pacing table of the latest performance report, and the active profile's addons by name: those on in load order, then the rest, each with its version, id, where it came from (built in, DB Editor, imported from which mod file, or installed) and the settings changed from their defaults |
| `crash/crash-<time>.txt`, `crash/crash-<time>.dmp` | The newest crash report the game wrote, from the game folder or from `state` in the data folder when the game couldn't write in its folder, and its minidump, when there is one. A report the loader logged but that was never saved is noted in the summary with the path from the log. The minidump is left out, noted in the summary, when it is too big for the zip |
| `crash/earlier/crash-<time>.txt`, `crash/dumps.txt` | Up to four crash reports before the newest, so a hang that follows an earlier crash still shows both, and a list of every report and minidump found with their sizes. Only the newest minidump is sent |
| `game/loader.log`, `game/perf.log` | The loader log and the performance report of the game that's running |
| `state/*.log` | The launcher's own logs, such as `launcher-run.log` and `wrapper-run.log`, `launcher-app.log` with each start of the launcher, whether it ran as administrator, what **Restart as administrator** did, each action in the launcher window that failed with its addon, files and error, any panic and any memory request that was refused, whether the running launcher can update itself with its path and the reason when it can't, each failed update check, each update installed or failed with its error, and the restart after it, and, for a game started through the EA app, whether the launcher and the EA app run as administrator, the moment the launch link is sent, every `F1_25.exe` or EAAntiCheat process that appears afterwards with how long it lived and its exit code, and what was seen when the wait for the game timed out, and `loader-fallback.log` and `perf-fallback.log`, the loader's log and the performance report when the game couldn't write in its folder |
| `ea-app/*.log` | On Windows, the last 256 KB of the four newest logs the EA app wrote in `%LOCALAPPDATA%\Electronic Arts\EA Desktop\Logs` and `%ProgramData%\EA Desktop\Logs` |
| `windows/application-events.txt` | On Windows, up to 40 entries from the last 24 hours of the Application event log that name the launcher, `F1_25.exe`, `F1Manager24.exe`, `Overcooked2.exe`, EAAntiCheat or the EA app, and up to 10 about crashes of Steam, such as Application Error and Windows Error Reporting entries. When the launcher sends the logs by itself because F1 25 was closed while it wasn't responding, it reads them again up to a minute after the game ended, as Windows writes its entry for a hang late |
| `sessions/<time>/` | The logs and small files of your three latest game sessions, such as `loader.log`, `perf.log`, `env.txt`, `exit_code` and `end.json` |
| `overcooked_2/sessions/<time>/` | Every file of your three latest Overcooked 2 sessions: `core.log`, `player.log`, `output.log`, `session.json`, `status.json`, and the commands and answers still in `inbox/` and `outbox/`, up to 20 of each. A `player.log` over 2 MB keeps its first 64 KB and its end |
| `overcooked_2/addons.json` | The Overcooked 2 addons installed, with their versions, the assemblies they lack and the ones on in `enabled.json`, in load order |
| `overcooked_2/levels.txt` | The folders of your saved and downloaded custom levels, each with its level's name and the size of its files |
| `f1_manager_24/sessions/<time>/` | Every file of your three latest F1 Manager 2024 sessions, such as `session.json` with the copy, the launcher version and the addons on |
| `f1_manager_24/addons.json` | The F1 Manager 2024 addons installed, with their versions, kinds, missing files and settings, and the ones on in `enabled.json`, in load order |
| `f1_manager_24/applied.json`, `f1_manager_24/applying.json` | The files the launcher keeps for the game, and the record of a Play, addon change or restore that stopped halfway |
| `f1_manager_24/logs/*.log` | The game's two newest Unreal logs, when there are any: the game as sold writes none. A log over 2 MB keeps its first 64 KB and its end |
| `f1_manager_24/crash/<report>/` | The newest crash report the game wrote in `Saved/Crashes`: `CrashContext.runtime-xml` and its other `.runtime-xml`, `.log` and `.txt` files, each cut to 256 KB, and its minidump when it is under 2 MB |
| `hud_customisation/hud_customisation.xml` | F1 25's HUD layout, from `My Games/F1 25` in your Documents folder (on Linux, the one in the game's Proton or Wine prefix), up to 1 MB; a bigger file or a link isn't sent. `summary.txt` says when there is none, why one wasn't sent, when it can't be read, and in which screen layouts the speed dials the game links together differ in visibility or opacity |
| `addons/<id>/helper.log` | Each addon helper's log |
| `addons.json` | The id, name, version, source, category, types, origin and experimental features of every installed addon, and each profile's addons with their names and settings |
| `conflicts.json` | From the active profile's last build: each pair of addons that change the same thing, which one wins, and the records, resources, files and text they both change |
| `config.json` | The launcher's settings |
| `game/career-editor/snapshot.json` | The Career Mode Editor's snapshot, when the game folder has one |

The **Overcooked 2** section of `summary.txt` comes before the F1 25 sections when Overcooked 2 ran last. It gives the copy Play uses, the newest session's start time, launcher, game build and core versions, the addons on, loaded and failed, whether the game reached the main menu, the inbox and outbox files not handled yet, the installed addons and saved levels, then the `core.log` lines a bug report needs: every warning and error, and every line about lobbies, hosting, joining and loads held for other players. It ends with the `[Swofty]` lines in `output.log`, the exceptions in `player.log` and a line for each earlier session.

The **F1 Manager 2024** section gives the copy Play uses, the newest session's start time, launcher, game folder and addons on, the files the launcher keeps for the game, a line when a Play, addon change or restore stopped halfway, whether the game's Steam API file is the original, the files in the game's pak folders, `Content/Paks` and `Saved/Paks`, that are neither the game's own nor the launcher's, a likely cause line when an old copy of the launcher's files is in `Content/Paks`, the installed addons, those on and any that can't be used, and the newest Unreal log with its last 40 error lines, or a line saying the game writes none. It ends with the newest crash report's name and time, how many reports `Saved/Crashes` holds, and the first line of its error message.

The logs can include folder paths, your hardware, and your installed mods and profiles. In folder paths in the text files, the name of your user folder is replaced with `<user>`, as are the user name variables in each session's `env.txt`. A UTF-16 text file goes as it is, and `summary.txt` says so. The minidump is binary and goes as the game wrote it, so it can hold the path with your name. Passwords, tokens and keys in `config.json`, in addon settings and in each session's `env.txt` are replaced with `[redacted]`. Each file is cut to its last 5 MB. A `loader.log` over 5 MB keeps its first 2.5 MB, up to 512 KB from its `stage: window` line, and its end. The whole zip holds at most 40 MB before compression.

## From the command line

```sh
swofty logs send --name <your Discord username> --message "What happened and what you were doing"
```

`--message` takes 10 to 1000 characters, and the command stops without it unless you add `--dry-run`. When your data folder has no launch log and no game session, the command warns first. The command keeps the zip in `$DATA/logs/` too and prints its path. To write the zip and list what it holds without sending it, add `--dry-run`. See [`swofty logs send`](/reference/cli#swofty-logs-send).

Builds from source don't include the developers' Discord address. There, the button reads **Save Logs**: it saves the zip to `$DATA/logs/` without sending it, then offers the same link to the zip. `swofty logs send` only works with `--dry-run`.
