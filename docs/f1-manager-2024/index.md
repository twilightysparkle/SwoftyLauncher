---
layout: false
title: Swofty Launcher
titleTemplate: Addons on Windows and Linux
description: Swofty Launcher runs F1 Manager 2024 with addons. Addons declare records on Swofty Std - custom tracks, database changes, strings, images, replaced interface elements - and the DB Editor edits career saves.

hero:
  name: Swofty Launcher
  tagline: Bringing <em>mod support</em> to
  download:
    windows: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.exe
    linux: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller-linux.zip
    both: https://cdn.swofty.net/launcher/latest/SwoftyLauncherInstaller.zip
    manual: /guide/installation
  docs: /f1-manager-2024/guide/

links:
  - { icon: book, text: Documentation, link: /f1-manager-2024/guide/ }
  - { icon: sliders, text: F1 Manager 2024 on Steam, link: https://store.steampowered.com/app/2591280/ }
  - { icon: github, text: Source Code, link: https://github.com/Swofty-Developments/SwoftyLauncher }
  - { icon: tag, text: Releases, link: https://github.com/Swofty-Developments/SwoftyLauncher/releases }

intro: Pick <em>F1 Manager 2024</em> in the game switcher in the top bar and it becomes an F1 Manager 2024 launcher, with its own <em>Library</em>, <em>DB Editor</em> and <em>Discover</em> section. <em>Play</em> builds your addons into the game and starts it, with a <em>SWOFTY</em> button on its main menu.

platforms:
  - { icon: windows, text: Windows, the Steam and Epic Games Store builds }
  - { icon: linux, text: Linux, the Steam build under Proton }

featuresTitle: F1 Manager 2024 in <em>the same launcher</em>
features:
  - icon: layers
    title: Library
    details: Install addons from a <em>zip</em> or a <em>folder</em>, turn them on and off and uninstall them. The game keeps them, even started from <em>Steam's library</em>.
    link: /f1-manager-2024/guide/playing#library
  - icon: data
    title: DB Editor
    details: Open a <em>career save</em> and change drivers, staff, teams, facilities, the car and the calendar. A backup is kept before every save.
    link: /f1-manager-2024/guide/db-editor
  - icon: flag
    title: Custom tracks
    details: Track addons add a track at an id of its own, next to the stock calendar, with its own name, minimap and scenery.
    link: /f1-manager-2024/guide/tracks
  - icon: chip
    title: Swofty Std
    details: Addons declare <em>records</em>, such as a track, a database change or a stock element to replace, and the standard library applies them. Most need no code.
    link: /f1-manager-2024/std/
  - icon: code
    title: Interface addons
    details: Replace the <em>timing tower</em> or any named stock element, or draw your own panels, with <em>std.race</em> for the live race.
    link: /f1-manager-2024/registries/ui-element
  - icon: sliders
    title: Database changes
    details: <em>db</em> records change the game's database for new careers, merged at <em>Play</em> in load order.
    link: /f1-manager-2024/registries/db

developers:
  text: An F1 Manager 2024 addon is a <em>swofty.json</em> and its <em>records</em>. An addon that draws interface adds an entry module with <em>load(std)</em>.
  actions:
    - { icon: book, text: Records and registries, link: /f1-manager-2024/std/, style: solid }
    - { icon: code, text: Your first addon, link: /f1-manager-2024/addons/, style: outline }
    - { icon: layers, text: Registries, link: /f1-manager-2024/registries/track, style: outline }

cta:
  text: Read the <em>installation guide</em> to set up Swofty Launcher, then pick <em>F1 Manager 2024</em> in the game switcher in the top bar.
  actions:
    - { icon: download, text: Installation guide, link: /guide/installation }
    - { icon: book, text: Docs, link: /f1-manager-2024/guide/ }
    - { icon: github, text: Source, link: https://github.com/Swofty-Developments/SwoftyLauncher }
---

<Landing>
<template #code>

```json
{
  "records": [
    { "registry": "track", "key": "bahrain-reverse", "data": { "slot": "new", "id": 43, "base": "bahrain", "layout": "reverse", "name": "Bahrain Reverse", "laps": 57 } },
    { "registry": "ui.element", "key": "race.timing_tower", "data": { "mode": "replace", "component": "TimingTower" } },
    { "registry": "db", "key": "monaco-laps", "data": { "set": { "table": "Races_Tracks", "where": { "TrackID": 6 }, "values": { "Laps": 100 } } } }
  ]
}
```

</template>
</Landing>
