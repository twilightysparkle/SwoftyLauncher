---
title: option
description: An option record is a setting of the addon the player changes in the launcher or in the SWOFTY menu, read in game from std.options. The options list in swofty.json stays valid and becomes option records.
---

# option

An `option` record is a setting the player changes in the launcher or in the game's **SWOFTY** menu. In game, the addon reads the value from `std.options`.

```json [registry/options.json]
{
  "records": [
    {
      "registry": "option",
      "key": "corner",
      "data": {
        "type": "choice",
        "label": "Corner",
        "description": "Where the box sits in the race view.",
        "values": [
          { "value": "top-right", "label": "Top right" },
          { "value": "top-left", "label": "Top left" },
          { "value": "bottom-left", "label": "Bottom left" },
          { "value": "bottom-right", "label": "Bottom right" }
        ],
        "default": "top-right"
      }
    },
    {
      "registry": "option",
      "key": "show_flag",
      "data": { "type": "toggle", "label": "Show the flag", "description": "Show the current flag under the lap.", "default": true }
    },
    {
      "registry": "option",
      "key": "opacity",
      "data": { "type": "slider", "label": "Opacity", "min": 20, "max": 100, "step": 5, "default": 85 }
    }
  ]
}
```

```js
std.options.corner                  // "top-right", or the player's pick
std.option("opacity", 85)           // the value, or 85 when the addon has none
std.setOption("corner", "top-left")  // changes it at once, as the SWOFTY menu does
```

- The key is the option's id.
- **`type`**: `toggle`, `choice` or `slider`, as F1 25 addons' [option types](/reference/addons/settings#option-types), or `text`, which F1 25 addons don't have.
- **`default`**: required. A boolean for `toggle`, a number for `slider`, one of `values` for `choice`, a string for `text`.
- **`label`**, **`description`**: shown in the addon's panel in the Library and on the **SWOFTY** menu's **Addons** tab, where the description shows under the list while the option is focused.
- **`values`**: required for `choice`. Each is a string, or `{ "value", "label" }`.
- **`min`**, **`max`**: required for `slider`. **`step`** is optional.
- An option can switch a record on and off: see [Conditions](/f1-manager-2024/std/#conditions).
- **`text`**: a free string any value of which fits. It shows as read-only text in the SWOFTY menu and the launcher, so a `text` option is for a value the launcher or another tool sets, usually with `hidden`.
- **`hidden`**: `true` keeps the option out of the launcher's settings and the **SWOFTY** menu. The addon still reads its value: the default, unless `std.setOption` changes it.

The `options` list in `swofty.json` stays valid: each entry becomes an `option` record with its `id` as the key.

## Changing an option

An option has one value, changed in the addon's panel in the Library or in the game's **SWOFTY** menu. The launcher keeps it in `addon-data/<id>/options.json`. A change in the Library reaches the game at its next start: the value goes into the build. See [Library](/f1-manager-2024/guide/playing#library).

In game, the **SWOFTY** menu's **Addons** tab lists each addon's options under its name, as the game's own **Settings** controls: a `toggle` is a check box, a `choice` a stepper through its values, and a `slider` a slider by its `step`, between `min` and `max`. The focused option's `description` shows under the list:

```text
Hello Weekend
v0.2.2  ·  by Swofty
Corner                                             <  Top right  >
Show the flag                                                  [x]
Main menu button                                               [ ]
──────────────────────────────────────────────────────────────────
Where the box sits in the race weekend view.
```

They work as in the game's **Settings**: a click, or up and down to move through the rows and left, right or **A** to change the focused one. See [the SWOFTY menu's keys](/f1-manager-2024/runtime/menu#the-menu). The change applies at once:

- `std.option` and `std.options` return the new value.
- The [`option` event](/f1-manager-2024/runtime/events) fires.
- Every record with a [`when`](/f1-manager-2024/std/#conditions) on the option follows it.

An in-game change reaches every screen: the main menu, team management and the race weekend. The launcher saves it in `addon-data/<id>/options.json`, the file the Library's settings use, so the next start keeps it.

![Hello Weekend's box at the bottom left of the race view: Race, Lap 1 / 57, Yellow flag](/screenshots/f1-manager-2024/hello-weekend-bottom-left.png)

<!-- TODO(docs): from the uicore lane's core/core.js (setOption, optionsOf), 6dd5c3ece, and core/lib/menu.js (AddonsPage, optionControl, renderHint), 70fd78049; schema 9cd5fafff. The text block is a sketch of the Addons tab from the code, not a shot: a shot of the page waits for uicore's full-frame shots (not proof/uicore/run7/*.png). The old popup's shot of the race (br-14) is gone with the popup. In-game changes reach every screen through the launcher's options bridge: the core's core/lib/bridge.js (f779c76c2, polls once a second, POSTs each change) and the launch lane's f1_manager_24/bridge.rs (e5c802929, b1cbc81da, in launch 955a3c467), which checks the value and writes addon-data/<id>/options.json (addons::set_option). Proven in uicore run 20261212-182951: Corner set to Bottom left on the main menu, then the SWOFTY menu in the race shows Bottom left (proof/uicore/br-14) and the box sits bottom left (br-13, cropped to the box); bridge.log has the POSTs. Without the bridge the menu's per-screen note shows: see playing.md Troubleshooting. A Library change while the game runs: the bridge reads options.json on each request, but the Library says "Changes apply the next time the game starts" and no run has checked it live. The Library panel is the polish lane's 061519a73 with launch's c40e71a7c. -->
