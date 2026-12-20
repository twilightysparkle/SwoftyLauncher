---
title: Internals
description: How Swofty Std gets into F1 Manager 2024 - the pak Play builds, the RequireConfig.js hook that makes every Gameface view load Swofty Core, swofty/core, the resolved registry and the log. Addon makers don't need this page.
---

# Internals

Addon makers don't need this page: records and `load(std)` are the whole interface. This is how Swofty Std gets into the game.

<!-- TODO(docs): from the uicore lane's core (51356a712, 1730cfa83; the app gate b44bfb4c5, not proven in game yet); the registry is schema 2 from the build lane's build/registry.rs (SCHEMA = 2) and the track lane's tracks/mod.rs (names, pictures). Check it against a registry.json from a box build. -->

F1 Manager 2024's interface is [Coherent Gameface](https://coherent-labs.com/products/coherent-gameface/): HTML, CSS and JavaScript in the game's `UIGameface/` folder. **Play** builds a pak with Swofty Std, the addons' interface files and a registry, and a small loader pak, and puts them in the game's [`Saved/Paks` folder](/f1-manager-2024/guide/playing#the-files-stay). The loader pak's `RequireConfig.js` makes every view of the game load Swofty Core, as `swofty/core`.

```text
Play ── builds ──▶ $DATA/games/f1_manager_24/build/zzzz_swofty_loader_9999_P.pak
    │                 └─ UIGameface/js/config/RequireConfig.js     the core's own, over the game's and any UI mod's
    ├─ builds ──▶ $DATA/games/f1_manager_24/build/zzzz_swofty_P.pak
    │                 ├─ UIGameface/swofty/core.js, std.js, std/, lib/, css/, img/
    │                 ├─ UIGameface/swofty/registry.json
    │                 └─ UIGameface/swofty/addons/<id>/…           each UI addon's own files
    └─ places them in Saved/Paks

game ─▶ every view: Frontend.html, TeamManagement.html, RaceWeekend.html, …
           ├─ js/common/lib/cohtml.js
           ├─ js/config/RequireConfig.js        skipDataMain, then swofty/core
           └─ js/common/lib/require.js          data-main: project/apps/<App>.js, held back
                 └─ swofty/core
                       ├─ reads swofty/registry.json, loads the game's Preact, Engine, Localisation
                       ├─ applies the string, image and font records and the track records' flags
                       ├─ starts the game's own app (core.early; 4 s at most)
                       ├─ loads the addons' entry modules and applies the ui.element records
                       ├─ loads the game's DataStore, Input, Focus
                       ├─ adds the SWOFTY menu, the menu.page and menu.entry records and the track records
                       ├─ calls each addon's load(std), in load order
                       └─ after the app's first render: the overlays, the SWOFTY buttons and the home panel
```

## The hook

Every view loads `js/config/RequireConfig.js` before RequireJS. The game's own is two settings:

```js [game's js/config/RequireConfig.js]
var require = {
    baseUrl: 'js/',
    paths: {}
};
//# sourceMappingURL=RequireConfig.js.map
```

The pak replaces it with the core's own:

<<< @/../games/f1_manager_24/core/hook/RequireConfig.js{js} [hook/RequireConfig.js]

- **`paths`** maps every module id under `swofty/` to `UIGameface/swofty/`: `swofty/core` is `UIGameface/swofty/core.js`, and `swofty/addons/<id>/main` is `UIGameface/swofty/addons/<id>/main.js`.
- **`skipDataMain`** holds back the view's own app, the `data-main` of its `require.js` tag.
- **`callback`** loads `swofty/core` first, in every view. The view's app starts once the core has applied the `string`, `image` and `font` records (`core.early`), at once when the core fails to load, and after 4 s at the latest, with a warning in the view's console:

```text
[swofty] the view started before the registry was applied (4000 ms)
```

With a track that needs `track.slots`, or a track with a `base`, the app also waits up to 2 s for Swofty Std native's answer and the base track's night sessions. An answer that comes later redraws the view's components:

```text
INFO core: track answers not ready after 2 s: the view starts now and redraws when they arrive
INFO core: track answers arrived after the first render: redrew 41 components
```

The app's first render has the records in place. Stock components keep some values from that render, such as the hub's status bar with the next race's flag and city, and those show the records' values too.

### The loader pak and UI mods

Of two paks with the same file, the game uses the one it mounts with the higher order. F1Manager24.exe works the order out from the folder and the name (`FPakPlatformFile::GetPakOrderFromPakFilePath` and `Mount`): 3 for a pak under the game's `Content/Paks/` (4 when its name starts `F1Manager24-`), 1 for one in `Saved/Paks/`, and a name ending `_P.pak` adds 100 times its chunk version, the number between its last two `_` plus one (1 when there is none). Of two with the same order, the greater path wins.

```text
Content/Paks/SwapDrivers_UI_P.pak                103
Saved/Paks/zzzz_swofty_P.pak                     101    the generated pak
Saved/Paks/zzzz_swofty_a.b_1_P.pak               201    a pak addon's first set
Saved/Paks/zzzz_swofty_c.d_2_P.pak               301    the next set in the Library
Saved/Paks/zzzz_swofty_loader_9999_P.pak     1000001    the loader pak
```

Pak addons' sets are named `zzzz_swofty_<id>_<rank>_P` so that the number the game reads is the set's place in the Library: later sets mount above earlier ones, all above the generated pak, all below the loader.

A UI mod in the game folder that ships its own `RequireConfig.js` (UI mods that add modules of their own do) would beat the generated pak, and the core would never start. So the loader goes in a pak of its own, `zzzz_swofty_loader_9999_P.pak`, above any pak short of chunk version 9999. When a player's pak, or a pak addon's set, has a `RequireConfig.js` the game would use without ours, the build puts that file in front of the core's, and the core's takes its `paths`, settings, `deps` and `callback` over: the mod's modules load with the view's app, after the core.

```text
loader: zzzz_swofty_loader_9999_P.pak (mount order 1000001) holds the core's js/config/RequireConfig.js
loader: behind the js/config/RequireConfig.js of SwapDrivers_UI_P.pak (mount order 103), which the game would use without it; the core keeps its settings
warning: paks/Pages_P.pak (mount order 103) replaces the game's Frontend.html, which load Swofty Core in every view; if SWOFTY doesn't show in game, take it out of the Paks folder
```

Send Logs names those paks in the summary's `Over Std's files` line.

Nothing of the game's is read, patched or shipped. The build checks the size of the game's file in its pak and warns when it isn't the 98 bytes it replaces:

```text
warning: the game's js/config/RequireConfig.js is 312 bytes, not the 98 of the one-line config the core's replaces; the game may have changed it
```

`swofty/core` is no dependency of the game's app. A missing or broken core, or an addon that throws, leaves the game's own interface as it is; the app then starts at once, or after the 4 s.

## The views

Each view is its own page with its own JavaScript. Swofty Core starts in each one, and calls each addon's [`load(std)`](/f1-manager-2024/runtime/) in each one.

```text
Frontend.html          the main menu: new career, load, options. The SWOFTY button and the home panel are here.
TeamManagement.html    the team hub between sessions: calendar, car, staff, finances. SWOFTY is in its options menu.
RaceWeekend.html       practice, qualifying, sprint and race. SWOFTY is in its options menu.
LiveView.html          the live driver camera panel
MinimapContent.html    the minimap
Credits.html           the credits
Legal.html             the legal screen
```

## The files

The launcher ships Swofty Std and Swofty Core in `cores/f1_manager_24/` in its [install folder](/guide/installation#the-install-folder), next to `bin/`. In a source checkout it is `games/f1_manager_24/core/`.

```text
cores/f1_manager_24/
├── hook/RequireConfig.js      goes in as UIGameface/js/config/RequireConfig.js, in the loader pak
├── core.js                    swofty/core: boot, the registry, the records, the addons, the std object
├── core.json                  the versions, { "core": "0.2.0", "std": "1.0.0" }
├── std.js                     swofty/std: VERSION, ready, and forAddon(id), one addon's std object
├── std/                       elements, fonts, images, race, strings, tracks: the runtime registries, std.race and the custom tracks' base
├── lib/                       log, game, data, events, style, screens, slots, menu, entry, guard, bridge, http, home, native
├── css/core.css               the areas, the SWOFTY menu and the home panel
└── img/swofty.svg             the SWOFTY button's icon
```

Everything but `hook/` and `*.md` goes in the pak under `UIGameface/swofty/`. `SWOFTY_F1M_CORE_DIR` points the launcher at another copy of the folder. Without a core, the build warns `the Swofty Core for F1 Manager 2024 is not installed with this launcher; addons' scripts won't start`, and the build-time records and pak addons still apply.

Swofty Std native, `version.dll` and `swofty/native/swofty_std.dll`, ships next to it in `native/f1_manager_24/`. See [Native capabilities](/f1-manager-2024/std/native#at-play).

## The registry

The build writes `UIGameface/swofty/registry.json`: the addons that are on, in load order, with their entry modules and option values, the runtime records that won, and the conflicts it settled. With Hello Weekend on:

```json [swofty/registry.json]
{
  "schema": 2,
  "launcher": "1.11.4",
  "std": "1.0.0",
  "core": "0.2.0",
  "game_build": "17356935",
  "addons": [
    {
      "id": "swofty.hello-weekend",
      "name": "Hello Weekend",
      "version": "0.2.2",
      "author": "Swofty",
      "kind": ["ui"],
      "order": 0,
      "entry": "swofty/addons/swofty.hello-weekend/main.js",
      "options": { "corner": "top-right", "show_flag": true, "menu_button": false }
    }
  ],
  "records": {
    "menu.entry": [
      { "id": "swofty.hello-weekend/hello", "addon": "swofty.hello-weekend", "key": "hello", "data": { "label": "Hello", "opens": "hello", "when": { "option": "menu_button", "is": true } } }
    ],
    "menu.page": [
      { "id": "swofty.hello-weekend/hello", "addon": "swofty.hello-weekend", "key": "hello", "data": { "title": "Hello", "component": "HelloPage" } }
    ],
    "option": [
      {
        "id": "swofty.hello-weekend/corner", "addon": "swofty.hello-weekend", "key": "corner",
        "data": {
          "type": "choice", "label": "Corner", "description": "Where the box sits in the race weekend view.",
          "values": [
            { "value": "top-right", "label": "Top right" }, { "value": "top-left", "label": "Top left" },
            { "value": "bottom-left", "label": "Bottom left" }, { "value": "bottom-right", "label": "Bottom right" }
          ],
          "default": "top-right"
        }
      },
      {
        "id": "swofty.hello-weekend/show_flag", "addon": "swofty.hello-weekend", "key": "show_flag",
        "data": { "type": "toggle", "label": "Show the flag", "description": "Show the current flag under the lap.", "default": true }
      },
      {
        "id": "swofty.hello-weekend/menu_button", "addon": "swofty.hello-weekend", "key": "menu_button",
        "data": { "type": "toggle", "label": "Main menu button", "description": "Add a Hello button to the main menu. The page is always in the SWOFTY menu.", "default": false }
      }
    ],
    "ui.element": [
      { "id": "swofty.hello-weekend/race.fastest_lap", "addon": "swofty.hello-weekend", "key": "race.fastest_lap", "data": { "mode": "overlay", "component": "FastestLapBanner" } }
    ]
  },
  "home": {
    "schema": 1, "launcher_version": "1.11.7",
    "discord": { "signed_in": true, "name": "swofty", "avatar": "swofty/home/avatar.png" },
    "video": { "title": "…", "url": "https://www.youtube.com/watch?v=…", "thumbnail": "swofty/home/thumbnail.jpg" },
    "online": 12
  },
  "bridge": {
    "options": "http://127.0.0.1:47990/swofty/f1m/<secret>/options",
    "home": "http://127.0.0.1:47990/swofty/f1m/<secret>/home",
    "open": "http://127.0.0.1:47990/swofty/f1m/<secret>/open"
  }
}
```

- **`std`** and **`core`** come from the core's `core.json`. **`game_build`** is the Steam build of the copy, when known.
- **`addons`** lists every addon that is on, of every kind. The **SWOFTY** menu lists them all. **`entry`** is `null` for an addon with no JavaScript.
- **`options`** are the player's values from the launcher, else each option's `default`. While the game runs, the core reads every value from **`bridge.options`** once a second and sends each change made in game there. Without a bridge, a change made in game is kept in that view's in-memory `localStorage` under `swofty.f1m.options`, until the game closes.
- **`bridge`**, while Play serves it, is the launcher's options bridge: an HTTP listener on `127.0.0.1`, on the first free port from 47990 to 47999, under a path with a secret made once per data folder and kept in `bridge.json`. `GET` returns `{ "options": { "<addon>": { "<key>": value } } }` for every addon on and the core. `POST { "addon", "key", "value" }` checks the value against the option, writes it to `addon-data/<id>/options.json` and returns the same. It answers no other host and no web page. `SWOFTY_F1M_BRIDGE_URL` puts another URL in the registry, and Play serves nothing. Each session's folder has a `bridge.log`. `first connection` is the first time anything reached the port, and the first 20 refused requests are named, including one that never arrived whole or in time (`request refused 408`). A log with only its first line means nothing on the machine reached the bridge:

```text [bridge.log]
+6.1s options bridge on 127.0.0.1:47990
+40.4s first connection
+40.5s first GET answered
+102.0s POST set {"addon":"swofty.hello-weekend","key":"corner","value":"bottom-left"}
```
- **`home`** is what F1 25's home screen shows, for the core's main menu panel: the launcher's version, whether you are signed in with Discord, your name and avatar, the latest Swofty video, and how many players are online. The build takes what the launcher has cached and puts the avatar and the video's thumbnail in the pak under `swofty/home/`, as PNG or JPEG. An avatar that is neither is left out, and so is a video without a thumbnail.
- **`bridge.home`**, while Play serves the bridge, gives the same JSON fresh, read again every five minutes, with each picture at `bridge.home/<name>?v=<version>`; `404` until the launcher has the data. The core's panel reads it at start and every minute, and uses the registry's `home` until then. **`bridge.open`** takes `POST { "url" }` and opens a YouTube video in the browser: `400` for any other URL, `429` within 3 s of the last one.
- **`records`** holds the runtime registries' records by registry, each list in load order, with layers merged. Only the winner of a conflict is there. `db` records stay in the build. A `when` is inside `data`.
- An addon's `options` in `swofty.json` are `option` records here.
- Records the build makes come after the addons' own. Bahrain Reverse adds its `track` record, six `string` records for its names, such as `{ "id": "twilight.f1m-bahrain-reverse/TRACK_NAME_16", "key": "TRACK_NAME_16", "data": { "en": "Bahrain Reverse" } }`, and ten `image` records for its minimaps and flag, such as `{ "key": "track.43.flag", "data": { "file": "swofty/tracks/new_43/flag.svg" } }`.
- **`conflicts`**, when there are any, lists each one the build settled: `{ "registry": "ui.element", "target": "race.timing_tower", "addons": ["someone.tower", "yourname.broadcast-tower"], "winner": "yourname.broadcast-tower", "by": "priority" }`. `by` is `pick`, `priority` or `load_order`.
- **`tracks`**, when there are any, lists the `track` records as `{ "addon", "name", "country", "slot" }`, for cores before Swofty Std.

A registry built for another version of the core logs `the registry was built for core 0.1.0 but core 0.2.0 is running`. The record schemas, `games/f1_manager_24/std/schemas/`, stay with the launcher: the build reads them, the pak doesn't carry them.

## Files over the game's own

A UI addon's file outside `swofty/` replaces the game's file at that path, such as `ui/img/minimap/minimapBahrain.svg`. Two addons that replace one file clash, and the later one in the load order wins:

```text
warning: img/minimap/minimapBahrain.svg is replaced by yourname.track-art and other.minimaps; other.minimaps wins as it loads later
```

A file an addon puts under `swofty/` outside its own `swofty/addons/<id>/` is left out, with a warning.

Replace images with [`image`](/f1-manager-2024/registries/image) records and stock elements with [`ui.element`](/f1-manager-2024/registries/ui-element) records instead.

## The log

Every line goes to the **Log** page of the **SWOFTY** menu, which shows the last 200, and to the Gameface console as `[swofty] INFO swofty.hello-weekend: loaded in RaceWeekend, box in weekend.top-right`. `window.swofty` holds `{ version, std, status, stdFor, setOption, open, close, log }` for the Gameface inspector.

<!-- TODO(docs): the registry's log.url (core POSTs its lines to the launcher) is not written by the build yet; document where the launcher keeps the core's log once it is, and whether the UE log in Saved/Logs has the console lines. -->
