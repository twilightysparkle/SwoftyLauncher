---
title: Settings
description: Settings holds the launcher's own options and your account in six categories, shows where Swofty keeps its files and how much room they take, and clears old session logs.
---

# Settings

**Settings**, the gear icon in the top bar beside the **Send logs** icon, has a category list on the left and the chosen category on the right. Press Tab to move through the list and Enter to open a category.

| Category | What it holds |
|---|---|
| **General** | Language, starting your game's store, profiles, addon updates and Discord Rich Presence |
| **Account** | Who you're logged in as, logging out, and an email account's profile picture |
| **Display** | PC or TV mode and the interface scale |
| **Storage** | Where your addons and saves are, finding them again, their size, and cleanup |
| **Advanced** | Developer mode and clearing old logs automatically |
| **About** | The launcher's version, update status and links |

## General

**Language** is a drop-down listing each language by its own name: English, Deutsch, Español, 한국어, Português (Brasil), Русский or 简体中文. It changes straight away. The top bar, the game panel, the **Library**, **Settings** and the crash screen are translated so far, and everything else stays in English, including the causes the crash screen names. Addons and F1 25 keep their own language.

**Start Steam automatically** (or the EA app) starts your game's store when you press **Play**, as the same item in the **Play** menu does.

**Use profiles** is on by default. Turned off, the launcher hides the profile picker in the **Library** bar, profile names in the status lines, the **Addons** heading and the **Saves** view, and the **Copy careers to** action, and you can no longer switch profiles. It keeps working on the profile that is active when you turn it off, or on `default` (else your first modded profile) if that was `vanilla`. Turning it on again brings the full interface back, and your profiles are never deleted.

**Update turned-off addons** is off by default: **Update addons** in the top bar updates only the addons that are on in your active profile, and updates for the others never take the place of **Play**. Turned on, **Update addons** also updates every installed addon that is off, in every profile including Vanilla, and their updates turn **Play** into **Update addons** too (see [Addon updates](/using/updating#addon-updates)). It covers addons Discover lists. Simplified for Swofty, the launcher's own updates and the addons that ship with the launcher update as before, and an install or update still installs or updates the requirements it needs, on or off. `config.json` keeps it as:

```json
{
  "update_off_addons": true
}
```

**Discord Rich Presence** shares what you're doing in Swofty on your Discord profile. Turn it on to show the launcher or the game you started from it, along with elapsed time and a link to the Swofty Discord server. The activity goes back to the launcher when the game closes and clears when you turn the setting off or quit the launcher. It uses the Discord desktop app and is off by default.

**Home screen video** shows the latest Swofty video in the bottom right of the F1 25 home screen, with **RB** (**V** on a keyboard) to watch it. It is on by default. Turned off, the home screen has no video card from the next time you press **Play**, and the launcher no longer fetches the latest video.

**Ad privacy choices** opens the ad privacy form again, to change how ads in the launcher may use your data. It shows only to players who see ads.

## Account

Logged out, **Account** has **Log in with Discord** and **Log in with Email**, as the top bar does. Logged in, it shows your name, your picture, how you logged in, and **Log out**. **Settings** in the top bar's account menu opens it.

An email account sets its own **Profile picture**: **Upload** (or **Change**) takes a PNG, JPEG, WebP or GIF of up to 8 MB, cropped to a square, and **Remove** goes back to your initial. Players see it next to your name. A Discord account's name and picture come from Discord; after a new Discord picture, log out and in again.

## Display

**Display mode** switches between **PC mode**, the normal layout, and **TV mode**, which scales the whole launcher up by 30% and widens the scrollbars, for handhelds and couch play. The welcome wizard asks for it, with your language and the game to start with, the first time the launcher opens and once after an update that changes the wizard. Each choice applies as you pick it, Esc or **Skip** closes the wizard, and you can change both here at any time.

**Interface scale** makes the whole launcher larger or smaller on top of the display mode. **Auto** is the default and keeps the size the display mode gives: 85% in PC mode and 130% in TV mode. The slider runs from 1% to 400% in steps of 1%, and the percentage multiplies the display mode's size: TV mode at 75% is about 98% of the design size. The change applies when you let go of the slider, and the launcher keeps it for next time. **Reset to automatic** returns to Auto, and so does **Ctrl+0** on any page. A **Reset interface scale** button also shows at a fixed size in the bottom right corner when the launcher would draw below 60% of the design size (a slider setting of 70% or less in PC mode), or when the slider is above 100% and the window is narrower than 1024 pixels at that scale (on a window 1920 pixels wide, from 221% in PC mode). On a Steam Deck in gaming mode, TV mode with **90%** or **75%** fits the 1280x800 screen with room to spare.

## Storage

Storage has three sections. Moving the launcher to another drive never moves your addons and saves.

| Section | Row | What it shows |
|---|---|---|
| **Location** | **Your addons and saves** | The folder where your addons, profiles, backups and logs live, shown with its path (see [where your files are stored](/guide/installation#where-your-files-are-stored)). **Open** opens it in File Explorer, or your file manager on Linux. **Move…** moves it to another folder or drive. |
| | **Find my addons** | **Find** looks in the places an old copy may be and offers to use one (see below). It says **Nothing found** when there is none. |
| **Usage** | **Size** | The folder's total size and the free space on its drive. When F1 25's own drive is another one, also the free space there: the drive with your Windows profile, or on Linux the drive with the game's Proton prefix (its Steam library). |
| | **Breakdown** | How much each part takes, largest first: addons, the game backup, session logs, the cache, the career vault, save snapshots, addon data and the rest. |
| **Cleanup** | **Session logs** | How many game sessions are kept. **Clear old** removes the old ones (see below). |
| | **Kept addon copies** | How many copies of addons you replaced or uninstalled the launcher still keeps, and their size (see [Get an old copy back](/using/addons#get-an-old-copy-back)). Shown only when there are some. **Open folder** opens their folder. **Delete copies** deletes all of them. |
| | **Game drive copy** | The size of the copy of your mods that Play keeps on F1 25's drive (see below). **Clear** deletes it. |

When either drive has less than 3 GB free, **Usage** says so: F1 25 won't start with less than 2 GB free on its `C:` drive, which under Proton is the prefix.

Moved addons and saves are measured where they really are.

**Refresh**, in the **Usage** heading, measures the folder again. Measuring walks every file, so a large addon collection takes a few seconds. Storage measures when you open it.

### Clearing old session logs

Every game session leaves its logs in `sessions` in the data folder, and nothing removed them before. **Clear old** keeps the newest 20 sessions and every session from the last 2 days, and removes the rest. It doesn't run while F1 25 is open. The button names how many sessions it would remove and how much room that frees; it reads **Nothing to clear** when every session is new enough to keep.

**Clear old** asks you to confirm before it deletes anything. The launcher keeps every log unless you turn on **Clear old logs** under Advanced: with it on, the launcher clears old logs by the same rule each time it starts, without asking. It is off by default, so updating never deletes logs.

### Moving your addons and saves

**Move…** next to **Your addons and saves** moves your addons, profiles, backups and logs to another folder or drive without the installer.

1. Select **Move…** and choose a folder. A folder that has files in it gets a `Swofty` folder inside it.
2. The launcher shows where the data is now, where it will go, its size and the free space there. Select **Move** to start.
3. A full-window screen shows the progress and the file being copied. **Cancel** stops the copy and removes it; your addons and saves stay where they were. Nothing else in the launcher works while it runs, and the window doesn't close.
4. When the copy checks out, the launcher restarts, switches to the new folder, deletes the old copy and shows a message. The old location keeps working: Swofty finds your addons and saves at the same path as before. The old copy is only deleted while the new folder can be reached and has, by name, everything the old one has, apart from downloads, caches, logs and files the launcher uses up as it starts. If its drive is unplugged or locked at that moment, or something is missing from it, the old copy stays and a later start looks again. The launcher tells you once when it keeps the old copy, with its folder and size.

On the same drive the folder is renamed and nothing is copied; while something in it is open, such as the ads in the launcher, the launcher restarts first and renames it then. A copy is checked by size, and by content for the small files. The launcher's own logs under `state` and `logs` grow while it copies; for those the copy has to match the start of the original, and the restart copies the rest.

The launcher refuses to start the move while F1 25 is open, a build is running or downloads are queued. It refuses a whole drive, a folder inside or around the launcher's own folder, inside or around the F1 25 folder, inside the folder they are in now, one that isn't empty, one it can't write to, and one on a drive without room for the data plus a margin. When `SWOFTY_DATA_DIR` sets the folder, it refuses and says so: change the variable instead.

When your addons and saves are in the launcher's own folder, or the launcher is installed inside theirs, **Move…** moves nothing. It names the folder they are in, the one a junction or link resolves to, and points to the installer: install to a new, empty folder and the installer moves only the launcher's files there; see [Moving your addons and saves](/guide/installation#moving-your-addons-and-saves). A folder of their own inside the launcher's folder moves out as usual, without the launcher's files.

After a move, the default place holds a link to the folder you chose. If that folder isn't there when Swofty Launcher starts, because its drive isn't connected or is locked, or it was deleted, one window says which folder is missing: **Try again** once the drive is connected or the folder is restored, **Find…** your addons and saves somewhere else, or **Start fresh**, which removes only the link and deletes nothing. `swofty` commands stop with the folder's name until then.

If the launcher or the computer stops during a move, the next start finishes it or puts everything back. On Windows a program that has a file in the old folder open, or a terminal or File Explorer window in it, keeps the launcher from switching. The launcher waits for it for 15 seconds, then leaves everything where it was and names the programs to close. When the old copy can't be deleted, the message names it so you can delete it yourself. If a program made the old folder again before the launcher started, both folders have files: the launcher leaves both as they are, names them, and offers the new one as in the next section if the old one has none of your addons.

### Finding your addons and saves

When the launcher starts with none of your own addons, it looks in a fixed list of places, and a prompt appears when it finds a folder that has addons of yours and a config, profiles or saves: **We found your addons and saves in** the folder, with the number of addons, its size and when it was last used. Several finds are listed newest first.

- **Use them** points Swofty at that folder and restarts the launcher. The empty folder it made is kept beside it as `Swofty.fresh-<date>`, and the launcher never deletes it. A folder inside the launcher's own folder is moved out to the usual place instead.
- **Not now** closes the prompt, and the launcher doesn't offer those folders again when it starts. A folder it hasn't offered before brings the prompt back.
- **Don't ask again** turns the prompt off. **Find** under **Find my addons** still works.

The places are the folders next to your Swofty folder called `Swofty.old`, `Swofty.old-2` and `Swofty.fresh-…`, the places your addons and saves were moved from (recorded in `swofty-data-history.json` beside the Swofty folder), the launcher's folder and the `Swofty` and `SwoftyData` folders in it, and on Windows the folders on each drive whose name starts with `Swofty`, in the drive's top folder and in `Games` and `Program Files`. It doesn't search inside other folders. Addons that ship with the launcher don't count.

When `SWOFTY_DATA_DIR` sets the folder, **Use them** refuses and says so.

### The game drive copy

A hard link joins two names for one file and only works inside one drive. Play keeps copies in `swofty-cache/overlay` in the game folder and hard-links the game's files to them. Which files it keeps there depends on where your addons and saves are:

- On another drive than F1 25, every file Play places.
- On F1 25's drive, only the loose files that Play would otherwise copy, such as addon files. Everything the launcher builds itself (the build output, placed tracks, rebuilt archives, menus, ERS and liveries in its cache) links straight from the data folder. A game that writes to a linked file changes the cached copy and never the addon's original.

The first Play copies every file; later Plays copy only files that are new or whose size or modified time changed, and delete files that are no longer placed. A cached copy the game wrote to is copied again.

The copy stays when the game goes back to stock. Play needs room on F1 25's drive for the files the copy doesn't hold yet, plus 2 GB to spare; with less room, Play copies each file straight into the game folder and the Play log says why. With the copy up to date, Play needs at most those 2 GB there, not the size of the profile. When neither fits, Play stops with `not enough free space on <drive>` and the room it needs; see [Free space](/reference/restore#free-space). **Clear** removes the copy at any time and doesn't run while F1 25 is open; the next Play rebuilds it.

### Low space when you press Play

When you press **Play** with less than 3 GB free on F1 25's own drive (the drive with your Windows profile, or on Linux the drive with the game's Proton prefix) or on the drive with your addons and saves, the launcher shows a warning. The game still starts: under 2 GB, F1 25 refuses on its own with "cannot run with less than 2048 free storage space".

## Advanced

| Switch | What it does |
|---|---|
| **Developer mode** | Enables `swofty dev` commands and the option to replay launcher tours. The **Play** menu has the same toggle. |
| **Show the tours again** | With **Developer mode** on: shows the launcher's tours again, such as the one for the game picker |
| **Clear old logs** | Off by default. On: clears old session logs when the launcher starts, as **Clear old** does, without asking. Off keeps every log |

## About

Shows the launcher's version, whether an update is available, and links to the documentation and the Discord server.

**Update before playing** is on by default: when the launcher or Simplified for Swofty has an update, **Update** takes the place of **Play**. Turned off, **Play** stays and **Update** shows beside it; see [Play first, update later](/using/updating#play-first-update-later).
