# Swofty Core for F1 Manager 2024

The in-game loader behind Swofty Std: Gameface JavaScript the launcher builds into the generated pak at every Play,
mounted at `/Game/UIGameface/swofty/` (the game folder's `F1Manager24/Content/UIGameface/swofty/`). Addons are
written against the std lib, documented in [`../std/README.md`](../std/README.md); this file is about the loader.

Every Gameface view (`Frontend.html`, `RaceWeekend.html`, `TeamManagement.html`, ...) is its own page that first loads
`js/config/RequireConfig.js`. The launcher's loader pak replaces that file with `hook/RequireConfig.js`, which maps
`swofty` to `../swofty`, holds the view's app back and loads `swofty/core` first, so the core loads in every view.
When a player's UI mod ships its own `RequireConfig.js`, the build puts that file in front of ours, and ours keeps its
paths, settings, `deps` and `callback`. The core reads
`swofty/registry.json`, applies the runtime registries, installs the SWOFTY menu and starts each addon's entry module
with its `std` object.

Version **0.3.1**, running std **1.2.0**.

## Files

Everything in this folder except `*.md` and `hook/` is packed, at the same relative path, under
`UIGameface/swofty/`. `hook/RequireConfig.js` is packed at `UIGameface/js/config/RequireConfig.js`, alone in the
loader pak `zzzz_swofty_loader_9999_P.pak`, whose chunk version puts it above any pak a player puts in the game folder.
It is our own file, written entirely (the stock one is only `var require = { baseUrl: 'js/', paths: {} };`), so the
build never needs to read or patch a stock file.

| Path | What it is |
|---|---|
| `core.json` | `{ "core": "0.3.1", "std": "1.2.0" }`, which the build writes into the registry; keep it equal to `VERSION` and `STD_VERSION` in `core.js` |
| `hook/RequireConfig.js` | The RequireJS config every view loads first: `baseUrl`, `paths.swofty`, `skipDataMain` and a `callback` that loads `swofty/core`, over the config a UI mod's file in front of it set |
| `core.js` | `swofty/core`: boot, the registry, the records, addon loading, the `std` object |
| `std.js` | `swofty/std`: `VERSION`, `ready` and `forAddon(id)` for addon modules other than the entry module |
| `std/race.js` | `std.race` and the race events, from the DataStore (`notes/DATASTORE.md` has the paths) |
| `std/strings.js` | The `string` registry: wraps `Localisation.translate` and `doesTextSymbolExist` |
| `std/images.js` | The `image` registry: wraps the getters of `project/utils/TrackUtil` and `TeamLogoConfig` |
| `std/fonts.js` | The `font` registry: `@font-face` rules |
| `std/elements.js` | The stock element catalogue and the `ui.element` registry (below) |
| `std/tracks.js` | Track ids without a stock track of their own: answers for the record's `base`, and the `track.slots` gate |
| `std/native.js` | `std.native`: the one WebSocket to Swofty Std native per view (from `lib/native.js`'s `connect()`), calls with the addon's id, opened at the first use, events, and the player's race orders as `race.local_command` |
| `std/wrappers.js` | `std.career`, `std.flow`, `std.tracks` and the native members of `std.race` over `std.native` |
| `std/gate.js` | `std.gate`: the session start held on the JS side (the pre-session screen's `PreSessionClosed`) and what that screen asks for |
| `lib/log.js` | The log: Gameface console, the menu's Log page, the launcher's sink, and `native.log` over the native bridge when a view has one |
| `lib/game.js` | Stock game modules through the game's RequireJS, never throwing |
| `lib/trigger.js` | The game's `engine.trigger`, wrapped once per view: filters keep an event from the game, watchers see it after |
| `lib/guard.js` | Render guards for every component an addon renders |
| `lib/continue.js` | One log line when the dashboard's Continue button changes and one per press: what it asks for, enabled or greyed, the screen and the day |
| `lib/data.js` | DataStore helpers (`std.game.data`) |
| `lib/events.js` | The event bus |
| `lib/style.js` | Stylesheets and raw hide rules |
| `lib/screens.js` | Which screen is showing |
| `lib/slots.js` | The areas above the game's UI (`std.ui.mount`) |
| `lib/menu.js` | The SWOFTY page: the game's own Settings screen (header, tabs, panel, check boxes, steppers, sliders) with the addons, tracks, about, log and `menu.page` pages |
| `lib/entry.js` | The SWOFTY button and the `menu.entry` buttons on the game's main menu, and the SWOFTY button in the game's options menu |
| `lib/home.js` | The main menu's home panel: who is signed in to Discord, the launcher's version and player count, the latest video |
| `lib/http.js` | The one XMLHttpRequest wrapper (timeout, status, JSON) and the loopback queue: every request to 127.0.0.1 runs one at a time |
| `lib/stop.js` | The stop before a race weekend: on the career hub, the Continue press into a weekend whose next race is at a track id that is not in the game (`registry.off_tracks` names the addon, installed but off) shows a message with one way back and never sends `AdvanceToNextEvent` |
| `lib/native.js` | Swofty Std native's hello (`track.slots` and the ids it added), and `connect()`, which hands its socket to `std.native` |
| `css/core.css` | Styles for the areas and the few SWOFTY page parts the stock Settings CSS has no class for |
| `img/swofty.svg` | The SWOFTY button's icon |

## The registry

The launcher's build writes `swofty/registry.json` into the pak; the core reads it with an XHR next to `core.js`.

```json
{
  "schema": 2,
  "launcher": "1.11.4",
  "std": "1.0.0",
  "core": "0.2.0",
  "game_build": "17356935",
  "addons": [
    { "id": "swofty.hello-weekend", "name": "Hello Weekend", "version": "0.2.1", "author": "Swofty", "kind": ["ui"],
      "order": 0, "entry": "swofty/addons/swofty.hello-weekend/main.js", "options": { "corner": "top-right" }, "errors": [] }
  ],
  "records": {
    "ui.element": [
      { "id": "swofty.hello-weekend/race.fastest_lap", "addon": "swofty.hello-weekend", "key": "race.fastest_lap",
        "priority": 0, "data": { "mode": "overlay", "component": "FastestLapBanner" } }
    ],
    "image": [
      { "id": "swofty.sepang/track.16.minimap.medium", "addon": "swofty.sepang", "key": "track.16.minimap.medium",
        "priority": 0, "data": { "file": "swofty/addons/swofty.sepang/img/minimap.svg" } }
    ]
  },
  "conflicts": [
    { "registry": "ui.element", "target": "race.fastest_lap", "winner": "swofty.hello-weekend", "losers": ["other.addon"], "by": "load_order" }
  ],
  "log": { "url": "http://127.0.0.1:47811/log" }
}
```

* `addons` is every enabled addon in load order, so the SWOFTY menu lists them all. `entry` is a path under
  `UIGameface/` and must be under `swofty/`; `null` means no JavaScript. `options` are resolved values (the player's,
  else the defaults; `option` records land here). `errors` are build warnings shown on the addon's menu row.
* `records` holds the resolved records of the runtime registries `string`, `image`, `font`, `ui.element`,
  `menu.page`, `menu.entry`, `option` (the SWOFTY menu's option controls) and `track` (the core lists tracks and
  adds free-slot ones to Create a Season), conflicts already settled: for a single-target registry only the winner
  is there. A record's condition is `data.when`. Files in `data` are written as `UIGameface` paths (`swofty/addons/<id>/...`);
  a relative path is read against the addon's folder.
* `log` is optional: where the core POSTs its log lines when the launcher listens.
* `bridge` is optional: `bridge.options` is the launcher's options bridge while Play runs (see Options and conditions).
* `home` is optional: F1 25's `home_menu.json` (schema 1: `launcher_version`, `discord { signed_in, name, avatar }`,
  `video { title, url, thumbnail }`, `online`) for the main menu panel, with `avatar` and `thumbnail` as pak paths
  under `swofty/home/`. Without it the panel shows nothing. While Play runs, `bridge.home` gives the same JSON fresh
  with each picture at `bridge.home/<name>?v=<version>` (404 until the launcher has it), and `bridge.open` takes
  `POST { url }` to open a YouTube video in the browser (400 for any other URL, 429 within 3 s of the last).
* `schema: 1` registries (no `records`, `tracks: [{ addon, name, country, slot }]`) still load.

## Boot

In each view:

0. The core's `RequireConfig.js` sets `skipDataMain`, so RequireJS loads `swofty/core` first and holds back the view's
   app module (the `data-main` of its `require.js` tag). It requires the app once step 2 is done (`core.early`), at
   once when the core fails to load, and after 4 s whatever happens, with a warning. With a track that needs
   `track.slots` or has a `base`, step 2 waits up to 2 s more for those answers (below). The app's first render, and
   what the game caches during it (the hub's next-race flag and city), then already comes from the records.
1. The registry and the early stock modules (`preact`, `Engine`, `Localisation`, `System`, `TrackUtil`,
   `TeamLogoConfig`) load together.
2. `string`, `image` and `font` records are applied (the core's own `SWOFTY_MENU` string first), and `track` records
   take a stock flag and their base track's photos for the images they leave out (below). The view's app starts loading, then every addon's entry
   module is required.
3. `ui.element` records for this view are applied: the modules of the catalogued elements load and `preact.h` is
   wrapped so a catalogued stock class renders the addon's component, or nothing.
4. After `Engine.whenReady`: the DataStore and the rest load, race state and the game's `UpdateFlag`,
   `ShowTeamComms` and `OnPitstopNotification` events start, the SWOFTY menu, `menu.page` records and (in
   `Frontend`) the main menu buttons are set up. In `Frontend`, `track` records in a free slot are pushed onto
   `CASRaceCalendarUtils.CAS_AVAILABLE_TRACKS`, which Create a Season reads when it opens.
5. Polling starts (250 ms) and each addon's `load(std)` runs in load order, while the view renders for the first
   time; after that render the areas and the SWOFTY buttons go live.

Records and entry modules are in place before the view's first render, so stock elements never flash.

A `ui.element` component can therefore be drawn before its addon's `load` has run, for example when a save opens
straight into a race weekend. It has to draw nothing until then and catch up afterwards: a live element does at its
next redraw, anything else has to keep its instance in `componentDidMount` and be finished or redrawn from `load`.

### Strings, track flags and photos

`Localisation.translate` and `doesTextSymbolExist` are wrapped. A `[KEY]` with a `string` record gives its text in
the player's culture: `System.getLanguage()` mapped to an Unreal culture name (`zh-Hans`, `zh-Hant`, `cs`, ...;
`es-MX` for Spanish with a Latin American locale), then its parent, then `en`, read again at most every 2 s. A
compound key that nests one of those keys, such as `[RACE_NAME_YEAR:Race=[RACE_NAME_16]:Year={2024}]`, goes to the
game with the nested key written as literal text (`Race=|Bahrain Reverse Grand Prix|`), because the game resolves
nested keys itself.

`TrackUtil.getFlagTexture(id)` gives the `track.<id>.flag` image when there is one. Otherwise, for a `track` record's
slot, it gives the stock flag of the record's `country` when a stock track has that flag (`Bahrain`, `Japan`,
`United States`, `Great Britain`, ...), else the flag of its `base` track.

`getTextureURLForTrackImage`, `getTextureURLForLargeTrackImage` and `getTextureURLForScenarioImage` give the
`track.<id>.banner`, `.background` and `.scenario` images when `image` records set them. Otherwise, for a `track`
record whose `base` is another track and that has no `levels`, they give the base track's stock photos, so a track
in the Paul Ricard slot doesn't show Paul Ricard.

`TrackUtil.getTrackImage(id, type)` (the track outlines on the cards, the live race map) gives the
`track.<id>.minimap.<variant>` image. The track build writes those for a track's own SVGs, and for the variants it
leaves out the base track's own files when the layout keeps the base's shape (`base`, `reverse`, no `levels`).

For a track at an id of its own (27, 29 up), a picture none of this gives is empty (`img/none.svg`), never the stock
answer for an id the game doesn't know (Albert Park's photos, a placeholder outline). So a port with its own art and
outlines shows them, a layout of the base's shape shows the base's, a `short` layout shows the base's photos with no
outline, and a port with `levels` and no art of its own shows none. Any other slot keeps the stock pictures of its id
for what the records leave out, so a track in its base's own slot (a night Imola in the Imola slot) shows Imola's.

The game's own UI code has per-track rules only for the stock ids. For a track with no stock track of its own (the
free slots 8 and 16, id 28, and `"slot": "new"` with its `id`), the core answers for the record's `base` in
`StageManager.isNightTimeSession` (the sun or moon weather icons) and `TrackUtil.getTrackName` (the country token
on the Home GP Prep tile), so a Bahrain-based track in the Sochi slot gets Bahrain's night sessions. A
record's `time_of_day` goes first for the icons: `"day"` shows the sun all weekend, `"night"` the moon also on a base raced
by day.

The circuit card on Race Targets (and the car performance screen), `CircuitSuitabilityInfoPanel`, names the track by
its country. For a track with a `track` record, it shows the record's name (`TRACK_NAME_<id>`) instead, since the
country is often the base track's. Only that card's own render is changed (`strings.swapDuring`).

Ids 27 and 29 up exist in the game only through Swofty Std native's `track.slots` (STD-native.md). When the registry
has such a track, the core reads the native hello once per view (`lib/native.js`: a WebSocket to 127.0.0.1, ports
47830-47839, `/swofty/std/hello`) and uses the track (Create a Season, the flag and photo fallbacks, the `base`
answers) only while `track.slots` is `"ok"`, and an id from 29 up only when the hello's `track_slots` lists it. The
log says `track.slots: <status>; tracks <ids> on` or `stay out`, and the Tracks page marks a track that stays out.
Without such a track nothing is read. The view's first render waits up to 2 s for the hello (and for the
`StageManager` answers, for any track with a `base`), so the Home tile, the circuit cards and the weather icons
start with the right picture and icons. When the answer comes later (the native core started after the view), the
log says so and every mounted component of the view is redrawn once it arrives. When an addon in the registry has a `native`
list with more than `track.slots`, `std.native` connects at boot (the one persistent socket) and the track read takes
the hello from it instead of opening its own. Otherwise it connects at the first use by any addon, and the track read
opens and closes its own socket first. The core's own listeners (the screen it tells, the room's notices) go in when
`std.native` first connects.

After an `"ok"` the core keeps that answer for the view: the native arms `track.slots` once, at the game's start, and
the career's calendar and Create a Season were built on it, so a later hello with another answer (a reconnect to
another listener) is only logged. When the first answer was not `"ok"` and a reconnect brings `"ok"`, the core takes
it, logs `track.slots is now ...` and redraws the mounted components, as it does for an answer after the first render.

### Loopback requests, one at a time

Overlapping loopback requests have deadlocked the game thread inside the engine's HTTP tick (STD-native.md), so
every request the core makes to 127.0.0.1 goes through one queue in `lib/http.js` and runs alone: the options
bridge's poll and saves, the home panel's poll, video open and live pictures, the log sink, and the native hello
(each port's WebSocket, or its GET). Any other asynchronous XMLHttpRequest the view sends to 127.0.0.1, such as an
addon's own, waits in the same queue: its `send()` returns at once and the request goes out on its turn, is aborted
when it outlives its own `timeout` (or 5 s without one), and is never dropped. `coui://` reads such as the registry
skip the queue.

- A request that gets no reply within its limit (5 s, 2 s for a native port) is aborted and the next one starts. Any
  job still running a second after its limit is given up the same way.
- At most 8 requests wait. A poll or an option save carries a key; a newer one replaces the waiting one with the same
  key. When the queue is full the oldest waiting keyed request is dropped, and with none to drop the new request is
  refused. A dropped poll runs again at its next tick; a refused save is logged on the addon like a 4xx. A native
  port's probe is never refused: it waits its turn, so a busy queue can't make the core miss the native.
- The queue is per view: each Gameface view runs its own core, so views open at the same time each keep to one
  request of their own.
- WebSockets stay out of it, except the native hello's opening: `guardPage` wraps only `XMLHttpRequest`, and a socket
  from `native.connect()` leaves the queue once its hello is answered. That is the socket `std.native` keeps (one per
  view, call id 1 already used by the hello), so its traffic never waits behind an XHR. The first `connect()` looks
  three times, 5 s apart, like the hello; a reconnect looks once, starting at the port that answered last, so a
  native that is gone costs the queue one pass per retry.
- A minute after the view starts, and every 10 minutes after, the log says how it went: `loopback: <n> requests, one
  at a time; <n> timed out, <n> dropped, <n> refused, at most <n> waiting`.

### Options and conditions

Each addon's option values start from `addons[].options` in the registry (the launcher's values). A change in the
SWOFTY menu or from `std.setOption` updates them at once in that view and emits `option`.

Gameface gives every view (Frontend, TeamManagement, RaceWeekend) its own `localStorage`, kept in memory only (seen
in game on the box, 2026-12-13), so the views share option changes through the launcher's options bridge
(`lib/bridge.js`). When the registry has `bridge.options` (`http://127.0.0.1:<port>/swofty/f1m/<secret>/options`,
written by the build while Play runs the bridge):

- `setOption` POSTs `{ addon, key, value }` (text/plain). The launcher checks it against the addon's `option` record,
  writes `addon-data/<id>/options.json` and replies with every addon's current values. A 4xx reply is logged as a
  warning on the addon; the next poll puts the launcher's value back. A save still waiting in the loopback queue
  (above) when the same option changes again is replaced by the newer one.
- Every view GETs `{ options: { <addon>: { <key>: value } } }` once a second, one request at a time, and applies any
  key that differs in place with an `option` event, so every `when` binding follows. A reply to a request that
  started before a newer local change is dropped.
- If the bridge stops answering, the core logs it once, retries with backoff up to 10 s, and the menu's Addons page
  shows "Changes here apply in this screen; set them in Swofty Launcher to apply everywhere." until it answers again.

Without a bridge, a change is also stored in the view's `localStorage` under `swofty.f1m.options` as
`{ <addon>: { <key>: { value, base } } }` and used only while the launcher's value still equals its `base`. Each view
re-reads that store every second and on `storage`, `focus` and `visibilitychange`, which shares changes wherever the
host gives views one store (the browser harness), not in game. Records with `data.when` are applied through one binding that adds or removes them as the
option changes; removing a `ui.element` record gives the game's element back on its next render.

### The SWOFTY page

The SWOFTY page is the game's Settings screen built from the game's own components (`project/modules/options/SettingsHeader`,
`project/components/TabBarWithInputIcons`, `PanelWithFocusableChildren`, `CheckBox`, `common/components/ListStepper`,
`project/components/Slider`, `InfoPanelSubTitle`, `common/components/Layer`, `StandardBackground`) with the stock
`Settings` stylesheet, so it looks, focuses and navigates like the game's Settings: a tab per page along the top (LB/RB
or Q/E switch them), the page's rows in the panel, the focused option's description under them, and the back button
(B or Esc) in the header. Every input goes through the game's `Focus` and `InputHelper`, under the page's own control
context at the Settings priority.

- In the main menu the SWOFTY button opens it on its own layer.
- In the pause menu (the cog in Home and the race weekend, and the race view's menu) a SWOFTY button sits after
  Settings. The game's `Options` screen hosts the page the way it hosts Settings, so Back returns to the options menu.
- `std.menu.open(page)` and `window.swofty.open(page)` open it anywhere; when no options screen is up it opens on its
  own layer.

Option records become the game's controls: `toggle` a check box, `choice` a stepper, `slider` a slider and `fixed` (and `text`) a
disabled stepper. `menu.page` records and `std.menu.page` pages render in the panel as before; text labels go through
the `string` registry (`SWOFTY_TEXT_n`) because the stock components translate their labels.

### The home panel

In `Frontend` the main menu shows F1 25's home panel in F1 Manager's style, in the menu's bottom-right column under the
news carousel and above the build number: the Discord account signed in to Swofty Launcher (avatar, or the name's
initial, or "Not signed in"), the launcher's version and how many are playing, and the latest video as one of the main
menu's own picture tiles (`FrontendTextureButton`). RB (E) anywhere on the main menu, or a click on the tile, POSTs the
video's URL to `bridge.open`, which opens it in the browser; at most one request every 3 s. The data is the registry's
`home`; while Play runs `bridge.home` is read at start and every 60 s and wins, with its pictures loaded from the bridge
and the pak's copies as the fallback. Without `home` and `bridge.home` there is no panel; without `bridge.open` the tile
is not selectable.

### Redraws

The game's Preact is a fork that skips a component's render when its props, state and context are shallow-equal and
it has no `shouldComponentUpdate`. Guarded function components (`std.h`) are wrapped in a class whose
`shouldComponentUpdate` returns `true`, so they redraw with their parent like stock Preact. The live wrappers
(`std.ui.mount`, `ui.element`, menu pages) also pass a `tick` prop that changes at every redraw, so class
components redraw too.

### The element catalogue

`std/elements.js` maps each element id to its view, the stock module and export(s) that draw it, and an optional
test on its props or the session (`race.results` and `race.starting_grid` share one class; `race.lap_counter` and
`race.session_timer` split one by session kind). Adding an element is one line there plus its row in the std
README. Module ids are case-sensitive and must be spelt as the game's own modules require them
(`rw/controlPanel/...` lives in the folder `ControlPanel`).

## Log

Every line goes to the Gameface console as `[swofty] LEVEL tag: message`, to the SWOFTY page's **Log** tab (the last
200 of the 500 lines kept) and, with `log.url`, to that URL as POSTed plain text. `window.swofty` holds
`{ version, std, status, stdFor, setOption, open, close, log }` for debugging.
