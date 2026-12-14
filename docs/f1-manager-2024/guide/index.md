---
title: Introduction
description: What Swofty Launcher does for F1 Manager 2024. Play builds your addons into the game and starts it with Swofty Std, which adds the SWOFTY menu. The DB Editor edits career saves, and track addons add custom tracks.
---

# Swofty Launcher

Swofty Launcher runs [F1 Manager 2024](https://store.steampowered.com/app/2591280/) with addons. **Play** builds the addons that are on into one pak set, puts it in the game's own `Saved/Paks` folder and starts the game. The game folder is never changed. The files stay between sessions, and the game has your addons however it starts, from the launcher or from Steam's library. **Remove addon files** takes them back out.

In the game, **Swofty Std**, the standard library, applies the addons and adds **SWOFTY** to the main menu and to the options menu. It opens the **SWOFTY** menu, a page like the game's **Settings**: the addons that are on and their options, the custom tracks and the log. The main menu also shows who is signed in to Swofty Launcher and the latest Swofty video.

## What addons do

An addon declares **records**: a custom track, a change to the game's database for new careers, a new string or image, a stock element of the interface to hide or replace, a page in the SWOFTY menu. Most addons are records only. Some add their own interface in JavaScript. See [Records and registries](/f1-manager-2024/std/) to make one.

## What works today

- **The Steam build**, on Windows and under Proton on Linux. The launcher finds it, Play builds and applies your addons and starts the game through Steam.
- **The Epic Games Store build**, on Windows through the Epic Games Launcher and on Linux through Heroic. Play asks the store to start the game, so its sign-in reaches it. Epic 1.10.0 is a build [Swofty Std native](/f1-manager-2024/std/native#builds) knows: `game`, `career.looks` and `track.ai_base` work there, and tracks with an id of their own are left out. The current Epic build will be added through the port tool.
- **The Library**: install addons from a zip or a folder, turn them on and off, uninstall them.
- **Remove addon files**, in **Settings**, and `swofty --game f1_manager_24 restore`.
- **The SWOFTY menu** in game, with the addons that are on, their options and the log, and the main menu's [home panel](/f1-manager-2024/guide/playing#the-home-panel).
- **The DB Editor** for career saves.

F1 25's and Overcooked 2's addons and data stay as they are. F1 Manager 2024 keeps its own under `$DATA/games/f1_manager_24/`.

## Get started

1. [Install the launcher](/guide/installation).
2. [Pick F1 Manager 2024](/f1-manager-2024/guide/playing) in the bottom-left of the launcher, add addons in the Library and press **Play**.
3. To make an addon, start with [Your first addon](/f1-manager-2024/addons/).
