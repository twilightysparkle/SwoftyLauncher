---
title: Levels
description: The Overcooked 2 Levels tab of Swofty Launcher. Find custom levels other players uploaded, play one in the game with one click, and upload, update or delete your own with your Discord sign-in.
---

# Levels

With Overcooked 2 picked, **Levels** is the tab after **Discover**. It lists the custom levels players made in the level editor: the ones uploaded to the Swofty server, the ones you made on this computer, and the ones you downloaded.

## Showcase levels

Four levels show what addons can do. Each needs two addons, which its page offers to install.

| Level | Kitchen |
|---|---|
| [Rat Run](./rat-run) | A dungeon split by a wall, with slamming portcullis gates, a thieving rat and a mine cart. |
| [Clockwork Bakery](./clockwork-bakery) | A bakery in a clock tower. A turntable turns on the hour, a pendulum swings across the doorway and a cuckoo dives down the front aisle. |
| [Molten Forge](./molten-forge) | A foundry inside a volcano. Lava vents erupt, lava surges over the walkways and Ember the salamander gives chefs a hot foot. |
| [Sky Galley](./sky-galley) | An airship above the clouds. Gusts push chefs across the deck, a cargo crane swings food over the hatch and a storm brings lightning. |

## Finding a level

The column on the left has the search and the sections:

- **All levels**: every uploaded level, plus the levels that are only on this computer.
- **My levels**: the levels you made in the editor here, uploaded or not.
- **Downloaded**: the levels you played or downloaded from the server.

The search matches a level's name, description, author, kitchen and id. The sort is in the top right: **Newest**, **Most played**, **Most stars**, **Most downloads** or **Name A–Z**.

Each card shows the level's thumbnail, its name, who made it, the kitchen it is built on, how many players it takes, its time limit, and how often it was played and downloaded. A level you made shows **Not uploaded**, **Update to upload** or **Made by you**. A downloaded level shows **Downloaded**, or **Update ready** when the server has a newer version.

A level that needs addons shows each one as a chip under its tags: just the addon's name when it is installed and on, else its name and what is wrong, such as **Taco Stand · Not installed**.

Select a card to open the level's page, with a larger thumbnail, the description and the details. **Back**, Escape or the mouse's back button returns to the list.

## Levels that need addons

A level can use content from addons, such as new foods, stations, recipes, movement and animations. The level lists those addons by id and version, and never carries them itself: you install them from **Discover**, where every addon is reviewed.

A level doesn't play until every addon it lists is installed and on. Until then, its **Play in game** button reads **Needs 1 addon** or **Needs 2 addons** and can't be pressed. The level's page lists each addon under **Addons this level needs**, with its state:

| State | What to do |
|---|---|
| **Installed** | Nothing. It is installed and on. |
| **Not installed** | **Install** installs the version Discover offers. |
| **Off** | **Turn on** turns it on. |
| **1.0.0 installed** | The installed version doesn't fit the level. **Update** installs the version Discover offers. |
| **Unavailable** | Discover has no version that fits, and the reason is shown. For example, the addon was unlisted, or Discover has only a newer major version. |

**Discover**, beside each addon, opens its page in Discover.

The level plays with the version it was saved with, or a newer one with the same major version: a level saved with Taco Stand 1.0.0 plays with 1.2.0, but not with 2.0.0. Online, every player needs the host's exact versions.

When you install or turn on an addon while Overcooked 2 is running, the launcher asks the game to load it, so you don't have to restart it. The game reports **Loaded Taco Stand 1.0.0 in the game.**, or the reason it couldn't.

When the game refuses a level because an addon is missing, for example when the host of your lobby starts a level whose addons you don't have, the launcher shows a notice that names them, with **Open in Discover**.

In the Library, an addon whose content levels use has a **Level content** badge, and shows **Used by N of your levels** when levels on this computer list it. Uninstalling one of those asks first, because those levels won't play without it. Discover shows the badge too, and the addon's page shows how many of your levels use it.

## Play in game

**Play in game** is on every card and on the level's page.

- When Overcooked 2 is running with Swofty Core, the launcher sends the level to the game, and the game starts it from the main menu.
- When the game isn't running, the launcher starts it with Swofty Core and the level, and the game goes straight into it. This works like **Play**: the play bar shows the game running, and **Stop** closes it.

A level from the server downloads first, to `levels/downloaded/<id>/`, then plays. A level you already downloaded plays without the server, unless the server has a newer version. **Get level**, on the page of a level you haven't downloaded, downloads it without playing it; it doesn't install the level's addons.

The game reports back, and the launcher shows each report:

- **Started Pass the Plates.**, or **Started Pass the Plates online: 3 players, 2 on Swofty Launcher.** for an online game.
- **Pass the Plates didn't start**, with the game's reason, for example a level made for a newer Swofty Core.
- **Saved Pass the Plates, version 2. It is under My levels.** when you save in the editor.

A level that starts from the server counts as a play for it.

## Making a level

Make a level in the game: **MODS**, then **LEVEL EDITOR**. **Open level editor**, in the header of the Levels tab, does the same: it opens the editor in the running game, or starts the game into it. On the page of a level you made, **Open in editor** opens the editor on that level.

When you save, the level shows under **My levels**.

## Uploading your levels

Uploading uses the launcher's Discord sign-in, which is the account button in the top right. Signed out, the upload button reads **Sign in to upload** and starts the sign-in.

On the page of a level you made:

- **Upload** sends a level that is only on this computer. Players see it under **All levels**.
- **Update vN to vM** sends the version you saved since your last upload. The server keeps one version per level: the newest.
- **Up to date** means the server has the version you saved. Save the level in the editor again to make a new version.
- **Delete from the server** removes your upload, after you confirm. Your copy stays under **My levels**, and players who downloaded it keep theirs.

On a downloaded level, **Remove download** deletes the copy from this computer.

The server refuses an upload when:

| Message | Why |
|---|---|
| the server already has this version of the level or a newer one | The version is not higher than the uploaded one. Save the level in the editor again. |
| another player has uploaded a level with this id | The id belongs to another player's level. |
| an admin removed this level from the server | The level can't be uploaded again. |
| the level is bigger than the levels server takes | A level upload is at most 3 MB: `level.json` at most 512 KB and `thumbnail.png` at most 2 MB. |
| Taco Stand 1.0.0 isn't published in the registry | Every addon a level lists has to be published in Discover at that version. The launcher checks this before it sends the level. |

A level needs its `thumbnail.png`. The editor saves one with the level. If a level folder has none, save it in the editor again.

## The command line

```sh
swofty --game overcooked_2 levels list [--search <text>] [--sort new|plays|stars] [--json]
swofty --game overcooked_2 levels mine
swofty --game overcooked_2 levels download <id>
swofty --game overcooked_2 levels upload <folder or id>
swofty --game overcooked_2 levels play <id or folder> [--game-dir <folder>]
swofty --game overcooked_2 levels delete <id>
```

- `list` and `mine` show the addons each level needs under it. `mine` lists the levels on this computer: yours first, then the downloaded ones, and any folder that can't be used, with the reason.
- `upload` and `delete` use the launcher's Discord sign-in, so sign in in the launcher first. `upload` refuses a level whose addons aren't published in the registry at the versions it lists.
- `play` sends the level to the running game, or starts the game with it, and downloads it first when you give only its id. It refuses a level whose addons aren't installed and on, and names them. `swofty --game overcooked_2 addons enable <id>` turns one on.

## Where the files are

```text
$DATA/games/overcooked_2/
├── levels/
│   ├── mine/<folder>/       the levels you made: level.json and thumbnail.png
│   └── downloaded/<id>/     the levels you downloaded
└── sessions/<stamp>/
    ├── inbox/               what the launcher asks the running game to do
    └── outbox/              what the game reports back
```

`$DATA` is the launcher's data folder: see [Where your files are stored](/guide/installation#where-your-files-are-stored). **Open folder**, in the header of the Levels tab, opens `levels/`.
