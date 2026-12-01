---
layout: false
title: Swofty Launcher
titleTemplate: Addons and mods on Windows and Linux
description: Swofty Launcher brings mod support to F1 25 and Overcooked 2 on Windows and Linux. In F1 25, addons change the game's data and engine, mods and community tracks drop onto the Mods page, and profiles keep separate setups.

screenshots:
  hero:
    src: /screenshots/hero-launcher.png
    alt: The launcher's Home page with the Swofty Launcher 1.9 news post, the Discord server banner and the changelogs
  gallery:
    - src: /screenshots/gallery-ingame.png
      alt: The F1 25 home menu with ADDON SETTINGS under Career, the "Launched with Swofty Launcher" panel and the F9 prompt
      caption: ADDON SETTINGS in the game's home menu
      shape: square
    - src: /screenshots/gallery-launcher.png
      alt: The Mods page from Team Simplified with the Sepang and Okayama tracks turned on
      caption: Mods and tracks on the Team Simplified page
      shape: wide

hero:
  name: Swofty Launcher
  tagline: Bringing <em>mod support</em> to
  download:
    windows: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.exe
    linux: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller-linux.zip
    both: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.zip
    manual: /guide/installation
  docs: /guide/

links:
  - { icon: book, text: Documentation, link: /guide/ }
  - { icon: flag, text: F1 25 on Steam, link: https://store.steampowered.com/app/3059520/ }
  - { icon: github, text: Source Code, link: https://github.com/Swofty-Developments/SwoftyLauncher }
  - { icon: tag, text: Releases, link: https://github.com/Swofty-Developments/SwoftyLauncher/releases }

intro: Swofty Launcher is a <em>launcher and mod loader</em> for <em>F1 25</em> and <em>Overcooked 2</em> on <em>Windows and Linux</em>. Pick a game in the corner of the launcher, install its <em>addons</em> and <em>mods</em>, and press <em>Play</em>. Modded F1 25 is <em>offline only</em>, and launching from Steam stays vanilla.

platforms:
  - { icon: windows, text: Windows 10 and 11 }
  - { icon: linux, text: Linux with Steam and Proton }
  - { icon: deck, text: Steam Deck }

featuresTitle: Everything in <em>one launcher</em>
featureGames:
  - name: F1 25
    art: /games/f1-25.png
    summary: Addons, mods, community tracks and the DB Editor on Windows, Linux and the Steam Deck.
    docs: /guide/
    docsText: F1 25 docs
    features:
      - icon: chip
        title: Addons
        details: Anything with a <em>swofty.json</em>. Data addons change the database, text and archives through <em>operations</em>; code addons use the <em>Advanced Mod Mixin System</em> to edit the engine, from new menus to bigger grids.
        link: /using/addons
      - icon: box
        title: Mods
        details: Content with no code, loaded as the <em>Simplified Suite</em> loads it. Drop <em>.serps</em> packages and zips of <em>.erp</em> archives and other game files on the launcher's <em>Mods</em> page, set their order and see where they overlap.
        link: /using/mods
      - icon: flag
        title: Tracks
        details: Import community track zips, such as <em>Sepang</em> and <em>Okayama</em>, on the <em>Mods</em> page and race on them as extra tracks.
        link: /using/mods#tracks
      - icon: data
        title: DB Editor
        details: Change drivers, teams, line-ups, tracks, the calendar, weather, points and any other database value. Save changes as <em>packages</em>, stack them per profile and share them as zips.
        link: /using/db-editor
      - icon: layers
        title: Profiles
        details: Keep separate setups like <em>Vanilla</em>, <em>26 car grid</em> or <em>Classic tracks</em>, each with its own addons, mods and settings. The game folder goes <em>back to vanilla</em> when you quit.
        link: /using/profiles
      - icon: sliders
        title: In-game addon settings
        details: Change addon options from the game's main menu, in <em>ADDON SETTINGS</em> under Career.
        link: /using/swofty-mod
      - icon: offline
        title: Offline-only modded play
        details: Modded sessions always run <em>offline</em> with multiplayer off. Launching from Steam normally stays <em>completely vanilla</em>.
        link: /reference/safety
  - name: Overcooked 2
    art: /games/overcooked-2.png
    summary: C# addons, custom kitchens and level content with Swofty Core.
    docs: /overcooked-2/
    docsText: Overcooked 2 docs
    features:
      - icon: chip
        title: Swofty Core
        details: A small loader that starts with the game, loads your addons and adds a <em>MODS</em> tab to the main menu.
        link: /overcooked-2/core
      - icon: code
        title: C# addons
        details: Addons are <em>.NET 3.5</em> assemblies with a <em>swofty.json</em> that patch the game with <em>Harmony</em>.
        link: /overcooked-2/addons/
      - icon: func
        title: Standard library
        details: Main menu buttons, game-styled <em>dialogs</em>, scene events and a data folder for every addon.
        link: /overcooked-2/std/
      - icon: box
        title: Level content
        details: Addons add <em>new foods</em>, <em>cooking stations</em>, recipes, <em>movement</em> and animations that levels can use.
        link: /overcooked-2/std/content
      - icon: map
        title: Level editor
        details: Build kitchens inside the game with <em>keyboard and mouse</em>. Place counters, crates, hobs and hatches, then set the recipes and the time.
        link: /overcooked-2/levels/editor
      - icon: upload
        title: Custom levels
        details: Share levels on the launcher's <em>Levels</em> tab and press <em>Play in game</em> to jump straight into one.
        link: /overcooked-2/levels/
      - icon: flag
        title: Showcase levels
        details: Four kitchens built from addons, from a <em>dungeon</em> with a thieving rat to a <em>clock tower</em> bakery, a <em>volcano</em> forge and an <em>airship</em> galley.
        link: /overcooked-2/levels/#showcase-levels
      - icon: play
        title: Play together
        details: The host's custom level loads for <em>every player on Swofty Launcher</em>, and the lobby shows who is missing an addon.
        link: /overcooked-2/levels/online

developers:
  text: Swofty Launcher is <em>open source</em>, with a hook system built for modders. Addons <em>hook game functions by name</em>, with <em>priorities</em> and <em>chaining</em> so several addons can change the same function.
  actions:
    - { icon: book, text: Modding docs, link: /reference/, style: solid }
    - { icon: chip, text: Plugin SDK, link: /reference/addons/native-plugins, style: outline }
    - { icon: code, text: Game API, link: /reference/game/, style: outline }

cta:
  text: Interested? Read the <em>installation guide</em> to set up Swofty Launcher, or the <em>docs</em> to start making addons and mods.
  actions:
    - { icon: download, text: Installation guide, link: /guide/installation }
    - { icon: book, text: Docs, link: /reference/ }
    - { icon: github, text: Source, link: https://github.com/Swofty-Developments/SwoftyLauncher }
---

<Landing>
<template #code>

```cpp
#include <swofty/mixin.hpp>
#include <swofty/game/fe_home.hpp>

using namespace swofty::game;

SWOFTY_WRAP(FeHome_Handle_Command, uint64_t, FEHomeViewModel *vm, NeStr **cmd)
{
    if (swofty::str_eq(*cmd, "example.open_page"))
        return open_page(vm);
    return orig(vm, cmd);
}
```

</template>
</Landing>
