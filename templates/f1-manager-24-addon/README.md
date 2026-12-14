# F1 Manager 2024 addon

A starting point for an F1 Manager 2024 addon for Swofty Launcher, written against Swofty Std. It draws its own lap
counter, with the race leader, in place of the game's in the race and the sprint. Copy this directory, rename it,
and change `id` in `swofty.json`, the folder under `ui/swofty/addons/` and `entry` to the new id.

## Contents

| Path | What it is |
|---|---|
| `swofty.json` | The manifest: id, version, `compat` (`f1_manager_24`, std `^1`), `kind` `ui` and the entry module |
| `registry/records.json` | The records: replace the stock element `race.lap_counter` with the `LapCounter` component, and the `show_leader` option |
| `ui/swofty/addons/example.weekend-box/main.js` | The entry module: exports `LapCounter`, and `load(std)` adds the stylesheet |
| `ui/swofty/addons/example.weekend-box/main.css` | Its styles |

Everything under `ui/` is packed into the game's UI at the same path under `UIGameface/`, so the addon's files land
in `UIGameface/swofty/addons/<id>/`, next to the std lib.

## Install

There is nothing to build: the addon is JSON, JavaScript and CSS. Install the folder, or a zip of it, from the
launcher's F1 Manager 2024 library, or with the CLI:

```sh
swofty --game f1_manager_24 addons install .
swofty --game f1_manager_24 addons enable example.weekend-box
```

The addon is listed in the game's SWOFTY menu, off the main menu, and its log lines go to the menu's Log page under
its id.

The `show_leader` option is on the addon's page in the launcher and on its row in the SWOFTY menu. A change in the
launcher applies at the next start of the game. A change in the SWOFTY menu applies at once, until the game closes: `std.option` returns the
new value, and records with a `"when": { "option": "show_leader", "is": true }` follow it live.

## Rules

* Change the game's UI through records: `ui.element` replaces or hides a named stock element, `string` and `image`
  replace texts and pictures by key. Never ship a stock game file or write selectors against the game's UI.
* Read the race through `std.race` and `std.events`, never the DataStore.
* Keep every file under `ui/swofty/addons/<id>/`. Paths elsewhere under `ui/` override stock files and clash with
  other addons.
* Build every element with `std.h`. The game's Preact has no error boundaries; components made with `std.h` are
  guarded, so an error is logged instead of freezing the screen.
* Gameface lays out with flexbox only. The game's fonts are `F1Font`, `DisplayFont` and `ParagraphFont`; add your own
  with a `font` record.

The std lib is documented in `games/f1_manager_24/std/README.md` in the Swofty Launcher repository, with the element
ids, image keys and every `std` member.

## Licence

This template is under the MIT licence, see [LICENSE](LICENSE), so addons built from it can use any licence.
