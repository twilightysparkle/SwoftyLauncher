---
title: std.ui
description: std.ui.mount draws a component of the addon in one of Swofty Std's named areas, for interface that replaces no stock element, with styles from the addon's folder.
---

# std.ui

`std.ui.mount(area, Component, props, options)` draws a component in a named area of a screen. It is for interface that replaces nothing, such as a new panel. To replace or hide a stock element, use a [`ui.element`](/f1-manager-2024/registries/ui-element) record.

```js [ui/swofty/addons/yourname.weather-strip/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function Strip(props) {
        const std = props.std;
        const h = std.h;
        const s = std.race.session;
        return h("div", { className: "weather-strip" + (props.compact ? " compact" : "") },
            h("img", { src: std.url("img/clock.svg") }),
            h("span", null, s.timeRemaining === null ? "" : Math.ceil(s.timeRemaining / 60) + " min"),
            h("span", null, s.airTemp === null ? "" : Math.round(s.airTemp) + "°C"));
    }

    exports.load = function (std) {
        std.css("main.css");
        const strip = std.ui.mount("weekend.top-right", Strip, { compact: false });
        std.events.on("session:end", () => strip.update({ compact: true }));
    };
});
```

```css [ui/swofty/addons/yourname.weather-strip/main.css]
.weather-strip { display: flex; flex-direction: row; align-items: center; padding: 0.5vh 1vh; background-color: rgba(0, 0, 0, 0.7); font-family: F1Font; font-size: 1.5vh; color: var(--whiteColor); }
.weather-strip img { width: 1.6vh; height: 1.6vh; margin-right: 0.6vh; }
.weather-strip.compact { padding: 0.2vh 0.6vh; }
```

`mount` gives a handle: `update(props)` merges new props and draws the component again, `remove()` takes it out.

The component gets `props.std` with the props given, and `props.tick`, a number that goes up at every redraw. It draws again four times a second.

```js
std.ui.mount("weekend.top", Banner, { text: "BOX" }, { live: false });   // draws once, then on update()
std.ui.mount("weekend.left", Board, {}, { every: 1000 });                // draws again every second
std.ui.mount("screen.bottom", Clock, {}, { keep: true });                // stays drawn on every screen change
std.ui.areas                                                             // every area name
```

<!-- TODO(docs): from the uicore lane's core/core.js and core/lib/slots.js (1730cfa83); tick and redraws from core.js and lib/guard.js (02398c97b, 6dd5c3ece); raceweekend areas from lib/slots.js (10ad197d6). Prove keep in game. -->

## Areas

```text
weekend.top-left      weekend.top       weekend.top-right
weekend.left          weekend.center    weekend.right
weekend.bottom-left   weekend.bottom    weekend.bottom-right
weekend               the whole screen
                      weekend.* is the session view: the race or practice screen with the timing tower

raceweekend.<area>    every screen of the race weekend, with the same areas
menu.<area>           the main menu
hub.<area>            the team hub
screen.<area>         every screen
```

- An area draws over the stock interface. It ignores the mouse: give an element `pointer-events: auto` to click it.
- Several components in one area stack in a column from its corner, in load order.
- A component is taken out while its screen isn't showing, and drawn again when it shows. A `raceweekend` mount stays up on every screen of the race weekend: the session view, the strategy and pit pages, the results and the cinematics.
- Each mount has its own Preact root: an error in one never breaks another.

## Before load

A [`ui.element`](/f1-manager-2024/registries/ui-element) component can be drawn before the addon's own `load` has run, for example when a save opens straight into a race weekend. Until then it has to draw nothing, and it catches up at its next redraw. A component with `live: false`, or with setup in `componentDidMount`, isn't caught up that way: it keeps `this` there (and drops it in `componentWillUnmount`), and `load` finishes the setup on it or calls its `forceUpdate()`.

```json [registry/banner.json]
{ "records": [{ "registry": "ui.element", "key": "race.fastest_lap", "data": { "mode": "overlay", "component": "Banner" } }] }
```

```js [ui/swofty/addons/yourname.fastest-lap/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    let title = null;

    exports.Banner = function (props) {
        return title === null ? null : props.std.h("div", { className: "banner" }, title);
    };

    exports.load = function (std) {
        title = "FASTEST LAP";
    };
});
```

## Redraws

The game's Preact skips a component whose props and state haven't changed. A function component made with `std.h` always redraws with its parent, so it can read `std.race` while it draws. A class component keeps the game's rule unless it has its own `shouldComponentUpdate`; the changing `props.tick` from a live mount, a live [`ui.element`](/f1-manager-2024/registries/ui-element) or a menu page redraws it with them.

## Styles

```js
std.css("main.css");                 // a stylesheet from the addon's folder; its url()s resolve next to it
std.url("img/clock.svg");            // the file's absolute URL, for <img src> and inline styles
```

Gameface, the game's interface engine, lays out with flexbox only. Sizes in `vh` follow the game's resolution. The game's fonts are `F1Font`, `DisplayFont` and `ParagraphFont`, and its colours CSS variables such as `--whiteColor` and `--f1Red`. Fonts of your own come from [`font`](/f1-manager-2024/registries/font) records.

Gameface drops a declaration whose `var()` has a fallback, and the property isn't drawn:

```css
.box { border-top: 0.4vh solid var(--f1Red, #e10600); }   /* no border */
.box { border-top: 0.4vh solid var(--f1Red); }            /* the game's red, from css/project/Shared.css */
```
