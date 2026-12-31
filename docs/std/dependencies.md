---
title: Dependencies and guards
description: Dependencies on addons, registries, services and single records such as tracks; addons that break or conflict with others; renamed addons; what happens when something is missing; keeping players out of a career mode; and careers that remember what they were made with.
---

# Dependencies and guards

Content depends on other content. A 2016 season races at Sochi, which a track addon provides. A career made with R&D Tyres has Tyres upgrades in its save. This page covers how your addon says what it needs, and what the player sees when something is missing.

Every dependency is checked three times:

1. **At install,** Discover offers what's needed and recommended.
2. **Before Play,** the launcher names what's missing and what's skipped.
3. **In game,** **Resume Career** asks before it loads a career whose addons don't match.

**Optional when the calendar is built, required once it's in it.** A calendar round on a missing track is dropped when the season's calendar is built. Once a track is in a career's built calendar, the career needs it.

## Declaring what you need

`requires` in `registry.json` is an array, like the `requires` in `swofty.json`. Each entry names an addon, a registry, a service, a hook point or one record:

```json
// swofty.classic-seasons-2016/registry.json
{
  "requires": [
    { "registry": "content.package", "version": "^1" },
    { "registry": "track", "version": "^1" }
  ],
  "recommends": [
    { "record": "track:venue/sochi",          "for": "the 2016 Russian Grand Prix" },
    { "record": "track:venue/hockenheimring", "for": "the 2016 German Grand Prix" },
    { "record": "track:venue/sepang",         "for": "the 2016 Malaysian Grand Prix" }
  ]
}
```

In code, the same is stated where it's used:

```cpp
#include <swofty/systems/content.hpp>
#include <swofty/systems/tracks.hpp>

SWOFTY_REGISTER
{
    using namespace swofty;
    auto sochi   = tracks::venues["venue/sochi"].optional();                    // optional: the round is dropped without it
    auto ferrari = cars::vehicles["swofty.classic-seasons-2017/ferrari"];       // a hard reference: required
}
```

`swofty dev pack` records both references in the addon's `registry.lock.json`, so the launcher and Discover see them before the game runs (see [The lock file](/std/manifest#the-lock-file)).

- **`requires`:** Play stops while one is missing, with a message naming the fix, the same way it stops for a missing addon.
- **`recommends`:** optional. It never stops Play. Discover offers it at install, and the launcher names it before Play when something is skipped because of it.
- **`for`:** shown to players. Keep it short and concrete.
- **A `record` entry** means "some enabled addon provides this record". Its `version` is a range on the providing addon's version. Ranges treat a pre-release as its base version, `*` accepts every version, and `=` pins are exact (see [`requires`](/reference/addons/manifest)).

## Addons that break others

`breaks` and `conflicts` in `registry.json` name addon versions that don't work with yours. Either side can declare them:

```json
// swofty.progressive/registry.json
{
  "breaks": [
    { "id": "swofty.career-editor", "version": "<0.5.0",
      "why": "its contract overwrite switches off Progressive's contract hook" }
  ],
  "conflicts": [
    { "id": "someone.lineups", "version": "*", "why": "both rewrite the season's line-ups" }
  ]
}
```

- **`breaks`** stops Play while a matching version is installed and on:

```text
Progressive Career 1.3.0 doesn't work with Career Editor 0.4.2
  Its contract overwrite switches off Progressive's contract hook.
  Update Career Editor in Discover, or turn one of them off.
```

- **`conflicts`** warns before Play and lets the player go on.
- **The install solver** treats `breaks` as a constraint: it won't install a version that breaks an installed addon without asking.
- **`swofty.json`'s `conflicts`** keeps its own meaning (see [requires, conflicts, load_after](/reference/addons/manifest#requires-conflicts-load-after)).

## Renamed addons

An addon can keep its old id as an alias after a rename:

```json
// mod.sepang/registry.json: Sepang was published as mod.bahrain24
{ "aliases": [ { "id": "mod.bahrain24" } ] }
```

- **What follows the alias:** `requires`, `load_after` and every career's dependency record. A career made with `mod.bahrain24` loads with `mod.sepang` on.
- **Who can claim one:** Discover accepts an alias only when the old id and the new one have the same author there.
- **Record ids** keep their own owner prefix. A record that moves to a new id is a new record, and careers that used the old one still need it.

## Tracks have stable identities

A track is a record its addon provides. Every real circuit also has a **venue** id the core owns, so content can ask for "Sochi" without caring which addon brings it. Real people and teams get shared ids the same way, under `person/` and `constructor/`, and driver and team records provide them.

```text
track
  game/catalunya               stock, playable
  game/sochi                   stock row, no assets (playable: false)
  mod.sochi/sochi              Sochi Autodrom: fills the game/sochi slot, provides venue/sochi
  mod.bahrain24/sepang         Sepang: fills the game/bahrain24 slot, provides venue/sepang
  mod.hockenheim/hockenheim    a new track code, provides venue/hockenheimring
venue/sochi, venue/sepang, venue/hockenheimring, venue/portimao, ...     one per real circuit
```

```cpp
// mod.sochi: the track fills the stock Sochi slot and provides the venue
#include <swofty/systems/tracks.hpp>

SWOFTY_REGISTER
{
    using namespace swofty;
    tracks::tracks.add("sochi", {                                  // "mod.sochi/sochi"
        .code = "sochi",
        .name = "Sochi Autodrom",
        .slot = tracks::tracks["game/sochi"],
        .provides = { tracks::venues["venue/sochi"] },
    });
}
```

```json
// the same, without code: mod.sochi/registry/tracks.json. A track addon with a track.add build operation gets the same record.
{ "track": { "sochi": { "code": "sochi", "slot": "game/sochi", "name": "Sochi Autodrom", "provides": ["venue/sochi"] } } }
```

- **A `venue/…` reference** resolves to the last enabled track in load order that provides it, like every other contest. An exact id (`mod.sochi/sochi`) pins one addon. When two enabled tracks provide one venue, the conflicts view lists both.
- **A track's venue comes from its record,** never from its code. `mod.bahrain24` uses the `bahrain24` slot and is Sepang.
- **Stat ids are kept.** The core keeps one stat-id store per install, in the launcher's data folder, at `$DATA/registry/ids.json`. The first id a track, driver, team or vehicle gets stays with it. An id is given to another record only when no career uses it.
- **Each career carries its own id map** in its save entry: `{record id: stat id}` for every track, driver, team and vehicle it uses. At `career.load` the core checks the map against this install's store, for a save synced from another PC. When the saved id is free, the core takes it. When this install gives the record another id, or another record or a row in the database the game loads holds the saved one, the core says so in `loader.log`. It does not stop the career.

```text
[registry] stat ids: track mod.hockenheim/hockenheim -> 43 (kept from ids.json, since 2026-10-27)
[guards] career.load: f1_career_progressive/6f3e9a needs track mod.hockenheim/hockenheim at stat id 43;
         mod.okayama/okayama holds it on this install
```

## When a reference is missing

The registry's owner sets what may happen when a referenced record isn't there. The author of the referencing record picks within that:

```json
// the career.calendar schema: a round's venue
"venue": {
  "type": "string",
  "x-ref": "track.venue",
  "x-missing": { "default": "required", "allow": ["required", "optional", "fallback"], "drop": "element" }
}
```

```json
// the vehicle schema: a car's engine sound falls back to its donor's
"engine_sound": { "type": "string", "x-ref": "engine_sound", "x-missing": { "default": "fallback", "to": "/donor" } }
```

In code, a reference is a `Ref<T>`, and the author picks with `.optional()` and `.or_else()`. In a data file it's a string with two modifiers:

```cpp
// a 2016 calendar with a stand-in for Sepang
.rounds = {
    { .round = 4,  .race = Text::key("lng_gp_russia"),   .venue = tracks::venues["venue/sochi"].optional() },
    { .round = 12, .race = Text::key("lng_gp_germany"),  .venue = tracks::venues["venue/hockenheimring"].optional() },
    { .round = 16, .race = Text::key("lng_gp_malaysia"), .venue = tracks::venues["venue/sepang"].or_else(tracks::venues["venue/bahrain"]) },
}
```

```json
"rounds": [
  { "round": 4,  "race": "lng_gp_russia",   "venue": "venue/sochi?" },
  { "round": 12, "race": "lng_gp_germany",  "venue": "venue/hockenheimring?" },
  { "round": 16, "race": "lng_gp_malaysia", "venue": "venue/sepang|venue/bahrain" }
]
```

- `"venue/sochi"` is required: the record doesn't resolve without it.
- `"venue/sochi?"` is optional: the element, here the calendar round, is dropped when nothing provides it.
- `"venue/sepang|venue/bahrain"` is a fallback chain: the first one that resolves.

Readers get the resolved value, never the modifiers. `career::calendars.status(id)` lists what was dropped or replaced:

```text
[registry] career.calendar mod.example/f1_2016: round 12 dropped (venue/hockenheimring: no
           enabled track provides it; optional); round 16 races at mod.bahrain24/sepang
```

The player can change a policy from the launcher's Missing content panel ("Skip round 12", "Race it at Red Bull Ring"), within what the schema allows. The choice is saved in the profile, and the core applies it as a profile layer.

## Guards

A guard keeps the player out of a career mode. An addon adds one in code with `career::block`, as R&D Tyres does to keep players out of My Team, which it doesn't support:

```cpp
#include <swofty/career.hpp>

SWOFTY_ON_LOAD
{
    namespace career = swofty::career;
    career::block(career::Mode::my_team, "My Team not available",
                  "R&D: Tyres & Thermal Management only works in Driver Career.");
}

SWOFTY_ADDON()
```

The core cancels starting or loading a career in that mode, the player stays on the menu, and the popup shows the addon's title and body. See [Blocking a career mode](/reference/std/career#blocking-a-career-mode) for the calls and the log lines. There is no guard without code.

## Resume Career

Career dependencies are checked as a career is picked on **Resume Career**. **Career** opens the launcher's list of careers. A row that needs an addon this profile doesn't have on, or has on at another version, asks **Load Anyway** or **Back** in a popup titled "Add-ons do not match":

```text
Add-ons do not match
  This career does not match this profile's add-ons (Missing: Sochi Autodrom). Loading it anyway can
  break it.

Add-ons do not match
  This career does not match this profile's add-ons (Mismatched version of Sochi Autodrom). Loading it
  anyway can break it.

Add-ons do not match
  This career does not match this profile's add-ons (Missing: R&D: Tyres & Thermal Management; Mismatched
  version of Sochi Autodrom). Loading it anyway can break it.
```

The text in brackets is the row's status. It names two items at most, then says how many more there are, and shows no version numbers. If the game can't raise the question, the screen goes back and nothing loads.

```text
[career] resume screen: row 0: asking Load Anyway / Back (This career does not match this profile's add-ons (Missing: Sochi Autodrom). Loading it anyway can break it.)
```

A career of an addon's own career mode doesn't load while that addon is off or not installed: pressing it shows **Career can't load**.

### The game's own screen

The game's own Resume Career screen checks the same needs, with other wording. You get it with `SWOFTY_RESUME_LIST=0`, or when the list hands over to it, as it does after you choose **New Career**, or once you have started a career since **Play**.

```text
Add-ons do not match
  This career was made with add-ons this profile does not have on: Sochi Autodrom. Loading it anyway can
  break it.

Add-ons do not match
  This career was saved with other versions of add-ons this profile has on: Sochi Autodrom (needs ^1.1.0,
  installed 1.0.0). Loading it anyway can break it.

Add-ons do not match
  This career was made with add-ons this profile does not have on: R&D: Tyres & Thermal Management. It was
  saved with other versions of: Sochi Autodrom (needs ^1.1.0, installed 1.0.0). Loading it anyway can break
  it.
```

A version is shown as what the career needs, or as the one it was saved with when its record names no requirement. Each of the two lists names four addons at most, then says how many more there are. Where the game can't raise the question here, the popup ends "Loading it can break it. Press the career again to load it anyway, or press Back." instead.

```text
[career] resume gate: slot 3 key 00000000000f4240: Missing: Sochi Autodrom; held for the prompt
```

`SWOFTY_RESUME_GATE=0` turns the check off on both screens, and the list with it.

## Careers remember what they were made with

Every career gets an id and a dependency record when it's created. The record is written again at each Team HQ visit after a change. It's saved in the career's entry in `swofty_registry`, the save container the core keeps outside the game's save heap, and mirrored to `$DATA/careers/index.json` in the launcher's data folder:

```json
// career.deps "f1_career_progressive/pg-1849223-max_verstappen"
{
  "career": "6f3e9a",
  "profile": "progressive",
  "label": "Progressive Career: Max Verstappen, 2016, season 1",
  "match": { "driver": 4103, "team": 2, "season_index": 0 },
  "made_with": { "launcher": "1.6.0", "core": "0.3.0", "game_build": 25251167 },
  "addons": [
    { "id": "swofty.progressive", "version": "1.3.0", "need": "^1.3.0", "why": "career content f1_career_progressive" },
    { "id": "mod.sochi",          "version": "1.1.0", "need": "^1.1.0", "why": "calendar round 4: track mod.sochi/sochi" }
  ],
  "records": [
    { "ref": "track:venue/sochi", "resolved": "mod.sochi/sochi", "stat_id": 18, "used": "calendar round 4" }
  ],
  "dropped": [
    { "ref": "track:venue/hockenheimring", "policy": "optional", "season": 2016, "for": "calendar round 12" }
  ]
}
```

- **`career` and `profile`:** the career's id and the launcher profile that started it. `match` identifies a career whose id can't be read yet.
- **Since 1.7.0** the core writes this index itself, with the career's mode, content, driver, team, season, round and last save time, and the `needs` of its career content. Addons read it and keep per-career data beside it: see [Saves](/std/systems/career#saves).
- **Grid drivers:** at each career load the core also lists, in `grid`, the addons whose drivers have a car in that career, taken from the ids the install keeps, so it names an addon that is off too. They aren't needs. Play warns when one of them is off or not installed. `SWOFTY_CAREER_GRID_NEEDS=0` turns this off.
- **Which addons go in:** every addon whose records the career uses, plus any addon that says so, with `saves.careers` in `registry.json` or a code call:

```json
// swofty.rnd-tyres-thermal/registry.json
{ "saves": { "careers": "loaded" } }
```

```cpp
#include <swofty/systems/career.hpp>

// the loaded career now needs the addon; the second argument is a version range, empty for any
swofty::career::saves::need("swofty.rnd-tyres-thermal", "", "the Tyres R&D department");
```

- **`saves.affects` and its message** stay in `swofty.json` (see [saves](/reference/addons/manifest#saves)).
- **`dropped`** lists what each season skipped. A track installed later joins the next season's calendar when that calendar names its venue, and the launcher can say "this career skips Hockenheim in 2016".

## Before Play

```text
Missing content
  F1 2016 GP/TT Addon: the German Grand Prix (round 12) is left out, because no track provides Hockenheim.
  The Malaysian Grand Prix (round 16) races at Sepang (mod.bahrain24).
  [Install Hockenheim]
  The launcher backs up your saves before this session.
```

- **What stops Play:** a missing `requires` entry, or a `breaks` on an installed addon, with a message naming the fix.
- **Careers don't stop Play.** A career that needs an addon that is off or not installed shows as `Missing: <addon>` in the game's [Career list](/using/career-saves#resume-career), which asks **Load Anyway** or **Back** before it loads, and the build log names it. A career of an addon's career mode doesn't load while that addon is off; the core keeps its save container until the addon is back on.
- **A career's own rows are a need:** the career index records the addon that owns a row a career in the save uses. Two things count. The first is the team, vehicle or driver id in the career's save slot: an id above the highest `stat_id` the stock game database gives that table, which the install's `registry/row-ids.json` gives to an addon (the ids it keeps and the ids those rows had before) or its `registry/ids.json` gives to an addon's team, vehicle or driver record (the id it keeps for that career, else the id it holds now). When several addons hold the id, the ones that are installed and on count and the others don't. The launcher checks this at each build and after each session, and takes the addon off again when the career moves to a stock team. The second is a My Team car: when the core loads a save and finds a My Team car with no vehicle row, it loads the car as a stock placeholder and logs it (`[myteam]` in `loader.log`), and after the session the launcher gives that career the addon that owns the row. Without that addon the career may not load, or may load with a stock car in place of the missing one. Only the careers in the save the profile boots count: its own launcher save with Use launcher saves on, otherwise the Steam save. A career deleted in game, and a record that no save slot backs, are left out.
- **A career's calendar is a need:** at each load of a career the core lists the addons that own a race date's activity row or a calendar track (the install's `registry/row-ids.json`, the season's championship rounds and the track registry), so turning one off warns first, and a conflict between two addons names the careers that need either. An entry stays while its addon is off, since the game drops the dates then, and a calendar that does not read whole changes nothing. A row an addon copies with its own `stat_id` (`"stat_id": "keep"`) is in no list and names no owner. A career that only lacks such an addon still loads, so the Play line and the in-game Load Anyway question say that it will lose its race dates and that saving makes that permanent. An addon the career also needs for its team, car or driver keeps the calendar need when that one ends. A `row-ids.json` that does not read removes nothing, and a room's guest writes no calendar needs. `SWOFTY_CAREER_CALENDAR_NEEDS=0` turns the whole list off.
- **A career's add-on sponsors are checked:** at each load of a My Team career the core lists the codes of the sponsors the team holds (`sponsors` in the career index). The game drops the record of a sponsor it has no definition for while it loads, so a code the game does not define at a load stays listed. Each build keeps the add-on and name of every sponsor an add-on adds in `registry/sponsor-owners.json`, never removing one. When the built database lacks a listed sponsor, the Career list marks the row `Missing sponsor: <name>` and the question says that the career can get stuck loading, that saving without it removes the sponsor, and which add-on to turn on or add it again in. The code stays listed after a save without the sponsor, so the words say what that does rather than promise a loss still to come; it goes once the career loads with the sponsor defined and no record of it. A career that never loaded with the sponsor since this was added gets no warning, a missing or unreadable owner file warns of nothing, and so does a code that has stood for two different sponsors. The core logs one line per career load, and `SWOFTY_CAREER_SPONSOR_NEEDS=0` stops it reading the sponsors.
- **An addon that was only on is not a need.** Older launchers added every enabled addon with vehicle, engine, team, driver or head rows, and every addon whose track a session loaded, to each career saved in that session (`why` `database rows in the save` and `a track its sessions loaded`). Those entries say what was on, so they raise nothing at Play or when the addon is turned off. Ids above the stock rows that no addon of the install owns add a line to the build's warnings that lists the database addons that are off.
- **What warns:** a `conflicts` entry, and a reference inside a record. An unresolved record hides its era box or tile.
- **Where the launcher gets records:** each enabled addon's `registry.lock.json`, data files and `registry.json`, plus the core's `registry/catalog.json` from the last session for what actually loaded.
- **Install buttons** appear when Discover knows a published addon that provides the record.
- **The vanilla profile** has no core in the game, so nothing is checked there. Before a vanilla session the launcher lists the careers that need addons ("2 careers use addons; loading them in vanilla can lose their progress") and backs up the saves.

## Turning an addon off

```text
Sochi Autodrom is in 1 career
  Progressive Career: Max Verstappen, 2016 races at Sochi in round 4. That career won't load until Sochi
  Autodrom is back on. Your other careers aren't affected.
  [Turn off]  [Cancel]
```

Turning an addon off, removing it from a profile or uninstalling it in the launcher shows the same warning, with the careers that need it, when a career lists it.

`swofty addons disable mod.sochi` prints the same text and needs `--yes`. `swofty careers` lists every career and what it needs, checked against a profile.

## After load: the backstop

Resume Career is checked before the load, from the career index. Nothing in the core stops a career that has loaded without one of its addons. The safety net is the launcher's backup of the save before the session.

## Discover {#the-addon-browser}

The server reads what each addon version **provides** (registry records, tracks with their venues) and **needs** from its `registry.lock.json`, its data files and its `registry.json`. It serves both:

```text
GET /v1/provides?record=track:venue/sochi       -> [ { "addon": "mod.sochi", "version": "1.1.0", "record": "mod.sochi/sochi" } ]
GET /v1/addons/<id>/versions/<v>/tree           -> the full dependency tree with providers
```

- **At install:** a needed record resolves to an addon. If one addon provides it, it installs like an addon requirement. If several do, the player picks.
- **When nothing provides it:** "No addon in Discover provides Hockenheim yet. F1 2016 races without the German Grand Prix."
- **At publish:** the server suggests dependencies the author forgot, and checks every alias against the addon's author.
- **Launchers of 1.5 and earlier** get the same `requires` from the API as before.
