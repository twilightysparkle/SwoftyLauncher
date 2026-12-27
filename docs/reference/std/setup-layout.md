---
title: Setup layout
description: "A per-scope layout of the car setup screen: which sliders show, in what order, under which headers, with their own labels and ranges."
---

# Setup layout

::: warning Experimental
The `setup.layout` registry is experimental and its fields may change. The hooks that apply a layout are tested in game in Time Trial.
:::

A `setup.layout` record gives the car setup screen of one scope its own sliders, order, section headers, labels and displayed ranges, or, in append mode, adds rows to the game's screen and keeps the rest of it. Outside the scope the screen is the game's.

## What the screen is

`garage_monitor_car_settings.ui` (flow_car_monitor.erp) has no row per slider. Its tab strip `setup_group_types` (`viewWidth` 8, data `setup_groups`) and its list `setup_data` (nine generic `entry` rows, data `selected_setup_group.group`, count `selected_setup_group.count`) show whatever the VM publishes:

- `Game_CarSetupVm_PublishSetupCounts` (0x140c14220) calls `Game_CarSetupVm_BuildSetupGroupList` (0x140c14a30) once per tab with an array of slider indexes. A slider in no array has no row. Some arrays depend on the car: engine braking, brake pressure and ballast appear only when the car's `F1Tuning` min differs from its max.
- `Game_CarSetupVm_PopulateGarageMonitorSettings` (0x140c17b80) makes one entry node per `car_setup.sliders` index (42). Each node holds plain VM data: `name`, `desc`, `value_str`, `min_value_str`, `max_value_str`, `range_desc`, `value_format`, `enabled`, and the numbers the slider binds, `min`, `max`, `step` and the value.
- The numbers come from three global tables of cells, read by the VM on every populate and by the setters: `car_setup.sliders` max (0x14605a428), min (0x14605a578) and steps (0x14605a6c8), one handle per slider, the value at `*handle + 8`. The value node is `lerp(min, max, step / steps)`, and `Car_Setup_SetSliderValue` (0x140b782f0) turns the screen's number back into a step with the same cells. `Car_Setup_ApplyTuning` divides the step by the steps cell for the physics and never reads min or max (the physics range is the car's `F1Tuning`).

Nothing in the UI archive names a slider, so the layout needs no archive patch.

## How a layout is applied

| Wish | Mechanism |
|---|---|
| Show, hide, order, group | The core replaces the index arrays `PublishSetupCounts` passes to `BuildSetupGroupList` with the layout's sections. A slider not listed has no row; the list order is the array order. In append mode each array keeps the game's indexes and the section's follow them. |
| Add a tab | The game builds tab 7 (`weight_distribution`) only for a car whose `F1Tuning` ballast range is open. When a layout has a tab 7 section and the game will not build it, the core builds it right after tab 6, before the tab count is published (the `PublishSetupCounts` hook reads the car from the setup node it gets). |
| Section header | The tab title is the game's key from the table beside the tab names: `lng_cs_fuel_load` (tab 0, shared with the fuel load row's name), `lng_cs_aerodynamics_title`, `lng_cs_transmission_title`, `lng_cs_suspension_geo_title`, `lng_cs_suspension_title`, `lng_cs_brakes_title`, `lng_cs_tyres_title`, `lng_cs_weight_distribution_title`. The core sets it with a string override while the scope is active and clears it after (`swofty::lang`). One section per tab, 8 at most. |
| Row label and description | The label goes on the game's text key for the slider. The screen shows the selected row's `desc` as a text key (`setup_desc`, `localise` on), and the game's descriptions are one key per group, so the core writes its own key per slider (`lng_cs_swofty_row_desc_<slider>`) into the row's entry and list row after the VM populates and after `Car_Setup_OnValueChanged` (0x140c1e690) rewrites the entry, and overrides that key with the row's `desc`. |
| Range of a row | The core swaps the row's min and max cells while the scope is active and puts them back when it ends. The VM, the slider and the setter then agree on the number, and the physics is untouched. The steps cell stays: the physics depends on it. |
| Unit | Written to the entry's `range_desc` and `value_format`. |
| Show a hidden slider | List it. Ballast (25) is a physical slider (chassis centre of mass, `F1Tuning` COM-Z range) and shows once listed; sliders 37 to 40 are inert unless their `F1Tuning` ranges differ. |

The scope switch (`ScopeSwitch`) runs when the setup screen's VM initialises (`Game_CarSetupVm_Initialise`, 0x140c1b1a0), where the core already guards the car pointer: it picks the layout whose `within` matches the session, swaps the cells and strings, and puts them back when the VM is destroyed or the session ends. Entering twice never stacks swaps. The layout is also entered when the session start loads the cars' fuel (the `session.fuel.load` point), before any car is tuned, so a layout row for `fuel_load` with its own `max` and `steps` sets the starting fuel range of every car in the scope. A session no layout matches sees the stock screen.

## The record

```json
{
  "setup.layout": {
    "f1_1990": {
      "within": [ { "content": "swofty.f1-1990/f1_1990_gp" }, { "content": "swofty.f1-1990/f1_1990_tt" }, { "data_group": "f1_career_1990" } ],
      "sections": [
        { "tab": 0, "title": "Aerodynamics", "rows": [
          { "slider": "front_wing", "name": "Front wing" },
          { "slider": "rear_wing",  "name": "Rear wing" } ] },
        { "tab": 1, "title": "Chassis", "rows": [
          { "slider": "ballast", "name": "Ballast", "desc": "Weight forward or back", "min": -10, "max": 10, "unit": "kg" } ] },
        { "tab": 4, "title": "Brakes", "rows": [
          { "slider": "brake_bias", "name": "Brake bias" } ] },
        { "tab": 7, "title": "Fuel mix", "rows": [
          { "slider": "brake_cooling_front", "name": "Lean",     "min": 1.00, "max": 1.20, "unit": "λ" },
          { "slider": "brake_cooling_rear",  "name": "Standard", "min": 0.90, "max": 1.10, "unit": "λ" },
          { "slider": "brake_duct_front",    "name": "Rich",     "min": 0.84, "max": 1.00, "unit": "λ" },
          { "slider": "brake_duct_rear",     "name": "Max",      "min": 0.80, "max": 0.96, "unit": "λ" } ] }
      ]
    }
  }
}
```

- `mode`: `replace` (the default) shows only the layout's sections, and a tab without one is empty, which crashes the game (see [Tabs without a section](#tabs-without-a-section)). `append` keeps every tab's rows and title and adds a section's rows after the game's (a slider the game already shows on that tab is not added twice); a section's `title` is optional there and, when given, retitles the tab. `mode` is in the schema from 1.1.
- `within` takes the selectors of content and layers (`content`, `owner`, `data_group`, `mode`, `setup_mode`, `any`, `not`). A box is not a setup mode (every box shares `swofty_f1`): scope on the box's entrant lists or its content id, and the career's `data_group`.
- `slider` is a `car_setup.sliders` label or an index 0 to 41; a label such as `front_wing` is one slider. Each slider appears once; one section per tab; one to ten rows per section; a section needs a title and a row a name (`check_layout`).
- `min` and `max` go together. A row without them keeps the game's range. `min` may be above `max`: the row then reads from the high number down (a ballast row shown as 42 to 40 percent).
- `steps` (1 to 160) gives a row its own number of positions, on any slider. The cell is swapped with min and max while the scope is active and restored when it ends. ApplyTuning divides the stored step by the same steps cell, so the car's physics follows the fraction through the slider's F1Tuning range; the brake sliders 37 to 40 need the scope's handling to pin their F1Tuning ranges to min == max (the stock constructor does so for the cooling pair, 1050 and 900, and leaves the duct pair at 0 to 1). A saved setup and a preset keep raw step indexes, not numbers: a layout that changes a slider's steps owns the presets and saved setups of that slider, and a step saved above the new count is clamped to the top.
- Two records whose scopes match one session: the later in load order wins, as for layers.
- A record whose layout fails `check_layout` is dropped with a `[setup-layout]` log line, and that scope sees the stock screen.

## Tabs without a section

In replace mode a tab without a section gets an empty row list, and `Game_CarSetupVm_BuildSetupGroupList` reads the first row before it checks the count, so the game crashes when it builds that tab (seen at the start of a Grand Prix race, with a layout that had only tabs 0, 3, 4 and 6). Give every tab 0 to 7 a section with at least one row; a filler row can be a slider the scope locks with `rules.setup_locked`, with a name and no range, so the physics and presets stay. Tab 7 is built only for a car whose `F1Tuning` ballast range is open, or when the layout has a tab 7 section.

The build warns for each `setup.layout` record of an addon in the profile that replaces the screen and leaves a tab out, and builds the addon as it is:

```text
warning: setup layout: Season 1950's setup layout f1_1950 replaces the setup screen but has no section for tabs 1 (aerodynamics), 2 (transmission), 5 (brakes), 7 (weight_distribution). F1 25 builds each tab's rows in a loop that reads the first row before it checks the count, so a tab with none crashes the game when it builds the setup screen (seen at the start of a Grand Prix race). Give each a section with at least one row: a slider the scope locks will do.
```

Append mode keeps the game's rows on every tab and gets no warning. Layers on another addon's record are not read.

## Adding rows to the stock screen

Append mode adds a section to the game's screen in one scope and leaves the rest of it as the game builds it. This record adds a "Power unit" tab with two labelled rows on the 2025 and 2026 F1 cars (`setup_mode` `f1` and `f1_26`, which My Team uses too) and nowhere else (`examples/power_unit@1.1.json`):

```json
{ "setup.layout": { "power_unit": {
  "mode": "append",
  "within": [{ "setup_mode": ["f1", "f1_26"] }],
  "sections": [{ "tab": "weight_distribution", "title": "Power unit", "rows": [
    { "slider": "brake_cooling_front", "name": "Engine map", "labels": ["Conserve", "Standard", "Push", "Quali"], "min": 1, "max": 4, "range_text": "" },
    { "slider": "brake_cooling_rear", "name": "ERS map", "labels": ["Harvest", "Balanced", "Defend", "Attack", "Quali", "Custom 1", "Custom 2"], "min": 1, "max": 7, "range_text": "" } ] }] } } }
```

Pick sliders the game never shows on those cars and whose `F1Tuning` range is min == max there, so the step changes no physics: the brake cooling pair 37 and 38 (the stock constructor pins them to 1050 and 900; the duct pair 39 and 40 default to 0 to 1, which is live). The addon reads the chosen step from `car.setup.applied` or `cars::live::setup_slider` (see [Setup steps](/std/systems/car-physics#setup-steps)); it is saved with the setup like every step. Every stock preset stores step 1 on sliders 37 and 38 (read in game on the 2025 cars), so a row on them puts the stock choice at step 1. `min` and `max` make the value behind each label its position, 1 to the label count; the screen shows the label.

## Row text

Optional fields of a row control the text beside the bar and the right-hand text. With any of them, or a `min` and `max`, the row's text is its own and the game's stock number and its `Soft/Firm` or `Min/Max` range text never show.

```json
{ "slider": "front_susp", "name": "Front spring", "min": 1050, "max": 1350, "steps": 6, "format": "{v} lb/in", "group": true }
{ "slider": "rear_susp", "name": "Rear spring", "min": 1.5, "max": 3.0, "steps": 6, "format": "{v} kg/mm", "decimals": 2, "range_text": "Soft to firm" }
{ "slider": "diff_preload", "name": "Final drive", "labels": ["Short", "Medium", "Long", "Very long"] }
```

- `format`: the value text, `{v}` the number at the step, `lerp(min, max, step / steps)`.
- `decimals` (0 to 3): digits of `{v}`; absent, the fewest that show the step size exactly. `group`: thousands separator (`1,050`).
- `labels`: one text per step, shown instead of the number; steps become `labels.length - 1` (a `steps` that disagrees is refused).
- `range_text`: a string replaces the right-hand text, an empty string hides it; absent, it is the row's min to max through `format` (`1,050 - 1,350 lb/in`), or the first and last label.

The text is written per row on the entry node (`value_str`, `range_desc` with `range_localise` false), and the value text also on the row the list shows, so rows that share a range key in the game each get their own text. The entry nodes are rebuilt by the game every time the screen opens, so leaving the scope needs no restore beyond the cells.

Each of the list's nine row slots prints `value_str` of a row that `Game_CarSetupVm_BuildSetupGroupList` makes as `<tab name>.group.<slider name>`: a link to the slider's entry that ends at a node of its own, not the entry node. The slot's number formatter element (`value_format`, a UIVF: the entry's `value` in its `value_format` unit with `decimal_places`) writes that `value_str` again whenever the value changes and whenever the slot is bound to another row, a frame or more after the core's write. So after each build the core resolves the rows it made with the game's own path resolver (`Vm_Path_Resolve_Node`), and a hook on the formatter's publish writes the row's text back right after it when the formatter's output is `value_str` and its scope is the row of a slider the layout controls. The formatter publishes before the core works out a changed step's text, so the core also writes that text on the row itself. `native/test/setup_row_scene_test.py` checks that shape against the game's own scene (`F1_25_DIR`).

## Open points

- A saved setup keeps all 42 steps, so a step saved in a scope returns the same row in that scope; outside it the same step is read by the stock slider of that index. Layouts should pick sliders whose stock use is inert in the scope's cars.

## Car setups in a network session

The game sends each car's 42 steps in as many bits as the `steps` cell of the slider needs, and reads them with its own cells, so a layout that changes `steps` changes the message. The core (`native/src/core/hooks/setup_wire_hooks.cpp`) reads a message with the steps its sender had, which the length of the message gives: this game's own, the game's without a layout, or those of a layout in the registry. A message that fits none of them and holds a driver the game cannot have is dropped whole, with one log line, and its cars keep the setups they have on this PC. Until the setup screen has opened once, the core writes with the steps without the layout, because a launcher from before this has no layout on until then either. A step above that range is sent as the highest one that range has, plus one.

A multiplayer room can say that every game in it reads messages this way with the session host's `room_setups` (`swofty_api.h`, table version 4), whose answer is a number of the layouts this game knows (their ids and steps), or 0 while these hooks are off: with `SWOFTY_SETUP_WIRE=0`, or on a build where a site did not resolve. The room says so only when every game has the same number, because a message in the steps of a layout a game does not know is dropped there. Then the core writes with the layout's steps before the setup screen has opened too, so no step is cut. A room that says no, or nothing, leaves it as above. `SWOFTY_SETUP_ROOM_WIDTHS=0` turns this off.

`SWOFTY_SETUP_WIRE=0` turns this off, and with it the layout is only on after the setup screen has opened. `SWOFTY_SETUP_LAYOUT_EARLY=0` turns off only the second.

## Hooks and the builds they run on

The layout hooks (`native/src/core/hooks/setup_layout_hooks.cpp`) find six sites by byte scan, each on its own, on Steam 1.0.145 (build 26566308), where the KB addresses are not valid: `Game_CarSetupVm_PublishSetupCounts` (0x140c14ce0 there), `Game_CarSetupVm_BuildSetupGroupList` (0x140c154f0), `Game_CarSetupVm_PopulateGarageMonitorSettings` (0x140c18640), the three `car_setup.sliders` cell arrays (leas inside the populate function, 0x150 apart) the number formatter's publish (0x15318f340, behind the jump at 0x144296d50) and `Vm_Path_Resolve_Node` (0x144292c70). A site that does not resolve, or a hook that fails, logs one `[setups] layout:` line and leaves the stock screen; without the publish hook a tab 7 section shows only on a car whose game builds that tab, and without the formatter hook or the path resolver a row's label or format shows only until the game formats the row. The layouts are the records of the `setup.layout` registry (`registry/setup_layout.json` in an addon, schema `packages/sdk/std/registries/setup.layout/1.2.json`, experimental). They are read at the first fuel load or tuning of a session and again each time the setup screen opens, and the one whose `within` matches the current facts (the last in load order; no `within` matches everywhere) is the screen. `SWOFTY_SETUP_LAYOUT_FILE` names a JSON file with the same `setup.layout` record, read in addition to the registry for development, and `SWOFTY_SETUP_LAYOUT_LOG=1` logs what the screen did.

`tab` is the game's own tab slot, a number or its name: 0 `fuel_load`, 1 `aerodynamics`, 2 `transmission`, 3 `suspension_geometry`, 4 `suspension`, 5 `brakes`, 6 `tyres`, 7 `weight_distribution`. `slider` is the SDK name or the stock database label.

Row names go on the game's own text key for the slider (`lng_cs_*`). The diff rows 2 and 3 have no key of their own, so their names go on `lng_cs_swofty_row_name_<slider>`, written into the row like the description. The unit goes on the group's shared range key (`lng_cs_brake_ch_range` for 37 and 38, `lng_cs_brake_cd_range` for 39 and 40, one each for fuel load, ballast and the two brake sliders), and only where every row sharing the key gives the same unit. A row's `desc` shows as that row's description; a row without one keeps the game's group text.
