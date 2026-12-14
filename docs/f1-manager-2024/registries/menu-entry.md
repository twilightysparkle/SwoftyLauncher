---
title: menu.entry
description: A menu.entry record puts a button in F1 Manager 2024's main menu that opens a SWOFTY menu page.
---

# menu.entry

A `menu.entry` record puts a button in the game's main menu, next to the **SWOFTY** button. It opens a SWOFTY menu page.

```json [registry/menu.json]
{
  "records": [
    { "registry": "menu.page", "key": "notes", "data": { "title": "Race notes", "component": "NotesPage" } },
    { "registry": "menu.entry", "key": "notes-button", "data": { "label": "[RACE_NOTES_BUTTON]", "opens": "notes", "icon": "img/notes.svg" } },
    { "registry": "string", "key": "RACE_NOTES_BUTTON", "data": { "en": "RACE NOTES", "de": "RENNNOTIZEN" } }
  ]
}
```

- **`label`**: the button's text, or a [`string`](./string) key in brackets, such as `[RACE_NOTES_BUTTON]`, for a text in each language.
- **`opens`**: the [`menu.page`](./menu-page) to open: a key of this addon's pages, another addon's page as `<addon id>/<key>`, or `swofty` for the SWOFTY menu on the page it showed last.
- **`icon`**: a PNG or SVG in the addon's folder `ui/swofty/addons/<id>/`. Optional.

<!-- TODO(docs): from the uicore lane's schema (std/schemas/menu.entry.json, committed). Check where the buttons sit and their order once the runtime applies them. -->
