---
title: ui.element
description: A ui.element record hides a named stock element of F1 Manager 2024's interface, or replaces it with a component from the addon. Swofty Std knows where each element is and how to hide it.
---

# ui.element

A `ui.element` record hides a stock element of the game's interface, or replaces or overlays it with a component of the addon. Its key is the element's id from the [catalogue](/f1-manager-2024/catalogues/elements), such as `race.timing_tower`. Swofty Std knows on which screen each element is, how to find it, how to hide it and where to draw its replacement.

Broadcast Tower replaces the timing tower with its own and hides the team radio:

```text
yourname.broadcast-tower/
├── swofty.json
├── registry/
│   └── elements.json
└── ui/swofty/addons/yourname.broadcast-tower/
    ├── main.js
    └── main.css
```

```json [swofty.json]
{
  "id": "yourname.broadcast-tower",
  "name": "Broadcast Tower",
  "version": "1.0.0",
  "author": "Your Name",
  "description": "A TV-style timing tower in the race view.",
  "compat": { "game": "f1_manager_24", "std": "^1" },
  "entry": "swofty/addons/yourname.broadcast-tower/main.js"
}
```

```json [registry/elements.json]
{
  "records": [
    { "registry": "ui.element", "key": "race.timing_tower", "data": { "mode": "replace", "component": "TimingTower", "props": { "rows": 20 } } },
    { "registry": "ui.element", "key": "race.team_radio", "data": { "mode": "hide" } }
  ]
}
```

```js [ui/swofty/addons/yourname.broadcast-tower/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function gapText(car) {
        if (car.position === 1)
            return "Leader";
        return car.interval === null ? "" : "+" + car.interval.toFixed(1);
    }

    function TimingTower(props) {
        const std = props.std;
        const h = std.h;
        const s = std.race.session;
        const cars = std.race.cars.slice(0, props.data.rows);
        return h("div", { className: "bt-tower" },
            h("div", { className: "bt-lap" }, s.totalLaps ? "LAP " + s.lap + "/" + s.totalLaps : s.stageName),
            cars.map((car) => h("div", { key: car.carId, className: "bt-row" + (car.inPit ? " bt-pit" : "") },
                h("span", { className: "bt-pos" }, car.position),
                h("span", { className: "bt-team", style: { backgroundColor: car.team ? car.team.colour : undefined } }),
                h("span", { className: "bt-code" }, car.driver ? car.driver.code : ""),
                h("span", { className: "bt-gap" }, car.inPit ? "PIT" : gapText(car)))));
    }

    exports.TimingTower = TimingTower;

    exports.load = function (std) {
        std.css("main.css");
    };
});
```

```css [ui/swofty/addons/yourname.broadcast-tower/main.css]
.bt-tower { display: flex; flex-direction: column; width: 22vh; background-color: rgba(10, 10, 20, 0.85); font-family: F1Font; color: var(--whiteColor); }
.bt-lap { padding: 0.6vh 1vh; font-size: 1.4vh; }
.bt-row { display: flex; flex-direction: row; align-items: center; height: 2.6vh; padding: 0 1vh; font-size: 1.5vh; }
.bt-pit { opacity: 0.6; }
.bt-pos { width: 2.4vh; }
.bt-team { width: 0.4vh; height: 1.8vh; margin-right: 0.8vh; }
.bt-code { flex: 1; }
.bt-gap { font-size: 1.3vh; }
```

<!-- TODO(docs): from the uicore lane's schema and core/std/elements.js (51356a712, 9cd5fafff). Prove the example in game. -->

## Fields


- **`mode`**:
  - `"replace"` draws the component in the game's own tree in place of the element, so only while the game shows the element.
  - `"overlay"` hides the stock element and keeps the component drawn in the element's area, such as `weekend.left` for `race.timing_tower`, for as long as its screen is up, also when the game wouldn't show the element. The [catalogue](/f1-manager-2024/catalogues/elements) gives each element's area.
  - `"hide"` draws nothing.
- **`component`**: with `replace` and `overlay`, required: the name of a component the addon's entry module exports.
- **`props`**: with `replace` and `overlay`, an object the component gets as `props.data`.
- **`live`**: with `replace` and `overlay`, `true` unless given: the component draws again four times a second as the race moves. `false` draws it once.
- **`when`**: applies the record only while one of the addon's options matches. See [Conditions](/f1-manager-2024/std/#conditions).

<!-- TODO(docs): overlay and when from the uicore lane's schema (d892fc7f3), core/core.js mountOverlays and core/std/elements.js places (6dd5c3ece, d6d1ac4f9); prove both in game. The build claims an element for replace and overlay (build/records.rs, 743c94bf2). -->

The component gets `props.std`, `props.data`, `props.element`, the element's key, `props.stock`, the props the game gave the stock element, and `props.tick`, a number that goes up at every redraw. An overlay's `props.stock` is `null`.

One addon replaces or overlays an element: two such records on one element are a [conflict](/f1-manager-2024/std/conflicts), and the record's `priority` counts. Any number of addons hide it. A replacing component that throws is taken out, the stock element comes back, and the SWOFTY menu shows the error on the addon.

For interface that replaces nothing, such as a new panel, use [`std.ui.mount`](/f1-manager-2024/runtime/ui).
