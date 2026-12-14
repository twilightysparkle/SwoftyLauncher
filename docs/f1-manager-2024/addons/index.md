---
title: Your first addon
description: Hello Weekend, the example F1 Manager 2024 addon on Swofty Std. Records for its options and its SWOFTY menu page, and an entry module that draws a box in the race view with the session, the lap and the flag. Every file first, then what each part does.
---

# Your first addon

Hello Weekend puts a box in the race view with the session, the lap and the flag, shows its own banner for every new fastest lap, and adds a **Hello** page to the **SWOFTY** menu, with an optional button for it on the main menu. Its page, its button and its banner are records; its entry module draws them.

An F1 Manager 2024 addon is JSON, JavaScript and CSS. Nothing builds it.

## The files

```text
hello-weekend/
├── swofty.json
├── registry/
│   └── hello.json
└── ui/swofty/addons/swofty.hello-weekend/
    ├── main.js
    └── main.css
```

<<< @/../games/f1_manager_24/examples/hello-weekend/swofty.json{json} [swofty.json]

<<< @/../games/f1_manager_24/examples/hello-weekend/registry/hello.json{json} [registry/hello.json]

<<< @/../games/f1_manager_24/examples/hello-weekend/ui/swofty/addons/swofty.hello-weekend/main.js{js} [ui/swofty/addons/swofty.hello-weekend/main.js]

<<< @/../games/f1_manager_24/examples/hello-weekend/ui/swofty/addons/swofty.hello-weekend/main.css{css} [ui/swofty/addons/swofty.hello-weekend/main.css]

## Install and play

```sh
swofty --game f1_manager_24 addons install games/f1_manager_24/examples/hello-weekend
swofty --game f1_manager_24 play
```

**Play** in the launcher, with F1 Manager 2024 picked, does the same. Start a race weekend: the box sits in the top-right corner of the race view, clear of the game's panels.

```text
HELLO WEEKEND
Race                 Lap 12 / 57
Yellow flag
```

The last line shows while a flag or a safety car is out: `Yellow flag`, `Safety car`, `Safety car in this lap`, `Virtual safety car`, `VSC ending`, `Red flag` or `Chequered flag`.

Every new fastest lap of the session, by any driver, shows the addon's banner at the top of the race view for 6 seconds, with the driver and the time. The game's own banner shows only the player's drivers, so the addon hides it.

The **SWOFTY** menu has the **Hello** page. With **Main menu button** on, **HELLO** on the main menu, next to **SWOFTY**, opens it too:

```text
Hello from Hello Weekend 0.2.2
Box: Top right, flag shown.
0 laps completed by all cars since the view loaded; last flag none.
```

**Log** has the addon's lines, tagged with its id:

```text [Log]
02:20:39.956 INFO core: Swofty Std 1.0.0 (core 0.2.0) starting in RaceWeekend (coui://UIGameFace/swofty/)
02:20:40.355 INFO core: options bridge connected: menu changes reach every screen and the launcher
02:20:40.365 INFO core: 1 addon(s) in the registry, 0 custom track(s)
02:20:40.368 INFO swofty.hello-weekend: loaded in RaceWeekend, box in weekend.top-right
02:20:40.368 INFO core: loaded swofty.hello-weekend 0.2.2 in 3 ms
02:20:40.370 INFO core: ready: 1 loaded, 0 failed
02:21:13.872 INFO swofty.hello-weekend: session P1 (practice) started
02:27:20.120 INFO swofty.hello-weekend: fastest lap Leclerc 1:35.566
02:28:55.619 INFO swofty.hello-weekend: fastest lap Leclerc 1:35.459
02:29:46.871 INFO swofty.hello-weekend: fastest lap Alonso 1:34.892
```

<!-- TODO(docs): the Log block is the uicore lane's run 011914 in Bahrain FP1 with Hello Weekend 0.2.1 (proof/uicore/hello021/practice-log.png), with its test addon's lines taken out, its counts made 1 and the version 0.2.2. Replace the Hello page's text with the real one from a proof. -->

## What each part does

- **`swofty.json`** names the addon and its entry module, asks for Swofty Std 1 in `compat.std`, and lists three options the player sets in the Library. See [swofty.json](./manifest) and [`option`](/f1-manager-2024/registries/option).
- **`registry/hello.json`** holds three records: a [`menu.page`](/f1-manager-2024/registries/menu-page) for the **Hello** page, a [`menu.entry`](/f1-manager-2024/registries/menu-entry) for its button, shown while the `menu_button` option is on, and a [`ui.element`](/f1-manager-2024/registries/ui-element) that overlays `race.fastest_lap`: it hides the game's fastest lap banner and draws the addon's in its area. See [Records and registries](/f1-manager-2024/std/).
- **`main.js`** is an AMD module that exports `load` and the components the records name, `HelloPage` and `FastestLapBanner`. Swofty Std calls `load` once in every view of the game: the main menu, the team hub and the race weekend are separate pages. See [load(std)](/f1-manager-2024/runtime/).
- Every component gets `props.std`. Components the records name and mounted ones draw again four times a second.
- **`std.option`** reads an option: the player's value, or the default.
- **`std.css`** adds `main.css` from the addon's folder, and **`std.ui.mount`** puts the box in a corner of the race weekend view. See [std.ui](/f1-manager-2024/runtime/ui).
- **`std.race`** is the live race: the session's kind, lap, flag and fastest lap, and the drivers and teams. See [std.race](/f1-manager-2024/runtime/race).
- **`std.events.on`** listens to `lap`, `flag`, `fastest-lap` and `session:start`, and to `option`: a new **Corner** in the **SWOFTY** menu moves the box at once. **Show the flag** applies on the next draw. See [std.events](/f1-manager-2024/runtime/events).
- **`std.log`** writes to the **Log** page, tagged `swofty.hello-weekend`.

## Sharing it

Zip the addon folder, with `swofty.json` at the root of the zip. **Install addon…** in the Library takes the zip.
