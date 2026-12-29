---
title: Playing with the launcher
description: Pick F1 Manager 2024 in the game switcher in the top bar, install and turn on addons in the Library, and press Play. Play puts the addons in the game's Saved/Paks folder, where they stay until Remove addon files takes them out. The game folder is never changed, except for Swofty Std native's files while an addon that needs them is on.
---

# Playing with the launcher

## Picking the game

The game switcher is in the top bar, at the left of **Play**. Select it and pick the **F1 Manager 2024** card. Each card says **Found on this computer** or **Not found**.

With F1 Manager 2024 picked, the launcher has these tabs: **Home** with the news, **Library** with your F1 Manager 2024 addons, **DB Editor** for career saves (see [DB Editor](/f1-manager-2024/guide/db-editor)), **Discover** with the addons published for F1 Manager 2024, and **Donate**.

The game panel, which the switcher opens, shows the copy of F1 Manager 2024 **Play** starts under **Copy to launch**: **STEAM** or **EPIC**, and its folder. With more than one copy, select it and pick **Play this copy** on another.

## Library

**Library** is F1 25's Library, for F1 Manager 2024's addons: [profiles](/using/profiles) in the picker at the left of the **Library** bar, folders, search, the **Category**, **Type**, **Source** and **Sort** menus, filters, ticking several addons for bulk actions, and each addon's panel beside the list or under its row in a narrow window. The addons load in the order of the list. **Swofty Core**, the core that loads them, is first, under **Built In**, as F1 25's SwoftyMod is: always on, with its version, and **Open folder** for its folder in its panel's ⋯ menu. **Remove addon files** is in Settings: see [Remove addon files](#remove-addon-files). When the next build can't be made, a callout above the list and the Swofty Core's panel say why, under `Play won't start the game until this is fixed`. Select **Swofty Core** and turn off **Swofty startup intro** to restore the [original title sequence](/f1-manager-2024/registries/movie#the-swofty-startup-intro). While the game runs, `Applies when the game closes` says the changes you make wait for it to close.

With no addon installed, the list says `No addons yet` and `Find addons for F1 Manager 2024 in Discover, drop an addon's zip or folder on the launcher, or choose one with Install addon. They come on and load with the Swofty Core when you press Play.`, with **Open Discover**.

- **Install addon…**: **Choose a file…** for a zip, **Choose a folder…** for an addon folder. Dropping either on the launcher does the same. It needs a `swofty.json` whose `compat.game` is `"f1_manager_24"`. An F1 25 or Overcooked 2 addon is refused.
- **On and off**: the switch on each addon, or tick several and use the bar under the list.
- **Settings**: select an addon. Its panel's **Settings** has its options, with `Changes apply the next time the game starts`, or `Changes apply once Hello Weekend is on` while it is off. **Reset to defaults** shows once one is changed. The values are kept in `addon-data/<id>/options.json`. A change in the game's [**SWOFTY** menu](#the-swofty-menu) is saved there too: the game and the Library hold the same values.
- **Conflicts**: an addon that loses a [conflict](/f1-manager-2024/std/conflicts), or shares a track slot, says so on its row, such as `Its fastest lap banner is replaced by Hello Weekend's`, and its panel's **Conflicts** has the line with **Use this one**.
- **Open folder**: in the header, `$DATA/games/f1_manager_24/addons/`, which the line under the list names too.
- **Uninstall**, in an addon's menu: takes the addon out of every profile. Its data folder, `addon-data/<id>/`, stays. The launcher keeps your copy for 14 days in `$DATA/set-aside/replaced-addons/f1_manager_24/`, unless Discover has the same one to install again. It does the same when you install a file with other contents over an addon. To get a copy back, close the game and drop its folder on the launcher.

![The Library with Swofty Core under Built In and Hello Weekend selected: its Settings tab with Corner, Show the flag and Main menu button](/screenshots/f1-manager-2024/library-settings.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

<!-- TODO(docs): shot from the preview lane's shots sandbox on 8a0ac8e66 (proof/preview/docs/library-hello-weekend-settings.png), cropped below the top bar (its locked Multiplayer tab) and above the footer and the bottom bar. -->

### Profiles

Each profile keeps its own addons, their load order and their settings, as in F1 25. The first time the launcher reads your profiles, your addons and settings become the `default` profile, so nothing changes. Switching saves the profile you leave and puts the next one's addons and settings in place. The files in the game follow at the next Play, or once the game closes.

Turning off **Use profiles** in [Settings](/using/settings#general) hides the profiles here too: the Library works on the active profile, or on `default` while `vanilla` is active, as for F1 25.

`vanilla` is built in: it plays F1 Manager 2024 without addons, with nothing of the launcher's in the game, not even the startup intro. Its addons can't be turned on: switch to another profile first.

The profiles are in `$DATA/games/f1_manager_24/profiles/<name>.json` and the active one in `profile.json`. The active profile's addons are also `enabled.json` and its settings each addon's `addon-data/<id>/options.json`, which the build reads.

The command line does the same:

```sh
swofty --game f1_manager_24 addons list
swofty --game f1_manager_24 addons install ./weekend-box.zip    # installs it and turns it on
swofty --game f1_manager_24 addons disable example.weekend-box
swofty --game f1_manager_24 addons enable example.weekend-box
swofty --game f1_manager_24 addons remove example.weekend-box
swofty --game f1_manager_24 build                                # builds the addons that are on, starts nothing
swofty --game f1_manager_24 play --dry-run                       # what Play would place and take out, and how it starts the game
swofty --game f1_manager_24 play --wait                          # waits for the game to close
swofty --game f1_manager_24 restore                              # takes every file the launcher placed back out
swofty games                                                     # every game, whether it is supported, where it was found
```

## Discover {#addon-browser}

**Discover** works as it does for F1 25 and lists the addons published for F1 Manager 2024. **Install** puts an addon in the Library and turns it on. Its categories are **Seasons**, **Tracks**, **Cars**, **Helmets**, **Career** and **Utility**.

Published for F1 Manager 2024:

- [Custom tracks](/f1-manager-2024/guide/tracks): 14 tracks, from Autopolis to Saudi Arabia Reverse.
- **Broadcast Overlay**, by Swofty: broadcast-style graphics over the race screen. Its listing names a timing tower with rotating pages, a race control banner, a pit stop card, a fastest lap bar and a team radio card, each switchable between the broadcast version and the game's own in its options.
- [Season addons](/f1-manager-2024/guide/seasons) add ways to start a career.

## Play

**Play** builds the addons that are on, puts the build where the game loads mods from and starts the game:

1. The build goes in `$DATA/games/f1_manager_24/build/`: one pak set, `zzzz_swofty_P`, with Swofty Std, every addon's interface files, the resolved records and the merged database, plus each pak addon's own files. With every addon off, it still includes the core and, by default, Swofty Std's [startup intro](/f1-manager-2024/registries/movie#the-swofty-startup-intro).
2. The files go in the game's own `Saved/Paks` folder, outside the game folder. The game loads paks from there over its own. Only files that changed are written.
3. A copy Steam installed starts through Steam: `steam -applaunch 2591280`. On Linux, Steam runs it under Proton, and Play asks for `-dx12`: the game runs on D3D12 through vkd3d-proton. A Steam launch option of your own that picks how the game draws, such as `-dx11` or `-vulkan`, stays, and Play adds nothing. A copy the Epic Games Launcher installed (Windows) or Heroic installed (Linux, found through Legendary's `installed.json`) starts through that store: Play opens the store's launch link, `com.epicgames.launcher://apps/…?action=launch&silent=true` for Epic or `heroic://launch?appName=…&runner=legendary` for Heroic, with `-dx12` on Linux. With [Swofty Std native](/f1-manager-2024/std/native) on, Play first adds `version=n,b` to `WINEDLLOVERRIDES` in Heroic's settings for the game, as the Steam launch option does for a Steam copy; when Heroic is open for that change, quit it and press Play again. The store sometimes starts the game a second time when its first start ended before the sign-in reached it. The launcher follows the game across that restart, for up to 30 seconds, as one session. On Windows, a copy no store reports starts `F1Manager24.exe` itself.

With a Steam copy, Play starts Steam when it's closed, unless **Start Steam automatically** is off. The game panel shows **Waiting for Steam to start F1 Manager 2024…** until the game is up (**Waiting for the Epic Games Launcher…** or **Waiting for Heroic…** on those copies). A first start can take minutes: Steam's install script, Proton setting up its prefix, the game's activation and its shader compiles. Play waits 300 seconds, and up to 900 while Steam is still starting the game:

```text
Steam is still starting F1 Manager 2024 after 300 s; waiting for it up to 900 s
```

Then it gives up with `F1 Manager 2024 didn't start within 900 s; if it starts later the launcher follows it, otherwise check Steam for an update or a message waiting, then press Play again`. A game that starts within 30 minutes after that shows as running, and the error goes away:

```text
play: F1 Manager 2024 started after Play gave up, pid 41234, session …/games/f1_manager_24/sessions/20261213-011500; following it
```

While the game runs, the game panel shows **Running · 2 addons on · pid 41234**, or **Running · No addons on · pid 41234**. The process it follows is the game's own `F1Manager24/Binaries/Win64/F1Manager24.exe`, which the `F1Manager24.exe` in the game folder starts.

While the game runs, the launcher also holds the addons' option values for it, so a change in the **SWOFTY** menu reaches every screen and is saved. The log's first line is `options bridge on 127.0.0.1:47990`. See [Changing an option](/f1-manager-2024/registries/option#changing-an-option).

```text [launcher log]
std 1.0.0 (core 0.2.0)
1 addons on: swofty.launch-proof 1.0.0
ui: 23 files, 1 over the game's own
swofty.launch-proof: paks/launchproof_P as zzzz_swofty_swofty.launch-proof_1_P
placed …/F1Manager24/Saved/Paks/zzzz_swofty_P.pak (7ca6d9a51c53)
placed …/F1Manager24/Saved/Paks/zzzz_swofty_swofty.launch-proof_1_P.pak (8932d1fa1083)
detected: ready (pid 88347, loginusers.vdf written since it started)
asking Steam to start F1 Manager 2024 for the session …/games/f1_manager_24/sessions/20261212-123832
Waiting for Steam to start F1 Manager 2024…
F1 Manager 2024 started (pid 998724) after 7.1 s
```

The addons' database changes and interface files go in `zzzz_swofty_P`; with a database change, it has a `.utoc` and a `.ucas` too:

```text [launcher log, a track addon]
track names in en; a language switch takes effect at the next Play
track: twilight.f1m-bahrain-reverse/bahrain-reverse "Bahrain Reverse" in the new_43 slot, built from bahrain (driven the other way)
database: 9 change(s) from twilight.f1m-bahrain-reverse
files: F1Manager24/Content/Localization/Volta/en/Volta.locres
packages: F1Manager24/Content/Database/Volta.uasset, F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset, F1Manager24/Content/RaceSim/AutogeneratedRaceTrackDataAsset.uasset
placed …/F1Manager24/Saved/Paks/zzzz_swofty_P.pak (1903578cab5e)
placed …/F1Manager24/Saved/Paks/zzzz_swofty_P.utoc (f4efe9c391fb)
placed …/F1Manager24/Saved/Paks/zzzz_swofty_P.ucas (6691dc2682f3)
```

At the next Play, files already in place are kept and not written again. A mod of your own in the game's pak folders gets a line: `the game's pak folders also have files the launcher leaves alone: SepangReplaceBahrain_P.pak`. With a season addon on, **Play** also warns about such mods when they can replace the game's files; see [Season addons](/f1-manager-2024/guide/seasons#your-own-mods).

On Linux the log also has:

```text
game arguments: -dx12 (on Linux F1 Manager 2024 runs on D3D12 through vkd3d-proton: its default D3D11 through DXVK crashes loading a race weekend)
```

`play --dry-run` shows the plan without changing anything:

```text
copy …/steamapps/common/F1 Manager 2024
std 1.0.0 (core 0.2.0)
1 addons on: swofty.launch-proof 1.0.0
ui: 23 files, 1 over the game's own
swofty.launch-proof: paks/launchproof_P as zzzz_swofty_swofty.launch-proof_1_P
keep …/F1Manager24/Saved/Paks/zzzz_swofty_P.pak (placed before)
keep …/F1Manager24/Saved/Paks/zzzz_swofty_swofty.launch-proof_1_P.pak (placed before)
start steam -applaunch 2591280 -dx12 (…/.steam/steam)
```

On Linux, F1 Manager 2024 only starts through Steam or Heroic: `play --direct` stops with `on Linux F1 Manager 2024 starts through Steam, which runs it under Proton; press Play without --direct`, and a copy neither installed stops with `on Linux F1 Manager 2024 starts through Steam or Heroic, which run it under Proton or Wine, and this copy isn't one Steam installed with Steam's program here or one Heroic installed`.

## The files stay

The launcher keeps its files in the game's `Saved/Paks` folder between sessions. Starting the game from Steam's library, or with Steam's **Play**, loads the same addons.

```text
Windows   %LOCALAPPDATA%\F1Manager24\Saved\Paks
Linux     steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved/Paks, in the game's Steam library
```

```text
Saved/Paks/                                   the launcher's files
├── zzzz_swofty_P.pak                         Swofty Std, the addons' interface files, swofty/registry.json
├── zzzz_swofty_P.utoc                        the merged database, when an addon changes it
├── zzzz_swofty_P.ucas
└── zzzz_swofty_yourname.livery-pack_1_P.pak  a pak addon's own files
```

The game folder is never changed. A mod you put in the game's `F1Manager24/Content/Paks/` folder or in `Saved/Paks` yourself, such as `SepangReplaceBahrain_P.pak`, stays: the launcher leaves it alone and names it in the log.

There are two exceptions. One is an old copy of the launcher's own `zzzz_swofty` files in `F1Manager24/Content/Paks/`. The game loads it over the current ones, so **Play** says so and offers to move it into the launcher's data folder, in a folder named `old-game-folder-files-` and the date. Nothing is deleted, and either all of the files move or none does.

The other is an addon that uses a [native capability](/f1-manager-2024/std/native): while it is on, three files of Swofty Std native sit next to the game's exe.

The launcher applies the addons again after you turn one on or off, install or uninstall one, or change an option, within 20 seconds while the game isn't running. The `addons` commands apply right away. A change made while the game runs waits for it to close, and the **Library** says so:

```text
Applies when the game closes
F1 Manager 2024 is running. The addon changes you made apply when it closes.
```

When the game starts during a build, its files stay as they were:

```text
F1 Manager 2024 started while the addons were being built; they apply when it closes
```

- It never writes, moves or deletes a file of the game's own, or a file it didn't place.
- It writes each file under a temporary name ending in `.swofty-part`, then renames it.
- It writes down what it is about to place and take out first. An apply cut short by a crash is finished at the next launcher start.
- A file in `Saved/Paks` with the name of one of its files, that it didn't place, stops Play: `…/Saved/Paks/zzzz_swofty_P.pak isn't a file the launcher placed; move it out of …/Saved/Paks and press Play again`.
- A file it placed that changed since stays where it is while the addon it belongs to is on. When the addon goes off, or you use **Remove addon files**, the launcher keeps the file under a name the game doesn't load, and says so in the log: `kept …/Saved/Paks/zzzz_swofty_P.pak as …/Saved/Paks/swofty-changed-zzzz_swofty_P.pak.kept`. The same file is kept once.
- A file from an earlier Play that is back in `Saved/Paks` and that no addon uses now is taken out, or kept the same way if it changed.

## Remove addon files

**Remove addon files** takes every file the launcher placed back out of `Saved/Paks`, and the folder when it is empty. The game then loads only its own files and yours.

Open **Settings → Game**. With F1 Manager 2024 picked, its group comes after **Starting the game** and before the **F1 25** settings, which show only when the launcher finds F1 25:

```text
F1 Manager 2024
Addon files                                                           Remove addon files
Swofty Launcher keeps 3 addon files in F1 Manager 2024's Saved folder in your app data, where the game
loads mods from, so it has your addons however it starts. The game folder is never changed, except for
Swofty Std native's files while an addon that needs them is on. Removing takes them all out; Play or an
addon change puts them back.
```

With no files placed, **Addon files** says `None kept yet. Turning an addon on or pressing Play puts them in F1 Manager 2024's Saved folder in your app data, where the game loads mods from. The game folder is never changed, except for Swofty Std native's files while an addon that needs them is on.`

Press **Remove addon files**:

```text
Remove addon files?
Takes every file Swofty Launcher placed back out of F1 Manager 2024's Saved folder in your app data, and Swofty Std native's files out of the game folder. Play or an addon change puts your addons back.
                                                                  [REMOVE]  [CANCEL]
```

The command line does the same:

```sh
swofty --game f1_manager_24 restore
```

```text
restored: took …/F1Manager24/Saved/Paks/zzzz_swofty_P.pak out
restored: took …/F1Manager24/Saved/Paks/zzzz_swofty_swofty.launch-proof_1_P.pak out
restored: removed the empty …/F1Manager24/Saved/Paks
```

It takes the [Swofty Std native files](/f1-manager-2024/std/native#at-play) out of the game's exe folder too.

With nothing placed, it says `restored: nothing of the launcher's is left in …/F1Manager24/Saved/Paks`. Turning every addon off doesn't take the files out. Swofty Core stays installed even with its intro turned off. Restoring while the game runs stops with `F1 Manager 2024 is running (pid 41234); close it, then restore its files`.

<!-- TODO(docs): the contract also restores when the game is removed from the launcher; not in the launch lane's code yet. -->

<!-- TODO(docs): Saved/Paks from the lead's CONTRACT 2b decision and the launch lane's ac808d618 (PLACE = SavedPaks, saved_dir) and d4780e7a4 (Settings row, button and dialog); the Settings → Game order, the None row from the polish lane's 97776e93c (its Profiles note was taken out with side-game profiles on the library lane, 2026-12-13), No addons on from 371dbba52, the F1 25 group hidden without F1 25 from 80e538c8b. The Library section and Profiles are the library lane's: F1 25's Library page for every game (features/addons, Shell::lib, services/game_store.rs) with the F1M parts on top (game_addons.rs), and core games/store/profiles.rs. The Play, dry-run and restore lines are from the launch lane's box run proof/launch/20261212-123554-launch (play-b.log without its three ~mods move lines, which only an earlier unreleased build's files cause; prove.log). The first-start wait (300 s, up to 900 s while Steam is still starting it, followed for 30 minutes after) is launch 688e65b5d. The `game arguments:` line and the track addon's lines are from the preview lane's run 143637 on feat 3df8d2cc3 (proof/preview/3df8d2cc3/play-143637.log, lines of its broadcast overlay addon left out). The dry-run's `-dx12` start line is from launch 8b691cf57's play.rs, not a run: replace it with the preview's final run's ~/preview-run/dry-run.log (copied into proof/preview/<commit>/). -->

## The SWOFTY menu

With Swofty Std in the build, the **SWOFTY** menu opens from:

- the **SWOFTY** button on the main menu, in its row of small buttons next to **Options** and **Credits**.
- **SWOFTY** after **SETTINGS** in the options menu, which the cog or **Esc** opens at Home, in a race weekend and in a race.
- an addon, with [`std.menu.open()`](/f1-manager-2024/runtime/menu).

![The main menu's bottom row, with the SWOFTY button at its end](/screenshots/f1-manager-2024/main-menu-swofty-button.png)

![The options menu: Resume, Save, Load, Settings, SWOFTY, Help Screen, Quit to Main Menu](/screenshots/f1-manager-2024/options-menu-swofty.png)

It is a page like the game's **Settings**, with a tab for each page along the top and the focused row's description under the page:

- **Addons**: every addon that is on, with its version and author, and its options as the game's own check boxes, steppers and sliders. A change applies at once in every screen and is saved with the Library's settings, so the next start keeps it. An addon that failed shows its error.
- **Tracks**: every custom track and the slot it takes.
- A page for each addon that adds one.
- **About**: the versions of Swofty Std, the in-game core Swofty Core and the launcher that built the session.
- **Log**: Swofty Std's log.

**LB** and **RB**, **Q** and **E**, or a click switch tabs. Up and down move through the rows, and left, right or **A** change the focused option. **B** or **Esc** goes back, to the options menu when it opened from there.

<!-- TODO(docs): the page is the uicore lane's 70fd78049 (core/lib/menu.js, lib/entry.js), in feat since 981c22666, proven in uicore run7 at the main menu, at Home and in a race weekend. The two shots are uicore's docs-safe crops (proof/uicore/run7/docs/main-menu-swofty-button.png, options-menu-swofty.png); the full main menu shot is gone because its Continue card is swofty's own career. A shot of the page itself waits for uicore's full-frame shots: not proof/uicore/run7/*.png, which show swofty's career and a test addon's debug line. -->

## The home panel

The main menu has a panel under its news carousel: the Discord account signed in to Swofty Launcher, or `Not signed in`, the launcher's version, and the latest Swofty video.

![The home panel: Discord, Not signed in, Swofty Launcher 1.11.7, and the latest video, I Made F1 1990 in F1 25](/screenshots/f1-manager-2024/home-panel.png)

- While Play runs, it also shows how many are playing, such as `Swofty Launcher 1.11.7  ·  12 currently playing`, and takes the launcher's data again every minute.
- **RB** (**E**), or a click on the video, opens it in the browser, at most once every 3 seconds.
- [**Home screen video**](/using/settings#general) off leaves the video out, from the next time you press **Play**.

<!-- TODO(docs): the panel is the uicore lane's 981c22666 (core/lib/home.js: metaLine, account, video, POLL_MS, OPEN_GAP_MS, WATCH_INPUT UI_TabNext), the data the bridge lane's 8cdc7ebf7 (f1_manager_24/home.rs, show_video = the Home screen video setting); see internals.md, The registry. Shot: uicore's docs-safe crop proof/uicore/run7/docs/home-panel.png. The player count is not in a shot yet. -->

## Troubleshooting

Play won't start the game while the build would leave out part of an addon that is on: one of its records, its track or a database change. Nothing is placed in the game, and Play stops with:

```text
the addons' build for F1 Manager 2024 isn't whole, so nothing was placed in the game: example.weekend-box: registry/records.json: nope corner is left out: this launcher doesn't know the nope registry. Turn off Weekend Box in the Library to play without it.
```

The Library shows the same lines above the list and in the Swofty Core's panel, under **Play won't start the game until this is fixed**. Turn the addon off, or install a version made for this launcher. Play names five problems at most, and `build/built.json` lists them all. A movie that is left out doesn't stop Play: the log has a `warning:` line for it. So does a track with an id of its own on a game build without `track.slots`, such as a game build Swofty Std native doesn't know: the log has one `tracks left out, not available on this game build` line, and the game starts without it. See [Native capabilities](/f1-manager-2024/std/native#builds).

`Swofty Std's schemas folder … is missing, so the build would leave the addons' records out` means the launcher's own files are incomplete. No addon causes it: reinstall the launcher.

If the **SWOFTY** menu says `Changes here apply in this screen; set them in Swofty Launcher to apply everywhere.`, the game can't reach the launcher, and the log has `no options bridge, so in-game option changes stay in the screen they're made in: …`. Change the option in the Library instead.

<!-- TODO(docs): the refusal is the launch lane's build/mod.rs (refusal, way_out, NAMED_PROBLEMS = 5, problems_with) and play.rs (195c509a7, e1718626f, in launch 955a3c467); the problem texts from build/records.rs and build/database.rs ("<id>: <file>: <registry> <key> is left out: <why>", "<id>/<key>: its database change is left out: …"); records::COSMETIC = ["movie"]; the Library's callout is game_addons.rs side_core_problems with core_problems, above the list and in the Swofty Core's panel. The example's addon and registry are made up, in the build tests' form (build/tests.rs "problems"). "Reinstall the launcher" is not in the code: the schemas folder ships with the launcher (internals.md, The registry). The no-bridge line is play.rs; the note is menu.js 8033993a1 when bridge.connected() is false. Not seen in a run yet: a refusal in the launcher's UI. -->

## Send Logs

[Send Logs to Developers](/using/send-logs) adds an `f1_manager_24/` folder to the zip:

```text
f1_manager_24/
├── addons.json            the addons installed and on, with their kinds, missing files and option values
├── applied.json           the files the launcher placed for the game
├── applying.json          when a Play or restore stopped halfway
├── sessions/<stamp>/      the launcher's newest sessions
├── logs/                  the game's two newest Unreal logs, when it wrote any
├── ue4ss/                 UE4SS's mods.txt and UE4SS.log, when UE4SS is installed
└── crash/<report>/        the newest crash report, with its minidump when it is under 2 MB
```

`summary.txt` gets an **F1 Manager 2024** section: the copy Play uses, the newest session, the files the launcher keeps for the game, the addons on, UE4SS and the mods it turns on when it is installed, and the newest crash report's time and error message.

The game as sold writes no log. A crash leaves a report in `%LOCALAPPDATA%\F1Manager24\Saved\Crashes` on Windows and in `steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved/Crashes` in the Steam library on Linux.

## Where the files are

```text
$DATA/games/f1_manager_24/
├── addons/<id>/           installed addons
├── enabled.json           {"enabled": ["example.weekend-box"]}
├── addon-data/<id>/       each addon's own folder; options.json holds its option values
├── build/                 the last build: zzzz_swofty_P.*, built.json
├── bridge.json            the options bridge's port and secret
├── applied.json           the files the launcher placed for the game
├── sessions/<stamp>/      session.json: the copy, the addons on and the files applied; bridge.log: the option changes the game sent
├── career-backups/        the DB Editor's backups
├── catalog.json           Discover's cache
└── downloads/
```

`$DATA` is the launcher's data folder: see [Where your files are stored](/guide/installation#where-your-files-are-stored).
