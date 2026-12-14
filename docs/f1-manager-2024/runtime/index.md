---
title: load(std)
description: An addon that draws interface or reacts to the race has an entry module exporting load(std) and the components its records name. Swofty Std calls load once in each of the game's views and isolates an addon that fails.
---

# load(std)

An addon that draws its own interface or reacts to the race has an **entry module**: an AMD module under `ui/swofty/addons/<id>/` that exports `load(std)` and the components its records name. `swofty.json`'s `entry` points at it. Swofty Std calls `load` once in each of the game's views: the main menu, the team hub and the race weekend are separate pages. Every component gets the same `std` as `props.std`.

```text
yourname.lap-alerts/
├── swofty.json
├── registry/
│   └── alerts.json
└── ui/swofty/addons/yourname.lap-alerts/
    ├── main.js
    └── main.css
```

```json [swofty.json]
{
  "id": "yourname.lap-alerts",
  "name": "Lap Alerts",
  "version": "1.0.0",
  "author": "Your Name",
  "description": "A banner for each flag and a page with the session's alerts.",
  "compat": { "game": "f1_manager_24", "std": "^1" },
  "entry": "swofty/addons/yourname.lap-alerts/main.js"
}
```

```json [registry/alerts.json]
{
  "records": [
    { "registry": "menu.page", "key": "alerts", "data": { "title": "Lap alerts", "component": "AlertsPage" } },
    { "registry": "option", "key": "seconds", "data": { "type": "slider", "label": "Banner time", "min": 2, "max": 10, "step": 1, "default": 4 } }
  ]
}
```

```js [ui/swofty/addons/yourname.lap-alerts/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const alerts = [];

    function Banner(props) {
        return props.std.h("div", { className: "la-banner la-" + props.name }, props.text);
    }

    function AlertsPage(props) {
        const h = props.std.h;
        return h("div", { className: "la-page" }, alerts.map((a, i) => h("div", { key: i }, "Lap " + a.lap + "  " + a.text)));
    }

    exports.AlertsPage = AlertsPage;

    exports.load = function (std) {
        const show = (name, text) => {
            alerts.push({ lap: std.race.session.lap, text });
            const banner = std.ui.mount("weekend.top", Banner, { name, text }, { live: false });
            std.after(std.option("seconds", 4) * 1000, () => banner.remove());
        };
        std.css("main.css");
        std.events.on("flag", (e) => show(e.name, e.name.replace(/-/g, " ").toUpperCase()));
        std.events.on("fastest-lap", (e) => {
            const driver = std.race.driver(e.driverId);
            show("fastest-lap", "FASTEST LAP " + (driver ? driver.code : ""));
        });
        std.log.info("lap alerts ready");
    };
});
```

<!-- TODO(docs): from the uicore lane's core/core.js std object (1730cfa83; setOption, screen.weekend and covered 6dd5c3ece). Prove the example in game. -->

## The std object

```js
std.version                 // Swofty Std's version, "1.0.0"
std.addon                   // { id, name, version, author, base }: base is the URL of the addon's folder
std.options                 // a copy of the option values: the player's, else each option's default
std.option(key, fallback)   // one option's value, or fallback when it has none; follows in-game changes
std.setOption(key, value)   // changes one of the addon's options at once, as the SWOFTY menu does
std.log                     // info, warn, error, debug
std.h                       // the game's Preact h, with render guards
std.preact                  // the game's Preact
std.css(path)               // adds a stylesheet from the addon's folder
std.url(path)               // the absolute URL of a file in the addon's folder
std.race                    // the live race: see std.race
std.events                  // what happens in the game: see std.events
std.ui                      // interface that replaces nothing: see std.ui
std.menu                    // the SWOFTY menu: see std.menu
std.screen                  // { current, view, weekend, covered, is(id) }: the screen showing and the game's view
std.every(ms, callback)     // calls callback every ms
std.after(ms, callback)     // calls callback once, after ms
std.game                    // the escape hatch, unsupported: see below
```

- [`std.race`](./race): the session, the cars, the drivers and the teams.
- [`std.events`](./events): flags, laps, pit stops, screens, options.
- [`std.ui`](./ui): components in named areas.
- [`std.menu`](./menu): open and close the SWOFTY menu.
- [Changing an option](/f1-manager-2024/registries/option#changing-an-option): `std.setOption` and the SWOFTY menu.

`std.css`, `std.every`, `std.after`, `std.events.on` and `std.ui.mount` give a handle with `remove()`. Swofty Std removes them all when the addon fails. `std.screen.current` is `weekend`, `mainmenu`, `hub` or `other`. In a race weekend, `std.screen.weekend` is the game's screen name, such as `Race` or `PitOptions`, and `std.screen.covered` is `true` while a full-screen page covers the race or practice view.

## When an addon fails

`load` throwing, a component throwing, or a promise `load` returns rejecting fails the addon. Swofty Std takes out everything it mounted, its replaced elements come back, and the error shows on its entry in the SWOFTY menu and in the launcher log. The game's views and every other addon go on.

A component made with `std.h` that throws while drawing logs the error and draws nothing. The game's Preact has no error boundaries: a component made with the game's own `h` that throws freezes the whole view until the game restarts. Make every element with `std.h`.

## The log

```js
std.log.info("banner shown", name);
std.log.warn("no leader yet");
std.log.error("draw failed", error);   // an Error logs its stack
std.log.debug({ lap: 12 });            // objects log as JSON
```

Each line carries the addon's id and goes to the SWOFTY menu's **Log** page and the Gameface console.

## std.game

`std.game` loads the game's own modules and sends and receives its engine events. It is unsupported: what it reaches can change with any game update, and nothing in it is checked or isolated. Anything an addon needs from it twice becomes a standard library feature instead: ask for it.

```js
std.game.require(path)      // loads one of the game's modules
std.game.peek(path)         // a game module already loaded, or null
std.game.modules()          // the game modules Swofty Std holds
std.game.engine             // the engine's events
std.game.data               // get, getMany, children, watch, watchChildren: the game's data store
std.game.hide(selector)     // hides stock interface by CSS selector
std.game.cssText(text)      // adds CSS text
std.game.elements()         // which stock elements are hidden, replaced or overlaid, and by whom
std.game.registry()         // a copy of the session's registry
```

<!-- TODO(docs): std.game's members from the uicore lane's core/core.js (1730cfa83). -->
