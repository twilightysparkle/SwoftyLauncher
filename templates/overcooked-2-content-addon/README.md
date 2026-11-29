# Overcooked 2 level content addon

A starting point for a level content addon for Swofty Launcher: content that map makers place in their custom levels. Copy this directory, rename it, and change `id` in `swofty.json` and the assembly name in `MyFood.csproj` and `swofty.json`.

## Contents

| Path | What it is |
|---|---|
| `swofty.json` | The manifest, with `"level_content": true` and `compat.std` `>=0.3.0` (the Content API) |
| `MyFood.csproj` | A `net35` class library against the std lib and Harmony from Swofty Core; the build copies the art into `dist/` |
| `src/MyFoodAddon.cs` | The content: a **Dumpling** with its own crate, a **Steamer** station that steams it, a **Dumpling Plate** order, an **Icy Floor**, a hop when the order is served and a wave emote (key 1) |
| `models/dumpling.obj` | The dumpling's model: OBJ, Y up, about 0.4 units across |
| `textures/dumpling.png` | Its texture |
| `icons/*.png` | Order and crate icons, 256x256 with transparency |
| `icon.png` | The addon's icon in the launcher, 512x512 |

## Build and install

```sh
dotnet build -c Release
```

The build needs Swofty Core's `dist/` (run `games/overcooked_2/build.sh` once in a SwoftyLauncher checkout), or `-p:SwoftyCoreDir=/path/to/SwoftyLauncher/cores/overcooked_2`. It writes the addon folder to `dist/`: the manifest, `MyFood.dll` and the art. Install it from the launcher's Overcooked 2 library, or:

```sh
swofty --game overcooked_2 addons install dist
swofty --game overcooked_2 addons enable example.my-food
```

Open the level editor: the content shows in the palette under **My Food**, and the recipe builder lists **Dumpling Plate**. With the game already running, installing or turning the addon on from the launcher loads it at once; its content is in the next kitchen that loads.

## Rules

* Register content in `Load`. Every item is checked when `Load` returns: a missing file, an unknown ingredient or a prep no station gives fails the addon with every problem listed, in the **Addons** dialog and in `core.log`.
* Paths are relative to the addon folder. Names without a `/` are your own ids first, then the game's.
* Content ids are `<addon id>/<local id>` and levels store them: never rename one after levels use it. Add new content instead.

The Content API is documented at https://launcher.swofty.net/overcooked-2/std/content.

## Licence

This template is under the MIT licence, see [LICENSE](LICENSE), so addons built from it can use any licence.
