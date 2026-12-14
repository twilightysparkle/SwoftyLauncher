---
title: std.menu
description: std.menu opens and closes the SWOFTY menu in game, a page like the game's Settings, on one of its tabs. The pages themselves are menu.page records.
---

# std.menu

The **SWOFTY** menu is Swofty Std's own page in game, built like the game's **Settings** from the game's own components. The **SWOFTY** button on the main menu opens it, and so does **SWOFTY** after **SETTINGS** in the options menu at Home, in a race weekend and in a race. Its pages are [`menu.page`](/f1-manager-2024/registries/menu-page) records.

```js
std.menu.open("notes");     // opens the menu on the addon's notes tab
std.menu.open();            // opens it on the page it showed last
std.menu.close();
std.menu.isOpen             // true while the menu shows
```

`std.menu.open` takes a page key of the addon's own, or another addon's page as `<addon id>/<key>`. It opens the menu in any screen, and **B** or **Esc** closes it.

```js [ui/swofty/addons/yourname.race-notes/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function NotesPage(props) {
        return props.std.h("div", null, "Weekend over.");
    }

    exports.NotesPage = NotesPage;

    exports.load = function (std) {
        std.events.on("weekend:end", () => std.menu.open("notes"));
    };
});
```

## The menu

A tab for each page along the top, the page's rows under them, the focused option's description under the rows, and `SWOFTY` in the header with the back button:

- **Addons**: each addon that is on, its name over its version and author, such as `v0.2.2  ·  by Swofty`, then its options as the game's controls: a `toggle` is a check box, a `choice` a stepper and a `slider` a slider. See [Changing an option](/f1-manager-2024/registries/option#changing-an-option). A failed addon shows `Failed:` and its error. With no addon on: `No addons are on. Turn them on in Swofty Launcher's F1 Manager 2024 library.`
- **Tracks**: each custom track, its name over its addon and version, then its minimap and `Bahrain  ·  new track, id 43  ·  57 laps  ·  5.412 km` (`new track, id 43 (off: needs Swofty Std native's track.slots)` while the game can't race it). See [Custom tracks](/f1-manager-2024/guide/tracks). With none: `No custom tracks are on. Turn a track addon on in Swofty Launcher's F1 Manager 2024 library.`
- each addon's pages, by `order`, then in load order.
- **About**: Swofty Std, `The standard library for F1 Manager 2024 addons`; Swofty Core, `The in-game loader`; Swofty Launcher, `Built this game session`; each with its version, and `launcher.swofty.net`.
- **Log**: the last 200 lines of Swofty Std's log.

The keys are the game's Settings keys:

```text
LB / RB, Q / E             previous and next tab
click a tab                that tab
↑ / ↓                      move through the rows
← / →, A, Enter            change the focused option
B, Esc                     back
```

Opened from the options menu, the menu takes its place, as **Settings** does, and back returns to it.

An addon's page draws inside the panel, under the tabs: give it rows and text, not a full screen.

When the main menu's row of buttons can't be found, the **SWOFTY** button sits in the main menu's bottom-right corner instead.

<!-- TODO(docs): from the uicore lane's core/lib/menu.js (70fd78049: AddonsPage, TracksPage, AboutPage, LogPage, LOG_LINES, renderHint, optionControl), lib/entry.js (the main menu and options menu buttons, the fallback) and core.js (std.menu, window.swofty.open), in feat since 981c22666, proven in uicore run7. The Tracks line is Bahrain Reverse's track record (registries/track.md) through TracksPage's join, not a shot. A shot of the page waits for uicore's full-frame shots (not proof/uicore/run7/*.png). -->
