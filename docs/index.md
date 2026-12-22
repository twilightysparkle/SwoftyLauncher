---
layout: false
title: Swofty Launcher
titleTemplate: Addons, multiplayer and mods on Windows and Linux
description: Swofty Launcher is a launcher and mod loader for F1 25, Overcooked 2 and F1 Manager 2024 on Windows, Linux and the Steam Deck. Install addons from one browser, race friends in rooms and Co-op careers, and press Play.

hero:
  name: Swofty Launcher
  tagline: Addons, multiplayer and more for
  text: One launcher for your modded games. Install addons from one browser, race your friends in <em>rooms</em> and <em>Co-op careers</em>, and press <em>Play</em>.
  download:
    windows: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.exe
    linux: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller-linux.zip
    both: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.zip
    manual: /guide/installation
  docs: /guide/

showcase:
  - id: home
    title: Home
    text: Your games, what's new and who's online, with Play always one click away in the top bar.
    alt: The Home page with the F1 25 banner, the latest news, the changelogs and the friends dock on the right
  - id: library
    title: Library
    text: Turn addons on and off per profile, set their load order and change their settings. Each addon wears its category, and updates are one click.
    alt: The Library page with a profile's addons in load order, each with a coloured category box beside its switch, and an addon's settings open
  - id: discover
    title: Discover
    text: Browse every addon by category, creator or what's trending this month, and install it with one click.
    alt: The Discover page with the addons trending this month and the cards of recently updated addons
  - id: multiplayer
    title: Multiplayer
    text: Create a room or join one with a code. Joining installs the host's addons and tracks for you.
    alt: A multiplayer room with six players in the lobby and the steps to join the race
  - id: coop
    title: Co-op
    text: Play one career with a friend, with the Career Mode Editor, Progressive Career and season careers.
    alt: A Co-op room continuing a saved two-player career, with its steps and both players
  - id: friends
    title: Friends
    text: The friends dock stays beside every page. See who's online and what they're playing, message them, and invite them straight into your room.
    alt: The friends dock open beside the Multiplayer page, with your lobby, your friends and a conversation with Jordi
  - id: timetrial
    title: Time Trial
    text: Leaderboards for every track, stock and addon, with the fastest laps to race against as ghosts.
    alt: The Time Trial page with each season's leaderboard and the global ranking

steps:
  - icon: download
    title: Download the launcher
    text: On Windows, Linux or the Steam Deck. It finds your games in Steam and the EA app.
  - icon: puzzle
    title: Pick your addons
    text: Install them from Discover, or drop mods and track zips onto the launcher.
  - icon: play
    title: Press Play
    text: The launcher applies your addons and starts the game. F1 25 goes back to vanilla when you quit.

multiplayer:
  eyebrow: Multiplayer
  title: Race your friends, <em>with your addons</em>
  text: A room puts up to 10 players on one grid. Before the race, everyone gets the host's addons, seasons and tracks, so every car on the grid matches.
  features:
    - icon: flag
      title: Rooms
      text: Public or private with a code, up to 10 players. Joining installs whatever the host runs.
    - icon: users
      title: Co-op careers
      text: Two players in one career, with the Career Mode Editor, Progressive Career and season careers.
    - icon: user-plus
      title: Friends and invites
      text: Online status, what everyone is playing, messages, and invites that pop up in the launcher.
    - icon: chat
      title: Room chat
      text: Talk while the host picks the tracks and the weather.
    - icon: trophy
      title: Time Trial boards
      text: Leaderboards on stock and addon tracks, checked for cheats, with rival ghosts in the game.
  others:
    - game: Overcooked 2
      art: /games/overcooked-2.png
      title: Custom levels online
      text: The host's custom level loads for every player on Swofty Launcher, and the lobby shows who is missing an addon.
      link: /overcooked-2/levels/online
  note: F1 25 multiplayer is open to <a href="/using/donate">supporters</a>.

addons:
  eyebrow: Addons
  title: "{addons} addons from <em>{creators} creators</em>"
  text: Whole seasons, new cars, community tracks, careers, AI and physics overhauls and broadcast graphics, downloaded <em>{downloads}</em> times. Every one installs from the launcher in one click.
  actions:
    - { icon: compass, text: How Discover works, link: /using/addon-browser, style: solid }
    - { icon: upload, text: Publish your own, link: "https://publish.f1.swofty.net", style: outline }

games:
  eyebrow: Games
  title: One launcher, <em>three games</em>
  list:
    - id: f1-25
      name: F1 25
      art: /games/f1-25.png
      status: Available
      summary: Seasons back to 2008, new cars, community tracks and addons that change the engine itself.
      docs: /guide/
      docsText: F1 25 docs
      visual: f1-menu
      features:
        - icon: chip
          title: Addons
          text: Data addons change the database, text and archives. Code addons hook the engine, from new menus to bigger grids.
          link: /using/addons
        - icon: calendar
          title: Seasons and cars
          text: Whole seasons from 2008 on, with their teams, drivers, cars, engines and sounds.
          link: /using/addons
        - icon: flag
          title: Community tracks
          text: Import track zips on the Mods page and race on them as extra tracks.
          link: /using/mods#tracks
        - icon: box
          title: Mods
          text: Drop .serps packages and zips of .erp archives onto the Mods page, as the Simplified Suite loads them.
          link: /using/mods
        - icon: data
          title: DB Editor
          text: Change drivers, teams, line-ups, the calendar, points and any other database value.
          link: /using/db-editor
        - icon: layers
          title: Profiles
          text: Separate setups like Vanilla, 26 car grid or Classic tracks, each with its own addons and mods.
          link: /using/profiles
        - icon: sliders
          title: Settings in the game
          text: Change addon options from the game's main menu, in ADDON SETTINGS under Career.
          link: /using/swofty-mod
        - icon: offline
          title: Vanilla when you want it
          text: Modded sessions stay out of the game's online modes, and launching from Steam stays vanilla.
          link: /reference/safety
    - id: overcooked-2
      name: Overcooked 2
      art: /games/overcooked-2.png
      status: Available
      summary: Custom kitchens, new foods and stations, and a level editor inside the game.
      docs: /overcooked-2/
      docsText: Overcooked 2 site
      visual: oc2-levels
      features:
        - icon: chip
          title: Swofty Core
          text: Starts with the game, loads your addons and adds a MODS tab to the main menu.
          link: /overcooked-2/core
        - icon: map
          title: Level editor
          text: Build kitchens in the game with keyboard and mouse, then set the recipes and the time.
          link: /overcooked-2/levels/editor
        - icon: upload
          title: Custom levels
          text: Share levels on the launcher's Levels tab and press Play in game to jump straight in.
          link: /overcooked-2/levels/
        - icon: box
          title: Level content
          text: New foods, cooking stations, recipes, movement and animations that levels can use.
          link: /overcooked-2/std/content
        - icon: code
          title: C# addons
          text: .NET 3.5 assemblies with a swofty.json that patch the game with Harmony.
          link: /overcooked-2/addons/
        - icon: users
          title: Play together
          text: The host's level loads for everyone, and the lobby shows who is missing an addon.
          link: /overcooked-2/levels/online
    - id: f1-manager-2024
      name: F1 Manager 2024
      art: /games/f1-manager-2024.png
      status: Available
      summary: Edit any career save, put new tracks on your calendar and change addon options inside the game.
      docs: /f1-manager-2024/
      docsText: F1 Manager 2024 docs
      shots:
        - id: f1m-drivers
          title: Drivers
          text: Every driver by team, with their profile and contract open to edit.
          alt: The DB Editor's Drivers page with drivers grouped by team and Charles Leclerc's profile and contract open
        - id: f1m-car
          title: Car
          text: Compare every team part by part, then change the figures.
          alt: The DB Editor's Car performance page with bars comparing each team's engine above a table of figures
        - id: f1m-calendar
          title: Calendar
          text: The season's rounds with their dates, formats and weather.
          alt: The DB Editor's Calendar page with a picture, date, format and weather for each round
      features:
        - icon: data
          title: DB Editor
          text: Drivers, teams, the car, parts, facilities, staff, regulations, the calendar, news and history, with undo.
        - icon: swap
          title: Swap tracks
          text: Change which track a career round uses, and put the real track back whenever you like.
        - icon: flag
          title: Custom tracks
          text: Track addons get new track slots of their own, so no stock round is replaced.
        - icon: sliders
          title: SWOFTY menu
          text: A settings page in the game, from the main menu and the pause menu, with every addon's options.
        - icon: layers
          title: Library and profiles
          text: The same Library as F1 25, with profiles, folders and load order.
        - icon: undo
          title: Restore
          text: Play applies your addons and keeps them between sessions. Restore puts the game back exactly as it was.
        - icon: code
          title: Standard library
          text: Addons add tracks, movies, menu pages, options and news as records.

creators:
  eyebrow: For creators
  title: Built for <em>modders</em>
  text: Addons <em>hook game functions by name</em>, with <em>priorities</em> and <em>chaining</em> so several addons can change the same function. Publish from the browser and every player can install your addon from Discover.
  points:
    - Typed C++ APIs for the game's systems, and C# with Harmony for Overcooked 2
    - Registries and layers, so addons stack instead of overwriting each other
    - Per-addon download and player stats on the publishing site
  actions:
    - { icon: book, text: Modding docs, link: /reference/, style: solid }
    - { icon: upload, text: Publish an addon, link: "https://publish.f1.swofty.net", style: outline }
    - { icon: code, text: Game API, link: /reference/game/, style: outline }

platforms:
  - { icon: windows, text: Windows 10 and 11 }
  - { icon: linux, text: Linux with Steam and Proton }
  - { icon: deck, text: Steam Deck }

cta:
  title: Ready to <em>play</em>?
  text: Download the launcher, or read the installation guide first.
---

<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->
<!-- docs/public/screenshots/hero-launcher.png (also the og:image in config.ts) and gallery-launcher.png -->

<Home>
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
</Home>
