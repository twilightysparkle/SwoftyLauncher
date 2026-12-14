---
title: menu.page
description: A menu.page record adds a page to the SWOFTY menu in game, drawn by a component the addon exports.
---

# menu.page

A `menu.page` record adds a page to the **SWOFTY** menu in game. A component the addon's entry module exports draws it.

```json [registry/menu.json]
{
  "records": [
    { "registry": "menu.page", "key": "notes", "data": { "title": "Race notes", "component": "NotesPage" } }
  ]
}
```

```js [ui/swofty/addons/yourname.race-notes/main.js]
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const notes = [];

    function NotesPage(props) {
        const h = props.std.h;
        if (!notes.length)
            return h("div", { className: "notes-empty" }, "Nothing yet. Notes come in during a session.");
        return h("div", { className: "notes" }, notes.map((n, i) => h("div", { key: i, className: "notes-row" }, n)));
    }

    exports.NotesPage = NotesPage;

    exports.load = function (std) {
        std.events.on("flag", (e) => { notes.push("Lap " + std.race.session.lap + ": " + e.name); });
    };
});
```

- **`title`**: the page's name on its tab.
- **`component`**: the name of a component the entry module exports.
- **`order`**: an integer, `0` unless given. The addons' pages sort by `order`, then by load order.

The menu has a tab for each page: **Addons** and **Tracks**, then the addons' pages, then **About** and **Log**. The component draws in the panel under the tabs, like a page of the game's **Settings**: rows and text, not a full screen. [`std.menu.open("notes")`](/f1-manager-2024/runtime/menu) opens this page. A [`menu.entry`](./menu-entry) record puts a button for it in the game's main menu.

A page that throws while drawing shows `This page failed to render. See the log.` in its place.

<!-- TODO(docs): fields from the uicore lane's schema (std/schemas/menu.page.json, committed); the menu's pages, their order and the failed-page text from core/lib/menu.js (1730cfa83; the settings-style page and its panel 70fd78049). -->
