---
title: The template
description: templates/f1-manager-24-addon, a working F1 Manager 2024 addon on Swofty Std to start from. Its own lap counter in place of the game's, with the race leader, and one option. Copy it, rename it, install it.
---

# The template

`templates/f1-manager-24-addon` in the repository is a working F1 Manager 2024 addon. It replaces the race view's lap counter with its own in the race and the sprint, with the race leader under the lap. Copy it, rename it, then install it:

```sh
cp -r templates/f1-manager-24-addon ~/race-clock && cd ~/race-clock
mv ui/swofty/addons/example.weekend-box ui/swofty/addons/yourname.race-clock
# swofty.json: "id": "yourname.race-clock", "name": "Race Clock",
#              "entry": "swofty/addons/yourname.race-clock/main.js"
swofty --game f1_manager_24 addons install .
```

The id, the folder under `ui/swofty/addons/` and `entry` all carry the addon's id. The template is MIT-licensed; your addon can use any licence.

```text
templates/f1-manager-24-addon/
├── swofty.json                                   id, name, version, compat.game f1_manager_24 and compat.std, the entry
├── registry/records.json                         a ui.element record and an option record
├── ui/swofty/addons/example.weekend-box/
│   ├── main.js                                   the entry module
│   └── main.css                                  its styles
├── README.md                                     install steps and rules
└── LICENSE                                       MIT
```

## swofty.json

<<< @/../templates/f1-manager-24-addon/swofty.json{json} [swofty.json]

Change `id`, `name`, `author`, `description` and `entry`. See [swofty.json](./manifest).

## The records

<<< @/../templates/f1-manager-24-addon/registry/records.json{json} [registry/records.json]

The [`ui.element`](/f1-manager-2024/registries/ui-element) record replaces `race.lap_counter` with the module's `LapCounter`. The [`option`](/f1-manager-2024/registries/option) record is the template's one option. Add records here, or in more files under `registry/`. See [Records and registries](/f1-manager-2024/std/).

## The entry module

<<< @/../templates/f1-manager-24-addon/ui/swofty/addons/example.weekend-box/main.js{js} [ui/swofty/addons/example.weekend-box/main.js]

- **`LapCounter`** draws in the stock lap counter's place, four times a second. It gets `props.std`. See [ui.element](/f1-manager-2024/registries/ui-element).
- **`std.race.session`** is the live session: its stage and its lap. **`std.race.leader()`** is the car in first place, with its driver and team. See [std.race](/f1-manager-2024/runtime/race).
- **`std.option("show_leader", true)`** reads the option: the player's value, or the default.
- **`load`** runs once in every view of the game: it adds the styles and logs each session as it starts. See [load(std)](/f1-manager-2024/runtime/) and [std.events](/f1-manager-2024/runtime/events).

<<< @/../templates/f1-manager-24-addon/ui/swofty/addons/example.weekend-box/main.css{css} [ui/swofty/addons/example.weekend-box/main.css]

Gameface lays out with flexbox only. Sizes in `vh` follow the game's resolution. `F1Font`, `DisplayFont` and `ParagraphFont` are the game's fonts, and `--whiteColor` and `--f1Red` its colours. Add your own fonts with [`font`](/f1-manager-2024/registries/font) records.

## Rules

- Do everything in `load(std)`, in what it registers and in the components your records name. An error there fails only this addon: Swofty Std takes out what it mounted and shows the error on its entry in the SWOFTY menu.
- Never ship a stock game file. Hide or replace a stock element with a [`ui.element`](/f1-manager-2024/registries/ui-element) record, and an image with an [`image`](/f1-manager-2024/registries/image) record.
- Keep every file under `ui/swofty/addons/<id>/`. A file elsewhere under `ui/` replaces the game's own and clashes with any other addon that replaces it.
- Make every element with `std.h`, never the game's own `h`. A component made with `std.h` that throws logs the error and draws nothing. See [When an addon fails](/f1-manager-2024/runtime/#when-an-addon-fails).
